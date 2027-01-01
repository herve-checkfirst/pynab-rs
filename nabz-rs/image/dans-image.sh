#!/bin/sh
# Installation de nabz dans l'image, dans le chroot ARM préparé par dans-conteneur.sh (root,
# sans systemd). Ne se lance pas à la main.
#
#   dans-image.sh VERSION
#
#   VERSION  la version de nabz (archives à côté de ce script, dans /root/nabz-image ; leur
#            signature et leurs sommes déjà vérifiées par dans-conteneur.sh, avec la clé du
#            dépôt).
#
# Étapes : aucun service démarré par apt (policy-rc.d), install.sh --image (paquets, dont les
# en-têtes exacts de chaque noyau installé et le méta-paquet qui suit les suivants ; pilotes,
# base, programmes : voir son en-tête), voix Piper du français (téléchargée et vérifiée par
# dans-conteneur.sh), Bluetooth préparé par activer-bluetooth.sh --image,
# nabblockly compilé (arrêté par défaut),
# service du premier démarrage, attente du Wi-Fi avant la suite de DietPi, suivi de
# l'installation (son redémarrage unique, son bonjour), puis nettoyage d'apt.
set -eu
version=$1
ici=/root/nabz-image

# Aucun service démarré par l'installation des paquets (code 101) : pas de systemd ici.
printf '#!/bin/sh\nexit 101\n' > /usr/sbin/policy-rc.d
chmod 755 /usr/sbin/policy-rc.d

# install.sh installe les en-têtes de chaque noyau de l'image et le méta-paquet de la carte
# (linux-headers-rpi-v6 pour le Zero W, linux-headers-rpi-v7 pour le Zero 2 W, déduit des
# linux-image-* installés), qui suit les noyaux à venir : il tire le dernier noyau du dépôt de
# Raspberry Pi (linux-image-rpi-v6 ou -v7 mis à jour), que le Pi démarrera (kernel.img ou
# kernel7.img). Les pilotes sont compilés pour ce nouveau noyau seulement (nabz-pilotes
# --aligner), pas pour celui de DietPi, qui ne démarrera plus.
echo "== nabz $version (install.sh --image)"
cd "$ici"
tar -xzf "nabz-$version-armv6.tar.gz"
cd "nabz-$version"
# Le témoin qu'install.sh --image demande : /run est propre à ce chroot (dans_chroot).
: > /run/nabz-fabrication-image
./install.sh --image "../nabz-donnees-$version.tar.gz"

# La voix Piper du français, vérifiée par dans-conteneur.sh (taille, SHA-256), dans le dossier
# créé par installer-paquet.sh : à nabz, comme lui. Les autres langues : téléchargées par le
# lapin.
echo "== Voix Piper du français (/opt/nabz/donnees/voix-piper)"
install -m 644 -o nabz -g nabz "$ici"/voix-piper/* /opt/nabz/donnees/voix-piper/

echo "== Bluetooth (activer-bluetooth.sh --image)"
/opt/nabz/share/nabz-bt/activer-bluetooth.sh --image

echo "== nabblockly (arrêté par défaut)"
# NabBlockly au commit épinglé, compilé ici avec l'Erlang de Trixie (OTP 27). jiffy 1.1.2 au
# lieu de 1.0.8, dont l'outil précompilé refuse OTP 27 ; versions et sommes des dépendances
# fixées par nabblockly-rebar.lock. Sa distribution Erlang (nom et cookie publics du dépôt)
# n'écoute que sur 127.0.0.1 : sinon, un appareil du réseau local pourrait y lancer du code.
NABBLOCKLY_COMMIT=763756d15909f149ad36405865ea068fd04748f5
blockly=/opt/nabz/donnees/nabblockly
DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends erlang-base \
  erlang-dev erlang-crypto erlang-asn1 erlang-public-key erlang-ssl erlang-inets \
  erlang-syntax-tools erlang-tools erlang-xmerl erlang-eunit rebar3
git clone -q https://github.com/pguyot/nabblockly "$blockly"
git -C "$blockly" checkout -q "$NABBLOCKLY_COMMIT"
sed -i 's/{jiffy, "1.0.8"}/{jiffy, "1.1.2"}/' "$blockly/rebar.config"
grep -q '{jiffy, "1.1.2"}' "$blockly/rebar.config"
install -m 644 "$ici/nabblockly-rebar.lock" "$blockly/rebar.lock"
printf '%s\n' '-kernel inet_dist_use_interface {127,0,0,1}' >> "$blockly/config/vm.args"
(cd "$blockly" && HOME=/root rebar3 release)
rm -rf /root/.cache/rebar3
install -m 644 "$ici/nabblockly.service" /lib/systemd/system/nabblockly.service
# epmd (paquet erlang-base, activé par epmd.socket) écouterait sur toutes les interfaces.
install -d -m 755 /etc/systemd/system/epmd.socket.d
printf '[Socket]\nListenStream=\nListenStream=127.0.0.1:4369\n' \
  > /etc/systemd/system/epmd.socket.d/nabz.conf
# epmd ne sert qu'à NabBlockly, arrêté par défaut : pas lancé au démarrage (epmd.service
# désactivé), sa socket (127.0.0.1) le lance quand NabBlockly le demande. disable suit
# « Also=epmd.socket » de l'unité de Debian : la socket est réactivée juste après.
systemctl disable epmd.service
systemctl enable epmd.socket

echo "== Premier démarrage : nabz-premier-demarrage.service"
install -m 755 "$ici/premier-demarrage.sh" /usr/local/sbin/nabz-premier-demarrage
install -m 644 "$ici/nabz-premier-demarrage.service" /etc/systemd/system/nabz-premier-demarrage.service
# PostgreSQL attend son certificat, refait au premier démarrage : toutes les instances
# (postgresql@<version>-main) passent après.
install -d -m 755 /etc/systemd/system/postgresql@.service.d
printf '[Unit]\nAfter=nabz-premier-demarrage.service\n' \
  > /etc/systemd/system/postgresql@.service.d/nabz-premier-demarrage.conf
systemctl enable nabz-premier-demarrage.service
# nabboot redémarre le lapin s'il faut changer de pilote du lecteur NFC : pas au milieu du
# premier démarrage de DietPi (mots de passe, réseau, clés), seulement après.
install -d -m 755 /etc/systemd/system/nabboot.service.d
printf '[Unit]\nAfter=dietpi-firstboot.service\n' \
  > /etc/systemd/system/nabboot.service.d/nabz-image.conf
# La suite du premier démarrage de DietPi (autologin de tty1) attend le Wi-Fi de nabz-wifi.
echo "== Premier démarrage : la suite de DietPi attend le Wi-Fi (nabz-attente-reseau)"
install -m 755 "$ici/attente-reseau.sh" /usr/local/sbin/nabz-attente-reseau
install -m 644 "$ici/nabz-attente-reseau.service" /etc/systemd/system/
install -d -m 755 /etc/systemd/system/getty@tty1.service.d
printf '[Unit]\nWants=nabz-attente-reseau.service\nAfter=nabz-attente-reseau.service\n' \
  > /etc/systemd/system/getty@tty1.service.d/nabz-attente-reseau.conf
# Animation pendant l'installation de DietPi, puis un seul redémarrage s'il le faut (nouveau
# noyau, ou pilote du lecteur NFC changé par nabboot pendant l'installation), puis bonjour.
install -m 755 "$ici/suivi-installation.sh" /usr/local/sbin/nabz-suivi-installation
install -m 644 "$ici/nabz-suivi-installation.service" /etc/systemd/system/
systemctl enable nabz-suivi-installation.service

echo "== Nettoyage d'apt"
apt-get clean
rm -f /usr/sbin/policy-rc.d
echo "nabz $version installé dans l'image"
