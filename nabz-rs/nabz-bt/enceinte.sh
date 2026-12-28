#!/bin/sh
# L'enceinte Bluetooth de nabz (docs/enceinte-bluetooth.md), en root, jamais à la main :
#
#   enceinte.sh allumer    nabz-enceinte-allumer.service, lancé par la ligne « Enceinte
#                          Bluetooth » de la page Services ;
#   enceinte.sh preparer   avant chaque démarrage de nabz-enceinte-bluetoothd.service.
#
# allumer, dans l'ordre :
#  1. refus, sans rien changer, si le Bluetooth de nabz n'est pas préparé (activer-bluetooth.sh :
#     bluetooth.service masqué, nabz-bt.socket activé) ou si la puce (hci0) manque ;
#  2. au premier allumage seulement, BlueALSA : refus si ce système n'a pas de paquet
#     bluez-alsa-utils (Raspbian 11 n'en a pas ; Raspbian 13 Trixie a la 4.3.1) ;
#  3. bluealsa.service et bluealsa-aplay.service arrêtés et masqués, AVANT l'installation et à
#     chaque allumage (le paquet a pu être installé à la main avant : ses unités prendraient
#     org.bluealsa et la carte son) ; ils ne démarrent jamais, nabz a ses propres unités ;
#  4. au premier allumage, l'installation (apt-get install) ;
#  5. nabz-enceinte-bluetoothd.service activé et démarré (BlueALSA le suit).
# Éteindre ne passe pas par ici : « systemctl disable --now nabz-enceinte-bluetoothd.service »
# (nabweb.sudoers). BlueALSA reste installé, ses unités masquées.
#
# Journal : /var/lib/nabz/enceinte.log, réécrit à chaque allumage, lisible par l'interface : sa
# dernière ligne est « fini », ou « échec CODE » (bluetooth, puce, systeme, installation,
# demarrage), que la page traduit (nabweb-rs, src/pages/speaker.rs) ; un échec imprévu (une
# commande qui échoue sous set -e) y est noté « échec demarrage ».
#
# preparer : la politique D-Bus de nabz (nabz-enceinte-dbus.conf, qui parle à bluetoothd et à
# BlueALSA) posée en /etc/dbus-1/system.d si elle manque ou a changé, puis la configuration du
# bus relue. Elle reste en place l'enceinte éteinte, et après un retour à une version sans
# enceinte : sans effet tant que ni bluetoothd ni BlueALSA ne sont sur le bus.
#
# Essai à blanc (test-paquet.sh) : hors d'une copie installée (/usr, /opt, /etc),
# NABZ_ESSAI_RACINE préfixe les chemins et NABZ_ESSAI_PATH passe en tête du PATH (faux
# systemctl, apt-get, apt-cache, dpkg-query et busctl) ; avec NABZ_ESSAI_RACINE, pas de garde
# « en root ».
set -eu
PATH=/usr/local/sbin:/usr/sbin:/sbin:/usr/local/bin:/usr/bin:/bin
case $0 in /usr/* | /opt/* | /etc/*) RACINE="" ;; *) RACINE=${NABZ_ESSAI_RACINE:-} PATH=${NABZ_ESSAI_PATH:+$NABZ_ESSAI_PATH:}$PATH ;; esac
# Les sorties lues par le script (apt-cache policy) en anglais, quelle que soit la langue du lapin.
LC_ALL=C
export PATH LC_ALL
ici=$(cd "$(dirname "$0")" && pwd)
JOURNAL=$RACINE/var/lib/nabz/enceinte.log
POLITIQUE=$RACINE/etc/dbus-1/system.d/nabz-enceinte.conf
UNITES=$RACINE/etc/systemd/system
PAQUET=bluez-alsa-utils

if [ -z "$RACINE" ] && [ "$(id -u)" -ne 0 ]; then
  echo "à lancer en root" >&2
  exit 1
fi

# La dernière ligne du journal, lue par la page.
echec() { # CODE MESSAGE
  echo "$2" >&2
  echo "échec $1" >> "$JOURNAL"
  exit 1
}

installe() {
  case $(dpkg-query -W -f '${Status}' "$1" 2>/dev/null) in
    *" ok installed") return 0 ;;
    *) return 1 ;;
  esac
}

allumer() {
  install -d -m 755 "$(dirname "$JOURNAL")"
  : > "$JOURNAL"
  chmod 644 "$JOURNAL"
  # Les erreurs des commandes vont aussi au journal (journalctl en garde la suite).
  exec 2>> "$JOURNAL"
  # Un échec imprévu (set -e) dit aussi à la page que l'enceinte ne démarre pas.
  trap '[ $? -eq 0 ] || { tail -n 1 "$JOURNAL" | grep -q "^échec " || echo "échec demarrage" >> "$JOURNAL"; }' EXIT
  echo "allumage" >> "$JOURNAL"
  if [ "$(readlink "$UNITES/bluetooth.service" 2>/dev/null)" != /dev/null ] ||
    ! systemctl is-enabled nabz-bt.socket > /dev/null 2>&1; then
    echec bluetooth "Bluetooth de nabz pas préparé : /opt/nabz/share/nabz-bt/activer-bluetooth.sh, puis redémarrer"
  fi
  [ -e "$RACINE/sys/class/bluetooth/hci0" ] ||
    echec puce "pas de puce Bluetooth (hci0) : le lapin n'a pas redémarré depuis la préparation, ou hciuart a échoué"
  a_installer=""
  if ! installe "$PAQUET"; then
    a_installer=oui
    echo "installation de BlueALSA" >> "$JOURNAL"
    apt-get update -q -o DPkg::Lock::Timeout=300 >> "$JOURNAL" ||
      echec installation "apt-get update a échoué (réseau ?)"
    candidat=$(apt-cache policy "$PAQUET" 2>/dev/null | sed -n 's/^ *Candidate: *//p')
    case $candidat in
      "" | "(none)") echec systeme "pas de paquet $PAQUET dans les dépôts de ce système" ;;
    esac
  fi
  for unite in bluealsa.service bluealsa-aplay.service; do
    if [ "$(readlink "$UNITES/$unite" 2>/dev/null)" != /dev/null ]; then
      systemctl stop "$unite" 2> /dev/null || true
      systemctl mask "$unite" >> "$JOURNAL"
    fi
  done
  if [ -n "$a_installer" ]; then
    DEBIAN_FRONTEND=noninteractive apt-get install -y -q --no-install-recommends \
      -o DPkg::Lock::Timeout=300 "$PAQUET" >> "$JOURNAL" ||
      echec installation "installation de $PAQUET échouée"
  fi
  echo "démarrage" >> "$JOURNAL"
  systemctl enable --now nabz-enceinte-bluetoothd.service >> "$JOURNAL" ||
    echec demarrage "nabz-enceinte-bluetoothd.service ne démarre pas (journalctl -u nabz-enceinte-bluetoothd)"
  echo "fini" >> "$JOURNAL"
}

preparer() {
  if ! cmp -s "$ici/nabz-enceinte-dbus.conf" "$POLITIQUE"; then
    install -D -m 644 "$ici/nabz-enceinte-dbus.conf" "$POLITIQUE"
    # dbus-daemon relit aussi le dossier de lui-même ; ici, sans attendre. Un échec n'empêche
    # pas l'enceinte de démarrer : la politique vaudra à la relecture suivante.
    busctl call org.freedesktop.DBus /org/freedesktop/DBus org.freedesktop.DBus ReloadConfig ||
      echo "configuration du bus pas relue" >&2
  fi
}

case ${1:-} in
  allumer) allumer ;;
  preparer) preparer ;;
  *)
    echo "usage : $0 allumer | preparer" >&2
    exit 2
    ;;
esac
