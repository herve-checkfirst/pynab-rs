#!/bin/sh
# Tests de nabweb-rs avec une base, dans Docker (rien n'est installé sur la machine) :
#  1. PostgreSQL 17 (celui de Debian 13 Trixie, l'image de carte SD), 15 et 13 (celui du lapin,
#     Raspbian 11) jetables, base pynab chargée
#     depuis migrations/reference-pynab.sql : un instantané figé de la base d'un lapin installé
#     avec pynab (schéma et lignes de Django, voir l'en-tête du fichier) ;
#  2. tests Rust qui demandent la base (marqués #[ignore] : `cargo test --workspace` les saute ;
#     ceux des cartes sur leur base nabweb_cards, migrée),
#     ceux de nabweb-rs et ceux de nabz dont le nom contient `postgres` (signets, podcasts,
#     accueil, garenne), sur PostgreSQL 17 puis 15 ;
#  3. schéma, sur les trois PostgreSQL : `nabweb-rs migrate` sur une base vide doit donner le
#     schéma de la base de référence (pg_dump normalisés identiques, aux valeurs par défaut des
#     réglages près, que pose 0007_settings), puis n'avoir plus rien à faire ; la base de
#     référence adoptée doit avoir le schéma d'une base neuve.
#
#   nabz-rs/nabweb-rs/test-web.sh
#
# La copie de travail est testée telle quelle (pas besoin de committer). Les images sont
# épinglées par empreinte : Rust comme dans build.sh. Aucun service réel n'est touché : les
# tests Rust ont leurs faux nabd, sans systemd. Les conteneurs PostgreSQL sont retirés avec
# leur volume (docker rm -v), même après un échec.
set -eu
# PostgreSQL 17 (celui de Debian 13 Trixie, l'image de carte SD), 15, puis 13 (celui du lapin
# sous Raspbian 11 : le schéma y est joué aussi), épinglés dans ../epingles.sh.
depot=$(cd "$(dirname "$0")/../.." && pwd)
# shellcheck source=SCRIPTDIR/../epingles.sh
. "$depot/nabz-rs/epingles.sh"
reference=$depot/nabz-rs/nabweb-rs/migrations/reference-pynab.sql
# Les schémas comparés.
schemas=$(mktemp -d /tmp/nabweb-schemas.XXXXXX)
reseau=nabweb-tests-$$
base=nabweb-pg-$$
base13=nabweb-pg13-$$
base17=nabweb-pg17-$$

nettoyer() {
  # -v : le volume anonyme de l'image PostgreSQL part avec son conteneur.
  docker rm -fv "$base" "$base13" "$base17" >/dev/null 2>&1 || true
  docker network rm "$reseau" >/dev/null 2>&1 || true
  rm -rf "$schemas"
}
trap nettoyer EXIT

echec() {
  echo "ÉCHEC : $*"
  exit 1
}

echo "== PostgreSQL et base de référence (reference-pynab.sql)"
docker network create "$reseau" >/dev/null
docker run -d --name "$base" --network "$reseau" \
  -e POSTGRES_USER=pynab -e POSTGRES_HOST_AUTH_METHOD=trust "$IMAGE_POSTGRES_15" >/dev/null
docker run -d --name "$base13" --network "$reseau" \
  -e POSTGRES_USER=pynab -e POSTGRES_HOST_AUTH_METHOD=trust "$IMAGE_POSTGRES_13" >/dev/null
docker run -d --name "$base17" --network "$reseau" \
  -e POSTGRES_USER=pynab -e POSTGRES_HOST_AUTH_METHOD=trust "$IMAGE_POSTGRES_17" >/dev/null
for serveur in "$base17" "$base" "$base13"; do
  until docker exec "$serveur" pg_isready -q -U pynab 2>/dev/null; do sleep 1; done
  # pg_isready répond pendant l'initialisation de l'image : la base pynab doit exister.
  until docker exec "$serveur" psql -X -q -U pynab -d pynab -c 'SELECT 1' >/dev/null 2>&1; do sleep 1; done
  docker exec -i "$serveur" psql -X -q -v ON_ERROR_STOP=1 -U pynab -d pynab >/dev/null < "$reference" ||
    echec "$serveur : reference-pynab.sql refusé"
done

cargo() {
  docker run --rm --network "$reseau" --user "$(id -u):$(id -g)" \
    -e CARGO_HOME=/cargo -e CARGO_BUILD_JOBS -e NABWEB_TEST_DATABASE="$connexion" \
    -v nabz-cargo:/cargo -v "$depot":/src -w /src/nabz-rs \
    "$IMAGE_RUST" "$@"
}
for serveur in "$base17" "$base"; do
  echo "== Tests Rust (avec la base, $serveur)"
  connexion="host=$serveur user=pynab dbname=pynab"
  cargo cargo test -p nabweb-rs --target x86_64-unknown-linux-gnu -- --include-ignored --test-threads=1
  cargo cargo test -p nabz --target x86_64-unknown-linux-gnu -- --ignored --test-threads=1 postgres
done
cargo cargo build -p nabweb-rs --target x86_64-unknown-linux-gnu
binaire=/src/nabz-rs/target/x86_64-unknown-linux-gnu/debug/nabweb-rs

# verifier_migrate SERVEUR VERSION : sur ce PostgreSQL, où la base pynab est celle de
# référence (reference-pynab.sql), nabweb-rs migrate crée sur une base vide un schéma, puis n'a
# plus rien à faire ; il adopte la base de référence, y ajoute les tables propres à nabz
# (0002_mqtt…, hors de la comparaison), les valeurs par défaut des réglages (0007_settings) et
# les colonnes de la pluie dans l'heure (0032_rain_within_the_hour), puis n'a plus rien à faire.
# Les deux bases ont alors le même schéma ; avant l'adoption, la base de référence ne diffère
# que par ces valeurs par défaut et ces colonnes.
verifier_migrate() {
  serveur=$1
  version=$2
  docker exec "$serveur" createdb -U pynab nabz_schema
  migrer "$serveur" nabz_schema | grep -qx "Migrations applied: django, mqtt, bookmarks, podcasts, presence, warren, settings, people, voices, heartbeat, songs, radios, gestures, climate, librivox, gesture_tuning, climate_steady, nostr_help, automations, radio_directory, tag_offers, kin, chime, automations_sent, remote_journal, messages_removed, rabbit_day, census, no_default_town, rabbit_day_greeted, scheduled_as_ready, rain_within_the_hour, exquisite_corpses" ||
    echec "PostgreSQL $version : nabweb-rs migrate sur une base vide"
  migrer "$serveur" nabz_schema | grep -qx "Database up to date." ||
    echec "PostgreSQL $version : base neuve pas à jour après nabweb-rs migrate"
  schema "$serveur" pynab > "$schemas/reference-$version.sql"
  schema "$serveur" nabz_schema > "$schemas/nabweb-rs-$version.sql"
  # Sans les valeurs par défaut (« DEFAULT … » des colonnes) : le schéma de Django.
  sans_defaut "$schemas/reference-$version.sql" > "$schemas/reference-sans-defaut-$version.sql"
  sans_defaut "$schemas/nabweb-rs-$version.sql" | sans_colonnes_de_nabz |
    diff -u "$schemas/reference-sans-defaut-$version.sql" - ||
    echec "PostgreSQL $version : le schéma de nabweb-rs migrate n'est pas celui de la base de référence"
  echo "ok   PostgreSQL $version : même schéma que la base de référence" \
    "($(grep -c '^CREATE TABLE' "$schemas/reference-$version.sql") tables), puis à jour"
  # La base de référence, comme celle d'un lapin : adoptée, puis rien à faire.
  migrer "$serveur" pynab > "$schemas/adoption-$version.txt"
  grep -q "^Django database adopted" "$schemas/adoption-$version.txt" &&
    grep -qx "Migrations applied: mqtt, bookmarks, podcasts, presence, warren, settings, people, voices, heartbeat, songs, radios, gestures, climate, librivox, gesture_tuning, climate_steady, nostr_help, automations, radio_directory, tag_offers, kin, chime, automations_sent, remote_journal, messages_removed, rabbit_day, census, no_default_town, rabbit_day_greeted, scheduled_as_ready, rain_within_the_hour, exquisite_corpses" "$schemas/adoption-$version.txt" ||
    echec "PostgreSQL $version : base de référence pas adoptée, ou migrations de nabz pas appliquées"
  schema "$serveur" pynab | diff -u "$schemas/nabweb-rs-$version.sql" - ||
    echec "PostgreSQL $version : la base de référence adoptée n'a pas le schéma d'une base neuve"
  for base_migree in pynab nabz_schema; do
    docker exec "$serveur" psql -U pynab -d "$base_migree" -tAc \
      "SELECT count(*) FROM information_schema.tables WHERE table_name IN ('nabmqttd_config', 'nabbookd_bookmark', 'nabpodcastd_config', 'nabpodcastd_feed', 'nabpresenced_config', 'nabpresenced_phone', 'nabpresenced_phrase', 'nabmessagesd_scheduled', 'nabwarrend_config', 'nabwarrend_member', 'nabwarrend_human', 'nabwarrend_relay', 'nabd_heartbeat', 'nabsongd_config', 'nabsongd_song', 'nabradio_station', 'nabd_gesture', 'nabd_climate', 'nabd_climate_reading', 'nablibrivox_config', 'nablibrivox_book', 'nablibrivox_library', 'nablibrivox_chapter', 'nabd_gesture_tuning', 'nabwarrend_help', 'nabautomationsd_config', 'nabradio_directory_config', 'nabradio_directory', 'nabwarrend_offer', 'nabwarrend_record', 'nabwarrend_kin', 'nabwarrend_crush', 'nabclockd_chime', 'nabmessagesd_removed', 'nabbirthdayd_rabbit_day', 'nabz_census', 'nabcadavred_config', 'nabcadavred_name', 'nabcadavred_phrase', 'nabcadavred_voice')" | grep -qx 40 ||
      echec "PostgreSQL $version : tables de nabz absentes de $base_migree"
  done
  migrer "$serveur" pynab | grep -qx "Database up to date." ||
    echec "PostgreSQL $version : base adoptée pas à jour"
  echo "ok   PostgreSQL $version : base de référence adoptée (même schéma qu'une base neuve), migrations de nabz appliquées, puis à jour"
}
# sans_defaut FICHIER : le schéma sans les « DEFAULT <valeur> » des colonnes (celles de
# 0007_settings), sauf ceux des séquences d'identifiants, qui viennent de Django.
sans_defaut() {
  sed -E "/nextval\(/!s/ DEFAULT ('([^']|'')*'(::[a-z]+( [a-z]+)*)?|[0-9]+|true|false)//" "$1"
}
# sans_colonnes_de_nabz : le schéma lu sur l'entrée standard, sans les colonnes que nabz
# ajoute aux tables de Django (0032_rain_within_the_hour) ni la contrainte de l'une d'elles ;
# la dernière colonne restante d'une table perd sa virgule, comme chez Django.
sans_colonnes_de_nabz() {
  sed -E -e '/^    (rain_aloud|rain_ahead|rain_alerts) /d' \
    -e '/^    CONSTRAINT nabweatherd_config_rain_ahead_check /d' |
    awk 'NR > 1 { if ($0 == ");") sub(/,$/, "", avant); print avant } { avant = $0 } END { if (NR) print avant }'
}
migrer() {
  docker run --rm --network "$reseau" --user "$(id -u):$(id -g)" -v "$depot":/src:ro \
    -e NABWEB_DATABASE="host=$1 user=pynab dbname=$2" "$IMAGE_RUST" "$binaire" migrate
}
schema() {
  docker exec "$1" pg_dump -U pynab --schema-only --no-owner --no-privileges \
    --exclude-table=nabz_migrations --exclude-table=nabmqttd_config --exclude-table=nabbookd_bookmark \
    --exclude-table=nabpodcastd_config --exclude-table=nabpodcastd_feed \
    --exclude-table=nabpodcastd_feed_id_seq --exclude-table=nabpresenced_config \
    --exclude-table=nabpresenced_phone --exclude-table=nabpresenced_phone_id_seq \
    --exclude-table='nabpresenced_phrase*' --exclude-table='nabmessagesd_scheduled*' \
    --exclude-table='nabwarrend_*' --exclude-table=nabd_heartbeat --exclude-table='nabsongd_*' --exclude-table='nabradio_station*' --exclude-table=nabd_gesture --exclude-table=nabd_climate --exclude-table=nabd_climate_reading --exclude-table='nablibrivox_*' --exclude-table=nabd_gesture_tuning --exclude-table=nabautomationsd_config --exclude-table=nabclockd_chime --exclude-table=nabmessagesd_removed --exclude-table=nabbirthdayd_rabbit_day --exclude-table=nabz_census --exclude-table='nabradio_directory*' --exclude-table='nabcadavred_*' "$2" | "$depot/nabz-rs/nabweb-rs/migrations/normaliser-schema.sh"
}
echo "== Schéma : nabweb-rs migrate contre la base de référence"
verifier_migrate "$base17" 17
verifier_migrate "$base" 15
verifier_migrate "$base13" 13

