#!/bin/sh
# Ne garde d'un « pg_dump --schema-only --no-owner --no-privileges » que la description du
# schéma : sans les commentaires, les réglages de session, les lignes \restrict (clé tirée au
# hasard par pg_dump à chaque appel) ni les lignes vides. Lit l'entrée standard.
# Employé par reference-django.sh (base de départ) et test-web.sh (comparaison des schémas).
exec sed -e '/^--/d' -e '/^SET /d' -e '/^SELECT pg_catalog.set_config/d' \
  -e '/^\\restrict /d' -e '/^\\unrestrict /d' -e '/^$/d'
