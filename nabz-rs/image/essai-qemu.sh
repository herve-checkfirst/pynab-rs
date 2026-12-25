#!/bin/sh
# Essai de démarrage d'une image fabriquée par fabriquer-image.sh, sous qemu-system-arm, dans
# Docker (conteneur ordinaire, pas privilégié : aucun périphérique loop, le noyau et l'arbre des
# périphériques sont lus dans la partition FAT par mtools).
#
#   nabz-rs/image/essai-qemu.sh [--reseau] IMAGE.img.xz [MINUTES]
#
# Démarre une COPIE de l'image (agrandie à une puissance de 2, comme qemu l'exige pour une
# carte SD) pendant MINUTES minutes (défaut 20), puis l'arrête. Les consoles série vont dans
# IMAGE.qemu-uart0-N.log et IMAGE.qemu-uart1-N.log (N : numéro du démarrage), à côté de
# l'image. Un redémarrage demandé par le système (DietPi en fait un après avoir agrandi la
# partition) arrête qemu (-no-reboot) : le script relance alors l'émulation sur la même copie,
# trois fois au plus.
#
# La préparation (la machine émulée selon la carte, l'arbre des périphériques retouché, la
# ligne de commande du noyau) est celle de qemu-lapin.sh, commune avec le lapin émulé de
# dev/compose.yaml.
#
# --reseau : avec le réseau (une carte Ethernet USB de qemu, voir qemu-lapin.sh), le premier
# démarrage de DietPi passe l'attente du réseau et continue (dietpi-update, dietpi-software :
# compter 40 minutes ou plus) ; l'interface du lapin est sur http://127.0.0.1:8081/ et SSH sur
# le port 2222 de la machine pendant l'essai. À la fin, le journal du lapin (persistant dans
# l'image) est lu sur la copie et écrit dans IMAGE.journal.txt, et un contrôle de plus vérifie
# que l'attente du réseau a été levée.
#
# Limites de l'émulation (raspi0 comme raspi2b) : ni Wi-Fi, ni Bluetooth, ni la carte
# TagTagTag (son, oreilles, NFC, LED), ni le chien de garde (coupé sur la ligne de commande du
# noyau, voir qemu-lapin.sh). Ce qui s'y voit : le noyau, systemd, le premier démarrage de
# DietPi et de nabz, les services qui n'ont pas besoin du matériel. Sans --reseau, le premier
# démarrage de DietPi attend le réseau : il reste bloqué là. À la fin, la liste de ce que les
# démarrages ont laissé sur la partition racine (marque du premier démarrage de nabz, clés
# générées, étape de DietPi), puis les contrôles : code 1 si l'un échoue.
#
# L'essai démarre l'image telle qu'elle est, sans simulation : nabd-rs y tourne sans matériel.
# NABZ_SIMULE=1 essai-qemu.sh … le démarre en simulé (systemd.setenv=NABD_SIMULATED=1 sur la
# ligne du noyau, voir qemu-lapin.sh) ; avec --reseau, un contrôle de plus vérifie alors que
# nabd-rs l'a dit dans son journal. Dans les deux cas, cmdline.txt de la copie ne doit pas porter
# NABD_SIMULATED : la ligne n'est passée qu'à qemu.
#
# Contrôles, tous passés quoi qu'il arrive (verifie, de verifie.sh) : pas de « System cannot
# boot » ni de « preset » sur la console (machine-id vide, pas absent : ce n'est pas un premier
# démarrage de systemd) ; /etc/machine-id de 33 octets (écrit par systemd) ; clés du premier
# démarrage de nabz (clé de l'interface, clé SSH) et sa marque ; rien dans le dossier
# /boot/firmware de la partition racine (caché sous le montage de la partition FAT : un fichier
# écrit là prouverait que le premier démarrage de nabz l'a écrit sans la partition FAT
# montée) ; l'identifiant du lapin (wifi.json) et son nom nabaztag-<nnn> dans dietpi.txt.
set -eu
reseau=0
[ "${1:-}" != --reseau ] || { reseau=1; shift; }
[ $# -ge 1 ] && [ -f "$1" ] || { echo "usage : $0 [--reseau] IMAGE.img.xz [MINUTES]" >&2; exit 2; }
image=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
minutes=${2:-20}
case $minutes in '' | *[!0-9]*) echo "MINUTES : un nombre" >&2; exit 2 ;; esac
dossier=$(dirname "$image")
nom=$(basename "$image" .img.xz)
ici=$(cd "$(dirname "$0")" && pwd)
# Même image que fabriquer-image.sh.
# shellcheck source=SCRIPTDIR/../epingles.sh
. "$ici/../epingles.sh"
# Avec le réseau, l'interface et SSH du lapin sur la machine seulement.
ports=
[ $reseau = 0 ] || ports="-p 127.0.0.1:8081:8080 -p 127.0.0.1:2222:2222"
# Ce dossier, en lecture seule : verifie.sh, qemu-lapin.sh.
# shellcheck disable=SC2086 # ports : rien, ou deux options -p
exec docker run --rm $ports -v "$dossier":/images -v "$ici":/image:ro \
  -e NOM="$nom" -e MINUTES="$minutes" -e RESEAU="$reseau" -e HOTE="$(id -u):$(id -g)" \
  -e NABZ_SIMULE="${NABZ_SIMULE:-0}" \
  "$IMAGE_DOCKER" bash -euc '
set -o pipefail
. /image/verifie.sh
. /image/qemu-lapin.sh
# journalctl, pour lire le journal du lapin après un essai avec le réseau.
if [ "$RESEAU" = 1 ]; then qemu_installer systemd; else qemu_installer; fi
t=$(mktemp -d)
qemu_preparer "/images/$NOM.img.xz" "$t/sd.img" "$t" "$RESEAU"
for essai in 1 2 3; do
  echo "== démarrage $essai (au plus $MINUTES min)"
  timeout --foreground "${MINUTES}m" qemu-system-arm "${qemu_args[@]}" -no-reboot \
    -serial "file:/images/$NOM.qemu-uart0-$essai.log" \
    -serial "file:/images/$NOM.qemu-uart1-$essai.log" \
    && code=0 || code=$?
  echo "qemu : code $code"
  # 124 : temps écoulé, le système tournait encore ; sinon arrêt ou redémarrage du système.
  [ "$code" -ne 124 ] || break
done
# Ce que le premier démarrage a laissé se lit sur la partition racine de la copie (debugfs,
# sans la monter ; noms et dates, aucun contenu). Ces listes sont seulement à lire : une liste
# qui rate ne bloque rien (|| true), les contrôles suivent.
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
# Le journal du lapin (persistant dans l'\''image nabz), lu sur la copie.
if [ "$RESEAU" = 1 ]; then
  mkdir "$t/journal"
  debugfs -R "rdump /var/log/journal $t/journal" "$t/racine.img" 2>/dev/null || true
  journalctl --no-pager -D "$t/journal/journal" -o short-monotonic \
    > "/images/$NOM.journal.txt" 2>&1 || true
  chown "$HOTE" "/images/$NOM.journal.txt"
fi
chown "$HOTE" /images/"$NOM".qemu-*.log
echo "== contrôles"
absent_des_consoles() { ! grep -aqi -- "$1" /images/"$NOM".qemu-uart*.log; }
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
# La simulation ne passe que par la ligne donnée à qemu, jamais par la carte.
cmdline_sans_simulation() {
  mtype -i "$fat" ::cmdline.txt > "$t/cmdline.txt" && ! grep -q NABD_SIMULATED "$t/cmdline.txt"
}
verifie "cmdline.txt de la copie : pas de NABD_SIMULATED" cmdline_sans_simulation
# Le message de nabd-rs au démarrage sur le matériel simulé.
[ "$RESEAU" = 0 ] || [ "$NABZ_SIMULE" = 0 ] ||
  verifie "nabd-rs sur le matériel simulé (journal)" \
    grep -q "simulated hardware: no real device is driven" "/images/$NOM.journal.txt"
# Le message de attente-reseau.sh quand le ping aboutit.
[ "$RESEAU" = 0 ] || verifie "réseau : attente du premier démarrage levée (journal)" \
  grep -q "réseau là" "/images/$NOM.journal.txt"
rm -rf "$t"
echo "== $reussis contrôle(s) réussi(s), $echecs en échec"
[ "$echecs" -eq 0 ]
'
