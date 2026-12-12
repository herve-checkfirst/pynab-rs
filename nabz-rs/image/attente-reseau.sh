#!/bin/sh
# Le premier démarrage de DietPi, sans écran ni clavier : sa suite attend le Wi-Fi, et reprend
# toute seule après une panne ou une coupure de courant.
#
#   nabz-attente-reseau             au démarrage (nabz-attente-reseau.service, avant l'autologin
#                                   de tty1) : réparer, puis attendre le réseau
#   nabz-attente-reseau --relancer  pendant le démarrage (nabz-suivi-installation, quand
#                                   dietpi-login a abandonné) : réparer, attendre le réseau,
#                                   puis relancer dietpi-login sur tty1
#
# Dans l'image, DietPi ne touche pas au réseau : c'est nabz-wifi qui ouvre le point d'accès
# Nabaztag-<nnn>, puis connecte le lapin à la box choisie sur le portail. La suite de DietPi
# (dietpi-update, dietpi-software) a besoin d'Internet, et n'est lancée que par l'autologin
# root de tty1 (dietpi-login, DietPi v10.9.3) : ce service passe avant lui et ne rend la main
# qu'une fois le réseau là. Aucun fichier de DietPi n'est modifié.
#
# Seulement pendant le premier démarrage de DietPi (/boot/dietpi/.install_stage à 0 ou 1) ;
# sinon, sortie immédiate.
#
# Réparer : quand dietpi-login échoue (réseau perdu, dpkg interrompu par une coupure de
# courant : « dpkg was interrupted »), il abandonne (Prompt_on_Failure, dietpi-login lignes 94
# à 134) : AUTO_SETUP_AUTOMATED=0 dans /boot/dietpi.txt, autologin retiré, puis une question
# sur tty1, qui attendrait pour toujours sans écran. Ce script remet ce que dietpi-firstboot
# avait posé (dietpi-firstboot.bash, lignes 175 à 189), retire les marques de dietpi-login dans
# /tmp, finit le travail de dpkg (dpkg --configure -a, puis apt-get -f install une fois le
# réseau là) ; l'étape (0 ou 1) n'est pas touchée : DietPi reprend où il en était. --relancer
# tue ensuite la session de tty1 (la question) : getty la relance, avec l'autologin.
#
# Chaque reprise est comptée (/var/lib/nabz/reprises-dietpi) : au-delà de REPRISES_MAX, la
# marque /var/lib/nabz/installation-en-echec fait montrer un signe d'échec par
# nabz-suivi-installation (les reprises continuent).
#
# Un réseau sans Internet (une box sans abonnement, un réseau public qui demande une
# connexion) : le lapin y est connecté (une route par défaut), mais le ping n'aboutit jamais.
# Au bout de SANS_INTERNET_ESSAIS essais ainsi (3 minutes environ), sa connexion est oubliée
# (nmcli connection delete) et son nom écrit dans /run/nabz-sans-internet : nabz-wifi, qui ne
# connaît plus de réseau en vue, rouvre son point d'accès, et son portail dit pourquoi ;
# nabz-suivi-installation montre un nez orange et un petit son. La marque part dès que le
# ping aboutit.
#
# Essai à blanc (test-attente-reseau.sh) : hors d'une copie installée (/usr, /opt,
# /etc), NABZ_ESSAI_RACINE préfixe les chemins et NABZ_ESSAI_PATH passe en tête du PATH
# (faux ping, ip, nmcli, systemctl, dpkg, apt-get, pkill).
set -eu
PATH=/usr/local/sbin:/usr/sbin:/sbin:/usr/local/bin:/usr/bin:/bin
case $0 in /usr/* | /opt/* | /etc/*) RACINE="" ;; *) RACINE=${NABZ_ESSAI_RACINE:-} PATH=${NABZ_ESSAI_PATH:+$NABZ_ESSAI_PATH:}$PATH ;; esac
export PATH
DIETPI_TXT=$RACINE/boot/dietpi.txt
ETAPE=$RACINE/boot/dietpi/.install_stage
AUTOLOGIN=$RACINE/etc/systemd/system/getty@tty1.service.d/dietpi-autologin.conf
# Les marques de dietpi-login (FP_DIETPI_FIRSTRUNSETUP_ERR et _PID, dietpi-login ligne 21).
ECHEC_DIETPI=$RACINE/tmp/.dietpi-login_firstrun_setup_err
PID_DIETPI=$RACINE/tmp/.dietpi-login_firstrun_setup.pid
REPRISES=$RACINE/var/lib/nabz/reprises-dietpi
EN_ECHEC=$RACINE/var/lib/nabz/installation-en-echec
REPRISES_MAX=10
SANS_INTERNET=$RACINE/run/nabz-sans-internet
SANS_INTERNET_ESSAIS=18
# Entre deux essais du ping.
PAUSE=${NABZ_ESSAI_PAUSE:-10}
# Ni question de dpkg ni d'apt (fichiers de configuration : ceux en place gardés).
export DEBIAN_FRONTEND=noninteractive
DPKG_OPTIONS="--force-confdef --force-confold"

relancer=0
if [ "${1:-}" = --relancer ]; then relancer=1; fi

etape=$(tr -d '\r' 2>/dev/null < "$ETAPE" || echo absente)
case $etape in
  0 | 1) ;;
  *) exit 0 ;;
esac

# Un abandon de dietpi-login (ce démarrage ou un précédent) ?
abandon=0
if [ $relancer -eq 1 ] || [ -e "$ECHEC_DIETPI" ] ||
  ! grep -q '^[[:blank:]]*AUTO_SETUP_AUTOMATED=1' "$DIETPI_TXT" || [ ! -f "$AUTOLOGIN" ]; then
  abandon=1
fi

if [ $abandon -eq 1 ]; then
  # Le compteur lu chiffres seulement (fichier vide, abîmé, fin de ligne Windows : 0).
  n=$(tr -cd '0-9' 2>/dev/null < "$REPRISES" | cut -c1-6 | sed 's/^0*//')
  n=$((${n:-0} + 1))
  mkdir -p "$(dirname "$REPRISES")"
  echo "$n" > "$REPRISES"
  echo "premier démarrage de DietPi interrompu (étape $etape) : reprise automatique n° $n"
  if [ "$n" -gt "$REPRISES_MAX" ]; then : > "$EN_ECHEC"; fi
  # La ligne remise, ou ajoutée (dietpi.txt absent compris).
  if grep -q '^[[:blank:]]*AUTO_SETUP_AUTOMATED=' "$DIETPI_TXT" 2>/dev/null; then
    sed -i 's/^[[:blank:]]*AUTO_SETUP_AUTOMATED=.*/AUTO_SETUP_AUTOMATED=1/' "$DIETPI_TXT"
  else
    echo 'AUTO_SETUP_AUTOMATED=1' >> "$DIETPI_TXT"
  fi
  mkdir -p "$(dirname "$AUTOLOGIN")"
  cat > "$AUTOLOGIN" <<'FIN'
[Service]
ExecStart=
ExecStart=-/sbin/agetty -a root -J %I $TERM
FIN
  sync
  systemctl daemon-reload
fi

# dpkg interrompu par une coupure (rien à faire sinon : la commande ne change rien).
# shellcheck disable=SC2086 # les options, mot à mot
dpkg $DPKG_OPTIONS --configure -a || echo "dpkg --configure -a en échec" >&2

# L'adresse que DietPi lui-même essaie (G_CHECK_NET, dietpi-globals) ; une adresse IPv4
# seulement, sinon celle de DietPi par défaut.
adresse=$(sed -n '/^[[:blank:]]*CONFIG_CHECK_CONNECTION_IP=/{s/^[^=]*=//p;q}' "$DIETPI_TXT" \
  2>/dev/null | tr -d '\r')
case $adresse in
  '' | *[!0-9.]*) adresse=9.9.9.9 ;;
esac

# Oublie la connexion Wi-Fi active, faute d'Internet (voir l'en-tête) ; son nom pour le portail.
oublier_le_reseau() {
  # « UUID:TYPE:NOM » (nmcli -t : les « : » du nom échappés en « \: »).
  active=$(nmcli -t -f UUID,TYPE,NAME connection show --active 2>/dev/null |
    grep -m 1 '^[^:]*:802-11-wireless:') || return 0
  nom=$(printf '%s\n' "$active" | cut -d: -f3- | sed 's/\\:/:/g')
  echo "connecté à $nom, mais pas d'Internet : réseau oublié, retour au point d'accès"
  printf '%s\n' "$nom" > "$SANS_INTERNET"
  nmcli connection delete uuid "${active%%:*}" >/dev/null ||
    echo "connexion à $nom pas oubliée" >&2
}

echo "premier démarrage de DietPi (étape $etape) : attente du réseau ($adresse)"
n=0 connecte=0
until ping -c 1 -W 5 -- "$adresse" >/dev/null 2>&1; do
  n=$((n + 1))
  # Une ligne par minute environ dans le journal, pas une par essai.
  if [ $((n % 6)) -eq 0 ]; then echo "toujours pas de réseau (Wi-Fi : voir nabz-wifi)"; fi
  # Connecté (une route par défaut : pas le point d'accès), sans Internet.
  if [ -n "$(ip -4 route show default 2>/dev/null)" ]; then
    connecte=$((connecte + 1))
  else
    connecte=0
  fi
  if [ $connecte -ge $SANS_INTERNET_ESSAIS ]; then
    oublier_le_reseau
    connecte=0
  fi
  sleep "$PAUSE"
done
rm -f "$SANS_INTERNET"
if [ $abandon -eq 1 ]; then
  # Les dépendances qu'un apt interrompu a laissées.
  # shellcheck disable=SC2046 # les options, mot à mot
  apt-get -y $(for o in $DPKG_OPTIONS; do printf -- '-o Dpkg::Options::=%s ' "$o"; done) \
    -f install || echo "apt-get -f install en échec" >&2
fi
rm -f "$ECHEC_DIETPI" "$PID_DIETPI"
echo "réseau là : DietPi reprend son premier démarrage (dietpi-login sur tty1)"
# Pour nabz-suivi-installation : l'installation commence.
: > "$RACINE/run/nabz-reseau-la"
if [ $relancer -eq 1 ]; then
  # La question de dietpi-login et sa session : getty relance tty1, avec l'autologin.
  pkill -KILL -t tty1 || true
fi
