#!/bin/sh
# Installation de nabz sur un lapin neuf (Raspberry Pi Zero W, DietPi ou Raspberry Pi OS 11),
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
#  2. paquets du système : PostgreSQL, nginx, sudo, curl, outils ALSA, de quoi
#     compiler les pilotes ; NetworkManager et dnsmasq-base pour nabz-wifi (voir plus bas) ;
#  3. pilotes du noyau (son wm8960, oreilles, NFC st25r391x ou RFID cr14), compilés depuis
#     leurs dépôts, et i2c-dev ;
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
# Pas encore essayé sur un lapin. Non vérifiable sans matériel : la carte son, la compilation
# et le chargement des pilotes (noyau 5.15 et ses en-têtes, à garder bloqués par apt-mark
# hold), les LED, les oreilles, le lecteur NFC, le redémarrage demandé à la fin. L'outil de
# volume /usr/local/sbin/nabz-volume (tagtagtag-mixerd) n'est pas dans ce dépôt : sans lui, le
# volume de l'interface est indisponible (et sa règle sudo n'est pas posée). Le Wi-Fi par
# nabz-wifi non plus : le passage de dhcpcd à NetworkManager, et DietPi, dont le réseau passe
# par ifupdown (wlan0 déclaré dans /etc/network/interfaces : NetworkManager le laisse ; à
# retirer à la main).
set -eu
if [ "$(id -u)" -ne 0 ]; then
  echo "à lancer en root" >&2
  exit 1
fi
[ -n "${1:-}" ] && [ -f "$1" ] || {
  echo "usage : $0 nabz-donnees-X.Y.Z.tar.gz (les sons, publiés avec la version)" >&2
  exit 2
}
# Chemin absolu de l'archive des données, avant de changer de dossier.
ARCHIVE_DONNEES=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
PUBLICATION=$(dirname "$ARCHIVE_DONNEES")
cd "$(dirname "$0")"
SOURCES=/opt
# Pilotes compilés, ou Wi-Fi à basculer au prochain démarrage : redémarrage demandé à la fin.
pilotes=0
wifi_au_demarrage=0

echo "ATTENTION : install.sh n'a pas encore été essayé sur un lapin."
[ -f VERSION ] && [ -x installer-paquet.sh ] || {
  echo "à lancer depuis le dossier déballé de l'archive nabz-X.Y.Z-armv6.tar.gz" >&2
  exit 1
}
version=$(tr -d ' \r\n' < VERSION)
grep -q "Raspberry Pi Zero" /proc/cpuinfo 2>/dev/null ||
  echo "ATTENTION : prévu pour un Raspberry Pi Zero W ; on continue."

echo "== Vérification des archives"
[ -f "$PUBLICATION/SHA256SUMS" ] || {
  echo "SHA256SUMS absent de $PUBLICATION (publié avec les archives)" >&2
  exit 1
}
[ -f "$PUBLICATION/SHA256SUMS.sig" ] || {
  echo "SHA256SUMS.sig absent de $PUBLICATION (publié avec les archives)" >&2
  exit 1
}
# Installation neuve : la clé et le vérificateur sont ceux de cette archive. La confiance
# repose donc sur la clé publique du dépôt : comparer l'empreinte affichée avec celle de
# nabz-rs/paquet/signature-versions.pub (voir nabz-rs/README.md, « Signature des versions »).
# nabweb-rs vérifie l'Ed25519 : l'OpenSSL 1.1.1 de Raspbian 11 ne le sait pas.
echo "clé publique de l'archive : $(sha256sum share/nabz-upgrade/signature-versions.pub | cut -d' ' -f1)"
./bin/nabweb-rs verify-signature share/nabz-upgrade/signature-versions.pub \
  "$PUBLICATION/SHA256SUMS" "$PUBLICATION/SHA256SUMS.sig" || {
  echo "signature de SHA256SUMS fausse : rien n'est installé" >&2
  exit 1
}
echo "signature de SHA256SUMS vérifiée"
grep -q "  $(basename "$ARCHIVE_DONNEES")\$" "$PUBLICATION/SHA256SUMS" || {
  echo "$(basename "$ARCHIVE_DONNEES") absente de SHA256SUMS" >&2
  exit 1
}
# Les archives présentes (celle des programmes peut avoir été déballée ailleurs).
(cd "$PUBLICATION" && sha256sum -c --ignore-missing SHA256SUMS)
sha256sum -c --quiet SHA256SUMS

echo "== Paquets du système"
apt-get update
apt-get install -y --no-install-recommends postgresql nginx sudo curl alsa-utils \
  avahi-daemon git build-essential raspberrypi-kernel-headers dnsmasq-base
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
if grep -q -E '^[^#]*wlan0' /etc/network/interfaces 2>/dev/null; then
  echo "ATTENTION : wlan0 est dans /etc/network/interfaces : NetworkManager le laissera, et" \
    "nabz-wifi ne pourra rien (à retirer à la main)."
fi

echo "== Pilotes du noyau"
# Chaque pilote est compilé pour chaque noyau dont les en-têtes sont installés.
pilote() { # DOSSIER DÉPÔT [BRANCHE]
  dossier=$SOURCES/$1
  if [ ! -d "$dossier" ]; then
    git clone ${3:+-b "$3"} "$2" "$dossier"
  fi
  for construction in /lib/modules/*/build; do
    noyau=$(basename "$(dirname "$construction")")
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
  # Les deux pilotes se gênent : nabboot (nabd-rs boot) active celui du lecteur présent.
  sed -i -e "s/^dtoverlay=st25r391x/#dtoverlay=st25r391x/" /boot/config.txt
fi
grep -q -E "^i2c-dev" /etc/modules || echo i2c-dev >> /etc/modules

echo "== Utilisateurs et clé"
for utilisateur in nabz nabweb; do
  getent passwd "$utilisateur" >/dev/null ||
    useradd --system --user-group --no-create-home --home-dir /nonexistent \
      --shell /usr/sbin/nologin "$utilisateur"
done
install -d -m 755 /etc/pynab
# Clé des sessions de l'interface : tirée une fois sur le lapin, lisible par root et nabweb.
if [ ! -s /etc/pynab/secret_key ]; then
  (umask 077 && head -c 48 /dev/urandom | base64 | tr -d '\n=' > /etc/pynab/secret_key)
fi
chown root:nabweb /etc/pynab/secret_key
chmod 640 /etc/pynab/secret_key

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
# restart et non reload : shared_buffers et wal_level ne changent qu'au redémarrage.
systemctl restart postgresql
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
systemctl restart nginx
for service in nabweb.socket nabd-rs.service nabz.service; do
  systemctl start "$service"
done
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
echo "Mot de passe de l'interface (sans lui, elle reste fermée) : /opt/nabz/bin/nabweb-rs password"
echo "Accueil par le téléphone (facultatif, Bluetooth) : /opt/nabz/share/nabz-bt/activer-bluetooth.sh," \
  "puis reboot (docs/accueil.md)."
if [ $pilotes -eq 1 ]; then
  echo "Pilotes installés : redémarrer le lapin (reboot) pour les charger."
fi
if [ $wifi_au_demarrage -eq 1 ]; then
  echo "Wi-Fi : nabz-wifi prendra la main au redémarrage (reboot). S'il ne connaît aucun" \
    "réseau (celui de wpa_supplicant.conf n'est pas repris) : point d'accès Nabaztag-<nnn>" \
    "(nez rouge), puis le réseau à choisir sur le portail http://10.41.0.1/."
fi
