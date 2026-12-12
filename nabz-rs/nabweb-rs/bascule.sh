#!/bin/sh
# Bascule de l'interface web de Django vers nabweb-rs, et retour à Django (phase 4).
#
# À lancer en root sur le lapin, dans le dossier où ont été copiés nabweb-rs, nabweb.service,
# nabweb-password, nabweb-password.sudoers et ce script (comme pour nabz :
# docs/dev/deployer-a-la-main.md, « Déployer ») :
#
#   ./bascule.sh etat          quelle interface sert les pages
#   ./bascule.sh mot-de-passe  règle le mot de passe de l'interface (sans lui, elle reste fermée)
#   ./bascule.sh verifier      nabweb-rs check, sous l'utilisateur nabweb ; ne change rien
#   ./bascule.sh installer     installe nabweb-rs à la place de Django, avec l'outil du mot de
#                              passe et sa règle sudo (refuse sans mot de passe)
#   ./bascule.sh retour        revient à Django, en une commande
#
# Comment : l'unité de nabweb-rs est installée en /etc/systemd/system/nabweb.service, où elle
# masque celle de Django (/lib/systemd/system/nabweb.service, posée par l'install.sh de
# pynab). Le reste
# ne change pas : nginx, nabweb.socket (/run/nabweb.sock), l'utilisateur nabweb, les règles
# sudo, la base. S'y ajoute l'outil du changement de mot de passe (nabweb-password, en
# /usr/local/sbin, et sa règle /etc/sudoers.d/nabweb-password, vérifiée par visudo), que le
# retour laisse : Django ne s'en sert pas. Django reste installé : le retour retire seulement
# l'unité de /etc. Depuis, la mise à jour (nabz-upgrade) installe nabweb-rs et son unité, et
# retrait-python.sh retire Django : le retour à Django n'est possible qu'avant ce retrait.
#
# À blanc : RACINE=/tmp/essai SYSTEMCTL=echo EN_NABWEB= VISUDO=true ./bascule.sh … agit sous
# RACINE, affiche les commandes systemctl au lieu de les lancer, vérifie sans changer
# d'utilisateur et sans visudo.
set -eu
# Par ssh, le PATH de root n'a pas toujours /sbin et /usr/sbin (runuser).
export PATH=$PATH:/usr/sbin:/sbin
cd "$(dirname "$0")"
RACINE=${RACINE:-}
SYSTEMCTL=${SYSTEMCTL:-systemctl}
VISUDO=${VISUDO:-visudo}
# Commande qui lance la vérification sous l'utilisateur de l'interface.
EN_NABWEB=${EN_NABWEB-runuser -u nabweb --}
BINAIRE=$RACINE/opt/nabz/bin/nabweb-rs
UNITE=$RACINE/etc/systemd/system/nabweb.service
MOT_DE_PASSE=$RACINE/etc/pynab/nabweb-password
OUTIL=$RACINE/usr/local/sbin/nabweb-password
REGLE=$RACINE/etc/sudoers.d/nabweb-password

etat() {
  if [ -f "$UNITE" ]; then
    echo "Interface : nabweb-rs ($UNITE). Retour à Django : ./bascule.sh retour"
  else
    echo "Interface : Django. Bascule : ./bascule.sh installer"
  fi
}

mot_de_passe() {
  [ -x "$BINAIRE" ] || install -D -m 755 nabweb-rs "$BINAIRE"
  NABWEB_PASSWORD_FILE=$MOT_DE_PASSE "$BINAIRE" password
}

verifier() {
  [ -x "$BINAIRE" ] || install -D -m 755 nabweb-rs "$BINAIRE"
  # Sous nabweb : les droits de lecture (clé, mot de passe) et les règles sudo sont les siens.
  NABWEB_PASSWORD_FILE=$MOT_DE_PASSE $EN_NABWEB "$BINAIRE" check
}

# L'outil du changement de mot de passe et sa règle sudo (avant la vérification, qui la teste).
installer_outil() {
  install -D -m 755 -o root -g root nabweb-password "$OUTIL"
  if ! $VISUDO -c -q -f nabweb-password.sudoers; then
    echo "nabweb-password.sudoers refusé par visudo : règle non installée." >&2
    exit 1
  fi
  install -D -m 440 -o root -g root nabweb-password.sudoers "$REGLE"
}

installer() {
  for fichier in nabweb-rs nabweb.service nabweb-password nabweb-password.sudoers; do
    [ -f "$fichier" ] || {
      echo "nabweb-rs, nabweb.service, nabweb-password et nabweb-password.sudoers doivent être dans ce dossier." >&2
      exit 1
    }
  done
  install -D -m 755 nabweb-rs "$BINAIRE"
  if [ ! -s "$MOT_DE_PASSE" ]; then
    echo "Aucun mot de passe : l'interface serait fermée. Choisissez-le d'abord :" >&2
    echo "  ./bascule.sh mot-de-passe" >&2
    exit 1
  fi
  installer_outil
  if ! verifier; then
    if [ "${FORCER:-}" = 1 ]; then
      echo "Vérification en échec, bascule forcée (FORCER=1)." >&2
    else
      echo "Vérification en échec : rien n'est changé (FORCER=1 pour passer outre)." >&2
      exit 1
    fi
  fi
  install -D -m 644 nabweb.service "$UNITE"
  $SYSTEMCTL daemon-reload
  # La prochaine requête démarre nabweb-rs (nabweb.socket).
  $SYSTEMCTL stop nabweb.service
  echo "nabweb-rs installé. Journal : journalctl -u nabweb -f ; retour : ./bascule.sh retour"
}

retour() {
  rm -f "$UNITE"
  $SYSTEMCTL daemon-reload
  # La prochaine requête démarre Django (l'unité de /lib).
  $SYSTEMCTL stop nabweb.service
  echo "Retour à Django fait (nabweb-rs et son mot de passe restent, pour une autre bascule)."
}

case ${1:-etat} in
  etat) etat ;;
  mot-de-passe) mot_de_passe ;;
  verifier) verifier ;;
  installer) installer ;;
  retour) retour ;;
  *) sed -n '2,13p' "$0" >&2; exit 2 ;;
esac
