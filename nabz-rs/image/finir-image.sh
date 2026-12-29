#!/bin/sh
# Fin de l'installation dans l'image, dans le chroot de dans-conteneur.sh (après dans-image.sh) :
# réglages de DietPi, nabz-image.txt, puis nettoyage de tout ce qui est unique ou propre à la
# fabrication. Ne se lance pas à la main.
#
#   finir-image.sh VERSION SOURCE_PAQUET IMAGE_DIETPI SHA256_DIETPI NOYAU_DÉMARRÉ NOYAUX
#                  FICHIER_IMAGE COMMIT CARTE
#
#   CARTE  l'architecture et le modèle visés, pour nabz-image.txt (« ARMv7 pour Raspberry Pi
#          Zero 2 W ») : voir cartes.sh.
#
# Tout se fait dans le chroot : un lien symbolique laissé par un paquet mène dans l'image, jamais
# dans le conteneur (privilégié) qui fabrique.
set -eu
version=$1 source_paquet=$2 image_dietpi=$3 sha256_dietpi=$4 noyau_demarre=$5 noyaux=$6
fichier_image=$7 commit=$8 carte=$9

# Réglages de dietpi.txt posés dans l'image (voir README.md, « Ce que l'image règle dans
# dietpi.txt »), dans /boot/dietpi.txt. La copie de la partition FAT est retirée : au premier
# démarrage, dietpi-fs_partition_resize reprend celle-ci si elle est plus récente, et l'ignore
# si elle manque (/var/lib/dietpi/services/fs_partition_resize.sh, DietPi v10.9.3). Une seule
# copie : rien ne peut défaire les réglages.
REGLAGES_DIETPI="AUTO_SETUP_AUTOMATED=1
AUTO_SETUP_NET_HOSTNAME=nabaztag
AUTO_SETUP_NET_ETHERNET_ENABLED=0
AUTO_SETUP_NET_WIFI_ENABLED=0
AUTO_SETUP_BOOT_WAIT_FOR_NETWORK=0
AUTO_SETUP_NET_WIFI_COUNTRY_CODE=FR
AUTO_SETUP_TIMEZONE=Europe/Paris
AUTO_SETUP_LOCALE=fr_FR.UTF-8
AUTO_SETUP_KEYBOARD_LAYOUT=fr
CONFIG_NTP_MODE=4
AUTO_SETUP_LOGGING_INDEX=0
CONFIG_SERIAL_CONSOLE_ENABLE=0
SURVEY_OPTED_IN=0"

echo "== Réglages de DietPi (dietpi.txt)"
echo "$REGLAGES_DIETPI" | while IFS= read -r reglage; do
  cle=${reglage%%=*}
  grep -q "^$cle=" /boot/dietpi.txt || { echo "$cle absent de /boot/dietpi.txt" >&2; exit 1; }
  sed -i "s|^$cle=.*|$reglage|" /boot/dietpi.txt
done
rm -f /boot/firmware/dietpi.txt
# Le Wi-Fi est à NetworkManager et nabz-wifi : DietPi ne touche pas au réseau (Wi-Fi et Ethernet
# à 0 ci-dessus : dietpi-firstboot.bash, lignes 282 à 284, DietPi v10.9.3). Sa liste noire des
# modules Wi-Fi (vide dans l'image de DietPi) est retirée : présente à la fin de son premier
# démarrage, elle lui fait poser dtoverlay=disable-wifi dans config.txt (dietpi-software, ligne
# 15834), et le Wi-Fi disparaîtrait au redémarrage suivant. C'est ce que fait
# « dietpi-set_hardware wifimodules enable ».
rm -f /etc/modprobe.d/dietpi-disable_wifi.conf
sed -i '/^[[:blank:]]*dtoverlay=disable-wifi/d' /boot/firmware/config.txt

# Le pays du Wi-Fi dès le démarrage, avant toute connexion (canaux 12 et 13 permis en France) :
# sans lui, le noyau reste en mode « monde » jusqu'à ce que NetworkManager le règle.
if ! grep -q 'cfg80211.ieee80211_regdom=' /boot/firmware/cmdline.txt; then
  sed -i '1s/$/ cfg80211.ieee80211_regdom=FR/' /boot/firmware/cmdline.txt
fi

# Le serveur SSH (Dropbear, gardé par DietPi : AUTO_SETUP_SSH_SERVER_INDEX à 0 le
# désinstallerait) arrêté : il ne démarre que si on le demande dans l'interface (« Accès avancé
# (SSH) », qui fait « systemctl enable --now dropbear »). Son unité systemd désactivée, et ses
# liens de démarrage SysV (le paquet a les deux) : vérifié par dans-conteneur.sh.
systemctl disable dropbear.service
update-rc.d dropbear disable >/dev/null

# La bannière de DietPi (dietpi-motd.service, lancée une fois à chaque démarrage, après le
# réseau) : 1,5 s de processeur au moment où nabd-rs et nabz démarrent, pour un texte que seule
# une connexion SSH montre. Désactivée ; dietpi-motd se lance encore à la main, et la bannière
# se refait à la connexion suivante. Le paquet la met aussi à la priorité la plus basse
# (dietpi-motd-nabz.conf), pour les lapins installés autrement.
systemctl disable dietpi-motd.service

# Le journal gardé d'un démarrage à l'autre, pour dépanner un lapin (une panne, un redémarrage
# inattendu) : /var/log sur la carte (AUTO_SETUP_LOGGING_INDEX=0 : pas de DietPi-RAMlog, ni
# rsyslog), et le journal de systemd persistant mais borné, pour ménager la carte SD.
# AUTO_SETUP_LOGGING_INDEX=0 ne suffit pas : l'image de DietPi arrive avec DietPi-RAMlog (/var/log
# en tmpfs, ligne du fstab, unité dietpi-ramlog), que son premier démarrage désinstalle mais
# seulement au démarrage suivant (dietpi-ramlog_disable, dietpi-software, lignes 15146 à 15186,
# DietPi v10.9.3) : tout le journal du démarrage d'installation, en mémoire, était perdu. RAMlog
# est donc retiré ici : /var/log sur la carte dès le premier démarrage. La désinstallation de
# DietPi, qui passe quand même, ne trouve plus rien à défaire. INDEX_LOGGING à 0 dans
# .installed : à -1 (RAMlog), le cron horaire de DietPi viderait /var/log (dietpi-logclear 1).
sed -i '/^[^#]*[[:blank:]]\/var\/log[[:blank:]]/d' /etc/fstab
systemctl disable dietpi-ramlog.service 2>/dev/null || true
if [ -f /boot/dietpi/.installed ]; then
  sed -i '/^[[:blank:]]*aSOFTWARE_INSTALL_STATE\[\(103\|dietpiramlog\)\]=/d' /boot/dietpi/.installed
  sed -i 's/^[[:blank:]]*INDEX_LOGGING=.*/INDEX_LOGGING=0/' /boot/dietpi/.installed
fi
if grep -q '^[^#]*[[:blank:]]/var/log[[:blank:]]' /etc/fstab ||
  [ -n "$(find /etc/systemd/system -path '*.wants/dietpi-ramlog.service' -print -quit)" ]; then
  echo "DietPi-RAMlog toujours là (fstab ou unité activée)" >&2
  exit 1
fi
mkdir -p /etc/systemd/journald.conf.d /var/log/journal
cat > /etc/systemd/journald.conf.d/nabz.conf <<'FIN'
# nabz (image) : journal persistant, 40 Mo au plus.
[Journal]
Storage=persistent
SystemMaxUse=40M
FIN

# Pendant ses installations (le premier démarrage, après le Wi-Fi), DietPi arrête les services
# qu'il connaît (dietpi-services stop), dont nginx et PostgreSQL : l'interface ne répondait plus
# pendant une dizaine de minutes. Les deux sont exclus de ses arrêts (fichier lu par
# dietpi-services, lignes « - service »), comme sa documentation le prévoit.
cat > /boot/dietpi/.dietpi-services_include_exclude <<'FIN'
# DietPi-Services Include/Exclude configuration
# nabz (image) : nginx et PostgreSQL restent en marche pendant les installations de DietPi,
# pour que l'interface du lapin réponde toujours.
- nginx
- postgresql
FIN

# L'heure de départ du lapin avant l'heure du réseau (fake-hwclock) : la date de fabrication,
# pas celle de l'image de DietPi.
if [ -e /etc/fake-hwclock.data ]; then date -u '+%Y-%m-%d %H:%M:%S' > /etc/fake-hwclock.data; fi

# La partition de démarrage lisible par root seul (vfat n'a pas de droits par fichier : fmask et
# dmask du montage) : dietpi.txt y est. Et montée à la demande (x-systemd.automount), au premier
# accès, au lieu de retenir local-fs.target, donc tout le démarrage, le temps que udev, occupé à
# charger le Wi-Fi, le Bluetooth et le son, crée son périphérique, puis du fsck de la partition
# (gardé : le lapin est souvent débranché, et config.txt y est) : jusqu'à 4 s de gagnées sur un
# Pi Zero W (estimé d'après un démarrage mesuré : racine prête à 14,2 s, ce montage à 21,3 s).
# Le premier accès est celui de nabboot (RequiresMountsFor=/boot/firmware, qui attend le
# montage) ; ensuite, DietPi, nabz-pilotes, les crochets du noyau et activer-bluetooth.sh la
# trouvent montée, ou la font monter en la lisant. x-systemd.device-timeout=5min : au premier
# démarrage, l'agrandissement de la racine par DietPi retarde udev (plus de 90 s sous qemu) ;
# avec l'attente par défaut (90 s), le montage, donc nabboot, échouait au lieu d'attendre.
# Le premier démarrage de DietPi ne réécrit pas cette ligne ; dietpi-drive_manager, s'il est
# lancé plus tard (à la main, ou par dietpi-config), refait le fstab et peut la perdre (voir
# README.md). Tout ce qui lit la partition (DietPi, nabboot, les crochets du noyau) tourne en
# root. La seule ligne vfat de /boot/firmware : ses fmask=, dmask=, x-systemd.automount et
# x-systemd.device-timeout= éventuels remplacés.
awk '$1 !~ /^#/ && $2 == "/boot/firmware" && $3 == "vfat" {
       n = split($4, options, ",")
       $4 = ""
       for (i = 1; i <= n; i++) {
         if (options[i] !~ /^([fd]mask=|x-systemd\.automount$|x-systemd\.device-timeout=)/) $4 = $4 options[i] ","
       }
       $4 = $4 "fmask=0077,dmask=0077,x-systemd.automount,x-systemd.device-timeout=5min"
       lignes++
     }
     { print }
     END { exit (lignes != 1) }' /etc/fstab > /etc/fstab.nouveau || {
  rm -f /etc/fstab.nouveau
  echo "/etc/fstab : une seule ligne vfat pour /boot/firmware attendue" >&2
  exit 1
}
mv /etc/fstab.nouveau /etc/fstab
# Ce qu'il y a dans l'image, pour s'y retrouver (rien d'unique).
cat > /boot/firmware/nabz-image.txt <<FIN
nabz $version, image DietPi Trixie $carte
Paquet : $source_paquet
Base : $image_dietpi (sha256 $sha256_dietpi)
Noyau : $noyau_demarre (installés : $noyaux)
Pilotes : forks de Wulfaz (github.com/Wulfaz),
  épinglés dans /opt/nabz/share/nabz-pilotes/pilotes.txt
Fabriquée le $(date -u +%Y-%m-%d) par nabz-rs/image/fabriquer-image.sh (dépôt $commit)
Fichier : $fichier_image
FIN

echo "== Nettoyage : rien d'unique ni de propre à la fabrication"
rm -rf /root/nabz-image
# Clés d'hôte SSH, toutes : nabz-premier-demarrage les crée au premier démarrage. DietPi ne
# régénère que celles qui existent (dietpi-firstboot.bash, lignes 248 à 260, DietPi v10.9.3).
find /etc/dropbear /etc/ssh -name '*host_key*' -delete 2>/dev/null || true
# machine-id : vide, pas absent. La racine est montée en lecture seule au démarrage : absent,
# systemd refuse de démarrer (« System cannot boot: Missing /etc/machine-id and /etc is mounted
# read-only ») ; vide, il en monte un provisoire par-dessus, puis l'écrit une fois la racine en
# écriture, sans traiter ce démarrage comme un premier démarrage (machine-id(5) : pas de
# « systemctl preset-all », qui activerait les unités que l'image laisse désactivées). DietPi le
# refait ensuite (dietpi-firstboot). L'image de DietPi en a un (le même sur toutes les cartes).
: > /etc/machine-id
rm -f /var/lib/dbus/machine-id /var/lib/systemd/random-seed
# Certificat « snakeoil » de PostgreSQL (clé privée) : retiré, refait au premier démarrage.
rm -f /etc/ssl/private/ssl-cert-snakeoil.key /etc/ssl/certs/ssl-cert-snakeoil.pem
rm -rf /var/lib/bluetooth
# Journaux des compilations des pilotes (chemins de la fabrication). Les marques restent (une
# par noyau, les commits compilés) : sans elles, nabz-pilotes --aligner recompilerait tout à
# la première mise à jour.
rm -f /var/lib/nabz/pilotes/compilation-*.log
# Journaux, historiques, caches d'apt.
find /var/log -type f -delete
rm -rf /var/cache/apt/archives/*.deb /var/lib/apt/lists/* /var/tmp/*
rm -f /root/.lesshst /root/.wget-hsts /root/.gitconfig
rm -rf /root/.gnupg /root/.cache
# Historiques (shell, psql…) de root, des utilisateurs et du rôle postgres ; secret des
# identifiants de systemd, baux DHCP.
find /root /home /var/lib/postgresql -name '.*history' -type f -delete 2>/dev/null || true
rm -f /var/lib/systemd/credential.secret /var/lib/dhcp/*
echo "image finie"
