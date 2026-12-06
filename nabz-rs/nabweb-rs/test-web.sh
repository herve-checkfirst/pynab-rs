#!/bin/sh
# Tests de nabweb-rs avec une base, dans Docker (rien n'est installé sur la machine) :
#  1. PostgreSQL jetable, schéma créé par les migrations Django du dépôt ;
#  2. tests Rust qui demandent la base (marqués #[ignore] : `cargo test --workspace` les saute),
#     ceux de nabweb-rs et ceux de nabz dont le nom contient `postgres` (signets, podcasts) ;
#  3. schéma, sur PostgreSQL 15 et sur PostgreSQL 13 (celui du lapin, Raspbian 11) :
#     `nabweb-rs migrate` sur une base vide doit donner le schéma de Django (pg_dump normalisés
#     identiques), puis n'avoir plus rien à faire ; la base faite par Django doit être adoptée
#     sans être touchée.
# Django ne sert plus qu'à créer la base de référence (un lapin installé avec pynab) : la
# comparaison des pages avec Django (parite.py) est retirée depuis la 0.1.2, l'interface
# évoluant librement.
#
#   nabz-rs/nabweb-rs/test-web.sh
#
# La copie de travail est testée telle quelle (pas besoin de committer). Les images sont
# épinglées par empreinte : PostgreSQL et Python comme dans migrations/reference-django.sh,
# Rust comme dans build.sh. Aucun service réel n'est touché : les tests Rust ont leurs faux
# nabd, sans systemd.
set -eu
ALPINE=alpine:3.20@sha256:d9e853e87e55526f6b2917df91a2115c36dd7c696a35be12163d44e6e2a4b6bc
POSTGRES=postgres:15-alpine@sha256:e18480a22d6e48f4d816a6696769b1ec09ac73a824c5649e49c7d8b684913f3d
# La version du lapin (Raspbian 11) : le schéma y est joué aussi.
POSTGRES13=postgres:13-alpine@sha256:fb9065b6e3e213bdc07edd372a5b2a26245840b7fb65d1fd8b6700106d51805c
PYTHON=python:3.9-slim@sha256:2d97f6910b16bd338d3060f261f53f144965f755599aab1acda1e13cf1731b1b
RUST=ghcr.io/rust-cross/rust-musl-cross@sha256:90fc4876d17c21346e55dfd4a344924b72c3bb38380749647461cd9595174789
depot=$(cd "$(dirname "$0")/../.." && pwd)
travail=$(mktemp -d /tmp/nabweb-tests.XXXXXX)
# Les schémas comparés (hors de $travail, qui appartient à root dans le conteneur).
schemas=$(mktemp -d /tmp/nabweb-schemas.XXXXXX)
reseau=nabweb-tests-$$
base=nabweb-pg-$$
base13=nabweb-pg13-$$
django=nabweb-django-$$
connexion="host=$base user=pynab dbname=pynab"

nettoyer() {
  docker rm -f "$base" "$base13" "$django" >/dev/null 2>&1 || true
  docker network rm "$reseau" >/dev/null 2>&1 || true
  # Les fichiers créés dans le conteneur de Django appartiennent à root.
  docker run --rm -v "$travail":/t "$ALPINE" sh -c 'rm -rf /t/* /t/.[!.]*' >/dev/null 2>&1 || true
  rmdir "$travail" 2>/dev/null || true
  rm -rf "$schemas"
}
trap nettoyer EXIT

echec() {
  echo "ÉCHEC : $*"
  exit 1
}

# Django travaille sur une copie (il y compile ses traductions), sans le Rust.
tar -C "$depot" --exclude=./.git --exclude=./nabz-rs -cf - . | tar -C "$travail" -xf -
# Les traductions des applications sont dans nabweb-rs (locale/<app>/) : rendues à Django.
for catalogue in "$depot"/nabz-rs/nabweb-rs/locale/nab*/; do
  application=$(basename "$catalogue")
  [ -d "$travail/$application" ] && cp -R "$catalogue" "$travail/$application/locale"
done
mkdir "$travail/conf"
echo "Europe/Paris" > "$travail/conf/timezone"
echo "cle-du-banc-de-test-jamais-celle-d-un-lapin" > "$travail/conf/secret_key"

echo "== PostgreSQL et schéma (migrations Django)"
docker network create "$reseau" >/dev/null
docker run -d --name "$base" --network "$reseau" \
  -e POSTGRES_USER=pynab -e POSTGRES_HOST_AUTH_METHOD=trust "$POSTGRES" >/dev/null
docker run -d --name "$base13" --network "$reseau" \
  -e POSTGRES_USER=pynab -e POSTGRES_HOST_AUTH_METHOD=trust "$POSTGRES13" >/dev/null
for serveur in "$base" "$base13"; do
  until docker exec "$serveur" pg_isready -q -U pynab 2>/dev/null; do sleep 1; done
done
docker run -d --name "$django" --network "$reseau" \
  -e PGHOST="$base" -e PGUSER=pynab -e PGDATABASE=pynab -e PYTHONDONTWRITEBYTECODE=1 \
  -e NABWEB_SECRET_KEY_FILE=/src/conf/secret_key \
  -v "$travail":/src -v "$travail/conf/timezone":/etc/timezone:ro -v "$depot":/depot:ro -w /src \
  "$PYTHON" sleep infinity >/dev/null
# sudo : les actions privilégiées des pages (refusées ici, sans règle) ; gettext : les
# traductions de Django. La base pynab est créée par Django sur les deux PostgreSQL.
docker exec -e DEBIAN_FRONTEND=noninteractive "$django" sh -ec '
  apt-get update -qq && apt-get install -y -qq --no-install-recommends gettext sudo >/dev/null
  pip install -q --no-cache-dir -r requirements.txt >/dev/null 2>&1 && pip check >/dev/null
  python manage.py compilemessages -l fr_FR >/dev/null && python manage.py migrate -v 0
  PGHOST='"$base13"' python manage.py migrate -v 0
  chown -R root:root /src'

echo "== Tests Rust (avec la base)"
cargo() {
  docker run --rm --network "$reseau" --user "$(id -u):$(id -g)" \
    -e CARGO_HOME=/cargo -e CARGO_BUILD_JOBS -e NABWEB_TEST_DATABASE="$connexion" \
    -v nabz-cargo:/cargo -v "$depot":/src -v "$travail/conf":/conf -w /src/nabz-rs \
    "$RUST" "$@"
}
cargo cargo test -p nabweb-rs --target x86_64-unknown-linux-gnu -- --include-ignored --test-threads=1
cargo cargo test -p nabz --target x86_64-unknown-linux-gnu -- --ignored --test-threads=1 postgres
cargo cargo build -p nabweb-rs --target x86_64-unknown-linux-gnu
binaire=/depot/nabz-rs/target/x86_64-unknown-linux-gnu/debug/nabweb-rs

# verifier_migrate SERVEUR VERSION : sur ce PostgreSQL, où Django a créé la base pynab,
# nabweb-rs migrate crée le schéma de Django sur une base vide, puis n'a plus rien à faire ;
# il adopte la base de Django sans toucher à son schéma, n'y ajoute que les tables propres à
# nabz (0002_mqtt…, hors de la comparaison), puis n'a plus rien à faire.
verifier_migrate() {
  serveur=$1
  version=$2
  docker exec "$serveur" createdb -U pynab nabz_schema
  migrer "$serveur" nabz_schema | grep -qx "Migrations applied: django, mqtt, bookmarks, podcasts" ||
    echec "PostgreSQL $version : nabweb-rs migrate sur une base vide"
  migrer "$serveur" nabz_schema | grep -qx "Database up to date." ||
    echec "PostgreSQL $version : base neuve pas à jour après nabweb-rs migrate"
  schema "$serveur" pynab > "$schemas/django-$version.sql"
  schema "$serveur" nabz_schema > "$schemas/nabweb-rs-$version.sql"
  diff -u "$schemas/django-$version.sql" "$schemas/nabweb-rs-$version.sql" ||
    echec "PostgreSQL $version : le schéma de nabweb-rs migrate n'est pas celui de Django" \
      "(reference-django.sh ?)"
  echo "ok   PostgreSQL $version : même schéma que Django" \
    "($(grep -c '^CREATE TABLE' "$schemas/django-$version.sql") tables), puis à jour"
  # La base de Django, comme celle d'un lapin : adoptée, schéma inchangé, puis rien à faire.
  migrer "$serveur" pynab > "$schemas/adoption-$version.txt"
  grep -q "^Django database adopted" "$schemas/adoption-$version.txt" &&
    grep -qx "Migrations applied: mqtt, bookmarks, podcasts" "$schemas/adoption-$version.txt" ||
    echec "PostgreSQL $version : base de Django pas adoptée, ou migrations de nabz pas appliquées"
  schema "$serveur" pynab | diff -q - "$schemas/django-$version.sql" >/dev/null ||
    echec "PostgreSQL $version : l'adoption a changé le schéma de Django"
  for base_migree in pynab nabz_schema; do
    docker exec "$serveur" psql -U pynab -d "$base_migree" -tAc \
      "SELECT count(*) FROM information_schema.tables WHERE table_name IN ('nabmqttd_config', 'nabbookd_bookmark', 'nabpodcastd_config', 'nabpodcastd_feed')" | grep -qx 4 ||
      echec "PostgreSQL $version : tables de nabz absentes de $base_migree"
  done
  migrer "$serveur" pynab | grep -qx "Database up to date." ||
    echec "PostgreSQL $version : base adoptée pas à jour"
  echo "ok   PostgreSQL $version : base de Django adoptée sans changement, migrations de nabz appliquées, puis à jour"
}
migrer() {
  docker exec "$django" env NABWEB_DATABASE="host=$1 user=pynab dbname=$2" "$binaire" migrate
}
schema() {
  docker exec "$1" pg_dump -U pynab --schema-only --no-owner --no-privileges \
    --exclude-table=nabz_migrations --exclude-table=nabmqttd_config --exclude-table=nabbookd_bookmark \
    --exclude-table=nabpodcastd_config --exclude-table=nabpodcastd_feed \
    --exclude-table=nabpodcastd_feed_id_seq "$2" | "$depot/nabz-rs/nabweb-rs/migrations/normaliser-schema.sh"
}
echo "== Schéma : nabweb-rs migrate contre les migrations Django"
verifier_migrate "$base" 15
verifier_migrate "$base13" 13

