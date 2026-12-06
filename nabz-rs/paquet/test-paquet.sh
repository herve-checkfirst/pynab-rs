#!/bin/sh
# Essai à blanc de la publication, de la mise à jour et du retrait de Python, dans Docker (rien
# sur la machine, ni réseau ni systemd) : fabriquer-paquet.sh avec de faux binaires et une clé
# de signature jetable, une fausse forge (faux curl qui sert https://forge.test/ depuis un
# dossier), puis nabz-upgrade sur une arborescence jetable (RACINE), systemctl, nginx, visudo
# et psql remplacés par des scripts qui notent leurs appels :
#  - comparaison des versions ; archive reproductible, avec la clé publique ;
#  - verifier, et la lecture du JSON des releases (GitHub, Forgejo compact, texte piégé,
#    étiquettes) ; HTTPS imposé ;
#  - installer : sauvegarde (0600, deux gardées), installation, migrate, ordre des
#    redémarrages, règle sudo du volume selon l'outil ;
#  - nabz-wifi : fichiers posés, /etc/nabz-wifi.conf posée si absente et jamais écrasée,
#    redémarré (en dernier) et contrôlé seulement s'il est activé, jamais de bascule depuis
#    comitup, retour arrière (avec ou sans configuration d'avant) ;
#  - signature (vérifiée par le nabweb-rs installé, simulé avec OpenSSL 3) : absente, d'une
#    autre clé, SHA256SUMS changé après signature, nabweb-rs installé trop ancien ou absent ;
#  - archives refusées avant toute installation : somme fausse, absente, tronquée, mauvaise
#    VERSION, mauvais dossier, lien symbolique, « .. » ;
#  - retour arrière : services en panne, redémarrages en boucle, interface qui ne répond pas,
#    migrate, visudo ou nginx -t qui refusent ;
#  - interruptions : installation tuée en cours (reprise au lancement suivant et au
#    démarrage), SIGTERM pendant le téléchargement et pendant l'installation, deux mises à
#    jour à la fois ;
#  - modèle des commandes vocales facultatif : paquet sans modèle, mise à jour et retour
#    arrière qui gardent le modèle installé ;
#  - retrait-python.sh à blanc (comitup-callback.sh gardé si nabz-wifi l'appelle) ;
#  - export-public.sh : un .chor binaire avec un motif interdit fait échouer l'export.
#
#   nabz-rs/paquet/test-paquet.sh
set -eu
if [ "${1:-}" != --dedans ]; then
  cd "$(dirname "$0")"
  # Même image que nabz-rs/build.sh (openssl, flock, git, strings, visudo s'y trouvent).
  IMAGE=ghcr.io/rust-cross/rust-musl-cross@sha256:90fc4876d17c21346e55dfd4a344924b72c3bb38380749647461cd9595174789
  depot=$(cd ../.. && pwd)
  exec docker run --rm -v "$depot":/depot:ro "$IMAGE" sh -eu /depot/nabz-rs/paquet/test-paquet.sh --dedans
fi

# ---- Dans le conteneur.
for outil in openssl flock git strings pkill; do
  command -v "$outil" >/dev/null || { echo "$outil absent de l'image" >&2; exit 1; }
done
P=/depot/nabz-rs/paquet
up=$P/nabz-upgrade
t=$(mktemp -d)
cd "$t"
reussis=0
verifie() { if eval "$1"; then reussis=$((reussis + 1)); echo "ok   $2"; else echo "ÉCHEC $2"; exit 1; fi; }
refuse() { if eval "$1"; then echo "ÉCHEC $2"; exit 1; else reussis=$((reussis + 1)); echo "ok   $2"; fi; }

# Comparaison des versions.
verifie "$up comparer 0.2.0 0.1.0" "0.2.0 > 0.1.0"
verifie "$up comparer 0.10.0 0.9.0" "0.10.0 > 0.9.0 (nombres, pas texte)"
verifie "$up comparer 1.0.0 0.99.99" "1.0.0 > 0.99.99"
verifie "$up comparer 0.08.1 0.8.0" "zéros en tête : 0.08.1 > 0.8.0"
refuse "$up comparer 0.2.0 0.2.0" "0.2.0 pas > 0.2.0"
refuse "$up comparer 0.1.9 0.2.0" "0.1.9 pas > 0.2.0"
refuse "$up comparer 1.2 1.1.0" "version à deux nombres refusée"
refuse "$up comparer 1.2.3-rc1 1.1.0" "suffixe refusé"
refuse "$up comparer \"\" 1.1.0" "version vide refusée"
refuse "$up >/dev/null 2>&1" "sans commande : refus"
verifie "$up 2>&1 | grep -q \"installer\"" "aide : installer cité"

# Clés de signature jetables : la bonne et une autre.
openssl genpkey -algorithm ed25519 -out cle.pem 2>/dev/null
openssl pkey -in cle.pem -pubout -out cle.pub
openssl genpkey -algorithm ed25519 -out autre.pem 2>/dev/null

# Une archive 0.2.0 avec de faux binaires (nabweb-rs note ses appels ; migrate échoue si
# « migrate-en-panne » existe, est lent si « migrate-lent » existe).
mkdir binaires
for b in nabz nabd-rs nabz-kws nabz-wifi; do printf '#!/bin/sh\necho %s 0.2.0\n' $b > binaires/$b; done
cat > binaires/nabweb-rs <<'FIN'
#!/bin/sh
if [ "$1" = verify-signature ]; then
  openssl pkeyutl -verify -pubin -inkey "$2" -rawin -in "$3" -sigfile "$4" >/dev/null 2>&1 || exit 1
  exit 0
fi
echo "$@" >> "$RACINE/appels"
if [ -e "$RACINE/migrate-lent" ]; then
  echo $$ > "$RACINE/migrate.pid"
  exec sleep 60
fi
[ ! -e "$RACINE/migrate-en-panne" ]
FIN
chmod 755 binaires/*
fabriquer() {
  SANS_DONNEES=1 SOURCE_DATE_EPOCH=0 CLE_PUBLIQUE=$t/cle.pub "$P/fabriquer-paquet.sh" 0.2.0 binaires forge >/dev/null
}
refuse "SANS_DONNEES=1 CLE_PUBLIQUE=$t/absente $P/fabriquer-paquet.sh 0.2.0 binaires essai 2>sortie" \
  "fabriquer sans clé publique : refus"
verifie "grep -q \"clé publique absente : voir README, Signature\" sortie" "message de la clé absente"
mv binaires/nabz-wifi nabz-wifi.ecarte
refuse "SANS_DONNEES=1 CLE_PUBLIQUE=$t/cle.pub $P/fabriquer-paquet.sh 0.2.0 binaires essai 2>sortie" \
  "fabriquer sans le binaire nabz-wifi : refus"
verifie "grep -q \"binaire absent : binaires/nabz-wifi\" sortie" "message du binaire absent"
mv nabz-wifi.ecarte binaires/nabz-wifi
fabriquer
archive=forge/nabz-0.2.0-armv6.tar.gz
verifie "[ -f $archive ] && grep -q \"  nabz-0.2.0-armv6.tar.gz\$\" forge/SHA256SUMS" "archive et SHA256SUMS"
contenu() { tar -tzf $archive | grep -qx "nabz-0.2.0/$1"; }
verifie "contenu share/nabweb/static/nabweb/nabz/nabz.css" "statiques dans l archive"
verifie "contenu SHA256SUMS" "sommes du contenu"
verifie "contenu share/nabz-upgrade/signature-versions.pub" "clé publique dans l archive"
verifie "contenu systemd/nabz-upgrade-reprise.service && ! tar -tzf $archive | grep -q nabweb-boot" \
  "unité de reprise (plus de nabweb-boot)"
verifie "contenu install.sh && contenu retrait-python.sh && contenu installer-paquet.sh && contenu postgresql-nabz.conf" \
  "scripts d installation dans l archive"
verifie "contenu sudoers/nabweb-volume" "règle sudo du volume à part"
verifie "contenu share/kws/kws.onnx && contenu share/kws/kws.json" "modèle des commandes vocales dans l archive"
verifie "contenu bin/nabz-wifi && contenu systemd/nabz-wifi.service && contenu share/nabz-wifi/bascule.sh && contenu share/nabz-wifi/nabz-wifi.conf" \
  "nabz-wifi dans l archive : binaire, unité, bascule.sh, configuration"
verifie "tar -tzvf $archive nabz-0.2.0/share/nabz-wifi/bascule.sh | grep -q '^-rwxr-xr-x'" "bascule.sh exécutable dans l archive"
verifie "contenu pynab/nabweatherd/sounds/nabweatherd/no-data-error.mp3 && contenu pynab/nabairqualityd/sounds/de_DE/nabairqualityd/no-data-error.mp3" \
  "sons ajoutés (sons-paquet.txt) dans l archive"
for chemin in ../etc/passwd nabweatherd/sounds/../../etc/x.mp3 nabweatherd/sounds/absent.mp3 nabweatherd/sounds/x.wav; do
  echo "$chemin" > sons-refuses.txt
  refuse "SONS_PAQUET=$t/sons-refuses.txt SANS_DONNEES=1 CLE_PUBLIQUE=$t/cle.pub $P/fabriquer-paquet.sh 0.2.0 binaires essai 2>sortie" \
    "sons-paquet.txt : $chemin refusé"
done
deballe=$t/deballe
mkdir "$deballe" && tar -C "$deballe" -xzf $archive
"$deballe/nabz-0.2.0/installer-paquet.sh" --liste "$deballe/nabz-0.2.0" > liste
verifie "grep -qx /opt/nabz/bin/nabz-wifi liste && grep -qx /etc/systemd/system/nabz-wifi.service liste && grep -qx /opt/nabz/share/nabz-wifi liste && grep -qx /etc/nabz-wifi.conf liste" \
  "installer-paquet.sh --liste : les chemins de nabz-wifi"
verifie "grep -qx /opt/nabz/share/kws liste" "installer-paquet.sh --liste : le modèle, quand il y est"
verifie "grep -qx /opt/pynab/nabweatherd/sounds/de_DE/nabweatherd/no-data-error.mp3 liste" \
  "installer-paquet.sh --liste : les sons ajoutés (sauvegardés, retirés au retour)"
rm -rf "$deballe"
verifie "sh -n $P/install.sh" "syntaxe de install.sh"
cp $archive premiere.tar.gz
fabriquer
verifie "cmp -s premiere.tar.gz $archive" "archive reproductible"
rm premiere.tar.gz
cp -R forge forge.ref

# Fausse forge : ce que sert le faux curl.
export FORGE="$t/forge"
signer() { openssl pkeyutl -sign -rawin -inkey "$t/${1:-cle}.pem" -in forge/SHA256SUMS -out forge/SHA256SUMS.sig; }
# JSON de la dernière version, façon GitHub (indenté) : étiquette, puis les fichiers servis.
json() {
  etiquette=$1
  shift
  {
    printf '{\n  "tag_name": "%s",\n  "assets": [\n' "$etiquette"
    for nom; do printf '    {\n      "browser_download_url": "https://forge.test/%s"\n    },\n' "$nom"; done
    printf '    {}\n  ]\n}\n'
  } > forge/latest.json
}
# La forge de référence, signée, avec son JSON.
forge_neuve() {
  rm -rf forge && cp -R forge.ref forge
  signer
  json v0.2.0 nabz-0.2.0-armv6.tar.gz SHA256SUMS SHA256SUMS.sig
}
# Republie une archive refaite depuis le dossier mod/ (DOSSIER… à archiver), sommes et signature.
republier() {
  tar -C mod -P -czf "$archive" "$@" 2>/dev/null
  (cd forge && sha256sum nabz-0.2.0-armv6.tar.gz > SHA256SUMS)
  signer
}
deballer() { rm -rf mod && mkdir mod && tar -C mod -xzf forge.ref/nabz-0.2.0-armv6.tar.gz; }
resommer() { (cd mod/nabz-0.2.0 && find . -type f ! -path ./SHA256SUMS -printf '%P\0' | xargs -0 sha256sum > SHA256SUMS); }

# Faux outils.
mkdir outils
cat > outils/systemctl <<'FIN'
#!/bin/sh
# is-active échoue si « en-panne » existe ; NRestarts monte à chaque lecture si « en-boucle »
# existe ; is-enabled répond oui si « active-NOM » existe.
echo "systemctl $*" >> "$RACINE/appels"
case $1 in
  is-active) [ ! -e "$RACINE/en-panne" ] ;;
  is-enabled) [ -e "$RACINE/active-$3" ] ;;
  show)
    n=$(cat "$RACINE/nrestarts" 2>/dev/null || echo 0)
    if [ -e "$RACINE/en-boucle" ]; then n=$((n + 1)); echo "$n" > "$RACINE/nrestarts"; fi
    echo "$n"
    ;;
esac
FIN
cat > outils/nginx <<'FIN'
#!/bin/sh
[ ! -e "$RACINE/nginx-en-panne" ]
FIN
cat > outils/visudo <<'FIN'
#!/bin/sh
# visudo -c -q -f FICHIER : refuse si « visudo-refuse » existe. Sur un CIBLE.nouveau, si
# « couper » existe, tue la mise à jour en cours (coupure de courant).
case $4 in
  *.nouveau)
    if [ -e "$RACINE/couper" ]; then
      # Le verrou hérité de nabz-upgrade est lâché : une coupure ne laisse aucun processus.
      exec 9>&-
      pkill -KILL -f 'nabz-upgrade|installer-paquet'
      exit 1
    fi
    ;;
esac
[ ! -e "$RACINE/visudo-refuse" ]
FIN
cat > outils/curl <<'FIN'
#!/bin/sh
# https://forge.test/X sert $FORGE/X (refusé sans --proto =https et --proto-redir =https ;
# lent si « curl-lent » existe) ; http://127.0.0.1/login répond, sauf si « web-en-panne » existe.
protocoles=0 sortie=- url=
while [ $# -gt 0 ]; do
  case $1 in
    --proto | --proto-redir) if [ "$2" = =https ]; then protocoles=$((protocoles + 1)); fi; shift ;;
    -o) sortie=$2; shift ;;
    -H | --max-time) shift ;;
    -*) ;;
    *) url=$1 ;;
  esac
  shift
done
echo "curl $url" >> "$RACINE/appels"
case $url in
  http://127.0.0.1/login) [ ! -e "$RACINE/web-en-panne" ] ;;
  https://forge.test/*)
    [ "$protocoles" -eq 2 ] || { echo "faux curl : --proto =https manquant" >&2; exit 99; }
    if [ -e "$RACINE/curl-lent" ] && [ "$sortie" != - ]; then
      echo $$ > "$RACINE/curl.pid"
      exec sleep 60
    fi
    fichier=$FORGE/${url#https://forge.test/}
    [ -f "$fichier" ] || exit 22
    if [ "$sortie" = - ]; then cat "$fichier"; else cp "$fichier" "$sortie"; fi
    ;;
  *) echo "faux curl : adresse inconnue $url" >&2; exit 6 ;;
esac
FIN
# Le nabweb-rs installé sur le lapin de test : verify-signature simulée par OpenSSL 3 (comme
# le vrai : code 0 si valide, 1 sinon) ; « nabweb-rs-ancien » ne connaît pas la sous-commande
# (clap : code 2).
cat > outils/nabweb-rs <<'FIN'
#!/bin/sh
case $1 in
  verify-signature)
    echo "verify-signature" >> "$RACINE/appels"
    openssl pkeyutl -verify -pubin -inkey "$2" -rawin -in "$3" -sigfile "$4" >/dev/null 2>&1 || {
      echo "signature invalide" >&2
      exit 1
    }
    ;;
  *) echo "$@" >> "$RACINE/appels" ;;
esac
FIN
cat > outils/nabweb-rs-ancien <<'FIN'
#!/bin/sh
echo "error: unrecognized subcommand '$1'" >&2
exit 2
FIN
cat > outils/psql <<'FIN'
#!/bin/sh
if [ -e "$RACINE/base-adoptee" ]; then echo 1; fi
FIN
chmod 755 outils/*
export SYSTEMCTL="$t/outils/systemctl" NGINX="$t/outils/nginx" VISUDO="$t/outils/visudo"
export CURL="$t/outils/curl" PSQL="$t/outils/psql" ATTENTE=0 MESURES=3
export NABZ_RELEASES_URL=https://forge.test/latest.json

# Un lapin en 0.1.0, avec la clé publique de test.
lapin() {
  rm -rf "$t/racine" && export RACINE="$t/racine"
  mkdir -p "$RACINE/opt/nabz/bin" "$RACINE/opt/nabz/share/nabz-upgrade" "$RACINE/etc/systemd/system" \
    "$RACINE/etc/nginx/sites-enabled" "$RACINE/etc/sudoers.d" "$RACINE/var/log"
  echo 0.1.0 > "$RACINE/opt/nabz/VERSION"
  echo ancien > "$RACINE/opt/nabz/bin/nabz"
  cp "$t/outils/nabweb-rs" "$RACINE/opt/nabz/bin/nabweb-rs"
  cp "$t/cle.pub" "$RACINE/opt/nabz/share/nabz-upgrade/signature-versions.pub"
  echo ancienne > "$RACINE/etc/systemd/system/nabz.service"
  echo "ancien site" > "$RACINE/etc/nginx/sites-enabled/pynab"
  echo "ancienne règle" > "$RACINE/etc/sudoers.d/nabweb"
  mkdir -p "$RACINE/opt/pynab/nabweatherd/sounds/fr_FR/nabweatherd"
  echo "ancien son" > "$RACINE/opt/pynab/nabweatherd/sounds/fr_FR/nabweatherd/no-data-error.mp3"
  forge_neuve
}
journal() { cat "$RACINE/var/lib/nabz/nabz-upgrade.log"; }
version() { tr -d ' \r\n' < "$RACINE/opt/nabz/VERSION"; }
# Refusée avant l'installation : rien n'a changé, rien ne traîne, l'échec est annoncé.
rien_installe() {
  [ "$(version)" = 0.1.0 ] && grep -qx ancien "$RACINE/opt/nabz/bin/nabz" &&
    [ ! -d "$RACINE/var/backups" ] && [ -z "$(ls -A "$RACINE/var/tmp" 2>/dev/null)" ] &&
    journal | tail -n 1 | grep -q "^Échec à l'étape [1-3] : "
}
# Revenue à la 0.1.0 après une installation : anciens fichiers, échec annoncé.
revenu() {
  [ "$(version)" = 0.1.0 ] && grep -qx ancien "$RACINE/opt/nabz/bin/nabz" &&
    [ ! -e "$RACINE/opt/nabz/bin/nabz-upgrade" ] &&
    grep -qx "ancien site" "$RACINE/etc/nginx/sites-enabled/pynab" &&
    grep -qx "ancienne règle" "$RACINE/etc/sudoers.d/nabweb" &&
    grep -qx "ancien son" "$RACINE/opt/pynab/nabweatherd/sounds/fr_FR/nabweatherd/no-data-error.mp3" &&
    [ ! -e "$RACINE/opt/pynab/nabweatherd/sounds/nabweatherd/no-data-error.mp3" ] &&
    [ ! -e "$RACINE/var/lib/nabz/upgrade-en-cours" ] && [ -z "$(ls -A "$RACINE/var/tmp")" ] &&
    journal | grep -q "retour à la version 0.1.0" &&
    journal | tail -n 1 | grep -q "^Échec à l'étape [56] : "
}
installe() { [ "$(version)" = 0.2.0 ] && journal | tail -n 1 | grep -q "7/7"; }
# Une mise à jour qui doit réussir ; sinon, son journal.
mettre_a_jour() { $up installer || { echo "ÉCHEC de la mise à jour, journal :"; journal; exit 1; }; }

lapin
$up verifier > sortie
verifie "grep -qx installee=0.1.0 sortie && grep -qx disponible=0.2.0 sortie && grep -qx etat=nouvelle sortie" \
  "verifier : 0.1.0 installée, 0.2.0 publiée"

mettre_a_jour
verifie "installe" "installer : VERSION 0.2.0, journal 7/7"
verifie "grep -q 0.2.0 \$RACINE/opt/nabz/bin/nabz && [ -x \$RACINE/opt/nabz/bin/nabz-upgrade ]" "binaires installés"
verifie "[ -f \$RACINE/opt/nabz/share/nabweb/static/nabweb/nabz/nabz.css ]" "statiques installés"
verifie "cmp -s \$RACINE/opt/nabz/share/nabz-upgrade/signature-versions.pub cle.pub" "clé publique installée"
verifie "grep -qx verify-signature \$RACINE/appels" "signature vérifiée par le nabweb-rs installé"
verifie "[ \"\$(stat -c %a \$RACINE/opt/pynab/nabweatherd/sounds/nabweatherd/no-data-error.mp3)\" = 644 ] && ! grep -qx \"ancien son\" \$RACINE/opt/pynab/nabweatherd/sounds/fr_FR/nabweatherd/no-data-error.mp3" \
  "sons ajoutés posés dans /opt/pynab (0644), l ancien remplacé"
verifie "grep -q nabweb.sock \$RACINE/etc/nginx/sites-enabled/pynab" "site nginx remplacé"
verifie "[ -x \$RACINE/lib/systemd/system-shutdown/nabboot ]" "crochet d arrêt de nabboot"
verifie "[ \"\$(stat -c %a \$RACINE/etc/sudoers.d/nabweb)\" = 440 ]" "règles sudo en 0440"
verifie "[ ! -e \$RACINE/etc/sudoers.d/nabweb-volume ] && journal | grep -q \"règle sudo du volume non posée\"" \
  "sans nabz-volume : pas de règle du volume"
verifie "[ -z \"\$(find \$RACINE -name \"*.nouveau\" -o -name \"*.ancien\")\" ]" "aucun reste .nouveau ni .ancien"
verifie "grep -qx migrate \$RACINE/appels" "nabweb-rs migrate lancé"
verifie "grep -q \"systemctl enable nabz-upgrade-reprise.service\" \$RACINE/appels" "unité de reprise activée"
verifie "grep -E \"restart (nabd-rs|nabz)\" \$RACINE/appels | tr \"\\n\" \" \" | grep -q \"restart nabd-rs.service systemctl restart nabz.service\"" \
  "nabd-rs redémarré avant nabz"
verifie "grep -q \"show -p NRestarts --value nabz.service\" \$RACINE/appels && [ \$(grep -c \"is-active --quiet nabz.service\" \$RACINE/appels) -eq 3 ]" \
  "contrôle : NRestarts et trois mesures"
verifie "grep -qx \"curl http://127.0.0.1/login\" \$RACINE/appels" "contrôle : requête à la page de connexion (ouverte malgré un mot de passe)"
verifie "tar -xOf \$RACINE/var/backups/nabz-0.1.0/fichiers.tar opt/nabz/bin/nabz | grep -q ancien" \
  "sauvegarde de la 0.1.0 dans /var/backups/nabz-0.1.0"
verifie "[ \$(stat -c %a \$RACINE/var/backups/nabz-0.1.0) = 700 ] && [ \$(stat -c %a \$RACINE/var/backups/nabz-0.1.0/fichiers.tar) = 600 ]" \
  "sauvegarde lisible par root seul"
verifie "[ -z \"\$(ls -A \$RACINE/var/tmp)\" ] && [ ! -e \$RACINE/var/lib/nabz/upgrade-en-cours ]" \
  "dossier de travail et témoin retirés"
# nabz-wifi sur un lapin encore sous comitup : fichiers posés, rien de démarré ni basculé.
verifie "grep -q \"nabz-wifi 0.2.0\" \$RACINE/opt/nabz/bin/nabz-wifi && [ -f \$RACINE/etc/systemd/system/nabz-wifi.service ] && [ -x \$RACINE/opt/nabz/share/nabz-wifi/bascule.sh ]" \
  "nabz-wifi : binaire, unité et bascule.sh posés"
verifie "cmp -s \$RACINE/etc/nabz-wifi.conf /depot/nabz-rs/nabz-wifi/nabz-wifi.conf && [ \$(stat -c %a \$RACINE/etc/nabz-wifi.conf) = 600 ]" \
  "nabz-wifi : configuration absente posée, en 600"
verifie "[ \$(stat -c %a \$RACINE/opt/pynab/nabchor/choreographies) = 755 ] && [ \$(stat -c %a \$RACINE/opt/pynab/nabchor/choreographies/nabchor) = 755 ] && [ \$(stat -c %a \$RACINE/opt/pynab/nabchor/etat) = 755 ]" \
  "chorégraphies : dossiers nabchor créés (bibliothèque et etat, lus par nabd-rs et nabz)"
verifie "[ \$(stat -c %a \$RACINE/opt/pynab/nabtags) = 755 ] && [ \$(stat -c %a \$RACINE/opt/pynab/nabtags/etat) = 755 ]" \
  "tags retenus : dossiers nabtags créés (etat, écrit par nabweb, lu par nabd-rs)"
verifie "[ \$(stat -c %a \$RACINE/opt/pynab/nabpodcastd) = 755 ] && [ \$(stat -c %a \$RACINE/opt/pynab/nabpodcastd/sounds/nabpodcastd/episodes) = 755 ]" \
  "podcasts : dossier des épisodes créé en 0755 (à nabz sur le lapin ; à blanc, sans propriétaire)"
verifie "! grep -E \"nabz-wifi|comitup\" \$RACINE/appels | grep -v \"is-enabled --quiet nabz-wifi.service\"" \
  "comitup en place : nabz-wifi ni démarré, ni activé, ni contrôlé ; comitup pas touché"
verifie "journal | grep -q \"nabz-wifi non activé (comitup en place) : fichiers posés, pas de\"" \
  "comitup en place : le journal le dit"

: > "$RACINE/appels"
mettre_a_jour
verifie "journal | grep -q \"Déjà à jour\" && ! grep -q restart \$RACINE/appels" "déjà à jour : rien ne redémarre"

# Règle du volume : posée si l'outil est à root seul, pas s'il est modifiable par d'autres.
lapin
mkdir -p "$RACINE/usr/local/sbin"
printf '#!/bin/sh\n' > "$RACINE/usr/local/sbin/nabz-volume"
chmod 755 "$RACINE/usr/local/sbin/nabz-volume"
mettre_a_jour
verifie "[ -f \$RACINE/etc/sudoers.d/nabweb-volume ]" "nabz-volume à root seul : règle posée"
lapin
mkdir -p "$RACINE/usr/local/sbin"
printf '#!/bin/sh\n' > "$RACINE/usr/local/sbin/nabz-volume"
chmod 777 "$RACINE/usr/local/sbin/nabz-volume"
mettre_a_jour
verifie "[ ! -e \$RACINE/etc/sudoers.d/nabweb-volume ]" "nabz-volume modifiable par tous : pas de règle"

# Rotation : deux sauvegardes gardées (la nouvelle et la plus récente des autres).
lapin
mkdir -p "$RACINE/var/backups/nabz-0.0.1" "$RACINE/var/backups/nabz-0.0.2"
touch -d '2020-01-01' "$RACINE/var/backups/nabz-0.0.1"
touch -d '2021-01-01' "$RACINE/var/backups/nabz-0.0.2"
mettre_a_jour
verifie "[ \"\$(ls \$RACINE/var/backups | tr \"\\n\" \" \")\" = \"nabz-0.0.2 nabz-0.1.0 \" ]" \
  "rotation : deux sauvegardes gardées"

# VERSION absent : 0.0.0 ; en CRLF : lu quand même.
lapin
rm "$RACINE/opt/nabz/VERSION"
verifie "$up verifier | grep -qx installee=0.0.0" "VERSION absent : 0.0.0"
mettre_a_jour
verifie "installe && [ -d \$RACINE/var/backups/nabz-0.0.0 ]" "VERSION absent : mise à jour, sauvegarde nabz-0.0.0"
lapin
printf '0.1.0\r\n' > "$RACINE/opt/nabz/VERSION"
verifie "$up verifier | grep -qx installee=0.1.0" "VERSION en CRLF lu"

# Réglage par /etc/nabz/upgrade.conf.
lapin
mkdir -p "$RACINE/etc/nabz"
echo "releases_url=https://forge.test/latest.json" > "$RACINE/etc/nabz/upgrade.conf"
verifie "NABZ_RELEASES_URL= $up verifier | grep -qx disponible=0.2.0" "releases_url lu dans upgrade.conf"

# JSON : Forgejo compact, données en premier, texte avec virgules et guillemets échappés (qui
# cite un faux champ), étiquette sans « v ».
lapin
(cd forge.ref && sha256sum nabz-0.2.0-armv6.tar.gz > ../forge/SHA256SUMS && echo "0000  nabz-donnees-0.2.0.tar.gz" >> ../forge/SHA256SUMS)
signer
printf '%s' '{"id":7,"body":"Notes, \"tag_name\": \"v9.9.9\", \"browser_download_url\": \"https://forge.test/x\"","tag_name":"0.2.0","assets":[{"name":"d","browser_download_url":"https://forge.test/nabz-donnees-0.2.0.tar.gz"},{"browser_download_url":"https://forge.test/SHA256SUMS.sig"},{"browser_download_url":"https://forge.test/SHA256SUMS"},{"browser_download_url":"https://forge.test/nabz-0.2.0-armv6.tar.gz"}]}' > forge/latest.json
mettre_a_jour
verifie "installe" "JSON compact, données en premier, texte piégé, étiquette sans v"
lapin
json V0.2.0 nabz-0.2.0-armv6.tar.gz SHA256SUMS SHA256SUMS.sig
refuse "$up verifier >/dev/null 2>&1" "étiquette V0.2.0 refusée"
json v0.3 nabz-0.2.0-armv6.tar.gz SHA256SUMS SHA256SUMS.sig
refuse "$up verifier >/dev/null 2>&1" "étiquette v0.3 refusée"

# HTTPS imposé.
lapin
refuse "NABZ_RELEASES_URL=http://forge.test/latest.json $up verifier >/dev/null 2>&1" "API en http refusée"
sed -i 's|https://forge.test/nabz-0.2.0|http://forge.test/nabz-0.2.0|' forge/latest.json
refuse "$up installer" "archive en http refusée"
verifie "rien_installe && journal | grep -q \"HTTPS seulement\"" "http : rien d installé"

# Signature.
lapin
json v0.2.0 nabz-0.2.0-armv6.tar.gz SHA256SUMS
refuse "$up installer" "signature absente du JSON : refus"
verifie "rien_installe" "signature absente : rien d installé"
lapin
rm forge/SHA256SUMS.sig
refuse "$up installer" "signature introuvable : refus"
verifie "rien_installe" "signature introuvable : rien d installé"
lapin
signer autre
refuse "$up installer" "signature d une autre clé : refus"
verifie "rien_installe && journal | grep -q \"signature de SHA256SUMS fausse\"" "autre clé : rien d installé"
lapin
echo "0000  autre-fichier" >> forge/SHA256SUMS
refuse "$up installer" "SHA256SUMS changé après signature : refus"
verifie "rien_installe" "SHA256SUMS changé : rien d installé"
lapin
cp "$t/outils/nabweb-rs-ancien" "$RACINE/opt/nabz/bin/nabweb-rs"
refuse "$up installer" "nabweb-rs installé trop ancien pour vérifier : refus"
verifie "rien_installe && journal | grep -q \"nabweb-rs installé trop ancien\"" "nabweb-rs trop ancien : rien d installé"
lapin
rm "$RACINE/opt/nabz/bin/nabweb-rs"
refuse "$up installer" "nabweb-rs installé absent : refus"
verifie "rien_installe" "nabweb-rs absent : rien d installé"
lapin
rm "$RACINE/opt/nabz/share/nabz-upgrade/signature-versions.pub"
refuse "$up installer" "clé publique installée absente : refus"
verifie "rien_installe && journal | grep -q \"clé publique absente\"" "sans clé publique : rien d installé"

# Archives refusées avant l'installation.
lapin
# Premier chiffre changé à coup sûr (0 devient 1, tout autre 0).
sed -i -e "s/^0/1/;t" -e "s/^[0-9a-f]/0/" forge/SHA256SUMS
signer
refuse "$up installer" "somme fausse : refusée"
verifie "rien_installe && journal | grep -q \"somme SHA256 fausse\"" "somme fausse : rien d installé"
lapin
json v0.2.0 SHA256SUMS SHA256SUMS.sig
refuse "$up installer" "archive absente du JSON : refus"
verifie "rien_installe" "archive absente du JSON : rien d installé"
lapin
json v0.2.0 nabz-0.2.0-armv6.tar.gz SHA256SUMS.sig
refuse "$up installer" "SHA256SUMS absent du JSON : refus"
verifie "rien_installe" "SHA256SUMS absent du JSON : rien d installé"
lapin
rm "$archive"
refuse "$up installer" "archive introuvable (404) : refus"
verifie "rien_installe" "archive introuvable : rien d installé"
lapin
head -c 3000 forge.ref/nabz-0.2.0-armv6.tar.gz > "$archive"
(cd forge && sha256sum nabz-0.2.0-armv6.tar.gz > SHA256SUMS)
signer
refuse "$up installer" "archive tronquée (bien signée) : refus"
verifie "rien_installe" "archive tronquée : rien d installé"
lapin
deballer
echo 0.2.1 > mod/nabz-0.2.0/VERSION
resommer
republier nabz-0.2.0
refuse "$up installer" "VERSION interne différente : refus"
verifie "rien_installe && journal | grep -q \"pas la version 0.2.0\"" "VERSION différente : rien d installé"
lapin
deballer
mv mod/nabz-0.2.0 mod/nabz-0.2.1
republier nabz-0.2.1
refuse "$up installer" "dossier racine mal nommé : refus"
verifie "rien_installe && journal | grep -q \"tout doit être sous nabz-0.2.0/\"" "mauvais dossier : rien d installé"
lapin
deballer
ln -s /etc/passwd mod/nabz-0.2.0/share/lien
republier nabz-0.2.0
refuse "$up installer" "lien symbolique dans l archive : refus"
verifie "rien_installe && journal | grep -q \"autre chose que des fichiers\"" "lien : rien d installé"
lapin
deballer
echo mal > mod/nabz-0.2.0/mal
tar -C mod -P --transform 's|^nabz-0.2.0/mal$|nabz-0.2.0/../mal|' -czf "$archive" nabz-0.2.0 2>/dev/null
(cd forge && sha256sum nabz-0.2.0-armv6.tar.gz > SHA256SUMS)
signer
refuse "$up installer" "chemin avec .. dans l archive : refus"
verifie "rien_installe && journal | grep -q \"chemin avec\" && [ ! -e \$RACINE/var/mal ] && [ ! -e \$RACINE/var/tmp/mal ]" \
  "« .. » : rien d installé, rien hors du dossier"

# Retour arrière.
lapin
touch "$RACINE/en-panne"
refuse "$up installer" "services en panne : échec annoncé"
verifie "revenu" "services en panne : retour à la 0.1.0"
verifie "[ ! -e \$RACINE/etc/systemd/system/nabboot.service ] && [ ! -e \$RACINE/lib/systemd/system-shutdown/nabboot ]" \
  "retour : fichiers nouveaux retirés"
lapin
touch "$RACINE/en-boucle"
refuse "$up installer" "service qui redémarre en boucle : échec"
verifie "revenu && journal | grep -q \"redémarre en boucle\"" "redémarrages en boucle : retour à la 0.1.0"
lapin
touch "$RACINE/web-en-panne"
refuse "$up installer" "interface qui ne répond pas : échec"
verifie "revenu && journal | grep -q \"interface web ne répond pas\"" "interface cassée : retour à la 0.1.0"
lapin
touch "$RACINE/migrate-en-panne"
refuse "$up installer" "migrate raté : échec"
verifie "revenu && journal | tail -n 1 | grep -q \"^Échec à l'étape 5 : \"" "migrate raté : retour à la 0.1.0 (schéma laissé tel quel)"
lapin
touch "$RACINE/visudo-refuse"
refuse "$up installer" "visudo refuse : échec"
verifie "revenu && journal | grep -q \"refusée par visudo\"" "visudo refuse : rien de posé, 0.1.0"
lapin
touch "$RACINE/nginx-en-panne"
refuse "$up installer" "nginx -t refuse : échec"
verifie "revenu && journal | grep -q \"refusée par nginx -t\"" "nginx -t refuse : retour à la 0.1.0"

# nabz-wifi activé (bascule faite) : configuration gardée, redémarré en dernier, contrôlé.
lapin_wifi() {
  lapin
  touch "$RACINE/active-nabz-wifi.service"
  echo ancien-wifi > "$RACINE/opt/nabz/bin/nabz-wifi"
  echo ancienne-unite-wifi > "$RACINE/etc/systemd/system/nabz-wifi.service"
  printf 'ap_name: Lapin-<nn>\nap_password: secret-du-lapin\n' > "$RACINE/etc/nabz-wifi.conf"
  chmod 600 "$RACINE/etc/nabz-wifi.conf"
  cp "$RACINE/etc/nabz-wifi.conf" "$t/conf-du-lapin"
}
conf_gardee() {
  cmp -s "$RACINE/etc/nabz-wifi.conf" "$t/conf-du-lapin" && [ "$(stat -c %a "$RACINE/etc/nabz-wifi.conf")" = 600 ]
}
lapin_wifi
mettre_a_jour
verifie "installe && grep -q \"nabz-wifi 0.2.0\" \$RACINE/opt/nabz/bin/nabz-wifi && grep -q nabz-wifi \$RACINE/etc/systemd/system/nabz-wifi.service" \
  "nabz-wifi activé : binaire et unité remplacés"
verifie "conf_gardee && journal | grep -q \"/etc/nabz-wifi.conf gardée\"" "nabz-wifi activé : configuration jamais écrasée"
verifie "grep -E \"systemctl (restart|reload|stop) \" \$RACINE/appels | tail -n 1 | grep -qx \"systemctl restart nabz-wifi.service\"" \
  "nabz-wifi redémarré en dernier, après nginx"
verifie "[ \$(grep -c \"is-active --quiet nabz-wifi.service\" \$RACINE/appels) -eq 3 ] && grep -q \"show -p NRestarts --value nabz-wifi.service\" \$RACINE/appels" \
  "nabz-wifi compté dans le contrôle (trois mesures, NRestarts)"
verifie "! grep -E \"enable|disable|comitup\" \$RACINE/appels | grep -v -e \"is-enabled\" -e \"enable nabz-upgrade-reprise.service\"" \
  "nabz-wifi activé : ni activation, ni désactivation, comitup pas touché"
lapin_wifi
touch "$RACINE/en-panne"
refuse "$up installer" "nabz-wifi activé, services en panne : échec"
verifie "revenu && grep -qx ancien-wifi \$RACINE/opt/nabz/bin/nabz-wifi && grep -qx ancienne-unite-wifi \$RACINE/etc/systemd/system/nabz-wifi.service && conf_gardee" \
  "retour : ancien nabz-wifi, ancienne unité, configuration intacte"
verifie "[ \$(grep -c \"restart nabz-wifi.service\" \$RACINE/appels) -eq 2 ]" "retour : nabz-wifi redémarré (nouvelle version, puis ancienne)"
lapin
touch "$RACINE/en-panne"
refuse "$up installer" "comitup en place, services en panne : échec"
verifie "revenu && [ ! -e \$RACINE/etc/nabz-wifi.conf ] && [ ! -e \$RACINE/etc/systemd/system/nabz-wifi.service ] && [ ! -e \$RACINE/opt/nabz/bin/nabz-wifi ] && ! grep -q \"restart nabz-wifi\" \$RACINE/appels" \
  "retour sous comitup : fichiers de nabz-wifi retirés, configuration posée retirée, rien redémarré"

# Sans modèle des commandes vocales (absent du dépôt public) : paquet sans share/kws, et la
# mise à jour garde le modèle installé.
mkdir sans-modele modele-incomplet
touch modele-incomplet/kws-v1.onnx
refuse "SANS_DONNEES=1 CLE_PUBLIQUE=$t/cle.pub MODELE_KWS=$t/modele-incomplet $P/fabriquer-paquet.sh 0.2.0 binaires essai 2>sortie" \
  "fabriquer avec un modèle incomplet : refus"
verifie "grep -q \"modèle des commandes vocales incomplet\" sortie" "message du modèle incomplet"
SANS_DONNEES=1 SOURCE_DATE_EPOCH=0 CLE_PUBLIQUE=$t/cle.pub MODELE_KWS=$t/sans-modele \
  "$P/fabriquer-paquet.sh" 0.2.0 binaires forge.sans-kws >/dev/null 2>sortie
verifie "grep -q \"pas de modèle de commandes vocales\" sortie && ! tar -tzf forge.sans-kws/nabz-0.2.0-armv6.tar.gz | grep -q share/kws" \
  "sans modèle : paquet sans share/kws, message clair"
deballe=$t/deballe
mkdir "$deballe" && tar -C "$deballe" -xzf forge.sans-kws/nabz-0.2.0-armv6.tar.gz
verifie "! \"$deballe/nabz-0.2.0/installer-paquet.sh\" --liste \"$deballe/nabz-0.2.0\" | grep -q share/kws" \
  "sans modèle : --liste ne cite pas share/kws"
rm -rf "$deballe"
lapin_kws() {
  lapin
  mkdir -p "$RACINE/opt/nabz/share/kws"
  echo modele-du-lapin > "$RACINE/opt/nabz/share/kws/kws.onnx"
  echo '{}' > "$RACINE/opt/nabz/share/kws/kws.json"
  rm -rf forge && cp -R forge.sans-kws forge
  signer
  json v0.2.0 nabz-0.2.0-armv6.tar.gz SHA256SUMS SHA256SUMS.sig
}
lapin_kws
mettre_a_jour
verifie "installe && grep -qx modele-du-lapin \$RACINE/opt/nabz/share/kws/kws.onnx && [ -f \$RACINE/opt/nabz/share/kws/kws.json ]" \
  "mise à jour sans modèle : modèle installé gardé"
lapin_kws
touch "$RACINE/en-panne"
refuse "$up installer" "sans modèle, services en panne : échec"
verifie "revenu && grep -qx modele-du-lapin \$RACINE/opt/nabz/share/kws/kws.onnx" "retour arrière sans modèle : modèle installé gardé"
lapin
rm -rf forge && cp -R forge.sans-kws forge
signer
json v0.2.0 nabz-0.2.0-armv6.tar.gz SHA256SUMS SHA256SUMS.sig
mettre_a_jour
verifie "installe && [ ! -e \$RACINE/opt/nabz/share/kws ]" "lapin sans modèle, paquet sans modèle : rien à poser, mise à jour faite"

# Installation tuée en cours (après une partie des fichiers), puis reprise.
lapin
touch "$RACINE/couper"
refuse "$up installer" "installation tuée en cours"
verifie "[ \"\$(version)\" = 0.1.0 ] && grep -q 0.2.0 \$RACINE/opt/nabz/bin/nabz && [ -f \$RACINE/var/lib/nabz/upgrade-en-cours ]" \
  "tuée : fichiers à moitié posés, VERSION ancienne, témoin présent"
rm "$RACINE/couper"
mettre_a_jour
verifie "journal | grep -q \"Mise à jour interrompue : retour à la sauvegarde\" && installe && ! journal | grep -q \"Déjà à jour\"" \
  "relance : sauvegarde remise, puis mise à jour"
lapin
touch "$RACINE/couper"
refuse "$up installer" "installation tuée en cours (bis)"
rm "$RACINE/couper"
: > "$RACINE/appels"
$up reprendre
verifie "[ \"\$(version)\" = 0.1.0 ] && grep -qx ancien \$RACINE/opt/nabz/bin/nabz && [ ! -e \$RACINE/var/lib/nabz/upgrade-en-cours ] && ! grep -q restart \$RACINE/appels" \
  "au démarrage : sauvegarde remise, sans redémarrage"
verifie "[ ! -e \$RACINE/etc/nginx/sites-enabled/pynab.nouveau ] && grep -qx \"ancien site\" \$RACINE/etc/nginx/sites-enabled/pynab" \
  "au démarrage : pas de reste .nouveau dans nginx"
verifie "$up reprendre && journal | grep -c \"Mise à jour interrompue\" | grep -qx 1" "reprendre sans témoin : rien"

# SIGTERM pendant un téléchargement lent ; une seconde mise à jour pendant ce temps refuse.
lapin
touch "$RACINE/curl-lent"
$up installer &
upgrade=$!
for _ in 1 2 3 4 5 6 7 8 9 10; do [ -f "$RACINE/curl.pid" ] && break; sleep 1; done
refuse "$up installer 2>sortie" "deux mises à jour à la fois : la seconde refuse"
verifie "grep -q \"déjà en cours\" sortie && journal | grep -q \"Téléchargement\"" "la seconde n'a pas touché au journal"
kill -TERM "$upgrade" "$(cat "$RACINE/curl.pid")"
code=0
wait "$upgrade" || code=$?
verifie "[ $code -eq 143 ] && rien_installe" "SIGTERM : /var/tmp vidé, « Échec à l'étape 2 », rien d installé"

# SIGTERM pendant l'installation (migrate lent) : la sauvegarde est remise aussitôt.
lapin
touch "$RACINE/migrate-lent"
$up installer &
upgrade=$!
for _ in 1 2 3 4 5 6 7 8 9 10; do [ -f "$RACINE/migrate.pid" ] && break; sleep 1; done
kill -TERM "$upgrade" "$(cat "$RACINE/migrate.pid")"
code=0
wait "$upgrade" || code=$?
verifie "[ $code -eq 143 ] && [ \"\$(version)\" = 0.1.0 ] && grep -qx ancien \$RACINE/opt/nabz/bin/nabz && grep -qx \"ancien site\" \$RACINE/etc/nginx/sites-enabled/pynab && [ ! -e \$RACINE/var/lib/nabz/upgrade-en-cours ]" \
  "SIGTERM pendant l installation : sauvegarde remise, témoin retiré"
verifie "journal | grep -q \"Mise à jour interrompue : retour à la sauvegarde\" && journal | tail -n 1 | grep -q \"^Échec à l'étape 5 : \"" \
  "SIGTERM pendant l installation : journal « Échec à l'étape 5 »"

# retrait-python.sh, à blanc.
rp=$P/retrait-python.sh
lapin_pynab() {
  rm -rf "$t/racine" && export RACINE="$t/racine"
  for d in opt/pynab/venv/bin opt/pynab/venv.avant-main opt/pynab/nabclockd/sounds \
    opt/pynab/nabclockd/choreographies opt/pynab/nabblockly opt/pynab/nabweb opt/nabz/bin \
    lib/systemd/system lib/systemd/system-shutdown etc/systemd/system etc/nginx/sites-enabled; do
    mkdir -p "$RACINE/$d"
  done
  echo x > "$RACINE/opt/pynab/manage.py"
  echo x > "$RACINE/opt/pynab/nabclockd/models.py"
  echo son > "$RACINE/opt/pynab/nabclockd/sounds/a.mp3"
  touch "$RACINE/opt/nabz/bin/nabweb-rs" "$RACINE/lib/systemd/system-shutdown/nabboot.py"
  for u in nabclockd.service nabweb.service nabweb-boot.service; do touch "$RACINE/lib/systemd/system/$u"; done
  ln -s /dev/null "$RACINE/etc/systemd/system/nabclockd.service"
  for u in nabweb.service nabboot.service nabz-upgrade-reprise.service; do touch "$RACINE/etc/systemd/system/$u"; done
  echo "  location /static/ { root /opt/nabz/share/nabweb; }" > "$RACINE/etc/nginx/sites-enabled/pynab"
  touch "$RACINE/base-adoptee" "$RACINE/active-nabweb.service"
}
intact() { [ -d "$RACINE/opt/pynab/venv" ] && [ -f "$RACINE/opt/pynab/manage.py" ] && [ -L "$RACINE/etc/systemd/system/nabclockd.service" ]; }
lapin_pynab
refuse "$rp --aide 2>sortie" "retrait : option inconnue refusée"
verifie "grep -q -- --oui sortie" "retrait : aide"
refuse "echo non | $rp > sortie" "retrait : « non » refusé"
verifie "intact && grep -q \"à supprimer\" sortie && grep -q \"/opt/pynab/venv \" sortie" "retrait : aperçu au futur, rien supprimé"
refuse "$rp < /dev/null > sortie" "retrait : fin de l entrée refusée"
verifie "intact && grep -q Abandon sortie" "retrait : fin de l entrée, rien supprimé"
rm "$RACINE/base-adoptee"
refuse "$rp --oui 2>sortie" "retrait : base non adoptée refusée"
verifie "intact && grep -q \"pas adoptée\" sortie" "retrait : base non adoptée, rien supprimé"
touch "$RACINE/base-adoptee"
echo "  location /static/ { root /opt/pynab/nabweb; }" > "$RACINE/etc/nginx/sites-enabled/pynab"
refuse "$rp --oui 2>/dev/null" "retrait : site nginx encore sur /opt/pynab refusé"
verifie "intact" "retrait : site nginx, rien supprimé"
lapin_pynab
verifie "echo oui | $rp > sortie" "retrait : « oui » accepté"
verifie "[ ! -e \$RACINE/opt/pynab/venv ] && [ ! -e \$RACINE/opt/pynab/venv.avant-main ] && [ ! -e \$RACINE/opt/pynab/manage.py ] && [ ! -e \$RACINE/opt/pynab/nabclockd/models.py ] && [ ! -e \$RACINE/opt/pynab/nabweb ]" \
  "retrait : venv et code Python supprimés"
verifie "[ -f \$RACINE/opt/pynab/nabclockd/sounds/a.mp3 ] && [ -d \$RACINE/opt/pynab/nabclockd/choreographies ] && [ -d \$RACINE/opt/pynab/nabblockly ]" \
  "retrait : données et NabBlockly gardées"
verifie "[ ! -e \$RACINE/etc/systemd/system/nabclockd.service ] && [ ! -L \$RACINE/etc/systemd/system/nabclockd.service ] && [ ! -e \$RACINE/lib/systemd/system/nabclockd.service ] && [ ! -e \$RACINE/lib/systemd/system/nabweb-boot.service ]" \
  "retrait : unités masquées et nabweb-boot supprimées"
verifie "[ ! -e \$RACINE/lib/systemd/system/nabweb.service ] && [ -e \$RACINE/etc/systemd/system/nabweb.service ] && grep -q \"reenable nabweb.service\" \$RACINE/appels" \
  "retrait : doublon de /lib retiré, celui de /etc gardé et réactivé"
verifie "[ ! -e \$RACINE/lib/systemd/system-shutdown/nabboot.py ]" "retrait : nabboot.py supprimé"
verifie "$rp --oui | grep -q \"Rien à supprimer\"" "retrait : relancé, rien à supprimer"
# comitup-callback.sh : retiré sans comitup ni nabz-wifi qui l'appelle ; gardé sinon.
lapin_pynab
echo x > "$RACINE/opt/pynab/comitup-callback.sh"
verifie "$rp --oui >/dev/null && [ ! -e \$RACINE/opt/pynab/comitup-callback.sh ]" "retrait : comitup-callback.sh retiré (ni comitup ni nabz-wifi)"
lapin_pynab
echo x > "$RACINE/opt/pynab/comitup-callback.sh"
mkdir -p "$RACINE/etc"
echo "external_callback: /opt/pynab/comitup-callback.sh" > "$RACINE/etc/nabz-wifi.conf"
verifie "$rp --oui >/dev/null && [ -f \$RACINE/opt/pynab/comitup-callback.sh ] && [ -f \$RACINE/etc/nabz-wifi.conf ]" \
  "retrait : comitup-callback.sh gardé, appelé par nabz-wifi"
lapin_pynab
echo x > "$RACINE/opt/pynab/comitup-callback.sh"
mkdir -p "$RACINE/etc" "$RACINE/var/lib/comitup"
echo "ap_name: Nabaztag-<nnn>" > "$RACINE/etc/comitup.conf"
echo '{"id": 1234}' > "$RACINE/var/lib/comitup/comitup.json"
verifie "$rp --oui >/dev/null && [ -f \$RACINE/opt/pynab/comitup-callback.sh ] && [ -f \$RACINE/var/lib/comitup/comitup.json ]" \
  "retrait : comitup installé, comitup-callback.sh et identifiant du lapin gardés"

# export-public.sh : un faux dépôt ; un .chor binaire avec une adresse privée fait échouer.
d=$t/exporte
mkdir -p "$d/outils" "$d/nabz-rs/paquet" "$d/nabd/choreographies"
cp /depot/outils/export-public.sh "$d/outils/"
echo "name: Release" > "$d/nabz-rs/paquet/github-release.yml"
echo "version 10.2.3" > "$d/README.md"
printf '\001\002\377\000chorégraphie propre\000' > "$d/nabd/choreographies/a.chor"
deposer() { git -C "$d" add -A && git -C "$d" -c user.name=essai -c user.email=essai@exemple.invalid commit -q -m essai; }
git -C "$d" init -q
deposer
verifie "sh $d/outils/export-public.sh $t/public1 >/dev/null 2>&1" "export : arbre propre accepté"
# L'adresse est écrite en morceaux : ce script-ci est exporté et ne doit pas la contenir.
printf '\001\002\377 adresse 10.%s.30.40 \000' 20 > "$d/nabd/choreographies/b.chor"
deposer
refuse "sh $d/outils/export-public.sh $t/public2 >/dev/null 2>sortie" "export : .chor binaire avec motif refusé"
verifie "grep -q \"b.chor\" sortie && grep -q \"fichiers binaires\" sortie" "export : le .chor est nommé"
git -C "$d" rm -q nabd/choreographies/b.chor
touch "$d/nabd/machine-10.$((19 + 1)).30.40"
deposer
refuse "sh $d/outils/export-public.sh $t/public3 >/dev/null 2>sortie" "export : nom de fichier avec motif refusé"

echo "$reussis vérifications réussies"
