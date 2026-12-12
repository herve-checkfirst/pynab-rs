#!/bin/sh
# Essai de démarrage d'une image fabriquée par fabriquer-image.sh, sous qemu-system-arm -M raspi0
# (Raspberry Pi Zero), dans Docker (conteneur ordinaire, pas privilégié : aucun périphérique
# loop, le noyau et l'arbre des périphériques sont lus dans la partition FAT par mtools).
#
#   nabz-rs/image/essai-qemu.sh IMAGE.img.xz [MINUTES]
#
# Démarre une COPIE de l'image (agrandie à une puissance de 2, comme qemu l'exige pour une
# carte SD) pendant MINUTES minutes (défaut 20), puis l'arrête. Les consoles série vont dans
# IMAGE.qemu-uart0-N.log et IMAGE.qemu-uart1-N.log (N : numéro du démarrage), à côté de
# l'image. Un redémarrage demandé par le système (DietPi en fait un après avoir agrandi la
# partition) arrête qemu (-no-reboot) : le script relance alors l'émulation sur la même copie,
# trois fois au plus.
#
# L'arbre des périphériques est retouché, dans la copie seulement : sans le bloc « asb » du
# gestionnaire d'alimentation (watchdog@7e100000), que qemu n'émule pas ; le noyau 6.18 y plante
# (bcm2835_power_probe) et le démarrage s'arrête là.
#
# Limites de l'émulation raspi0 : ni Wi-Fi, ni Bluetooth, ni la carte TagTagTag (son, oreilles,
# NFC, LED). Ce qui s'y voit : le noyau, systemd, le premier démarrage de DietPi et de nabz, les
# services qui n'ont pas besoin du matériel. Le premier démarrage de DietPi attend le réseau :
# il reste bloqué là. À la fin, la liste de ce que les démarrages ont laissé sur la partition
# racine (marque du premier démarrage de nabz, clés générées, étape de DietPi), puis les
# contrôles : code 1 si l'un échoue.
#
# Contrôles, tous passés quoi qu'il arrive (verifie, de verifie.sh) : pas de « System cannot
# boot » ni de « preset » sur la console (machine-id vide, pas absent : ce n'est pas un premier
# démarrage de systemd) ; /etc/machine-id de 33 octets (écrit par systemd) ; clés du premier
# démarrage de nabz (clé de l'interface, clé SSH) et sa marque ; rien dans le dossier
# /boot/firmware de la partition racine (caché sous le montage de la partition FAT : un fichier
# écrit là prouverait que le premier démarrage de nabz l'a écrit sans la partition FAT
# montée) ; l'identifiant du lapin (wifi.json) et son nom nabaztag-<nnn> dans dietpi.txt.
set -eu
[ $# -ge 1 ] && [ -f "$1" ] || { echo "usage : $0 IMAGE.img.xz [MINUTES]" >&2; exit 2; }
image=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
minutes=${2:-20}
case $minutes in '' | *[!0-9]*) echo "MINUTES : un nombre" >&2; exit 2 ;; esac
dossier=$(dirname "$image")
nom=$(basename "$image" .img.xz)
ici=$(cd "$(dirname "$0")" && pwd)
# Même image que fabriquer-image.sh.
# shellcheck source=SCRIPTDIR/../epingles.sh
. "$ici/../epingles.sh"
# Ce dossier, en lecture seule : verifie.sh.
exec docker run --rm -v "$dossier":/images -v "$ici":/image:ro \
  -e NOM="$nom" -e MINUTES="$minutes" -e HOTE="$(id -u):$(id -g)" \
  "$IMAGE_DOCKER" bash -euc '
set -o pipefail
. /image/verifie.sh
apt-get update -q >/dev/null
apt-get install -y -q --no-install-recommends qemu-system-arm mtools xz-utils fdisk \
  device-tree-compiler e2fsprogs >/dev/null
t=$(mktemp -d)
xz -dc "/images/$NOM.img.xz" > "$t/sd.img"
taille=$(stat -c %s "$t/sd.img")
p=1; while [ $p -lt "$taille" ]; do p=$((p * 2)); done
truncate -s $p "$t/sd.img"
debut=$(sfdisk -d "$t/sd.img" | sed -n "s|^$t/sd.img1 : start= *\([0-9]*\),.*|\1|p")
fat="$t/sd.img@@$((debut * 512))"
mcopy -i "$fat" ::kernel.img ::bcm2708-rpi-zero-w.dtb ::cmdline.txt "$t/"
fdtput -t x "$t/bcm2708-rpi-zero-w.dtb" /soc/watchdog@7e100000 reg 7e100000 114
fdtput -t s "$t/bcm2708-rpi-zero-w.dtb" /soc/watchdog@7e100000 reg-names pm
# La console série de qemu, avec la progression de systemd dessus.
ligne="$(cat "$t/cmdline.txt") console=ttyAMA0,115200 earlycon=pl011,0x20201000"
ligne="$ligne systemd.show_status=1"
for essai in 1 2 3; do
  echo "== démarrage $essai (au plus $MINUTES min)"
  timeout --foreground "${MINUTES}m" qemu-system-arm -M raspi0 -m 512 -no-reboot -display none \
    -kernel "$t/kernel.img" -dtb "$t/bcm2708-rpi-zero-w.dtb" -append "$ligne" \
    -drive file="$t/sd.img",if=sd,format=raw \
    -serial "file:/images/$NOM.qemu-uart0-$essai.log" \
    -serial "file:/images/$NOM.qemu-uart1-$essai.log" \
    && code=0 || code=$?
  echo "qemu : code $code"
  # 124 : temps écoulé, le système tournait encore ; sinon arrêt ou redémarrage du système.
  [ "$code" -ne 124 ] || break
done
# DietPi garde ses journaux en mémoire : ce que le premier démarrage a laissé se lit sur la
# partition racine de la copie (debugfs, sans la monter ; noms et dates, aucun contenu). Ces
# listes sont seulement à lire : une liste qui rate ne bloque rien (|| true), les contrôles
# suivent.
echo "== ce que les démarrages ont laissé sur la partition racine"
read -r debut2 taille2 < <(sfdisk -d "$t/sd.img" |
  sed -n "s|^$t/sd.img2 : start= *\([0-9]*\), size= *\([0-9]*\),.*|\1 \2|p")
dd if="$t/sd.img" of="$t/racine.img" bs=1M iflag=skip_bytes,count_bytes \
  skip=$((debut2 * 512)) count=$((taille2 * 512)) status=none
for chemin in /var/lib/nabz /etc/dropbear /etc/pynab /etc/ssl/private /boot/dietpi \
  /boot/firmware; do
  echo "-- $chemin"
  debugfs -R "ls -l $chemin" "$t/racine.img" 2>/dev/null | sed "s/^ *//" || true
done
# La taille est sur la ligne « User: … Size: N » de debugfs stat (pas « Fragment: … Size: »).
taille_machine_id() {
  debugfs -R "stat /etc/machine-id" "$t/racine.img" 2>/dev/null |
    sed -n "s/^User:.*Size: *\([0-9]*\).*/\1/p"
}
echo "-- /etc/machine-id : $(taille_machine_id | grep . || echo absent) octets"
# Le mot de passe lui-même n'\''est pas affiché : seulement s'\''il est resté celui de l'\''image.
for f in /boot/dietpi.txt; do
  echo "-- $f, AUTO_SETUP_GLOBAL_PASSWORD : $(debugfs -R "cat $f" "$t/racine.img" 2>/dev/null |
    sed -n "s/^[[:blank:]]*AUTO_SETUP_GLOBAL_PASSWORD=//p" |
    sed "s/^dietpi$/dietpi (celui de l'\''image)/; t; s/^$/vide/; t; s/.*/changé/")"
done
echo "-- fstab, /boot/firmware : $(debugfs -R "cat /etc/fstab" "$t/racine.img" 2>/dev/null |
  grep "/boot/firmware" | cut -d" " -f2-)"
echo "-- journal de dietpi-fs_partition_resize (fin) :"
debugfs -R "cat /var/lib/dietpi/logs/fs_partition_resize.log" "$t/racine.img" 2>/dev/null |
  tail -n 15 || true
echo "-- partition de démarrage :"
mdir -b -i "$fat" :: | sed "s|^::/||" | sort | tr "\n" " " || true
echo
echo "-- .install_stage de DietPi :" \
  "$(debugfs -R "cat /boot/dietpi/.install_stage" "$t/racine.img" 2>/dev/null)"
echo "-- partition racine : $((taille2 / 2048)) Mio"
chown "$HOTE" /images/"$NOM".qemu-*.log
echo "== contrôles"
absent_des_consoles() { ! grep -aqi -- "$1" /images/"$NOM".qemu-uart*.log; }
sur_la_fat() { mdir -b -i "$fat" "::$1" >/dev/null; }
existe_racine() { debugfs -R "stat $1" "$t/racine.img" 2>/dev/null | grep -q "Size:"; }
# Le dossier /boot/firmware de la racine (sous le montage) : vide, rien n'\''y est écrit.
firmware_racine_vide() {
  [ -z "$(debugfs -R "ls -p /boot/firmware" "$t/racine.img" 2>/dev/null |
    awk -F/ "\$6 != \"\" && \$6 != \".\" && \$6 != \"..\"")" ]
}
verifie "pas de « System cannot boot »" absent_des_consoles "System cannot boot"
verifie "pas de « preset » (pas un premier démarrage de systemd)" absent_des_consoles preset
verifie "/etc/machine-id : 33 octets" test "$(taille_machine_id)" = 33
verifie "premier démarrage de nabz : clé de l'\''interface" existe_racine /etc/pynab/secret_key
verifie "premier démarrage de nabz : clé SSH ed25519" \
  existe_racine /etc/dropbear/dropbear_ed25519_host_key
verifie "premier démarrage de nabz fait (marque)" existe_racine /var/lib/nabz/premier-demarrage
verifie "rien dans le dossier /boot/firmware de la racine (sous le montage)" firmware_racine_vide
verifie "identifiant du lapin (wifi.json)" existe_racine /var/lib/nabz/wifi.json
nom_nabaztag_nnn() {
  debugfs -R "cat /boot/dietpi.txt" "$t/racine.img" 2>/dev/null |
    grep -Eqx "AUTO_SETUP_NET_HOSTNAME=nabaztag-[0-9]{3}"
}
verifie "dietpi.txt : nom nabaztag-<nnn>" nom_nabaztag_nnn
rm -rf "$t"
echo "== $reussis contrôle(s) réussi(s), $echecs en échec"
[ "$echecs" -eq 0 ]
'
