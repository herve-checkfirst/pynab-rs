#!/bin/sh
# Essai du lapin comme enceinte Bluetooth (A2DP) : bluetoothd et BlueALSA, sur un vrai lapin, à
# la main, en root. Le plan d'essai et ce qu'il faut mesurer :
# docs/dev/essai-enceinte-bluetooth.md ; la conception : docs/dev/enceinte-bluetooth.md.
#
# Ce script n'est PAS livré par le paquet (fabriquer-paquet.sh ne le copie pas) : on le copie sur
# le lapin pour l'essai, puis on l'efface. Il ne touche pas à nabz :
#  - bluetoothd, bluealsa et bluealsa-aplay tournent dans des unités passagères (systemd-run) :
#    rien n'est activé au démarrage, un redémarrage du lapin les arrête ;
#  - bluetooth.service reste masqué ; bluealsa.service et bluealsa-aplay.service, qu'installe le
#    paquet bluez-alsa-utils, sont masqués AVANT l'installation (comme activer-bluetooth.sh le
#    fait pour bluetoothd) : ils ne démarrent jamais d'eux-mêmes ;
#  - ce qu'il ajoute (paquets, masques, appairages) est noté dans /var/lib/nabz/essai-enceinte,
#    pour que « defaire » ne retire que cela.
#
# Le son va droit à la carte (bluealsa-aplay), sans nabd-rs : l'essai mesure le Bluetooth, pas
# l'intégration. Pendant que le téléphone joue, nabd-rs ne peut pas jouer (carte occupée), et
# inversement : c'est l'un des points à constater.
#
# Écrit pour le lapin sous Raspbian 13 Trixie (ARMv6) : BlueZ 5.82, bluez-alsa-utils 4.3.1,
# systemd 257, groupes de contrôle v2.
#
# Usage : essai-enceinte.sh preparer | demarrer | appairer | etat | mesurer [SECONDES] |
#         oublier | arreter | defaire
set -eu
PATH=/usr/local/sbin:/usr/sbin:/sbin:/usr/local/bin:/usr/bin:/bin
# Les sorties lues par le script (apt-cache policy…) en anglais, quelle que soit la langue du
# lapin.
LC_ALL=C
export PATH LC_ALL

# Ce que l'essai a ajouté, gardé jusqu'à « defaire ».
NOTES=/var/lib/nabz/essai-enceinte
# La configuration de bluetoothd et le journal de l'appairage, effacés par « arreter ».
COURANT=/run/essai-enceinte
CARTE=plughw:CARD=tagtagtagsound
# Le nom que voit le téléphone (ESSAI_NOM pour en essayer un autre).
NOM=${ESSAI_NOM:-Nabaztag}
# La fenêtre d'appairage ; bluetoothd la referme de lui-même après 180 s (main.conf), même si
# ce script est interrompu.
FENETRE=120
# Les unités passagères, dans l'ordre de l'arrêt.
UNITES="essai-enceinte-aplay essai-enceinte-bluealsa essai-enceinte-bluetoothd"
# Les greffons de bluetoothd inutiles à une enceinte : moins de surface offerte aux alentours
# (input : claviers et souris, la faille CVE-2023-45866 ; hostname : le nom vient de main.conf ;
# bap à gmap : le Bluetooth LE Audio). Un nom inconnu de cette version de BlueZ est ignoré.
SANS_GREFFONS=input,hog,network,sap,midi,battery,deviceinfo,hostname,autopair,wiimote,sixaxis,\
admin,bap,bass,vcp,mcp,micp,csip,ccp,tmap,gmap,asha,neard

echec() {
  echo "essai-enceinte : $*" >&2
  exit 1
}

[ "$(id -u)" -eq 0 ] || echec "à lancer en root"

bluetoothd_programme() {
  for chemin in /usr/libexec/bluetooth/bluetoothd /usr/lib/bluetooth/bluetoothd; do
    if [ -x "$chemin" ]; then
      echo "$chemin"
      return 0
    fi
  done
  return 1
}

installe() {
  case $(dpkg-query -W -f '${Status}' "$1" 2>/dev/null) in
    *" ok installed") return 0 ;;
    *) return 1 ;;
  esac
}

demarre() {
  [ "$(systemctl is-active "$1.service" 2>/dev/null)" = active ]
}

# Les adresses des téléphones appairés, une par ligne (« devices Paired » depuis BlueZ 5.65,
# « paired-devices » avant).
appaires() {
  { bluetoothctl devices Paired 2>/dev/null || bluetoothctl paired-devices 2>/dev/null; } |
    sed -n 's/^Device \([0-9A-Fa-f:]\{17\}\) .*/\1/p' | sort -u
}

# La mémoire (Mo) et le temps de processeur (µs) d'une unité, par son groupe de contrôle (v2).
groupe() {
  echo "/sys/fs/cgroup/system.slice/$1.service"
}
# memory.current manque quand le noyau ne compte pas la mémoire des groupes (les noyaux de
# Raspberry Pi coupent souvent ce compteur) : alors la somme de la mémoire résidente (VmRSS) des
# processus du groupe, marquée « ~ » (les pages partagées y sont comptées plusieurs fois).
memoire_mo() {
  if [ -r "$(groupe "$1")/memory.current" ]; then
    awk '{ printf "%.1f", $1 / 1048576 }' "$(groupe "$1")/memory.current"
  elif [ -r "$(groupe "$1")/cgroup.procs" ]; then
    while read -r pid; do
      cat "/proc/$pid/status" 2>/dev/null || true
    done < "$(groupe "$1")/cgroup.procs" |
      awk '$1 == "VmRSS:" { ko += $2 } END { printf "~%.1f", ko / 1024 }'
  else
    echo "-"
  fi
}
processeur_us() {
  if [ -r "$(groupe "$1")/cpu.stat" ]; then
    awk '$1 == "usage_usec" { print $2 }' "$(groupe "$1")/cpu.stat"
  else
    echo 0
  fi
}

preparer() {
  if [ "$(readlink /etc/systemd/system/bluetooth.service 2>/dev/null)" != /dev/null ] ||
    ! systemctl is-enabled hciuart.service > /dev/null 2>&1; then
    echec "le Bluetooth de nabz n'est pas préparé : lancer d'abord" \
      "/opt/nabz/share/nabz-bt/activer-bluetooth.sh, puis redémarrer (docs/accueil.md)"
  fi
  [ -e /sys/class/bluetooth/hci0 ] ||
    echec "pas de puce Bluetooth (hci0) : hciuart.service a-t-il démarré ? (journalctl -u hciuart)"
  bluetoothd_programme > /dev/null || echec "bluetoothd introuvable (paquet bluez)"
  apt-get update -q
  candidat=$(apt-cache policy bluez-alsa-utils 2>/dev/null | sed -n 's/^ *Candidate: *//p')
  echo "== Système : $(. /etc/os-release && echo "$PRETTY_NAME"), $(uname -m) ;" \
    "bluez-alsa-utils : ${candidat:-aucun}"
  case $candidat in
    "" | "(none)")
      echec "pas de paquet bluez-alsa-utils dans les dépôts de ce système (Raspbian 11 n'en a" \
        "pas ; Raspbian 13 Trixie a la 4.3.1) : voir docs/dev/enceinte-bluetooth.md"
      ;;
  esac
  install -d -m 700 "$NOTES"
  # L'état d'avant l'essai, noté une seule fois (une deuxième préparation ne l'écrase pas).
  if [ ! -e "$NOTES/paquets-avant" ]; then
    dpkg-query -W -f '${binary:Package}\n' | sort > "$NOTES/paquets-avant"
    ls -A /var/lib/bluetooth > "$NOTES/bluetooth-avant" 2>/dev/null || : > "$NOTES/bluetooth-avant"
    if [ -e /var/lib/bluealsa ]; then : > "$NOTES/bluealsa-existait"; fi
  fi
  for unite in bluealsa.service bluealsa-aplay.service; do
    if [ ! -e "/etc/systemd/system/$unite" ]; then
      systemctl mask "$unite"
      echo "$unite" >> "$NOTES/masques"
    fi
  done
  DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends bluez-alsa-utils
  dpkg-query -W -f '${binary:Package}\n' | sort > "$NOTES/paquets-apres"
  comm -13 "$NOTES/paquets-avant" "$NOTES/paquets-apres" > "$NOTES/paquets-ajoutes"
  echo "== Paquets ajoutés par l'essai ($(wc -l < "$NOTES/paquets-ajoutes")) :"
  # shellcheck disable=SC2046 # une liste de noms de paquets
  [ ! -s "$NOTES/paquets-ajoutes" ] || dpkg-query -W -f '${Installed-Size}\t${binary:Package}\n' \
    $(cat "$NOTES/paquets-ajoutes") |
    awk '{ total += $1; print } END { printf "%d Kio en tout\n", total }'
  echo "Ensuite : $0 demarrer"
}

demarrer() {
  installe bluez-alsa-utils || echec "lancer d'abord : $0 preparer"
  bluetoothd=$(bluetoothd_programme) || echec "bluetoothd introuvable (paquet bluez)"
  for unite in $UNITES; do
    if demarre "$unite"; then echec "déjà démarré ($unite) : $0 arreter d'abord"; fi
    systemctl reset-failed "$unite.service" 2> /dev/null || true
  done
  install -d -m 700 "$COURANT"
  # Class : audio et rendu, appareil audio et vidéo, haut-parleur. Le téléphone ne se connecte
  # qu'à l'appel du lapin (ReconnectAttempts = 0 : le lapin n'appelle jamais le téléphone).
  cat > "$COURANT/main.conf" << FIN
[General]
Name = $NOM
Class = 0x240414
DiscoverableTimeout = 180
PairableTimeout = 180
ControllerMode = bredr
JustWorksRepairing = never

[Policy]
AutoEnable = true
ReconnectAttempts = 0
FIN
  # La mémoire et le processeur de chaque unité sont comptés (MemoryAccounting, CPUAccounting).
  systemd-run --unit=essai-enceinte-bluetoothd -p Type=dbus -p BusName=org.bluez \
    -p MemoryAccounting=yes -p CPUAccounting=yes \
    "$bluetoothd" -n -f "$COURANT/main.conf" -P "$SANS_GREFFONS"
  # ESSAI_BLUEALSA : des options de plus (« --a2dp-volume » : le volume du téléphone par AVRCP).
  # shellcheck disable=SC2086 # des options, séparées par des espaces
  systemd-run --unit=essai-enceinte-bluealsa -p Type=dbus -p BusName=org.bluealsa \
    -p MemoryAccounting=yes -p CPUAccounting=yes \
    bluealsa -p a2dp-sink ${ESSAI_BLUEALSA:-}
  # --volume=software : BlueALSA applique lui-même le volume du téléphone aux échantillons, sans
  # toucher au mélangeur de la carte (celui de nabz) ; essayé sur le lapin, c'est ce que fait nabz.
  systemd-run --unit=essai-enceinte-aplay -p MemoryAccounting=yes -p CPUAccounting=yes \
    bluealsa-aplay --single-audio --volume=software -D "$CARTE"
  attente=0
  until bluetoothctl show 2>/dev/null | grep -q 'Powered: yes'; do
    attente=$((attente + 1))
    [ $attente -le 10 ] ||
      echec "le contrôleur ne s'allume pas : $0 etat, journalctl -u essai-enceinte-bluetoothd"
    sleep 1
  done
  bluetoothctl discoverable off > /dev/null
  bluetoothctl pairable off > /dev/null
  echo "Enceinte démarrée, joignable des téléphones déjà appairés, invisible des autres."
  echo "Pour l'accueil : voir le plan d'essai (étape 2 : accueil éteint)."
  echo "Ensuite : $0 appairer"
}

appairer() {
  demarre essai-enceinte-bluetoothd || echec "lancer d'abord : $0 demarrer"
  avant=$(appaires | wc -l)
  echo "Pendant $FENETRE s, le lapin est visible sous le nom « $NOM » et accepte un appairage"
  echo "sans code. Sur le téléphone : Réglages, Bluetooth, toucher « $NOM »."
  # bluetoothctl lit ses commandes sur son entrée. Son agent (NoInputNoOutput : pas de code)
  # demande « yes/no » pour chaque appairage et chaque service : un « yes » chaque seconde y
  # répond (hors question, bluetoothctl le refuse, sans effet).
  {
    printf 'agent NoInputNoOutput\ndefault-agent\npairable on\ndiscoverable on\n'
    seconde=0
    while [ $seconde -lt $FENETRE ]; do
      sleep 1
      echo yes
      seconde=$((seconde + 1))
    done
    printf 'discoverable off\npairable off\nquit\n'
  } | bluetoothctl > "$COURANT/appairage.log" 2>&1 || true
  # Un téléphone appairé et « de confiance » se reconnecte ensuite sans agent.
  for adresse in $(appaires); do
    bluetoothctl trust "$adresse" > /dev/null
  done
  apres=$(appaires | wc -l)
  echo "Fenêtre refermée : $((apres - avant)) téléphone(s) appairé(s) de plus, $apres en tout."
  echo "Journal de bluetoothctl : $COURANT/appairage.log"
}

etat() {
  for unite in $UNITES; do
    actif=$(systemctl is-active "$unite.service" 2>/dev/null || true)
    printf '%-28s %s, %s Mo\n' "$unite" "$actif" "$(memoire_mo "$unite")"
  done
  hciconfig hci0 2>/dev/null | sed -n '/UP\|DOWN/p' || true
  if demarre essai-enceinte-bluetoothd; then
    bluetoothctl show | grep -E 'Name:|Powered:|Discoverable:|Pairable:' || true
    echo "Téléphones appairés : $(appaires | wc -l)"
  fi
  if demarre essai-enceinte-bluealsa; then
    en_cours=$(bluealsa-cli --verbose list-pcms 2>/dev/null | grep -c 'Running: true' || true)
    echo "Flux Bluetooth : $(bluealsa-cli list-pcms 2>/dev/null | wc -l), dont $en_cours en cours"
    # Le format de chaque flux, pour nabd-rs (decode --raw TAUX CANAUX). Ni « Device: » ni les
    # chemins des PCM : ils portent l'adresse du téléphone.
    bluealsa-cli --verbose list-pcms 2>/dev/null |
      grep -E '^ *(Transport|Mode|Running|Format|Channels|Sampling|Selected codec):' || true
  fi
}

# Toutes les 10 s, pendant SECONDES : la mémoire et le processeur des unités de l'essai, de
# nabd-rs (comparaison : une radio) et de nabz-bt (accueil), la mémoire libre du lapin, le
# balayage de la puce (PSCAN : joignable ; ISCAN : visible). À la fin, la latence du Wi-Fi vers
# la box (ping toutes les 0,5 s) et les sous-alimentations de la carte (underrun).
mesurer() {
  duree=${1:-300}
  case $duree in
    "" | *[!0-9]*) echec "durée en secondes attendue : $duree" ;;
  esac
  [ "$duree" -ge 20 ] || echec "20 secondes au moins"
  install -d -m 700 "$COURANT"
  debut=$(date '+%Y-%m-%d %H:%M:%S')
  passerelle=$(ip route show default 2>/dev/null | awk '{ print $3; exit }')
  ping_pid=""
  if [ -n "$passerelle" ] && command -v ping > /dev/null; then
    ping -n -i 0.5 -w "$duree" "$passerelle" > "$COURANT/ping.txt" 2>&1 &
    ping_pid=$!
  else
    echo "(pas de ping, ou pas de passerelle : la latence du Wi-Fi n'est pas mesurée)"
  fi
  suivies="$UNITES nabd-rs nabz-bt"
  printf 'heure     libre'
  for unite in $suivies; do printf '  %s(Mo,%%cpu)' "${unite#essai-enceinte-}"; done
  printf '  balayage  flux\n'
  precedent=""
  for unite in $suivies; do precedent="$precedent $(processeur_us "$unite")"; done
  ecoule=0
  while [ $ecoule -lt "$duree" ]; do
    sleep 10
    ecoule=$((ecoule + 10))
    libre=$(awk '$1 == "MemAvailable:" { printf "%dMo", $2 / 1024 }' /proc/meminfo)
    ligne="$(date +%H:%M:%S) $libre"
    maintenant=""
    # shellcheck disable=SC2086 # les compteurs précédents, un par unité
    set -- $precedent
    for unite in $suivies; do
      us=$(processeur_us "$unite")
      maintenant="$maintenant $us"
      # Des µs pendant 10 s : en pour cent d'un cœur.
      pour_cent=$(awk -v a="$1" -v b="$us" 'BEGIN { printf "%.1f", (b - a) / 100000 }')
      ligne="$ligne  $(memoire_mo "$unite"),$pour_cent"
      shift
    done
    precedent=$maintenant
    balayage=$(hciconfig hci0 2>/dev/null | grep -Eo 'PSCAN|ISCAN' | tr '\n' ' ')
    flux=$(bluealsa-cli --verbose list-pcms 2>/dev/null | grep -c 'Running: true' || true)
    echo "$ligne  ${balayage:--}  $flux"
  done
  if [ -n "$ping_pid" ]; then
    wait "$ping_pid" || true
    echo "== Wi-Fi vers $passerelle :"
    tail -n 2 "$COURANT/ping.txt"
    awk -F'time=' 'NF > 1 { split($2, t, " "); n++
        if (t[1] > 100) lents++
        if (t[1] > 500) tres++ }
      END { printf "%d réponses, %d au-delà de 100 ms, %d au-delà de 500 ms\n", n, lents, tres }' \
      "$COURANT/ping.txt"
  fi
  creux=$(journalctl -q -u essai-enceinte-aplay --since "$debut" 2>/dev/null |
    grep -ci 'underrun\|xrun' || true)
  echo "== Sous-alimentations de la carte (bluealsa-aplay) depuis $debut : $creux"
}

oublier() {
  demarre essai-enceinte-bluetoothd || echec "lancer d'abord : $0 demarrer (bluetoothd oublie)"
  for adresse in $(appaires); do
    bluetoothctl remove "$adresse" > /dev/null
  done
  echo "Téléphones oubliés par le lapin. Sur chaque téléphone : oublier « $NOM » aussi."
}

arreter() {
  for unite in $UNITES; do
    systemctl stop "$unite.service" 2> /dev/null || true
    systemctl reset-failed "$unite.service" 2> /dev/null || true
  done
  rm -rf "$COURANT"
  echo "Enceinte arrêtée. bluetoothd éteint la puce en partant : nabz-bt la rallume à la" \
    "demande suivante de l'accueil. Pour retrouver exactement l'état d'avant : reboot."
}

defaire() {
  [ -d "$NOTES" ] || echec "rien à défaire ($NOTES absent)"
  if demarre essai-enceinte-bluetoothd; then oublier; fi
  arreter
  # Les appairages : seulement ce qui est apparu dans /var/lib/bluetooth pendant l'essai.
  if [ -d /var/lib/bluetooth ]; then
    for entree in /var/lib/bluetooth/* /var/lib/bluetooth/.[!.]*; do
      [ -e "$entree" ] || continue
      grep -qxF "$(basename "$entree")" "$NOTES/bluetooth-avant" || rm -rf "$entree"
    done
  fi
  if [ ! -e "$NOTES/bluealsa-existait" ]; then rm -rf /var/lib/bluealsa; fi
  if [ -s "$NOTES/paquets-ajoutes" ]; then
    echo "== Paquets ajoutés par l'essai, à retirer (apt-get demande confirmation) :"
    # shellcheck disable=SC2046 # une liste de noms de paquets
    apt-get purge $(cat "$NOTES/paquets-ajoutes")
  fi
  if [ -e "$NOTES/masques" ]; then
    while read -r unite; do systemctl unmask "$unite"; done < "$NOTES/masques"
  fi
  rm -rf "$NOTES"
  echo "Essai défait. Restent bluez et bluetooth.service masqué, comme avant" \
    "(activer-bluetooth.sh)."
}

case ${1:-} in
  preparer) preparer ;;
  demarrer) demarrer ;;
  appairer) appairer ;;
  etat) etat ;;
  mesurer) mesurer "${2:-}" ;;
  oublier) oublier ;;
  arreter) arreter ;;
  defaire) defaire ;;
  *)
    echo "Usage : $0 preparer | demarrer | appairer | etat | mesurer [SECONDES] | oublier |" \
      "arreter | defaire (voir docs/dev/essai-enceinte-bluetooth.md)" >&2
    exit 2
    ;;
esac
