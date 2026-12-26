# shellcheck shell=bash
# La carte SD d'un lapin sous qemu-system-arm, préparée de la même façon pour l'essai de l'image
# (essai-qemu.sh) et pour le lapin émulé de l'environnement de travail (service lapin de
# dev/compose.yaml) : lu par « . /image/qemu-lapin.sh » dans leur conteneur (Debian, root).
#
# qemu_installer [PAQUET…]
#   qemu-system-arm et les outils de la préparation, plus les PAQUETs.
#
# qemu_preparer IMAGE.img.xz SD DOSSIER RESEAU
#   SD : la copie de la carte, décompressée seulement si elle n'existe pas encore (le lapin de
#   compose garde la sienne d'un lancement à l'autre), puis agrandie à une puissance de 2, comme
#   qemu l'exige pour une carte SD. Le noyau, l'arbre des périphériques et la ligne de commande
#   vont dans DOSSIER. Pose fat (la partition de démarrage, pour mtools) et qemu_args (les
#   options de qemu-system-arm, sans les consoles série ni -no-reboot, que l'appelant ajoute).
#   RESEAU à 1 : avec le réseau (voir plus bas).
#
# NABZ_SIMULE, le matériel simulé de nabd-rs (le défaut : 1 ; 0 l'enlève ; toute autre valeur est
# refusée) : à 1, la ligne de commande du noyau porte systemd.setenv=NABD_SIMULATED=1, que
# systemd donne à toutes ses unités, et nabd-rs simule les oreilles, les LED, le bouton, le
# lecteur NFC et le son (voir le paquet sim de PROTOCOL.md, et docs/dev/sans-lapin.md) ; à 0,
# nabd-rs tourne sans matériel (oreilles « broken », ni bouton ni lecteur). Le lapin de compose
# garde le défaut, essai-qemu.sh passe 0 sauf demande. Il faut un nabd-rs qui connaît la
# simulation : une image de la 1.11 ou plus récente, ou fabriquée depuis le dépôt. Rien n'est
# écrit sur la carte : la ligne est refaite à chaque lancement. Une carte du lapin émulé (le
# volume lapin de compose) ne se grave jamais pour un vrai lapin : son premier démarrage y a
# déjà fait les secrets (clé de l'interface, clés SSH de dropbear, machine-id) ; graver l'image
# publiée.
#
# La machine émulée suit le noyau de la partition de démarrage (celui que la carte démarre) :
#  - kernel.img (image zero, ARMv6) : -M raspi0 (Raspberry Pi Zero), 512 Mo, arbre du Zero W
#    (bcm2708-rpi-zero-w.dtb) ;
#  - kernel7.img (image zero2, ARMv7) : -M raspi2b (Raspberry Pi 2 B, Cortex-A7), 1 Go (la
#    seule taille de raspi2b), arbre du Pi 2 B (bcm2709-rpi-2-b.dtb). qemu n'émule ni le Zero
#    2 W ni le BCM2837 en 32 bits (raspi3b n'existe qu'en 64 bits) : l'arbre du Zero 2 W
#    (bcm2710-rpi-zero-2-w.dtb, Cortex-A53) n'y démarre pas. Le noyau, le système et les
#    programmes sont ceux de l'image ; seul l'arbre des périphériques est celui d'une autre
#    carte.
#
# L'arbre des périphériques est retouché, dans la copie seulement : sans le bloc « asb » du
# gestionnaire d'alimentation (watchdog@7e100000), que qemu n'émule pas ; le noyau 6.18 y plante
# (bcm2835_power_probe) et le démarrage s'arrête là.
#
# Le réseau (RESEAU à 1) : une carte Ethernet USB de qemu (usb-net) sur le contrôleur USB de la
# carte, en mode hôte, avec dwc2, le pilote USB de Linux. La surcouche overlays/dwc2.dtbo de la
# carte est appliquée à l'arbre (qemu démarre le noyau sans le firmware, qui lirait
# config.txt) : avec dwc_otg, le pilote des Raspberry Pi, et son FIQ, le démarrage reste bloqué
# à la détection de la carte réseau. NetworkManager la prend seul (usb0, DHCP du réseau « user »
# de qemu : 10.0.2.15), et le premier démarrage de DietPi passe l'attente du réseau
# (attente-reseau.sh). Le site du lapin (80) et SSH (22) sont redirigés vers les ports 8080 et
# 2222 du conteneur.

qemu_installer() {
  apt-get update -q >/dev/null
  apt-get install -y -q --no-install-recommends qemu-system-arm mtools xz-utils fdisk \
    device-tree-compiler e2fsprogs "$@" >/dev/null
}

qemu_preparer() {
  local image=$1 sd=$2 dossier=$3 reseau=$4
  local taille p debut noyau machine memoire dtb uart ligne
  if [ ! -e "$sd" ]; then
    xz -dc "$image" > "$sd.nouveau"
    taille=$(stat -c %s "$sd.nouveau")
    p=1; while [ $p -lt "$taille" ]; do p=$((p * 2)); done
    truncate -s $p "$sd.nouveau"
    mv "$sd.nouveau" "$sd"
  fi
  debut=$(sfdisk -d "$sd" | sed -n "s|^$sd""1 : start= *\([0-9]*\),.*|\1|p")
  fat="$sd@@$((debut * 512))"
  # uart : l'adresse de l'UART PL011 (périphériques à 0x20000000 sur le BCM2835, 0x3f000000
  # sur le BCM2836).
  sur_la_fat() { mdir -b -i "$fat" "::$1" >/dev/null 2>&1; }
  if sur_la_fat kernel7.img && ! sur_la_fat kernel.img; then
    noyau=kernel7.img machine=raspi2b memoire=1G dtb=bcm2709-rpi-2-b.dtb uart=0x3f201000
  elif sur_la_fat kernel.img && ! sur_la_fat kernel7.img; then
    noyau=kernel.img machine=raspi0 memoire=512 dtb=bcm2708-rpi-zero-w.dtb uart=0x20201000
  else
    echo "partition de démarrage : kernel.img (zero) ou kernel7.img (zero2), un seul" >&2
    return 2
  fi
  echo "== $noyau : qemu -M $machine -m $memoire, arbre $dtb"
  mcopy -o -i "$fat" "::$noyau" "::$dtb" ::cmdline.txt "$dossier/"
  fdtput -t x "$dossier/$dtb" /soc/watchdog@7e100000 reg 7e100000 114
  fdtput -t s "$dossier/$dtb" /soc/watchdog@7e100000 reg-names pm
  # La console série de qemu, avec la progression de systemd dessus.
  ligne="$(cat "$dossier/cmdline.txt") console=ttyAMA0,115200 earlycon=pl011,$uart"
  ligne="$ligne systemd.show_status=1"
  # Le chien de garde de nabz (paquet/chien-de-garde-nabz.conf) est coupé en émulation :
  # qemu émule le minuteur du BCM2835, et cette émulation, bien plus lente que le Pi, pourrait
  # laisser passer la minute sans que systemd le réarme, soit un faux redémarrage.
  ligne="$ligne systemd.watchdog_sec=0"
  # Le matériel simulé de nabd-rs (voir plus haut).
  case ${NABZ_SIMULE:-1} in
    0) ;;
    1) ligne="$ligne systemd.setenv=NABD_SIMULATED=1" ;;
    *)
      echo "NABZ_SIMULE : 1 (le matériel simulé de nabd-rs, le défaut) ou 0" >&2
      return 2 ;;
  esac
  qemu_args=(-M "$machine" -m "$memoire" -display none -kernel "$dossier/$noyau"
    -dtb "$dossier/$dtb" -append "$ligne" -drive "file=$sd,if=sd,format=raw")
  if [ "$reseau" = 1 ]; then
    mcopy -o -i "$fat" ::overlays/dwc2.dtbo "$dossier/"
    fdtoverlay -i "$dossier/$dtb" -o "$dossier/$dtb.dwc2" "$dossier/dwc2.dtbo"
    mv "$dossier/$dtb.dwc2" "$dossier/$dtb"
    fdtput -t s "$dossier/$dtb" /soc/usb@7e980000 dr_mode host
    qemu_args+=(-device "usb-net,netdev=reseau"
      -netdev "user,id=reseau,hostfwd=tcp::8080-:80,hostfwd=tcp::2222-:22")
  fi
}
