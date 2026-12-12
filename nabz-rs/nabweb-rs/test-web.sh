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
# PostgreSQL 17, 15, puis 13 : mêmes empreintes dans nabzctl/test-sauvegarde.sh, à changer
# ensemble (leur psql doit connaître \restrict : 17.6, 15.14 et 13.22 au moins).
# La version de Debian 13 Trixie (l'image de carte SD) : 17.12.
POSTGRES17=postgres:17-alpine@sha256:cc4e2396139bef278ab10859a6c70354cdf388d845381a01ca0aadce12f104c0
POSTGRES15=postgres:15-alpine@sha256:e18480a22d6e48f4d816a6696769b1ec09ac73a824c5649e49c7d8b684913f3d
# La version du lapin (Raspbian 11) : le schéma y est joué aussi.
POSTGRES13=postgres:13-alpine@sha256:fb9065b6e3e213bdc07edd372a5b2a26245840b7fb65d1fd8b6700106d51805c
RUST=ghcr.io/rust-cross/rust-musl-cross@sha256:90fc4876d17c21346e55dfd4a344924b72c3bb38380749647461cd9595174789
depot=$(cd "$(dirname "$0")/../.." && pwd)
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
  -e POSTGRES_USER=pynab -e POSTGRES_HOST_AUTH_METHOD=trust "$POSTGRES15" >/dev/null
docker run -d --name "$base13" --network "$reseau" \
  -e POSTGRES_USER=pynab -e POSTGRES_HOST_AUTH_METHOD=trust "$POSTGRES13" >/dev/null
docker run -d --name "$base17" --network "$reseau" \
  -e POSTGRES_USER=pynab -e POSTGRES_HOST_AUTH_METHOD=trust "$POSTGRES17" >/dev/null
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
    "$RUST" "$@"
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
# (0002_mqtt…, hors de la comparaison) et les valeurs par défaut des réglages (0007_settings),
# puis n'a plus rien à faire. Les deux bases ont alors le même schéma ; avant l'adoption, la
# base de référence ne diffère que par ces valeurs par défaut.
verifier_migrate() {
  serveur=$1
  version=$2
  docker exec "$serveur" createdb -U pynab nabz_schema
  migrer "$serveur" nabz_schema | grep -qx "Migrations applied: django, mqtt, bookmarks, podcasts, presence, warren, settings" ||
    echec "PostgreSQL $version : nabweb-rs migrate sur une base vide"
  migrer "$serveur" nabz_schema | grep -qx "Database up to date." ||
    echec "PostgreSQL $version : base neuve pas à jour après nabweb-rs migrate"
  schema "$serveur" pynab > "$schemas/reference-$version.sql"
  schema "$serveur" nabz_schema > "$schemas/nabweb-rs-$version.sql"
  # Sans les valeurs par défaut (« DEFAULT … » des colonnes) : le schéma de Django.
  sans_defaut "$schemas/reference-$version.sql" > "$schemas/reference-sans-defaut-$version.sql"
  sans_defaut "$schemas/nabweb-rs-$version.sql" | diff -u "$schemas/reference-sans-defaut-$version.sql" - ||
    echec "PostgreSQL $version : le schéma de nabweb-rs migrate n'est pas celui de la base de référence"
  echo "ok   PostgreSQL $version : même schéma que la base de référence" \
    "($(grep -c '^CREATE TABLE' "$schemas/reference-$version.sql") tables), puis à jour"
  # La base de référence, comme celle d'un lapin : adoptée, puis rien à faire.
  migrer "$serveur" pynab > "$schemas/adoption-$version.txt"
  grep -q "^Django database adopted" "$schemas/adoption-$version.txt" &&
    grep -qx "Migrations applied: mqtt, bookmarks, podcasts, presence, warren, settings" "$schemas/adoption-$version.txt" ||
    echec "PostgreSQL $version : base de référence pas adoptée, ou migrations de nabz pas appliquées"
  schema "$serveur" pynab | diff -u "$schemas/nabweb-rs-$version.sql" - ||
    echec "PostgreSQL $version : la base de référence adoptée n'a pas le schéma d'une base neuve"
  for base_migree in pynab nabz_schema; do
    docker exec "$serveur" psql -U pynab -d "$base_migree" -tAc \
      "SELECT count(*) FROM information_schema.tables WHERE table_name IN ('nabmqttd_config', 'nabbookd_bookmark', 'nabpodcastd_config', 'nabpodcastd_feed', 'nabpresenced_config', 'nabpresenced_phone', 'nabwarrend_config', 'nabwarrend_member', 'nabwarrend_human', 'nabwarrend_relay')" | grep -qx 10 ||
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
migrer() {
  docker run --rm --network "$reseau" --user "$(id -u):$(id -g)" -v "$depot":/src:ro \
    -e NABWEB_DATABASE="host=$1 user=pynab dbname=$2" "$RUST" "$binaire" migrate
}
schema() {
  docker exec "$1" pg_dump -U pynab --schema-only --no-owner --no-privileges \
    --exclude-table=nabz_migrations --exclude-table=nabmqttd_config --exclude-table=nabbookd_bookmark \
    --exclude-table=nabpodcastd_config --exclude-table=nabpodcastd_feed \
    --exclude-table=nabpodcastd_feed_id_seq --exclude-table=nabpresenced_config \
    --exclude-table=nabpresenced_phone --exclude-table=nabpresenced_phone_id_seq \
    --exclude-table='nabwarrend_*' "$2" | "$depot/nabz-rs/nabweb-rs/migrations/normaliser-schema.sh"
}
echo "== Schéma : nabweb-rs migrate contre la base de référence"
verifier_migrate "$base17" 17
verifier_migrate "$base" 15
verifier_migrate "$base13" 13

