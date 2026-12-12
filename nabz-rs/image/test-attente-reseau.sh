#!/bin/sh
# Essai à blanc d'attente-reseau.sh (nabz-attente-reseau), sans systemd ni réseau : racine
# factice, faux ping (réussit au N-ième essai) et faux systemctl (note ses appels).
#
#   nabz-rs/image/test-attente-reseau.sh
set -eu
ici=$(cd "$(dirname "$0")" && pwd)
t=$(mktemp -d)
trap 'rm -rf "$t"' EXIT
echecs=0
ok() { echo "ok : $1"; }
ko() {
  echo "ÉCHEC : $1" >&2
  echecs=$((echecs + 1))
}

mkdir -p "$t/outils"
cat > "$t/outils/ping" <<'FIN'
#!/bin/sh
# Réussit à partir de l'essai $PING_OK ; note l'adresse.
n=$(($(cat "$ESSAI/pings" 2>/dev/null || echo 0) + 1))
echo "$n" > "$ESSAI/pings"
for a in "$@"; do last=$a; done
echo "$last" > "$ESSAI/adresse"
[ "$n" -ge "$PING_OK" ]
FIN
cat > "$t/outils/systemctl" <<'FIN'
#!/bin/sh
echo "$*" >> "$ESSAI/systemctl"
# logind en panne (fin d'installation de DietPi) si $ESSAI/logind-en-panne existe.
[ "$1" != reboot ] || [ ! -e "$ESSAI/logind-en-panne" ]
FIN
# Une route par défaut (le lapin connecté à une box) si $ESSAI/route existe.
cat > "$t/outils/ip" <<'FIN'
#!/bin/sh
[ ! -e "$ESSAI/route" ] || echo "default via 192.0.2.1 dev wlan0"
FIN
# La connexion active « Box:Maison » ; delete note si la marque sans Internet est déjà là.
cat > "$t/outils/nmcli" <<'FIN'
#!/bin/sh
case $* in
  *--active*) echo '0b9f-uuid:802-11-wireless:Box\:Maison' ;;
  'connection delete uuid '*)
    echo "delete $4 $(cat "$NABZ_ESSAI_RACINE/run/nabz-sans-internet")" >> "$ESSAI/nmcli" ;;
esac
FIN
chmod 755 "$t/outils/ip" "$t/outils/nmcli"
# shellcheck disable=SC2016 # développé par le faux outil
for outil in dpkg apt-get pkill; do
  printf '#!/bin/sh\necho "%s $*" >> "$ESSAI/appels"\n' "$outil" > "$t/outils/$outil"
done
chmod 755 "$t/outils/ping" "$t/outils/systemctl" "$t/outils/dpkg" "$t/outils/apt-get" \
  "$t/outils/pkill"

# Une racine : ETAPE, contenu de dietpi.txt, autologin présent (1) ou non (0).
racine() {
  r=$t/r
  rm -rf "$r" "$t/pings" "$t/adresse" "$t/systemctl" "$t/appels" "$t/route" "$t/nmcli"
  mkdir -p "$r/boot/dietpi" "$r/etc/systemd/system/getty@tty1.service.d" "$r/run" "$r/tmp"
  echo "$1" > "$r/boot/dietpi/.install_stage"
  printf '%s\n' "$2" > "$r/boot/dietpi.txt"
  if [ "$3" = 1 ]; then : > "$r/etc/systemd/system/getty@tty1.service.d/dietpi-autologin.conf"; fi
}
lance() { # PING_OK
  NABZ_ESSAI_RACINE=$t/r NABZ_ESSAI_PATH=$t/outils NABZ_ESSAI_PAUSE=0 ESSAI=$t \
    PING_OK=$1 sh "$ici/attente-reseau.sh"
}

# DietPi installé : rien, pas de ping.
racine 2 'AUTO_SETUP_AUTOMATED=0' 0
lance 1 > /dev/null
if [ ! -e "$t/pings" ] && [ ! -e "$t/systemctl" ]; then ok "étape 2 : sortie immédiate"; else
  ko "étape 2 : sortie immédiate"
fi
racine -1 'AUTO_SETUP_AUTOMATED=1' 1
lance 1 > /dev/null
if [ ! -e "$t/pings" ]; then ok "étape -1 : sortie immédiate"; else ko "étape -1"; fi

# Étape 0, tout en place : attend le réseau (3 essais), sans réparer.
racine 0 'AUTO_SETUP_AUTOMATED=1
CONFIG_CHECK_CONNECTION_IP=192.0.2.7' 1
lance 3 > /dev/null
if [ "$(cat "$t/pings")" = 3 ]; then ok "étape 0 : attend le réseau"; else ko "étape 0 : attente"; fi
if [ -e "$t/r/run/nabz-reseau-la" ]; then ok "réseau là : noté"; else ko "réseau là : noté"; fi
if [ "$(cat "$t/adresse")" = 192.0.2.7 ]; then ok "adresse de dietpi.txt"; else ko "adresse"; fi
if [ ! -e "$t/systemctl" ]; then ok "rien à réparer"; else ko "réparation inutile"; fi
if grep -q 'dpkg .*--configure -a' "$t/appels" && ! grep -q apt-get "$t/appels"; then
  ok "dpkg --configure -a à chaque démarrage, pas d apt"
else ko "dpkg --configure -a"; fi

# Étape 1 après Prompt_on_Failure : AUTOMATED=0, autologin retiré → remis, daemon-reload.
racine 1 'AUTO_SETUP_AUTOMATED=0
CONFIG_CHECK_CONNECTION_IP=9.9.9.9; reboot' 0
lance 1 > /dev/null
if grep -qx 'AUTO_SETUP_AUTOMATED=1' "$t/r/boot/dietpi.txt" &&
  ! grep -q 'AUTOMATED=0' "$t/r/boot/dietpi.txt"; then ok "AUTOMATED remis à 1"; else
  ko "AUTOMATED remis à 1"
fi
if grep -q -- '-a root' "$t/r/etc/systemd/system/getty@tty1.service.d/dietpi-autologin.conf"; then
  ok "autologin remis"
else ko "autologin remis"; fi
if grep -qx daemon-reload "$t/systemctl"; then ok "daemon-reload"; else ko "daemon-reload"; fi
if [ "$(cat "$t/adresse")" = 9.9.9.9 ]; then ok "adresse invalide : 9.9.9.9"; else
  ko "adresse invalide"
fi

if grep -q 'apt-get .*-f install' "$t/appels" && [ "$(cat "$t/r/var/lib/nabz/reprises-dietpi")" = 1 ]; then
  ok "reprise : apt-get -f install, comptée"
else ko "reprise : apt, compte"; fi

# Le compteur de reprises abîmé (vide, lettres, fin de ligne Windows, zéros en tête) : lu
# chiffres seulement.
for compteur in '' abc '3\r' 08; do
  racine 0 'AUTO_SETUP_AUTOMATED=0' 1
  mkdir -p "$t/r/var/lib/nabz"
  printf %b "$compteur" > "$t/r/var/lib/nabz/reprises-dietpi"
  attendu=$(($(printf %b "$compteur" | tr -cd 0-9 | sed 's/^0*//') + 1))
  if lance 1 > /dev/null 2>&1 && [ "$(cat "$t/r/var/lib/nabz/reprises-dietpi")" = "$attendu" ]; then
    ok "compteur de reprises « $compteur » : $attendu"
  else ko "compteur de reprises « $compteur »"; fi
done

# dietpi.txt absent à l'étape 0 : la ligne AUTOMATED posée, l'attente se fait.
racine 0 'x' 1
rm "$t/r/boot/dietpi.txt"
if lance 1 > /dev/null 2>&1 && grep -qx 'AUTO_SETUP_AUTOMATED=1' "$t/r/boot/dietpi.txt" &&
  [ -e "$t/r/run/nabz-reseau-la" ]; then
  ok "dietpi.txt absent : AUTOMATED posé, réseau attendu"
else ko "dietpi.txt absent"; fi

# Connecté à une box sans Internet : au 18e essai raté, la connexion oubliée (par son UUID), son
# nom écrit pour le portail ; une fois Internet là, la marque retirée.
racine 0 'AUTO_SETUP_AUTOMATED=1' 1
: > "$t/route"
lance 25 > "$t/sortie"
if [ "$(cat "$t/nmcli")" = "delete 0b9f-uuid Box:Maison" ] && grep -q "pas d'Internet" "$t/sortie" &&
  [ ! -e "$t/r/run/nabz-sans-internet" ] && [ -e "$t/r/run/nabz-reseau-la" ]; then
  ok "sans Internet : réseau oublié, nom pour le portail, marque retirée ensuite"
else ko "sans Internet"; fi
racine 0 'AUTO_SETUP_AUTOMATED=1' 1
lance 25 > /dev/null
if [ ! -e "$t/nmcli" ]; then ok "point d'accès (pas de route) : rien d'oublié"; else
  ko "point d'accès : rien d'oublié"
fi
racine 0 'AUTO_SETUP_AUTOMATED=1' 1
: > "$t/route"
lance 10 > /dev/null
if [ ! -e "$t/nmcli" ]; then ok "Internet au 10e essai : rien d'oublié"; else
  ko "Internet au 10e essai"
fi

# --relancer (dietpi-login a abandonné ce démarrage-ci) : marques retirées, tty1 relancé ; au-delà
# de 10 reprises, la marque d'échec.
racine 1 'AUTO_SETUP_AUTOMATED=0' 0
: > "$t/r/tmp/.dietpi-login_firstrun_setup_err"
: > "$t/r/tmp/.dietpi-login_firstrun_setup.pid"
mkdir -p "$t/r/var/lib/nabz" && echo 10 > "$t/r/var/lib/nabz/reprises-dietpi"
NABZ_ESSAI_RACINE=$t/r NABZ_ESSAI_PATH=$t/outils NABZ_ESSAI_PAUSE=0 ESSAI=$t PING_OK=1 \
  sh "$ici/attente-reseau.sh" --relancer > /dev/null
if [ ! -e "$t/r/tmp/.dietpi-login_firstrun_setup_err" ] && [ ! -e "$t/r/tmp/.dietpi-login_firstrun_setup.pid" ] &&
  grep -qx 'pkill -KILL -t tty1' "$t/appels" && grep -qx 'AUTO_SETUP_AUTOMATED=1' "$t/r/boot/dietpi.txt"; then
  ok "--relancer : marques retirées, tty1 relancé, AUTOMATED=1"
else ko "--relancer"; fi
if [ -e "$t/r/var/lib/nabz/installation-en-echec" ]; then ok "11e reprise : marque d échec"; else
  ko "marque d échec"
fi

# Ligne AUTOMATED absente : ajoutée.
racine 0 'AUTO_SETUP_GLOBAL_PASSWORD=x' 1
lance 1 > /dev/null
if grep -qx 'AUTO_SETUP_AUTOMATED=1' "$t/r/boot/dietpi.txt"; then ok "AUTOMATED ajouté"; else
  ko "AUTOMATED ajouté"
fi

# suivi-installation.sh : faux nabzctl (note les paquets) et systemctl.
# NABD_REFUS=N : les N premiers envois échouent (nabd pas encore prêt), compte dans $ESSAI/refus.
cat > "$t/outils/nabzctl" <<'FIN'
#!/bin/sh
refus=$(cat "$ESSAI/refus" 2>/dev/null || echo 0)
if [ "$refus" -lt "${NABD_REFUS:-0}" ]; then
  echo $((refus + 1)) > "$ESSAI/refus"
  exit 1
fi
cat "$4" >> "$ESSAI/nabd"
FIN
chmod 755 "$t/outils/nabzctl"
suivi() {
  NABZ_ESSAI_RACINE=$t/r NABZ_ESSAI_PATH=$t/outils NABZ_ESSAI_PAUSE=0 \
    NABZ_ESSAI_PAUSE_ANNONCE=0 NABZ_ESSAI_ESSAIS_ANNONCE=3 ESSAI=$t \
    sh "$ici/suivi-installation.sh"
}
suivi_racine() {
  rm -rf "$t/r" "$t/nabd" "$t/systemctl" "$t/refus"
  mkdir -p "$t/r/boot/dietpi" "$t/r/run" "$t/r/lib/modules/6.18.60" "$t/r/tmp" "$t/r/var/lib/nabz"
  echo 2 > "$t/r/boot/dietpi/.install_stage"
}
suivi_racine
suivi > /dev/null
if grep -q Bonjour "$t/nabd" && [ -s "$t/r/var/lib/nabz/installation-annoncee" ]; then
  ok "suivi : fin annoncée, marque"
else ko "suivi : fin annoncée"; fi
# La LED système, qui battait pendant l'installation (nabboot), éteinte à la fin ; sans elle
# (pas de /sys), l'annonce se fait quand même.
suivi_racine
mkdir -p "$t/r/sys/class/leds/ACT"
echo heartbeat > "$t/r/sys/class/leds/ACT/trigger"
suivi > /dev/null 2>&1
if [ "$(cat "$t/r/sys/class/leds/ACT/trigger")" = none ] &&
  [ "$(cat "$t/r/sys/class/leds/ACT/brightness")" = 0 ] && grep -q Bonjour "$t/nabd"; then
  ok "suivi : LED système éteinte à la fin"
else ko "suivi : LED système"; fi
suivi_racine
suivi > "$t/sortie" 2>&1
if grep -q "LED système pas éteinte" "$t/sortie" && grep -q Bonjour "$t/nabd"; then
  ok "suivi : sans LED système, annonce quand même"
else ko "suivi : sans LED système"; fi
# nabd pas encore prêt (essai réel : le bonjour partait une seconde avant lui) : réessais, puis
# la marque, seulement une fois le bonjour accepté.
suivi_racine
NABD_REFUS=2 suivi > /dev/null
if grep -q Bonjour "$t/nabd" && [ -s "$t/r/var/lib/nabz/installation-annoncee" ]; then
  ok "suivi : nabd prêt au 3e essai, bonjour puis marque"
else ko "suivi : bonjour réessayé"; fi
suivi_racine
if NABD_REFUS=5 suivi > /dev/null 2>&1; then
  ko "suivi : nabd absent, le script devait échouer"
elif [ ! -e "$t/nabd" ] && [ ! -e "$t/r/var/lib/nabz/installation-annoncee" ]; then
  ok "suivi : nabd jamais prêt, échec sans marque (systemd relance)"
else ko "suivi : nabd absent, marque posée quand même"; fi
# Pas DietPi (pas d'étape) : installé, annonce.
suivi_racine
rm "$t/r/boot/dietpi/.install_stage"
suivi > /dev/null
if grep -q Bonjour "$t/nabd"; then ok "suivi : sans étape de DietPi, installé, annonce"; else
  ko "suivi : sans étape de DietPi"
fi
# Le pilote du lecteur NFC changé par nabboot pendant l'installation : le redémarrage de la fin,
# une fois ; puis annonce.
suivi_racine
: > "$t/r/var/lib/nabz/redemarrage-differe"
suivi > /dev/null
if grep -qx reboot "$t/systemctl" && [ ! -e "$t/nabd" ] &&
  [ ! -e "$t/r/var/lib/nabz/installation-annoncee" ]; then
  ok "suivi : redémarrage reporté par nabboot, fait à la fin"
else ko "suivi : redémarrage reporté"; fi
rm -f "$t/systemctl"
suivi > /dev/null
if [ ! -e "$t/systemctl" ] && grep -q Bonjour "$t/nabd"; then
  ok "suivi : redémarrage reporté, une seule fois, puis annonce"
else ko "suivi : redémarrage reporté, une seule fois"; fi
# Un noyau installé pendant ce démarrage : redémarrage, une fois ; puis annonce.
suivi_racine
mkdir -p "$t/r/run/nabz-suivi-installation"
: > "$t/r/run/nabz-suivi-installation/debut"
touch -d '1 minute ago' "$t/r/run/nabz-suivi-installation/debut"
mkdir "$t/r/lib/modules/6.18.99"
suivi > /dev/null
if grep -qx reboot "$t/systemctl" && [ ! -e "$t/nabd" ]; then ok "suivi : nouveau noyau, redémarrage"; else
  ko "suivi : nouveau noyau"
fi
rm -f "$t/systemctl"
suivi > /dev/null
if [ ! -e "$t/systemctl" ] && grep -q Bonjour "$t/nabd"; then ok "suivi : une seule fois, puis annonce"; else
  ko "suivi : une seule fois"
fi
# logind en panne : systemctl reboot échoue, l'arrêt est demandé directement à systemd.
suivi_racine
: > "$t/r/var/lib/nabz/redemarrage-differe"
: > "$t/logind-en-panne"
suivi > /dev/null
if grep -qx 'start reboot.target --job-mode=replace-irreversibly --no-block' "$t/systemctl"; then
  ok "suivi : logind en panne, redémarrage demandé à systemd"
else ko "suivi : logind en panne, pas de redémarrage"; fi
rm -f "$t/logind-en-panne"

# Pendant l'installation (étape 0 ou 1), un tour de boucle par pause (faux sleep : la pause
# finie, DietPi est installé) : (a) dietpi-login a abandonné : reprise ; (b) trop de reprises :
# nez rouge et son ; (c) réseau là : animation.
cat > "$t/outils/sleep" <<'FIN'
#!/bin/sh
echo 2 > "$NABZ_ESSAI_RACINE/boot/dietpi/.install_stage"
FIN
cat > "$t/outils/nabz-attente-reseau" <<'FIN'
#!/bin/sh
echo "nabz-attente-reseau $*" >> "$ESSAI/appels"
FIN
chmod 755 "$t/outils/sleep" "$t/outils/nabz-attente-reseau"
boucle() { # ÉTAPE MARQUE
  suivi_racine
  rm -f "$t/appels"
  echo "$1" > "$t/r/boot/dietpi/.install_stage"
  : > "$t/r/$2"
  suivi > /dev/null
}
boucle 1 tmp/.dietpi-login_firstrun_setup_err
if grep -qx 'nabz-attente-reseau --relancer' "$t/appels" && grep -q Bonjour "$t/nabd"; then
  ok "suivi, étape 1 : dietpi-login a abandonné, reprise"
else ko "suivi, étape 1 : reprise"; fi
boucle 0 var/lib/nabz/installation-en-echec
if grep -q 'abort.wav.*rouge.chor' "$t/nabd" && [ ! -e "$t/appels" ]; then
  ok "suivi, étape 0 : trop de reprises, nez rouge et son"
else ko "suivi, étape 0 : signe d'échec"; fi
boucle 1 run/nabz-reseau-la
if grep -q 'streaming/1.chor' "$t/nabd" && ! grep -q rouge.chor "$t/nabd"; then
  ok "suivi, étape 1 : réseau là, animation"
else ko "suivi, étape 1 : animation"; fi
rm "$t/outils/sleep" "$t/outils/nabz-attente-reseau"

[ $echecs -eq 0 ] || exit 1
echo "attente-reseau.sh et suivi-installation.sh : tout est bon"
