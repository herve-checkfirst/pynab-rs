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
#    règle udev, idempotence, refus si config.txt coupe le Bluetooth ; --image, pour la
#    fabrication de l'image : rien d'arrêté, UART lu dans le .dtb du Pi Zero W) ;
#  - nabz-pilotes (crochet du noyau) à blanc : compilation pour le noyau, marque, lecteur gardé
#    en commentaire, crochet de l'image qui laisse faire celui des en-têtes, échec sans casser apt ;
#    --aligner : rien hors de Trixie ni si tout est compilé, commit local repris sans réseau,
#    reprise après une compilation en échec, pilote ajouté cloné ; deux noyaux : seulement
#    celui en service et le plus récent de chaque variante, sans en-têtes signalé ;
#  - nabz-systeme (la mise à jour du système du lapin) à blanc : état (rien, correctif de la
#    série, autre série, noyau déjà en avance, Zero 2 W, métapaquet absent, Raspbian 11, à
#    redémarrer), blocage, installation (ordre, blocage levé puis reposé), pilotes en échec
#    (en-têtes retirés), réseau, apt occupé, verrou tenu, coupures aux étapes 3 à 5 et reprises ;
#    manque et ajouter (paquets de sa liste seulement, rien s'ils sont là, dpkg réparé,
#    listes d'apt vides, apt occupé, pas d'Internet), lancé par installer-paquet.sh dans une
#    unité passagère seulement s'il en manque, sans faire échouer la mise à jour, puis relancé
#    par noter tant qu'il en manque ;
#    nabz-pilotes --strict pour un noyau sans image, et la marque qui en dispense le crochet ;
#  - nabz-netplan à blanc (generate sans .yaml, avec .yaml, --root-dir, autre commande) et sa
#    pose par installer-paquet.sh avec le vrai dpkg-divert et un faux netplan.io : pose deux
#    fois, mise à jour de netplan.io, essai fait à la main repris, coupures, retrait à la main,
#    netplan.io désinstallé, détournements et fichiers d'un autre jamais touchés ;
#  - un lapin installé par l'image mis à jour vers la version suivante : base contrôlée puis
#    migrée, nabz-wifi relancé, outil du volume posé, fichiers de l'image intacts ;
#  - premier démarrage de l'image (nabz-rs/image/premier-demarrage.sh) à blanc : nom
#    nabaztag-<nnn> (nabz-wifi hostname) donné au système puis mis dans dietpi.txt tant que
#    DietPi n'a pas démarré, nom choisi laissé, relance après une coupure ; clés générées
#    (nabz-cle-secrete), second passage sans rien refaire, reprise après une coupure
#    (certificat incomplet, clés vides), échec sans marque ;
#  - export-public.sh : un .chor binaire avec un motif interdit fait échouer l'export, un jeton
#    Telegram dans le texte aussi (pas la table d'une image JPEG, qui lui ressemble).
#
#   nabz-rs/paquet/test-paquet.sh
set -eu
if [ "${1:-}" != --dedans ]; then
  cd "$(dirname "$0")"
  # Même image que nabz-rs/build.sh (openssl, flock, git, strings, visudo s'y trouvent).
  # shellcheck source=SCRIPTDIR/../epingles.sh
  . ../epingles.sh
  depot=$(cd ../.. && pwd)
  exec docker run --rm -v "$depot":/depot:ro "$IMAGE_RUST" sh -eu /depot/nabz-rs/paquet/test-paquet.sh --dedans
fi

# ---- Dans le conteneur.
for outil in openssl flock git strings pkill dpkg-deb dpkg-divert; do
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
# existe ; « migrate --check » refuse la base (code 3) si « migrate-refuse » existe, ne peut
# pas la contrôler si « check-sans-base » existe (son contenu : le code), sans rien faire
# d'autre).
mkdir binaires
for b in nabz nabd-rs nabz-kws nabz-wifi nabz-sudoku nabzctl nabz-bt nabz-piper; do printf '#!/bin/sh\necho %s 0.2.0\n' $b > binaires/$b; done
cat > binaires/nabweb-rs <<'FIN'
#!/bin/sh
if [ "$1" = verify-signature ]; then
  openssl pkeyutl -verify -pubin -inkey "$2" -rawin -in "$3" -sigfile "$4" >/dev/null 2>&1 || exit 1
  exit 0
fi
echo "$@" >> "$RACINE/appels"
if [ "$*" = "migrate --check" ]; then
  if [ -e "$RACINE/migrate-refuse" ]; then
    echo "nabz_migrations records other migrations under these numbers: 0006" >&2
    exit 3
  fi
  if [ -e "$RACINE/check-sans-base" ]; then
    echo "connection refused" >&2
    exit "$(cat "$RACINE/check-sans-base")"
  fi
  exit 0
fi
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
verifie "contenu share/nabweb/static/nabweb/nabz/nabz.css && contenu share/nabweb/static/nabweb/nabz/nabz-psyche.css && contenu share/nabweb/static/nabweb/nabz/nabz-aqua.css" \
  "statiques dans l archive, thèmes compris"
verifie "contenu share/nabweb/static/nabweb/nabz/nabz.js && ! tar -tzf $archive | grep -q -i -E 'jquery|bootstrap|popper|less(\.min)?\.js|nabz-outils'" \
  "plus de jQuery, Bootstrap, Popper, less.js ni nabz-outils.js dans les statiques"
verifie "contenu share/nabweb/static/nabweb/nabz/polices/OFL-Overpass.txt && contenu share/nabweb/static/nabweb/nabz/polices/OFL-DMSans.txt && contenu share/nabweb/static/nabweb/nabz/polices/OFL-DynaPuff.txt && contenu share/nabweb/static/nabweb/nabz/polices/OFL-VT323.txt" \
  "licence OFL de chaque police livrée"
verifie "contenu SHA256SUMS" "sommes du contenu"
verifie "contenu share/nabz-upgrade/signature-versions.pub" "clé publique dans l archive"
verifie "contenu share/nabz-volume" "outil du volume dans l archive"
verifie "tar -xzOf $archive nabz-0.2.0/share/applis/resolv.conf | cmp -s - /depot/nabz-rs/nabweb-rs/applis-resolv.conf && tar -tzvf $archive nabz-0.2.0/share/applis/resolv.conf | grep -q '^-rw-r--r--'" \
  "resolv.conf des services tiers dans l archive (0644)"
verifie "contenu systemd/nabz-upgrade-reprise.service && ! tar -tzf $archive | grep -q nabweb-boot" \
  "unité de reprise (plus de nabweb-boot)"
verifie "contenu install.sh && contenu retrait-python.sh && contenu installer-paquet.sh && contenu postgresql-nabz.conf" \
  "scripts d installation dans l archive"
verifie "tar -tzvf $archive nabz-0.2.0/share/nabz-pilotes/nabz-pilotes | grep -q '^-rwxr-xr-x' && tar -xzOf $archive nabz-0.2.0/share/nabz-pilotes/pilotes.txt | cmp -s - $P/pilotes.txt" \
  "crochet du noyau nabz-pilotes et pilotes.txt dans l archive (exécutable)"
verifie "tar -tzvf $archive nabz-0.2.0/bin/nabz-systeme | grep -q '^-rwxr-xr-x' && tar -xzOf $archive nabz-0.2.0/share/nabz-pilotes/noyaux.txt | cmp -s - $P/noyaux.txt && tar -xzOf $archive nabz-0.2.0/apt/80nabz-systeme | cmp -s - $P/apt-nabz-systeme.conf && contenu systemd/nabweb-systeme.service" \
  "mise à jour du système dans l archive : nabz-systeme (exécutable), noyaux.txt, crochet d apt, unité"
verifie "tar -xzOf $archive nabz-0.2.0/udev/60-nabz-lecture-anticipee.rules | cmp -s - $P/udev-nabz-lecture-anticipee.rules" \
  "règle udev de la lecture anticipée dans l archive"
verifie "tar -xzOf $archive nabz-0.2.0/sudoers/nabweb | grep -qx 'nabweb ALL=(root) NOPASSWD: /bin/systemctl start --no-block nabweb-systeme.service'" \
  "règle sudo de la mise à jour du système : démarrer son unité, sans argument"
verifie "contenu systemd/nabweb-hand-over.service && tar -xzOf $archive nabz-0.2.0/systemd/nabweb-hand-over.service | grep -qx 'ExecStart=/opt/nabz/bin/nabz-wifi hand-over' && tar -xzOf $archive nabz-0.2.0/sudoers/nabweb | grep -qx 'nabweb ALL=(root) NOPASSWD: /bin/systemctl start --no-block nabweb-hand-over.service' && tar -xzOf $archive nabz-0.2.0/sudoers/nabweb | grep -qx 'nabweb ALL=(root) NOPASSWD: /opt/nabz/bin/nabz-wifi access-point' && tar -xzOf $archive nabz-0.2.0/systemd/nabweb-hand-over.service | grep -qx 'ProtectSystem=full'" \
  "confier le lapin : son unité durcie (nabz-wifi hand-over), ses règles sudo, sans argument"
verifie "tar -tzvf $archive nabz-0.2.0/sbin/nabz-cle-secrete | grep -q '^-rwxr-xr-x'" \
  "nabz-cle-secrete dans l archive (exécutable)"
verifie "contenu sudoers/nabweb-volume" "règle sudo du volume à part"
verifie "tar -xzOf $archive nabz-0.2.0/sudoers/nabweb | grep -qx 'Defaults:nabweb env_reset, secure_path=\"/usr/sbin:/usr/bin:/sbin:/bin\"'" \
  "règles sudo de nabweb : environnement remis à zéro, PATH fixé"
# Le vrai visudo de l'image, sur les règles de l'archive (l'installation les vérifie aussi).
verifie "mkdir regles && tar -C regles -xzf $archive nabz-0.2.0/sudoers && refusees=0 && for r in regles/nabz-0.2.0/sudoers/*; do /usr/sbin/visudo -c -q -f \$r || refusees=1; done && [ \$refusees = 0 ]" \
  "règles sudo de l archive acceptées par visudo"
verifie "contenu systemd/nabweb-restore.service && tar -tzvf $archive nabz-0.2.0/sbin/nabweb-restore | grep -q '^-rwxr-xr-x'" \
  "restauration de la page Système dans l archive (unité, script exécutable)"
verifie "contenu bin/nabzctl && contenu sbin/nabzctl && contenu systemd/nabzctl-reprise.service" \
  "nabzctl dans l archive : programme, son lanceur pour sbin, son unité de reprise"
verifie "contenu share/kws/kws.onnx && contenu share/kws/kws.json && contenu share/kws/LICENCE-MODELE.md" \
  "modèle des commandes vocales dans l archive, avec sa licence"
verifie "contenu bin/nabz-wifi && contenu systemd/nabz-wifi.service && contenu share/nabz-wifi/bascule.sh && contenu share/nabz-wifi/nabz-wifi.conf" \
  "nabz-wifi dans l archive : binaire, unité, bascule.sh, configuration"
verifie "tar -tzvf $archive nabz-0.2.0/share/nabz-wifi/bascule.sh | grep -q '^-rwxr-xr-x'" "bascule.sh exécutable dans l archive"
verifie "contenu bin/nabz-bt && contenu systemd/nabz-bt.socket && contenu systemd/nabz-bt.service && contenu share/nabz-bt/99-nabz-serial1.rules && tar -tzvf $archive nabz-0.2.0/share/nabz-bt/activer-bluetooth.sh | grep -q '^-rwxr-xr-x'" \
  "nabz-bt dans l archive : binaire, unités, activer-bluetooth.sh (exécutable) et sa règle udev"
verifie "contenu systemd/nabz-enceinte-bluetoothd.service && contenu systemd/nabz-enceinte-bluealsa.service && contenu systemd/nabz-enceinte-allumer.service && contenu share/nabz-bt/enceinte.conf && contenu share/nabz-bt/nabz-enceinte-dbus.conf && tar -tzvf $archive nabz-0.2.0/share/nabz-bt/enceinte.sh | grep -q '^-rwxr-xr-x'" \
  "enceinte Bluetooth dans l archive : unités, enceinte.sh (exécutable), configuration, politique D-Bus"
verifie "! tar -tzf $archive | grep -q essai-enceinte" \
  "le script d essai de l enceinte Bluetooth n est pas dans l archive (docs/dev/essai-enceinte-bluetooth.md)"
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
# Chaque url(...) de chaque feuille de style de l'archive désigne un fichier de l'archive (une
# police renommée ou oubliée ne se voit qu'avec le thème qui la prend) ; data:, http(s):, // et
# les ancres ne sont pas des fichiers. Au moins une adresse lue : un motif cassé ne passe pas.
urls_css() {
  find "$1" -name '*.css' -exec grep -Ho 'url([^)]*)' {} + | sed "s/:url(/ /; s/)\$//; s/[\"']//g; s/[?#].*//" > urls-css
  _vues=0
  while read -r _css _url; do
    case $_url in data:* | http:* | https:* | //* | '') continue ;; esac
    [ -f "$(dirname "$_css")/$_url" ] || { echo "absent : $_url ($_css)"; return 1; }
    _vues=$((_vues + 1))
  done < urls-css
  [ "$_vues" -gt 0 ]
}
verifie "urls_css $deballe" "chaque url() des CSS de l archive désigne un fichier de l archive"
cp -a "$deballe/nabz-0.2.0/share/nabweb" url-absente
rm url-absente/static/nabweb/nabz/polices/VT323-latin-*.woff2
refuse "urls_css url-absente >/dev/null" "une police citée par un CSS et absente : refus"
"$deballe/nabz-0.2.0/installer-paquet.sh" --liste "$deballe/nabz-0.2.0" > liste
verifie "grep -qx /opt/nabz/bin/nabz-wifi liste && grep -qx /etc/systemd/system/nabz-wifi.service liste && grep -qx /opt/nabz/share/nabz-wifi liste && grep -qx /etc/nabz-wifi.conf liste" \
  "installer-paquet.sh --liste : les chemins de nabz-wifi"
verifie "grep -qx /opt/nabz/share/kws liste" "installer-paquet.sh --liste : le modèle, quand il y est"
verifie "grep -qx /opt/nabz/bin/nabz-systeme liste && grep -qx /etc/apt/apt.conf.d/80nabz-systeme liste && grep -qx /etc/systemd/system/nabweb-systeme.service liste" \
  "installer-paquet.sh --liste : nabz-systeme, son crochet d apt et son unité (sauvegardés, retirés au retour)"
verifie "grep -qx /etc/udev/rules.d/60-nabz-lecture-anticipee.rules liste" \
  "installer-paquet.sh --liste : la règle udev de la lecture anticipée"
verifie "grep -qx /etc/systemd/system/nabweb-hand-over.service liste" \
  "installer-paquet.sh --liste : l unité pour confier le lapin"
verifie "grep -qx /opt/nabz/share/nabz-pilotes liste && ! grep -q '^/etc/kernel/' liste" \
  "installer-paquet.sh --liste : nabz-pilotes ; pas les crochets du noyau (des liens vers lui)"
verifie "grep -qx /opt/nabz/bin/nabz-bt liste && grep -qx /etc/systemd/system/nabz-bt.socket liste && grep -qx /etc/systemd/system/nabz-bt.service liste && grep -qx /opt/nabz/share/nabz-bt liste && ! grep -q 99-nabz-serial1 liste" \
  "installer-paquet.sh --liste : les chemins de nabz-bt (sauvegardés, retirés au retour), pas sa règle udev (posée par activer-bluetooth.sh)"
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
verifie "contenu systemd/ifupdown-pre.service.d/zz-nabz.conf && grep -qx /etc/systemd/system/ifupdown-pre.service.d/zz-nabz.conf liste && grep -qx '/etc/systemd/system/postgresql@.service' liste && grep -qx /etc/systemd/system/nginx.service liste" \
  "surcharge de ifupdown-pre, copies de postgresql@.service et nginx.service dans la liste (sauvegardées, retirées au retour)"
verifie "contenu systemd-generators/nabz-postgresql-generator && grep -qx /etc/systemd/system-generators/nabz-postgresql-generator liste && contenu systemd/dietpi-motd.service.d/nabz.conf && grep -qx /etc/systemd/system/dietpi-motd.service.d/nabz.conf liste" \
  "générateur de PostgreSQL et surcharge de dietpi-motd dans l archive et la liste (sauvegardés, retirés au retour)"
verifie "contenu systemd/logrotate.timer.d/nabz.conf && contenu systemd/dpkg-db-backup.timer.d/nabz.conf && grep -qx /etc/systemd/system/logrotate.timer.d/nabz.conf liste && grep -qx /etc/systemd/system/dpkg-db-backup.timer.d/nabz.conf liste" \
  "surcharges de logrotate.timer et dpkg-db-backup.timer dans l archive et la liste"
verifie "contenu systemd/system.conf.d/nabz-chien-de-garde.conf && grep -qx /etc/systemd/system.conf.d/nabz-chien-de-garde.conf liste" \
  "chien de garde de systemd dans l archive et la liste (sauvegardé, retiré au retour)"
# Chaque chemin de la liste, le retour arrière de nabz-upgrade peut le retirer : sous ses
# PREFIXES, dans ses FICHIERS, ou un son ajouté (jusqu'à la 1.14.0, le chien de garde restait).
eval "$(sed -n '/^PREFIXES="/,/"$/p; /^FICHIERS="/,/"$/p' "$P/nabz-upgrade")"
hors_retour() {
  while read -r chemin; do
    retirable=non
    for prefixe in $PREFIXES; do case $chemin in "$prefixe"?*) retirable=oui ;; esac; done
    for fichier in $FICHIERS; do [ "$chemin" != "$fichier" ] || retirable=oui; done
    case $chemin in /opt/nabz/donnees/nab*/sounds/*.mp3) retirable=oui ;; esac
    [ $retirable = oui ] || echo "$chemin"
  done < liste
}
verifie "[ -n \"\$PREFIXES\" ] && [ -n \"\$FICHIERS\" ] && [ -z \"\$(hors_retour)\" ]" \
  "installer-paquet.sh --liste : chaque chemin retirable par le retour arrière (PREFIXES, FICHIERS, sons)"
rm -rf "$deballe"
verifie "sh -n $P/install.sh" "syntaxe de install.sh"
verifie "sh -n $P/nabz-pilotes && sh -n $P/nabz-cle-secrete && sh -n $P/nabz-systeme" "syntaxe de nabz-pilotes, nabz-cle-secrete et nabz-systeme"
refuse "sh $P/install.sh --sans-signature /etc/hostname >/dev/null 2>&1" \
  "install.sh : --sans-signature (retirée) refusée"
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
# systemd-run … flock VERROU COMMANDE ARGS… : une unité passagère, notée ; refusée si
# « systemd-run-en-panne » existe. Celle de systemctl, que systemd lance hors de la mise à jour :
# en arrière-plan, sans le verrou hérité (descripteur 9), avec le faux systemctl. Les autres
# (nabz-systeme ajouter) : seulement notées.
cat > outils/systemd-run <<'FIN'
#!/bin/sh
while [ "${1#--}" != "$1" ]; do shift; done
echo "systemd-run $*" >> "$RACINE/appels"
[ ! -e "$RACINE/systemd-run-en-panne" ] || { echo "Failed to start transient service unit" >&2; exit 1; }
verrou=$2
[ "$3" = systemctl ] || exit 0
shift 3
exec 9>&-
(flock "$verrou" "$SYSTEMCTL" "$@") > /dev/null 2>&1 &
FIN
# Les paquets de Debian qui manquent (nabz-systeme manque, lancé par installer-paquet.sh) :
# dpkg-query -W -f FORMAT PAQUET… dit « ii » pour ceux de RACINE/paquets/.
cat > outils/dpkg-query <<'FIN'
#!/bin/sh
shift 3
for p; do [ ! -f "$RACINE/paquets/$p" ] || printf 'ii '; done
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
export DPKG_QUERY="$t/outils/dpkg-query"
export ATTENTE=0 MESURES=3
export NABZ_RELEASES_URL=https://forge.test/latest.json

# Un lapin en 0.1.0, avec la clé publique de test, dont les données ont déjà déménagé dans
# /opt/nabz/donnees (le nabz-upgrade d'après la 0.1.3 ne voit que ce cas ; le déménagement
# depuis une 0.1.3 est essayé plus bas, avec le nabz-upgrade de la 0.1.3). SON_ANCIEN : un son
# du lapin, que la mise à jour remplace et que le retour arrière remet.
# Les réglages que gardent les lapins : tags.json tel que l'écrit nabz 1.5.0, puis ceux de la
# 1.6.0 (noms des tags, un fichier des noms mis de côté, basses et aigus).
cat > "$t/tags-1.5.json" <<'FIN'
{
  "tags": {
    "d0:02": {
      "app": "nabshutdown",
      "picture": 3,
      "data": "reboot"
    }
  }
}
FIN
cat > "$t/tag-names.json" <<'FIN'
{
  "names": {
    "d0:02": "porte-clés bleu"
  }
}
FIN
echo '{' > "$t/tag-names.json.invalide"
echo '{"bass":2,"treble":-1}' > "$t/tone.json"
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
  # Les tags retenus, leurs noms (et un fichier des noms mis de côté), les basses et aigus.
  mkdir -p "$RACINE/opt/nabz/donnees/nabtags/etat" "$RACINE/var/lib/nabz"
  cp "$t/tags-1.5.json" "$RACINE/opt/nabz/donnees/nabtags/etat/tags.json"
  cp "$t/tag-names.json" "$t/tag-names.json.invalide" "$RACINE/opt/nabz/donnees/nabtags/etat/"
  cp "$t/tone.json" "$RACINE/var/lib/nabz/tone.json"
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
# Les tags retenus du lapin, leurs noms, le fichier des noms mis de côté et les basses et
# aigus, à l'octet près.
tags_intacts() {
  etat_tags=$RACINE/opt/nabz/donnees/nabtags/etat
  cmp -s "$t/tags-1.5.json" "$etat_tags/tags.json" &&
    cmp -s "$t/tag-names.json" "$etat_tags/tag-names.json" &&
    cmp -s "$t/tag-names.json.invalide" "$etat_tags/tag-names.json.invalide" &&
    cmp -s "$t/tone.json" "$RACINE/var/lib/nabz/tone.json"
}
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
    # « [5/7 retour] Retour à… », ou « retour à… » pour le nabz-upgrade de la 0.1.3.
    journal | grep -qE "^(\[[56]/7 retour\] Retour|retour) à la version 0\.1\.0$" &&
    journal | tail -n 1 | grep -q "^Échec à l'étape [56] : "
}
# « [7/7 fini] … », ou « … - 7/7 » pour un nabz-upgrade d'avant la 1.10.0 (celui de la 0.1.3).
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
verifie "grep -qx \"systemd-run flock \$RACINE/run/nabz-upgrade.lock nice -n 19 ionice -c 3 /opt/nabz/bin/nabz-systeme ajouter\" \$RACINE/appels" \
  "installer : espeak-ng manque, installé par une unité passagère après la mise à jour (nabz-systeme ajouter)"
verifie "tags_intacts" "tags retenus, leurs noms et tone.json gardés tels quels"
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
verifie "cmp -s \$RACINE/usr/local/sbin/nabz-volume $P/nabz-volume && [ -f \$RACINE/etc/sudoers.d/nabweb-volume ]" \
  "sans nabz-volume : celui du paquet posé, règle du volume posée"
verifie "[ -z \"\$(find \$RACINE -name \"*.nouveau\" -o -name \"*.ancien\")\" ]" "aucun reste .nouveau ni .ancien"
verifie "grep -qx migrate \$RACINE/appels" "nabweb-rs migrate lancé"
verifie "grep -q \"systemctl enable nabz-upgrade-reprise.service\" \$RACINE/appels" "unité de reprise activée"
verifie "grep -q \"systemctl enable nabzctl-reprise.service\" \$RACINE/appels && [ -f \$RACINE/etc/systemd/system/nabzctl-reprise.service ]" \
  "unité de reprise des restaurations de nabzctl posée et activée"
verifie "grep -q \"systemctl enable nabz-aide-distance.path\" \$RACINE/appels && [ -f \$RACINE/etc/systemd/system/nabz-aide-distance.service ] && [ -x \$RACINE/opt/nabz/bin/nabz-aide-distance ]" \
  "aide à distance : unités posées, chemin activé, script exécutable"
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
verifie "[ -x \$RACINE/opt/nabz/bin/nabz-bt ] && [ -f \$RACINE/etc/systemd/system/nabz-bt.socket ] && [ -x \$RACINE/opt/nabz/share/nabz-bt/activer-bluetooth.sh ] && [ ! -e \$RACINE/etc/udev/rules.d/99-nabz-serial1.rules ]" \
  "nabz-bt : binaire, unités et activer-bluetooth.sh posés ; pas sa règle udev (posée par activer-bluetooth.sh)"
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
verifie "[ -f \$RACINE/etc/sudoers.d/nabweb-volume ] && [ \"\$(cat \$RACINE/usr/local/sbin/nabz-volume)\" = '#!/bin/sh' ]" \
  "nabz-volume du lapin, à root seul : gardé, règle posée"
lapin
mkdir -p "$RACINE/usr/local/sbin"
printf '#!/bin/sh\n' > "$RACINE/usr/local/sbin/nabz-volume"
chmod 777 "$RACINE/usr/local/sbin/nabz-volume"
mettre_a_jour
verifie "[ ! -e \$RACINE/etc/sudoers.d/nabweb-volume ]" "nabz-volume modifiable par tous : pas de règle"

# nabz-volume à blanc : échelle (0 muet, 1 à 100 → speaker-base 156 à 255), autres lignes de
# mixer.conf gardées, mixerd prévenu (SIGUSR1 : un faux mixerd, sleep, que le signal arrête),
# valeurs refusées.
v=$t/volume && rm -rf "$v" && mkdir -p "$v/var/lib/tagtagtag-sound" "$v/run"
mixer=$v/var/lib/tagtagtag-sound/mixer.conf
printf 'debug=0\nmicrophone-enabled=1\nspeaker-base=12\n' > "$mixer"
vol() { NABZ_ESSAI_RACINE=$v sh "$P/nabz-volume" "$@"; }
verifie "[ \"\$(vol)\" = 0 ] && [ \"\$(vol 50 | tail -n 1)\" = 50 ] && grep -qx speaker-base=205 \$mixer && grep -qx microphone-enabled=1 \$mixer && [ \$(grep -c speaker-base \$mixer) = 1 ]" \
  "nabz-volume : 50 → speaker-base 205, autres lignes gardées"
sleep 300 &
mixerd=$!
echo "$mixerd" > "$v/run/tagtagtag-mixerd.pid"
code_mixerd=0
vol 100 >/dev/null
# shellcheck disable=SC2034 # lu par verifie (eval)
wait "$mixerd" || code_mixerd=$?
verifie "[ \$code_mixerd -eq 138 ] && [ \"\$(vol)\" = 100 ] && [ \"\$(vol 0 | tail -n 1)\" = 0 ] && grep -qx speaker-base=0 \$mixer && [ \"\$(vol 007 | tail -n 1)\" = 7 ]" \
  "nabz-volume : 100 (mixerd prévenu par SIGUSR1), 0, 007"
rm "$v/run/tagtagtag-mixerd.pid" "$mixer"
verifie "[ \"\$(vol)\" = 100 ]" "nabz-volume : sans réglage, 100 (défaut de mixerd)"
refuse "vol 101" "nabz-volume : 101 refusé"
refuse "vol -1" "nabz-volume : -1 refusé"
refuse "vol ''" "nabz-volume : vide refusé"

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
verifie "revenu && tags_intacts" "services en panne : retour à la 0.1.0, tags retenus, noms et tone.json intacts"
verifie "[ ! -e \$RACINE/etc/systemd/system/nabboot.service ] && [ ! -e \$RACINE/lib/systemd/system-shutdown/nabboot ] && [ ! -e \$RACINE/etc/systemd/system.conf.d/nabz-chien-de-garde.conf ] && ! journal | grep -q 'non retiré'" \
  "retour : fichiers nouveaux retirés (chien de garde compris), aucun « non retiré » au journal"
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
verifie "grep -qx version=0.2.0 \$RACINE/var/lib/nabz/nabz-upgrade-echec && grep -qx revenu=0.1.0 \$RACINE/var/lib/nabz/nabz-upgrade-echec && grep -qx etat=revenu \$RACINE/var/lib/nabz/nabz-upgrade-echec" \
  "retour arrière : échec noté pour la page Système (revenu)"
# La nouvelle version ne reconnaît pas la base (migrate --check) : rien d'installé, l'échec noté
# pour la page Système ; une mise à jour réussie ensuite retire la note.
lapin
touch "$RACINE/migrate-refuse"
refuse "$up installer" "base non reconnue par la nouvelle version : refus"
verifie "rien_installe && journal | grep -q \"ne reconnaît pas la base de données\" && ! grep -qx migrate \$RACINE/appels" \
  "base non reconnue : rien d installé, migrate pas lancé"
verifie "grep -qx version=0.2.0 \$RACINE/var/lib/nabz/nabz-upgrade-echec && grep -qx revenu=0.1.0 \$RACINE/var/lib/nabz/nabz-upgrade-echec && grep -qx etat=base-refusee \$RACINE/var/lib/nabz/nabz-upgrade-echec" \
  "base non reconnue : échec noté (0.2.0, resté en 0.1.0, base refusée)"
rm "$RACINE/migrate-refuse"
"$up" installer >/dev/null 2>&1 || true
verifie "[ ! -e \$RACINE/var/lib/nabz/nabz-upgrade-echec ]" "mise à jour réussie : note d échec retirée"
verifie "journal | grep -q '^\[7/7 pilotes\] ' && journal | tail -n 1 | grep -qx '\[7/7 fini\] Version 0.2.0 installée'" \
  "mise à jour réussie : pilotes annoncés, puis la fin (codes d étape lus par la page)"
# Les paquets de Debian : déjà là, pas d'unité passagère ; systemd-run en échec, la mise à
# jour réussit quand même, et le journal le dit.
lapin
mkdir -p "$RACINE/paquets" && : > "$RACINE/paquets/espeak-ng"
mettre_a_jour
verifie "installe && ! grep -q nabz-systeme \$RACINE/appels" "installer : espeak-ng déjà installé, pas d unité passagère"
lapin
touch "$RACINE/systemd-run-en-panne"
mettre_a_jour
verifie "installe && [ ! -e \$RACINE/var/lib/nabz/nabz-upgrade-echec ] && grep -q 'nabz-systeme ajouter' \$RACINE/appels && journal | grep -qx \"paquets du système pas installés pour l'instant : réessayé après la prochaine mise à jour des listes d'apt\"" \
  "installer : systemd-run en échec, la mise à jour réussie quand même (rien de noté), le journal le dit"
# Le contrôle de la base n'a pas pu se faire (base injoignable : 1 ; programme qui plante : 101,
# 126) : rien d'installé, rien de noté (la version reste annoncée), « réessayez plus tard ».
for code_check in 1 101 126; do
  lapin
  echo "$code_check" > "$RACINE/check-sans-base"
  refuse "$up installer" "contrôle de la base impossible (code $code_check) : échec"
  verifie "rien_installe && [ ! -e \$RACINE/var/lib/nabz/nabz-upgrade-echec ] && journal | tail -n 1 | grep -q 'réessayez plus tard'" \
    "contrôle de la base impossible (code $code_check) : rien d installé, rien de noté, réessayer plus tard"
done
lapin
touch "$RACINE/visudo-refuse"
refuse "$up installer" "visudo refuse : échec"
verifie "revenu && journal | grep -q \"refusée par visudo\"" "visudo refuse : rien de posé, 0.1.0"
lapin
touch "$RACINE/nginx-en-panne"
refuse "$up installer" "nginx -t refuse : échec"
verifie "revenu && journal | grep -q \"refusée par nginx -t\"" "nginx -t refuse : retour à la 0.1.0"

# Un lapin installé par l'image (DietPi Trixie, installation finie), mis à jour vers la version
# suivante : la base contrôlée (migrate --check) avant d'être migrée, nabz-wifi gardé et
# relancé, l'outil du volume posé (l'image ne l'avait pas), ce que l'image a posé pour son
# premier démarrage laissé tel quel. La base elle-même (réglages renumérotés, Garenne) est
# essayée sur PostgreSQL : nabweb-rs, migrate::tests::image_d_avant_la_1_5_postgres.
lapin_image() {
  lapin
  mkdir -p "$RACINE/boot/dietpi" "$RACINE/var/lib/nabz" "$RACINE/usr/local/sbin"
  echo 2 > "$RACINE/boot/dietpi/.install_stage"
  printf '%s\n' '- nginx' '- postgresql' > "$RACINE/boot/dietpi/.dietpi-services_include_exclude"
  echo 2026-12-11T20:00:00Z > "$RACINE/var/lib/nabz/premier-demarrage"
  echo 2026-12-11T20:29:14Z > "$RACINE/var/lib/nabz/installation-annoncee"
  for f in nabz-premier-demarrage nabz-suivi-installation nabz-attente-reseau; do
    echo "outil de l'image" > "$RACINE/usr/local/sbin/$f"
  done
  for u in nabz-premier-demarrage.service nabz-suivi-installation.service \
    nabz-redemarrage-differe.path nabz-attente-reseau.service; do
    echo "unité de l'image" > "$RACINE/etc/systemd/system/$u"
  done
  touch "$RACINE/active-nabz-wifi.service"
  echo ancien-wifi > "$RACINE/opt/nabz/bin/nabz-wifi"
  echo ancienne-unite-wifi > "$RACINE/etc/systemd/system/nabz-wifi.service"
}
image_intacte() {
  grep -qx 2 "$RACINE/boot/dietpi/.install_stage" &&
    grep -qx -- '- postgresql' "$RACINE/boot/dietpi/.dietpi-services_include_exclude" &&
    [ -s "$RACINE/var/lib/nabz/premier-demarrage" ] &&
    [ -s "$RACINE/var/lib/nabz/installation-annoncee" ] &&
    for f in nabz-premier-demarrage nabz-suivi-installation nabz-attente-reseau; do
      grep -qx "outil de l'image" "$RACINE/usr/local/sbin/$f" || return 1
    done &&
    for u in nabz-premier-demarrage.service nabz-suivi-installation.service \
      nabz-redemarrage-differe.path nabz-attente-reseau.service; do
      grep -qx "unité de l'image" "$RACINE/etc/systemd/system/$u" || return 1
    done
}
lapin_image
mettre_a_jour
verifie "installe && image_intacte" "image neuve → version suivante : installée, fichiers de l image intacts"
verifie "grep -n -x -e 'migrate --check' -e migrate \$RACINE/appels | cut -d: -f2 | tr '\n' ' ' | grep -qx 'migrate --check migrate '" \
  "image neuve → version suivante : base contrôlée, puis migrée"
verifie "grep -q \"nabz-wifi 0.2.0\" \$RACINE/opt/nabz/bin/nabz-wifi && grep -qx \"systemctl restart nabz-wifi.service\" \$RACINE/appels" \
  "image neuve → version suivante : nabz-wifi remplacé et relancé"
verifie "cmp -s \$RACINE/usr/local/sbin/nabz-volume $P/nabz-volume && [ -f \$RACINE/etc/sudoers.d/nabweb-volume ]" \
  "image neuve → version suivante : outil du volume posé, règle sudo"
verifie "[ ! -e \$RACINE/var/lib/nabz/nabz-upgrade-echec ]" "image neuve → version suivante : pas d échec noté"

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
verifie "! grep -E \"enable|disable|comitup\" \$RACINE/appels | grep -v -e \"is-enabled\" -e \"enable nabz-upgrade-reprise.service\" -e \"enable nabzctl-reprise.service\" -e \"nabz-aide-distance.path\"" \
  "nabz-wifi activé : ni activation, ni désactivation, comitup pas touché"
lapin_wifi
touch "$RACINE/en-panne"
refuse "$up installer" "nabz-wifi activé, services en panne : échec"
verifie "revenu && grep -qx ancien-wifi \$RACINE/opt/nabz/bin/nabz-wifi && grep -qx ancienne-unite-wifi \$RACINE/etc/systemd/system/nabz-wifi.service && conf_gardee" \
  "retour : ancien nabz-wifi, ancienne unité, configuration intacte"
verifie "[ \$(grep -c \"restart nabz-wifi.service\" \$RACINE/appels) -eq 2 ]" "retour : nabz-wifi redémarré (nouvelle version, puis ancienne)"
lapin
touch "$RACINE/en-panne"
# La politique D-Bus que enceinte.sh pose hors du paquet (enceinte allumée en 1.15).
mkdir -p "$RACINE/etc/dbus-1/system.d" && echo politique > "$RACINE/etc/dbus-1/system.d/nabz-enceinte.conf"
refuse "$up installer" "comitup en place, services en panne : échec"
verifie "revenu && [ ! -e \$RACINE/etc/nabz-wifi.conf ] && [ ! -e \$RACINE/etc/systemd/system/nabz-wifi.service ] && [ ! -e \$RACINE/opt/nabz/bin/nabz-wifi ] && ! grep -q \"restart nabz-wifi\" \$RACINE/appels" \
  "retour sous comitup : fichiers de nabz-wifi retirés, configuration posée retirée, rien redémarré"
verifie "[ ! -e \$RACINE/opt/nabz/bin/nabz-bt ] && [ ! -e \$RACINE/etc/systemd/system/nabz-bt.socket ] && [ ! -e \$RACINE/opt/nabz/share/nabz-bt ] && grep -qx \"systemctl stop nabz-bt.socket nabz-bt.service\" \$RACINE/appels && ! grep -q \"start nabz-bt\" \$RACINE/appels" \
  "retour à une version sans nabz-bt : socket et service arrêtés, fichiers retirés, rien relancé"
verifie "grep -qx \"systemctl stop nabz-enceinte-bluetoothd.service\" \$RACINE/appels && ! grep -q \"start --no-block nabz-enceinte\" \$RACINE/appels" \
  "retour à une version sans enceinte Bluetooth : son bluetoothd arrêté, rien relancé"
verifie "grep -qx \"systemctl disable nabz-enceinte-bluetoothd.service\" \$RACINE/appels && [ ! -e \$RACINE/etc/dbus-1/system.d/nabz-enceinte.conf ]" \
  "retour à une version sans enceinte Bluetooth : son activation et sa politique D-Bus retirées"
verifie "[ \"\$(grep aide-distance \$RACINE/appels | tail -n 2)\" = \"\$(printf 'systemctl disable --now nabz-aide-distance.path\\nsystemctl stop nabz-aide-distance.service')\" ] && [ ! -e \$RACINE/etc/systemd/system/nabz-aide-distance.path ]" \
  "retour à une version sans aide à distance : désarmée (disable --now), pas réarmée"
# Retour à une 1.15 (son aide à distance) : réarmée.
lapin
echo ancienne-aide > "$RACINE/etc/systemd/system/nabz-aide-distance.path"
touch "$RACINE/en-panne"
refuse "$up installer" "aide à distance en place, services en panne : échec"
verifie "revenu && grep -qx ancienne-aide \$RACINE/etc/systemd/system/nabz-aide-distance.path && [ \"\$(grep aide-distance \$RACINE/appels | tail -n 2)\" = \"\$(printf 'systemctl enable nabz-aide-distance.path\\nsystemctl start --no-block nabz-aide-distance.path')\" ]" \
  "retour à une version avec l'aide à distance : réarmée"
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
mkdir sans-modele modele-incomplet modele-sans-licence
touch modele-incomplet/kws-v1.onnx modele-sans-licence/kws-v1.onnx modele-sans-licence/kws-v1.json
refuse "SANS_DONNEES=1 CLE_PUBLIQUE=$t/cle.pub MODELE_KWS=$t/modele-sans-licence $P/fabriquer-paquet.sh 0.2.0 binaires essai 2>sortie" \
  "fabriquer avec un modèle sans sa licence : refus"
verifie "grep -q \"licence du modèle absente\" sortie" "message de la licence absente"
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
verifie "grep -qx version=0.2.0 \$RACINE/var/lib/nabz/nabz-upgrade-echec && grep -qx etat=revenu \$RACINE/var/lib/nabz/nabz-upgrade-echec && [ ! -e \$RACINE/var/lib/nabz/upgrade-en-cours-version ]" \
  "au démarrage : la mise à jour coupée est notée (revenu), version demandée retirée"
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
verifie "[ ! -e \$RACINE/var/lib/nabz/nabz-upgrade-echec ]" \
  "téléchargement coupé (étape 2) : pas d échec noté, la version reste annoncée"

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
verifie "relances && ! grep \"start --no-block nabz\" \$RACINE/appels | grep -qv nabz-aide-distance.path" \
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
verifie "[ -x \$RACINE/opt/nabz/share/nabz-pilotes/nabz-pilotes ] && [ ! -e \$RACINE/etc/kernel/postinst.d/nabz-pilotes ] && [ ! -e \$RACINE/etc/kernel/header_postinst.d/nabz-pilotes ]" \
  "installateur : nabz-pilotes dans /opt/nabz/share, crochets du noyau pas posés (install.sh seul, sous Trixie)"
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
verifie "installe && donnees_demenagees && ! grep -q -e \"stop nabblockly\" -e \"systemd-run.*nabblockly\" -e \"^nabblockly démarré\" \$RACINE/appels" \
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
# L'unité de PostgreSQL de Debian (abrégée) : installer-paquet.sh en pose une copie sans
# After=network.target.
mkdir -p "$blanc/racine/usr/lib/systemd/system"
printf '[Unit]\nDescription=PostgreSQL Cluster %%i\nAfter=network.target\nPartOf=postgresql.service\n' \
  > "$blanc/racine/usr/lib/systemd/system/postgresql@.service"
# Celle de nginx sous Trixie (abrégée) : copie sans network-online.target.
printf '[Unit]\nDescription=nginx\nAfter=network-online.target remote-fs.target nss-lookup.target\nWants=network-online.target\n\n[Service]\nType=forking\n' \
  > "$blanc/racine/usr/lib/systemd/system/nginx.service"
# Le config.txt de Trixie, en fin de ligne Windows (écrit sous Windows avant le premier
# démarrage) : installer-paquet.sh y met le bus I2C à 400 kHz.
mkdir -p "$blanc/racine/boot/firmware"
printf '[all]\r\ndtparam=i2c_arm=on\r\ndtparam=i2s=on\r\ndtparam=i2c_arm=on\r\n' \
  > "$blanc/racine/boot/firmware/config.txt"
cp -R "$t/deb" "$t/outils" "$blanc/"
chown -R 65534:65534 "$blanc"
chmod 755 "$t"
verifie "setpriv --reuid=65534 --regid=65534 --clear-groups env RACINE=$blanc/racine SYSTEMCTL=$blanc/outils/systemctl VISUDO=$blanc/outils/visudo DF=$blanc/outils/df SYSTEMD_RUN=$blanc/outils/systemd-run $blanc/deb/nabz-0.2.0/installer-paquet.sh $blanc/deb/nabz-0.2.0 > sortie 2>&1" \
  "à blanc en utilisateur normal : installation faite"
verifie "[ -f $blanc/racine/opt/nabz/donnees/nabclockd/sounds/a.mp3 ] && [ -f $blanc/racine/opt/nabz/VERSION ] && [ \"\$(stat -c %u $blanc/racine/opt/nabz/donnees/nabclockd/sounds/a.mp3)\" = 65534 ]" \
  "à blanc en utilisateur normal : données déménagées, propriétaires laissés"
pg_copie=$blanc/racine/etc/systemd/system/postgresql@.service
pg_debian=$blanc/racine/usr/lib/systemd/system/postgresql@.service
installer_a_blanc() {
  setpriv --reuid=65534 --regid=65534 --clear-groups env RACINE=$blanc/racine SYSTEMCTL=$blanc/outils/systemctl VISUDO=$blanc/outils/visudo DF=$blanc/outils/df SYSTEMD_RUN=$blanc/outils/systemd-run $blanc/deb/nabz-0.2.0/installer-paquet.sh $blanc/deb/nabz-0.2.0 > sortie 2>&1
}
verifie "head -n 1 $pg_copie | grep -q '^# nabz (installer-paquet.sh)' && ! grep -qx After=network.target $pg_copie && grep -qx PartOf=postgresql.service $pg_copie && [ \"\$(stat -c %a $pg_copie)\" = 644 ]" \
  "postgresql@.service : copie de l unité de Debian sans After=network.target, 644"
ng_copie=$blanc/racine/etc/systemd/system/nginx.service
verifie "head -n 1 $ng_copie | grep -q '^# nabz (installer-paquet.sh)' && ! grep -q network-online $ng_copie && grep -qx 'After=remote-fs.target nss-lookup.target' $ng_copie && grep -qx Type=forking $ng_copie && [ \"\$(stat -c %a $ng_copie)\" = 644 ]" \
  "nginx.service : copie de l unité de Debian sans network-online.target (After et Wants), 644"
verifie "[ -f $blanc/racine/etc/systemd/system/ifupdown-pre.service.d/zz-nabz.conf ] && grep -q 'ifquery --read-environment' $blanc/racine/etc/systemd/system/ifupdown-pre.service.d/zz-nabz.conf" \
  "surcharge de ifupdown-pre posée (règle de Debian, sans udevadm settle forcé)"
verifie "grep -qx Persistent=false $blanc/racine/etc/systemd/system/logrotate.timer.d/nabz.conf && grep -qx OnBootSec=15min $blanc/racine/etc/systemd/system/dpkg-db-backup.timer.d/nabz.conf" \
  "minuteurs posés : pas de rattrapage au démarrage, un quart d heure après"
verifie "grep -qx RuntimeWatchdogSec=1min $blanc/racine/etc/systemd/system.conf.d/nabz-chien-de-garde.conf && [ \"\$(stat -c %a $blanc/racine/etc/systemd/system.conf.d/nabz-chien-de-garde.conf)\" = 644 ]" \
  "chien de garde posé : 1 min, 644"
# Le noyau bloqué par l'installation (nabz-systeme bloquer) : les métapaquets installés pas encore
# bloqués ; un échec noté de la mise à jour du système oublié (les pilotes ont pu changer).
printf '#!/bin/sh\nprintf "ii  linux-image-rpi-v6\\nhi  linux-headers-rpi-v6\\n"\n' > "$blanc/outils/dpkg-query"
printf '#!/bin/sh\necho "apt-mark $*" >> "$RACINE/appels-apt"\n' > "$blanc/outils/apt-mark"
chmod 755 "$blanc/outils/dpkg-query" "$blanc/outils/apt-mark"
echo "version=6.18.65+rpt-rpi-v6" > "$blanc/racine/var/lib/nabz/nabz-systeme-echec"
chown -R 65534:65534 "$blanc"
verifie "setpriv --reuid=65534 --regid=65534 --clear-groups env RACINE=$blanc/racine SYSTEMCTL=$blanc/outils/systemctl VISUDO=$blanc/outils/visudo DF=$blanc/outils/df SYSTEMD_RUN=$blanc/outils/systemd-run DPKG_QUERY=$blanc/outils/dpkg-query APT_MARK=$blanc/outils/apt-mark $blanc/deb/nabz-0.2.0/installer-paquet.sh $blanc/deb/nabz-0.2.0 > sortie 2>&1 && [ \"\$(cat $blanc/racine/appels-apt)\" = 'apt-mark hold linux-image-rpi-v6' ] && [ ! -e $blanc/racine/var/lib/nabz/nabz-systeme-echec ] && [ -f $blanc/racine/etc/apt/apt.conf.d/80nabz-systeme ]" \
  "installation : métapaquets du noyau bloqués (le déjà bloqué laissé), échec de la mise à jour du système oublié, crochet d apt posé"
sed -i 's/^PartOf=.*/PartOf=postgresql.service\nCondition=nouvelle/' "$pg_debian"
verifie "installer_a_blanc && grep -qx Condition=nouvelle $pg_copie" \
  "postgresql@.service : refaite à chaque installation (suit l unité de Debian)"
sed -i '/^After=network.target$/d' "$pg_debian"
verifie "installer_a_blanc && [ ! -e $pg_copie ]" \
  "postgresql@.service : copie retirée quand l unité de Debian n attend plus le réseau"
echo "réglage de l'administrateur" > "$pg_copie"
echo After=network.target >> "$pg_debian"
verifie "installer_a_blanc && grep -qx \"réglage de l'administrateur\" $pg_copie && grep -q 'pas celle de nabz' sortie" \
  "postgresql@.service d un autre (sans l en-tête) : jamais touchée"
printf '[Unit]\nAfter=network.target nss-lookup.target\n' > "$blanc/racine/usr/lib/systemd/system/nginx.service"
verifie "installer_a_blanc && [ ! -e $ng_copie ]" \
  "nginx.service de Raspbian 11 (sans network-online.target) : pas de copie, l ancienne retirée"
verifie "[ -x $blanc/racine/etc/systemd/system-generators/nabz-postgresql-generator ] && grep -qx Nice=19 $blanc/racine/etc/systemd/system/dietpi-motd.service.d/nabz.conf" \
  "générateur de PostgreSQL posé (exécutable), dietpi-motd à la priorité la plus basse"

# Le générateur de PostgreSQL (nabz-postgresql-generator), sur de faux clusters (RACINE) : une
# surcharge pour chaque cluster tel que pg_createcluster le fait, rien pour les autres
# (pg_ctlcluster garde la main).
gen=$P/nabz-postgresql-generator
pgr=$t/generateur
cluster() { # VERSION NOM : un cluster de Debian (start.conf, environment, pg_ctl.conf) et son binaire
  c=$pgr/etc/postgresql/$1/$2
  mkdir -p "$c/conf.d" "$pgr/var/lib/postgresql/$1/$2" "$pgr/usr/lib/postgresql/$1/bin"
  printf "data_directory = '/var/lib/postgresql/%s/%s'\t\t# use data in another directory\nhba_file = '/etc/postgresql/%s/%s/pg_hba.conf'\t# host-based authentication file\nident_file = '/etc/postgresql/%s/%s/pg_ident.conf'\nport = 5432\n#stats_temp_directory = '/var/run/postgresql/x'\n#include_if_exists = '...'\ninclude_dir = 'conf.d'\t\t\t# include files ending in '.conf' from\n" \
    "$1" "$2" "$1" "$2" "$1" "$2" > "$c/postgresql.conf"
  cp "$P/postgresql-nabz.conf" "$c/conf.d/nabz.conf"
  printf '# Automatic startup configuration\n#   auto: automatically start the cluster\n\nauto\n' > "$c/start.conf"
  printf '# environment variables for postgres processes\n' > "$c/environment"
  printf "# Automatic pg_ctl configuration\n\npg_ctl_options = ''\n" > "$c/pg_ctl.conf"
  printf 'ELF ... libsystemd.so.0 sd_notify ...' > "$pgr/usr/lib/postgresql/$1/bin/postgres"
  chmod 755 "$pgr/usr/lib/postgresql/$1/bin/postgres"
  chown 65534:65534 "$pgr/var/lib/postgresql/$1/$2"
}
generer() { rm -rf "$pgr/sortie" && mkdir -p "$pgr/sortie" && RACINE=$pgr sh "$gen" "$pgr/sortie"; }
surcharge() { echo "$pgr/sortie/postgresql@$1.service.d/nabz-direct.conf"; }
rm -rf "$pgr"
verifie "generer && [ -z \"\$(ls -A $pgr/sortie)\" ]" "générateur de PostgreSQL : sans cluster, rien"
cluster 17 main
nobody=$(stat -c %U "$pgr/var/lib/postgresql/17/main")
groupe=$(stat -c %G "$pgr/var/lib/postgresql/17/main")
verifie "generer && grep -qx Type=notify $(surcharge 17-main) && grep -qx 'ExecStart=/usr/lib/postgresql/17/bin/postgres -c config_file=/etc/postgresql/17/main/postgresql.conf' $(surcharge 17-main) && grep -qx 'User=$nobody' $(surcharge 17-main) && grep -qx 'Group=$groupe' $(surcharge 17-main) && grep -qx 'ExecReload=/bin/kill -HUP \$MAINPID' $(surcharge 17-main) && grep -qx KillSignal=SIGINT $(surcharge 17-main) && grep -qx ExecStop= $(surcharge 17-main) && grep -qx PIDFile= $(surcharge 17-main)" \
  "générateur de PostgreSQL : 17/main de Debian démarré par postgres (Type=notify, propriétaire de ses données, arrêt fast, rechargement par SIGHUP)"
verifie "[ \"\$(grep -c '^ExecStart=' $(surcharge 17-main))\" = 2 ] && [ \"\$(grep -c '^ExecReload=' $(surcharge 17-main))\" = 2 ]" \
  "générateur de PostgreSQL : ExecStart et ExecReload de Debian vidés avant les nôtres"
# Une autre version à côté (pg_upgradecluster, mise à jour de Debian) : chacune la sienne ; un
# cluster recréé ou retiré est suivi au passage suivant.
cluster 18 main
verifie "generer && grep -q /usr/lib/postgresql/18/bin/postgres $(surcharge 18-main) && [ -f $(surcharge 17-main) ]" \
  "générateur de PostgreSQL : deux versions, une surcharge chacune"
printf 'manual\n' > "$pgr/etc/postgresql/17/main/start.conf"
verifie "generer && [ ! -e $(surcharge 17-main) ] && [ -f $(surcharge 18-main) ]" \
  "générateur de PostgreSQL : ancien cluster passé en manual (pg_upgradecluster) : laissé à pg_ctlcluster"
rm -rf "$pgr/usr/lib/postgresql/17" "$pgr/etc/postgresql/17/main/start.conf"
verifie "generer && [ ! -e $(surcharge 17-main) ]" \
  "générateur de PostgreSQL : binaire de la version retiré (paquet désinstallé) : rien"
rm -rf "$pgr/etc/postgresql/17" "$pgr/var/lib/postgresql/17"
cluster 17 main
printf '  auto  # commentaire\n' > "$pgr/etc/postgresql/17/main/start.conf"
verifie "generer && [ -f $(surcharge 17-main) ]" \
  "générateur de PostgreSQL : cluster recréé, start.conf lu comme Debian (blancs, commentaire)"
# Les réglages écrits autrement, comme PostgreSQL les accepte : nom en majuscules, sans « = ».
sed -i 's/^data_directory = /Data_Directory /' "$pgr/etc/postgresql/17/main/postgresql.conf"
verifie "generer && grep -qx 'User=$nobody' $(surcharge 17-main)" \
  "générateur de PostgreSQL : Data_Directory en majuscules et sans = : lu comme PostgreSQL le lit"
verifie "grep -qx TimeoutStartSec=infinity $(surcharge 17-main)" \
  "générateur de PostgreSQL : pas de délai de démarrage (récupération après une coupure)"
# Ce que seul pg_ctlcluster sait faire : rien pour ce cluster ; les autres gardent le leur.
pas_direct() { # MODIFICATION… (sh), puis le cluster 17/main est remis
  sh -c "$1"
  generer && [ ! -e "$(surcharge 17-main)" ] && [ -f "$(surcharge 18-main)" ]
  code=$?
  rm -rf "$pgr/etc/postgresql/17" "$pgr/var/lib/postgresql/17"
  cluster 17 main
  return $code
}
c17=$pgr/etc/postgresql/17/main
for cas in \
  "printf 'disabled\\n' > $c17/start.conf|start.conf à disabled" \
  "printf 'ELF sans notification' > $pgr/usr/lib/postgresql/17/bin/postgres|binaire sans sd_notify" \
  "chmod 644 $pgr/usr/lib/postgresql/17/bin/postgres|binaire non exécutable" \
  "printf 'PGOPTIONS = x\\n' >> $c17/environment|une variable dans environment" \
  "printf \"pg_ctl_options = '-t 120'\\n\" > $c17/pg_ctl.conf|une option dans pg_ctl.conf" \
  "printf \"stats_temp_directory = '/var/run/postgresql/17-main.pg_stat_tmp'\\n\" >> $c17/postgresql.conf|stats_temp_directory (PostgreSQL 14 et avant)" \
  "sed -i '/^hba_file/d' $c17/postgresql.conf|sans hba_file" \
  "sed -i '/^ident_file/d' $c17/postgresql.conf|sans ident_file" \
  "sed -i '/^data_directory/d' $c17/postgresql.conf|sans data_directory" \
  "printf \"Stats_Temp_Directory '/run/x'\\n\" >> $c17/postgresql.conf|Stats_Temp_Directory, en majuscules et sans =" \
  "printf \"stats_temp_directory = '/run/x'\\n\" > $c17/conf.d/z.conf|stats_temp_directory dans conf.d" \
  "printf \"data_directory = '/srv/pg'\\n\" > $c17/conf.d/z.conf|data_directory dans conf.d" \
  "printf \"include 'autre.conf'\\n\" >> $c17/postgresql.conf|un fichier inclus (include)" \
  "printf \"include_if_exists = 'autre.conf'\\n\" >> $c17/postgresql.conf|un fichier inclus (include_if_exists)" \
  "printf \"include_dir = 'ailleurs'\\n\" >> $c17/postgresql.conf|un autre dossier inclus" \
  "rmdir $pgr/var/lib/postgresql/17/main|dossier des données absent" \
  "chown 0:0 $pgr/var/lib/postgresql/17/main|données à root" \
  "chown 4242:4242 $pgr/var/lib/postgresql/17/main|données à un compte inconnu"; do
  # shellcheck disable=SC2034 # lue par l'eval de verifie
  modification=${cas%%|*}
  verifie 'pas_direct "$modification"' "générateur de PostgreSQL : ${cas#*|} : laissé à pg_ctlcluster"
done
mkdir -p "$pgr/etc/postgresql/17/mon-essai" "$pgr/etc/postgresql/x7/main"
cp "$c17/postgresql.conf" "$pgr/etc/postgresql/17/mon-essai/"
cp "$c17/postgresql.conf" "$pgr/etc/postgresql/x7/main/"
verifie "generer && [ \"\$(ls $pgr/sortie)\" = \"\$(printf 'postgresql@17-main.service.d\\npostgresql@18-main.service.d')\" ]" \
  "générateur de PostgreSQL : nom de cluster ou de version à échapper : laissé à pg_ctlcluster"
# Lancé par systemd sans RACINE, et sans dossier de sortie : refus, rien d'écrit.
refuse "RACINE=$pgr sh $gen 2> /dev/null" "générateur de PostgreSQL : sans dossier de sortie, refus"

cfg=$blanc/racine/boot/firmware/config.txt
cr=$(printf '\r')
verifie "[ \"\$(sed -n 3p $cfg)\" = 'dtparam=i2c_arm_baudrate=400000$cr' ] && [ \"\$(grep -c i2c_arm_baudrate $cfg)\" = 1 ] && [ \"\$(wc -l < $cfg)\" = 5 ] && printf '[all]\\r\\ndtparam=i2c_arm=on\\r\\ndtparam=i2s=on\\r\\ndtparam=i2c_arm=on\\r\\n' | cmp -s - $blanc/racine/boot/firmware/config.txt.avant-i2c-400k" \
  "config.txt : bus I2C à 400 kHz juste après la première ligne i2c_arm=on, fin de ligne gardée, copie faite"
cp "$cfg" "$t/cfg-avant"
verifie "installer_a_blanc && cmp -s $cfg $t/cfg-avant && ! grep -q 'bus I2C' sortie" \
  "config.txt : relancé, rien ne change (une seule ligne)"
printf 'dtparam=i2c_arm=on\n  dtparam=i2c_arm_baudrate=100000\n' > "$cfg"
verifie "installer_a_blanc && [ \"\$(grep -c i2c_arm_baudrate $cfg)\" = 1 ] && grep -qx '  dtparam=i2c_arm_baudrate=100000' $cfg" \
  "config.txt : une vitesse déjà choisie est gardée"
printf 'dtparam=i2c_arm=on\n#dtparam=i2c_arm_baudrate=100000\n' > "$cfg"
verifie "installer_a_blanc && [ \"\$(sed -n 2p $cfg)\" = dtparam=i2c_arm_baudrate=400000 ] && [ \"\$(wc -l < $cfg)\" = 3 ]" \
  "config.txt : une vitesse en commentaire ne compte pas"
printf 'dtparam=i2s=on\n#dtparam=i2c_arm=on\n' > "$cfg"
verifie "installer_a_blanc && ! grep -q i2c_arm_baudrate $cfg" \
  "config.txt sans dtparam=i2c_arm=on : rien d ajouté"
rm -f "$cfg" "$blanc/racine/boot/firmware/config.txt.avant-i2c-400k"
printf 'dtparam=i2c_arm=on\n' > "$blanc/racine/boot/config.txt"
verifie "installer_a_blanc && [ \"\$(sed -n 2p $blanc/racine/boot/config.txt)\" = dtparam=i2c_arm_baudrate=400000 ] && [ -f $blanc/racine/boot/config.txt.avant-i2c-400k ]" \
  "config.txt de Raspbian 11 (/boot) : bus I2C à 400 kHz"
verifie "[ \"\$(stat -c %a $blanc/racine/var/lib/nabz/restauration)\" = 700 ]" \
  "dossier de l archive à restaurer posé, 700"
# Volume du micro : l'ancienne valeur par défaut hors plage (90) devient 39, une autre reste.
mc=$blanc/racine/var/lib/tagtagtag-sound/mixer.conf
mkdir -p "${mc%/*}"
printf 'debug=0\ncapture-base=90\nspeaker-base=12\n' > "$mc"
chown -R 65534:65534 "${mc%/*}"  # comme le reste de la racine : installer_a_blanc tourne en 65534
verifie "installer_a_blanc && grep -qx capture-base=39 $mc && grep -qx speaker-base=12 $mc && [ \"\$(wc -l < $mc)\" = 3 ]" \
  "mixer.conf : capture-base=90 (hors plage) devient 39, le reste gardé"
printf 'capture-base=50\n' > "$mc"
verifie "installer_a_blanc && grep -qx capture-base=50 $mc" \
  "mixer.conf : une autre valeur de capture-base reste"
rm -f "$mc"
# nabweb-restore, à blanc : un faux nabzctl (son code : $blanc/code) et un faux systemctl.
r=$blanc/racine
mkdir -p "$r/root" "$t/faux-restore"
printf '#!/bin/sh\necho "nabzctl $*"\n[ -f "$3" ] || exit 9\nexit $(cat %s/code)\n' "$blanc" > "$t/faux-restore/nabzctl"
printf '#!/bin/sh\necho "$*" > %s/systemctl-appele\n' "$blanc" > "$t/faux-restore/systemctl"
chmod 755 "$t/faux-restore/nabzctl" "$t/faux-restore/systemctl"
restaurer() {
  RACINE=$r NABZCTL=$t/faux-restore/nabzctl SYSTEMCTL=$t/faux-restore/systemctl \
    $blanc/deb/nabz-0.2.0/sbin/nabweb-restore
}
echo archive > "$r/var/lib/nabz/restauration/envoi.tar.gz"
echo 0 > "$blanc/code"
verifie "restaurer && [ ! -e $r/var/lib/nabz/restauration/envoi.tar.gz ] && [ ! -e $r/root/nabz-restauration.tar.gz ] && grep -q 'restore --yes $r/root/nabz-restauration.tar.gz' $r/var/lib/nabz/nabz-restore.log && tail -n 1 $r/var/lib/nabz/nabz-restore.log | grep -qx 'Restauré : le lapin redémarre.' && grep -qx -- '--no-block reboot' $blanc/systemctl-appele" \
  "nabweb-restore : copie de root restaurée, les deux fichiers effacés, le lapin redémarre"
rm -f "$blanc/systemctl-appele"
echo archive > "$r/var/lib/nabz/restauration/envoi.tar.gz"
echo 75 > "$blanc/code"
code=0; restaurer || code=$?
verifie "[ $code = 75 ] && [ ! -e $r/var/lib/nabz/restauration/envoi.tar.gz ] && [ ! -e $r/root/nabz-restauration.tar.gz ] && [ ! -e $blanc/systemctl-appele ]" \
  "nabweb-restore : verrou pris, code 75 de nabzctl rendu, fichiers effacés, pas de redémarrage"
ln -s /etc/hostname "$r/var/lib/nabz/restauration/envoi.tar.gz"
code=0; restaurer || code=$?
verifie "[ $code = 1 ] && [ ! -e $r/root/nabz-restauration.tar.gz ] && grep -q '^Échec' $r/var/lib/nabz/nabz-restore.log" \
  "nabweb-restore : un lien à la place de l archive refusé"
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

# activer-bluetooth.sh à blanc (NABZ_ESSAI_RACINE) : unités présentes, paquets (apt-get update d'abord),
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
printf '#!/bin/sh\necho "systemctl $*" >> "$NABZ_ESSAI_RACINE/appels"\n' > "$t/bt/outils/systemctl"
cat > "$t/bt/outils/apt-get" <<'FIN'
#!/bin/sh
echo "apt-get $*" >> "$NABZ_ESSAI_RACINE/appels"
[ ! -e "$NABZ_ESSAI_RACINE/apt-en-panne" ] || exit 100
case $1 in install) touch "$NABZ_ESSAI_RACINE/paquets-installes" ;; esac
FIN
printf '#!/bin/sh\n[ -e "$NABZ_ESSAI_RACINE/paquets-installes" ] && echo "install ok installed"\n' > "$t/bt/outils/dpkg-query"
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
  NABZ_ESSAI_RACINE=$B NABZ_ESSAI_PATH=$t/bt/outils sh "$ab" > "$t/bt/sortie" 2>&1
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
# --image : rien d'arrêté (pas de --now), l'UART lu dans le .dtb du Pi Zero W de la partition de
# démarrage (faux fdtget), jamais dans /proc/device-tree ; sans .dtb, pas de règle, signalé.
printf '#!/bin/sh\n[ "$1 $2 $4 $5" = "-t s /aliases serial1" ] && [ -f "$3" ] && cat "$3"\n' > "$t/bt/outils/fdtget"
chmod 755 "$t/bt/outils/fdtget"
activer_image() {
  NABZ_ESSAI_RACINE=$B NABZ_ESSAI_PATH=$t/bt/outils sh "$ab" --image > "$t/bt/sortie" 2>&1
}
lapin_bt
rm -r "$B/proc"
mkdir -p "$B/boot/firmware"
printf '/soc/serial@7e201000' > "$B/boot/firmware/bcm2708-rpi-zero-w.dtb"
verifie "activer_image && grep -qx 'systemctl disable bluetooth.service' \$B/appels && ! grep -q -- '--now' \$B/appels && grep -qx 'systemctl enable nabz-bt.socket' \$B/appels" \
  "activer-bluetooth.sh --image : rien d'arrêté, unités activées"
verifie "[ -f \$B/etc/udev/rules.d/99-nabz-serial1.rules ] && grep -q 'premier démarrage' \$t/bt/sortie && ! grep -q reboot \$t/bt/sortie" \
  "activer-bluetooth.sh --image : UART lu dans le .dtb du Pi Zero W, règle posée, pas de redémarrage"
lapin_bt
verifie "activer_image && [ ! -e \$B/etc/udev/rules.d/99-nabz-serial1.rules ] && grep -q 'pas sur ttyAMA0' \$t/bt/sortie && grep -q 'rpi-zero-w.dtb introuvable' \$t/bt/sortie" \
  "activer-bluetooth.sh --image : sans .dtb, /proc/device-tree n'est pas lu, pas de règle, signalé"
refuse "NABZ_ESSAI_RACINE=$B sh \$ab --chroot > \$t/bt/sortie 2>&1" "activer-bluetooth.sh : option inconnue refusée"
# La copie installée (/opt/nabz/share/nabz-bt) ignore les variables d'essai : elle regarde le
# vrai /etc du conteneur, où nabz-bt n'est pas installé, et s'arrête là, sans rien changer.
lapin_bt
mkdir -p /opt/nabz-essai-bt
cp "$ab" /depot/nabz-rs/nabz-bt/99-nabz-serial1.rules /opt/nabz-essai-bt/
verifie "! NABZ_ESSAI_RACINE=$B NABZ_ESSAI_PATH=$t/bt/outils sh /opt/nabz-essai-bt/activer-bluetooth.sh > \$t/bt/sortie 2>&1 && grep -qx '/etc/systemd/system/nabz-bt.socket absent .*' \$t/bt/sortie && [ ! -e \$B/appels ]" \
  "activer-bluetooth.sh : essai sans effet dans la copie installée (/opt)"
rm -r /opt/nabz-essai-bt
# Paquets bloqués (apt-mark hold : « hold ok installed ») : déjà installés.
lapin_bt
printf '#!/bin/sh\necho "hold ok installed"\n' > "$t/bt/outils/dpkg-query"
verifie "activer && ! grep -q apt-get \$B/appels" "activer-bluetooth.sh : paquets bloqués (hold) vus comme installés"
printf '#!/bin/sh\n[ -e "$NABZ_ESSAI_RACINE/paquets-installes" ] && echo "install ok installed"\n' > "$t/bt/outils/dpkg-query"

# enceinte.sh à blanc (NABZ_ESSAI_RACINE) : refus sans le Bluetooth de nabz préparé ou sans puce,
# rien d'installé ; refus d'un système sans bluez-alsa-utils, rien de masqué ; sinon les unités de
# BlueALSA masquées avant l'installation, puis l'enceinte activée et démarrée, « fini » en dernière
# ligne du journal ; rallumée, rien d'installé à nouveau, mais les unités de BlueALSA arrêtées et
# masquées si elles ne le sont pas (paquet installé à la main) ; apt en panne : « échec
# installation » ; un échec imprévu (systemctl mask) : « échec demarrage » ; preparer pose la
# politique D-Bus (une fois) et fait relire le bus.
rm -rf "$t/enc" && mkdir -p "$t/enc/outils" "$t/enc/share"
cp "$t/bt/outils/apt-get" "$t/bt/outils/dpkg-query" "$t/enc/outils/"
cp /depot/nabz-rs/nabz-bt/enceinte.sh /depot/nabz-rs/nabz-bt/nabz-enceinte-dbus.conf "$t/enc/share/"
E=$t/enc/racine
cat > "$t/enc/outils/systemctl" <<'FIN'
#!/bin/sh
echo "systemctl $*" >> "$NABZ_ESSAI_RACINE/appels"
case $* in
  "is-enabled nabz-bt.socket") [ -e "$NABZ_ESSAI_RACINE/socket-activee" ] ;;
  mask*) [ ! -e "$NABZ_ESSAI_RACINE/mask-en-panne" ] ;;
esac
FIN
cat > "$t/enc/outils/apt-cache" <<'FIN'
#!/bin/sh
[ -e "$NABZ_ESSAI_RACINE/sans-bluealsa" ] && echo "  Candidate: (none)" && exit 0
echo "  Candidate: 4.3.1-3"
FIN
printf '#!/bin/sh\necho "busctl $*" >> "$NABZ_ESSAI_RACINE/appels"\n' > "$t/enc/outils/busctl"
chmod 755 "$t/enc/outils"/*
lapin_enceinte() {
  rm -rf "$E"
  mkdir -p "$E/etc/systemd/system" "$E/sys/class/bluetooth/hci0"
  ln -s /dev/null "$E/etc/systemd/system/bluetooth.service"
  touch "$E/socket-activee"
}
enceinte() {
  NABZ_ESSAI_RACINE=$E NABZ_ESSAI_PATH=$t/enc/outils sh "$t/enc/share/enceinte.sh" "$@" > "$t/enc/sortie" 2>&1
}
code_enceinte() { tail -n 1 "$E/var/lib/nabz/enceinte.log"; }
lapin_enceinte
verifie "enceinte allumer && [ \"\$(code_enceinte)\" = fini ] && [ \$(stat -c %a \$E/var/lib/nabz/enceinte.log) = 644 ]" \
  "enceinte.sh allumer : réussi, « fini » en dernière ligne du journal (lisible par l'interface)"
verifie "grep -E 'mask|apt-get|enable --now' \$E/appels | tr '\\n' ' ' | grep -q '^apt-get update -q -o DPkg::Lock::Timeout=300 systemctl mask bluealsa.service systemctl mask bluealsa-aplay.service apt-get install .*bluez-alsa-utils systemctl enable --now nabz-enceinte-bluetoothd.service'" \
  "enceinte.sh allumer : unités de BlueALSA masquées avant l'installation, puis l'enceinte activée et démarrée"
: > "$E/appels"
verifie "enceinte allumer && ! grep -q apt-get \$E/appels && grep -qx 'systemctl enable --now nabz-enceinte-bluetoothd.service' \$E/appels" \
  "enceinte.sh allumer : rallumée, rien d'installé à nouveau"
verifie "grep -qx 'systemctl stop bluealsa.service' \$E/appels && grep -qx 'systemctl mask bluealsa-aplay.service' \$E/appels" \
  "enceinte.sh allumer : paquet déjà installé, ses unités pas masquées : arrêtées et masquées"
ln -s /dev/null "$E/etc/systemd/system/bluealsa.service"
ln -s /dev/null "$E/etc/systemd/system/bluealsa-aplay.service"
: > "$E/appels"
verifie "enceinte allumer && ! grep -qE 'stop bluealsa|mask' \$E/appels" \
  "enceinte.sh allumer : unités de BlueALSA déjà masquées, rien de refait"
lapin_enceinte
touch "$E/mask-en-panne"
refuse "enceinte allumer" "enceinte.sh allumer : systemctl mask en échec : refus"
verifie "[ \"\$(code_enceinte)\" = 'échec demarrage' ] && ! grep -q 'enable --now' \$E/appels" \
  "enceinte.sh allumer : échec imprévu noté « échec demarrage » (la page le dit)"
lapin_enceinte
rm "$E/socket-activee"
refuse "enceinte allumer" "enceinte.sh allumer : Bluetooth de nabz pas préparé : refus"
verifie "[ \"\$(code_enceinte)\" = 'échec bluetooth' ] && ! grep -qE 'apt-get|enable --now' \$E/appels" \
  "enceinte.sh allumer : « échec bluetooth », rien d'installé ni d'activé"
lapin_enceinte
rmdir "$E/sys/class/bluetooth/hci0"
refuse "enceinte allumer" "enceinte.sh allumer : pas de puce : refus"
verifie "[ \"\$(code_enceinte)\" = 'échec puce' ]" "enceinte.sh allumer : « échec puce »"
lapin_enceinte
touch "$E/sans-bluealsa"
refuse "enceinte allumer" "enceinte.sh allumer : système sans bluez-alsa-utils : refus"
verifie "[ \"\$(code_enceinte)\" = 'échec systeme' ] && ! grep -qE 'mask|apt-get install|enable --now' \$E/appels" \
  "enceinte.sh allumer : « échec systeme », rien de masqué, installé ni activé"
lapin_enceinte
touch "$E/apt-en-panne"
refuse "enceinte allumer" "enceinte.sh allumer : apt en panne : refus"
verifie "[ \"\$(code_enceinte)\" = 'échec installation' ] && ! grep -q 'enable --now' \$E/appels" \
  "enceinte.sh allumer : « échec installation », rien d'activé"
lapin_enceinte
verifie "enceinte preparer && cmp -s \$E/etc/dbus-1/system.d/nabz-enceinte.conf /depot/nabz-rs/nabz-bt/nabz-enceinte-dbus.conf && [ \$(stat -c %a \$E/etc/dbus-1/system.d/nabz-enceinte.conf) = 644 ] && grep -q ReloadConfig \$E/appels" \
  "enceinte.sh preparer : politique D-Bus posée (0644), bus relu"
: > "$E/appels"
verifie "enceinte preparer && ! grep -q busctl \$E/appels" "enceinte.sh preparer : politique déjà là, rien de refait"
refuse "enceinte eteindre" "enceinte.sh : commande inconnue refusée"

# nabz-pilotes à blanc (NABZ_ESSAI_RACINE, faux make, dpkg-query et git dans NABZ_ESSAI_PATH) :
# crochet des en-têtes qui compile chaque pilote de pilotes.txt présent dans /opt et pose la
# marque ; un journal par noyau ; lecteur mis en commentaire par nabboot gardé tel quel (avec
# paramètres, fin de ligne Windows) ; crochet de l'image qui laisse faire celui des en-têtes
# (en cours d'installation, ou déjà passé ; « hold ok installed » vu comme installé) ; pilote à
# un autre commit ou modifié refusé ; échec d'un pilote : sortie 0, marque retirée, message, et
# code non nul avec --strict ; rien sans version, sans modules ni en-têtes.
rm -rf "$t/pil" && mkdir -p "$t/pil/outils" "$t/pil/etc/kernel/postinst.d" "$t/pil/etc/kernel/header_postinst.d"
for crochet in postinst.d header_postinst.d; do cp "$P/nabz-pilotes" "$t/pil/etc/kernel/$crochet/"; done
R=$t/pil/racine
# Comme les vrais Makefile : « make install » décommente l'overlay par préfixe.
cat > "$t/pil/outils/make" <<'FIN'
#!/bin/sh
pilote=${PWD##*/}
echo "$pilote make $*" >> "$NABZ_ESSAI_RACINE/appels"
[ ! -e "$NABZ_ESSAI_RACINE/make-en-panne-$pilote" ] || exit 2
if [ "$1" = install ]; then sed -i -e "s/^#dtoverlay=$pilote/dtoverlay=$pilote/" "$NABZ_ESSAI_RACINE/boot/firmware/config.txt"; fi
FIN
printf '#!/bin/sh\ncat "$NABZ_ESSAI_RACINE/etat-entetes" 2>/dev/null\n' > "$t/pil/outils/dpkg-query"
# uname -r : le noyau en service, RACINE/en-service (sinon un noyau qui n'est pas installé, comme
# dans le chroot de l'image).
printf '#!/bin/sh\ncat "$NABZ_ESSAI_RACINE/en-service" 2>/dev/null || echo 7.0.0-essai\n' > "$t/pil/outils/uname"
# git init -q DOSSIER ; git -C DOSSIER rev-parse HEAD : DOSSIER/.commit ; status … :
# DOSSIER/.modifie ; cat-file -e COMMIT^{commit} : COMMIT dans DOSSIER/.objets (le dépôt local) ;
# fetch -q --depth 1 DÉPÔT COMMIT (refusé si RACINE/reseau-coupe) : COMMIT ajouté à .objets ;
# checkout -q --detach COMMIT : .commit, s'il est dans .objets (et un Makefile).
cat > "$t/pil/outils/git" <<'FIN'
#!/bin/sh
if [ "$1" = init ]; then mkdir -p "$3/.git"; exit 0; fi
case $3 in
  rev-parse) cat "$2/.commit" ;;
  status) cat "$2/.modifie" 2>/dev/null || true ;;
  cat-file) grep -qx "${5%"^{commit}"}" "$2/.objets" 2>/dev/null ;;
  fetch)
    [ ! -e "$NABZ_ESSAI_RACINE/reseau-coupe" ] || exit 128
    echo "git fetch ${2##*/} $8" >> "$NABZ_ESSAI_RACINE/appels"
    echo "$8" >> "$2/.objets"
    ;;
  checkout) grep -qx "$6" "$2/.objets" && echo "$6" > "$2/.commit" && touch "$2/Makefile" ;;
esac
FIN
chmod 755 "$t/pil/outils"/*
noyau=6.18.60+rpt-rpi-v6
lapin_pil() {
  rm -rf "$R"
  mkdir -p "$R/lib/modules/$noyau/kernel" "$R/lib/modules/$noyau/build" "$R/boot/firmware" "$R/var/lib/dpkg/info" \
    "$R/opt/nabz/share/nabz-pilotes"
  cp "$P/pilotes.txt" "$R/opt/nabz/share/nabz-pilotes/"
  touch "$R/lib/modules/$noyau/build/Makefile"
  grep -v '^#' "$P/pilotes.txt" | while read -r pilote _depot commit; do
    mkdir -p "$R/opt/$pilote/.git" && touch "$R/opt/$pilote/Makefile" && echo "$commit" > "$R/opt/$pilote/.commit" &&
      echo "$commit" > "$R/opt/$pilote/.objets"
  done
  printf 'dtoverlay=cr14\n#dtoverlay=st25r391x\n' > "$R/boot/firmware/config.txt"
}
crochet() { # postinst.d|header_postinst.d ARGUMENTS…
  c=$1
  shift
  NABZ_ESSAI_RACINE=$R NABZ_ESSAI_PATH=$t/pil/outils sh "$t/pil/etc/kernel/$c/nabz-pilotes" "$@" > "$t/pil/sortie" 2>&1
}
lapin_pil
verifie "crochet header_postinst.d $noyau && [ \$(grep -c 'make KERNELRELEASE=$noyau' \$R/appels) = 4 ] && [ \$(grep -c 'make install KERNELRELEASE=$noyau' \$R/appels) = 4 ] && [ \$(grep -c 'make clean' \$R/appels) = 4 ] && [ -f \$R/var/lib/nabz/pilotes/$noyau ] && [ -s \$R/var/lib/nabz/pilotes/compilation-$noyau.log ]" \
  "nabz-pilotes : les quatre pilotes compilés et installés pour le noyau, marque posée"
verifie "[ \"\$(sed -n 's/^\([^ ]*\) make KERNELRELEASE=.*/\1/p' \$R/appels | tr '\n' ' ')\" = 'wm8960 tagtagtag-ears st25r391x cr14 ' ]" \
  "nabz-pilotes : dans l ordre de pilotes.txt"
verifie "grep -qx '#dtoverlay=st25r391x' \$R/boot/firmware/config.txt && grep -qx 'dtoverlay=cr14' \$R/boot/firmware/config.txt" \
  "nabz-pilotes : le lecteur mis en commentaire par nabboot le reste"
mkdir -p "$R/lib/modules/6.18.65+rpt-rpi-v6/kernel" "$R/lib/modules/6.18.65+rpt-rpi-v6/build"
touch "$R/lib/modules/6.18.65+rpt-rpi-v6/build/Makefile"
verifie "crochet header_postinst.d 6.18.65+rpt-rpi-v6 && grep -q 'noyau $noyau' \$R/var/lib/nabz/pilotes/compilation-$noyau.log && grep -q 'noyau 6.18.65+rpt-rpi-v6' \$R/var/lib/nabz/pilotes/compilation-6.18.65+rpt-rpi-v6.log" \
  "nabz-pilotes : un journal par noyau (celui d un autre noyau laisse le premier)"
# Lecteur en commentaire avec paramètres, fin de ligne Windows : gardé tel quel.
lapin_pil
printf 'dtoverlay=st25r391x\r\n#dtoverlay=cr14,addr=0x50\r\n' > "$R/boot/firmware/config.txt"
verifie "crochet header_postinst.d $noyau && [ \"\$(cat \$R/boot/firmware/config.txt)\" = \"\$(printf 'dtoverlay=st25r391x\r\n#dtoverlay=cr14,addr=0x50\r')\" ]" \
  "nabz-pilotes : lecteur en commentaire avec paramètres et fin de ligne Windows, gardé"
# Crochet de l'image : les en-têtes en cours d'installation, ou déjà compilés après l'image.
lapin_pil
echo "install ok unpacked" > "$R/etat-entetes"
verifie "crochet postinst.d $noyau /boot/vmlinuz && [ ! -e \$R/appels ]" \
  "nabz-pilotes (image) : en-têtes en cours d'installation, leur crochet compilera"
echo "install ok installed" > "$R/etat-entetes"
touch -d '2026-01-01' "$R/var/lib/dpkg/info/linux-image-$noyau.list"
mkdir -p "$R/var/lib/nabz/pilotes"
awk '/^[^#]/ && NF { print $1, $3 }' "$P/pilotes.txt" > "$R/var/lib/nabz/pilotes/$noyau"
verifie "crochet postinst.d $noyau /boot/vmlinuz && [ ! -e \$R/appels ]" \
  "nabz-pilotes (image) : déjà compilé par le crochet des en-têtes, rien de refait"
rm "$R/var/lib/nabz/pilotes/$noyau"
verifie "crochet postinst.d $noyau /boot/vmlinuz && [ \$(grep -c 'make install' \$R/appels) = 4 ]" \
  "nabz-pilotes (image) : en-têtes installés, pas de marque : compilé"
lapin_pil
echo "hold ok installed" > "$R/etat-entetes"
verifie "crochet postinst.d $noyau /boot/vmlinuz && [ \$(grep -c 'make install' \$R/appels) = 4 ]" \
  "nabz-pilotes (image) : en-têtes bloqués (hold ok installed) vus comme installés : compilé"
# Compilé avant l'image, avec les seuls en-têtes (nabz-systeme) : la marque, plus récente que le
# déballage des en-têtes mais pas que celui de l'image, suffit ; pas celle d'autres commits.
lapin_pil
echo "install ok installed" > "$R/etat-entetes"
mkdir -p "$R/var/lib/nabz/pilotes"
touch -d '2026-01-01' "$R/var/lib/dpkg/info/linux-headers-$noyau.list"
awk '/^[^#]/ && NF { print $1, $3 }' "$P/pilotes.txt" > "$R/var/lib/nabz/pilotes/$noyau"
touch -d '2026-06-01' "$R/var/lib/nabz/pilotes/$noyau"
touch "$R/var/lib/dpkg/info/linux-image-$noyau.list"
verifie "crochet postinst.d $noyau /boot/vmlinuz && [ ! -e \$R/appels ]" \
  "nabz-pilotes (image) : compilé avant l image par nabz-systeme (marque après les en-têtes), rien de refait"
echo "wm8960 0000000000000000000000000000000000000000" > "$R/var/lib/nabz/pilotes/$noyau"
touch -d '2026-06-01' "$R/var/lib/nabz/pilotes/$noyau"
verifie "crochet postinst.d $noyau /boot/vmlinuz && [ \$(grep -c 'make install' \$R/appels) = 4 ]" \
  "nabz-pilotes (image) : marque d autres commits que pilotes.txt, recompilé"
# --strict pour un noyau dont l'image n'est pas encore installée (nabz-systeme : compiler
# d'abord) : compilé, le lien /lib/modules/VERSION/build posé vers les en-têtes ; sans --strict
# (crochet des en-têtes), rien ; sans en-têtes, code non nul.
lapin_pil
avance=6.18.70+rpt-rpi-v6
mkdir -p "$R/usr/src/linux-headers-$avance" && touch "$R/usr/src/linux-headers-$avance/Makefile"
verifie "crochet header_postinst.d $avance && [ ! -e \$R/appels ] && [ ! -e \$R/lib/modules/$avance ]" \
  "nabz-pilotes : crochet des en-têtes d un noyau sans image, rien (ni lien)"
verifie "crochet header_postinst.d --strict $avance && [ \$(grep -c 'make install KERNELRELEASE=$avance' \$R/appels) = 4 ] && [ \"\$(readlink \$R/lib/modules/$avance/build)\" = \$R/usr/src/linux-headers-$avance ] && [ -f \$R/var/lib/nabz/pilotes/$avance ]" \
  "nabz-pilotes --strict : noyau sans image, lien des en-têtes posé, compilé, marque posée"
refuse "crochet header_postinst.d --strict 6.18.71+rpt-rpi-v6" \
  "nabz-pilotes --strict : noyau sans image ni en-têtes, code non nul"
# Un pilote en échec : sortie 0 (apt continue), marque retirée, message ; --strict : code non nul.
lapin_pil
touch "$R/make-en-panne-cr14"
verifie "crochet header_postinst.d $noyau && [ ! -e \$R/var/lib/nabz/pilotes/$noyau ] && grep -q 'échec de la compilation de cr14' \$t/pil/sortie && [ \$(grep -c 'make install' \$R/appels) = 3 ]" \
  "nabz-pilotes : un pilote en échec, sortie 0, marque retirée, les autres installés"
refuse "crochet header_postinst.d --strict $noyau" "nabz-pilotes --strict : un pilote en échec, code non nul"
# Un dossier à un autre commit, ou modifié : refusé, rien n'y est compilé.
lapin_pil
echo 0000000000000000000000000000000000000000 > "$R/opt/st25r391x/.commit"
echo ' M st25r391x.c' > "$R/opt/cr14/.modifie"
verifie "crochet header_postinst.d $noyau && ! grep -q '^st25r391x make' \$R/appels && ! grep -q '^cr14 make' \$R/appels && [ \$(grep -c 'make install' \$R/appels) = 2 ] && [ ! -e \$R/var/lib/nabz/pilotes/$noyau ] && grep -q 'st25r391x n.est pas au commit' \$t/pil/sortie" \
  "nabz-pilotes : pilote à un autre commit ou modifié, refusé, marque non posée"
refuse "crochet header_postinst.d --strict $noyau" "nabz-pilotes --strict : pilote refusé, code non nul"
# Rien sans version, version piégée, modules ou en-têtes absents, liste absente.
lapin_pil
verifie "crochet header_postinst.d && crochet header_postinst.d ../x && crochet header_postinst.d 6.1.0-autre && [ ! -e \$R/appels ]" \
  "nabz-pilotes : rien sans version, avec « .. », ni pour un noyau sans modules"
# --aligner (mise à jour ou retour arrière de nabz) : rien hors de Trixie (pas de crochet posé)
# ni si tout est au commit et compilé (marque) ; un commit changé dans pilotes.txt : dossier
# propre mis au commit, puis tous les pilotes recompilés ; dossier modifié à la main laissé ;
# réseau coupé : rien de changé, code 0 ; commit déjà dans le dépôt local : pas de fetch ;
# compilation en échec : reprise au --aligner suivant ; pilote ajouté : cloné. --strict
# (install.sh) : code non nul dans chaque cas d'échec.
commit_wm8960=$(awk '$1 == "wm8960" { print $3 }' "$P/pilotes.txt")
lapin_aligner() { # le lapin, sous Trixie (crochet posé), pilotes compilés pour le noyau
  lapin_pil
  mkdir -p "$R/etc/kernel/header_postinst.d" "$R/var/lib/nabz/pilotes"
  ln -s /opt/nabz/share/nabz-pilotes/nabz-pilotes "$R/etc/kernel/header_postinst.d/nabz-pilotes"
  awk '/^[^#]/ && NF { print $1, $3 }' "$P/pilotes.txt" > "$R/var/lib/nabz/pilotes/$noyau"
}
nouveau_commit() { sed -i "s/$commit_wm8960/0123456789abcdef0123456789abcdef01234567/" "$R/opt/nabz/share/nabz-pilotes/pilotes.txt"; }
lapin_pil
nouveau_commit
verifie "crochet header_postinst.d --aligner && [ ! -s \$R/appels ] && grep -qx $commit_wm8960 \$R/opt/wm8960/.commit" \
  "nabz-pilotes --aligner : pas de crochet du noyau (Raspbian 11), rien de fait"
lapin_aligner
verifie "crochet header_postinst.d --aligner && [ ! -s \$R/appels ]" \
  "nabz-pilotes --aligner : tout au commit et compilé, rien de fait"
nouveau_commit
verifie "crochet header_postinst.d --aligner && grep -qx 0123456789abcdef0123456789abcdef01234567 \$R/opt/wm8960/.commit && grep -qx 'git fetch wm8960 0123456789abcdef0123456789abcdef01234567' \$R/appels && [ \$(grep -c 'make install KERNELRELEASE=$noyau' \$R/appels) = 4 ] && grep -q 'prochain redémarrage' \$t/pil/sortie && grep -qx 'wm8960 0123456789abcdef0123456789abcdef01234567' \$R/var/lib/nabz/pilotes/$noyau" \
  "nabz-pilotes --aligner : commit changé, dossier mis au commit, pilotes recompilés, marque des commits"
rm "$R/appels"
verifie "crochet header_postinst.d --aligner && [ ! -s \$R/appels ]" \
  "nabz-pilotes --aligner : relancé, rien de refait"
lapin_aligner
nouveau_commit
echo " M wm8960.c" > "$R/opt/wm8960/.modifie"
verifie "crochet header_postinst.d --aligner && grep -qx $commit_wm8960 \$R/opt/wm8960/.commit && ! grep -q 'git fetch' \$R/appels && ! grep -q make \$R/appels && grep -q 'modifié à la main' \$t/pil/sortie" \
  "nabz-pilotes --aligner : dossier modifié à la main laissé, signalé, rien compilé"
refuse "crochet header_postinst.d --aligner --strict" \
  "nabz-pilotes --aligner --strict (install.sh) : dossier modifié à la main, code non nul"
rm "$R/opt/wm8960/.modifie"
touch "$R/reseau-coupe"
verifie "crochet header_postinst.d --aligner && grep -qx $commit_wm8960 \$R/opt/wm8960/.commit && ! grep -q make \$R/appels && grep -q 'pas mis au commit' \$t/pil/sortie" \
  "nabz-pilotes --aligner : réseau coupé, rien de changé, code 0, signalé"
# Retour arrière au démarrage, hors réseau : l'ancien commit est encore dans le dépôt local.
lapin_aligner
echo 0123456789abcdef0123456789abcdef01234567 > "$R/opt/wm8960/.commit"
echo 0123456789abcdef0123456789abcdef01234567 >> "$R/opt/wm8960/.objets"
sed -i "s/$commit_wm8960/0123456789abcdef0123456789abcdef01234567/" "$R/var/lib/nabz/pilotes/$noyau"
touch "$R/reseau-coupe"
verifie "crochet header_postinst.d --aligner && grep -qx $commit_wm8960 \$R/opt/wm8960/.commit && ! grep -q 'git fetch' \$R/appels && [ \$(grep -c 'make install KERNELRELEASE=$noyau' \$R/appels) = 4 ]" \
  "nabz-pilotes --aligner : retour arrière hors réseau, ancien commit local repris sans fetch, recompilé"
# Compilation interrompue (make en panne) : pas de « recompilés », marque absente ; relancé, il
# recompile ; relancé encore, rien.
lapin_aligner
nouveau_commit
touch "$R/make-en-panne-cr14"
verifie "crochet header_postinst.d --aligner && grep -q 'échec de la recompilation des pilotes pour 1 noyau' \$t/pil/sortie && ! grep -q 'recompilés' \$t/pil/sortie && [ ! -e \$R/var/lib/nabz/pilotes/$noyau ]" \
  "nabz-pilotes --aligner : make en panne, échec compté et signalé, pas de « recompilés », marque retirée"
refuse "crochet header_postinst.d --aligner --strict" \
  "nabz-pilotes --aligner --strict (install.sh) : make en panne, code non nul"
rm "$R/make-en-panne-cr14" "$R/appels"
verifie "crochet header_postinst.d --aligner && ! grep -q 'git fetch' \$R/appels && [ \$(grep -c 'make install KERNELRELEASE=$noyau' \$R/appels) = 4 ] && grep -q 'recompilés pour 1 noyau' \$t/pil/sortie" \
  "nabz-pilotes --aligner : relancé après la panne, recompilé"
rm "$R/appels"
verifie "crochet header_postinst.d --aligner && [ ! -s \$R/appels ]" \
  "nabz-pilotes --aligner : relancé encore, rien de refait"
verifie "crochet header_postinst.d --aligner --strict && [ ! -s \$R/appels ]" \
  "nabz-pilotes --aligner --strict (install.sh) : tout à jour, code 0, rien de refait"
# Deux noyaux (apt garde l'ancien après une mise à jour du noyau) : seulement le noyau en
# service et le plus récent de chaque variante, celui qui démarrera ; l'ancien, signalé
# seulement s'il était à recompiler ; le plus récent sans en-têtes : signalé, sans échec.
nouveau=6.18.65+rpt-rpi-v6
deux_noyaux() { # le lapin avec l'ancien noyau compilé, et le nouveau ($1 : en service)
  lapin_aligner
  mkdir -p "$R/lib/modules/$nouveau/kernel" "$R/lib/modules/$nouveau/build"
  touch "$R/lib/modules/$nouveau/build/Makefile"
  echo "$1" > "$R/en-service"
}
compiles_pour() { grep -c "make install KERNELRELEASE=$1\$" "$R/appels"; }
deux_noyaux "$nouveau"
verifie "crochet header_postinst.d --aligner && [ \$(compiles_pour $nouveau) = 4 ] && ! grep -q 'KERNELRELEASE=$noyau' \$R/appels && ! grep -q remplacé \$t/pil/sortie" \
  "nabz-pilotes --aligner : deux noyaux, le nouveau en service, seul compilé ; l ancien (déjà compilé) passé sans un mot"
deux_noyaux "$nouveau"
nouveau_commit
verifie "crochet header_postinst.d --aligner --strict && [ \$(compiles_pour $nouveau) = 4 ] && ! grep -q 'KERNELRELEASE=$noyau' \$R/appels && grep -q 'ancien noyau $noyau (le lapin tourne déjà sur $nouveau)' \$t/pil/sortie && ! grep -q 'prochain démarrage' \$t/pil/sortie && grep -q 'recompilés pour 1 noyau' \$t/pil/sortie" \
  "nabz-pilotes --aligner : pilotes.txt changé, l ancien noyau pas recompilé (signalé comme ancien), le nouveau oui"
rm "$R/appels"
verifie "crochet header_postinst.d --aligner && [ ! -s \$R/appels ]" \
  "nabz-pilotes --aligner : relancé, rien de refait (l ancien noyau reste sans la marque)"
deux_noyaux "$noyau"
nouveau_commit
verifie "crochet header_postinst.d --aligner && [ \$(compiles_pour $nouveau) = 4 ] && [ \$(compiles_pour $noyau) = 4 ]" \
  "nabz-pilotes --aligner : pas encore redémarré (l ancien en service), les deux compilés"
deux_noyaux 7.0.0-essai
nouveau_commit
verifie "crochet header_postinst.d --aligner && [ \$(compiles_pour $nouveau) = 4 ] && [ \$(compiles_pour $noyau) = 0 ] && grep -q 'noyau $noyau remplacé par $nouveau au prochain démarrage' \$t/pil/sortie" \
  "nabz-pilotes --aligner : noyau en service pas installé (chroot de l image), le plus récent seul ; l autre, remplacé au prochain démarrage"
deux_noyaux 7.0.0-essai
nouveau_commit
rm -r "$R/lib/modules/$nouveau/build"
verifie "crochet header_postinst.d --aligner --strict && ! grep -q make \$R/appels && grep -q 'pas d.en-têtes pour le noyau $nouveau' \$t/pil/sortie" \
  "nabz-pilotes --aligner : le plus récent sans en-têtes, signalé, l ancien pas compilé à sa place, code 0"
deux_noyaux 7.0.0-essai
rm -r "$R/lib/modules/$nouveau/kernel"
nouveau_commit
verifie "crochet header_postinst.d --aligner && [ \$(compiles_pour $noyau) = 4 ] && [ \$(compiles_pour $nouveau) = 0 ]" \
  "nabz-pilotes --aligner : en-têtes d un noyau sans modules (image pas encore déballée) : l autre compilé"
# sort -V (6.18.9 avant 6.18.10), et une autre variante : le plus récent de chacune.
lapin_aligner
rm -r "$R/lib/modules/$noyau"
for v in 6.18.9+rpt-rpi-v6 6.18.10+rpt-rpi-v6 6.18.5+rpt-rpi-v7; do
  mkdir -p "$R/lib/modules/$v/kernel" "$R/lib/modules/$v/build" && touch "$R/lib/modules/$v/build/Makefile"
done
verifie "crochet header_postinst.d --aligner && [ \$(compiles_pour 6.18.10+rpt-rpi-v6) = 4 ] && [ \$(compiles_pour 6.18.5+rpt-rpi-v7) = 4 ] && [ \$(compiles_pour 6.18.9+rpt-rpi-v6) = 0 ]" \
  "nabz-pilotes --aligner : le plus récent de chaque variante (6.18.10 après 6.18.9)"
# Un pilote ajouté à pilotes.txt après l'installation : cloné, puis compilé avec les autres.
lapin_aligner
echo "nouveau https://exemple.invalid/nouveau 89abcdef0123456789abcdef0123456789abcdef" >> "$R/opt/nabz/share/nabz-pilotes/pilotes.txt"
verifie "crochet header_postinst.d --aligner && grep -qx 89abcdef0123456789abcdef0123456789abcdef \$R/opt/nouveau/.commit && [ ! -e \$R/opt/nouveau.nouveau ] && [ \$(grep -c 'make install KERNELRELEASE=$noyau' \$R/appels) = 5 ]" \
  "nabz-pilotes --aligner : pilote ajouté à pilotes.txt cloné, puis compilé"
lapin_pil
rm "$R/opt/nabz/share/nabz-pilotes/pilotes.txt"
verifie "crochet header_postinst.d $noyau && [ ! -e \$R/appels ] && grep -q 'liste des pilotes absente' \$t/pil/sortie" \
  "nabz-pilotes : liste des pilotes absente (version d avant), signalé, rien de compilé"
lapin_pil
rm "$R/lib/modules/$noyau/build/Makefile"
verifie "crochet header_postinst.d $noyau && [ ! -e \$R/appels ] && grep -q 'pas d.en-têtes' \$t/pil/sortie" \
  "nabz-pilotes : en-têtes absents, signalé, rien de compilé"
# La copie installée (/etc/kernel) ignore les variables d'essai : elle regarde le vrai
# /lib/modules du conteneur, où ce noyau n'existe pas, et ne fait rien.
lapin_pil
mkdir -p /etc/kernel/header_postinst.d
cp "$P/nabz-pilotes" /etc/kernel/header_postinst.d/nabz-pilotes-essai
verifie "NABZ_ESSAI_RACINE=$R NABZ_ESSAI_PATH=$t/pil/outils sh /etc/kernel/header_postinst.d/nabz-pilotes-essai $noyau && [ ! -e \$R/appels ]" \
  "nabz-pilotes : essai sans effet dans la copie installée (/etc/kernel)"
rm /etc/kernel/header_postinst.d/nabz-pilotes-essai

# nabz-systeme à blanc (la mise à jour du système du lapin : RACINE, faux apt-get, apt-cache,
# apt-mark, dpkg, dpkg-query et nabz-pilotes). La base dpkg : RACINE/dpkg/<paquet>, ligne 1
# « ii » ou « hi » (bloqué), ligne 2 son Depends ; le candidat d'apt : RACINE/apt/candidate et
# RACINE/apt/depends. verifier : rien, correctif de la série, autre série, noyau déjà plus récent,
# Zero 2 W, métapaquet absent, Raspbian 11, à redémarrer ; bloquer ; installer : réussie (ordre,
# blocage levé puis reposé), rien à faire, pilotes en échec (en-têtes retirés, blocage en place),
# réseau, apt occupé, verrou tenu (une autre mise à jour, deux clics) ; coupures aux étapes 3, 4
# et 5, reprises au démarrage ou au lancement suivant ; reprise impossible ; témoin piégé.
o=$t/sys/outils
S=$t/sys/racine
mkdir -p "$o"
cat > "$o/dpkg-query" <<'FIN'
#!/bin/sh
# dpkg-query -W -f FORMAT MOTIF…
format=$3
shift 3
for motif; do
  for f in "$RACINE"/dpkg/$motif; do
    [ -f "$f" ] || continue
    etat=$(sed -n 1p "$f")
    case $format in
      '${db:Status-Abbrev}') printf '%s ' "$etat" ;;
      '${Depends}') sed -n 2p "$f" | tr -d '\n' ;;
      *) printf '%s  %s\n' "$etat" "${f##*/}" ;;
    esac
  done
done
FIN
cat > "$o/apt-cache" <<'FIN'
#!/bin/sh
echo "apt-cache $*" >> "$RACINE/appels"
# show --no-all-versions PAQUET : la version candidate seule, rien sans candidat.
candidate=$(cat "$RACINE/apt/candidate" 2>/dev/null || echo '(none)')
case $1 in
  show) [ "$candidate" = '(none)' ] || printf 'Package: %s\nVersion: %s\nDepends: %s\n' "$3" "$candidate" "$(cat "$RACINE/apt/depends")" ;;
esac
FIN
cat > "$o/apt-mark" <<'FIN'
#!/bin/sh
echo "apt-mark $*" >> "$RACINE/appels"
action=$1
shift
for p; do
  case $action in
    hold) sed -i '1s/^ii$/hi/' "$RACINE/dpkg/$p" ;;
    unhold) sed -i '1s/^hi$/ii/' "$RACINE/dpkg/$p" ;;
  esac
done
FIN
cat > "$o/dpkg" <<'FIN'
#!/bin/sh
echo "dpkg $*" >> "$RACINE/appels"
FIN
# systemd-run : l'unité passagère notée, sans ses options (--unit…).
cat > "$o/systemd-run" <<'FIN'
#!/bin/sh
while [ "${1#--}" != "$1" ]; do shift; done
echo "systemd-run $*" >> "$RACINE/appels"
FIN
# apt-get : refuse un paquet bloqué sans --allow-change-held-packages (comme le vrai) ;
# « apt-occupe » : le verrou ; « reseau-coupe » : le téléchargement ; « apt-en-panne » :
# l'installation ; « couper-entetes », « couper-metas » : coupure de courant au milieu ;
# « introuvable » : un paquet qui n'est pas du noyau, absent des listes jusqu'à « update ».
cat > "$o/apt-get" <<'FIN'
#!/bin/sh
mots="" telechargement="" bloques=0
while [ $# -gt 0 ]; do
  case $1 in
    -o) shift ;;
    --download-only) telechargement=" --download-only" ;;
    --allow-change-held-packages) bloques=1 ;;
    -*) ;;
    *) mots="$mots $1" ;;
  esac
  shift
done
# shellcheck disable=SC2086
set -- $mots
commande=$1
shift
echo "apt-get $commande$telechargement $*" >> "$RACINE/appels"
couper() { exec 9>&-; pkill -KILL -f 'nabz-systeme installer'; exit 1; }
if [ -e "$RACINE/apt-occupe" ]; then
  echo "E: Could not get lock /var/lib/dpkg/lock-frontend. It is held by process 4321 (apt-get)"
  exit 100
fi
case $commande in
  install)
    for p; do
      if [ "$(sed -n 1p "$RACINE/dpkg/$p" 2>/dev/null)" = hi ] && [ $bloques = 0 ]; then
        echo "E: Held packages were changed and -y was used without --allow-change-held-packages."
        exit 100
      fi
    done
    if [ -n "$telechargement" ]; then
      [ ! -e "$RACINE/reseau-coupe" ] || { echo "E: Failed to fetch http://archive.invalid/x.deb"; exit 100; }
      exit 0
    fi
    [ ! -e "$RACINE/apt-en-panne" ] || exit 100
    cible=$(sed -n 's/^linux-image-\([^ ]*\).*/\1/p' "$RACINE/apt/depends" 2>/dev/null)
    for p; do
      case $p in
        linux-image-rpi-* | linux-headers-rpi-*)
          [ ! -e "$RACINE/couper-metas" ] || couper
          printf 'ii\n%s (= 1)\n' "${p%%-rpi-*}-$cible" > "$RACINE/dpkg/$p"
          case $p in linux-image-*) printf 'ii\n\n' > "$RACINE/dpkg/linux-image-$cible"; mkdir -p "$RACINE/lib/modules/$cible/kernel" ;; esac
          ;;
        linux-headers-*)
          v=${p#linux-headers-}
          printf 'ii\n\n' > "$RACINE/dpkg/$p"
          printf 'ii\n\n' > "$RACINE/dpkg/linux-kbuild-${v%%-rpi*}"
          mkdir -p "$RACINE/usr/src/$p" && touch "$RACINE/usr/src/$p/Makefile"
          [ ! -e "$RACINE/couper-entetes" ] || couper
          ;;
        *)
          [ ! -e "$RACINE/introuvable" ] || { echo "E: Unable to locate package $p"; exit 100; }
          printf 'ii\n\n' > "$RACINE/dpkg/$p"
          ;;
      esac
    done
    ;;
  purge) for p; do rm -f "$RACINE/dpkg/$p"; done ;;
  update)
    [ ! -e "$RACINE/reseau-coupe" ] || { echo "E: Failed to fetch http://archive.invalid/InRelease"; exit 100; }
    rm -f "$RACINE/introuvable"
    ;;
esac
FIN
cat > "$o/nabz-pilotes" <<'FIN'
#!/bin/sh
echo "nabz-pilotes $*" >> "$RACINE/appels"
mkdir -p "$RACINE/lib/modules/$2/kernel/input/misc" "$RACINE/var/lib/nabz/pilotes"
if [ -e "$RACINE/couper-pilotes" ]; then exec 9>&-; pkill -KILL -f 'nabz-systeme installer'; exit 1; fi
if [ -e "$RACINE/pilotes-en-panne" ]; then echo "nabz : échec de la compilation de cr14"; exit 1; fi
touch "$RACINE/var/lib/nabz/pilotes/$2"
FIN
chmod 755 "$o"/*
systeme() { # COMMANDE (EN : le noyau en service, 6.18.60+rpt-rpi-v6 par défaut)
  RACINE=$S APT_GET=$o/apt-get APT_CACHE=$o/apt-cache APT_MARK=$o/apt-mark DPKG=$o/dpkg \
    DPKG_QUERY=$o/dpkg-query PILOTES=$o/nabz-pilotes EN_SERVICE=${EN:-6.18.60+rpt-rpi-v6} \
    SYSTEMD_RUN=$o/systemd-run ATTENTE_APT=0 sh "$P/nabz-systeme" "$@" > "$t/sys/sortie" 2>&1
}
# Un Pi Zero W (ou VARIANTE rpi-v7) en 6.18.60, ses métapaquets bloqués ; candidat d'apt $1
# (vide : aucun).
lapin_sys() { # CANDIDAT [VARIANTE]
  v=${2:-rpi-v6}
  rm -rf "${S:?}"
  mkdir -p "$S/dpkg" "$S/apt" "$S/opt/nabz/share/nabz-pilotes" "$S/run" "$S/lib/modules/6.18.60+rpt-$v/kernel"
  cp "$P/noyaux.txt" "$S/opt/nabz/share/nabz-pilotes/"
  printf 'hi\nlinux-image-6.18.60+rpt-%s (= 1:6.18.60-1+rpt1)\n' "$v" > "$S/dpkg/linux-image-$v"
  printf 'hi\nlinux-headers-6.18.60+rpt-%s (= 1:6.18.60-1+rpt1)\n' "$v" > "$S/dpkg/linux-headers-$v"
  for p in "linux-image-6.18.60+rpt-$v" "linux-headers-6.18.60+rpt-$v" linux-kbuild-6.18.60+rpt; do
    printf 'ii\n\n' > "$S/dpkg/$p"
  done
  if [ -n "$1" ]; then
    echo "1:${1%%+*}-1+rpt1" > "$S/apt/candidate"
    echo "linux-image-$1 (= 1:${1%%+*}-1+rpt1)" > "$S/apt/depends"
  fi
}
etat_sys() { systeme noter && systeme verifier && grep -qx "etat=$1" "$t/sys/sortie"; }
lapin_sys ""
verifie "etat_sys a-jour && ! grep -q '^cible=.' \$t/sys/sortie" "nabz-systeme : pas de candidat, à jour"
lapin_sys 6.18.65+rpt-rpi-v6
verifie "etat_sys disponible && grep -qx cible=6.18.65+rpt-rpi-v6 \$t/sys/sortie && grep -qx serie=6.18 \$t/sys/sortie && grep -qx candidat=6.18.65+rpt-rpi-v6 \$S/var/lib/nabz/systeme-candidat" \
  "nabz-systeme : correctif de la série validée (6.18.65), disponible"
verifie "[ \$(grep -c '^apt-cache' \$S/appels) = 1 ] && grep -qx 'apt-cache show --no-all-versions linux-image-rpi-v6' \$S/appels" \
  "nabz-systeme noter : candidat et noyau qu il tire en une seule lecture d apt-cache"
lapin_sys 7.1.2+rpt-rpi-v6
verifie "etat_sys attente && grep -qx serie=7.1 \$t/sys/sortie" "nabz-systeme : autre série (7.1), en attente d une version de nabz"
lapin_sys 6.18.65+rpt-rpi-v6
verifie "EN=6.18.70+rpt-rpi-v6 etat_sys a-jour" "nabz-systeme : noyau en service déjà plus récent que le candidat, à jour (pas de retour en arrière)"
lapin_sys 6.18.65+rpt-rpi-v7 rpi-v7
verifie "EN=6.18.60+rpt-rpi-v7 etat_sys disponible && grep -qx cible=6.18.65+rpt-rpi-v7 \$t/sys/sortie && grep -q 'show --no-all-versions linux-image-rpi-v7' \$S/appels" \
  "nabz-systeme : Zero 2 W (rpi-v7), ses métapaquets"
lapin_sys 6.18.65+rpt-rpi-v6
rm "$S/dpkg/linux-image-rpi-v6"
verifie "etat_sys absent && ! grep -qs apt-cache \$S/appels" "nabz-systeme : métapaquet absent (installation à la main), rien"
lapin_sys 6.18.65+rpt-rpi-v6
verifie "EN=5.15.84+ etat_sys absent" "nabz-systeme : Raspbian 11 (noyau 5.15.84+), rien"
lapin_sys ""
printf 'hi\nlinux-image-6.18.65+rpt-rpi-v6 (= 1:6.18.65-1+rpt1)\n' > "$S/dpkg/linux-image-rpi-v6"
verifie "etat_sys redemarrer && grep -qx cible=6.18.65+rpt-rpi-v6 \$t/sys/sortie" "nabz-systeme : noyau installé plus récent que celui en service, à redémarrer"
lapin_sys 6.18.65+rpt-rpi-v6
echo '(none)' > "$S/apt/candidate"
verifie "etat_sys a-jour" "nabz-systeme : candidat « (none) », à jour"
# bloquer : seulement les métapaquets installés pas encore bloqués.
lapin_sys ""
sed -i '1s/^hi$/ii/' "$S/dpkg/linux-image-rpi-v6"
verifie "systeme bloquer && grep -qx 'apt-mark hold linux-image-rpi-v6' \$S/appels && [ \"\$(sed -n 1p \$S/dpkg/linux-image-rpi-v6)\" = hi ]" \
  "nabz-systeme bloquer : métapaquet de l image bloqué, celui des en-têtes déjà bloqué laissé"
rm "$S/appels"
verifie "systeme bloquer && [ ! -e \$S/appels ]" "nabz-systeme bloquer : tout bloqué, apt-mark pas lancé"
# installer : réussie.
bloques() { [ "$(sed -n 1p "$S/dpkg/linux-image-rpi-v6")" = hi ] && [ "$(sed -n 1p "$S/dpkg/linux-headers-rpi-v6")" = hi ]; }
journal_sys() { cat "$S/var/lib/nabz/nabz-systeme.log"; }
lapin_sys 6.18.65+rpt-rpi-v6
verifie "systeme installer && bloques && [ ! -e \$S/var/lib/nabz/systeme-en-cours ] && [ ! -e \$S/var/lib/nabz/nabz-systeme-echec ] && journal_sys | tail -n 1 | grep -q '^\[6/6 fini\]'" \
  "nabz-systeme installer : réussie, blocage reposé, pas de témoin ni d échec, dernière étape « fini »"
verifie "[ \"\$(grep -E '^(apt-get install|nabz-pilotes|apt-mark)' \$S/appels | tr '\n' '|')\" = 'apt-get install --download-only linux-headers-6.18.65+rpt-rpi-v6 linux-image-rpi-v6 linux-headers-rpi-v6|apt-get install linux-headers-6.18.65+rpt-rpi-v6|nabz-pilotes --strict 6.18.65+rpt-rpi-v6|apt-mark unhold linux-image-rpi-v6 linux-headers-rpi-v6|apt-get install linux-image-rpi-v6 linux-headers-rpi-v6|apt-mark hold linux-image-rpi-v6 linux-headers-rpi-v6|' ]" \
  "nabz-systeme installer : tout téléchargé, en-têtes, pilotes compilés, puis l image (blocage levé et reposé)"
verifie "systeme verifier && grep -qx etat=redemarrer \$t/sys/sortie" "nabz-systeme : après l installation, à redémarrer"
verifie "EN=6.18.65+rpt-rpi-v6 systeme verifier && grep -qx etat=a-jour \$t/sys/sortie" "nabz-systeme : redémarré sur le nouveau noyau, à jour"
lapin_sys 7.1.2+rpt-rpi-v6
verifie "systeme installer && ! grep -q 'apt-get install' \$S/appels && bloques && journal_sys | grep -q 'Rien à installer'" \
  "nabz-systeme installer : autre série, rien d installé"
mkdir -p "$S/var/lib/nabz" && printf 'version=6.18.62+rpt-rpi-v6\netat=reseau\n' > "$S/var/lib/nabz/nabz-systeme-echec"
verifie "systeme installer && [ ! -e \$S/var/lib/nabz/nabz-systeme-echec ]" \
  "nabz-systeme installer : l échec du lancement d avant oublié (la page lit celui du dernier)"
# Les pilotes ne compilent pas : en-têtes retirés (ceux d'avant gardés), rien d'autre n'a bougé.
lapin_sys 6.18.65+rpt-rpi-v6
touch "$S/pilotes-en-panne"
refuse "systeme installer" "nabz-systeme installer : pilotes en échec, code non nul"
verifie "[ ! -e \$S/dpkg/linux-headers-6.18.65+rpt-rpi-v6 ] && [ ! -e \$S/dpkg/linux-kbuild-6.18.65+rpt ] && [ -e \$S/dpkg/linux-kbuild-6.18.60+rpt ] && [ -e \$S/dpkg/linux-headers-6.18.60+rpt-rpi-v6 ] && [ ! -e \$S/lib/modules/6.18.65+rpt-rpi-v6 ] && [ -d \$S/lib/modules/6.18.60+rpt-rpi-v6 ]" \
  "nabz-systeme : pilotes en échec, les en-têtes installés retirés et leurs modules aussi, le reste gardé"
verifie "bloques && ! grep -q 'apt-get install linux-image-rpi' \$S/appels && ! grep -q unhold \$S/appels && grep -qx etat=pilotes \$S/var/lib/nabz/nabz-systeme-echec && grep -qx version=6.18.65+rpt-rpi-v6 \$S/var/lib/nabz/nabz-systeme-echec && journal_sys | grep -q '^\[4/6 retour\]' && journal_sys | tail -n 1 | grep -q '^Échec à l.étape 4'" \
  "nabz-systeme : pilotes en échec, l image jamais installée, blocage en place, échec noté (pilotes)"
lapin_sys 6.18.65+rpt-rpi-v6
touch "$S/reseau-coupe"
refuse "systeme installer" "nabz-systeme installer : téléchargement coupé, code non nul"
verifie "grep -qx etat=reseau \$S/var/lib/nabz/nabz-systeme-echec && [ ! -e \$S/dpkg/linux-headers-6.18.65+rpt-rpi-v6 ] && [ ! -e \$S/var/lib/nabz/systeme-en-cours ] && bloques" \
  "nabz-systeme : téléchargement coupé, rien d installé, échec noté (reseau)"
lapin_sys 6.18.65+rpt-rpi-v6
touch "$S/apt-occupe"
refuse "systeme installer" "nabz-systeme installer : apt occupé, code non nul"
verifie "grep -qx etat=occupe \$S/var/lib/nabz/nabz-systeme-echec && bloques" "nabz-systeme : apt occupé par un autre, échec noté (occupe)"
# Le verrou des mises à jour tenu (une mise à jour de nabz, une restauration, ou un deuxième
# clic) : code 75, rien d'écrit.
lapin_sys 6.18.65+rpt-rpi-v6
mkdir -p "$S/var/lib/nabz" && echo "précédent" > "$S/var/lib/nabz/nabz-systeme.log"
flock "$S/run/nabz-upgrade.lock" sleep 31 &
sleep 1
code=0
systeme installer || code=$?
pkill -f 'sleep 31' || true
wait
verifie "[ \$code = 75 ] && [ \"\$(journal_sys)\" = précédent ] && [ ! -e \$S/appels ]" \
  "nabz-systeme installer : verrou des mises à jour tenu (nabz-upgrade, deux clics), code 75, rien de fait"
# Coupures : à l'étape 3 (en-têtes), reprise au démarrage ; à l'étape 4 (pilotes), reprise au
# lancement suivant, qui reprend ensuite la mise à jour ; à l'étape 5 (l'image), reprise qui la
# finit ; reprise impossible (apt en panne).
lapin_sys 6.18.65+rpt-rpi-v6
touch "$S/couper-entetes"
refuse "systeme installer" "nabz-systeme : coupure pendant l installation des en-têtes"
rm "$S/couper-entetes"
verifie "[ -e \$S/var/lib/nabz/systeme-en-cours ] && systeme reprendre && [ ! -e \$S/var/lib/nabz/systeme-en-cours ] && [ ! -e \$S/dpkg/linux-headers-6.18.65+rpt-rpi-v6 ] && [ ! -e \$S/dpkg/linux-kbuild-6.18.65+rpt ] && grep -q 'dpkg --configure -a' \$S/appels && bloques && grep -qx etat=interrompue \$S/var/lib/nabz/nabz-systeme-echec" \
  "nabz-systeme reprendre : coupure à l étape 3 défaite au démarrage, échec noté (interrompue)"
lapin_sys 6.18.65+rpt-rpi-v6
touch "$S/couper-pilotes"
refuse "systeme installer" "nabz-systeme : coupure pendant la compilation des pilotes"
rm "$S/couper-pilotes" "$S/appels"
verifie "systeme installer && [ ! -e \$S/var/lib/nabz/systeme-en-cours ] && grep -q 'apt-get purge linux-headers-6.18.65+rpt-rpi-v6 linux-kbuild-6.18.65+rpt' \$S/appels && grep -q 'apt-get install linux-image-rpi-v6' \$S/appels && bloques && [ ! -e \$S/var/lib/nabz/nabz-systeme-echec ]" \
  "nabz-systeme : coupure à l étape 4, défaite au lancement suivant, qui fait ensuite la mise à jour"
lapin_sys 6.18.65+rpt-rpi-v6
touch "$S/couper-metas"
refuse "systeme installer" "nabz-systeme : coupure pendant l installation de l image"
rm "$S/couper-metas"
verifie "[ \"\$(sed -n 1p \$S/dpkg/linux-image-rpi-v6)\" = ii ] && systeme reprendre && bloques && [ ! -e \$S/var/lib/nabz/systeme-en-cours ] && [ -e \$S/dpkg/linux-headers-6.18.65+rpt-rpi-v6 ] && [ ! -e \$S/var/lib/nabz/nabz-systeme-echec ] && systeme verifier && grep -qx etat=redemarrer \$t/sys/sortie" \
  "nabz-systeme reprendre : coupure à l étape 5 (blocage levé), installation finie au démarrage, blocage reposé"
lapin_sys 6.18.65+rpt-rpi-v6
touch "$S/couper-metas"
refuse "systeme installer" "nabz-systeme : coupure à l étape 5, encore"
rm "$S/couper-metas"
touch "$S/apt-en-panne"
refuse "systeme reprendre" "nabz-systeme reprendre : apt en panne, code non nul"
verifie "[ -e \$S/var/lib/nabz/systeme-en-cours ] && bloques && grep -qx etat=en-attente \$S/var/lib/nabz/nabz-systeme-echec" \
  "nabz-systeme reprendre : pas finie, témoin gardé pour le démarrage suivant, blocage reposé, échec noté (en-attente)"
rm "$S/apt-en-panne"
verifie "systeme reprendre && [ ! -e \$S/var/lib/nabz/systeme-en-cours ] && [ ! -e \$S/var/lib/nabz/nabz-systeme-echec ]" \
  "nabz-systeme reprendre : relancée, finie"
# Un témoin piégé : rien n'est retiré hors du noyau, le témoin part, le blocage reste.
lapin_sys ""
mkdir -p "$S/var/lib/nabz" "$S/etc" && touch "$S/etc/garde"
printf 'noyau=../../etc\nphase=entetes\nmetas=linux-image-rpi-v6\n' > "$S/var/lib/nabz/systeme-en-cours"
: > "$S/var/lib/nabz/systeme-en-cours-avant"
verifie "systeme reprendre && [ -e \$S/etc/garde ] && [ ! -e \$S/var/lib/nabz/systeme-en-cours ] && ! grep -qs 'apt-get' \$S/appels && bloques" \
  "nabz-systeme reprendre : témoin piégé (« .. ») retiré sans rien toucher"
lapin_sys ""
verifie "systeme reprendre && [ ! -e \$S/appels ]" "nabz-systeme reprendre : sans témoin, rien"
refuse "systeme >/dev/null 2>&1" "nabz-systeme : sans commande, refus"
# ajouter : seulement les paquets de sa liste, seulement ceux qui manquent, après un dpkg
# --configure -a (une installation coupée) ; listes d'apt vides (l'image) : update puis second
# essai ; apt occupé ou pas d'Internet : échec. noter relance l'unité tant qu'il en manque.
lapin_sys ""
verifie "systeme ajouter && [ \"\$(tr '\n' '|' < \$S/appels)\" = 'dpkg --configure -a|apt-get install espeak-ng|' ] && [ \"\$(sed -n 1p \$S/dpkg/espeak-ng)\" = ii ] && grep -qx 'Ajout des paquets du système : espeak-ng' \$t/sys/sortie" \
  "nabz-systeme ajouter : dpkg réparé, puis espeak-ng installé"
rm "$S/appels"
verifie "systeme ajouter && [ ! -e \$S/appels ] && grep -qx 'paquets du système déjà installés : espeak-ng' \$t/sys/sortie" \
  "nabz-systeme ajouter : déjà installé, ni dpkg ni apt lancés"
lapin_sys ""
verifie "systeme manque && [ \"\$(cat \$t/sys/sortie)\" = espeak-ng ] && [ ! -e \$S/appels ]" \
  "nabz-systeme manque : espeak-ng manque, rien n est lancé"
verifie "systeme noter && grep -qxF \"systemd-run flock \$S/run/nabz-upgrade.lock nice -n 19 ionice -c 3 /opt/nabz/bin/nabz-systeme ajouter\" \$S/appels" \
  "nabz-systeme noter : espeak-ng manque encore, l unité nabz-paquets relancée"
printf 'ii\n\n' > "$S/dpkg/espeak-ng"
verifie "systeme manque && [ ! -s \$t/sys/sortie ]" "nabz-systeme manque : rien ne manque, rien d écrit"
rm "$S/appels"
verifie "systeme noter && ! grep -q systemd-run \$S/appels" "nabz-systeme noter : rien ne manque, pas d unité"
lapin_sys ""
touch "$S/introuvable"
verifie "systeme ajouter && [ \"\$(tr '\n' '|' < \$S/appels)\" = 'dpkg --configure -a|apt-get install espeak-ng|apt-get update |apt-get install espeak-ng|' ] && [ -e \$S/dpkg/espeak-ng ]" \
  "nabz-systeme ajouter : paquet absent des listes d apt (image), update puis second essai"
lapin_sys ""
touch "$S/apt-occupe"
refuse "systeme ajouter" "nabz-systeme ajouter : apt occupé, échec"
verifie "! grep -q update \$S/appels && [ ! -e \$S/dpkg/espeak-ng ]" "nabz-systeme ajouter : apt occupé, pas d update"
lapin_sys ""
touch "$S/introuvable" "$S/reseau-coupe"
refuse "systeme ajouter" "nabz-systeme ajouter : pas d Internet, échec"
# La même liste dans install.sh (lapin neuf) que dans nabz-systeme (lapins en service).
paquets_dans_install() {
  paquets_de_nabz=$(sed -n 's/^PAQUETS="\(.*\)"$/\1/p' "$P/nabz-systeme")
  liste_install=$(sed -n '/^apt-get install -y --no-install-recommends postgresql/,/entetes_des_noyaux)$/p' "$P/install.sh")
  [ -n "$paquets_de_nabz" ] || return 1
  for p in $paquets_de_nabz; do
    printf '%s\n' "$liste_install" | grep -qw -- "$p" || return 1
  done
}
verifie "paquets_dans_install" "install.sh installe aussi les paquets de nabz-systeme ajouter"

# nabz-netplan à blanc (NABZ_ESSAI_RACINE ; un faux vrai netplan, netplan.debian, qui note ses
# arguments et rend le code de RACINE/code) : « generate » sans aucun .yaml rend 0 sans le
# lancer ; avec un .yaml dans l'un des quatre dossiers (un lien cassé compte, un autre fichier
# non), avec --root-dir, une option avant la commande ou toute autre commande : le vrai, mêmes
# arguments, même code.
n=$t/netplan
R=$n/racine
rm -rf "${n:?}" && mkdir -p "$R/usr/sbin"
printf '#!/bin/sh\necho "vrai $*" >> "$NABZ_ESSAI_RACINE/appels"\nexit $(cat "$NABZ_ESSAI_RACINE/code" 2>/dev/null || echo 0)\n' \
  > "$R/usr/sbin/netplan.debian"
chmod 755 "$R/usr/sbin/netplan.debian"
np() { : > "$R/appels"; NABZ_ESSAI_RACINE=$R sh "$P/nabz-netplan" "$@"; }
verifie "np generate && [ ! -s \$R/appels ]" "nabz-netplan : generate sans aucun .yaml, 0 sans le vrai"
mkdir -p "$R/etc/netplan" && touch "$R/etc/netplan/LISEZMOI" "$R/etc/netplan/50.yml"
verifie "np generate && [ ! -s \$R/appels ]" "nabz-netplan : un fichier qui n est pas un .yaml ne compte pas"
for dossier in etc/netplan run/netplan lib/netplan usr/lib/netplan; do
  mkdir -p "$R/$dossier" && touch "$R/$dossier/50-essai.yaml"
  verifie "np generate && grep -qx 'vrai generate' \$R/appels" "nabz-netplan : un .yaml dans /$dossier, le vrai"
  rm "${R:?}/${dossier:?}/50-essai.yaml"
done
ln -s absent "$R/etc/netplan/90-casse.yaml"
verifie "np generate && grep -qx 'vrai generate' \$R/appels" "nabz-netplan : un .yaml en lien cassé, le vrai"
rm "${R:?}/etc/netplan/90-casse.yaml"
verifie "np generate --root-dir /ailleurs && grep -qx 'vrai generate --root-dir /ailleurs' \$R/appels && np generate --root-dir=/ailleurs && grep -qx 'vrai generate --root-dir=/ailleurs' \$R/appels" \
  "nabz-netplan : generate --root-dir (deux écritures), le vrai, mêmes arguments"
verifie "np get ethernets && grep -qx 'vrai get ethernets' \$R/appels && np --debug generate && grep -qx 'vrai --debug generate' \$R/appels && np && grep -qx 'vrai ' \$R/appels" \
  "nabz-netplan : autre commande, option avant generate, sans argument : le vrai"
echo 3 > "$R/code"
code=0
np apply || code=$?
verifie "[ $code = 3 ]" "nabz-netplan : le code du vrai rendu"
rm "${R:?}/code"

# La pose par installer-paquet.sh (netplan_rapide), avec le vrai dpkg et le vrai dpkg-divert
# sous RACINE (--root), et un faux paquet netplan.io (version 1 puis 2) : détournement et
# netplan de nabz posés ; relancé, rien ne change ; netplan.io mis à jour : le vrai va dans
# netplan.debian, le nôtre reste ; l'essai fait à la main sur un lapin (même détournement,
# script d'essai) repris ; coupures (vrai renommé sans détournement noté, nôtre pas encore
# renommé) finies ; retrait à la main (deux commandes de l'en-tête) ; netplan.io désinstallé :
# tout retiré, et un retrait coupé fini ; jamais touchés : détournement d'un autre, netplan qui
# n'est pas le nôtre, vrai sans détournement ; sans netplan, rien ; dpkg-divert refusé :
# signalé, installation faite.
rm -rf "${n:?}" && mkdir -p "$n/deb"
tar -C "$n/deb" -xzf "$t/forge.ref/nabz-0.2.0-armv6.tar.gz"
verifie "cmp -s $n/deb/nabz-0.2.0/share/nabz-netplan $P/nabz-netplan" "nabz-netplan dans l archive (share)"
netplan_io() { # VERSION : le faux paquet netplan.io, dans $n/netplan.io-VERSION.deb
  rm -rf "${n:?}/paquet-np" && mkdir -p "$n/paquet-np/DEBIAN" "$n/paquet-np/usr/sbin"
  printf 'Package: netplan.io\nVersion: %s\nArchitecture: all\nMaintainer: essai <essai@exemple.invalid>\nDescription: essai\n' "$1" \
    > "$n/paquet-np/DEBIAN/control"
  printf '#!/bin/sh\necho "vrai %s $*" >> "$NABZ_ESSAI_RACINE/appels"\n' "$1" > "$n/paquet-np/usr/sbin/netplan"
  chmod 755 "$n/paquet-np/usr/sbin/netplan"
  dpkg-deb -b "$n/paquet-np" "$n/netplan.io-$1.deb" > /dev/null
}
netplan_io 1
netplan_io 2
dpkg_r() { dpkg --root="$R" "$@" > "$n/dpkg.log" 2>&1; }
lapin_np() { # un système avec netplan.io 1 installé
  rm -rf "${R:?}" && mkdir -p "$R/var/lib/dpkg/info" "$R/var/lib/dpkg/updates"
  touch "$R/var/lib/dpkg/status"
  dpkg_r -i "$n/netplan.io-1.deb"
}
installer_np() {
  env RACINE="$R" SYSTEMCTL="$t/outils/systemctl" VISUDO="$t/outils/visudo" DF="$t/outils/df" \
    SYSTEMD_RUN="$t/outils/systemd-run" "$n/deb/nabz-0.2.0/installer-paquet.sh" "$n/deb/nabz-0.2.0" > "$n/sortie" 2>&1
}
qui() { dpkg-divert --root "$R" --listpackage /usr/sbin/netplan; }
netplan_nabz() { cmp -s "$R/usr/sbin/netplan" "$P/nabz-netplan" && [ "$(stat -c %a "$R/usr/sbin/netplan")" = 755 ]; }
vrai_est() { grep -q "vrai $1" "$R/usr/sbin/netplan.debian"; }
pas_de_reste() { [ ! -e "$R/usr/sbin/netplan.nouveau" ]; }
lapin_np
verifie "installer_np && [ \"\$(qui)\" = LOCAL ] && [ \"\$(dpkg-divert --root $R --truename /usr/sbin/netplan)\" = /usr/sbin/netplan.debian ] && netplan_nabz && vrai_est 1 && pas_de_reste && grep -q 'détourné vers /usr/sbin/netplan.debian' $n/sortie" \
  "netplan : détourné vers netplan.debian, celui de nabz posé (755)"
verifie "NABZ_ESSAI_RACINE=$R sh $R/usr/sbin/netplan get && grep -qx 'vrai 1 get' $R/appels" \
  "netplan : celui de nabz passe une autre commande au vrai détourné"
cp "$R/var/lib/dpkg/diversions" "$n/diversions-avant"
verifie "installer_np && ! grep -q '^netplan' $n/sortie && cmp -s $R/var/lib/dpkg/diversions $n/diversions-avant && netplan_nabz && vrai_est 1" \
  "netplan : posé deux fois, rien ne change"
verifie "dpkg_r -i $n/netplan.io-2.deb && vrai_est 2 && netplan_nabz && [ \"\$(qui)\" = LOCAL ]" \
  "netplan : netplan.io mis à jour, le vrai dans netplan.debian, celui de nabz gardé"
verifie "installer_np && netplan_nabz && vrai_est 2 && ! grep -q '^netplan' $n/sortie" \
  "netplan : réinstallé après la mise à jour de netplan.io, rien ne change"
# L'essai fait à la main sur un lapin : même détournement, script d'essai à la place.
lapin_np
dpkg-divert --root "$R" --local --rename --divert /usr/sbin/netplan.debian --add /usr/sbin/netplan > /dev/null
printf '#!/bin/sh\n# nabz : remplace /usr/sbin/netplan (dpkg-divert ; le vrai : /usr/sbin/netplan.debian).\nexec /usr/sbin/netplan.debian "$@"\n' \
  > "$R/usr/sbin/netplan"
cp "$R/var/lib/dpkg/diversions" "$n/diversions-avant"
verifie "installer_np && netplan_nabz && vrai_est 1 && cmp -s $R/var/lib/dpkg/diversions $n/diversions-avant && grep -q 'détournement déjà là' $n/sortie && pas_de_reste" \
  "netplan : l essai fait à la main repris sans erreur (script remplacé, détournement gardé)"
# Coupures : dans dpkg-divert (vrai renommé, détournement pas noté), puis avant le renommage du
# nôtre (détournement noté, rien à la place du vrai, le nôtre encore à côté).
lapin_np
mv "$R/usr/sbin/netplan" "$R/usr/sbin/netplan.debian"
verifie "installer_np && [ \"\$(qui)\" = LOCAL ] && netplan_nabz && vrai_est 1 && pas_de_reste" \
  "netplan : coupure dans dpkg-divert (vrai renommé, rien de noté), finie par l installation suivante"
lapin_np
dpkg-divert --root "$R" --local --rename --divert /usr/sbin/netplan.debian --add /usr/sbin/netplan > /dev/null
cp "$P/nabz-netplan" "$R/usr/sbin/netplan.nouveau"
verifie "installer_np && [ \"\$(qui)\" = LOCAL ] && netplan_nabz && vrai_est 1 && pas_de_reste" \
  "netplan : coupure avant le renommage du nôtre, finie par l installation suivante"
# Le retrait à la main (en-tête de nabz-netplan) : le vrai revient, plus de détournement.
installer_np
verifie "rm $R/usr/sbin/netplan && dpkg-divert --root $R --rename --remove /usr/sbin/netplan > /dev/null && [ -z \"\$(qui)\" ] && grep -q 'vrai 1' $R/usr/sbin/netplan && [ ! -e $R/usr/sbin/netplan.debian ] && dpkg_r -V netplan.io" \
  "netplan : retrait à la main, le vrai à sa place (dpkg -V sans écart)"
# netplan.io désinstallé (dpkg retire le vrai, détourné) : détournement puis nôtre retirés.
installer_np
verifie "dpkg_r -r netplan.io && [ ! -e $R/usr/sbin/netplan.debian ] && installer_np && [ -z \"\$(qui)\" ] && [ ! -e $R/usr/sbin/netplan ] && grep -q 'netplan.io désinstallé' $n/sortie" \
  "netplan : netplan.io désinstallé, détournement et netplan de nabz retirés"
verifie "installer_np && [ -z \"\$(qui)\" ] && [ ! -e $R/usr/sbin/netplan ] && ! grep -q '^netplan' $n/sortie" \
  "netplan : sans netplan, rien"
cp "$P/nabz-netplan" "$R/usr/sbin/netplan"
verifie "installer_np && [ -z \"\$(qui)\" ] && [ ! -e $R/usr/sbin/netplan ] && grep -q 'sans détournement, retiré' $n/sortie" \
  "netplan : retrait coupé (le nôtre sans détournement ni vrai), retiré, jamais détourné"
# Jamais touchés : un détournement d'un autre, un netplan qui n'est pas le nôtre, un vrai sans
# détournement à côté d'un netplan.
lapin_np
dpkg-divert --root "$R" --local --rename --divert /usr/sbin/netplan.autre --add /usr/sbin/netplan > /dev/null
verifie "installer_np && [ \"\$(dpkg-divert --root $R --truename /usr/sbin/netplan)\" = /usr/sbin/netplan.autre ] && [ ! -e $R/usr/sbin/netplan ] && grep -q 'par un autre que nabz' $n/sortie" \
  "netplan : détourné par un autre, laissé tel quel"
lapin_np
dpkg-divert --root "$R" --local --rename --divert /usr/sbin/netplan.debian --add /usr/sbin/netplan > /dev/null
echo "réglage de l'administrateur" > "$R/usr/sbin/netplan"
verifie "installer_np && grep -qx \"réglage de l'administrateur\" $R/usr/sbin/netplan && [ \"\$(qui)\" = LOCAL ] && grep -q 'pas celui de nabz' $n/sortie" \
  "netplan : à la place du vrai détourné, un netplan qui n est pas le nôtre, laissé tel quel"
lapin_np
echo autre > "$R/usr/sbin/netplan.debian"
verifie "installer_np && [ -z \"\$(qui)\" ] && grep -q 'vrai 1' $R/usr/sbin/netplan && grep -qx autre $R/usr/sbin/netplan.debian && grep -q 'sans détournement, rien' $n/sortie" \
  "netplan : netplan.debian sans détournement à côté du vrai, rien n est touché"
# dpkg-divert refusé (base dpkg prise…) : signalé, l'installation va au bout.
lapin_np
mkdir -p "$n/panne" && printf '#!/bin/sh\nexit 2\n' > "$n/panne/dpkg-divert" && chmod 755 "$n/panne/dpkg-divert"
verifie "(PATH=$n/panne:\$PATH; installer_np) && grep -q 'dpkg-divert refusé' $n/sortie && [ -z \"\$(qui)\" ] && grep -q 'vrai 1' $R/usr/sbin/netplan && [ -f $R/opt/nabz/VERSION ]" \
  "netplan : dpkg-divert refusé, signalé, installation faite, netplan intact"

# entetes_des_noyaux d'install.sh, avec un faux dpkg-query : Raspbian 11 (raspberrypi-kernel,
# bloqué ou non), Trixie (paquets linux-image-* installés ou bloqués ; « rc » : retiré, ignoré).
rm -rf "$t/ent" && mkdir -p "$t/ent"
cat > "$t/ent/dpkg-query" <<'FIN'
#!/bin/sh
case "$*" in
  *raspberrypi-kernel*) cat "$ENT/rpk" 2>/dev/null ;;
  *) cat "$ENT/liste" 2>/dev/null ;;
esac
FIN
chmod 755 "$t/ent/dpkg-query"
eval "$(sed -n '/^entetes_des_noyaux()/,/^}/p' "$P/install.sh")"
entetes() { ENT=$t/ent PATH=$t/ent:$PATH entetes_des_noyaux | tr '\n' ' '; }
echo "hold ok installed" > "$t/ent/rpk"
verifie "[ \"\$(entetes)\" = 'raspberrypi-kernel-headers ' ]" "entetes_des_noyaux : Raspbian 11, noyau bloqué (hold)"
rm "$t/ent/rpk"
printf 'ii linux-image-6.18.60+rpt-rpi-v6\nhi linux-image-rpi-v6\nrc linux-image-6.12.1+rpt-rpi-v6\n' > "$t/ent/liste"
verifie "[ \"\$(entetes)\" = 'linux-headers-6.18.60+rpt-rpi-v6 linux-headers-rpi-v6 ' ]" \
  "entetes_des_noyaux : Trixie, noyaux installés et bloqués, pas ceux retirés (rc)"
rm "$t/ent/liste"
verifie "[ \"\$(entetes)\" = 'raspberrypi-kernel-headers ' ]" "entetes_des_noyaux : rien de connu, Raspbian par défaut"

# premier-demarrage.sh (image) à blanc : faux chown, dropbearkey, make-ssl-cert et nabz-wifi
# (NABZ_ESSAI_PATH ; le vrai « nabz-wifi hostname » est essayé dans nabz-wifi/src/config.rs).
pd=/depot/nabz-rs/image/premier-demarrage.sh
rm -rf "$t/pd" && mkdir -p "$t/pd/outils"
R=$t/pd/racine
printf '#!/bin/sh\necho "chown $*" >> "$NABZ_ESSAI_RACINE/appels"\n' > "$t/pd/outils/chown"
# Comme le vrai : refuse d'écraser une clé.
printf '#!/bin/sh\n[ ! -e "$4" ] || exit 1\necho "cle $2 $$" > "$4"\n' > "$t/pd/outils/dropbearkey"
cat > "$t/pd/outils/make-ssl-cert" <<'FIN'
#!/bin/sh
echo "make-ssl-cert $*" >> "$NABZ_ESSAI_RACINE/appels"
[ ! -e "$NABZ_ESSAI_RACINE/make-ssl-cert-en-panne" ] || exit 1
mkdir -p "$NABZ_ESSAI_RACINE/etc/ssl/private" "$NABZ_ESSAI_RACINE/etc/ssl/certs"
echo cle > "$NABZ_ESSAI_RACINE/etc/ssl/private/ssl-cert-snakeoil.key"
echo certificat > "$NABZ_ESSAI_RACINE/etc/ssl/certs/ssl-cert-snakeoil.pem"
FIN
# Comme le vrai « nabz-wifi hostname » : l'identifiant de wifi.json, sinon 4321, écrit.
cat > "$t/pd/outils/nabz-wifi" <<'FIN'
#!/bin/sh
[ "$1" = hostname ] || exit 2
f=$NABZ_ESSAI_RACINE/var/lib/nabz/wifi.json
id=$(sed -n 's/.*"id": "\([0-9A-Za-z]*\)".*/\1/p' "$f" 2>/dev/null)
if [ -z "$id" ]; then
  id=4321
  mkdir -p "$(dirname "$f")"
  echo '{"id": "4321"}' > "$f"
fi
echo "nabaztag-$(echo "$id" | cut -c1-3)"
FIN
cp "$P/nabz-cle-secrete" "$t/pd/outils/"
chmod 755 "$t/pd/outils"/*
lapin_pd() { # NOM dans dietpi.txt ; DietPi pas démarré
  rm -rf "$R"
  mkdir -p "$R/boot/firmware" "$R/boot/dietpi" "$R/etc"
  echo -1 > "$R/boot/dietpi/.install_stage"
  printf 'AUTO_SETUP_AUTOMATED=1\nAUTO_SETUP_NET_HOSTNAME=%s\nCONFIG_SERIAL_CONSOLE_ENABLE=0\n' "$1" \
    > "$R/boot/dietpi.txt"
  echo DietPi > "$R/etc/hostname"
  printf '127.0.0.1 localhost\n127.0.1.1 DietPi\n' > "$R/etc/hosts"
}
premier() {
  NABZ_ESSAI_RACINE=$R NABZ_ESSAI_PATH=$t/pd/outils sh "$pd" > "$t/pd/sortie" 2>&1
}
nom() { sed -n 's/^AUTO_SETUP_NET_HOSTNAME=//p' "$R/boot/dietpi.txt" | tr -d '\r'; }
id_wifi() { sed -n 's/.*"id": "\([0-9]*\)".*/\1/p' "$R/var/lib/nabz/wifi.json"; }
cles() { cat "$R/etc/pynab/secret_key" "$R"/etc/dropbear/* "$R"/etc/ssl/private/* "$R"/etc/ssl/certs/*; }
marque() { [ -s "$R/var/lib/nabz/premier-demarrage" ]; }
# Le nom : nabaztag-<nnn>, donné par nabz-wifi hostname.
lapin_pd nabaztag
verifie "premier && [ \"\$(id_wifi)\" = 4321 ] && [ \"\$(nom)\" = nabaztag-432 ] && marque" \
  "premier démarrage : nom de nabz-wifi hostname dans dietpi.txt"
verifie "[ \"\$(cat \$R/etc/hostname)\" = \"\$(nom)\" ] && grep -qx \"127.0.1.1 \$(nom)\" \$R/etc/hosts && grep -qx '127.0.0.1 localhost' \$R/etc/hosts" \
  "premier démarrage : nom donné au système avant Avahi (hostname, hosts)"
# Un identifiant déjà là (comitup, nabz-wifi) : gardé, même nom que le point d'accès.
lapin_pd nabaztag
mkdir -p "$R/var/lib/nabz" && echo '{"id": "6646"}' > "$R/var/lib/nabz/wifi.json"
verifie "premier && [ \"\$(nom)\" = nabaztag-664 ] && [ \"\$(id_wifi)\" = 6646 ]" \
  "premier démarrage : identifiant gardé, nabaztag-664"
# Un nom choisi avant le premier démarrage : laissé ; en CRLF : reconnu.
lapin_pd mon-lapin
verifie "premier && [ \"\$(nom)\" = mon-lapin ] && grep -qx DietPi \$R/etc/hostname" "premier démarrage : nom choisi laissé"
lapin_pd nabaztag
sed -i 's/$/\r/' "$R/boot/dietpi.txt"
verifie "premier && nom | grep -Eqx 'nabaztag-[0-9]{3}'" "premier démarrage : dietpi.txt en CRLF, nom posé"
# DietPi déjà démarré : dietpi.txt pas touché.
lapin_pd nabaztag
echo 2 > "$R/boot/dietpi/.install_stage"
verifie "premier && [ \"\$(nom)\" = nabaztag ]" "premier démarrage : DietPi démarré, nom pas touché"
# Coupé après dietpi.txt, avant le nom du système (ancienne version de l'ordre) : la relance
# reconnaît son nom dans dietpi.txt et donne le nom au système.
lapin_pd nabaztag-664
mkdir -p "$R/var/lib/nabz" && echo '{"id": "6646"}' > "$R/var/lib/nabz/wifi.json"
verifie "premier && [ \"\$(nom)\" = nabaztag-664 ] && grep -qx nabaztag-664 \$R/etc/hostname && grep -qx '127.0.1.1 nabaztag-664' \$R/etc/hosts" \
  "premier démarrage interrompu après dietpi.txt : nom donné au système à la relance"
# Clés : tout généré, marque posée ; un second passage ne refait rien ; interrompu (certificat
# sans sa clé ou l'inverse, clé de l'interface vide), il finit le travail ; un échec ne pose
# pas la marque.
lapin_pd nabaztag
verifie "premier && [ -s \$R/etc/pynab/secret_key ] && [ \$(ls \$R/etc/dropbear | wc -l) = 3 ] && [ -s \$R/etc/ssl/certs/ssl-cert-snakeoil.pem ] && [ -s \$R/var/lib/nabz/premier-demarrage ] && grep -qx 'chown root:nabweb .*secret_key.nouveau' \$R/appels" \
  "premier démarrage : clé de l interface (nabz-cle-secrete), clés SSH, certificat, marque"
cles > "$t/pd/avant"
verifie "premier && cles | cmp -s - \$t/pd/avant && [ \$(grep -c make-ssl-cert \$R/appels) = 1 ]" \
  "premier démarrage : second passage, rien de refait"
rm "$R/etc/ssl/certs/ssl-cert-snakeoil.pem" "$R/var/lib/nabz/premier-demarrage"
: > "$R/etc/pynab/secret_key"
: > "$R/etc/dropbear/dropbear_rsa_host_key"
verifie "premier && grep -qx 'make-ssl-cert generate-default-snakeoil --force-overwrite' \$R/appels && [ -s \$R/etc/ssl/certs/ssl-cert-snakeoil.pem ] && [ -s \$R/etc/pynab/secret_key ] && [ -s \$R/etc/dropbear/dropbear_rsa_host_key ] && [ -s \$R/var/lib/nabz/premier-demarrage ]" \
  "premier démarrage interrompu (certificat sans clé, clé de l interface et clé SSH vides) : fini"
rm "$R/etc/ssl/private/ssl-cert-snakeoil.key" "$R/var/lib/nabz/premier-demarrage"
touch "$R/make-ssl-cert-en-panne"
refuse "premier" "premier démarrage : make-ssl-cert en panne, code non nul"
verifie "[ ! -e \$R/var/lib/nabz/premier-demarrage ]" "premier démarrage : en panne, pas de marque"

# nabweb-ssh à blanc (faux chown, chpasswd) : comptes root, dietpi et pi ; clés listées sans
# doublon ; ajout et retrait pour chaque compte ; .ssh ou authorized_keys en lien symbolique
# refusé (jamais d'écriture ailleurs) et pas lu.
rm -rf "$t/ssh" && mkdir -p "$t/ssh/outils"
R=$t/ssh/racine
printf '#!/bin/sh\necho "chown $*" >> "$NABZ_ESSAI_RACINE/appels"\n' > "$t/ssh/outils/chown"
printf '#!/bin/sh\ncat >> "$NABZ_ESSAI_RACINE/chpasswd"\n' > "$t/ssh/outils/chpasswd"
chmod 755 "$t/ssh/outils"/*
lapin_ssh() {
  rm -rf "$R"
  mkdir -p "$R/etc" "$R/root" "$R/home/dietpi" "$R/home/pi" "$R/ailleurs"
  printf 'root:x:0:0::/root:/bin/sh\ndietpi:x:1000:1000::/home/dietpi:/bin/sh\npi:x:1001:1001::/home/pi:/bin/sh\n' > "$R/etc/passwd"
}
ssh_outil() { NABZ_ESSAI_RACINE=$R NABZ_ESSAI_PATH=$t/ssh/outils sh /depot/nabz-rs/nabweb-rs/nabweb-ssh "$@"; }
cle_a="ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIA camille@portable"
lapin_ssh
verifie "echo 'Carottes du jardin' | ssh_outil mot-de-passe >/dev/null && [ \"\$(cat \$R/chpasswd | tr '\n' ' ')\" = 'root:Carottes du jardin dietpi:Carottes du jardin pi:Carottes du jardin ' ]" \
  "nabweb-ssh mot-de-passe : root, dietpi et pi"
verifie "echo '$cle_a' | ssh_outil ajouter-cle >/dev/null && echo '$cle_a' | ssh_outil ajouter-cle >/dev/null && [ \"\$(cat \$R/root/.ssh/authorized_keys \$R/home/dietpi/.ssh/authorized_keys \$R/home/pi/.ssh/authorized_keys | uniq -c | tr -s ' ')\" = ' 3 $cle_a' ]" \
  "nabweb-ssh ajouter-cle : pour chaque compte, une seule fois"
echo 'command="x" ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIB' >> "$R/root/.ssh/authorized_keys"
echo '# un commentaire' >> "$R/home/pi/.ssh/authorized_keys"
verifie "[ \"\$(ssh_outil cles | wc -l)\" = 2 ] && ssh_outil cles | grep -qx '$cle_a' && ssh_outil cles | grep -q '^command='" \
  "nabweb-ssh cles : les lignes de tous les comptes, sans doublon ni commentaire"
verifie "echo AAAAC3NzaC1lZDI1NTE5AAAAIA | ssh_outil retirer-cle >/dev/null && ! grep -rq camille \$R/root/.ssh \$R/home && grep -q '^command=' \$R/root/.ssh/authorized_keys && [ -z \"\$(find \$R -name 'authorized_keys.*')\" ]" \
  "nabweb-ssh retirer-cle : retirée partout, les autres lignes gardées, pas de fichier temporaire laissé"
lapin_ssh
: > "$R/ailleurs/cible"
ln -s ../../ailleurs "$R/home/dietpi/.ssh"
refuse "echo '$cle_a' | ssh_outil ajouter-cle 2>/dev/null" "nabweb-ssh ajouter-cle : .ssh en lien symbolique refusé"
verifie "[ ! -s \$R/ailleurs/cible ] && [ ! -e \$R/ailleurs/authorized_keys ]" \
  "nabweb-ssh : rien écrit au bout du lien"
lapin_ssh
mkdir -p "$R/home/pi/.ssh"
echo "$cle_a" > "$R/ailleurs/cles"
ln -s ../../../ailleurs/cles "$R/home/pi/.ssh/authorized_keys"
refuse "echo AAAAC3NzaC1lZDI1NTE5AAAAIA | ssh_outil retirer-cle 2>/dev/null" \
  "nabweb-ssh retirer-cle : authorized_keys en lien symbolique refusé"
verifie "grep -q camille \$R/ailleurs/cles && [ -z \"\$(ssh_outil cles)\" ]" \
  "nabweb-ssh : fichier au bout du lien intact, et pas lu par cles"

# export-public.sh : un faux dépôt ; un .chor binaire avec une adresse privée fait échouer.
d=$t/exporte
mkdir -p "$d/outils" "$d/nabz-rs/paquet" "$d/donnees/nabd/choreographies"
cp /depot/outils/export-public.sh "$d/outils/"
echo "name: Release" > "$d/nabz-rs/paquet/github-release.yml"
echo "name: Pilotes" > "$d/nabz-rs/paquet/github-pilotes-noyaux.yml"
echo "name: Site" > "$d/nabz-rs/paquet/github-site.yml"
echo "version 10.2.3" > "$d/README.md"
printf '\001\002\377\000chorégraphie propre\000' > "$d/donnees/nabd/choreographies/a.chor"
deposer() { git -C "$d" add -A && git -C "$d" -c user.name=essai -c user.email=essai@exemple.invalid commit -q -m essai; }
git -C "$d" init -q
deposer
verifie "sh $d/outils/export-public.sh $t/public1 >/dev/null 2>&1" "export : arbre propre accepté"
# Le modèle des commandes vocales ne part jamais sans sa licence.
mkdir -p "$d/nabz-rs/kws/modele"
printf 'modele' > "$d/nabz-rs/kws/modele/kws-v1.onnx"
deposer
refuse "sh $d/outils/export-public.sh $t/public-m1 >/dev/null 2>sortie" "export : modèle sans sa licence refusé"
verifie "grep -q \"licence du modèle absente\" sortie" "export : la licence absente est nommée"
echo "Licence du modèle" > "$d/nabz-rs/kws/modele/LICENCE-MODELE.md"
deposer
verifie "sh $d/outils/export-public.sh $t/public-m2 >/dev/null 2>&1" "export : modèle avec sa licence accepté"
# L'adresse est écrite en morceaux : ce script-ci est exporté et ne doit pas la contenir.
printf '\001\002\377 adresse 10.%s.30.40 \000' 20 > "$d/donnees/nabd/choreographies/b.chor"
deposer
refuse "sh $d/outils/export-public.sh $t/public2 >/dev/null 2>sortie" "export : .chor binaire avec motif refusé"
verifie "grep -q \"b.chor\" sortie && grep -q \"fichiers binaires\" sortie" "export : le .chor est nommé"
git -C "$d" rm -q donnees/nabd/choreographies/b.chor
touch "$d/donnees/nabd/machine-10.$((19 + 1)).30.40"
deposer
refuse "sh $d/outils/export-public.sh $t/public3 >/dev/null 2>sortie" "export : nom de fichier avec motif refusé"
git -C "$d" rm -q "donnees/nabd/machine-10.$((19 + 1)).30.40"
# Un jeton de bot Telegram, même inventé, refusé dans le texte ; la table de Huffman d'une
# image JPEG, qui lui ressemble, acceptée. Écrits en morceaux, comme l'adresse.
printf '\377\330\377\333 %s:%s \000' 456789 CDEFGHIJSTUVWXYZcdefghijstuvwxyz > "$d/donnees/image.jpg"
deposer
verifie "sh $d/outils/export-public.sh $t/public4 >/dev/null 2>&1" "export : table d'une image JPEG acceptée"
printf 'jeton = "%s:%s"\n' 42424 FAKEtoken_-FAKEtoken_-FAKEtoken_- > "$d/exemple.md"
deposer
refuse "sh $d/outils/export-public.sh $t/public5 >/dev/null 2>sortie" "export : jeton Telegram refusé"
verifie "grep -q \"exemple.md\" sortie" "export : le fichier du jeton est nommé"

# L'aide à distance (nabz-aide-distance) : un mot de sa liste fermée, rien d'autre ; la demande
# toujours effacée, sortie d'abord du dossier de nabz (/run/nabz) vers /run, à root.
aide=$t/aide
demande=$aide/run/nabz/aide-distance
lue=$aide/run/nabz-aide-distance.lue
mkdir -p "${demande%/*}"
aide_distance() { RACINE=$aide SYSTEMCTL=echo ATTENTE=0 timeout 5 sh "$P/nabz-aide-distance" > "$aide/appel" 2>&1; }
echo upgrade > "$demande"
verifie "aide_distance && grep -qx 'start --no-block nabweb-upgrade.service' $aide/appel && [ ! -e $demande ] && [ ! -e $lue ]" \
  "aide à distance : la mise à jour de la page Système, la demande effacée"
echo nabd-rs > "$demande"
verifie "aide_distance && grep -qx 'try-restart --no-block nabd-rs.service' $aide/appel" \
  "aide à distance : un service relancé (try-restart)"
for mot in 'nabz; reboot' '../etc' 'NABZ' 'upgrade upgrade' ''; do
  printf '%s\n' "$mot" > "$demande"
  verifie "aide_distance && ! grep -q -e start -e restart $aide/appel && [ ! -e $demande ]" \
    "aide à distance : « $mot » ignoré, effacé"
done
printf 'nabz\nupgrade\n' > "$demande"
verifie "aide_distance && grep -qx 'try-restart --no-block nabz.service' $aide/appel && ! grep -q upgrade $aide/appel" \
  "aide à distance : deux lignes, la première seule"
printf 'nabz\r\n' > "$demande"
verifie "aide_distance && ! grep -q restart $aide/appel" "aide à distance : fin de ligne CRLF, rien lancé"
echo nabz > "$aide/cible" && ln -s "$aide/cible" "$demande"
verifie "aide_distance && ! grep -q restart $aide/appel && [ ! -e $demande ] && [ ! -e $lue ] && [ ! -L $lue ] && grep -qx nabz $aide/cible" \
  "aide à distance : un lien sorti du dossier de nabz et effacé, sa cible ni lue ni touchée"
mkfifo "$demande"
verifie "aide_distance && ! grep -q restart $aide/appel && [ ! -e $demande ] && [ ! -e $lue ]" \
  "aide à distance : une FIFO ne bloque pas, effacée"
mkdir "$demande" && echo nabz > "$demande/dedans"
verifie "aide_distance && ! grep -q restart $aide/appel && [ ! -e $demande ] && [ ! -e $lue ]" \
  "aide à distance : un dossier effacé (l'aide à distance ne reste pas bloquée)"
echo nabz > "$demande" && touch -d '-10 minutes' "$demande"
verifie "aide_distance && ! grep -q restart $aide/appel && [ ! -e $demande ]" \
  "aide à distance : une demande de plus de deux minutes ignorée"
verifie "aide_distance && [ ! -s $aide/appel ]" "aide à distance : rien à faire sans demande"

# Les dernières erreurs (journal, 1.19) : journalctl aux mots figés, la réponse à root lisible
# par le groupe de nabz, « ok » puis 32 Kio au plus (les plus récentes), ou « échec » ; jamais
# rien de relancé. Le faux journalctl donne l'ordre des dates, ou l'inverse avec --reverse.
reponse=$aide/run/nabz-aide-distance.journal
faux_journalctl=$aide/journalctl
cat > "$faux_journalctl" <<'FIN'
#!/bin/sh
printf '%s\n' "$@" > "${0%/*}/arguments"
case ${FAUX_JOURNAL:-} in
  rien) exit 1 ;;
  panne) echo "Compiled without pattern matching support" >&2; exit 1 ;;
  long) head -c 100000 /dev/zero | tr '\0' x; echo ;;
  ordre)
    for quand in ancienne récente; do
      printf '{"MESSAGE":"%s %s"}\n' "$quand" "$(head -c 40000 /dev/zero | tr '\0' x)"
    done > "${0%/*}/lignes"
    case " $* " in
      *" --reverse "*) tac "${0%/*}/lignes" ;;
      *) cat "${0%/*}/lignes" ;;
    esac
    ;;
  *) echo '{"MESSAGE":" WARN nabz: relais perdu"}' ;;
esac
FIN
chmod +x "$faux_journalctl"
aide_journal() {
  echo journal > "$demande"
  FAUX_JOURNAL=$1 RACINE=$aide SYSTEMCTL=echo JOURNALCTL=$faux_journalctl GROUPE=${2:-$(id -gn)} \
    ATTENTE=0 timeout 5 sh "$P/nabz-aide-distance" > "$aide/appel" 2>&1
}
printf 'ok\nancienne réponse\n' > "$reponse"
verifie "aide_journal '' && [ \"\$(cat $reponse)\" = \"\$(printf 'ok\\n{\"MESSAGE\":\" WARN nabz: relais perdu\"}')\" ] && [ \"\$(stat -c %a $reponse)\" = 640 ] && [ ! -e $demande ] && ! grep -q -e start -e restart $aide/appel && [ -z \"\$(ls $aide/run | grep -v -x -e nabz -e nabz-aide-distance.journal)\" ]" \
  "aide à distance : les dernières erreurs écrites pour nabz (0640), l'ancienne réponse remplacée"
verifie "grep -qx -- '--since=-24h' $aide/arguments && grep -qx -- '--output-fields=MESSAGE,PRIORITY,UNIT,_SYSTEMD_UNIT' $aide/arguments && grep -qx -- '--lines=20' $aide/arguments && grep -q -- '^--grep=' $aide/arguments && grep -qx nabz.service $aide/arguments && grep -qx nabz-wifi.service $aide/arguments && ! grep -q journal $aide/arguments" \
  "aide à distance : journalctl aux mots figés (24 heures, 20 lignes, les services de nabz)"
verifie "aide_journal rien && [ \"\$(cat $reponse)\" = ok ]" \
  "aide à distance : journalctl sans correspondance, « ok » sans ligne"
verifie "aide_journal panne && [ \"\$(cat $reponse)\" = échec ] && grep -q 'without pattern' $aide/appel" \
  "aide à distance : journalctl en panne, « échec » et son message au journal du script"
verifie "aide_journal long && [ \"\$(wc -c < $reponse)\" -eq \$((3 + 32768)) ]" \
  "aide à distance : la réponse bornée à 32 Kio"
verifie "aide_journal ordre && grep -q récente $reponse && ! grep -q ancienne $reponse" \
  "aide à distance : la borne garde les dernières erreurs (les plus récentes d'abord)"
rm -f "$aide/lignes" "$aide/arguments"
verifie "aide_journal '' groupe-inconnu-de-nabz && [ ! -e $reponse ] && [ -z \"\$(ls $aide/run | grep -v -x nabz)\" ] && grep -q 'non transmises' $aide/appel" \
  "aide à distance : le groupe refusé, aucun fichier laissé, l'échec dit au journal du script"
verifie "grep -qx 'TimeoutStartSec=15s' $P/nabz-aide-distance.service && grep -qx 'NoNewPrivileges=yes' $P/nabz-aide-distance.service" \
  "aide à distance : un délai maximal, sans privilège nouveau"

echo "$reussis vérifications réussies"
