#!/bin/sh
# Le premier démarrage, vu de l'extérieur (nabz-suivi-installation.service), pour qui n'a ni
# écran ni SSH : tant que DietPi s'installe (après le Wi-Fi, mise à jour et paquets : 15 à
# 20 minutes aux essais réels), le lapin joue une animation toutes les 30 s ; à la fin,
# il dit bonjour (son et nez vert), une seule fois. L'adresse de l'interface (http://nabaztag-<nnn>.local/) est donnée par
# le portail du point d'accès, juste avant.
#
# Un seul redémarrage, à la fin de l'installation, et une seule fois (marque
# /var/lib/nabz/redemarrage-fait) : s'il faut prendre un nouveau noyau installé pendant ce
# démarrage (dietpi-update, apt ; les pilotes ont été compilés pour lui par le crochet
# nabz-pilotes), ou le pilote du lecteur NFC que nabboot a changé pendant l'installation
# (/var/lib/nabz/redemarrage-differe) ; l'annonce vient au démarrage suivant. Un depmod du noyau
# en cours pendant l'installation passe aussi pour un nouveau noyau : un redémarrage de trop,
# accepté (il reste unique).
#
# dietpi-login abandonne (réseau perdu, dpkg interrompu…) : sa question attendrait pour toujours
# sur tty1 ; ce script le voit (/tmp/.dietpi-login_firstrun_setup_err) et lance
# nabz-attente-reseau --relancer (réparer, attendre le réseau, relancer). Après trop de reprises
# (/var/lib/nabz/installation-en-echec), un signe d'échec remplace l'animation : nez rouge et
# petit son toutes les 30 s (le nez rouge seul, c'est le point d'accès de nabz-wifi). Le réseau
# choisi n'a pas Internet (/run/nabz-sans-internet, posé par nabz-attente-reseau, qui rouvre le
# point d'accès) : nez orange et petit son toutes les 30 s, jusqu'à un réseau qui marche.
#
# Pendant l'installation de DietPi, nabboot fait battre la LED système du Pi (ACT, heartbeat) :
# un signe de vie dès les premières minutes, avant le point d'accès. Ce script l'éteint à la fin
# de l'installation, comme nabboot le fait aux démarrages suivants.
#
# La marque /var/lib/nabz/installation-annoncee arrête le service ensuite. Elle n'est posée
# qu'une fois le bonjour accepté par nabd ({"status":"ok"} : nabzctl send réussit) : à la fin de
# l'installation, nabd-rs peut encore démarrer (son unité est prête avant lui, essai réel : le
# bonjour partait une seconde trop tôt et n'était jamais rejoué). L'annonce est donc retentée
# toutes les 5 s pendant 2 min ; sans réponse, le script échoue sans poser la marque, et systemd
# le relance (Restart=on-failure).
#
# Essai à blanc (test-attente-reseau.sh) : hors d'une copie installée (/usr, /opt,
# /etc), NABZ_ESSAI_RACINE préfixe les chemins et NABZ_ESSAI_PATH passe en tête du PATH
# (faux nabzctl, systemctl).
set -eu
PATH=/opt/nabz/bin:/usr/local/sbin:/usr/sbin:/sbin:/usr/local/bin:/usr/bin:/bin
case $0 in /usr/* | /opt/* | /etc/*) RACINE="" ;; *) RACINE=${NABZ_ESSAI_RACINE:-} PATH=${NABZ_ESSAI_PATH:+$NABZ_ESSAI_PATH:}$PATH ;; esac
export PATH
ETAPE=$RACINE/boot/dietpi/.install_stage
# Présent tant que dietpi-login fait le premier démarrage (DietPi v10.9.3, dietpi-login).
DIETPI_LOGIN=$RACINE/tmp/.dietpi-login_firstrun_setup.pid
# Posé par dietpi-login quand il abandonne (Prompt_on_Failure), avant sa question.
ECHEC_DIETPI=$RACINE/tmp/.dietpi-login_firstrun_setup_err
EN_ECHEC=$RACINE/var/lib/nabz/installation-en-echec
ANNONCE=$RACINE/var/lib/nabz/installation-annoncee
DIFFERE=$RACINE/var/lib/nabz/redemarrage-differe
REDEMARRE=$RACINE/var/lib/nabz/redemarrage-fait
MODULES=$RACINE/lib/modules
# La LED système du Pi : ACT depuis le noyau 6 (seul noyau de l'image).
LED_SYSTEME=$RACINE/sys/class/leds/ACT
TRAVAIL=$RACINE/run/nabz-suivi-installation
# Posé par nabz-attente-reseau quand le réseau est là : avant, c'est le point d'accès (nez de
# nabz-wifi), pas l'installation.
RESEAU_LA=$RACINE/run/nabz-reseau-la
SANS_INTERNET=$RACINE/run/nabz-sans-internet
PAUSE=${NABZ_ESSAI_PAUSE:-30}
# L'annonce de la fin : essais, et pause entre deux.
ESSAIS_ANNONCE=${NABZ_ESSAI_ESSAIS_ANNONCE:-24}
PAUSE_ANNONCE=${NABZ_ESSAI_PAUSE_ANNONCE:-5}

mkdir -p "$TRAVAIL"
# Le début de ce démarrage, pour voir un noyau installé depuis.
[ -e "$TRAVAIL/debut" ] || : > "$TRAVAIL/debut"

# Un paquet à nabd (protocole de nabd, par nabzctl send) ; code 0 seulement si nabd l'a accepté
# ({"status":"ok"}).
envoyer() { # PAQUET
  printf '%s\n' "$1" > "$TRAVAIL/paquet.json"
  nabzctl --timeout 60 send "$TRAVAIL/paquet.json" >/dev/null 2>&1
}

# Un noyau installé depuis le début de ce démarrage (un dossier de /lib/modules plus récent).
nouveau_noyau() {
  [ -n "$(find "$MODULES" -mindepth 1 -maxdepth 1 -newer "$TRAVAIL/debut" 2>/dev/null)" ]
}

while :; do
  etape=$(tr -d '\r' 2>/dev/null < "$ETAPE" || echo absente)
  # DietPi installé : étape 2 (dietpi-login sorti), ou pas d'étape du tout (pas DietPi).
  if { [ "$etape" = 2 ] || [ "$etape" = absente ]; } && [ ! -e "$DIETPI_LOGIN" ]; then
    break
  fi
  case $etape in
    0 | 1)
      if [ -e "$ECHEC_DIETPI" ]; then
        echo "dietpi-login a abandonné : reprise"
        nabz-attente-reseau --relancer || echo "reprise en échec" >&2
      elif [ -e "$EN_ECHEC" ]; then
        # Un nabd absent n'est pas une erreur : le signe suivant viendra.
        envoyer '{"type":"command","request_id":"installation","sequence":[{"audio":["nabd/abort.wav"],"choreography":"nabd/rouge.chor"}]}' || true
      elif [ -e "$SANS_INTERNET" ]; then
        envoyer '{"type":"command","request_id":"installation","sequence":[{"audio":["nabd/abort.wav"],"choreography":"nabd/orange.chor"}]}' || true
      elif [ -e "$RESEAU_LA" ]; then
        envoyer '{"type":"command","request_id":"installation","sequence":[{"choreography":"nabd/streaming/1.chor"}]}' || true
      fi
      ;;
  esac
  sleep "$PAUSE"
done

# La LED système éteinte (un échec n'empêche rien : elle s'éteindra au prochain démarrage).
{ echo none > "$LED_SYSTEME/trigger" && echo 0 > "$LED_SYSTEME/brightness"; } 2>/dev/null ||
  echo "LED système pas éteinte" >&2

if [ ! -e "$REDEMARRE" ] && { [ -e "$DIFFERE" ] || nouveau_noyau; }; then
  echo "installation finie : redémarrage (nouveau noyau, ou pilote du lecteur NFC changé)"
  mkdir -p "$(dirname "$REDEMARRE")"
  : > "$REDEMARRE"
  sync
  # systemctl reboot passe par logind, que DietPi peut laisser en panne à la fin de son
  # installation (essai réel : « login1 … File exists ») : alors le même arrêt propre,
  # demandé directement à systemd.
  systemctl reboot || systemctl start reboot.target --job-mode=replace-irreversibly --no-block
  exit 0
fi
echo "installation finie : annonce"
essai=1
until envoyer '{"type":"command","request_id":"fin","sequence":[{"audio":["wakeup/Bonjour.mp3;nabd/abort.wav"],"choreography":"nabd/vert.chor"}]}'; do
  if [ "$essai" -ge "$ESSAIS_ANNONCE" ]; then
    echo "nabd n'a pas accepté le bonjour après $essai essais : nouvel essai au lancement suivant" >&2
    exit 1
  fi
  essai=$((essai + 1))
  sleep "$PAUSE_ANNONCE"
done
echo "bonjour accepté par nabd (essai $essai)"
mkdir -p "$(dirname "$ANNONCE")"
date -u +%Y-%m-%dT%H:%M:%SZ > "$ANNONCE"
sync
