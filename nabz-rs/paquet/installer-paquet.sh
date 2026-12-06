#!/bin/sh
# Installe une archive de nabz déballée (faite par fabriquer-paquet.sh) : binaires, fichiers
# statiques, modèle des commandes vocales (s'il y est), clé publique des versions, unités systemd, site
# nginx, aides et règles sudo, les fichiers de nabz-wifi, et les sons ajoutés depuis l'archive
# des données (pynab/, posés dans /opt/pynab). Employé par nabz-upgrade (mise à jour) et install.sh (lapin
# neuf). En root. Commandes : voir usage() ci-dessous.
#
# Crée aussi les dossiers des chorégraphies enregistrées (/opt/pynab/nabchor/…), des tags
# retenus par le lapin (/opt/pynab/nabtags/…), dont trois appartiennent à nabweb, et des
# épisodes des podcasts (/opt/pynab/nabpodcastd/…/episodes, à nabz).
#
# Ne démarre ni n'arrête aucun service (c'est l'affaire de l'appelant) ; recharge systemd et
# active nabz-upgrade-reprise.service (reprise d'une mise à jour interrompue, au démarrage).
# Les règles sudo sont vérifiées par visudo avant toute copie : une règle refusée arrête tout.
# Chaque fichier est écrit à côté (CIBLE.nouveau) puis renommé : jamais de fichier à moitié
# copié. Pour /etc/sudoers.d, ce nom contient un point : sudo l'ignore ; visudo le vérifie
# encore avant le renommage. /opt/nabz/VERSION est écrit en dernier, après un sync : une
# version annoncée est une version entièrement posée.
#
# La règle sudo du volume (nabweb-volume) n'est posée que si l'outil /usr/local/sbin/nabz-volume
# (tagtagtag-mixerd, hors de ce dépôt) existe, appartient à root et n'est modifiable que par
# root, son dossier aussi ; sinon elle est retirée.
#
# nabz-wifi : binaire, unité, et /opt/nabz/share/nabz-wifi (bascule.sh, configuration par
# défaut). Rien n'est activé ni démarré : la bascule de comitup à nabz-wifi se fait à la main
# (bascule.sh activer). /etc/nabz-wifi.conf (mode 600 : elle peut contenir ap_password) n'est
# posée que si elle n'existe pas ; jamais écrasée.
#
# À blanc : RACINE=/tmp/essai SYSTEMCTL=echo VISUDO=true installer-paquet.sh … agit sous
# RACINE (sans la garde « en root »), affiche les commandes systemctl au lieu de les lancer,
# sans visudo.
set -eu
RACINE=${RACINE:-}
SYSTEMCTL=${SYSTEMCTL:-systemctl}
VISUDO=${VISUDO:-visudo}
# Statiques lisibles par nginx, binaires par les utilisateurs des services.
umask 022

usage() {
  cat >&2 <<'FIN'
usage : installer-paquet.sh DOSSIER            installe le contenu de DOSSIER (une archive de
                                               nabz déballée, avec son VERSION)
        installer-paquet.sh --liste DOSSIER    affiche les chemins que l'installation remplace
                                               ou crée
FIN
}

# Une ligne par fichier de l'archive : source (dans l'archive), destination, droits, et
# « si-absente » pour un fichier posé seulement s'il n'existe pas. Les fichiers statiques, le
# modèle, la clé publique et share/nabz-wifi sont des dossiers, remplacés en entier. VERSION
# n'y est pas : il est posé à part, en dernier. Le modèle des commandes vocales (share/kws)
# est facultatif : absent de l'archive, celui du lapin est gardé tel quel.
destinations() {
  paquet=$1
  for f in "$paquet"/bin/*; do echo "bin/${f##*/} /opt/nabz/bin/${f##*/} 755"; done
  echo "share/nabweb /opt/nabz/share/nabweb -"
  if [ -d "$paquet/share/kws" ]; then echo "share/kws /opt/nabz/share/kws -"; fi
  echo "share/nabz-upgrade /opt/nabz/share/nabz-upgrade -"
  echo "share/nabz-wifi /opt/nabz/share/nabz-wifi -"
  echo "share/nabz-wifi/nabz-wifi.conf /etc/nabz-wifi.conf 600 si-absente"
  for f in "$paquet"/systemd/*; do echo "systemd/${f##*/} /etc/systemd/system/${f##*/} 644"; done
  echo "systemd-shutdown/nabboot /lib/systemd/system-shutdown/nabboot 755"
  # Même nom que le site de pynab, qu'il remplace (un seul default_server).
  echo "nginx/nabz /etc/nginx/sites-enabled/pynab 644"
  for f in "$paquet"/sbin/*; do echo "sbin/${f##*/} /usr/local/sbin/${f##*/} 755"; done
  for f in "$paquet"/sudoers/*; do echo "sudoers/${f##*/} /etc/sudoers.d/${f##*/} 440"; done
  # Sons ajoutés depuis l'archive des données (paquet/sons-paquet.txt).
  if [ -d "$paquet/pynab" ]; then
    (cd "$paquet" && find pynab -type f | LC_ALL=C sort) | while read -r son; do
      echo "$son /opt/$son 644"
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

if [ "${1:-}" = --liste ]; then
  [ $# -eq 2 ] || { usage; exit 2; }
  destinations "$2" | while read -r _source destination _droits; do echo "$destination"; done
  echo /opt/nabz/VERSION
  exit 0
fi
[ $# -eq 1 ] && [ -f "$1/VERSION" ] || { usage; exit 2; }
if [ -z "$RACINE" ] && [ "$(id -u)" -ne 0 ]; then
  echo "à lancer en root" >&2
  exit 1
fi
paquet=$1

for regle in "$paquet"/sudoers/*; do
  if ! $VISUDO -c -q -f "$regle"; then
    echo "règle sudo ${regle##*/} refusée par visudo : rien n'est installé" >&2
    exit 1
  fi
done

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
    echo "règle sudo du volume non posée : $RACINE/usr/local/sbin/nabz-volume absent, ou modifiable par un autre que root"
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
# Chorégraphies enregistrées depuis la page Chorégraphies (voir la crate nabchor) : écrites
# par nabweb, lues par nabd-rs (ressource nabchor/<nom>.chor) et par nabz (etat/usages.json,
# où les services s'en servent). Seules les deux feuilles appartiennent à nabweb : nabd-rs
# (root) cherche chaque son et chaque chorégraphie dans tous les dossiers de /opt/pynab,
# et nabweb ne doit pas pouvoir en déposer pour les autres services. Les dossiers sont créés
# s'ils manquent, jamais vidés ; un propriétaire changé à la main est remis. À blanc
# (RACINE), sans changer de propriétaire.
# Tags retenus par le lapin (crate nabtags) : etat/tags.json, écrit par nabweb, lu par nabd-rs ;
# nabtags reste à root, pour la même raison. Épisodes des podcasts : écrits par nabz (le seul
# dossier de nabpodcastd qu'il puisse écrire), joués par nabd-rs.
for dossier in nabchor:root nabchor/choreographies:root nabchor/choreographies/nabchor:nabweb \
  nabchor/etat:nabweb nabtags:root nabtags/etat:nabweb nabpodcastd:root nabpodcastd/sounds:root \
  nabpodcastd/sounds/nabpodcastd:root nabpodcastd/sounds/nabpodcastd/episodes:nabz; do
  chemin=${dossier%:*} proprietaire=${dossier#*:}
  if [ -z "$RACINE" ]; then
    install -d -m 755 -o "$proprietaire" -g "$proprietaire" "/opt/pynab/$chemin"
  else
    install -d -m 755 "$RACINE/opt/pynab/$chemin"
  fi
done
sync
install -m 644 "$paquet/VERSION" "$RACINE/opt/nabz/VERSION.nouveau"
mv -f "$RACINE/opt/nabz/VERSION.nouveau" "$RACINE/opt/nabz/VERSION"
sync
$SYSTEMCTL daemon-reload
$SYSTEMCTL enable nabz-upgrade-reprise.service
echo "nabz $(tr -d ' \r\n' < "$paquet/VERSION") installé"
