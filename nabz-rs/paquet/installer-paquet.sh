#!/bin/sh
# Installe une archive de nabz déballée (faite par fabriquer-paquet.sh) : binaires, fichiers
# statiques, modèle des commandes vocales (s'il y est), clé publique des versions, unités
# systemd, site nginx, outils et règles sudo, les fichiers de nabz-wifi, les applications
# tierces livrées avec nabz (/opt/nabz/applis/<nom>, leurs unités restent arrêtées et
# désactivées : la page Services les démarre), et les sons ajoutés depuis l'archive des données
# (donnees/, posés dans /opt/nabz/donnees). Employé par nabz-upgrade (mise à jour) et
# install.sh (lapin neuf). En root. Commandes : voir usage() ci-dessous.
#
# Le dossier des données est /opt/nabz/donnees : un dossier par service (sons, chorégraphies),
# les chorégraphies enregistrées (nabchor/), les tags retenus (nabtags/), les épisodes des
# podcasts (nabpodcastd/), NabBlockly (nabblockly/). Jusqu'à la 0.1.3, c'était /opt/pynab, mêlé
# au code Python de pynab. Le DÉMÉNAGEMENT se fait ici, avant toute copie (voir demenager()) :
# les données vivantes encore sous /opt/pynab (donnees_pynab()) sont déplacées par mv,
# dossier par dossier (même système de fichiers : un renommage, atomique, qui garde
# propriétaires et droits). Rien d'autre de /opt/pynab ne bouge (le code Python reste, pour
# retrait-python.sh). Relancé, il reprend où il en était.
#  - Avant de rien arrêter ni déplacer, tout est vérifié : même système de fichiers, aucune
#    destination déjà là (rien n'est jamais écrasé), arbre de NabBlockly sûr (voir
#    arbre_sur()). Un refus arrête l'installation sans rien changer.
#  - nabz et nabweb (service et socket) sont arrêtés pendant le déménagement : rien n'écrit
#    dans les données entre la sauvegarde de nabz-upgrade et la fin de l'installation. nabz
#    reste arrêté (nabz-upgrade le redémarre à l'étape 6, install.sh le démarre) ; la socket
#    de nabweb, et NabBlockly s'il tournait, sont relancés à la sortie du script, réussie ou
#    non (relancer()), pour que le retour arrière d'une version 0.1.3 ou antérieure, qui ne les
#    connaît pas, les retrouve démarrés. Un NabBlockly arrêté exprès reste arrêté.
#  - Seuls les liens absolus de la release de NabBlockly visent leur propre dossier : ils sont
#    réécrits (reecrire_liens()), dans nabblockly/ seulement. Les liens relatifs restent justes ;
#    un lien qui ne mène plus nulle part, ou /opt/pynab encore écrit dans la release ou dans
#    l'unité de NabBlockly, est signalé au journal (sans échec).
#  - Les sons et chorégraphies des services passent à root (normaliser_proprietaires()).
# --liste cite ces données à leur ancien endroit, et vérifie d'abord la place libre dans
# /var/backups (verifier_place()) : le nabz-upgrade d'une version 0.1.3 ou antérieure, qui
# lance --liste pour faire sa sauvegarde, les y copie, et son retour arrière les remet à
# /opt/pynab depuis cette copie ; celui d'après la 0.1.3 les ramène par mv (nabz-upgrade
# ramener()).
#
# Crée aussi, dans le dossier des données, les dossiers écrits par nabz et nabweb : messages
# reçus, vœux synthétisés, épisodes des podcasts et voix Piper (à nabz), chorégraphies
# enregistrées (nabchor/…) et tags retenus (nabtags/…), dont trois appartiennent à nabweb.
#
# Bloque le noyau (nabz-systeme bloquer, voir son en-tête) : il ne change plus que par la mise à
# jour du système de la page Système.
#
# Ne démarre ni n'arrête aucun service (c'est l'affaire de l'appelant), sauf pendant le
# déménagement (voir plus haut). Recharge systemd et active nabz-upgrade-reprise.service
# (reprise d'une mise à jour interrompue, au démarrage) et nabzctl-reprise.service (retour
# arrière d'une restauration de nabzctl interrompue, au démarrage).
# Les règles sudo sont vérifiées par visudo avant toute copie : une règle refusée arrête tout.
# Chaque fichier est écrit à côté (CIBLE.nouveau) puis renommé : jamais de fichier à moitié
# copié. Pour /etc/sudoers.d, ce nom contient un point : sudo l'ignore ; visudo le vérifie
# encore avant le renommage. /opt/nabz/VERSION est écrit en dernier, après un sync : une
# version annoncée est une version entièrement posée.
#
# L'outil du volume /usr/local/sbin/nabz-volume (paquet/nabz-volume : règle le volume par
# tagtagtag-mixerd) est posé seulement s'il manque : un lapin qui a le sien le garde. La règle
# sudo du volume (nabweb-volume) n'est posée que si cet outil existe, appartient à root et n'est
# modifiable que par root, son dossier aussi ; sinon elle est retirée.
#
# nabz-bt (présence Bluetooth, ligne Accueil au retour à la maison) : binaire, unités (socket et
# service) et /opt/nabz/share/nabz-bt (activer-bluetooth.sh et sa règle udev). Rien n'est activé
# ni démarré : le Bluetooth se prépare à la main, une fois (activer-bluetooth.sh, qui active la
# socket). La ligne seule ne réveille jamais la puce sans lui.
#
# nabz-wifi : binaire, unité, et /opt/nabz/share/nabz-wifi (bascule.sh, configuration par
# défaut). Rien n'est activé ni démarré : la bascule de comitup à nabz-wifi se fait à la main
# (bascule.sh activer). /etc/nabz-wifi.conf (mode 600 : elle peut contenir ap_password) n'est
# posée que si elle n'existe pas ; jamais écrasée.
#
# À blanc : RACINE=/tmp/essai SYSTEMCTL=echo VISUDO=true installer-paquet.sh … agit sous
# RACINE (sans la garde « en root », ni changement de propriétaire des dossiers créés ; sans
# root, sans normaliser_proprietaires()), affiche les commandes systemctl au lieu de les lancer,
# sans visudo ; DF remplace df (place libre, voir verifier_place()), SYSTEMD_RUN remplace
# systemd-run (unités passagères, voir apres_la_mise_a_jour()), DPKG_QUERY dpkg-query (paquets
# de Debian qui manquent, par nabz-systeme manque).
set -eu
# Lancé à la main dans une session SSH de Dropbear, PATH n'a pas /usr/sbin (nginx, visudo…) :
# ajoutés en fin, pour que les commandes d'essai placées en tête du PATH gardent la main.
PATH=$PATH:/usr/local/sbin:/usr/sbin:/sbin
export PATH
RACINE=${RACINE:-}
SYSTEMCTL=${SYSTEMCTL:-systemctl}
VISUDO=${VISUDO:-visudo}
DF=${DF:-df}
SYSTEMD_RUN=${SYSTEMD_RUN:-systemd-run}
# Le dossier des données, et celui de pynab, où elles étaient jusqu'à la 0.1.3. Mêmes valeurs
# dans nabz-upgrade et retrait-python.sh.
DONNEES=/opt/nabz/donnees
DONNEES_PYNAB=/opt/pynab
# Place gardée en plus de la copie des données dans /var/backups (verifier_place()) : 64 Mio.
MARGE_KO=65536
# Les dossiers du dossier des données écrits par nabz et nabweb : root ne les parcourt jamais
# (parcourir()), un de ces services pourrait y remplacer un dossier par un lien. Ce sont les
# dossiers créés à la fin (leurs feuilles, qui n'appartiennent pas à root, sont aussi les
# dossiers sauvegardés par nabzctl : WRITTEN_FOLDERS de nabzctl/src/archive.rs), ou leurs
# parents.
EPARGNES="nabchor nabtags nabmessagesd/sounds/nabmessagesd/received
nabbirthdayd/sounds/nabbirthdayd/voices nabpodcastd/sounds/nabpodcastd/episodes nabwarrend/etat
voix-piper"
# Le verrou de nabz-upgrade (celui de la 0.1.3 compris), tenu pendant toute une mise à jour.
VERROU=$RACINE/run/nabz-upgrade.lock
# Unités arrêtées pour le déménagement et à relancer à la sortie (relancer()).
A_RELANCER=""
# Statiques lisibles par nginx, binaires par les utilisateurs des services.
umask 022

usage() {
  cat >&2 <<'FIN'
usage : installer-paquet.sh DOSSIER            installe le contenu de DOSSIER (une archive de
                                               nabz déballée, avec son VERSION)
        installer-paquet.sh --liste DOSSIER    affiche les chemins que l'installation remplace,
                                               crée ou déménage ; refuse si /var/backups n'a
                                               pas la place d'en garder la copie
        installer-paquet.sh --donnees-pynab    affiche les données vivantes encore dans
                                               /opt/pynab (employé par retrait-python.sh)
FIN
}

# Les données vivantes encore dans le dossier de pynab, une par ligne : « dossier CHEMIN »
# (à déménager) ou « lien CHEMIN » (un lien symbolique à leur place : jamais suivi ni
# déménagé, à ranger à la main), CHEMIN relatif à ce dossier ; puis « renvoi CHEMIN », un lien
# du dossier des données (CHEMIN relatif à lui) qui vise encore le dossier de pynab. Ce sont les sous-dossiers
# sounds, choreographies et etat de chaque nab*/, et nabblockly en entier (une application
# Erlang dont nabd-rs lit les sons), en dernier. La seule définition : demenager(), --liste et
# retrait-python.sh (par --donnees-pynab) s'en servent.
donnees_pynab() {
  [ -d "$RACINE$DONNEES_PYNAB" ] && [ ! -L "$RACINE$DONNEES_PYNAB" ] || return 0
  # Un dossier de service qui serait un lien n'est pas regardé.
  for service in "$RACINE$DONNEES_PYNAB"/nab*; do
    nom=${service##*/}
    [ "$nom" != nabblockly ] && [ -d "$service" ] && [ ! -L "$service" ] || continue
    for sous_dossier in sounds choreographies etat; do
      chemin=$service/$sous_dossier
      if [ -L "$chemin" ]; then
        echo "lien $nom/$sous_dossier"
      elif [ -d "$chemin" ]; then
        echo "dossier $nom/$sous_dossier"
      fi
    done
  done
  blockly=$RACINE$DONNEES_PYNAB/nabblockly
  if [ -L "$blockly" ]; then
    echo "lien nabblockly"
  elif [ -d "$blockly" ]; then
    echo "dossier nabblockly"
  fi
  # Les liens du dossier des données (hors des dossiers de nabz et nabweb) qui visent encore
  # le dossier de pynab : retrait-python.sh refuse tant qu'il en reste.
  if [ -d "$RACINE$DONNEES" ]; then
    parcourir "$RACINE$DONNEES" "$RACINE$DONNEES" -type l -lname "$DONNEES_PYNAB/*" -print0 |
      noms_lisibles | sed "s|^$RACINE$DONNEES/|renvoi |"
  fi
}

# Les dossiers à déménager, relatifs au dossier de pynab.
a_demenager() {
  donnees_pynab | sed -n 's/^dossier //p'
}

# find -P -xdev depuis $2, sans entrer dans les dossiers EPARGNES de la base $1 (le dossier des
# données ou celui de pynab), puis l'expression $3… : root ne parcourt jamais ce que nabz et
# nabweb peuvent modifier.
parcourir() {
  base=$1 depart=$2
  shift 2
  set -- \) -prune -o "$@"
  # Le dossier, ou un départ à l'intérieur (nabchor/etat…).
  for epargne in $EPARGNES; do set -- -o -path "$base/$epargne" -o -path "$base/$epargne/*" "$@"; done
  shift
  find -P "$depart" -xdev \( "$@"
}

# Les noms de fichiers écrits au journal, un par ligne (entrée : noms séparés par NUL), sans
# caractères de contrôle : un nom ne peut pas y fabriquer de fausses lignes.
noms_lisibles() {
  tr -d '\001-\037\177' | tr '\000' '\n'
}

# Vrai si l'arbre $1 (relatif à la base $2, dont les dossiers EPARGNES ne sont pas regardés) ne
# peut être changé que par root et par le propriétaire du dossier de pynab (dietpi sur le
# lapin) : chaque dossier appartient à l'un des deux, et n'est modifiable ni par son groupe ni
# par les autres. Sinon, un autre utilisateur pourrait remplacer un dossier par un lien pendant
# que root y travaille, et lui faire écrire ailleurs. Rien n'est « réparé » (pas de chmod).
arbre_sur() {
  proprietaire=$(stat -c %u "$RACINE$DONNEES_PYNAB" 2>/dev/null || echo 0)
  [ -z "$(parcourir "$2" "$1" -type d \( -perm /022 -o ! \( -user 0 -o -user "$proprietaire" \) \) \
    -print -quit)" ]
}

# Vrai s'il reste dans l'arbre $1 un lien qui vise $2/… (à réécrire).
liens_vers() {
  [ -n "$(find -P "$1" -xdev -type l -lname "$2/*" -print -quit)" ]
}

# Réécrit les liens symboliques de l'arbre $1 qui visent $2/… pour viser $3/… (même suite), en
# gardant leur propriétaire. Seule la release de NabBlockly (rebar3 en dev_mode) a de tels liens
# absolus vers son propre dossier : appelé pour nabblockly/ seulement, et seulement s'il est
# sûr (arbre_sur()). Ni liens suivis (-P), ni autre système de fichiers (-xdev) ; les noms
# passent en arguments (une fin de ligne dans un nom ne change rien) ; une cible réécrite avec
# « . » ou « .. » est laissée telle quelle. Même fonction dans nabz-upgrade (retour arrière).
reecrire_liens() {
  find -P "$1" -xdev -type l -lname "$2/*" -exec sh -ec '
    de=$1 vers=$2
    shift 2
    for lien; do
      ancienne=$(readlink "$lien")
      nouvelle=$vers/${ancienne#"$de"/}
      case $nouvelle in
        */../* | */.. | */./* | */.)
          echo "lien laissé tel quel (cible avec « . » ou « .. ») : $lien -> $ancienne" >&2
          continue
          ;;
      esac
      proprietaire=$(stat -c %u:%g "$lien")
      ln -sfn "$nouvelle" "$lien"
      chown -h "$proprietaire" "$lien"
    done
  ' sh "$2" "$3" {} +
}

# Les sons et chorégraphies des services (jusqu'ici à dietpi, le propriétaire de /opt/pynab)
# passent à root, comme sur un lapin neuf : nabd-rs (root) les lit tous, et seuls nabz et
# nabweb écrivent, dans leurs dossiers à eux, épargnés : messages reçus, vœux, épisodes,
# nabchor/ et nabtags/. NabBlockly garde les siens (son dossier est à part). Liens changés
# eux-mêmes (-h), jamais suivis (-P), sans sortir du système de fichiers (-xdev).
# Sans root (essai à blanc), rien.
normaliser_proprietaires() {
  d=$RACINE$DONNEES
  [ -d "$d" ] && [ "$(id -u)" -eq 0 ] || return 0
  parcourir "$d" "$d" -path "$d/nabblockly" -prune -o ! -user 0 -exec chown -h 0:0 {} +
}

# --liste : y a-t-il dans /var/backups la place de copier les données à déménager et
# /opt/nabz ? (Le nabz-upgrade d'une version 0.1.3 ou antérieure les y copie.) Sinon, refus,
# avant que rien ne change : la mise à jour s'arrête à l'étape 4.
verifier_place() {
  liste=$(a_demenager)
  [ -n "$liste" ] || return 0
  besoin=$MARGE_KO
  while IFS= read -r chemin; do
    taille=$(du -sk "$RACINE$DONNEES_PYNAB/$chemin" | cut -f1)
    besoin=$((besoin + taille))
  done <<FIN
$liste
FIN
  if [ -d "$RACINE/opt/nabz" ]; then
    besoin=$((besoin + $(du -sk "$RACINE/opt/nabz" | cut -f1)))
  fi
  # Le dossier des sauvegardes, ou le plus proche de ses parents qui existe.
  sauvegardes=$RACINE/var/backups
  while [ ! -d "$sauvegardes" ]; do sauvegardes=$(dirname "$sauvegardes"); done
  libre=$($DF -Pk "$sauvegardes" | awk 'NR == 2 { print $4 }')
  case $libre in
    '' | *[!0-9]*)
      echo "place libre de $sauvegardes illisible (df) : rien n'est changé" >&2
      exit 1
      ;;
  esac
  if [ "$libre" -lt "$besoin" ]; then
    echo "place insuffisante dans /var/backups pour la copie des données à déménager" \
      "($DONNEES_PYNAB) et de /opt/nabz : $((besoin / 1024)) Mio nécessaires," \
      "$((libre / 1024)) Mio libres ; rien n'est changé" >&2
    exit 1
  fi
}

# Arrête ce qui écrit dans les données avant leur déménagement ($1 : la liste à déménager),
# et retient ce qui sera relancé à la sortie. La socket de nabweb avant son service : sinon
# une requête le relancerait.
arreter_pour_demenager() {
  unites="nabz.service nabweb.socket nabweb.service"
  if echo "$1" | grep -qx nabblockly; then unites="$unites nabblockly.service"; fi
  arretees=""
  for unite in $unites; do
    if $SYSTEMCTL is-active --quiet "$unite"; then
      $SYSTEMCTL stop "$unite"
      arretees="$arretees $unite"
      case $unite in nabweb.socket | nabblockly.service) A_RELANCER="$A_RELANCER $unite" ;; esac
    fi
  done
  echo "arrêtés pendant le déménagement :${arretees:- rien}"
}

# Une unité passagère (systemd-run) qui lance COMMANDE… quand le verrou des mises à jour est
# libre : une fois fini le nabz-upgrade qui nous a lancés (réussite ou retour arrière compris),
# tout de suite sans lui (install.sh, à la main). Une coupure avant la fait perdre.
apres_la_mise_a_jour() { # UNITÉ DESCRIPTION COMMANDE…
  unite_passagere=$1 description=$2
  shift 2
  $SYSTEMD_RUN --unit="$unite_passagere" --collect --description="$description" flock "$VERROU" "$@"
}

# À la sortie, réussie ou non : relance ce qu'arreter_pour_demenager() a arrêté, sauf nabz
# (voir l'en-tête).
#  - La socket de nabweb tout de suite (sans attendre) : le contrôle de l'étape 6 l'interroge.
#  - NabBlockly plus tard, par une unité passagère (apres_la_mise_a_jour()) : quand le
#    nabz-upgrade qui nous a lancés (celui de la 0.1.3 en pratique) a fini, réussite ou retour
#    arrière compris. L'unité chargée vise alors le bon dossier : la
#    surcharge et /opt/nabz/donnees après une réussite ; après un retour arrière, l'unité de
#    pynab, la surcharge retirée (elle est dans --liste) et les données revenues dans
#    /opt/pynab. Relancé tout de suite, NabBlockly tournerait dans un dossier que le retour
#    arrière de la 0.1.3 efface, ou ne partirait pas (unité pas encore rechargée). Sans
#    nabz-upgrade (install.sh, à la main), le verrou est libre : il part aussitôt. Une coupure
#    avant fait perdre la relance : il repart au démarrage s'il est activé.
relancer() {
  for unite in $A_RELANCER; do
    case $unite in
      nabblockly.service)
        apres_la_mise_a_jour nabz-relance-nabblockly \
          "Nabaztag: start NabBlockly once the upgrade is over" \
          systemctl start --no-block nabblockly.service ||
          echo "NabBlockly ne sera pas relancé : à relancer depuis la page Connexions" >&2
        ;;
      *)
        $SYSTEMCTL start --no-block "$unite" ||
          echo "$unite ne redémarre pas : à relancer à la main" >&2
        ;;
    esac
  done
}

# Le déménagement du dossier de pynab vers le dossier des données (voir l'en-tête).
demenager() {
  liste=$(a_demenager)
  donnees_pynab |
    sed -n "s|^lien \\(.*\\)|lien jamais déménagé, à ranger à la main : $DONNEES_PYNAB/\\1|p"
  mkdir -p "$RACINE$DONNEES"
  if [ -n "$liste" ]; then
    # Tout est vérifié avant de rien arrêter ni déplacer. mv d'un système de fichiers à
    # l'autre copierait puis effacerait : ni atomique, ni sûr après une coupure.
    if [ "$(stat -c %d "$RACINE$DONNEES_PYNAB")" != "$(stat -c %d "$RACINE$DONNEES")" ]; then
      echo "déménagement refusé : $DONNEES_PYNAB et $DONNEES ne sont pas sur le même" \
        "système de fichiers ; rien n'est changé" >&2
      exit 1
    fi
    while IFS= read -r chemin; do
      if [ -e "$RACINE$DONNEES/$chemin" ] || [ -L "$RACINE$DONNEES/$chemin" ]; then
        echo "déménagement refusé : $DONNEES/$chemin existe déjà ; rien n'est changé" \
          "(comparer avec $DONNEES_PYNAB/$chemin, garder le bon, ranger l'autre ailleurs," \
          "puis relancer la mise à jour)" >&2
        exit 1
      fi
    done <<FIN
$liste
FIN
    while IFS= read -r chemin; do
      if ! arbre_sur "$RACINE$DONNEES_PYNAB/$chemin" "$RACINE$DONNEES_PYNAB"; then
        echo "déménagement refusé : un dossier de $DONNEES_PYNAB/$chemin est modifiable par un" \
          "autre que root ou le propriétaire de $DONNEES_PYNAB ; rien n'est changé" \
          "(find $DONNEES_PYNAB/$chemin -type d -perm /022 les montre)" >&2
        exit 1
      fi
    done <<FIN
$liste
FIN
    arreter_pour_demenager "$liste"
    while IFS= read -r chemin; do
      cible=$RACINE$DONNEES/$chemin
      # Les dossiers parents neufs appartiennent à root (755).
      mkdir -p "$(dirname "$cible")"
      # -T : jamais dans un dossier qui serait apparu entre-temps.
      mv -T "$RACINE$DONNEES_PYNAB/$chemin" "$cible"
      echo "déménagé : $DONNEES_PYNAB/$chemin -> $DONNEES/$chemin"
    done <<FIN
$liste
FIN
  fi
  # À chaque fois qu'il reste un lien à réécrire : une réécriture interrompue est finie à la
  # suivante (et rien n'est vérifié ni signalé quand il n'y en a plus, après le retrait de
  # Python par exemple).
  blockly=$RACINE$DONNEES/nabblockly
  if [ -d "$blockly" ] && [ ! -L "$blockly" ] && liens_vers "$blockly" "$DONNEES_PYNAB"; then
    if arbre_sur "$blockly" "$RACINE$DONNEES"; then
      reecrire_liens "$blockly" "$DONNEES_PYNAB" "$DONNEES"
    else
      echo "liens de $DONNEES/nabblockly non réécrits : un de ses dossiers est modifiable par" \
        "un autre que root ou le propriétaire de $DONNEES_PYNAB" >&2
    fi
  fi
  normaliser_proprietaires
  [ -n "$liste" ] || return 0
  # Ce qui pourrait encore viser l'ancien dossier : signalé, sans échec (hors des dossiers de
  # nabz et nabweb, noms sans caractères de contrôle).
  parcourir "$RACINE$DONNEES" "$RACINE$DONNEES" -xtype l -print0 | noms_lisibles |
    sed 's/^/lien qui ne mène nulle part : /'
  if [ -d "$blockly" ]; then
    grep -rIlZ -- "$DONNEES_PYNAB" "$blockly" | noms_lisibles |
      sed "s|^|NabBlockly : $DONNEES_PYNAB encore écrit dans |"
  fi
  unite_blockly=$RACINE/lib/systemd/system/nabblockly.service
  if [ -f "$unite_blockly" ]; then
    grep -E "^[^#]*$DONNEES_PYNAB" "$unite_blockly" | grep -v -E '^(WorkingDirectory|ExecStart)=' |
      sed "s|^|unité de NabBlockly, ligne non surchargée qui cite $DONNEES_PYNAB : |" || true
  fi
}

# Une ligne par fichier de l'archive : source (dans l'archive), destination, droits, et
# « si-absente » pour un fichier posé seulement s'il n'existe pas. Les crochets du noyau
# nabz-pilotes (sous Trixie) sont des liens vers share/nabz-pilotes, posés par install.sh : rien
# à faire ici. Les fichiers statiques, le
# modèle, la clé publique, share/nabz-wifi, share/applis et les applications tierces sont des
# dossiers, remplacés en entier. VERSION n'y est pas : il est posé à part, en dernier. Le modèle des
# commandes vocales (share/kws) est facultatif : absent de l'archive, celui du lapin est gardé
# tel quel.
destinations() {
  paquet=$1
  for f in "$paquet"/bin/*; do echo "bin/${f##*/} /opt/nabz/bin/${f##*/} 755"; done
  echo "share/nabweb /opt/nabz/share/nabweb -"
  if [ -d "$paquet/share/kws" ]; then echo "share/kws /opt/nabz/share/kws -"; fi
  echo "share/nabz-upgrade /opt/nabz/share/nabz-upgrade -"
  echo "share/nabz-wifi /opt/nabz/share/nabz-wifi -"
  echo "share/nabz-bt /opt/nabz/share/nabz-bt -"
  echo "share/nabz-pilotes /opt/nabz/share/nabz-pilotes -"
  echo "share/nabz-wifi/nabz-wifi.conf /etc/nabz-wifi.conf 600 si-absente"
  # Le resolv.conf des services tiers (monté par leur unité : sans lui, ils ne démarrent pas).
  echo "share/applis /opt/nabz/share/applis -"
  # Applications tierces : un dossier chacune (manifeste et programme), remplacé en entier.
  for d in "$paquet"/applis/*; do
    if [ -d "$d" ]; then echo "applis/${d##*/} /opt/nabz/applis/${d##*/} -"; fi
  done
  for f in "$paquet"/systemd/*; do
    if [ -f "$f" ]; then echo "systemd/${f##*/} /etc/systemd/system/${f##*/} 644"; fi
  done
  echo "systemd/nabblockly.service.d/nabz.conf /etc/systemd/system/nabblockly.service.d/nabz.conf 644"
  echo "systemd/ifupdown-pre.service.d/zz-nabz.conf /etc/systemd/system/ifupdown-pre.service.d/zz-nabz.conf 644"
  echo "systemd/dietpi-motd.service.d/nabz.conf /etc/systemd/system/dietpi-motd.service.d/nabz.conf 644"
  echo "systemd/system.conf.d/nabz-chien-de-garde.conf /etc/systemd/system.conf.d/nabz-chien-de-garde.conf 644"
  for minuteur in dpkg-db-backup.timer logrotate.timer; do
    echo "systemd/$minuteur.d/nabz.conf /etc/systemd/system/$minuteur.d/nabz.conf 644"
  done
  # PostgreSQL démarré sans pg_ctlcluster (paquet/nabz-postgresql-generator) : un générateur,
  # relu à chaque démarrage, qui suit seul les clusters et leurs versions.
  echo "systemd-generators/nabz-postgresql-generator /etc/systemd/system-generators/nabz-postgresql-generator 755"
  echo "systemd-shutdown/nabboot /lib/systemd/system-shutdown/nabboot 755"
  # Le crochet d'apt de la mise à jour du système (nabz-systeme noter).
  echo "apt/80nabz-systeme /etc/apt/apt.conf.d/80nabz-systeme 644"
  # La lecture anticipée de la carte SD, au démarrage suivant.
  echo "udev/60-nabz-lecture-anticipee.rules /etc/udev/rules.d/60-nabz-lecture-anticipee.rules 644"
  # Même nom que le site de pynab, qu'il remplace (un seul default_server).
  echo "nginx/nabz /etc/nginx/sites-enabled/pynab 644"
  for f in "$paquet"/sbin/*; do echo "sbin/${f##*/} /usr/local/sbin/${f##*/} 755"; done
  # L'outil du volume (tagtagtag-mixerd), posé s'il manque : un lapin qui a le sien le garde.
  # Avant les règles sudo : celle du volume le demande.
  echo "share/nabz-volume /usr/local/sbin/nabz-volume 755 si-absente"
  for f in "$paquet"/sudoers/*; do echo "sudoers/${f##*/} /etc/sudoers.d/${f##*/} 440"; done
  # Sons ajoutés depuis l'archive des données (paquet/sons-paquet.txt).
  if [ -d "$paquet/donnees" ]; then
    (cd "$paquet" && find donnees -type f | LC_ALL=C sort) | while read -r son; do
      echo "$son /opt/nabz/$son 644"
    done
  fi
}

# Vrai si $1 appartient à root et n'est modifiable ni par le groupe ni par les autres.
a_root_seul() {
  [ -n "$(find "$1" -maxdepth 0 -user 0 ! -perm /022 2>/dev/null)" ]
}

# L'outil de volume est-il sûr ? (Voir l'en-tête.)
outil_de_volume_sur() {
  outil=$RACINE/usr/local/sbin/nabz-volume
  [ -f "$outil" ] && [ ! -L "$outil" ] && a_root_seul "$outil" && a_root_seul "${outil%/*}"
}

# Deux services de Debian attendent le réseau sans en avoir besoin chez nous :
#  - PostgreSQL (postgresql@.service, After=network.target) n'écoute que localhost et sa
#    socket : sur un Pi Zero W, nabd prêt 12 s plus tôt sans cette attente ;
#  - nginx (nginx.service, After= et Wants=network-online.target) écoute toutes les adresses
#    (listen 80 et [::]:80, sans adresse : nginx-site.conf) et passe tout à des sockets unix ;
#    sans attendre le Wi-Fi, l'interface répond dès le démarrage.
# Un drop-in ne peut pas retirer un After= ni un Wants= : on pose dans /etc/systemd/system une
# copie de l'unité de Debian sans cette attente, refaite à chaque installation (elle suit
# l'unité de Debian ; ses drop-ins, ceux de l'image compris, restent lus). Si l'unité de Debian
# n'a plus la ligne qui attend, ou n'existe pas, notre copie est retirée ; une copie qui n'est
# pas la nôtre (sans l'en-tête) n'est jamais touchée. Dans --liste : le retour arrière de
# nabz-upgrade les sauvegarde et les remet.
COPIES_SANS_RESEAU="/etc/systemd/system/postgresql@.service /etc/systemd/system/nginx.service"
ENTETE_SANS_RESEAU="# nabz (installer-paquet.sh) : copie de l'unité de Debian, sans attendre le réseau"
# copie_sans_reseau UNITÉ LIGNE SED… : la copie de UNITÉ passée par sed SED…, si l'unité de
# Debian a LIGNE (la ligne exacte qui attend le réseau).
copie_sans_reseau() {
  unite=$1 ligne=$2
  shift 2
  copie=$RACINE/etc/systemd/system/$unite
  debian=$RACINE/usr/lib/systemd/system/$unite
  [ -f "$debian" ] || debian=$RACINE/lib/systemd/system/$unite
  if [ -e "$copie" ] && ! head -n 1 "$copie" | grep -qxF "$ENTETE_SANS_RESEAU"; then
    echo "/etc/systemd/system/$unite n'est pas celle de nabz : gardée telle quelle"
    return 0
  fi
  if [ -f "$debian" ] && grep -qxF "$ligne" "$debian"; then
    {
      echo "$ENTETE_SANS_RESEAU"
      echo "# (ce service n'a pas besoin du réseau pour démarrer). Refaite à chaque installation de"
      echo "# nabz. Pour revenir : supprimer ce fichier, puis systemctl daemon-reload."
      sed "$@" "$debian"
    } > "$copie.nouveau"
    chmod 644 "$copie.nouveau"
    mv -f "$copie.nouveau" "$copie"
  else
    rm -f "$copie"
  fi
}
services_sans_reseau() {
  copie_sans_reseau postgresql@.service After=network.target -e '/^After=network\.target$/d'
  copie_sans_reseau nginx.service Wants=network-online.target \
    -e '/^Wants=network-online\.target$/d' -e 's/^After=\(.*\)network-online\.target */After=\1/'
}

# Volume du micro : les anciens tagtagtag-mixerd écrivaient capture-base=90 dans mixer.conf,
# hors de la plage du contrôle (0 à 63) : le noyau le refusait sans bruit, et le mixerd du fork
# (1.10.0) l'ignore en l'écrivant au journal à chaque démarrage. Seule la ligne qui vaut
# exactement l'ancienne valeur par défaut devient 39 (+12 dB, ce que le lapin avait en vrai) ;
# une autre valeur, choisie par le propriétaire, reste. Lu au démarrage suivant de mixerd.
MIXER_CONF=/var/lib/tagtagtag-sound/mixer.conf
micro_volume_corrige() {
  mixer_conf=$RACINE$MIXER_CONF
  [ -f "$mixer_conf" ] && [ ! -L "$mixer_conf" ] && grep -q '^capture-base=90$' "$mixer_conf" ||
    return 0
  sed -i 's/^capture-base=90$/capture-base=39/' "$mixer_conf"
  echo "mixer.conf : capture-base 90 (hors plage) remplacé par 39"
}

# Le bus I2C de la carte TagTagTag (lecteur NFC st25r391x, puce du son wm8960) à 400 kHz au
# lieu des 100 kHz par défaut : le lecteur NFC, qui interroge sans cesse, y passe quatre fois
# moins de temps (essayé sur un Pi Zero W le 2026-12-19 : NFC et son bons, le pilote NFC en état
# D 5,5 % du temps au lieu de 46 %). La ligne est posée dans config.txt juste après la première
# ligne dtparam=i2c_arm=on (écrite par « make install » des pilotes), fin de ligne Windows
# gardée ; rien si cette ligne manque, ou si une vitesse est déjà choisie (une ligne
# dtparam=i2c_arm_baudrate= non commentée : celle du propriétaire du lapin reste). Une copie de
# config.txt est gardée une fois, avant le premier changement ($I2C_COPIE à côté). Lu au
# démarrage suivant. Pour revenir à 100 kHz : retirer la ligne (une ligne commentée,
# #dtparam=i2c_arm_baudrate=…, ne compte pas : elle est ajoutée de nouveau ; mettre plutôt
# dtparam=i2c_arm_baudrate=100000).
I2C_LIGNE=dtparam=i2c_arm_baudrate=400000
I2C_COPIE=config.txt.avant-i2c-400k
i2c_rapide() {
  config=$RACINE/boot/config.txt
  [ -f "$RACINE/boot/firmware/config.txt" ] && config=$RACINE/boot/firmware/config.txt
  [ -f "$config" ] || return 0
  cr=$(printf '\r')
  grep -q "^[[:blank:]]*dtparam=i2c_arm_baudrate=" "$config" && return 0
  grep -q "^dtparam=i2c_arm=on$cr\{0,1\}\$" "$config" || return 0
  [ -e "${config%/*}/$I2C_COPIE" ] || cp "$config" "${config%/*}/$I2C_COPIE"
  awk -v ligne="$I2C_LIGNE" '
    { print }
    !fait && /^dtparam=i2c_arm=on\r?$/ { print ligne (/\r$/ ? "\r" : ""); fait = 1 }
  ' "$config" > "$config.nouveau"
  # FAT (la partition de démarrage) : le contenu sur la carte avant le renommage, sinon une
  # coupure juste après peut laisser un config.txt vide, et un lapin qui ne démarre plus.
  sync
  mv -f "$config.nouveau" "$config"
  sync
  echo "config.txt : $I2C_LIGNE (bus I2C à 400 kHz, au prochain démarrage)"
}

# netplan sans rien à générer (essayé sur un Pi Zero W : démarrage de 58,7 à 46,1 s) : le
# NetworkManager de Raspberry Pi lance « netplan generate » (Python, 10,7 s) puis
# « systemctl daemon-reload » (5,2 s) à chaque démarrage, alors que nabz n'a aucun fichier
# netplan. /usr/sbin/netplan du paquet netplan.io est détourné vers /usr/sbin/netplan.debian
# (dpkg-divert local : une mise à jour de netplan.io écrit là) et remplacé par paquet/nabz-netplan,
# qui rend 0 tout de suite à « generate » sans aucun .yaml et passe tout le reste au vrai (voir
# son en-tête). Refait à chaque installation, sans jamais laisser le lapin sans netplan :
#  - le nôtre est écrit à côté, puis le détournement posé (renommage du vrai), puis le nôtre
#    renommé à sa place : après une coupure, l'installation suivante finit le travail (un vrai
#    déjà renommé sans détournement noté : le détournement est noté) ;
#  - détournement déjà posé par nous, ou à la main exactement ainsi : le nôtre remis à jour,
#    s'il est absent ou si c'est un nabz-netplan (reconnu à sa deuxième ligne) ;
#  - netplan.io désinstallé (plus de vrai) : le détournement, puis le nôtre, retirés ;
#  - le nôtre sans détournement (retrait coupé) : retiré, jamais détourné (il se lancerait
#    lui-même) ;
#  - un détournement d'un autre (paquet, autre nom), un netplan qui n'est pas le nôtre à la
#    place du vrai détourné, ou un vrai à côté d'un netplan sans détournement : rien n'est
#    touché, c'est signalé.
# Pas dans --liste : un retour arrière garde ce réglage, que les versions d'avant ignorent. Un
# dpkg-divert refusé (base dpkg prise par apt…) est signalé, sans faire échouer l'installation.
# Sans dpkg-divert, ou sans base dpkg sous RACINE (essais à blanc), rien.
NETPLAN=/usr/sbin/netplan
NETPLAN_VRAI=/usr/sbin/netplan.debian
NETPLAN_ENTETE="# nabz : remplace /usr/sbin/netplan"
# dpkg-divert sous RACINE (--root : ses fichiers et sa base dpkg).
detourner() {
  dpkg-divert ${RACINE:+--root "$RACINE"} "$@"
}
# Vrai si le chemin $1 existe (un lien cassé compte).
present() {
  [ -e "$1" ] || [ -L "$1" ]
}
# Vrai si $1 est un nabz-netplan (le nôtre, ou celui de l'essai fait à la main).
netplan_de_nabz() {
  [ -f "$1" ] && [ ! -L "$1" ] && sed -n 2p "$1" | grep -q "^$NETPLAN_ENTETE"
}
netplan_rapide() {
  nabz=$RACINE$NETPLAN vrai=$RACINE$NETPLAN_VRAI neuf=$1/share/nabz-netplan
  [ -d "$RACINE/var/lib/dpkg" ] && command -v dpkg-divert > /dev/null || return 0
  if ! qui=$(detourner --listpackage "$NETPLAN"); then
    echo "netplan : dpkg-divert refusé, laissé tel quel" >&2
    return 0
  fi
  if [ -n "$qui" ]; then
    if [ "$qui" != LOCAL ] || [ "$(detourner --truename "$NETPLAN")" != "$NETPLAN_VRAI" ]; then
      echo "netplan : $NETPLAN détourné par un autre que nabz, laissé tel quel"
    elif present "$nabz" && ! netplan_de_nabz "$nabz"; then
      echo "netplan : $NETPLAN n'est pas celui de nabz, laissé tel quel"
    elif ! present "$vrai"; then
      if detourner --local --rename --remove "$NETPLAN" > /dev/null; then
        rm -f "$nabz"
        echo "netplan : netplan.io désinstallé, détournement retiré"
      else
        echo "netplan : dpkg-divert refusé, laissé tel quel" >&2
      fi
    elif ! cmp -s "$neuf" "$nabz"; then
      install -m 755 "$neuf" "$nabz.nouveau"
      mv -f "$nabz.nouveau" "$nabz"
      echo "netplan : $NETPLAN de nabz posé (détournement déjà là)"
    fi
    return 0
  fi
  if netplan_de_nabz "$nabz"; then
    rm -f "$nabz"
    echo "netplan : $NETPLAN de nabz sans détournement, retiré"
  fi
  if present "$vrai" && present "$nabz"; then
    echo "netplan : $NETPLAN_VRAI existe sans détournement, rien n'est touché"
    return 0
  fi
  present "$nabz" || present "$vrai" || return 0
  install -m 755 "$neuf" "$nabz.nouveau"
  if ! detourner --local --rename --divert "$NETPLAN_VRAI" --add "$NETPLAN" > /dev/null; then
    rm -f "$nabz.nouveau"
    echo "netplan : dpkg-divert refusé, laissé tel quel" >&2
    return 0
  fi
  mv -f "$nabz.nouveau" "$nabz"
  echo "netplan : $NETPLAN détourné vers $NETPLAN_VRAI, remplacé par celui de nabz (rien à" \
    "générer sans fichier netplan : démarrage plus court)"
}

case ${1:-} in
  --liste)
    [ $# -eq 2 ] || { usage; exit 2; }
    verifier_place
    destinations "$2" | while read -r _source destination _droits; do echo "$destination"; done
    for copie in $COPIES_SANS_RESEAU; do echo "$copie"; done
    a_demenager | sed "s|^|$DONNEES_PYNAB/|"
    echo /opt/nabz/VERSION
    exit 0
    ;;
  --donnees-pynab)
    [ $# -eq 1 ] || { usage; exit 2; }
    donnees_pynab
    exit 0
    ;;
esac
[ $# -eq 1 ] && [ -f "$1/VERSION" ] || { usage; exit 2; }
if [ -z "$RACINE" ] && [ "$(id -u)" -ne 0 ]; then
  echo "à lancer en root" >&2
  exit 1
fi
paquet=$1

# Une application que cette version livre (/opt/nabz/applis/NOM) a peut-être le nom d'une
# application installée depuis une adresse (/opt/nabz-applis/NOM, ou sa version d'avant gardée
# par une mise à jour coupée) : refus, rien n'est installé. La désinstaller passe par l'outil de
# l'interface (nabweb-appli, journalisé), qui prend le verrou que nabz-upgrade tient pendant toute
# la mise à jour : l'utilisateur la désinstalle (page Services), puis relance la mise à jour.
for appli in "$paquet"/applis/*; do
  [ -d "$appli" ] || continue
  nom=${appli##*/}
  for chemin in "$RACINE/opt/nabz-applis/$nom" "$RACINE/opt/nabz-applis/.$nom.ancien"; do
    if [ -e "$chemin" ] || [ -L "$chemin" ]; then
      echo "l'application $nom, livrée par cette version de nabz, est déjà installée depuis une" \
        "adresse ($chemin) : désinstallez-la (page Services), puis relancez l'installation ;" \
        "rien n'est installé" >&2
      exit 1
    fi
  done
done

for regle in "$paquet"/sudoers/*; do
  if ! $VISUDO -c -q -f "$regle"; then
    echo "règle sudo ${regle##*/} refusée par visudo : rien n'est installé" >&2
    exit 1
  fi
done

# Sortie, réussie ou non : relancer() ; dash ne lance pas le piège EXIT sur un signal : chaque
# signal sort, ce qui le lance.
fin() {
  code=$?
  trap - EXIT
  relancer
  exit "$code"
}
trap fin EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM
demenager
destinations "$paquet" | while read -r source destination droits condition; do
  cible=$RACINE$destination
  mkdir -p "$(dirname "$cible")"
  # Restes d'une installation interrompue.
  rm -rf "$cible.nouveau" "$cible.ancien"
  if [ "$condition" = si-absente ] && { [ -e "$cible" ] || [ -L "$cible" ]; }; then
    echo "$destination gardée"
    continue
  fi
  if [ "$source" = sudoers/nabweb-volume ] && ! outil_de_volume_sur; then
    echo "règle sudo du volume non posée : /usr/local/sbin/nabz-volume absent, ou modifiable par un" \
      "autre que root"
    rm -f "$cible"
    continue
  fi
  if [ "$droits" = - ]; then
    # Le dossier neuf à côté, puis deux renommages ; l'ancien n'est retiré qu'ensuite.
    cp -R "$paquet/$source" "$cible.nouveau"
    if [ -e "$cible" ]; then mv "$cible" "$cible.ancien"; fi
    mv "$cible.nouveau" "$cible"
    rm -rf "$cible.ancien"
  else
    # Un fichier neuf renommé : un binaire en cours d'exécution garde l'ancien (son inode).
    install -m "$droits" "$paquet/$source" "$cible.nouveau"
    case $destination in
      /etc/sudoers.d/*)
        $VISUDO -c -q -f "$cible.nouveau" || {
          rm -f "$cible.nouveau"
          echo "règle sudo ${destination##*/} refusée par visudo" >&2
          exit 1
        }
        ;;
    esac
    mv -f "$cible.nouveau" "$cible"
  fi
done
# Les dossiers écrits par nabz et nabweb, et leurs parents (à root), la seule liste du paquet
# (les ReadWritePaths de nabz.service, normaliser_proprietaires() et EPARGNES en dépendent ;
# nabzctl en garde une copie, WRITTEN_FOLDERS de nabzctl/src/archive.rs, que le test
# dossiers_ecrits_de_l_installation compare à cette boucle). Créés s'ils
# manquent, jamais vidés ; un propriétaire changé à la main est remis. À blanc (RACINE), sans
# changer de propriétaire.
#  - Messages reçus et vœux synthétisés : écrits par nabz, joués par nabd-rs.
#  - Chorégraphies enregistrées depuis la page Chorégraphies (voir la crate nabchor) : écrites
#    par nabweb, lues par nabd-rs (ressource nabchor/<nom>.chor) et par nabz (etat/usages.json,
#    où les services s'en servent). Seules les deux feuilles appartiennent à nabweb : nabd-rs
#    (root) cherche chaque son et chaque chorégraphie dans tous les dossiers des données, et
#    nabweb ne doit pas pouvoir en déposer pour les autres services.
#  - Tags retenus par le lapin (crate nabtags) : etat/tags.json, écrit par nabweb, lu par
#    nabd-rs ; nabtags reste à root, pour la même raison.
#  - Épisodes des podcasts : écrits par nabz (le seul dossier de nabpodcastd qu'il puisse
#    écrire), joués par nabd-rs.
#  - Garenne : etat/nostr.key, la clé du lapin, créée par nabz au premier usage (0600).
#  - Voix Piper (1.23.0) : la voix de la langue du lapin (<nom>.onnx et <nom>.onnx.json),
#    téléchargée par nabz (l'image a déjà celle du français), pour les voix qu'il calcule
#    lui-même. Pas sauvegardée par nabzctl : elle se retélécharge.
for dossier in nabmessagesd:root nabmessagesd/sounds:root nabmessagesd/sounds/nabmessagesd:root \
  nabmessagesd/sounds/nabmessagesd/received:nabz nabbirthdayd:root nabbirthdayd/sounds:root \
  nabbirthdayd/sounds/nabbirthdayd:root nabbirthdayd/sounds/nabbirthdayd/voices:nabz \
  nabchor:root nabchor/choreographies:root nabchor/choreographies/nabchor:nabweb \
  nabchor/etat:nabweb nabtags:root nabtags/etat:nabweb nabpodcastd:root nabpodcastd/sounds:root \
  nabpodcastd/sounds/nabpodcastd:root nabpodcastd/sounds/nabpodcastd/episodes:nabz \
  nabwarrend:root nabwarrend/etat:nabz voix-piper:nabz; do
  chemin=${dossier%:*} proprietaire=${dossier#*:}
  if [ -z "$RACINE" ]; then
    install -d -m 755 -o "$proprietaire" -g "$proprietaire" "$DONNEES/$chemin"
  else
    install -d -m 755 "$RACINE$DONNEES/$chemin"
  fi
done
# La clé Nostr du lapin (Garenne) : son dossier à nabz seul.
chmod 700 "$RACINE$DONNEES/nabwarrend/etat"
# L'archive envoyée par la page Système pour être restaurée (src/pages/restore.rs) : écrite par
# nabweb seul, prise par nabweb-restore.service (en root), qui l'efface.
install -d -m 755 "$RACINE/var/lib/nabz"
if [ -z "$RACINE" ]; then
  install -d -m 700 -o nabweb -g nabweb /var/lib/nabz/restauration
else
  install -d -m 700 "$RACINE/var/lib/nabz/restauration"
fi
services_sans_reseau
netplan_rapide "$paquet"
i2c_rapide
micro_volume_corrige
# Le noyau bloqué (nabz-systeme bloquer : ses métapaquets installés en « hold », là où ils sont ;
# rien sans eux, sous Raspbian 11 par exemple) : il ne change que par la mise à jour du système
# de la page Système. Un échec noté de cette mise à jour est oublié : les pilotes de cette
# version de nabz la permettent peut-être.
"$paquet/bin/nabz-systeme" bloquer ||
  echo "noyau pas bloqué (apt-mark hold refusé) : réessayé à la prochaine installation" >&2
rm -f "$RACINE/var/lib/nabz/nabz-systeme-echec"
# Les paquets de Debian de cette version qui manquent (nabz-systeme manque et ajouter, voir son
# en-tête) : installés par une unité passagère (apres_la_mise_a_jour()), au plus bas pour le
# processeur et la carte, une fois la mise à jour finie, qu'elle ne retarde pas ; le
# nabz-upgrade d'une version d'avant la 1.23.0 ne sait pas les demander. Rien ne manque sur un
# lapin neuf (install.sh les installe avant) ni dans l'image : rien n'est lancé. Un échec
# (systemd-run, apt, pas d'Internet) se reprend seul, sans faire échouer cette installation :
# nabz-systeme noter relance la même unité après chaque apt-get update ; un retour arrière
# laisse les paquets.
if [ -n "$("$paquet/bin/nabz-systeme" manque 2>/dev/null)" ]; then
  apres_la_mise_a_jour nabz-paquets "Nabaztag: install the packages nabz needs once the upgrade is over" \
    nice -n 19 ionice -c 3 /opt/nabz/bin/nabz-systeme ajouter ||
    echo "paquets du système pas installés pour l'instant : réessayé après la prochaine mise à jour des listes d'apt" >&2
fi
sync
install -m 644 "$paquet/VERSION" "$RACINE/opt/nabz/VERSION.nouveau"
mv -f "$RACINE/opt/nabz/VERSION.nouveau" "$RACINE/opt/nabz/VERSION"
sync
# Avant la relance de NabBlockly (piège EXIT) : son unité surchargée vise le nouveau dossier.
$SYSTEMCTL daemon-reload
$SYSTEMCTL enable nabz-upgrade-reprise.service
$SYSTEMCTL enable nabzctl-reprise.service
# L'aide à distance (nabz-aide-distance.path) : toujours armée ; seule la case de la ligne
# Garenne laisse nabz écrire une demande. Démarrée tout de suite si systemd tourne (sinon, au
# prochain démarrage : une image en préparation).
$SYSTEMCTL enable nabz-aide-distance.path
$SYSTEMCTL start --no-block nabz-aide-distance.path ||
  echo "aide à distance armée au prochain démarrage du lapin" >&2
echo "nabz $(tr -d ' \r\n' < "$paquet/VERSION") installé"
