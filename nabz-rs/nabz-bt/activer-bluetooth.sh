#!/bin/sh
# Prépare le Bluetooth du lapin pour l'accueil par le téléphone (présence des téléphones,
# nabz-bt). Une fois, à la main, en root, puis redémarrer le lapin :
#
#   /opt/nabz/share/nabz-bt/activer-bluetooth.sh && reboot
#
# Jamais lancé par une mise à jour : il installe des paquets et touche au démarrage du système.
# Relancé, il ne refait que ce qui manque. Dans l'ordre :
#  1. refus, sans rien changer, si les unités de nabz-bt ou la règle udev livrée manquent, ou si
#     /boot/config.txt (ou /boot/firmware/config.txt) coupe le Bluetooth ou lui retire son UART
#     (dtoverlay=disable-bt, miniuart-bt, avec ou sans « pi3- ») hors de toute section : la ligne
#     est à retirer à la main (elle donne aussi l'UART aux broches GPIO, ce qu'un autre usage du
#     lapin attend peut-être). Une telle ligne dans une section ([pi4]…) ou un « include » sont
#     seulement signalés : à vérifier à la main ;
#  2. bluetoothd masqué AVANT l'installation des paquets : il ne démarre jamais (nabz-bt parle à
#     la puce sans lui ; sans lui, le lapin n'est ni visible ni joignable en Bluetooth) ;
#  3. apt-get update, puis les paquets bluez (hciattach), bluez-firmware (microcode de la puce
#     BCM43438) et pi-bluetooth (hciuart.service, qui attache la puce sur son UART), seulement
#     s'il en manque. Un échec ensuite rappelle comment rendre bluetoothd ;
#  4. la liste noire de DietPi (/etc/modprobe.d/dietpi-disable_bluetooth.conf) mise de côté dans
#     /var/lib/nabz/bluetooth (jamais effacée ; une liste remise depuis, par dietpi-config, y va
#     aussi, sous un nom daté) ;
#  5. la règle udev 99-nabz-serial1.rules (/dev/serial1 vers ttyAMA0, que hciuart attend : la
#     règle de raspberrypi-sys-mods échoue avec l'udev de Raspbian 11), seulement si le Bluetooth
#     est bien sur ttyAMA0 (alias serial1 de l'arbre des périphériques : l'UART PL011) ;
#  6. hciuart.service et nabz-bt.socket activés (démarrés au prochain démarrage).
#
# Ensuite, dans l'interface : page Services, ligne « Accueil par le téléphone ». Défaire : voir
# docs/accueil.md.
#
# Essai à blanc (test-paquet.sh) seulement avec NABZ_ESSAI=1 : RACINE préfixe les chemins (sans
# la garde « en root ») ; SYSTEMCTL, APT_GET et DPKG_QUERY remplacent systemctl, apt-get et
# dpkg-query. Sans NABZ_ESSAI=1, ces variables sont ignorées.
set -eu
PATH=/usr/local/sbin:/usr/sbin:/sbin:/usr/local/bin:/usr/bin:/bin
export PATH
RACINE=""
SYSTEMCTL=systemctl
APT_GET=apt-get
DPKG_QUERY=dpkg-query
if [ "${NABZ_ESSAI:-}" = 1 ]; then
  RACINE=${RACINE_ESSAI:-}
  SYSTEMCTL=${SYSTEMCTL_ESSAI:-systemctl}
  APT_GET=${APT_GET_ESSAI:-apt-get}
  DPKG_QUERY=${DPKG_QUERY_ESSAI:-dpkg-query}
fi
ici=$(cd "$(dirname "$0")" && pwd)
PAQUETS="bluez bluez-firmware pi-bluetooth"
LISTE_NOIRE=$RACINE/etc/modprobe.d/dietpi-disable_bluetooth.conf
DE_COTE=$RACINE/var/lib/nabz/bluetooth
REGLE=$RACINE/etc/udev/rules.d/99-nabz-serial1.rules
# L'UART PL011 du Pi Zero W (ttyAMA0), celui de la puce Bluetooth quand rien ne le déplace.
PL011=serial@7e201000

if [ -z "$RACINE" ] && [ "$(id -u)" -ne 0 ]; then
  echo "à lancer en root" >&2
  exit 1
fi
# La règle est livrée à côté du script (/opt/nabz/share/nabz-bt), les unités par le paquet.
for fichier in "$ici/99-nabz-serial1.rules" "$RACINE/etc/systemd/system/nabz-bt.socket" \
  "$RACINE/etc/systemd/system/nabz-bt.service"; do
  [ -f "$fichier" ] || {
    echo "$fichier absent (mise à jour de nabz incomplète ?) : rien n'est changé" >&2
    exit 1
  }
done
# Les lignes de config.txt qui coupent le Bluetooth ou lui retirent son UART.
COUPE='^[[:space:]]*dtoverlay=(pi3-)?(disable-bt|miniuart-bt)'
for config in "$RACINE/boot/config.txt" "$RACINE/boot/firmware/config.txt"; do
  [ -f "$config" ] || continue
  # Avant la première section ([pi4], [all]…) : vaut pour tous les modèles.
  if awk '/^[[:space:]]*\[/ { exit } { print }' "$config" | grep -Eq "$COUPE"; then
    echo "$config coupe le Bluetooth ou lui retire son UART ($(grep -Eo "$COUPE" "$config" |
      head -n 1 | tr -d ' ')) : retirer cette ligne, puis relancer ; rien n'est changé" >&2
    exit 1
  fi
  if grep -Eq "$COUPE" "$config"; then
    echo "attention : $config coupe le Bluetooth dans une section ([pi4]…) : vérifier qu'elle ne" \
      "vaut pas pour ce lapin (Pi Zero W)"
  fi
  if grep -Eq '^[[:space:]]*include[[:space:]]' "$config"; then
    echo "attention : $config inclut d'autres fichiers : vérifier qu'aucun ne coupe le Bluetooth" \
      "(dtoverlay=disable-bt ou miniuart-bt)"
  fi
done

echo "== bluetoothd masqué (nabz-bt parle à la puce sans lui)"
$SYSTEMCTL disable --now bluetooth.service 2>/dev/null || true
$SYSTEMCTL mask bluetooth.service
# Un échec à partir d'ici laisse bluetoothd masqué : le dire.
trap 'echo "échec : bluetoothd reste masqué (systemctl unmask bluetooth.service pour le rendre) ;" \
  "relancer ce script une fois le problème réglé" >&2' EXIT

manquants=""
for paquet in $PAQUETS; do
  if ! $DPKG_QUERY -W -f '${Status}' "$paquet" 2>/dev/null | grep -q 'install ok installed'; then
    manquants="$manquants $paquet"
  fi
done
if [ -n "$manquants" ]; then
  echo "== Paquets :$manquants"
  DEBIAN_FRONTEND=noninteractive $APT_GET update -q
  # shellcheck disable=SC2086 # une liste de noms de paquets
  DEBIAN_FRONTEND=noninteractive $APT_GET install -y --no-install-recommends $manquants
else
  echo "== Paquets déjà installés"
fi

if [ -e "$LISTE_NOIRE" ]; then
  install -d -m 755 "$DE_COTE"
  cible=$DE_COTE/dietpi-disable_bluetooth.conf
  # Une liste noire remise depuis (dietpi-config) : la précédente est gardée sous un autre nom.
  if [ -e "$cible" ]; then cible=$cible.$(date +%Y%m%d%H%M%S); fi
  mv "$LISTE_NOIRE" "$cible"
  echo "== Liste noire de DietPi mise de côté : ${cible#"$RACINE"}"
else
  echo "== Pas de liste noire du Bluetooth"
fi

# L'alias serial1 de l'arbre des périphériques désigne l'UART de la puce Bluetooth.
alias_serial1=$(tr -d '\000' < "$RACINE/proc/device-tree/aliases/serial1" 2>/dev/null || true)
case $alias_serial1 in
  */"$PL011")
    if ! cmp -s "$ici/99-nabz-serial1.rules" "$REGLE"; then
      install -d -m 755 "$(dirname "$REGLE")"
      install -m 644 "$ici/99-nabz-serial1.rules" "$REGLE.nouveau"
      mv -f "$REGLE.nouveau" "$REGLE"
      echo "== Règle udev posée : ${REGLE#"$RACINE"}"
    fi
    ;;
  *)
    echo "attention : le Bluetooth n'est pas sur ttyAMA0 (alias serial1 : ${alias_serial1:-aucun}) :" \
      "règle udev non posée ; hciuart trouve-t-il /dev/serial1 ?"
    ;;
esac

$SYSTEMCTL enable hciuart.service
$SYSTEMCTL enable nabz-bt.socket
trap - EXIT
echo "Bluetooth prêt pour l'accueil par le téléphone : redémarrer le lapin (reboot), puis vérifier :"
echo "  hciconfig hci0   (après la première demande de nabz : UP RUNNING, sans PSCAN ni ISCAN)"
