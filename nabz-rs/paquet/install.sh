#!/bin/sh
# Installation de nabz sur un lapin neuf (Raspberry Pi Zero W, DietPi ou Raspberry Pi OS 11, ou
# DietPi sous Debian 13 Trixie),
# sans Python, à partir des archives d'une version publiée, posées dans un même dossier avec
# SHA256SUMS et SHA256SUMS.sig. En root, dans le dossier déballé de l'archive des programmes :
#
#   tar -xzf nabz-X.Y.Z-armv6.tar.gz && cd nabz-X.Y.Z
#   ./install.sh ../nabz-donnees-X.Y.Z.tar.gz
#
# Relançable : chaque étape vérifie ce qui est déjà fait.
#
# Étapes, reprises de l'installation de pynab sauf Python et Django :
#  1. vérifications (root, Pi Zero), signature de SHA256SUMS (SHA256SUMS et SHA256SUMS.sig à
#     côté de l'archive des données, vérifiés par le nabweb-rs et la clé de l'archive), sommes
#     SHA256 des archives et de leur contenu ;
#  2. paquets du système : PostgreSQL, nginx, sudo, curl, outils ALSA, espeak-ng, de quoi
#     compiler les pilotes (en-têtes de chaque noyau installé, dtc, libasound2-dev pour
#     tagtagtag-mixerd) ; NetworkManager et dnsmasq-base pour nabz-wifi (voir plus bas) ;
#  3. pilotes du noyau (son wm8960, oreilles, NFC st25r391x ou RFID cr14), compilés depuis
#     leurs dépôts (voir « Pilotes » plus bas), i2c-dev, et le crochet nabz-pilotes qui les
#     recompile à chaque noyau installé par apt ;
#  4. utilisateurs nabz et nabweb, clé secrète de l'interface (/etc/pynab/secret_key) ;
#  5. PostgreSQL : rôle et base pynab ; accès par la socket locale en « peer », les
#     utilisateurs du système nabz, nabweb et root étant associés au rôle pynab (carte nabz de
#     pg_ident.conf) ;
#  6. programmes (installer-paquet.sh), schéma de la base (nabweb-rs migrate) ;
#  7. données (sons et chorégraphies) dans le dossier des données, /opt/nabz/donnees ; après
#     les programmes, parce que sur un lapin qui aurait encore /opt/pynab, installer-paquet.sh
#     déménage d'abord ses données vers ce dossier ;
#  8. services activés et démarrés, annonce Avahi ;
#  9. Wi-Fi : nabz-wifi activé à la place de comitup (comitup, s'il est là, est désactivé, pas
#     désinstallé).
# Puis choisir le mot de passe de l'interface : /opt/nabz/bin/nabweb-rs password
#
# Wi-Fi : nabz-wifi (nabz-wifi/README.md) passe par NetworkManager. L'installation se fait
# souvent par le Wi-Fi : rien ne doit couper la connexion en cours.
#  - NetworkManager absent (Raspberry Pi OS Lite : dhcpcd et wpa_supplicant) : il est installé
#    sans être démarré (policy-rc.d), activé, et dhcpcd désactivé, pour le prochain démarrage.
#    Le réseau de wpa_supplicant.conf n'est pas repris : au redémarrage, nabz-wifi ne connaît
#    aucun réseau et ouvre son point d'accès Nabaztag-<nnn> (nez rouge) ; le choisir sur le
#    portail (http://10.41.0.1/).
#  - NetworkManager déjà là et le lapin client Wi-Fi (« nabz-wifi check ») : comitup est arrêté
#    et désactivé, nabz-wifi activé et démarré ; il trouve la connexion et la surveille.
#  - Sinon : comitup désactivé, nabz-wifi activé ; la bascule se fait au prochain démarrage.
# L'identifiant du lapin (le <nnn> du point d'accès) n'est pas créé ici : nabz-wifi le tire au
# hasard à son premier démarrage, ou le reprend de comitup (/var/lib/comitup/comitup.json),
# et le garde dans /var/lib/nabz/wifi.json. /etc/nabz-wifi.conf est posée par
# installer-paquet.sh si elle manque (jamais écrasée).
#
# --image : installation dans l'image d'une carte SD en cours de fabrication, dans un chroot
# (nabz-rs/image/fabriquer-image.sh), sans systemd ni matériel. Ce qui suit change :
#  - aucun service démarré ni redémarré, seulement activés ; PostgreSQL démarré par
#    pg_ctlcluster le temps de créer la base et son schéma, puis arrêté proprement à la fin
#    (en cas d'échec, le chroot de la fabrication tue tout ce qui y tourne encore) ;
#  - SHA256SUMS.sig n'est pas vérifiée ici : la fabrication l'a déjà fait, avec la clé du
#    dépôt, avant d'entrer dans l'image (un paquet local non signé y est accepté) ; les sommes
#    le sont toujours ;
#  - tous les pilotes compilés (rien n'est détecté dans un chroot), pour le plus récent des
#    noyaux de l'image (/lib/modules), celui qu'elle démarre, pas celui de la machine qui
#    fabrique ;
#  - pas de clé secrète de l'interface : elle est générée au premier démarrage du lapin (rien
#    d'unique dans l'image) ;
#  - NetworkManager installé (policy-rc.d de dans-image.sh : rien n'est démarré) et activé avec
#    nabz-wifi : au premier démarrage, sans réseau connu, le point d'accès Nabaztag-<nnn> et
#    son portail s'ouvrent. DietPi est tenu à l'écart du réseau (nabz-rs/image/finir-image.sh)
#    et la suite de son premier démarrage attend le Wi-Fi (nabz-rs/image/attente-reseau.sh).
#
# Pilotes, choisis selon le système (/etc/os-release), pas selon le noyau : sous Raspbian 11
# (bullseye), ceux de pguyot (noyau 5.15 et ses en-têtes à garder bloqués par apt-mark hold) ;
# sous un système plus récent (Debian 13 Trixie : noyau 6.18), les forks de Wulfaz portés au
# noyau 6 (branche kernel-6.18), épinglés par commit dans share/nabz-pilotes/pilotes.txt,
# compilés par nabz-pilotes, qui est aussi posé en crochet du noyau. Sous Trixie, la
# partition FAT est sur /boot/firmware : config.txt y est lu, et /boot/overlays, où les
# Makefile des pilotes posent leurs overlays, est un lien vers firmware/overlays.
#
# Pas encore essayé sur un lapin. Non vérifiable sans matériel : la carte son, la compilation
# et le chargement des pilotes, les LED, les oreilles, le lecteur NFC, le redémarrage demandé à la fin. L'outil de
# volume /usr/local/sbin/nabz-volume (paquet/nabz-volume, par tagtagtag-mixerd) est posé par
# installer-paquet.sh s'il manque. Le Wi-Fi par
# nabz-wifi non plus : le passage de dhcpcd à NetworkManager, et DietPi, dont le réseau passe
# par ifupdown (wlan0 déclaré dans /etc/network/interfaces : NetworkManager le laisse ; à
# retirer à la main).
set -eu
if [ "$(id -u)" -ne 0 ]; then
  echo "à lancer en root" >&2
  exit 1
fi
image=0
if [ "${1:-}" = --image ]; then
  image=1
  shift
  # Seulement dans la fabrication de l'image (dans-image.sh pose ce témoin, dans le /run du
  # chroot) : sur un lapin, --image laisserait PostgreSQL et les services arrêtés.
  [ -e /run/nabz-fabrication-image ] || {
    echo "--image ne sert qu'à la fabrication de l'image (nabz-rs/image/fabriquer-image.sh)" >&2
    exit 2
  }
fi
if [ $# -ne 1 ] || [ ! -f "$1" ]; then
  echo "usage : $0 [--image] nabz-donnees-X.Y.Z.tar.gz (les sons, publiés avec la version)" >&2
  exit 2
fi
# Chemin absolu de l'archive des données, avant de changer de dossier.
ARCHIVE_DONNEES=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
PUBLICATION=$(dirname "$ARCHIVE_DONNEES")
cd "$(dirname "$0")"
SOURCES=/opt
# Le config.txt que lit le microprogramme : /boot/firmware sous Debian 13 Trixie, /boot sous
# Raspbian 11.
CONFIG_TXT=/boot/config.txt
[ -f /boot/firmware/config.txt ] && CONFIG_TXT=/boot/firmware/config.txt
# Pilotes compilés, ou Wi-Fi à basculer au prochain démarrage : redémarrage demandé à la fin.
pilotes=0
wifi_au_demarrage=0

echo "ATTENTION : install.sh n'a pas encore été essayé sur un lapin."
[ -f VERSION ] && [ -x installer-paquet.sh ] || {
  echo "à lancer depuis le dossier déballé de l'archive nabz-X.Y.Z-armv6.tar.gz" >&2
  exit 1
}
version=$(tr -d ' \r\n' < VERSION)
[ $image -eq 1 ] || grep -q "Raspberry Pi Zero" /proc/cpuinfo 2>/dev/null ||
  echo "ATTENTION : prévu pour un Raspberry Pi Zero W ; on continue."

echo "== Vérification des archives"
[ -f "$PUBLICATION/SHA256SUMS" ] || {
  echo "SHA256SUMS absent de $PUBLICATION (publié avec les archives)" >&2
  exit 1
}
if [ $image -eq 1 ]; then
  echo "image : signature vérifiée par la fabrication (clé du dépôt), ici les sommes seules"
elif [ ! -f "$PUBLICATION/SHA256SUMS.sig" ]; then
  echo "SHA256SUMS.sig absent de $PUBLICATION (publié avec les archives)" >&2
  exit 1
fi
# Installation neuve : la clé et le vérificateur sont ceux de cette archive. La confiance
# repose donc sur la clé publique du dépôt : comparer l'empreinte affichée avec celle de
# nabz-rs/paquet/signature-versions.pub (voir docs/dev/publier.md, « Signature des versions »).
# nabweb-rs vérifie l'Ed25519 : l'OpenSSL 1.1.1 de Raspbian 11 ne le sait pas.
echo "clé publique de l'archive : $(sha256sum share/nabz-upgrade/signature-versions.pub | cut -d' ' -f1)"
if [ $image -eq 0 ]; then
  ./bin/nabweb-rs verify-signature share/nabz-upgrade/signature-versions.pub \
    "$PUBLICATION/SHA256SUMS" "$PUBLICATION/SHA256SUMS.sig" || {
    echo "signature de SHA256SUMS fausse : rien n'est installé" >&2
    exit 1
  }
  echo "signature de SHA256SUMS vérifiée"
fi
grep -q "  $(basename "$ARCHIVE_DONNEES")\$" "$PUBLICATION/SHA256SUMS" || {
  echo "$(basename "$ARCHIVE_DONNEES") absente de SHA256SUMS" >&2
  exit 1
}
# Les archives présentes (celle des programmes peut avoir été déballée ailleurs).
(cd "$PUBLICATION" && sha256sum -c --ignore-missing SHA256SUMS)
sha256sum -c --quiet SHA256SUMS

# Les en-têtes des noyaux installés : raspberrypi-kernel-headers sous Raspbian 11 (un paquet
# pour tous) ; sinon, pour chaque paquet linux-image-* installé, son linux-headers-* (le
# méta-paquet, linux-headers-rpi-v6, suit les noyaux à venir ; celui de la version, les
# en-têtes exacts du noyau installé), s'il ne l'est pas déjà : install.sh relancé ne demande
# pas à apt les métapaquets que la mise à jour du système a bloqués (nabz-systeme), qu'il
# refuserait de changer.
# Installé : « install ok installed », ou « hold ok installed » (apt-mark hold : ii ou hi).
entetes_des_noyaux() {
  case $(dpkg-query -W -f '${Status}' raspberrypi-kernel 2>/dev/null) in
    *" ok installed")
      echo raspberrypi-kernel-headers
      return
      ;;
  esac
  paquets=$(dpkg-query -W -f '${db:Status-Abbrev} ${Package}\n' 'linux-image-*' 'linux-headers-*' \
    2>/dev/null | awk '$1 ~ /^[ih]i$/ { print $2 }')
  if ! printf '%s\n' "$paquets" | grep -q '^linux-image-'; then
    echo raspberrypi-kernel-headers
    return
  fi
  printf '%s\n' "$paquets" | awk '
    /^linux-headers-/ { installes[$0] = 1 }
    /^linux-image-/ { sub("^linux-image-", "linux-headers-"); voulus[$0] = 1 }
    END { for (p in voulus) if (!(p in installes)) print p }'
}

echo "== Paquets du système"
apt-get update
# shellcheck disable=SC2046 # une liste de noms de paquets
# logrotate : les journaux de /var/log bornés (sur la carte, sans DietPi-RAMlog).
# espeak-ng : les phonèmes des voix que le lapin calcule lui-même (nabz-piper) ; les lapins déjà
# en service le reçoivent après leur mise à jour (PAQUETS de nabz-systeme, pour « ajouter »).
apt-get install -y --no-install-recommends postgresql nginx sudo curl alsa-utils \
  avahi-daemon git build-essential device-tree-compiler libasound2-dev dnsmasq-base logrotate \
  espeak-ng $(entetes_des_noyaux)
# nabz-wifi : NetworkManager, installé sans être démarré s'il manque (voir l'en-tête).
# dnsmasq-base : le programme dnsmasq, que nabz-wifi lance lui-même, sans le service dnsmasq.
nm_neuf=0
if [ ! -x /usr/sbin/NetworkManager ]; then
  nm_neuf=1
  if [ -e /usr/sbin/policy-rc.d ]; then
    apt-get install -y --no-install-recommends network-manager
  else
    # Code 101 : aucun service démarré par l'installation des paquets.
    printf '#!/bin/sh\nexit 101\n' > /usr/sbin/policy-rc.d
    chmod 755 /usr/sbin/policy-rc.d
    code=0
    apt-get install -y --no-install-recommends network-manager || code=$?
    rm -f /usr/sbin/policy-rc.d
    [ "$code" -eq 0 ] || exit "$code"
  fi
  systemctl enable NetworkManager.service
  if systemctl is-enabled --quiet dhcpcd.service 2>/dev/null; then
    systemctl disable dhcpcd.service
  fi
fi
if [ $image -eq 0 ] && grep -q -E '^[^#]*wlan0' /etc/network/interfaces 2>/dev/null; then
  echo "ATTENTION : wlan0 est dans /etc/network/interfaces : NetworkManager le laissera, et" \
    "nabz-wifi ne pourra rien (à retirer à la main)."
fi

echo "== Pilotes du noyau"
# Le système, pas la version du noyau (un Raspbian 11 peut tourner sous un noyau 6.1, pour
# lequel les pilotes de Wulfaz ne sont pas faits) ; dans une image, celui de l'image (le chroot
# lit son /etc/os-release). Raspbian 11 (bullseye) : ceux de pguyot ; tout système plus récent
# (Debian 13 Trixie et après, « trixie » ici) : les pilotes de Wulfaz
# (share/nabz-pilotes/pilotes.txt), compilés par nabz-pilotes.
trixie=0
# shellcheck source=/dev/null
if [ "$(. /etc/os-release && echo "${VERSION_CODENAME:-}")" != bullseye ]; then trixie=1; fi
if [ "$CONFIG_TXT" = /boot/firmware/config.txt ] && [ ! -e /boot/overlays ]; then
  # Les Makefile des pilotes posent leurs overlays dans /boot/overlays.
  ln -s firmware/overlays /boot/overlays
fi
# Rien n'est détecté dans une image : tout y est compilé.
a_compiler=0
if ! aplay -L 2>/dev/null | grep -q tagtagtagsound || [ ! -e /dev/ear0 ] ||
  { [ ! -e /dev/nfc0 ] && [ ! -e /dev/rfid0 ]; }; then
  a_compiler=1
fi
if [ $trixie -eq 1 ]; then
  # Recompilés à chaque noyau qu'apt installe (crochets de l'image et des en-têtes) : des liens
  # vers la copie de /opt/nabz, à jour à chaque mise à jour de nabz.
  for crochet in /etc/kernel/postinst.d /etc/kernel/header_postinst.d; do
    mkdir -p "$crochet"
    ln -sfn /opt/nabz/share/nabz-pilotes/nabz-pilotes "$crochet/nabz-pilotes"
  done
  # Les pilotes au commit de pilotes.txt (clonés s'ils manquent), compilés pour le noyau en
  # service et le plus récent installé (celui qui démarrera), s'ils ne les ont pas encore à ce
  # commit : à l'installation comme quand install.sh est relancé (rien à refaire s'ils sont à
  # jour). Un dossier modifié à la main, un réseau coupé ou une compilation ratée arrêtent
  # l'installation (nabz-pilotes dit quoi faire).
  share/nabz-pilotes/nabz-pilotes --aligner --strict
  if [ $a_compiler -eq 1 ]; then
    pilotes=1
    # Les deux lecteurs se gênent : nabboot (nabd-rs boot) active celui qui est présent.
    sed -i -e "s/^dtoverlay=st25r391x/#dtoverlay=st25r391x/" "$CONFIG_TXT"
  fi
elif [ $a_compiler -eq 1 ]; then
  # Raspbian 11 : les dépôts de pguyot, à leur branche ; le noyau reste bloqué (apt-mark hold).
  pilote() { # DOSSIER DÉPÔT [BRANCHE]
    dossier=$SOURCES/$1
    [ -d "$dossier" ] || git clone ${3:+-b "$3"} "$2" "$dossier"
    for construction in /lib/modules/*/build; do
      noyau=$(basename "$(dirname "$construction")")
      [ -d "/lib/modules/$noyau/kernel" ] || continue
      (cd "$dossier" && make KERNELRELEASE="$noyau" && make install KERNELRELEASE="$noyau" &&
        make clean KERNELRELEASE="$noyau")
    done
    pilotes=1
  }
  if ! aplay -L 2>/dev/null | grep -q tagtagtagsound; then
    pilote wm8960 https://github.com/pguyot/wm8960 tagtagtag-sound
  fi
  [ -e /dev/ear0 ] || pilote tagtagtag-ears https://github.com/pguyot/tagtagtag-ears
  if [ ! -e /dev/nfc0 ] && [ ! -e /dev/rfid0 ]; then
    pilote st25r391x https://github.com/pguyot/st25r391x
    pilote cr14 https://github.com/pguyot/cr14
    sed -i -e "s/^dtoverlay=st25r391x/#dtoverlay=st25r391x/" "$CONFIG_TXT"
  fi
fi
grep -q -E "^i2c-dev" /etc/modules || echo i2c-dev >> /etc/modules

echo "== Utilisateurs et clé"
for utilisateur in nabz nabweb; do
  getent passwd "$utilisateur" >/dev/null ||
    useradd --system --user-group --no-create-home --home-dir /nonexistent \
      --shell /usr/sbin/nologin "$utilisateur"
done
install -d -m 755 /etc/pynab
# Clé des sessions de l'interface : générée une fois sur le lapin (nabz-cle-secrete). Dans une
# image : au premier démarrage (nabz-rs/image/premier-demarrage.sh appelle le même outil).
if [ $image -eq 0 ]; then
  ./sbin/nabz-cle-secrete
fi

echo "== PostgreSQL"
# nabz (nabz.service), nabweb (nabweb.service) et root (nabd-rs, nabweb-rs migrate) se
# connectent par la socket locale (/var/run/postgresql) au rôle pynab : authentification
# « peer » par la carte nabz, en tête de pg_hba.conf (la première ligne qui convient
# s'applique ; les autres bases et rôles gardent la règle de Debian). La base pynab, et
# pynab_restore, celle d'une restauration de nabzctl en cours (le dump y est joué en pynab, par
# nabweb). La ligne d'une installation d'avant (pynab seule) est complétée.
regle='local   pynab,pynab_restore   pynab   peer map=nabz'
for conf in /etc/postgresql/*/main; do
  if grep -q -E '^local[[:space:]]+pynab[[:space:]]+pynab[[:space:]]+peer[[:space:]]+map=nabz$' \
    "$conf/pg_hba.conf"; then
    sed -i.orig -E "s/^local[[:space:]]+pynab[[:space:]]+pynab[[:space:]]+peer[[:space:]]+map=nabz\$/$regle/" \
      "$conf/pg_hba.conf"
  elif ! grep -q -E '^local[[:space:]]+pynab,pynab_restore[[:space:]]+pynab[[:space:]]+peer[[:space:]]+map=nabz' \
    "$conf/pg_hba.conf"; then
    sed -i.orig "1i $regle" "$conf/pg_hba.conf"
  fi
  for utilisateur in nabz nabweb root; do
    grep -q -E "^nabz[[:space:]]+${utilisateur}[[:space:]]+pynab\$" "$conf/pg_ident.conf" ||
      echo "nabz $utilisateur pynab" >> "$conf/pg_ident.conf"
  done
  # Réglages pour le Pi Zero (mémoire, écritures sur la carte SD) : postgresql-nabz.conf.
  install -D -m 644 -o postgres -g postgres postgresql-nabz.conf "$conf/conf.d/nabz.conf"
done
# restart et non reload : shared_buffers et wal_level ne changent qu'au redémarrage. Dans une
# image (chroot, sans systemd) : chaque cluster par pg_ctlcluster, arrêté à la fin.
clusters() {
  for conf in /etc/postgresql/*/main; do
    v=${conf%/main}
    echo "${v##*/}"
  done
}
if [ $image -eq 1 ]; then
  for v in $(clusters); do pg_ctlcluster "$v" main start; done
else
  systemctl restart postgresql
fi
psql_postgres() { runuser -u postgres -- psql -X -t -A -c "$1"; }
if [ "$(psql_postgres "SELECT 1 FROM pg_roles WHERE rolname = 'pynab'")" != 1 ]; then
  psql_postgres "CREATE USER pynab"
fi
if [ "$(psql_postgres "SELECT 1 FROM pg_database WHERE datname = 'pynab'")" != 1 ]; then
  psql_postgres "CREATE DATABASE pynab OWNER=pynab LC_COLLATE='C' LC_CTYPE='C' ENCODING='UTF-8' TEMPLATE template0"
fi

echo "== Programmes"
./installer-paquet.sh .
rm -f /etc/nginx/sites-enabled/default
/opt/nabz/bin/nabweb-rs migrate

echo "== Données (sons, chorégraphies)"
tar -C /opt/nabz/donnees --no-same-owner -xzf "$ARCHIVE_DONNEES"
# Messages reçus et vœux synthétisés : dossiers créés à nabz par installer-paquet.sh ; l'archive
# y dépose des fichiers (.gitkeep), rendus à nabz.
chown -R nabz:nabz /opt/nabz/donnees/nabmessagesd/sounds/nabmessagesd/received \
  /opt/nabz/donnees/nabbirthdayd/sounds/nabbirthdayd/voices

echo "== Services"
systemctl enable nabboot.service nabz-upgrade-reprise.service nabd-rs.service nabz.service \
  nabweb.socket
mkdir -p /var/log/nginx
nginx -t
if [ $image -eq 0 ]; then
  systemctl restart nginx
  for service in nabweb.socket nabd-rs.service nabz.service; do
    systemctl start "$service"
  done
fi
# L'annonce du lapin (http sur le port 80) ; celle de pynab, si elle existe, en tient lieu.
if [ ! -f /etc/avahi/services/nabz.service ] && [ ! -f /etc/avahi/services/pynab.service ]; then
  cat > /etc/avahi/services/nabz.service <<'FIN'
<?xml version="1.0" standalone='no'?><!--*-nxml-*-->
<!DOCTYPE service-group SYSTEM "avahi-service.dtd">
<service-group>
  <name replace-wildcards="yes">Nabaztag rabbit (%h)</name>
  <service>
    <type>_http._tcp</type>
    <port>80</port>
    <txt-record>vendor=violet</txt-record>
    <txt-record>model=tag:tag:tag</txt-record>
  </service>
</service-group>
FIN
fi

if [ $image -eq 1 ]; then
  # Arrêt propre : pas de reprise après panne au premier démarrage du lapin.
  for v in $(clusters); do pg_ctlcluster "$v" main stop; done
  # Le Wi-Fi de l'image : nabz-wifi, sur NetworkManager (activé plus haut).
  systemctl enable nabz-wifi.service
  echo "nabz $version installé dans l'image (services activés, Wi-Fi par nabz-wifi)."
  exit 0
fi

echo "== Wi-Fi : nabz-wifi à la place de comitup"
if [ $nm_neuf -eq 0 ] && /opt/nabz/bin/nabz-wifi check >/dev/null 2>&1; then
  # Client Wi-Fi de NetworkManager : comitup arrêté laisse le réseau tel quel, et nabz-wifi
  # ne fait que surveiller la connexion.
  if systemctl is-enabled --quiet comitup.service 2>/dev/null; then
    systemctl disable --now comitup.service
    systemctl stop comitup-web.service || true
  fi
  systemctl enable nabz-wifi.service
  systemctl restart nabz-wifi.service
else
  # Rien n'est arrêté maintenant : la connexion de l'installation reste.
  if systemctl is-enabled --quiet comitup.service 2>/dev/null; then
    systemctl disable comitup.service
  fi
  systemctl enable nabz-wifi.service
  wifi_au_demarrage=1
fi

echo "nabz $version installé."
echo "L'interface est ouverte à tout appareil du réseau, comme avec pynab. Mot de passe" \
  "facultatif : page Système de l'interface, ou /opt/nabz/bin/nabweb-rs password"
echo "Accueil au retour à la maison (facultatif, Bluetooth) :" \
  "/opt/nabz/share/nabz-bt/activer-bluetooth.sh, puis reboot (docs/accueil.md)."
if [ $pilotes -eq 1 ]; then
  echo "Pilotes installés : redémarrer le lapin (reboot) pour les charger."
fi
if [ $wifi_au_demarrage -eq 1 ]; then
  echo "Wi-Fi : nabz-wifi prendra la main au redémarrage (reboot). S'il ne connaît aucun" \
    "réseau (celui de wpa_supplicant.conf n'est pas repris) : point d'accès Nabaztag-<nnn>" \
    "(nez rouge), puis le réseau à choisir sur le portail http://10.41.0.1/."
fi
