#!/bin/sh
# Sauvegarde et restauration de bout en bout (nabzctl backup, nabzctl restore, nabzctl recover)
# contre un vrai PostgreSQL, 17 (Debian 13 Trixie, l'image de carte SD), 15 puis 13 (celui du
# lapin, Raspbian 11), dans Docker ; nabzctl et
# nabweb-rs compilés pour cette machine (./build.sh, x86_64). Rien n'est installé ni touché hors
# d'un dossier jetable : les chemins du lapin sont sous une RACINE de test (NABZCTL_RACINE),
# systemctl est le faux de tests/faux (il note ses appels), psql et pg_dump passent par
# docker exec.
#
#   nabz-rs/nabzctl/test-sauvegarde.sh
#
# Comme sur un lapin, l'administrateur de PostgreSQL ne joue que les instructions de nabzctl ; le
# dump est joué par un psql connecté en rôle pynab : avec PostgreSQL 17 et 15, par l'utilisateur
# système nabweb du conteneur et la règle « peer map=nabz » qu'install.sh écrit (un lapin
# installé par nabz) ; avec PostgreSQL 13, en « trust » (un lapin installé avec pynab).
#
# Pour chaque PostgreSQL : base pynab chargée depuis migrations/reference-pynab.sql (un lapin
# installé avec pynab) puis migrée par nabweb-rs migrate (un lapin sous nabz), et son dump
# « à la pynab_cli » (backup_pynab_db : pg_dump -F p -C -c --if-exists, avec propriétaires) ;
#  1. sauvegarde : archive en 0600, les seuls dossiers écrits par les services (pas les sons des
#     services, pas la cible d'un lien piégé), le manifeste ;
#  2. archive abîmée : refusée avant d'arrêter quoi que ce soit, rien ne change ;
#  3. nabweb-rs migrate en échec : tout revient (base, fichiers, réglages), services relancés ;
#  4. coupures (nabzctl tué par SIGKILL, comme par une panne de courant) après l'échange des
#     bases, puis entre deux dossiers : nabzctl recover remet tout comme avant ;
#  5. coupure pendant migrate (nabzctl tué par migrate), puis restauration relancée : tout est
#     rétabli, la base gardée à côté est celle d'avant la première tentative, et les services,
#     laissés arrêtés par la coupure, sont relancés ;
#  6. un service qui ne s'arrête pas : refus, rien ne change ;
#  7. coupure pendant le nettoyage (restauration faite) : nabzctl recover la finit ;
#  8. le dump de pynab_cli : base seule restaurée, adoptée par migrate, fichiers intacts ;
#  9. un dump piégé, qui contourne le filtre par du SQL dynamique : commentaire du témoin posé
#     sur la base en service, réglages de base et de rôle (lecture seule…) : la restauration
#     les efface, et nabzctl recover ne prend pas ce commentaire pour un témoin.
# Enfin, la migration d'un lapin de Raspbian 11 vers la carte Trixie (docs/installation.md) :
# nabzctl backup sur PostgreSQL 13 (données : comptes, réglages des services, téléphone de
# l'accueil, tags NFC, fichiers), puis nabzctl restore dans un PostgreSQL 17 neuf, préparé
# comme le fait install.sh (rôle et base pynab, règle peer, postgresql-nabz.conf, nabweb-rs
# migrate) : même base (pg_dump 17 des deux côtés), mêmes fichiers, migrate sans rien à faire,
# tables à pynab, et pynab peut toujours créer dans le schéma public (fermé à PUBLIC depuis
# PostgreSQL 15 : le propriétaire de la base y a droit par pg_database_owner).
# La base est comparée par un pg_dump complet (schéma et lignes) avant et après. Les
# conteneurs sont retirés avec leur volume (docker rm -fv), même après un échec. Les deux
# PostgreSQL écoutent sur 127.0.0.1 seulement (réseau de l'hôte : psql dans le conteneur et
# nabweb-rs sur l'hôte joignent la même adresse), sans mot de passe, le temps du test.
set -eu
# Les dossiers du lapin de test, comme ceux du lapin : modifiables par leur propriétaire seul.
umask 022
ici=$(cd "$(dirname "$0")" && pwd)
nabz_rs=$(dirname "$ici")
# Mêmes images que nabweb-rs/test-web.sh, épinglées dans ../epingles.sh : leur psql (17.12, 15.20,
# 13.23) connaît \restrict (17.6, 15.14 et 13.22 au moins).
# shellcheck source=SCRIPTDIR/../epingles.sh
. "$nabz_rs/epingles.sh"
reference=$nabz_rs/nabweb-rs/migrations/reference-pynab.sql
bin=$nabz_rs/target/x86_64-unknown-linux-gnu/debug
t=$(mktemp -d)
conteneurs=""

nettoyer() {
  for conteneur in $conteneurs; do docker rm -fv "$conteneur" >/dev/null 2>&1 || true; done
  rm -rf "$t"
}
trap nettoyer EXIT

echec() {
  echo "ÉCHEC : $*" >&2
  exit 1
}
ok() { echo "ok   $*"; }

echo "== nabzctl et nabweb-rs pour cette machine"
CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-4} "$nabz_rs/build.sh" build --locked -p nabzctl -p nabweb-rs \
  --target x86_64-unknown-linux-gnu

# Coupure de courant simulée pendant « nabweb-rs migrate » : tue nabzctl, son parent.
printf '#!/bin/sh\nkill -9 "$PPID"\nsleep 5\n' > "$t/coupure"
chmod 755 "$t/coupure"

# Les dossiers écrits par les services (noms avec espaces et accents), un son de service et une
# voix préparée (pas sauvegardés ; la voix reste en place à la restauration), un lien piégé vers
# un fichier hors des données, les réglages ; les services de nabz qui tournent et démarrent au
# boot (faux systemctl : actifs/, actives/).
lapin() {
  r=$1
  d=$r/opt/nabz/donnees
  mkdir -p "$d/nabchor/choreographies/nabchor" "$d/nabchor/etat" "$d/nabtags/etat" \
    "$d/nabpodcastd/sounds/nabpodcastd/episodes/Émission du soir" "$d/nabd/sounds" \
    "$d/nabmessagesd/sounds/nabmessagesd/received" "$d/nabwarrend/etat" "$r/etc/pynab" \
    "$d/nabbirthdayd/sounds/nabbirthdayd/voices" \
    "$r/opt/nabz" "$r/actifs" "$r/actives"
  echo 1.0.0 > "$r/opt/nabz/VERSION"
  echo '{"usages": {}}' > "$d/nabchor/etat/usages.json"
  printf 'chor\001\002' > "$d/nabchor/choreographies/nabchor/la danse.chor"
  echo '{"tags": [{"uid": "d0:02"}]}' > "$d/nabtags/etat/tags.json"
  head -c 300000 /dev/urandom > "$d/nabpodcastd/sounds/nabpodcastd/episodes/Émission du soir/épisode 1.mp3"
  echo son > "$d/nabd/sounds/bip.mp3"
  echo voix > "$d/nabbirthdayd/sounds/nabbirthdayd/voices/aa082c56eabbd094.mp3"
  # La clé de la Garenne (factice : 64 chiffres hexadécimaux), 0600 comme nabz l'écrit.
  (umask 077 && printf '%064d\n' 7 > "$d/nabwarrend/etat/nostr.key")
  echo "secret hors des données" > "$t/hors"
  ln -s "$t/hors" "$d/nabtags/etat/piege"
  echo cle-de-test-sauvegarde > "$r/etc/pynab/secret_key"
  echo '$argon2id$v=19$m=19456,t=2,p=1$c2Vs$ZW1wcmVpbnRl' > "$r/etc/pynab/nabweb-password"
  printf 'ap_name: Nabaztag-<nnn>\nap_password: motdepasse-essai\n' > "$r/etc/nabz-wifi.conf"
  for unite in nabd-rs.service nabz.service nabweb.socket; do
    touch "$r/actifs/$unite" "$r/actives/$unite"
  done
}

# Ce que la restauration doit rétablir : les dossiers écrits par les services et les réglages.
empreinte_fichiers() {
  (cd "$1" && find opt/nabz/donnees etc -path '*/nabd' -prune -o -type f -print | LC_ALL=C sort |
    while IFS= read -r f; do printf '%s %s\n' "$(sha256sum < "$f" | cut -c1-64)" "$f"; done)
}

# serveur VERSION IMAGE PORT ACCÈS [NOM] : un PostgreSQL jetable, le rôle et la base pynab
# créés comme par install.sh ; fixe c, admin, proprietaire, proprietaire_psql et
# proprietaire_dump. Avec ACCÈS « peer », la règle d'install.sh ; avec « trust », un lapin
# installé avec pynab.
serveur() {
  version=$1 image=$2 port=$3 acces=$4
  c=nabzctl-pg$version${5:+-$5}-$$
  docker run -d --name "$c" --network host -e POSTGRES_HOST_AUTH_METHOD=trust "$image" \
    -c port="$port" -c listen_addresses=127.0.0.1 >/dev/null
  conteneurs="$conteneurs $c"
  # L'administrateur de PostgreSQL, comme nabzctl le lance (NABZCTL_PSQL), la base dans
  # PGDATABASE.
  admin="docker exec -i -e PGDATABASE $c psql -h 127.0.0.1 -p $port -U postgres"
  until docker exec "$c" pg_isready -q -h 127.0.0.1 -p "$port" -U postgres 2>/dev/null; do
    [ "$(docker inspect -f '{{.State.Running}}' "$c")" = true ] ||
      echec "PostgreSQL $version ne démarre pas : $(docker logs --tail 3 "$c" 2>&1)"
    sleep 1
  done
  until $admin -X -q -d postgres -c 'SELECT 1' >/dev/null 2>&1; do sleep 1; done
  # Comme sur le lapin : rôle pynab, base pynab à lui (install.sh).
  $admin -X -q -v ON_ERROR_STOP=1 -d postgres -c "CREATE ROLE pynab LOGIN" \
    -c "CREATE DATABASE pynab OWNER pynab LC_COLLATE 'C' LC_CTYPE 'C' ENCODING 'UTF8' TEMPLATE template0"
  if [ "$acces" = peer ]; then
    # La règle d'install.sh, en tête de pg_hba.conf, et la carte nabz pour l'utilisateur nabweb.
    docker exec "$c" sh -euc '
      adduser -D -H nabweb
      f=/var/lib/postgresql/data
      { echo "local pynab,pynab_restore pynab peer map=nabz"; cat $f/pg_hba.conf; } > $f/pg_hba.nouveau
      mv $f/pg_hba.nouveau $f/pg_hba.conf
      echo "nabz nabweb pynab" >> $f/pg_ident.conf
      chown postgres:postgres $f/pg_hba.conf $f/pg_ident.conf
      su postgres -c "pg_ctl reload -D $f" >/dev/null'
    # Le propriétaire de la base : l'utilisateur nabweb, par la socket locale du conteneur.
    proprietaire="docker exec -i -u nabweb -e PGDATABASE -e PGUSER $c"
    proprietaire_psql="$proprietaire psql -p $port"
    proprietaire_dump="$proprietaire pg_dump -p $port"
    $proprietaire_psql -X -q -U pynab -d pynab -c 'SELECT 1' >/dev/null || echec "règle peer refusée"
    ! docker exec -i "$c" psql -X -q -p "$port" -U pynab -d pynab -c 'SELECT 1' >/dev/null 2>&1 ||
      echec "règle peer : root du conteneur accepté en pynab"
  else
    proprietaire="docker exec -i -e PGDATABASE -e PGUSER $c"
    proprietaire_psql="$proprietaire psql -h 127.0.0.1 -p $port"
    proprietaire_dump="$proprietaire pg_dump -h 127.0.0.1 -p $port"
  fi
}

essai() {
  version=$1
  r=$t/lapin$version
  echo "== PostgreSQL $version ($4)"
  serveur "$@"
  docker exec -i "$c" psql -X -q -v ON_ERROR_STOP=1 -h 127.0.0.1 -p "$port" -U pynab -d pynab \
    < "$reference" >/dev/null
  # Le dump d'un lapin sous pynab, tel que backup_pynab_db de pynab_cli le fait.
  docker exec "$c" pg_dump -h 127.0.0.1 -p "$port" -U postgres -F p -C -c --if-exists pynab \
    > "$t/pynab$version.db.sql"
  export NABWEB_DATABASE="host=127.0.0.1 port=$port user=pynab dbname=pynab"
  "$bin/nabweb-rs" migrate >/dev/null

  base() {
    docker exec "$c" pg_dump -h 127.0.0.1 -p "$port" -U postgres --no-owner --no-privileges "${1:-pynab}" |
      grep -v -e '^--' -e '^\\restrict' -e '^\\unrestrict' -e '^$'
  }
  sql() { $admin -X -q -t -A -d postgres -c "$1"; }
  bases() { sql "SELECT datname FROM pg_database WHERE datname LIKE 'pynab%' ORDER BY 1" | tr '\n' ' '; }
  temoin() { sql "SELECT shobj_description(oid, 'pg_database') FROM pg_database WHERE datname = 'pynab'"; }
  nabzctl() {
    NABZCTL_RACINE=$r NABZCTL_SYSTEMCTL="$ici/tests/faux/systemctl $r" NABZCTL_PSQL=$admin \
      NABZCTL_PSQL_OWNER=$proprietaire_psql NABZCTL_PG_DUMP=$proprietaire_dump \
      NABZCTL_MIGRATE=${MIGRATE:-$bin/nabweb-rs migrate} "$bin/nabzctl" "$@"
  }
  arrets() { cat "$r/appels" 2>/dev/null | grep -c '^stop ' || true; }
  services_relances() {
    for unite in nabd-rs.service nabz.service nabweb.socket; do
      [ -e "$r/actifs/$unite" ] || echec "$1 : $unite pas relancé"
    done
  }

  lapin "$r"
  # Un téléphone de l'accueil au retour à la maison (réglages), sans état.
  $admin -X -q -d pynab -c "INSERT INTO nabpresenced_phone (name, address) VALUES ('Alice', 'AA:BB:CC:DD:EE:01')"
  # Le mariage de la Garenne (1.17, migration 0022) : le couple, un rôle, une demande de la ligne,
  # un livret reçu, la lignée, un béguin (toutes les dates en millisecondes) ; sauvegardés et
  # restaurés avec le reste (la comparaison de toute la base).
  $admin -X -q -v ON_ERROR_STOP=1 -d pynab \
    -c "UPDATE nabwarrend_config SET family_name = 'des Carottes', family_name_at = 5, wed_at = 1800000000000, mastodon_wed_at = 1800000000000, family_name_request = 'du Trèfle', wed_at_request = 1800000000000" \
    -c "INSERT INTO nabwarrend_member (public_key, name, present, changed_at, role) VALUES (repeat('b', 64), 'Caramel', true, 5, 'spouse')" \
    -c "INSERT INTO nabwarrend_record (public_key, payload, signed_at) VALUES (repeat('b', 64), '{\"v\":1}', 1800000000000)" \
    -c "INSERT INTO nabwarrend_kin (relation, public_key, name, family_name, at) VALUES ('child', repeat('c', 64), 'Praline', 'des Carottes', 1800000000000)" \
    -c "INSERT INTO nabwarrend_crush (public_key, name, since, last_meadow) VALUES (repeat('d', 64), 'Noisette', 1809374400000, 1809374400000)"
  # Les cadavres exquis (1.25, migration 0033) : la ligne allumée, un prénom, une phrase tirée
  # d'avance et sa voix ; sauvegardés et restaurés avec le reste (les fichiers des voix, non : le
  # lapin les refait).
  $admin -X -q -v ON_ERROR_STOP=1 -d pynab \
    -c "UPDATE nabcadavred_config SET enabled = true, frequency = 3, styles = 'ad,fact'" \
    -c "INSERT INTO nabcadavred_name (name) VALUES ('Moustache')" \
    -c "INSERT INTO nabcadavred_phrase (text, language, style, name) VALUES ('Vends chapeau rayé, peu servi. S''adresser à Moustache.', 'fr', 'ad', 'Moustache')" \
    -c "INSERT INTO nabcadavred_voice (key) VALUES ('0123456789abcdef')"
  base > "$t/base-avant"
  empreinte_fichiers "$r" > "$t/fichiers-avant"

  # 1. Sauvegarde. Alice est là à cet instant : son état et ses heures ne vont pas dans l'archive.
  # L'historique de la pièce (1.12) non plus : la table, sans ses lignes.
  $admin -X -q -d pynab -c "UPDATE nabpresenced_phone SET state = 'present', state_at = now(), last_seen = now()"
  $admin -X -q -d pynab -c "INSERT INTO nabd_climate_reading (at, board_temperature, board_humidity) VALUES (now(), 30.4, 35)"
  nabzctl backup "$t/sauvegarde$version.tar.gz" > "$t/sortie" 2>&1 || echec "backup : $(cat "$t/sortie")"
  $admin -X -q -d pynab -c "UPDATE nabpresenced_phone SET state = 'unknown', state_at = NULL, last_seen = NULL"
  $admin -X -q -d pynab -c "DELETE FROM nabd_climate_reading"
  archive=$t/sauvegarde$version.tar.gz
  tar -xzOf "$archive" database/pynab.sql > "$t/dump-pieces"
  grep -q '^CREATE TABLE public.nabd_climate_reading' "$t/dump-pieces" ||
    echec "historique de la pièce : table absente de l'archive"
  ! grep -q '^COPY public.nabd_climate_reading' "$t/dump-pieces" ||
    echec "historique de la pièce : lignes dans l'archive"
  for ligne in "	Praline	des Carottes	" "	Noisette	" "	{\"v\":1}	1800000000000" "	1809374400000	1809374400000	"; do
    grep -qF "$ligne" "$t/dump-pieces" || echec "mariage : « $ligne » absent de l'archive"
  done
  for ligne in "	3	ad,fact	" "	Moustache" "	Vends chapeau rayé, peu servi. S'adresser à Moustache.	fr	ad	Moustache	" "0123456789abcdef	"; do
    grep -qF "$ligne" "$t/dump-pieces" || echec "cadavres exquis : « $ligne » absent de l'archive"
  done
  tar -xzOf "$archive" database/pynab.sql | grep -A1 '^COPY public.nabpresenced_phone' | tail -n 1 > "$t/telephone"
  grep -q "^[0-9]*	Alice	AA:BB:CC:DD:EE:01	ears-and-lights	unknown	\\\\N	\\\\N	f\$" "$t/telephone" ||
    echec "accueil au retour à la maison : état ou heures dans l'archive : $(cat "$t/telephone")"
  [ "$(stat -c %a "$archive")" = 600 ] || echec "archive pas en 0600"
  tar -tzf "$archive" > "$t/liste"
  [ "$(tail -n 1 "$t/liste")" = manifest.json ] || echec "manifeste pas en dernier"
  grep -qx database/pynab.sql "$t/liste" &&
    grep -qx "data/nabpodcastd/sounds/nabpodcastd/episodes/Émission du soir/épisode 1.mp3" "$t/liste" &&
    grep -qx "data/nabchor/choreographies/nabchor/la danse.chor" "$t/liste" &&
    grep -qx "data/nabwarrend/etat/nostr.key" "$t/liste" &&
    grep -qx settings/secret_key "$t/liste" && grep -qx settings/nabz-wifi.conf "$t/liste" ||
    echec "contenu de l'archive : $(cat "$t/liste")"
  ! grep -q -e piege -e bip.mp3 -e nabbirthdayd "$t/liste" ||
    echec "lien piégé, son de service ou voix préparée sauvegardés"
  ! tar -xzOf "$archive" | grep -q "secret hors des données" || echec "la cible du lien a été lue"
  grep -q "not saved: data/nabtags/etat/piege (symbolic link)" "$t/sortie" || echec "lien non signalé"
  [ "$(arrets)" = 0 ] || echec "la sauvegarde a arrêté des services"
  # La même archive sur la sortie standard (téléchargement de la page Système) : même contenu,
  # rien de laissé dans /var/backups.
  nabzctl backup - > "$t/flux$version.tar.gz" 2> "$t/sortie" || echec "backup - : $(cat "$t/sortie")"
  tar -tzf "$t/flux$version.tar.gz" | cmp -s - "$t/liste" || echec "backup - : contenu différent"
  [ -z "$(ls -A "$r/var/backups" 2>/dev/null)" ] || echec "backup - : restes dans /var/backups"
  ok "PostgreSQL $version : sauvegarde sur la sortie standard (même contenu, rien laissé)"
  ok "PostgreSQL $version : accueil au retour à la maison sauvegardé sans état ni heures"
  ok "PostgreSQL $version : sauvegarde (0600, dossiers écrits par les services seuls, sans les voix préparées, lien piégé ni suivi ni sauvegardé)"

  # Le lapin change après la sauvegarde : base, fichiers, réglages.
  $admin -X -q -v ON_ERROR_STOP=1 -d pynab -c "CREATE TABLE ajoutee (x integer)" \
    -c "UPDATE django_content_type SET model = 'change' WHERE id = 1" -c "DELETE FROM django_session"
  d=$r/opt/nabz/donnees
  echo change > "$d/nabchor/etat/usages.json"
  rm "$d/nabchor/choreographies/nabchor/la danse.chor"
  echo nouveau > "$d/nabtags/etat/nouveau.json"
  echo autre-cle > "$r/etc/pynab/secret_key"
  base > "$t/base-changee"
  empreinte_fichiers "$r" > "$t/fichiers-changee"
  ! cmp -s "$t/base-avant" "$t/base-changee" || echec "la base n'a pas changé"

  # pareil ÉTAT ESSAI : base et fichiers comme à ÉTAT (avant : la sauvegarde, changee : après
  # les changements), rien laissé à côté, pas de témoin.
  pareil() {
    base | diff -q - "$t/base-$1" >/dev/null || echec "$2 : la base n'est pas celle de l'état $1"
    empreinte_fichiers "$r" | diff -q - "$t/fichiers-$1" >/dev/null ||
      echec "$2 : les fichiers ne sont pas ceux de l'état $1"
    [ -z "$(find "$r" -name '*.nabzctl-*')" ] || echec "$2 : fichiers laissés à côté"
    [ -z "$(temoin)" ] || echec "$2 : témoin laissé sur la base"
    [ ! -e "$r/var/lib/nabzctl/restoration" ] || echec "$2 : fichier témoin laissé"
  }

  # 2. Archive abîmée : refusée avant tout arrêt.
  head -c "$(($(stat -c %s "$archive") - 100))" "$archive" > "$t/abimee.tar.gz"
  rm -f "$r/appels"
  if nabzctl restore --yes "$t/abimee.tar.gz" > "$t/sortie" 2>&1; then echec "archive abîmée acceptée"; fi
  [ "$(arrets)" = 0 ] || echec "archive abîmée : services arrêtés"
  pareil changee "archive abîmée"
  ok "PostgreSQL $version : archive abîmée refusée, rien de changé"

  # 3. nabweb-rs migrate en échec : tout revient.
  rm -f "$r/appels"
  if MIGRATE=false nabzctl restore --yes "$archive" > "$t/sortie" 2>&1; then echec "échec de migrate ignoré"; fi
  grep -q "everything was put back as it was" "$t/sortie" || echec "échec de migrate : $(cat "$t/sortie")"
  pareil changee "échec de migrate"
  services_relances "échec de migrate"
  [ "$(bases)" = "pynab " ] || echec "échec de migrate : bases $(bases)"
  ok "PostgreSQL $version : échec de migrate, base, fichiers et réglages revenus, services relancés"

  # 4. Coupures après l'échange des bases, puis entre deux dossiers : recover remet tout.
  for point in apres-l-echange-des-bases entre-deux-fichiers; do
    if NABZCTL_COUPURE=$point nabzctl restore --yes "$archive" > "$t/sortie" 2>&1; then
      echec "coupure $point : nabzctl a fini"
    fi
    case $(temoin) in
      "nabzctl: restoration not finished "?*) ;;
      *) echec "coupure $point : pas de témoin sur la base" ;;
    esac
    [ "$(stat -c %a "$r/var/lib/nabzctl/restoration")" = 600 ] ||
      echec "coupure $point : pas de fichier témoin en 0600"
    nabzctl recover > "$t/sortie" 2>&1 || echec "recover après $point : $(cat "$t/sortie")"
    grep -q "everything goes back as before it" "$t/sortie" || echec "recover après $point : $(cat "$t/sortie")"
    pareil changee "recover après $point"
    [ "$(bases)" = "pynab " ] || echec "recover après $point : bases $(bases)"
    services_relances "recover après $point"
  done
  ok "PostgreSQL $version : coupures après l'échange des bases et entre deux dossiers, recover remet tout"

  # 5. Coupure pendant migrate (bases et fichiers déjà échangés), puis restauration relancée.
  if MIGRATE=$t/coupure nabzctl restore --yes "$archive" > "$t/sortie" 2>&1; then echec "coupure : nabzctl a fini"; fi
  [ -n "$(find "$r" -name '*.nabzctl-old')" ] || echec "coupure trop tôt : rien d'échangé"
  [ ! -e "$r/actifs/nabz.service" ] || echec "coupure : services pas arrêtés"
  nabzctl restore --yes "$archive" > "$t/sortie" 2>&1 || echec "reprise : $(cat "$t/sortie")"
  grep -q "interrupted after the swap" "$t/sortie" || echec "reprise : coupure non signalée"
  pareil avant "reprise après coupure"
  [ "$(bases)" = "pynab pynab_before_restore " ] || echec "reprise : bases $(bases)"
  base pynab_before_restore | diff -q - "$t/base-changee" >/dev/null ||
    echec "reprise : la base gardée n'est pas celle d'avant la première tentative"
  services_relances "reprise après coupure"
  [ "$(cat "$r/etc/pynab/secret_key")" = cle-de-test-sauvegarde ] || echec "clé secrète pas restaurée"
  [ "$(stat -c %a "$r/etc/nabz-wifi.conf")" = 600 ] || echec "nabz-wifi.conf pas en 0600"
  [ "$(stat -c %a "$r/opt/nabz/donnees/nabwarrend/etat/nostr.key")" = 600 ] ||
    echec "clé de la Garenne pas en 0600"
  ok "PostgreSQL $version : coupure pendant migrate, puis restauration complète, base d'avant gardée, services relancés"

  # 6. Un service qui ne s'arrête pas.
  touch "$r/actifs/nabz.service"
  echo nabz.service > "$r/tenaces"
  echo change > "$d/nabchor/etat/usages.json"
  if nabzctl restore --yes "$archive" > "$t/sortie" 2>&1; then echec "service tenace ignoré"; fi
  grep -q "still active after systemctl stop: nabz.service" "$t/sortie" || echec "service tenace : $(cat "$t/sortie")"
  [ "$(cat "$d/nabchor/etat/usages.json")" = change ] || echec "service tenace : fichiers changés"
  [ "$(bases)" = "pynab pynab_before_restore " ] || echec "service tenace : bases $(bases)"
  rm "$r/tenaces"
  ok "PostgreSQL $version : service qui ne s'arrête pas, refus sans rien changer"

  # 7. Coupure pendant le nettoyage (témoin effacé, anciens dossiers pas tous retirés).
  if NABZCTL_COUPURE=pendant-le-nettoyage nabzctl restore --yes "$archive" > "$t/sortie" 2>&1; then
    echec "coupure pendant le nettoyage : nabzctl a fini"
  fi
  [ -n "$(find "$r" -name '*.nabzctl-old')" ] || echec "coupure pendant le nettoyage : rien à finir"
  nabzctl recover > "$t/sortie" 2>&1 || echec "recover après le nettoyage : $(cat "$t/sortie")"
  pareil avant "recover après le nettoyage"
  # La base gardée par la restauration d'avant, mise au rebut par l'échange, est supprimée.
  [ "$(bases)" = "pynab pynab_before_restore " ] || echec "recover après le nettoyage : bases $(bases)"
  services_relances "recover après le nettoyage"
  ok "PostgreSQL $version : coupure pendant le nettoyage, recover finit la restauration"

  # 8. Le dump de pynab_cli : la base seule, adoptée par migrate.
  echo garde > "$d/nabtags/etat/tags.json"
  nabzctl restore --yes "$t/pynab$version.db.sql" > "$t/sortie" 2>&1 || echec "dump de pynab_cli : $(cat "$t/sortie")"
  sql "SELECT 1" > /dev/null
  $admin -X -q -t -A -d pynab -c "SELECT count(*) FROM information_schema.tables WHERE table_name IN ('nabz_migrations', 'nabmqttd_config', 'nabpodcastd_feed')" |
    grep -qx 3 || echec "dump de pynab_cli : base pas migrée"
  [ "$($admin -X -q -t -A -d pynab -c "SELECT count(*) FROM pg_tables WHERE schemaname = 'public' AND tableowner <> 'pynab'")" = 0 ] ||
    echec "dump de pynab_cli : tables qui n'appartiennent pas à pynab"
  [ "$(cat "$d/nabtags/etat/tags.json")" = garde ] || echec "dump de pynab_cli : fichiers touchés"
  [ -z "$(temoin)" ] || echec "dump de pynab_cli : témoin laissé"
  ok "PostgreSQL $version : dump de pynab_cli restauré et adopté par migrate, tables à pynab, fichiers intacts"

  # 9. Un dump piégé : du SQL dynamique (hors de portée du filtre) pose un faux témoin sur la base
  # en service et des réglages qui survivraient à la restauration (lecture seule, délai d'une
  # milliseconde qui ferait échouer migrate).
  faux_temoin="nabzctl: restoration not finished 0123456789abcdef0123456789abcdef"
  { cat "$t/pynab$version.db.sql"
    echo "DO \$\$BEGIN"
    echo "EXECUTE 'COMMENT ON DATA'||'BASE pynab IS '||quote_literal('$faux_temoin');"
    echo "EXECUTE 'ALTER DATA'||'BASE pynab SET default_transaction_read_only = on';"
    echo "EXECUTE 'ALTER DATA'||'BASE pynab_restore SET default_transaction_read_only = on';"
    echo "EXECUTE 'ALTER RO'||'LE pynab IN DATA'||'BASE pynab_restore SET work_mem = ''64kB''';"
    echo "EXECUTE 'ALTER RO'||'LE pynab SET statement_timeout = 1';"
    echo "END\$\$;"
  } > "$t/piege$version.sql"
  nabzctl restore --yes "$t/piege$version.sql" > "$t/sortie" 2>&1 || echec "dump piégé : $(cat "$t/sortie")"
  # Le piège a bien joué : la base remplacée porte le faux témoin.
  [ "$(sql "SELECT shobj_description(oid, 'pg_database') FROM pg_database WHERE datname = 'pynab_before_restore'")" = "$faux_temoin" ] ||
    echec "dump piégé : le SQL dynamique n'a pas été joué"
  [ "$(sql "SELECT count(*) FROM pg_db_role_setting")" = 0 ] ||
    echec "dump piégé : réglages restés : $(sql "SELECT * FROM pg_db_role_setting")"
  [ -z "$(temoin)" ] || echec "dump piégé : commentaire resté sur la base"
  # Le même faux témoin, posé par le rôle pynab sur la base en service : recover n'y touche pas.
  base > "$t/base-piege"
  PGDATABASE=pynab PGUSER=pynab $proprietaire_psql -X -q -c "COMMENT ON DATABASE pynab IS '$faux_temoin'"
  [ "$(temoin)" = "$faux_temoin" ] || echec "faux témoin pas posé"
  nabzctl recover > "$t/sortie" 2>&1 || echec "recover sur un faux témoin : $(cat "$t/sortie")"
  grep -q "none is in progress" "$t/sortie" || echec "recover sur un faux témoin : $(cat "$t/sortie")"
  [ "$(bases)" = "pynab pynab_before_restore " ] || echec "recover sur un faux témoin : bases $(bases)"
  base | diff -q - "$t/base-piege" >/dev/null || echec "recover sur un faux témoin : base changée"
  ok "PostgreSQL $version : dump piégé (faux témoin, réglages), réglages effacés, faux témoin sans effet"

  docker rm -fv "$c" >/dev/null
}

# Migration d'un lapin de Raspbian 11 (PostgreSQL 13, installé avec pynab) vers la carte
# Trixie (PostgreSQL 17, installé par install.sh) : nabzctl backup sur l'ancien, nabzctl
# restore sur le neuf.
migration_13_vers_17() {
  echo "== Migration : sauvegarde sous PostgreSQL 13, restauration sous PostgreSQL 17"
  # L'ancien lapin : base de référence migrée, des données dans chaque sorte de table.
  r=$t/ancien
  serveur 13 "$IMAGE_POSTGRES_13" $((61001 + $$ % 2000)) trust ancien
  ancien=$c port13=$port
  docker exec -i "$c" psql -X -q -v ON_ERROR_STOP=1 -h 127.0.0.1 -p "$port" -U pynab -d pynab \
    < "$reference" >/dev/null
  NABWEB_DATABASE="host=127.0.0.1 port=$port user=pynab dbname=pynab" "$bin/nabweb-rs" migrate >/dev/null
  lapin "$r"
  $admin -X -q -v ON_ERROR_STOP=1 -d pynab \
    -c "INSERT INTO nabpresenced_phone (name, address) VALUES ('Bob', 'AA:BB:CC:DD:EE:02')" \
    -c "INSERT INTO nabmqttd_config (id, enabled, host, username, password)
        VALUES (1, true, 'mqtt.example.org', 'bob', 'secret-essai')
        ON CONFLICT (id) DO UPDATE SET enabled = true, host = 'mqtt.example.org', username = 'bob'"
  nabzctl backup "$t/migration.tar.gz" > "$t/sortie" 2>&1 || echec "backup sous 13 : $(cat "$t/sortie")"
  ok "PostgreSQL 13 : sauvegarde de l'ancien lapin"

  # Le lapin neuf : PostgreSQL 17 réglé par postgresql-nabz.conf (refusé au démarrage si un
  # paramètre est inconnu), rôle et base comme install.sh, règle peer, nabweb-rs migrate.
  r=$t/neuf
  serveur 17 "$IMAGE_POSTGRES_17" $((63001 + $$ % 2000)) peer neuf
  neuf=$c port17=$port
  docker cp "$nabz_rs/paquet/postgresql-nabz.conf" "$c:/var/lib/postgresql/data/nabz.conf"
  docker exec "$c" sh -euc '
    f=/var/lib/postgresql/data
    chown postgres:postgres $f/nabz.conf
    echo "include = '"'"'nabz.conf'"'"'" >> $f/postgresql.conf'
  docker restart "$c" >/dev/null
  until $admin -X -q -d postgres -c 'SELECT 1' >/dev/null 2>&1; do
    [ "$(docker inspect -f '{{.State.Running}}' "$c")" = true ] ||
      echec "PostgreSQL 17 refuse postgresql-nabz.conf : $(docker logs --tail 5 "$c" 2>&1)"
    sleep 1
  done
  [ "$($admin -X -q -t -A -d postgres -c 'SHOW wal_level')" = minimal ] &&
    [ "$($admin -X -q -t -A -d postgres -c 'SHOW shared_buffers')" = 16MB ] ||
    echec "PostgreSQL 17 : postgresql-nabz.conf pas appliqué"
  [ -z "$($admin -X -q -t -A -d postgres -c "SELECT name FROM pg_file_settings WHERE error IS NOT NULL AND sourcefile LIKE '%/nabz.conf'")" ] ||
    echec "PostgreSQL 17 : paramètre refusé dans postgresql-nabz.conf"
  # Et chacun de ses réglages bien pris (pas remplacé par un autre fichier).
  [ "$($admin -X -q -t -A -d postgres -c "SELECT count(*) FROM pg_file_settings WHERE sourcefile LIKE '%/nabz.conf' AND NOT applied")" = 0 ] ||
    echec "PostgreSQL 17 : réglage de postgresql-nabz.conf pas appliqué"
  ok "PostgreSQL 17 : postgresql-nabz.conf accepté et appliqué"
  NABWEB_DATABASE="host=127.0.0.1 port=$port user=pynab dbname=pynab" "$bin/nabweb-rs" migrate >/dev/null
  lapin "$r"
  echo autre > "$r/etc/pynab/secret_key"
  echo '{"tags": []}' > "$r/opt/nabz/donnees/nabtags/etat/tags.json"
  export NABWEB_DATABASE="host=127.0.0.1 port=$port user=pynab dbname=pynab"
  nabzctl restore --yes "$t/migration.tar.gz" > "$t/sortie" 2>&1 || echec "restore sous 17 : $(cat "$t/sortie")"

  # La même base, vue par le même pg_dump (celui de 17, qui lit aussi 13).
  dump17() {
    docker exec "$neuf" pg_dump -h 127.0.0.1 -p "$1" -U postgres --no-owner --no-privileges pynab |
      grep -v -e '^--' -e '^\\restrict' -e '^\\unrestrict' -e '^$'
  }
  dump17 "$port13" > "$t/base-13"
  dump17 "$port17" > "$t/base-17"
  diff -u "$t/base-13" "$t/base-17" > "$t/diff-bases" || echec "bases différentes : $(head -n 40 "$t/diff-bases")"
  grep -q "Bob" "$t/base-17" && grep -q "mqtt.example.org" "$t/base-17" || echec "données absentes après restore"
  empreinte_fichiers "$t/ancien" > "$t/fichiers-13"
  empreinte_fichiers "$t/neuf" > "$t/fichiers-17"
  diff -u "$t/fichiers-13" "$t/fichiers-17" || echec "fichiers différents après restore"
  ok "PostgreSQL 17 : restore de la sauvegarde de 13, base et fichiers identiques"
  "$bin/nabweb-rs" migrate | grep -qx "Database up to date." || echec "nabweb-rs migrate après restore : pas à jour"
  [ "$($admin -X -q -t -A -d pynab -c "SELECT count(*) FROM pg_tables WHERE schemaname = 'public' AND tableowner <> 'pynab'")" = 0 ] ||
    echec "restore sous 17 : tables qui n'appartiennent pas à pynab"
  PGDATABASE=pynab PGUSER=pynab $proprietaire_psql -X -q -v ON_ERROR_STOP=1 \
    -c "CREATE TABLE essai_droits (x integer)" -c "DROP TABLE essai_droits" ||
    echec "restore sous 17 : pynab ne peut plus créer dans le schéma public"
  [ "$(PGDATABASE=pynab PGUSER=pynab $proprietaire_psql -X -q -t -A -c "SELECT count(*) FROM nabpresenced_phone WHERE name = 'Bob'")" = 1 ] ||
    echec "restore sous 17 : pynab (peer) ne lit pas ses tables"
  ok "PostgreSQL 17 : nabweb-rs migrate sans rien à faire, tables à pynab, pynab crée dans public"
  docker rm -fv "$ancien" "$neuf" >/dev/null
}

# Ports hors de la plage des ports éphémères de Linux (32768-60999), où un client de la
# machine peut déjà en tenir un.
essai 17 "$IMAGE_POSTGRES_17" $((10000 + $$ % 5000)) peer
essai 15 "$IMAGE_POSTGRES_15" $((15000 + $$ % 5000)) peer
essai 13 "$IMAGE_POSTGRES_13" $((20000 + $$ % 5000)) trust
migration_13_vers_17
echo "Sauvegarde et restauration : tout est vert."
