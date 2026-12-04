#!/bin/sh
# Régénère la base de départ des migrations de nabweb-rs à partir des migrations Django du
# dépôt, de façon reproductible (Docker, images épinglées, rien d'installé) :
#  1. PostgreSQL vide, « manage.py migrate » (Python et Django dans une image jetable) ;
#  2. 0001_django.sql : « pg_dump --schema-only » de cette base, normalisé ;
#  3. django_migrations.txt : les migrations Django appliquées (application et nom), celles
#     qu'une base existante doit avoir pour être adoptée (src/migrate.rs).
#
#   nabz-rs/nabweb-rs/migrations/reference-django.sh
#
# À relancer seulement si les migrations Django changent ; test-web.sh vérifie que le schéma
# créé par nabweb-rs migrate est bien celui de Django.
set -eu
POSTGRES=postgres:15-alpine@sha256:e18480a22d6e48f4d816a6696769b1ec09ac73a824c5649e49c7d8b684913f3d
PYTHON=python:3.9-slim@sha256:2d97f6910b16bd338d3060f261f53f144965f755599aab1acda1e13cf1731b1b
ici=$(cd "$(dirname "$0")" && pwd)
depot=$(cd "$ici/../../.." && pwd)
reseau=nabweb-schema-$$
base=nabweb-schema-pg-$$

nettoyer() {
  docker rm -f "$base" >/dev/null 2>&1 || true
  docker network rm "$reseau" >/dev/null 2>&1 || true
}
trap nettoyer EXIT

docker network create "$reseau" >/dev/null
docker run -d --name "$base" --network "$reseau" \
  -e POSTGRES_USER=pynab -e POSTGRES_HOST_AUTH_METHOD=trust "$POSTGRES" >/dev/null
until docker exec "$base" pg_isready -q -U pynab 2>/dev/null; do sleep 1; done
# Le dépôt en lecture seule ; Django travaille sur une copie sans le Rust.
docker run --rm --network "$reseau" -e PGHOST="$base" -e PGUSER=pynab -e PGDATABASE=pynab \
  -e PYTHONDONTWRITEBYTECODE=1 -v "$depot":/depot:ro "$PYTHON" sh -eu -c '
    mkdir /src && cd /depot && tar --exclude=./.git --exclude=./nabz-rs -cf - . | tar -C /src -xf -
    cd /src && pip install -q --no-cache-dir -r requirements.txt >/dev/null 2>&1
    python manage.py migrate -v 0'
{
  echo "-- Base de départ : le schéma créé par les migrations Django du dépôt (pg_dump --schema-only"
  echo "-- normalisé), produit par reference-django.sh. Ne pas modifier à la main : les changements"
  echo "-- du schéma vont dans les migrations suivantes (0002_…)."
  docker exec "$base" pg_dump -U pynab --schema-only --no-owner --no-privileges pynab |
    "$ici/normaliser-schema.sh"
} > "$ici/0001_django.sql"
docker exec "$base" psql -U pynab -At -F ' ' \
  -c "SELECT app, name FROM django_migrations ORDER BY app, name" pynab > "$ici/django_migrations.txt"
echo "$ici/0001_django.sql : $(grep -c '^CREATE TABLE' "$ici/0001_django.sql") tables"
echo "$ici/django_migrations.txt : $(wc -l < "$ici/django_migrations.txt") migrations"
