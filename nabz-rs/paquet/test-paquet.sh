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
#    redémarrages, règle sudo du volume selon l'outil, celle de la sauvegarde (mots figés),
#    règles de l'archive acceptées par le vrai visudo ;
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
#  - applications tierces (le Sudoku) : dossier, unités, outil sudo posés, rien d'activé ni de
#    démarré ; programme relancé seulement s'il tourne ; arrêté puis retiré au retour arrière ;
#    une application installée depuis une adresse : ni touchée par une mise à jour, arrêtée et
#    désactivée (gardée) par un retour à une version d'avant la 1.2.0 ; une version qui livre
#    une application du même nom refusée sans rien changer ;
#  - déménagement des données de /opt/pynab vers /opt/nabz/donnees, depuis un lapin en 0.1.3
#    dont le nabz-upgrade est celui de la 0.1.3 (essais/nabz-upgrade-0.1.3, tel que publié),
#    le vrai chemin : propriétaires, droits et liens gardés (sons des services à root), liens
#    absolus de NabBlockly réécrits et seulement eux (liens piégés ailleurs, fin de ligne dans
#    un nom, dossier intermédiaire en lien, « .. »), liens qui ne mènent nulle part et
#    /opt/pynab dans NabBlockly signalés (noms sans caractères de contrôle, dossiers de nabz et
#    nabweb jamais parcourus) ; nabz et nabweb arrêtés avant, socket de nabweb relancée après,
#    NabBlockly relancé une fois la mise à jour finie, depuis le dossier qui existe alors (faux
#    systemctl qui refuse un programme absent ; pas un NabBlockly arrêté exprès) ; refus sans
#    rien changer : destination déjà prise, dossier à déménager ou arbre de NabBlockly
#    modifiable par d'autres, place insuffisante pour la copie ; à blanc sans root ;
#    retour arrière par la 0.1.3 (échec de l'installateur ou des services), coupure entre deux
#    déménagements (reprise par la 0.1.3), coupure après la pose du nouveau nabz-upgrade
#    (reprise par lui, ramener), reprise coupée, fenêtre restante (un épisode écrit après
#    l'installation), trois mises à jour de suite (rotation de la copie) ;
#  - retrait-python.sh à blanc (refus tant qu'une donnée vivante, un lien à sa place ou un
#    lien vers /opt/pynab reste, ou qu'une mise à jour tourne ; données vérifiées encore juste
#    avant de supprimer ; /opt/pynab retiré en entier, sauf comitup-callback.sh si nabz-wifi
#    ou comitup l'appelle ; fichiers de /etc qui citent /opt/pynab signalés) ;
#  - nabz-bt (présence Bluetooth) : binaire, unités, activer-bluetooth.sh posés, rien d'activé
#    ni de démarré ; arrêté puis retiré au retour arrière, socket relancée si la version remise
#    l'a et qu'elle est activée ; activer-bluetooth.sh à blanc (ordre, liste noire mise de côté,
#    règle udev, idempotence, refus si config.txt coupe le Bluetooth) ;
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

# Une archive 0.2.0 avec de faux binaires (nabweb-rs note ses appels ; migrate écrit un
# épisode si « migrate-ecrit » existe, puis échoue si « migrate-en-panne » existe, tue la mise
# à jour (coupure de courant) si « migrate-coupe » existe, est lent si « migrate-lent »
# existe).
mkdir binaires
for b in nabz nabd-rs nabz-kws nabz-wifi nabz-sudoku nabzctl nabz-bt; do printf '#!/bin/sh\necho %s 0.2.0\n' $b > binaires/$b; done
cat > binaires/nabweb-rs <<'FIN'
#!/bin/sh
if [ "$1" = verify-signature ]; then
  openssl pkeyutl -verify -pubin -inkey "$2" -rawin -in "$3" -sigfile "$4" >/dev/null 2>&1 || exit 1
  exit 0
fi
echo "$@" >> "$RACINE/appels"
if [ -e "$RACINE/migrate-ecrit" ]; then
  echo nouvel-episode > "$RACINE/opt/nabz/donnees/nabpodcastd/sounds/nabpodcastd/episodes/2.mp3"
fi
if [ -e "$RACINE/migrate-coupe" ]; then
  exec 9>&-
  pkill -KILL -f nabz-upgrade
  exit 1
fi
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
mv binaires/nabz-sudoku nabz-sudoku.ecarte
refuse "SANS_DONNEES=1 CLE_PUBLIQUE=$t/cle.pub $P/fabriquer-paquet.sh 0.2.0 binaires essai 2>sortie" \
  "fabriquer sans le programme du Sudoku : refus"
verifie "grep -q \"binaire absent : binaires/nabz-sudoku\" sortie" "message du programme absent"
mv nabz-sudoku.ecarte binaires/nabz-sudoku
fabriquer
archive=forge/nabz-0.2.0-armv6.tar.gz
verifie "[ -f $archive ] && grep -q \"  nabz-0.2.0-armv6.tar.gz\$\" forge/SHA256SUMS" "archive et SHA256SUMS"
contenu() { tar -tzf $archive | grep -qx "nabz-0.2.0/$1"; }
verifie "contenu share/nabweb/static/nabweb/nabz/nabz.css" "statiques dans l archive"
verifie "contenu share/nabweb/static/nabweb/nabz/nabz.js && ! tar -tzf $archive | grep -q -i -E 'jquery|bootstrap|popper|less(\.min)?\.js|nabz-outils'" \
  "plus de jQuery, Bootstrap, Popper, less.js ni nabz-outils.js dans les statiques"
verifie "contenu share/nabweb/static/nabweb/nabz/polices/OFL-Overpass.txt && contenu share/nabweb/static/nabweb/nabz/polices/OFL-DMSans.txt && contenu share/nabweb/static/nabweb/nabz/polices/OFL-DynaPuff.txt" \
  "licence OFL de chaque police livrée"
verifie "contenu SHA256SUMS" "sommes du contenu"
verifie "contenu share/nabz-upgrade/signature-versions.pub" "clé publique dans l archive"
verifie "tar -xzOf $archive nabz-0.2.0/share/applis/resolv.conf | cmp -s - /depot/nabz-rs/nabweb-rs/applis-resolv.conf && tar -tzvf $archive nabz-0.2.0/share/applis/resolv.conf | grep -q '^-rw-r--r--'" \
  "resolv.conf des services tiers dans l archive (0644)"
verifie "contenu systemd/nabz-upgrade-reprise.service && ! tar -tzf $archive | grep -q nabweb-boot" \
  "unité de reprise (plus de nabweb-boot)"
verifie "contenu install.sh && contenu retrait-python.sh && contenu installer-paquet.sh && contenu postgresql-nabz.conf" \
  "scripts d installation dans l archive"
verifie "contenu sudoers/nabweb-volume" "règle sudo du volume à part"
verifie "tar -xzOf $archive nabz-0.2.0/sudoers/nabweb | grep -qx 'Defaults:nabweb env_reset, secure_path=\"/usr/sbin:/usr/bin:/sbin:/bin\"'" \
  "règles sudo de nabweb : environnement remis à zéro, PATH fixé"
# Le vrai visudo de l'image, sur les règles de l'archive (l'installation les vérifie aussi).
verifie "mkdir regles && tar -C regles -xzf $archive nabz-0.2.0/sudoers && refusees=0 && for r in regles/nabz-0.2.0/sudoers/*; do /usr/sbin/visudo -c -q -f \$r || refusees=1; done && [ \$refusees = 0 ]" \
  "règles sudo de l archive acceptées par visudo"
verifie "contenu bin/nabzctl && contenu sbin/nabzctl && contenu systemd/nabzctl-reprise.service" \
  "nabzctl dans l archive : programme, son lanceur pour sbin, son unité de reprise"
verifie "contenu share/kws/kws.onnx && contenu share/kws/kws.json" "modèle des commandes vocales dans l archive"
verifie "contenu bin/nabz-wifi && contenu systemd/nabz-wifi.service && contenu share/nabz-wifi/bascule.sh && contenu share/nabz-wifi/nabz-wifi.conf" \
  "nabz-wifi dans l archive : binaire, unité, bascule.sh, configuration"
verifie "tar -tzvf $archive nabz-0.2.0/share/nabz-wifi/bascule.sh | grep -q '^-rwxr-xr-x'" "bascule.sh exécutable dans l archive"
verifie "contenu bin/nabz-bt && contenu systemd/nabz-bt.socket && contenu systemd/nabz-bt.service && contenu share/nabz-bt/99-nabz-serial1.rules && tar -tzvf $archive nabz-0.2.0/share/nabz-bt/activer-bluetooth.sh | grep -q '^-rwxr-xr-x'" \
  "nabz-bt dans l archive : binaire, unités, activer-bluetooth.sh (exécutable) et sa règle udev"
verifie "contenu applis/sudoku/manifeste.json && contenu systemd/nabz-appli-sudoku.socket && contenu systemd/nabz-appli-sudoku.service && contenu sbin/nabweb-appli" \
  "Sudoku dans l archive : manifeste, unités, outil sudo"
verifie "tar -tzvf $archive nabz-0.2.0/applis/sudoku/nabz-sudoku | grep -q '^-rwxr-xr-x'" "programme du Sudoku exécutable dans l archive"
verifie "contenu donnees/nabweatherd/sounds/nabweatherd/no-data-error.mp3 && contenu donnees/nabairqualityd/sounds/de_DE/nabairqualityd/no-data-error.mp3" \
  "sons ajoutés (sons-paquet.txt) dans l archive"
for chemin in ../etc/passwd donnees/nabweatherd/sounds/../../etc/x.mp3 donnees/nabweatherd/sounds/absent.mp3 donnees/nabweatherd/sounds/x.wav nabweatherd/sounds/nabweatherd/no-data-error.mp3; do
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
verifie "grep -qx /opt/nabz/bin/nabz-bt liste && grep -qx /etc/systemd/system/nabz-bt.socket liste && grep -qx /etc/systemd/system/nabz-bt.service liste && grep -qx /opt/nabz/share/nabz-bt liste && ! grep -q udev liste" \
  "installer-paquet.sh --liste : les chemins de nabz-bt (sauvegardés, retirés au retour), pas de règle udev"
verifie "grep -qx /opt/nabz/share/applis liste" \
  "installer-paquet.sh --liste : le resolv.conf des services tiers (sauvegardé, retiré au retour)"
verifie "grep -qx /opt/nabz/bin/nabzctl liste && grep -qx /usr/local/sbin/nabzctl liste && grep -qx /etc/systemd/system/nabzctl-reprise.service liste" \
  "installer-paquet.sh --liste : nabzctl et son unité de reprise (sauvegardés, retirés au retour)"
verifie "grep -qx /opt/nabz/applis/sudoku liste && grep -qx /etc/systemd/system/nabz-appli-sudoku.socket liste && grep -qx /usr/local/sbin/nabweb-appli liste" \
  "installer-paquet.sh --liste : les chemins du Sudoku (sauvegardés, retirés au retour)"
verifie "grep -qx /opt/nabz/donnees/nabweatherd/sounds/de_DE/nabweatherd/no-data-error.mp3 liste" \
  "installer-paquet.sh --liste : les sons ajoutés (sauvegardés, retirés au retour)"
verifie "contenu systemd/nabblockly.service.d/nabz.conf && grep -qx /etc/systemd/system/nabblockly.service.d/nabz.conf liste && ! grep -q '^/opt/pynab' liste" \
  "surcharge de nabblockly.service dans l archive et la liste ; rien à déménager sans /opt/pynab"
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
# is-active échoue si « en-panne » ou « inactif-NOM » existe ; NRestarts monte à chaque
# lecture si « en-boucle » existe ; is-enabled répond oui si « active-NOM » existe.
# NabBlockly : daemon-reload charge son unité (la surcharge si elle est posée, sinon celle de
# pynab) dans « nabblockly-chargee » ; start le refuse si le programme de l'unité chargée
# n'existe pas, et note d'où il est parti.
echo "systemctl $*" >> "$RACINE/appels"
charger_nabblockly() {
  unite=$RACINE/lib/systemd/system/nabblockly.service
  surcharge=$RACINE/etc/systemd/system/nabblockly.service.d/nabz.conf
  if [ -f "$surcharge" ]; then unite=$surcharge; fi
  sed -n 's/^ExecStart=\([^ ]\{1,\}\).*/\1/p' "$unite" 2>/dev/null | tail -n 1 > "$RACINE/nabblockly-chargee"
}
case $1 in
  daemon-reload) charger_nabblockly ;;
  start)
    case " $* " in
      *" nabblockly.service "*)
        [ -f "$RACINE/nabblockly-chargee" ] || charger_nabblockly
        programme=$(cat "$RACINE/nabblockly-chargee")
        if [ -n "$programme" ] && [ -x "$RACINE$programme" ]; then
          echo "nabblockly démarré : $programme" >> "$RACINE/appels"
        else
          echo "nabblockly refusé : $programme" >> "$RACINE/appels"
          exit 1
        fi
        ;;
    esac
    ;;
  # « en-panne » touche les services jugés à l'étape 6, pas NabBlockly.
  is-active) { [ ! -e "$RACINE/en-panne" ] || [ "$3" = nabblockly.service ]; } && [ ! -e "$RACINE/inactif-$3" ] ;;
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
# visudo -c -q -f FICHIER : refuse si « visudo-refuse » existe. Sur un CIBLE.nouveau (après
# le déménagement), refuse si « visudo-refuse-nouveau » existe, et, si « couper » existe, tue
# la mise à jour en cours (coupure de courant).
case $4 in
  *.nouveau)
    if [ -e "$RACINE/couper" ]; then
      # Le verrou hérité de nabz-upgrade est lâché : une coupure ne laisse aucun processus.
      exec 9>&-
      pkill -KILL -f 'nabz-upgrade|installer-paquet'
      exit 1
    fi
    [ ! -e "$RACINE/visudo-refuse-nouveau" ] || exit 1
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
# systemd-run … flock VERROU systemctl ARGS… : une unité passagère, que systemd lance hors de
# la mise à jour : en arrière-plan, sans le verrou hérité (descripteur 9), avec le faux
# systemctl.
cat > outils/systemd-run <<'FIN'
#!/bin/sh
while [ "${1#--}" != "$1" ]; do shift; done
echo "systemd-run $*" >> "$RACINE/appels"
verrou=$2
shift 3
exec 9>&-
(flock "$verrou" "$SYSTEMCTL" "$@") > /dev/null 2>&1 &
FIN
# df -Pk DOSSIER : la place libre (Kio) est le contenu de « place-libre-ko », sinon beaucoup.
cat > outils/df <<'FIN'
#!/bin/sh
libre=$(cat "$RACINE/place-libre-ko" 2>/dev/null || echo 999999999)
echo "Filesystem 1024-blocks Used Available Capacity Mounted on"
echo "/dev/essai 999999999 0 $libre 0% /"
FIN
# mv dans le PATH des essais de coupure (dossier coupe-mv) : au deuxième « mv -T », si
# « couper-mv » existe, tue la mise à jour (coupure entre deux déménagements).
mkdir coupe-mv
cat > coupe-mv/mv <<FIN
#!/bin/sh
if [ "\$1" = -T ] && [ -e "\$RACINE/couper-mv" ]; then
  n=\$((\$(cat "\$RACINE/mv-compte" 2>/dev/null || echo 0) + 1))
  echo "\$n" > "\$RACINE/mv-compte"
  if [ "\$n" -eq 2 ]; then
    exec 9>&-
    pkill -KILL -f 'nabz-upgrade|installer-paquet'
    exit 1
  fi
fi
exec $(command -v mv) "\$@"
FIN
chmod 755 outils/* coupe-mv/mv
export SYSTEMCTL="$t/outils/systemctl" NGINX="$t/outils/nginx" VISUDO="$t/outils/visudo"
export CURL="$t/outils/curl" PSQL="$t/outils/psql" DF="$t/outils/df" SYSTEMD_RUN="$t/outils/systemd-run"
export ATTENTE=0 MESURES=3
export NABZ_RELEASES_URL=https://forge.test/latest.json

# Un lapin en 0.1.0, avec la clé publique de test, dont les données ont déjà déménagé dans
# /opt/nabz/donnees (le nabz-upgrade d'après la 0.1.3 ne voit que ce cas ; le déménagement
# depuis une 0.1.3 est essayé plus bas, avec le nabz-upgrade de la 0.1.3). SON_ANCIEN : un son
# du lapin, que la mise à jour remplace et que le retour arrière remet.
lapin() {
  # Une relance différée de NabBlockly d'un essai précédent ne doit rien écrire ici.
  pkill -f "flock $t/racine/" || true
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
  SON_ANCIEN=$RACINE/opt/nabz/donnees/nabweatherd/sounds/fr_FR/nabweatherd/no-data-error.mp3
  mkdir -p "$(dirname "$SON_ANCIEN")"
  echo "ancien son" > "$SON_ANCIEN"
  # Un service installé depuis une adresse (docs/applications-tierces.md) : ni arrêté, ni
  # relancé, ni retiré par une mise à jour de nabz ou son retour arrière.
  mkdir -p "$RACINE/opt/nabz-applis/potager"
  echo '{}' > "$RACINE/opt/nabz-applis/potager/manifeste.json"
  echo "service du potager" > "$RACINE/etc/systemd/system/nabz-appli-potager.service"
  forge_neuve
}
# Le service installé depuis une adresse est intact, et nabz-upgrade n'y a pas touché.
potager_intact() {
  [ -f "$RACINE/opt/nabz-applis/potager/manifeste.json" ] &&
    grep -qx "service du potager" "$RACINE/etc/systemd/system/nabz-appli-potager.service" &&
    ! grep -q nabz-appli-potager "$RACINE/appels"
}
# Revenu à une version d'avant la 1.2.0, qui ne le connaît pas : arrêté et désactivé, ses fichiers
# gardés.
potager_desactive() {
  [ -f "$RACINE/opt/nabz-applis/potager/manifeste.json" ] &&
    grep -qx "service du potager" "$RACINE/etc/systemd/system/nabz-appli-potager.service" &&
    grep -qx "systemctl disable --now nabz-appli-potager.service" "$RACINE/appels" &&
    journal | grep -q "nabz-appli-potager.service arrêtée et désactivée"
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
    # Pas de nabz-upgrade sur le lapin en 0.1.0, ou celui de la 0.1.3 (lapin_donnees).
    { [ ! -e "$RACINE/opt/nabz/bin/nabz-upgrade" ] ||
      cmp -s "$RACINE/opt/nabz/bin/nabz-upgrade" "$P/essais/nabz-upgrade-0.1.3"; } &&
    grep -qx "ancien site" "$RACINE/etc/nginx/sites-enabled/pynab" &&
    grep -qx "ancienne règle" "$RACINE/etc/sudoers.d/nabweb" &&
    grep -qx "ancien son" "$SON_ANCIEN" &&
    [ ! -e "$RACINE/opt/nabz/donnees/nabweatherd/sounds/nabweatherd/no-data-error.mp3" ] &&
    [ ! -e "$RACINE/opt/pynab/nabweatherd/sounds/nabweatherd/no-data-error.mp3" ] &&
    [ ! -e "$RACINE/etc/systemd/system/nabblockly.service.d/nabz.conf" ] &&
    [ ! -e "$RACINE/var/lib/nabz/upgrade-en-cours" ] && [ -z "$(ls -A "$RACINE/var/tmp")" ] &&
    journal | grep -q "retour à la version 0.1.0" &&
    journal | tail -n 1 | grep -q "^Échec à l'étape [56] : "
}
installe() { [ "$(version)" = 0.2.0 ] && journal | tail -n 1 | grep -q "7/7"; }
# Une mise à jour qui doit réussir ; sinon, son journal.
mettre_a_jour() { $up installer || { echo "ÉCHEC de la mise à jour, journal :"; journal; exit 1; }; }

lapin
# Un reste de l'ancienne interface (avant nabz 1.4) : les statiques sont remplacés en entier.
mkdir -p "$RACINE/opt/nabz/share/nabweb/static/nabweb/js"
echo ancien > "$RACINE/opt/nabz/share/nabweb/static/nabweb/js/jquery-3.3.1.min.js"
$up verifier > sortie
verifie "grep -qx installee=0.1.0 sortie && grep -qx disponible=0.2.0 sortie && grep -qx etat=nouvelle sortie" \
  "verifier : 0.1.0 installée, 0.2.0 publiée"

mettre_a_jour
verifie "installe" "installer : VERSION 0.2.0, journal 7/7"
verifie "grep -q 0.2.0 \$RACINE/opt/nabz/bin/nabz && [ -x \$RACINE/opt/nabz/bin/nabz-upgrade ]" "binaires installés"
verifie "[ -f \$RACINE/opt/nabz/share/nabweb/static/nabweb/nabz/nabz.css ]" "statiques installés"
verifie "[ ! -e \$RACINE/opt/nabz/share/nabweb/static/nabweb/js ]" "anciens statiques (jQuery) retirés"
verifie "cmp -s \$RACINE/opt/nabz/share/nabz-upgrade/signature-versions.pub cle.pub" "clé publique installée"
verifie "cmp -s \$RACINE/opt/nabz/share/applis/resolv.conf /depot/nabz-rs/nabweb-rs/applis-resolv.conf && [ \$(stat -c %a \$RACINE/opt/nabz/share/applis/resolv.conf) = 644 ]" \
  "resolv.conf des services tiers installé (0644), celui que leur unité monte"
verifie "grep -qx verify-signature \$RACINE/appels" "signature vérifiée par le nabweb-rs installé"
verifie "[ ! -e \$RACINE/opt/pynab ] && ! journal | grep -q -e déménagé -e \"arrêtés pendant\" && ! grep -q -e \"stop nabz.service\" -e \"stop nabweb.socket\" -e \"stop nabblockly\" \$RACINE/appels" \
  "données déjà déménagées : rien à déplacer, aucun service arrêté par l installation"
verifie "[ \"\$(stat -c %a \$RACINE/opt/nabz/donnees/nabweatherd/sounds/nabweatherd/no-data-error.mp3)\" = 644 ] && ! grep -qx \"ancien son\" \$RACINE/opt/nabz/donnees/nabweatherd/sounds/fr_FR/nabweatherd/no-data-error.mp3" \
  "sons ajoutés posés dans /opt/nabz/donnees (0644), l ancien remplacé"
verifie "! tar -tf \$RACINE/var/backups/nabz-0.1.0/fichiers.tar | grep -e ^opt/pynab -e ^opt/nabz/donnees | grep -q -v '\.mp3\$' && ! grep -q ^/opt/pynab \$RACINE/var/backups/nabz-0.1.0/remplaces" \
  "sauvegarde sans les données (seulement les sons que l archive remplace), liste sans /opt/pynab"
verifie "[ -f \$RACINE/etc/systemd/system/nabblockly.service.d/nabz.conf ] && grep -qx \"WorkingDirectory=/opt/nabz/donnees/nabblockly\" \$RACINE/etc/systemd/system/nabblockly.service.d/nabz.conf" \
  "surcharge de nabblockly.service posée"
verifie "grep -q nabweb.sock \$RACINE/etc/nginx/sites-enabled/pynab" "site nginx remplacé"
verifie "[ -x \$RACINE/lib/systemd/system-shutdown/nabboot ]" "crochet d arrêt de nabboot"
verifie "[ \"\$(stat -c %a \$RACINE/etc/sudoers.d/nabweb)\" = 440 ]" "règles sudo en 0440"
# La sauvegarde de la page Système : une règle, aux mots figés, la seule qui nomme nabzctl.
verifie "grep -qxF 'nabweb ALL=(root) NOPASSWD: /opt/nabz/bin/nabzctl backup -' \$RACINE/etc/sudoers.d/nabweb && [ \"\$(grep -v '^#' \$RACINE/etc/sudoers.d/nabweb | grep -c nabzctl)\" = 1 ]" \
  "règle sudo de la sauvegarde posée : nabzctl backup -, rien d autre de nabzctl"
verifie "[ ! -e \$RACINE/etc/sudoers.d/nabweb-volume ] && journal | grep -q \"règle sudo du volume non posée\"" \
  "sans nabz-volume : pas de règle du volume"
verifie "[ -z \"\$(find \$RACINE -name \"*.nouveau\" -o -name \"*.ancien\")\" ]" "aucun reste .nouveau ni .ancien"
verifie "grep -qx migrate \$RACINE/appels" "nabweb-rs migrate lancé"
verifie "grep -q \"systemctl enable nabz-upgrade-reprise.service\" \$RACINE/appels" "unité de reprise activée"
verifie "grep -q \"systemctl enable nabzctl-reprise.service\" \$RACINE/appels && [ -f \$RACINE/etc/systemd/system/nabzctl-reprise.service ]" \
  "unité de reprise des restaurations de nabzctl posée et activée"
verifie "[ \"\$(stat -c %a \$RACINE/run/nabz-upgrade.lock)\" = 600 ]" "verrou des mises à jour à root seul (0600)"
verifie "[ -x \$RACINE/opt/nabz/applis/sudoku/nabz-sudoku ] && [ -f \$RACINE/opt/nabz/applis/sudoku/manifeste.json ] && [ -f \$RACINE/etc/systemd/system/nabz-appli-sudoku.socket ] && [ -x \$RACINE/usr/local/sbin/nabweb-appli ]" \
  "Sudoku installé : dossier, programme, unités, outil sudo"
verifie "! grep -E \"systemctl (enable|start) nabz-appli\" \$RACINE/appels && grep -q \"try-restart nabz-appli-sudoku.service\" \$RACINE/appels" \
  "Sudoku ni activé ni démarré ; relancé seulement s il tourne (try-restart)"
verifie "potager_intact" "service installé depuis une adresse : ni relancé ni touché"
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
verifie "[ \$(stat -c %a \$RACINE/opt/nabz/donnees/nabchor/choreographies) = 755 ] && [ \$(stat -c %a \$RACINE/opt/nabz/donnees/nabchor/choreographies/nabchor) = 755 ] && [ \$(stat -c %a \$RACINE/opt/nabz/donnees/nabchor/etat) = 755 ]" \
  "chorégraphies : dossiers nabchor créés (bibliothèque et etat, lus par nabd-rs et nabz)"
verifie "[ \$(stat -c %a \$RACINE/opt/nabz/donnees/nabtags) = 755 ] && [ \$(stat -c %a \$RACINE/opt/nabz/donnees/nabtags/etat) = 755 ]" \
  "tags retenus : dossiers nabtags créés (etat, écrit par nabweb, lu par nabd-rs)"
verifie "[ \$(stat -c %a \$RACINE/opt/nabz/donnees/nabpodcastd) = 755 ] && [ \$(stat -c %a \$RACINE/opt/nabz/donnees/nabpodcastd/sounds/nabpodcastd/episodes) = 755 ]" \
  "podcasts : dossier des épisodes créé en 0755 (à nabz sur le lapin ; à blanc, sans propriétaire)"
verifie "! grep -E \"nabz-wifi|comitup\" \$RACINE/appels | grep -v \"is-enabled --quiet nabz-wifi.service\"" \
  "comitup en place : nabz-wifi ni démarré, ni activé, ni contrôlé ; comitup pas touché"
verifie "[ -x \$RACINE/opt/nabz/bin/nabz-bt ] && [ -f \$RACINE/etc/systemd/system/nabz-bt.socket ] && [ -x \$RACINE/opt/nabz/share/nabz-bt/activer-bluetooth.sh ] && [ ! -e \$RACINE/etc/udev ]" \
  "nabz-bt : binaire, unités et activer-bluetooth.sh posés ; pas de règle udev"
verifie "! grep -E \"systemctl (enable|start|mask).*(nabz-bt|bluetooth|hciuart)\" \$RACINE/appels && grep -qx \"systemctl stop nabz-bt.service\" \$RACINE/appels" \
  "nabz-bt : rien d activé ni démarré par la mise à jour ; un nabz-bt qui tourne est arrêté (sa socket relance le nouveau)"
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
verifie "grep -q \"systemctl stop nabz-appli-sudoku.service\" \$RACINE/appels && [ ! -e \$RACINE/opt/nabz/applis ] && [ ! -e \$RACINE/etc/systemd/system/nabz-appli-sudoku.socket ] && [ ! -e \$RACINE/usr/local/sbin/nabweb-appli ]" \
  "retour : Sudoku arrêté puis retiré (absent de la 0.1.0)"
verifie "potager_desactive" "retour à la 0.1.0 : service installé depuis une adresse arrêté et désactivé, gardé"
# Une application livrée par la nouvelle version a le nom d'une application installée depuis une
# adresse : installer-paquet.sh refuse, rien n'est installé, l'application reste.
lapin
mkdir -p "$RACINE/opt/nabz-applis/sudoku"
echo '{}' > "$RACINE/opt/nabz-applis/sudoku/manifeste.json"
refuse "$up installer" "Sudoku déjà installé depuis une adresse : échec"
verifie "revenu && journal | grep -q \"l'application sudoku, livrée par cette version de nabz, est déjà installée depuis une adresse\" && [ -f \$RACINE/opt/nabz-applis/sudoku/manifeste.json ] && [ ! -e \$RACINE/opt/nabz/applis/sudoku ]" \
  "nom pris par une application installée depuis une adresse : retour à la 0.1.0, elle reste"
verifie "[ -f \$RACINE/opt/nabz-applis/.verrou ]" "verrou des applications pris par la mise à jour"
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
verifie "! grep -E \"enable|disable|comitup\" \$RACINE/appels | grep -v -e \"is-enabled\" -e \"enable nabz-upgrade-reprise.service\" -e \"enable nabzctl-reprise.service\"" \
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
verifie "[ ! -e \$RACINE/opt/nabz/bin/nabz-bt ] && [ ! -e \$RACINE/etc/systemd/system/nabz-bt.socket ] && [ ! -e \$RACINE/opt/nabz/share/nabz-bt ] && grep -qx \"systemctl stop nabz-bt.socket nabz-bt.service\" \$RACINE/appels && ! grep -q \"start nabz-bt\" \$RACINE/appels" \
  "retour à une version sans nabz-bt : socket et service arrêtés, fichiers retirés, rien relancé"
# Retour à une version qui a nabz-bt, sa socket activée (activer-bluetooth.sh) : relancée.
lapin
echo ancien-bt > "$RACINE/opt/nabz/bin/nabz-bt"
echo ancienne-socket > "$RACINE/etc/systemd/system/nabz-bt.socket"
touch "$RACINE/active-nabz-bt.socket" "$RACINE/en-panne"
refuse "$up installer" "nabz-bt activé, services en panne : échec"
verifie "revenu && grep -qx ancien-bt \$RACINE/opt/nabz/bin/nabz-bt && grep -qx ancienne-socket \$RACINE/etc/systemd/system/nabz-bt.socket && grep -E \"nabz-bt.socket\" \$RACINE/appels | tail -n 1 | grep -qx \"systemctl restart --no-block nabz-bt.socket\"" \
  "retour à une version avec nabz-bt activé : anciens fichiers, socket relancée"
# Mise à jour réussie, socket de nabz-bt activée (après un retour arrière qui l'avait laissée
# arrêtée, par exemple) : nabz-bt arrêté avant le redémarrage de nabz, socket relancée.
lapin
echo ancien-bt > "$RACINE/opt/nabz/bin/nabz-bt"
echo ancienne-socket > "$RACINE/etc/systemd/system/nabz-bt.socket"
touch "$RACINE/active-nabz-bt.socket"
mettre_a_jour
verifie "installe && grep -qx \"systemctl restart --no-block nabz-bt.socket\" \$RACINE/appels" \
  "mise à jour, socket de nabz-bt activée : relancée"
verifie "[ \$(grep -nx 'systemctl stop nabz-bt.service' \$RACINE/appels | tail -n 1 | cut -d: -f1) -lt \$(grep -nx 'systemctl restart nabz.service' \$RACINE/appels | tail -n 1 | cut -d: -f1) ]" \
  "mise à jour : nabz-bt arrêté avant le redémarrage de nabz"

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
code=0
$up installer 2>sortie || code=$?
verifie "[ $code -eq 75 ]" "deux mises à jour à la fois : la seconde refuse (code 75)"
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

# ---- Déménagement des données de /opt/pynab vers /opt/nabz/donnees. Le lapin est en 0.1.3 :
# son nabz-upgrade est celui de la 0.1.3, tel que publié (essais/nabz-upgrade-0.1.3) ; c'est
# lui qui installe la nouvelle version et, si elle échoue, qui revient en arrière (le vrai
# chemin). Le nouveau nabz-upgrade ne défait un déménagement qu'au démarrage, en reprenant une
# installation coupée après sa propre pose.
ancien_up=$P/essais/nabz-upgrade-0.1.3
# Attend que la relance différée de NabBlockly (outils/systemd-run) ait fini : dix secondes au
# plus.
attendre_relance() {
  for _ in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20; do
    pgrep -f "flock $RACINE/" > /dev/null || return 0
    sleep 0.5
  done
}
# Le nabz-upgrade installé sur le lapin, puis la relance différée qu'il a peut-être laissée.
installe_up() {
  code=0
  "$RACINE/opt/nabz/bin/nabz-upgrade" "$@" || code=$?
  attendre_relance
  return "$code"
}
# Les données à déménager, relatives au dossier $1 : chemin, type, droits, propriétaire, cible
# des liens, et le début de l'empreinte des fichiers. (Les sons de nabweatherd, où la mise à
# jour ajoute les siens, sont vérifiés à part : SON_ANCIEN.)
photo() {
  (cd "$1" && find nabclockd/sounds nabsurprised/sounds nabchor nabtags nabpodcastd nabd/choreographies \
    nabblockly \( -type f -printf '%p f %m %U:%G ' -exec sh -c 'sha256sum < "$1" | cut -c1-16' _ {} \; \) \
    -o \( ! -type f -printf '%p %y %m %U:%G %l\n' \) | LC_ALL=C sort)
}
lapin_donnees() {
  lapin
  cp "$ancien_up" "$RACINE/opt/nabz/bin/nabz-upgrade"
  # Une 0.1.3 : pas de dossier des données, le son du lapin dans /opt/pynab.
  rm -rf "$RACINE/opt/nabz/donnees"
  A=$RACINE/opt/pynab
  SON_ANCIEN=$A/nabweatherd/sounds/fr_FR/nabweatherd/no-data-error.mp3
  mkdir -p "$(dirname "$SON_ANCIEN")"
  echo "ancien son" > "$SON_ANCIEN"
  mkdir -p "$A/venv/bin" "$A/nabclockd/sounds/sleep" "$A/nabsurprised/sounds/nabsurprised/respirations" \
    "$A/nabchor/choreographies/nabchor" "$A/nabchor/etat" "$A/nabtags/etat" \
    "$A/nabpodcastd/sounds/nabpodcastd/episodes" "$A/nabd/choreographies" "$A/nabweb" \
    "$A/nabblockly/_build/default/rel/nabblockly/releases/0.1.0" "$A/nabblockly/config" \
    "$A/nabblockly/sounds/fr_FR" "$t/ailleurs/sounds" "$RACINE/lib/systemd/system"
  echo python > "$A/venv/bin/python3"
  echo x > "$A/manage.py"
  echo x > "$A/nabclockd/models.py"
  echo souffle > "$A/nabsurprised/sounds/nabsurprised/respirations/R01.mp3"
  # Un lien relatif d'un service à l'autre, comme ceux des sons de pynab, et un lien relatif
  # vers le code Python (qui ne déménage pas : il ne mènera plus nulle part).
  ln -s ../../../nabsurprised/sounds/nabsurprised/respirations/R01.mp3 "$A/nabclockd/sounds/sleep/R01.mp3"
  ln -s ../../models.py "$A/nabclockd/sounds/sleep/modele"
  echo nez > "$A/nabd/choreographies/vert.chor"
  echo danse > "$A/nabchor/choreographies/nabchor/danse.chor"
  echo '{}' > "$A/nabchor/etat/usages.json"
  echo '{}' > "$A/nabtags/etat/tags.json"
  echo episode > "$A/nabpodcastd/sounds/nabpodcastd/episodes/1.mp3"
  echo vm > "$A/nabblockly/config/vm.args"
  # /opt/pynab écrit en texte dans la release : signalé au journal.
  echo '[{nabblockly, [{sons, "/opt/pynab/nabblockly/sounds"}]}].' > "$A/nabblockly/config/sys.config"
  echo son > "$A/nabblockly/sounds/fr_FR/a.mp3"
  # La release de NabBlockly (rebar3 en dev_mode) : des liens absolus vers son dossier.
  ln -s /opt/pynab/nabblockly/config/vm.args "$A/nabblockly/_build/default/rel/nabblockly/releases/0.1.0/vm.args"
  # L'unité de pynab (deux lignes surchargées) ; une ExecReload qui citerait /opt/pynab est
  # signalée.
  printf '[Service]\nWorkingDirectory=/opt/pynab/nabblockly\nExecStart=%s foreground\nExecReload=%s reload\n' \
    /opt/pynab/nabblockly/_build/default/rel/nabblockly/bin/nabblockly \
    /opt/pynab/nabblockly/_build/default/rel/nabblockly/bin/nabblockly > "$RACINE/lib/systemd/system/nabblockly.service"
  mkdir -p "$A/nabblockly/_build/default/rel/nabblockly/bin"
  printf '#!/bin/sh\n' > "$A/nabblockly/_build/default/rel/nabblockly/bin/nabblockly"
  chmod 755 "$A/nabblockly/_build/default/rel/nabblockly/bin/nabblockly"
  # L'unité chargée au démarrage du lapin : celle de pynab.
  echo /opt/pynab/nabblockly/_build/default/rel/nabblockly/bin/nabblockly > "$RACINE/nabblockly-chargee"
  # Un service en lien symbolique : jamais suivi ni déplacé.
  ln -s "$t/ailleurs" "$A/nablien"
  # Propriétaires et droits à garder (ceux de dietpi, nabweb et nabz sur le lapin ; dietpi
  # possède /opt/pynab).
  chown 1000:1000 "$A"
  chown -R 1000:1000 "$A/nabclockd" "$A/nabblockly"
  chmod 750 "$A/nabclockd/sounds"
  chown 1001:1001 "$A/nabchor/etat" "$A/nabchor/choreographies/nabchor" "$A/nabtags/etat"
  chown 1002:1002 "$A/nabpodcastd/sounds/nabpodcastd/episodes" "$A/nabpodcastd/sounds/nabpodcastd/episodes/1.mp3"
  photo "$A" > "$t/photo-avant"
  # Après le déménagement : les liens absolus de NabBlockly visent le nouveau dossier, les sons
  # et chorégraphies des services sont à root (nabclockd était à dietpi).
  sed -e 's| /opt/pynab/nabblockly/| /opt/nabz/donnees/nabblockly/|' \
    -e '/^nabclockd\//s/ 1000:1000 / 0:0 /' "$t/photo-avant" > "$t/photo-demenagee"
  # Ramenées par le nouveau nabz-upgrade : à leur place, à root.
  sed -e '/^nabclockd\//s/ 1000:1000 / 0:0 /' "$t/photo-avant" > "$t/photo-ramenee"
}
# Les données sont à l'ancien endroit, telles qu'avant (ou telles que la photo $1), et rien
# n'en reste au nouveau.
donnees_revenues() {
  photo "$RACINE/opt/pynab" | cmp -s - "${1:-$t/photo-avant}" && [ ! -e "$RACINE/opt/nabz/donnees" ] &&
    [ -L "$RACINE/opt/pynab/nablien" ] && [ -f "$RACINE/opt/pynab/venv/bin/python3" ]
}
donnees_demenagees() {
  photo "$RACINE/opt/nabz/donnees" | cmp -s - "$t/photo-demenagee" &&
    [ -z "$(cd "$RACINE/opt/pynab" && find . -name sounds -o -name choreographies -o -name etat -o -name nabblockly)" ] &&
    [ -L "$RACINE/opt/pynab/nablien" ] && [ -f "$RACINE/opt/pynab/venv/bin/python3" ] &&
    [ -f "$RACINE/opt/pynab/nabclockd/models.py" ]
}
# La socket de nabweb relancée sans attendre après son arrêt ; NabBlockly, arrêté, confié à
# une unité passagère qui attend la fin de la mise à jour.
relances() {
  grep -q "systemctl stop nabweb.socket" "$RACINE/appels" &&
    grep -q "systemctl start --no-block nabweb.socket" "$RACINE/appels" &&
    awk '/systemctl stop nabblockly.service/ { a = NR }
      /systemd-run flock .*nabz-upgrade.lock systemctl start --no-block nabblockly.service/ { r = NR }
      END { exit !(a && r > a) }' "$RACINE/appels"
}
# Attend la relance différée de NabBlockly (dix secondes au plus) : vrai si elle a démarré le
# programme sous le dossier $1 (qui existe à ce moment-là), et jamais d'ailleurs.
nabblockly_demarre() {
  for _ in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20; do
    grep -q "^nabblockly \(démarré\|refusé\)" "$RACINE/appels" && break
    sleep 0.5
  done
  grep -q "^nabblockly démarré : $1/" "$RACINE/appels" &&
    ! grep "^nabblockly \(démarré\|refusé\)" "$RACINE/appels" | grep -v -q "^nabblockly démarré : $1/"
}

# Le vrai chemin : la 0.1.3 installe la nouvelle version, qui déménage les données.
lapin_donnees
verifie "\"$ancien_up\" comparer 0.2.0 0.1.0 && grep -q 'rm -rf \"\$RACINE/opt/nabz\"' \"$ancien_up\"" \
  "nabz-upgrade de la 0.1.3 : son retour arrière vide /opt/nabz (d où la copie des données)"
installe_up installer || { journal; exit 1; }
verifie "installe && donnees_demenagees" \
  "0.1.3 -> nouvelle : données déménagées (propriétaires, droits, liens), code Python laissé"
verifie "[ \"\$(stat -c %U \$RACINE/opt/nabz/donnees/nabclockd/sounds)\" = root ] && [ \"\$(stat -c %u \$RACINE/opt/nabz/donnees/nabchor/etat)\" = 1001 ] && [ \"\$(stat -c %u \$RACINE/opt/nabz/donnees/nabpodcastd/sounds/nabpodcastd/episodes/1.mp3)\" = 1002 ] && [ \"\$(stat -c %u \$RACINE/opt/nabz/donnees/nabblockly)\" = 1000 ]" \
  "sons et chorégraphies des services à root ; dossiers de nabweb et nabz, et NabBlockly, gardés"
verifie "[ \"\$(readlink \$RACINE/opt/nabz/donnees/nabclockd/sounds/sleep/R01.mp3)\" = ../../../nabsurprised/sounds/nabsurprised/respirations/R01.mp3 ] && [ -f \$RACINE/opt/nabz/donnees/nabclockd/sounds/sleep/R01.mp3 ]" \
  "lien relatif entre services gardé et résolu"
verifie "journal | grep -q \"lien qui ne mène nulle part : .*/opt/nabz/donnees/nabclockd/sounds/sleep/modele\"" \
  "lien relatif vers le code Python, qui ne mène plus nulle part : signalé au journal"
verifie "[ \"\$(readlink \$RACINE/opt/nabz/donnees/nabblockly/_build/default/rel/nabblockly/releases/0.1.0/vm.args)\" = /opt/nabz/donnees/nabblockly/config/vm.args ]" \
  "NabBlockly : lien absolu de la release réécrit"
verifie "journal | grep -q \"NabBlockly : /opt/pynab encore écrit dans .*/nabblockly/config/sys.config\" && journal | grep -q \"ligne non surchargée qui cite /opt/pynab : ExecReload=\"" \
  "NabBlockly : /opt/pynab écrit dans la release ou dans son unité, signalé au journal"
verifie "journal | grep -e \"arrêtés pendant\" -e \"déménagé :\" | head -n 1 | grep -qx \"arrêtés pendant le déménagement : nabz.service nabweb.socket nabweb.service nabblockly.service\"" \
  "nabz, nabweb (socket et service) et NabBlockly arrêtés avant le premier déménagement"
verifie "relances && ! grep -q \"start --no-block nabz\" \$RACINE/appels" \
  "socket de nabweb relancée, NabBlockly confié à une relance différée ; nabz laissé à l étape 6"
verifie "nabblockly_demarre /opt/nabz/donnees/nabblockly" \
  "NabBlockly relancé après la mise à jour, depuis son nouveau dossier (unité surchargée chargée)"
verifie "tar -tf \$RACINE/var/backups/nabz-0.1.0/fichiers.tar | grep -qx opt/pynab/nabchor/etat/usages.json" \
  "sauvegarde de la 0.1.3 : copie des données à déménager"
# Relancé, l'installateur ne déplace plus rien, n'arrête rien et ne change rien.
rm -rf "$t/deb" && mkdir "$t/deb" && tar -C "$t/deb" -xzf forge.ref/nabz-0.2.0-armv6.tar.gz
: > "$RACINE/appels"
"$t/deb/nabz-0.2.0/installer-paquet.sh" "$t/deb/nabz-0.2.0" > sortie
attendre_relance
verifie "! grep -q -e déménagé -e \"arrêtés pendant\" sortie && ! grep -q \"stop \" \$RACINE/appels && donnees_demenagees" \
  "installateur relancé : rien à déménager, rien d arrêté, rien de changé"
"$t/deb/nabz-0.2.0/installer-paquet.sh" --liste "$t/deb/nabz-0.2.0" > liste
verifie "! grep -q '^/opt/pynab' liste" "après le déménagement : --liste ne cite plus /opt/pynab"

# Échec de la nouvelle version (étape 6) : le retour arrière de la 0.1.3 (/opt/nabz vidé,
# sauvegarde remise) rend les données à /opt/pynab, telles qu'avant.
lapin_donnees
touch "$RACINE/en-panne"
refuse "installe_up installer" "0.1.3, services en panne : échec"
verifie "revenu && donnees_revenues" "retour arrière par la 0.1.3 : données remises à /opt/pynab, telles qu avant"
verifie "nabblockly_demarre /opt/pynab/nabblockly" \
  "échec à l étape 6 : NabBlockly relancé après le retour arrière, dans /opt/pynab (pas dans l arbre effacé)"

# Échec dans l'installateur après l'arrêt de NabBlockly (visudo refuse une règle après le
# déménagement) : la socket de nabweb et NabBlockly sont relancés à sa sortie, avant le retour
# arrière de la 0.1.3 (qui ne les connaît pas).
lapin_donnees
touch "$RACINE/visudo-refuse-nouveau"
refuse "installe_up installer" "0.1.3, échec dans l installateur après le déménagement"
verifie "revenu && donnees_revenues && relances && nabblockly_demarre /opt/pynab/nabblockly" \
  "échec de l installateur : socket relancée, NabBlockly relancé après le retour arrière, dans /opt/pynab"

# NabBlockly arrêté exprès : ni arrêté, ni relancé.
lapin_donnees
touch "$RACINE/inactif-nabblockly.service"
installe_up installer || { journal; exit 1; }
verifie "installe && donnees_demenagees && ! grep -q -e \"stop nabblockly\" -e \"systemd-run\" -e \"^nabblockly démarré\" \$RACINE/appels" \
  "NabBlockly arrêté exprès : ni arrêté ni relancé par le déménagement"

# Une destination déjà prise : refus avant d'arrêter ou de déplacer quoi que ce soit ; le
# retour arrière de la 0.1.3 remet tout (sa sauvegarde a copié tout /opt/nabz).
lapin_donnees
mkdir -p "$RACINE/opt/nabz/donnees/nabsurprised/sounds"
echo autre > "$RACINE/opt/nabz/donnees/nabsurprised/sounds/autre.mp3"
refuse "installe_up installer" "destination déjà prise : échec"
verifie "revenu && photo \$RACINE/opt/pynab | cmp -s - \$t/photo-avant && grep -qx autre \$RACINE/opt/nabz/donnees/nabsurprised/sounds/autre.mp3 && journal | grep -q \"/opt/nabz/donnees/nabsurprised/sounds existe déjà ; rien n'est changé\"" \
  "destination déjà prise : rien d écrasé, données et autre.mp3 à leur place"
verifie "! grep -q -e \"stop nabblockly\" -e \"stop nabweb.socket\" -e \"stop nabz.service\" \$RACINE/appels" \
  "destination déjà prise : rien d arrêté"

# Arbre de NabBlockly modifiable par un autre que root et dietpi : refus, rien de changé.
lapin_donnees
chown 1001 "$A/nabblockly/config"
photo "$A" > "$t/photo-avant"
refuse "installe_up installer" "arbre de NabBlockly modifiable par nabweb : échec"
verifie "revenu && donnees_revenues && journal | grep -q \"modifiable par un autre que root\" && ! grep -q \"stop nabblockly\" \$RACINE/appels" \
  "arbre de NabBlockly peu sûr : rien d arrêté ni de déplacé"

# Un dossier de sons modifiable par le groupe : refus, rien de changé (pas de chmod réparateur).
lapin_donnees
chmod 775 "$A/nabclockd/sounds/sleep"
photo "$A" > "$t/photo-avant"
refuse "installe_up installer" "dossier de sons modifiable par le groupe : échec"
verifie "revenu && donnees_revenues && journal | grep -q \"un dossier de /opt/pynab/nabclockd/sounds est modifiable\" && ! grep -q \"stop nab\(z.service\|blockly\)\" \$RACINE/appels" \
  "dossier de sons modifiable par le groupe : rien d arrêté ni de déplacé, droits laissés"

# Place insuffisante dans /var/backups pour la copie de la 0.1.3 : --liste refuse, la 0.1.3
# s'arrête à l'étape 4, rien n'a changé.
lapin_donnees
echo 1000 > "$RACINE/place-libre-ko"
refuse "installe_up installer" "place insuffisante : échec"
verifie "[ \"\$(version)\" = 0.1.0 ] && donnees_revenues && [ ! -e \$RACINE/var/lib/nabz/upgrade-en-cours ] && journal | grep -q \"place insuffisante dans /var/backups\" && journal | tail -n 1 | grep -q \"^Échec à l'étape 4 : \" && ! grep -q \"stop \" \$RACINE/appels" \
  "place insuffisante : arrêt à l étape 4, rien de changé"
rm "$RACINE/place-libre-ko"

# Liens piégés (un nom avec une fin de ligne qui finit par un chemin du système, un dossier
# intermédiaire en lien vers ailleurs, dans des dossiers que nabweb et nabz écrivent ; une
# cible avec « .. » dans NabBlockly) : rien n'est réécrit hors de nabblockly/, ni ce « .. ».
# Un lien à la place d'un dossier de données : jamais déménagé, signalé.
lapin_donnees
nl='
'
mkdir -p "$RACINE/etc/systemd/system" "$t/hors" "$A/nabchor/etat/a$nl$RACINE/etc/systemd/system" "$A/nabradio"
ln -s /opt/pynab/nabblockly/config/vm.args "$RACINE/etc/systemd/system/systeme-lien"
ln -s /opt/pynab/nabblockly/config/vm.args "$A/nabchor/etat/a$nl$RACINE/etc/systemd/system/systeme-lien"
ln -s /opt/pynab/nabblockly/config/vm.args "$t/hors/lien"
ln -s "$t/hors" "$A/nabpodcastd/sounds/nabpodcastd/episodes/sous"
ln -s /opt/pynab/../../etc/passwd "$A/nabblockly/remonte"
ln -s ../nabclockd/sounds "$A/nabradio/sounds"
# Des noms qui voudraient fabriquer des lignes du journal : dans un dossier de nabweb (jamais
# parcouru), et dans un dossier de sons (écrits sans leurs caractères de contrôle).
ln -s nulle-part "$A/nabchor/etat/x${nl}FAUX nabweb"
ln -s nulle-part "$A/nabclockd/sounds/a${nl}FAUX sons"
installe_up installer || { journal; exit 1; }
verifie "installe && [ \"\$(readlink \$RACINE/etc/systemd/system/systeme-lien)\" = /opt/pynab/nabblockly/config/vm.args ] && [ \"\$(readlink \$t/hors/lien)\" = /opt/pynab/nabblockly/config/vm.args ]" \
  "liens piégés : rien de réécrit hors du dossier des données"
verifie "[ \"\$(readlink \"\$RACINE/opt/nabz/donnees/nabchor/etat/a\$nl\$RACINE/etc/systemd/system/systeme-lien\")\" = /opt/pynab/nabblockly/config/vm.args ]" \
  "liens hors de nabblockly/ jamais réécrits (dossiers de nabweb et nabz)"
verifie "[ \"\$(readlink \$RACINE/opt/nabz/donnees/nabblockly/remonte)\" = /opt/pynab/../../etc/passwd ] && journal | grep -q \"lien laissé tel quel\"" \
  "NabBlockly : cible avec « .. » laissée telle quelle"
verifie "[ -L \$RACINE/opt/pynab/nabradio/sounds ] && journal | grep -q \"lien jamais déménagé, à ranger à la main : /opt/pynab/nabradio/sounds\"" \
  "lien à la place d un dossier de données : laissé, signalé"
verifie "! journal | grep -q \"^FAUX\" && journal | grep -q \"lien qui ne mène nulle part : .*/nabclockd/sounds/aFAUX sons\" && ! journal | grep -q \"nulle part : .*nabchor/etat\"" \
  "journal : noms sans caractères de contrôle, dossiers de nabweb jamais parcourus"

# Après le retrait de Python (/opt/pynab parti), plus de lien à réécrire : NabBlockly (à dietpi)
# n'est ni vérifié ni signalé à chaque mise à jour.
rm -rf "$RACINE/opt/pynab" "$RACINE/opt/nabz/donnees/nabblockly/remonte"
"$t/deb/nabz-0.2.0/installer-paquet.sh" "$t/deb/nabz-0.2.0" > sortie 2>&1
verifie "! grep -q \"non réécrits\" sortie && [ \"\$(stat -c %u \$RACINE/opt/nabz/donnees/nabblockly)\" = 1000 ]" \
  "après le retrait de Python : pas de faux avertissement sur NabBlockly"

# La fenêtre restante (docs/mise-a-jour.md) : migrate écrit un épisode après l'installation.
# Retour par la 0.1.3 (étape 5 ratée) : il est perdu avec /opt/nabz, le reste revient.
lapin_donnees
touch "$RACINE/migrate-ecrit" "$RACINE/migrate-en-panne"
refuse "installe_up installer" "épisode écrit après l installation, migrate raté : échec"
verifie "revenu && donnees_revenues && [ ! -e \$RACINE/opt/pynab/nabpodcastd/sounds/nabpodcastd/episodes/2.mp3 ]" \
  "retour par la 0.1.3 : données d avant remises ; l épisode écrit après l installation est perdu (fenêtre connue)"
# Coupure au même moment, reprise au démarrage par le nouveau nabz-upgrade : il est ramené.
lapin_donnees
touch "$RACINE/migrate-ecrit" "$RACINE/migrate-coupe"
refuse "installe_up installer" "épisode écrit après l installation, puis coupure"
rm "$RACINE/migrate-coupe"
installe_up reprendre
verifie "grep -qx nouvel-episode \$RACINE/opt/pynab/nabpodcastd/sounds/nabpodcastd/episodes/2.mp3 && rm \$RACINE/opt/pynab/nabpodcastd/sounds/nabpodcastd/episodes/2.mp3 && donnees_revenues \$t/photo-ramenee" \
  "reprise par le nouveau nabz-upgrade : l épisode écrit après l installation est ramené avec le reste"

# Coupure pendant l'installation, après la pose du nouveau nabz-upgrade : au démarrage, la
# reprise est faite par lui (ramener : les données reviennent par mv).
lapin_donnees
touch "$RACINE/couper"
refuse "installe_up installer" "0.1.3, installation coupée après la pose du nouveau nabz-upgrade"
rm "$RACINE/couper"
verifie "[ -f \$RACINE/var/lib/nabz/upgrade-en-cours ] && [ -d \$RACINE/opt/nabz/donnees/nabclockd/sounds ] && grep -q '^ramener()' \$RACINE/opt/nabz/bin/nabz-upgrade" \
  "coupure : données déjà déménagées, nouveau nabz-upgrade posé, témoin présent"
: > "$RACINE/appels"
installe_up reprendre
verifie "[ \"\$(version)\" = 0.1.0 ] && grep -qx ancien \$RACINE/opt/nabz/bin/nabz && donnees_revenues \$t/photo-ramenee" \
  "reprise au démarrage par le nouveau : données remises à /opt/pynab (sons des services à root)"
# Coupée avant la pose des sons de l'archive : le son du lapin, déménagé, revient intact (les
# données sont ramenées avant que les sons de l'archive soient retirés).
verifie "grep -qx \"ancien son\" \"\$SON_ANCIEN\" && [ ! -e \$RACINE/opt/nabz/donnees ]" \
  "reprise par le nouveau : son du lapin ramené intact avec son dossier"
verifie "! grep -q nabblockly \$RACINE/appels" "reprise au démarrage : NabBlockly pas démarré par la reprise (pas d attente circulaire)"
# nabd-rs.service est Before=nabblockly.service, et la reprise Before=nabd-rs.service : un
# démarrage de NabBlockly qui attendrait sa fin, pendant la reprise, bloquerait le démarrage.
verifie "grep -q '^Before=.* nabblockly.service' $P/nabz-upgrade-reprise.service && ! grep -h 'SYSTEMCTL start' $up $P/installer-paquet.sh | grep -v -q -- --no-block" \
  "NabBlockly : reprise ordonnée avant lui, jamais démarré en attendant la fin"
# Reprise interrompue à son tour (données à moitié ramenées) : relancée, elle finit.
lapin_donnees
touch "$RACINE/couper"
refuse "installe_up installer" "0.1.3, installation coupée (reprise coupée)"
rm "$RACINE/couper"
mkdir -p "$RACINE/opt/pynab/nabchor"
mv "$RACINE/opt/nabz/donnees/nabchor/etat" "$RACINE/opt/pynab/nabchor/etat"
installe_up reprendre
verifie "donnees_revenues \$t/photo-ramenee" "reprise après un retour à moitié fait : données remises"

# Coupure entre deux déménagements, avant la pose du nouveau nabz-upgrade : la reprise est
# faite par celui de la 0.1.3, qui remet sa copie.
lapin_donnees
touch "$RACINE/couper-mv"
refuse "PATH=$t/coupe-mv:\$PATH \$RACINE/opt/nabz/bin/nabz-upgrade installer" \
  "0.1.3, coupure entre deux déménagements"
rm "$RACINE/couper-mv"
verifie "[ -f \$RACINE/var/lib/nabz/upgrade-en-cours ] && cmp -s \$RACINE/opt/nabz/bin/nabz-upgrade $ancien_up && [ -d \$RACINE/opt/nabz/donnees/nabchor/choreographies ] && [ -d \$RACINE/opt/pynab/nabchor/etat ]" \
  "coupure entre deux mv : un dossier déménagé, les autres pas, nabz-upgrade de la 0.1.3"
installe_up reprendre
verifie "[ \"\$(version)\" = 0.1.0 ] && grep -qx ancien \$RACINE/opt/nabz/bin/nabz && donnees_revenues && [ ! -e \$RACINE/var/lib/nabz/upgrade-en-cours ]" \
  "reprise par la 0.1.3 : sa copie remise, données telles qu avant"

# Déménagement à moitié fait (installation arrêtée net, reprise ratée) : l'installateur finit.
lapin_donnees
mkdir -p "$RACINE/opt/nabz/donnees/nabclockd"
mv "$RACINE/opt/pynab/nabclockd/sounds" "$RACINE/opt/nabz/donnees/nabclockd/sounds"
"$t/deb/nabz-0.2.0/installer-paquet.sh" "$t/deb/nabz-0.2.0" > sortie
attendre_relance
verifie "donnees_demenagees && ! grep -q 'déménagé : /opt/pynab/nabclockd/sounds' sortie" \
  "déménagement repris : le reste déplacé"

# Trois mises à jour : la 0.1.3 déménage (sa sauvegarde a la copie des données), puis deux
# avec le nouveau nabz-upgrade : la copie part avec la rotation, le dossier des données n'est
# jamais touché, les listes ne citent plus /opt/pynab.
lapin_donnees
installe_up installer || { journal; exit 1; }
touch -d 2020-01-01 "$RACINE/var/backups/nabz-0.1.0"
echo 0.1.8 > "$RACINE/opt/nabz/VERSION"
installe_up installer || { journal; exit 1; }
verifie "installe && donnees_demenagees && [ -d \$RACINE/var/backups/nabz-0.1.0 ] && ! grep -q ^/opt/pynab \$RACINE/var/backups/nabz-0.1.8/remplaces && ! tar -tf \$RACINE/var/backups/nabz-0.1.8/fichiers.tar | grep -q -e ^opt/pynab -e '^opt/nabz/donnees/nab\(clockd\|chor\|blockly\)'" \
  "deuxième mise à jour : copie de la 0.1.3 gardée, données ni copiées ni déplacées"
touch -d 2021-01-01 "$RACINE/var/backups/nabz-0.1.8"
echo 0.1.9 > "$RACINE/opt/nabz/VERSION"
installe_up installer || { journal; exit 1; }
verifie "installe && donnees_demenagees && [ \"\$(ls \$RACINE/var/backups | tr \"\\n\" \" \")\" = \"nabz-0.1.8 nabz-0.1.9 \" ]" \
  "troisième mise à jour : la copie de la 0.1.3 part avec la rotation"
# Puis un échec : le retour arrière du nouveau nabz-upgrade ne touche pas aux données.
echo 0.1.9 > "$RACINE/opt/nabz/VERSION"
touch "$RACINE/en-panne"
refuse "installe_up installer" "après le déménagement, services en panne : échec"
verifie "donnees_demenagees && [ -f \$RACINE/opt/nabz/donnees/nabweatherd/sounds/nabweatherd/no-data-error.mp3 ] && grep -q 0.2.0 \$RACINE/opt/nabz/bin/nabz" \
  "retour arrière après le déménagement : dossier des données intact, ancienne version remise"

# À blanc, en utilisateur normal (nobody) : tout se fait sous RACINE, sans changer de
# propriétaire.
blanc=$t/blanc
rm -rf "$blanc" && mkdir -p "$blanc/racine/opt/pynab/nabclockd/sounds" "$blanc/racine/opt/nabz"
echo son > "$blanc/racine/opt/pynab/nabclockd/sounds/a.mp3"
cp -R "$t/deb" "$t/outils" "$blanc/"
chown -R 65534:65534 "$blanc"
chmod 755 "$t"
verifie "setpriv --reuid=65534 --regid=65534 --clear-groups env RACINE=$blanc/racine SYSTEMCTL=$blanc/outils/systemctl VISUDO=$blanc/outils/visudo DF=$blanc/outils/df SYSTEMD_RUN=$blanc/outils/systemd-run $blanc/deb/nabz-0.2.0/installer-paquet.sh $blanc/deb/nabz-0.2.0 > sortie 2>&1" \
  "à blanc en utilisateur normal : installation faite"
verifie "[ -f $blanc/racine/opt/nabz/donnees/nabclockd/sounds/a.mp3 ] && [ -f $blanc/racine/opt/nabz/VERSION ] && [ \"\$(stat -c %u $blanc/racine/opt/nabz/donnees/nabclockd/sounds/a.mp3)\" = 65534 ]" \
  "à blanc en utilisateur normal : données déménagées, propriétaires laissés"
chmod 700 "$t"

# retrait-python.sh, à blanc : un lapin passé à nabz, données déménagées dans
# /opt/nabz/donnees ; il ne reste dans /opt/pynab que le code Python et ses venv.
rp=$P/retrait-python.sh
lapin_pynab() {
  rm -rf "$t/racine" && export RACINE="$t/racine"
  for d in opt/pynab/venv/bin opt/pynab/venv.avant-main opt/pynab/nabclockd opt/pynab/nabchor \
    opt/pynab/nabweb opt/nabz/bin opt/nabz/donnees/nabclockd/sounds opt/nabz/donnees/nabblockly \
    lib/systemd/system lib/systemd/system-shutdown etc/systemd/system etc/nginx/sites-enabled; do
    mkdir -p "$RACINE/$d"
  done
  echo x > "$RACINE/opt/pynab/manage.py"
  echo x > "$RACINE/opt/pynab/nabclockd/models.py"
  echo son > "$RACINE/opt/nabz/donnees/nabclockd/sounds/a.mp3"
  touch "$RACINE/opt/nabz/bin/nabweb-rs" "$RACINE/lib/systemd/system-shutdown/nabboot.py"
  for u in nabclockd.service nabweb.service nabweb-boot.service nabblockly.service; do touch "$RACINE/lib/systemd/system/$u"; done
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
verifie "intact && grep -q \"à supprimer\" sortie && grep -q \"/opt/pynab (\" sortie" "retrait : aperçu au futur (/opt/pynab entier), rien supprimé"
refuse "$rp < /dev/null > sortie" "retrait : fin de l entrée refusée"
verifie "intact && grep -q Abandon sortie" "retrait : fin de l entrée, rien supprimé"
rm "$RACINE/base-adoptee"
refuse "$rp --oui 2>sortie" "retrait : base non adoptée refusée"
verifie "intact && grep -q \"pas adoptée\" sortie" "retrait : base non adoptée, rien supprimé"
touch "$RACINE/base-adoptee"
echo "  location /static/ { root /opt/pynab/nabweb; }" > "$RACINE/etc/nginx/sites-enabled/pynab"
refuse "$rp --oui 2>/dev/null" "retrait : site nginx encore sur /opt/pynab refusé"
verifie "intact" "retrait : site nginx, rien supprimé"
# Des données encore dans /opt/pynab (déménagement pas fait ou pas fini) : refus.
for vivante in nabclockd/sounds nabd/choreographies nabchor/etat nabblockly; do
  lapin_pynab
  mkdir -p "$RACINE/opt/pynab/$vivante"
  refuse "$rp --oui 2>sortie" "retrait : donnée vivante /opt/pynab/$vivante refusée"
  verifie "intact && grep -q \"données encore dans /opt/pynab : /opt/pynab/$vivante\" sortie" \
    "retrait : /opt/pynab/$vivante nommée, rien supprimé"
done
# Un lien à la place d'un dossier de données (jamais déménagé) : refus, avec la même règle que
# le déménagement.
lapin_pynab
mkdir -p "$RACINE/opt/pynab/nabradio"
ln -s ../nabclockd "$RACINE/opt/pynab/nabradio/sounds"
refuse "$rp --oui 2>sortie" "retrait : lien à la place d un dossier de données refusé"
verifie "intact && grep -q \"lien jamais déménagé, à ranger à la main : /opt/pynab/nabradio/sounds\" sortie" \
  "retrait : lien nommé, rien supprimé"
# Un lien du dossier des données qui vise encore /opt/pynab : refus.
lapin_pynab
ln -s /opt/pynab/nabclockd/models.py "$RACINE/opt/nabz/donnees/nabclockd/sounds/vieux"
refuse "$rp --oui 2>sortie" "retrait : lien de /opt/nabz/donnees vers /opt/pynab refusé"
verifie "intact && grep -q \"visent encore /opt/pynab : .*/nabclockd/sounds/vieux\" sortie" \
  "retrait : lien vers /opt/pynab nommé, rien supprimé"
# Un lien vers /opt/pynab dans un dossier de nabweb : jamais parcouru, ne bloque pas le retrait.
lapin_pynab
mkdir -p "$RACINE/opt/nabz/donnees/nabchor/etat"
ln -s /opt/pynab/nabclockd/models.py "$RACINE/opt/nabz/donnees/nabchor/etat/piege"
verifie "$rp --oui > sortie 2>&1 && [ ! -e \$RACINE/opt/pynab ]" \
  "retrait : un lien posé dans un dossier de nabweb ne le bloque pas"
# Une mise à jour en cours (son verrou tenu) : refus.
lapin_pynab
mkdir -p "$RACINE/run"
refuse "flock \$RACINE/run/nabz-upgrade.lock $rp --oui 2>sortie" "retrait : mise à jour en cours refusée"
verifie "intact && grep -q \"mise à jour de nabz est en cours\" sortie" "retrait : mise à jour en cours, rien supprimé"
# Des données réapparues pendant le retrait (vérifiées encore juste avant de supprimer) : refus.
lapin_pynab
cat > "$t/outils/systemctl-donnees" <<FIN
#!/bin/sh
if [ "\$1" = daemon-reload ]; then mkdir -p "\$RACINE/opt/pynab/nabclockd/sounds"; fi
exec "$t/outils/systemctl" "\$@"
FIN
chmod 755 "$t/outils/systemctl-donnees"
refuse "SYSTEMCTL=$t/outils/systemctl-donnees $rp --oui >sortie 2>&1" "retrait : données réapparues avant la suppression refusées"
verifie "[ -f \$RACINE/opt/pynab/manage.py ] && [ -d \$RACINE/opt/pynab/venv ] && grep -q \"données encore dans /opt/pynab : /opt/pynab/nabclockd/sounds\" sortie" \
  "retrait : vérifié encore avant de supprimer, /opt/pynab gardé"
lapin_pynab
rm -rf "$RACINE/opt/nabz/donnees"
refuse "$rp --oui 2>sortie" "retrait : sans /opt/nabz/donnees refusé"
verifie "intact && grep -q \"les données n'ont pas déménagé\" sortie" "retrait : sans dossier des données, rien supprimé"
lapin_pynab
mkdir -p "$RACINE/etc/comitup"
echo "external_callback: /opt/pynab/comitup-callback.sh" > "$RACINE/etc/comitup/exemple.conf"
echo "# /opt/pynab en commentaire" > "$RACINE/etc/commentaire.conf"
verifie "echo oui | $rp > sortie" "retrait : « oui » accepté"
verifie "grep -q \"citent encore /opt/pynab : .*/etc/comitup/exemple.conf\" sortie && ! grep -q commentaire.conf sortie" \
  "retrait : fichiers de /etc qui citent /opt/pynab signalés (pas les commentaires)"
verifie "[ ! -e \$RACINE/opt/pynab ]" "retrait : /opt/pynab retiré en entier (code Python et venv)"
verifie "[ -f \$RACINE/opt/nabz/donnees/nabclockd/sounds/a.mp3 ] && [ -d \$RACINE/opt/nabz/donnees/nabblockly ] && [ -f \$RACINE/lib/systemd/system/nabblockly.service ]" \
  "retrait : données et NabBlockly (dossier, unité) gardés"
verifie "[ ! -e \$RACINE/etc/systemd/system/nabclockd.service ] && [ ! -L \$RACINE/etc/systemd/system/nabclockd.service ] && [ ! -e \$RACINE/lib/systemd/system/nabclockd.service ] && [ ! -e \$RACINE/lib/systemd/system/nabweb-boot.service ]" \
  "retrait : unités masquées et nabweb-boot supprimées"
verifie "[ ! -e \$RACINE/lib/systemd/system/nabweb.service ] && [ -e \$RACINE/etc/systemd/system/nabweb.service ] && grep -q \"reenable nabweb.service\" \$RACINE/appels" \
  "retrait : doublon de /lib retiré, celui de /etc gardé et réactivé"
verifie "[ ! -e \$RACINE/lib/systemd/system-shutdown/nabboot.py ]" "retrait : nabboot.py supprimé"
verifie "$rp --oui | grep -q \"Rien à supprimer\"" "retrait : relancé, rien à supprimer"
# comitup-callback.sh : retiré avec /opt/pynab sans comitup ni nabz-wifi qui l'appelle ; gardé
# seul dans /opt/pynab sinon.
lapin_pynab
echo x > "$RACINE/opt/pynab/comitup-callback.sh"
verifie "$rp --oui >/dev/null && [ ! -e \$RACINE/opt/pynab ]" "retrait : comitup-callback.sh retiré avec /opt/pynab (ni comitup ni nabz-wifi)"
lapin_pynab
echo x > "$RACINE/opt/pynab/comitup-callback.sh"
mkdir -p "$RACINE/etc"
echo "external_callback: /opt/pynab/comitup-callback.sh" > "$RACINE/etc/nabz-wifi.conf"
verifie "$rp --oui >/dev/null && [ \"\$(ls -A \$RACINE/opt/pynab)\" = comitup-callback.sh ] && [ -f \$RACINE/etc/nabz-wifi.conf ]" \
  "retrait : comitup-callback.sh gardé seul dans /opt/pynab, appelé par nabz-wifi"
verifie "$rp --oui | grep -q \"Rien à supprimer\"" "retrait : relancé avec comitup-callback.sh, rien à supprimer"
lapin_pynab
echo x > "$RACINE/opt/pynab/comitup-callback.sh"
mkdir -p "$RACINE/etc" "$RACINE/var/lib/comitup"
echo "ap_name: Nabaztag-<nnn>" > "$RACINE/etc/comitup.conf"
echo '{"id": 1234}' > "$RACINE/var/lib/comitup/comitup.json"
verifie "$rp --oui >/dev/null && [ \"\$(ls -A \$RACINE/opt/pynab)\" = comitup-callback.sh ] && [ -f \$RACINE/var/lib/comitup/comitup.json ]" \
  "retrait : comitup installé, comitup-callback.sh et identifiant du lapin gardés"

# activer-bluetooth.sh à blanc (NABZ_ESSAI=1) : unités présentes, paquets (apt-get update d'abord),
# bluetoothd masqué avant eux, liste noire de DietPi mise de côté (jamais effacée), règle udev
# seulement si le Bluetooth est sur ttyAMA0, unités activées ; relancé, il ne refait rien ; un
# apt-get en échec rappelle comment rendre bluetoothd, puis une relance réussit ; refus si
# config.txt coupe le Bluetooth (disable-bt, miniuart-bt) hors section, avertissement dans une
# section ; refus sans les unités de nabz-bt.
rm -rf "$t/bt" && mkdir -p "$t/bt/outils" "$t/bt/share"
# Comme dans /opt/nabz/share/nabz-bt : le script et sa règle côte à côte.
cp /depot/nabz-rs/nabz-bt/activer-bluetooth.sh /depot/nabz-rs/nabz-bt/99-nabz-serial1.rules "$t/bt/share/"
ab=$t/bt/share/activer-bluetooth.sh
B=$t/bt/racine
printf '#!/bin/sh\necho "systemctl $*" >> "$RACINE_ESSAI/appels"\n' > "$t/bt/outils/systemctl"
cat > "$t/bt/outils/apt-get" <<'FIN'
#!/bin/sh
echo "apt-get $*" >> "$RACINE_ESSAI/appels"
[ ! -e "$RACINE_ESSAI/apt-en-panne" ] || exit 100
case $1 in install) touch "$RACINE_ESSAI/paquets-installes" ;; esac
FIN
printf '#!/bin/sh\n[ -e "$RACINE_ESSAI/paquets-installes" ] && echo "install ok installed"\n' > "$t/bt/outils/dpkg-query"
chmod 755 "$t/bt/outils"/*
lapin_bt() {
  rm -rf "$B"
  mkdir -p "$B/etc/modprobe.d" "$B/boot" "$B/etc/systemd/system" "$B/proc/device-tree/aliases"
  echo "blacklist hci_uart" > "$B/etc/modprobe.d/dietpi-disable_bluetooth.conf"
  echo "dtparam=audio=on" > "$B/boot/config.txt"
  touch "$B/etc/systemd/system/nabz-bt.socket" "$B/etc/systemd/system/nabz-bt.service"
  printf '/soc/serial@7e201000\000' > "$B/proc/device-tree/aliases/serial1"
}
activer() {
  NABZ_ESSAI=1 RACINE_ESSAI=$B SYSTEMCTL_ESSAI=$t/bt/outils/systemctl APT_GET_ESSAI=$t/bt/outils/apt-get \
    DPKG_QUERY_ESSAI=$t/bt/outils/dpkg-query sh "$ab" > "$t/bt/sortie" 2>&1
}
lapin_bt
verifie "activer && grep -q reboot \$t/bt/sortie" "activer-bluetooth.sh : réussi, redémarrage annoncé"
verifie "grep -E 'mask bluetooth.service|apt-get' \$B/appels | tr '\\n' ' ' | grep -q '^systemctl mask bluetooth.service apt-get update -q apt-get install -y --no-install-recommends  *bluez bluez-firmware pi-bluetooth'" \
  "activer-bluetooth.sh : bluetoothd masqué, puis apt-get update, puis les paquets"
verifie "[ ! -e \$B/etc/modprobe.d/dietpi-disable_bluetooth.conf ] && grep -qx 'blacklist hci_uart' \$B/var/lib/nabz/bluetooth/dietpi-disable_bluetooth.conf" \
  "activer-bluetooth.sh : liste noire de DietPi mise de côté, pas effacée"
verifie "cmp -s \$B/etc/udev/rules.d/99-nabz-serial1.rules /depot/nabz-rs/nabz-bt/99-nabz-serial1.rules && [ \$(stat -c %a \$B/etc/udev/rules.d/99-nabz-serial1.rules) = 644 ]" \
  "activer-bluetooth.sh : règle udev serial1 posée (0644), le Bluetooth étant sur ttyAMA0"
verifie "grep -qx 'systemctl enable hciuart.service' \$B/appels && grep -qx 'systemctl enable nabz-bt.socket' \$B/appels" \
  "activer-bluetooth.sh : hciuart et la socket de nabz-bt activés"
: > "$B/appels"
verifie "activer && ! grep -q apt-get \$B/appels && grep -q 'Paquets déjà installés' \$t/bt/sortie && [ \$(ls \$B/var/lib/nabz/bluetooth | wc -l) = 1 ] && ! grep -q 'Règle udev posée' \$t/bt/sortie" \
  "activer-bluetooth.sh relancé : rien de refait"
echo "blacklist btbcm" > "$B/etc/modprobe.d/dietpi-disable_bluetooth.conf"
verifie "activer && [ \$(ls \$B/var/lib/nabz/bluetooth | wc -l) = 2 ] && grep -qx 'blacklist hci_uart' \$B/var/lib/nabz/bluetooth/dietpi-disable_bluetooth.conf" \
  "activer-bluetooth.sh : liste noire remise par DietPi, mise de côté à son tour, la première gardée"
# apt-get en panne : échec qui rappelle unmask ; la relance, apt réparé, réussit.
lapin_bt
touch "$B/apt-en-panne"
refuse "activer" "activer-bluetooth.sh : apt-get en panne, échec"
verifie "grep -q 'systemctl unmask bluetooth.service' \$t/bt/sortie && ! grep -q 'enable nabz-bt' \$B/appels" \
  "activer-bluetooth.sh : l'échec rappelle comment rendre bluetoothd, rien d'activé"
rm "$B/apt-en-panne"
verifie "activer && grep -qx 'systemctl enable nabz-bt.socket' \$B/appels" "activer-bluetooth.sh : relancé, apt réparé, réussi"
# Le Bluetooth ailleurs que sur ttyAMA0 : pas de règle udev, un avertissement.
lapin_bt
printf '/soc/serial@7e215040\000' > "$B/proc/device-tree/aliases/serial1"
verifie "activer && [ ! -e \$B/etc/udev/rules.d/99-nabz-serial1.rules ] && grep -q 'pas sur ttyAMA0' \$t/bt/sortie" \
  "activer-bluetooth.sh : Bluetooth hors de ttyAMA0, pas de règle udev, signalé"
# config.txt : refus hors section (disable-bt, pi3-miniuart-bt), avertissement dans une section.
for ligne in dtoverlay=disable-bt dtoverlay=pi3-miniuart-bt " dtoverlay=miniuart-bt"; do
  lapin_bt
  printf 'dtparam=audio=on\n%s\n[pi4]\narm_boost=1\n' "$ligne" > "$B/boot/config.txt"
  refuse "activer" "activer-bluetooth.sh : config.txt avec « $ligne » : refus"
  verifie "! grep -q 'mask' \$B/appels 2>/dev/null && [ -e \$B/etc/modprobe.d/dietpi-disable_bluetooth.conf ] && grep -q 'rien n.est changé' \$t/bt/sortie" \
    "activer-bluetooth.sh : « $ligne », rien de changé"
done
lapin_bt
printf 'dtparam=audio=on\n[pi4]\ndtoverlay=disable-bt\n[all]\n' > "$B/boot/config.txt"
verifie "activer && grep -q 'dans une section' \$t/bt/sortie" \
  "activer-bluetooth.sh : disable-bt dans une section [pi4] : avertissement, pas de refus"
# Sans les unités de nabz-bt : refus.
lapin_bt
rm "$B/etc/systemd/system/nabz-bt.service"
refuse "activer" "activer-bluetooth.sh : unité de nabz-bt absente : refus"
verifie "[ ! -e \$B/appels ] && grep -q 'nabz-bt.service absent' \$t/bt/sortie" \
  "activer-bluetooth.sh : unité absente, rien de changé"
# Sans NABZ_ESSAI=1, les variables d'essai sont ignorées : il regarde le vrai /etc du conteneur,
# où nabz-bt n'est pas installé, et s'arrête là, sans rien changer.
lapin_bt
verifie "! RACINE_ESSAI=$B SYSTEMCTL_ESSAI=true sh \$ab > \$t/bt/sortie 2>&1 && grep -qx '/etc/systemd/system/nabz-bt.socket absent .*' \$t/bt/sortie && [ ! -e \$B/appels ]" \
  "activer-bluetooth.sh : variables d'essai ignorées sans NABZ_ESSAI=1"

# export-public.sh : un faux dépôt ; un .chor binaire avec une adresse privée fait échouer.
d=$t/exporte
mkdir -p "$d/outils" "$d/nabz-rs/paquet" "$d/donnees/nabd/choreographies"
cp /depot/outils/export-public.sh "$d/outils/"
echo "name: Release" > "$d/nabz-rs/paquet/github-release.yml"
echo "version 10.2.3" > "$d/README.md"
printf '\001\002\377\000chorégraphie propre\000' > "$d/donnees/nabd/choreographies/a.chor"
deposer() { git -C "$d" add -A && git -C "$d" -c user.name=essai -c user.email=essai@exemple.invalid commit -q -m essai; }
git -C "$d" init -q
deposer
verifie "sh $d/outils/export-public.sh $t/public1 >/dev/null 2>&1" "export : arbre propre accepté"
# L'adresse est écrite en morceaux : ce script-ci est exporté et ne doit pas la contenir.
printf '\001\002\377 adresse 10.%s.30.40 \000' 20 > "$d/donnees/nabd/choreographies/b.chor"
deposer
refuse "sh $d/outils/export-public.sh $t/public2 >/dev/null 2>sortie" "export : .chor binaire avec motif refusé"
verifie "grep -q \"b.chor\" sortie && grep -q \"fichiers binaires\" sortie" "export : le .chor est nommé"
git -C "$d" rm -q donnees/nabd/choreographies/b.chor
touch "$d/donnees/nabd/machine-10.$((19 + 1)).30.40"
deposer
refuse "sh $d/outils/export-public.sh $t/public3 >/dev/null 2>sortie" "export : nom de fichier avec motif refusé"

echo "$reussis vérifications réussies"
