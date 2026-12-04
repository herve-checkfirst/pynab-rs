#!/bin/sh
# Bascule du Wi-Fi de comitup vers nabz-wifi, et retour à comitup.
#
#   ./bascule.sh etat        qui gère le Wi-Fi
#   ./bascule.sh verifier    nabz-wifi check : configuration, état, réseaux ; ne change rien
#   ./bascule.sh installer   nabz-wifi à la place de comitup (comitup reste installé)
#   ./bascule.sh activer     idem, ses fichiers déjà posés par le paquet de nabz
#   ./bascule.sh retour      revient à comitup, en une commande
#
# ATTENTION : la bascule se fait le lapin connecté au Wi-Fi (par ssh, en général). Elle ne
# coupe pas la connexion : comitup arrêté laisse le réseau tel quel, NetworkManager garde la
# connexion, et nabz-wifi, s'il la trouve active, ne fait que la surveiller. Elle refuse donc
# de basculer un lapin qui n'est pas connecté comme client Wi-Fi (FORCER=1 pour passer
# outre, à éviter). Gardez une carte SD lisible à portée de main : nabz-wifi/README.md,
# « Dépannage ».
#
# À lancer en root sur le lapin, dans un dossier réservé à root (/root/nabz-wifi, mode 700 :
# pas /tmp, où un autre compte pourrait changer les fichiers avant leur installation), où ont
# été copiés nabz-wifi, nabz-wifi.service, nabz-wifi.conf, ce script et SHA256SUMS (leurs
# empreintes, faites sur le serveur : nabz-wifi/README.md, « Installation »).
#
# Comment : comitup est désactivé et arrêté, pas désinstallé ; nabz-wifi.service est
# installé en /etc/systemd/system, activé et (re)démarré. Le nom du point d'accès reste le
# même : nabz-wifi reprend l'identifiant de comitup (/var/lib/comitup/comitup.json) à son
# premier démarrage. La configuration /etc/nabz-wifi.conf n'est jamais écrasée. Ce script est
# aussi installé en /opt/nabz/share/nabz-wifi/bascule.sh, pour un retour sans ces fichiers.
# Le retour désactive nabz-wifi et réactive comitup ; les fichiers de nabz-wifi restent, pour
# une autre bascule.
#
# Avec le paquet de nabz (nabz-upgrade, installer-paquet.sh), les fichiers sont déjà posés :
# binaire, unité, /etc/nabz-wifi.conf s'il manquait, et ce script en
# /opt/nabz/share/nabz-wifi/bascule.sh. La mise à jour ne bascule jamais d'elle-même ;
# « /opt/nabz/share/nabz-wifi/bascule.sh activer » fait la bascule seule, avec la même
# vérification.
#
# À blanc : RACINE=/tmp/essai SYSTEMCTL=… VERIFIER=… ./bascule.sh … agit sous RACINE, avec
# la commande SYSTEMCTL au lieu de systemctl et VERIFIER au lieu de « nabz-wifi check ».
set -eu
cd "$(dirname "$0")"
RACINE=${RACINE:-}
SYSTEMCTL=${SYSTEMCTL:-systemctl}
BINAIRE=$RACINE/opt/nabz/bin/nabz-wifi
VERIFIER=${VERIFIER:-$BINAIRE check}
UNITE=$RACINE/etc/systemd/system/nabz-wifi.service
CONF=$RACINE/etc/nabz-wifi.conf
SCRIPT=$RACINE/opt/nabz/share/nabz-wifi/bascule.sh

activee() {
  $SYSTEMCTL is-enabled --quiet "$1" 2>/dev/null
}

etat() {
  if activee nabz-wifi.service; then
    echo "Wi-Fi : nabz-wifi. Retour à comitup : ./bascule.sh retour"
  elif activee comitup.service; then
    echo "Wi-Fi : comitup. Bascule : ./bascule.sh installer (activer si le paquet l'a posé)"
  else
    echo "Wi-Fi : ni comitup ni nabz-wifi activé (NetworkManager seul)."
  fi
}

verifier() {
  [ -x "$BINAIRE" ] || install -D -m 755 nabz-wifi "$BINAIRE"
  $VERIFIER
}

installer() {
  for fichier in nabz-wifi nabz-wifi.service nabz-wifi.conf bascule.sh SHA256SUMS; do
    [ -f "$fichier" ] || {
      echo "nabz-wifi, nabz-wifi.service, nabz-wifi.conf, bascule.sh et SHA256SUMS doivent" \
        "être dans ce dossier." >&2
      exit 1
    }
  done
  # Les fichiers sont bien ceux du serveur.
  if ! sha256sum -c --quiet SHA256SUMS; then
    echo "Empreintes fausses (SHA256SUMS) : rien n'est installé." >&2
    exit 1
  fi
  install -D -m 755 nabz-wifi "$BINAIRE"
  # 600 : elle peut contenir ap_password.
  [ -f "$CONF" ] || install -D -m 600 nabz-wifi.conf "$CONF"
  verifier_ou_refuser
  install -D -m 755 bascule.sh "$SCRIPT"
  install -D -m 644 nabz-wifi.service "$UNITE"
  basculer
}

# La bascule seule, les fichiers posés par le paquet de nabz (ou par un installer précédent).
activer() {
  for fichier in "$BINAIRE" "$UNITE" "$CONF"; do
    [ -f "$fichier" ] || {
      echo "$fichier absent : ./bascule.sh installer, ou une mise à jour de nabz d'abord." >&2
      exit 1
    }
  done
  verifier_ou_refuser
  basculer
}

# Refuse (sauf FORCER=1) un lapin qui n'est pas client Wi-Fi : comitup reste en place.
verifier_ou_refuser() {
  if ! verifier; then
    if [ "${FORCER:-}" = 1 ]; then
      echo "Vérification en échec, bascule forcée (FORCER=1)." >&2
    else
      echo "Vérification en échec (pas connecté comme client Wi-Fi ?) :" \
        "comitup reste en place. FORCER=1 pour passer outre." >&2
      exit 1
    fi
  fi
}

# comitup arrêté et désactivé, nabz-wifi activé et (re)démarré.
basculer() {
  $SYSTEMCTL daemon-reload
  # comitup arrêté laisse le réseau tel quel ; son portail aussi, s'il tournait.
  $SYSTEMCTL disable --now comitup.service
  $SYSTEMCTL stop comitup-web.service || true
  # restart : une nouvelle version remplace celle qui tourne déjà.
  $SYSTEMCTL enable nabz-wifi.service
  $SYSTEMCTL restart nabz-wifi.service
  echo "nabz-wifi installé. Journal : journalctl -u nabz-wifi -f"
  echo "Retour : $SCRIPT retour"
}

retour() {
  # nabz-wifi arrêté : plus de portail ni de dnsmasq, nginx relancé, son point d'accès fermé
  # s'il était ouvert.
  $SYSTEMCTL disable --now nabz-wifi.service
  $SYSTEMCTL enable --now comitup.service
  echo "Retour à comitup fait (les fichiers de nabz-wifi restent, pour une autre bascule)."
}

case ${1:-etat} in
  etat) etat ;;
  verifier) verifier ;;
  installer) installer ;;
  activer) activer ;;
  retour) retour ;;
  *) sed -n '2,8p' "$0" >&2; exit 2 ;;
esac
