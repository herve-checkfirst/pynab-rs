#!/bin/sh
# Fabrique l'archive d'une version de nabz pour le lapin, à partir des binaires ARMv6 et des
# fichiers du dépôt :
#
#   nabz-rs/paquet/fabriquer-paquet.sh VERSION [BINAIRES] [SORTIE]
#
#   VERSION   trois nombres (0.2.0), sans le « v » de l'étiquette
#   BINAIRES  dossier des binaires (défaut : target/arm-unknown-linux-musleabihf/release)
#   SORTIE    dossier des archives (défaut : target/paquet)
#
# Écrit dans SORTIE :
#   nabz-VERSION-armv6.tar.gz     les programmes (dossier nabz-VERSION/ : bin (dont nabzctl,
#                                 nabz-bt et nabz-piper), share (dont la clé publique des
#                                 versions, bascule.sh et la configuration par défaut de
#                                 nabz-wifi, le resolv.conf des
#                                 services tiers, nabz-bt : activer-bluetooth.sh et sa règle
#                                 udev, et nabz-netplan, le netplan qui n'a rien à générer
#                                 sans fichier netplan), applis (les applications tierces livrées avec nabz :
#                                 manifeste et programme), systemd (dont la surcharge de
#                                 nabblockly.service), systemd-generators (PostgreSQL
#                                 sans pg_ctlcluster), systemd-shutdown, nginx, sbin (dont le
#                                 lanceur de nabzctl et nabz-cle-secrete), sudoers, scripts,
#                                 share/nabz-pilotes (nabz-pilotes, le crochet du noyau que
#                                 pose install.sh, et pilotes.txt, les pilotes épinglés),
#                                 donnees (les sons de sons-paquet.txt), VERSION, SHA256SUMS
#                                 du contenu)
#   nabz-donnees-VERSION.tar.gz   les sons et chorégraphies du dossier donnees/ du dépôt
#                                 (<service>/sounds, <service>/choreographies, à déballer dans
#                                 /opt/nabz/donnees), pour un lapin neuf seulement
#   SHA256SUMS                    les sommes des deux archives (signées ensuite hors de la CI,
#                                 par signer-version.sh)
# Les archives sont reproductibles (ordre, dates et propriétaires fixés). Employé par la CI
# (github-release.yml dans le dépôt public, et la CI de la forge).
#
# La clé publique des versions (signature-versions.pub, voir docs/dev/publier.md, « Signature
# des versions ») est obligatoire : c'est avec elle que le lapin vérifiera les versions
# suivantes. CLE_PUBLIQUE en désigne une autre (essais : test-paquet.sh).
#
# Le modèle des commandes vocales (kws-v1.onnx et kws-v1.json de nabz-rs/kws/modele, ou du
# dossier MODELE_KWS) est dans le dépôt depuis la 1.11 ; il reste facultatif ici. Sans lui,
# l'archive n'a pas de share/kws : la mise à jour garde le modèle déjà installé sur le lapin,
# et nabd-rs, sans modèle, désactive les commandes vocales.
#
# Les sons ajoutés depuis l'archive des données (sons-paquet.txt, ou le fichier SONS_PAQUET)
# sont aussi dans celle des programmes : une mise à jour les pose dans /opt/nabz/donnees.
set -eu
ici=$(cd "$(dirname "$0")" && pwd)
nabz_rs=$(dirname "$ici")
depot=$(dirname "$nabz_rs")
version=${1:-}
binaires=${2:-$nabz_rs/target/arm-unknown-linux-musleabihf/release}
sortie=${3:-$nabz_rs/target/paquet}
cle_publique=${CLE_PUBLIQUE:-$ici/signature-versions.pub}
modele_kws=${MODELE_KWS:-$nabz_rs/kws/modele}
sons_paquet=${SONS_PAQUET:-$ici/sons-paquet.txt}
# Même règle que version_valide de nabz-upgrade : trois nombres.
case $version in
  '' | *[!0-9.]* | .* | *. | *..*) echo "usage : $0 VERSION (ex. 0.2.0) [BINAIRES] [SORTIE]" >&2; exit 2 ;;
esac
[ "$(echo "$version" | tr -cd . | wc -c)" -eq 2 ] || { echo "version : trois nombres" >&2; exit 2; }
[ -f "$cle_publique" ] || {
  echo "clé publique absente : voir README, Signature ($cle_publique)" >&2
  exit 1
}

# Date des fichiers dans l'archive : celle du dernier commit (ou SOURCE_DATE_EPOCH).
date=${SOURCE_DATE_EPOCH:-$(git -C "$depot" log -1 --format=%ct 2>/dev/null || echo 0)}
nom=nabz-$version
travail=$(mktemp -d)
trap 'rm -rf "$travail"' EXIT
p=$travail/$nom
mkdir -p "$p/bin" "$p/share/nabweb" "$p/share/nabz-upgrade" "$p/share/nabz-wifi" "$p/share/applis" \
  "$p/share/nabz-bt" "$p/share/nabz-pilotes" \
  "$p/systemd" "$p/systemd-generators" "$p/systemd-shutdown" "$p/nginx" "$p/sbin" "$p/sudoers" "$p/apt" "$p/udev"

for binaire in nabz nabd-rs nabz-kws nabweb-rs nabz-wifi nabzctl nabz-bt nabz-piper; do
  [ -x "$binaires/$binaire" ] || { echo "binaire absent : $binaires/$binaire (./build.sh)" >&2; exit 1; }
  cp "$binaires/$binaire" "$p/bin/"
done
cp "$ici/nabz-upgrade" "$ici/nabz-systeme" "$ici/nabz-aide-distance" "$p/bin/"
# Le crochet d'apt qui note la mise à jour du système disponible (nabz-systeme noter).
cp "$ici/apt-nabz-systeme.conf" "$p/apt/80nabz-systeme"
# La lecture anticipée de la carte SD (règle udev).
cp "$ici/udev-nabz-lecture-anticipee.rules" "$p/udev/60-nabz-lecture-anticipee.rules"
# Chaque application tierce : son dossier (/opt/nabz/applis/<nom> : manifeste et programme) et
# ses unités (socket et service, arrêtées par défaut).
# Ce sont les dossiers de nabz-rs/applis qui ont un manifeste (docs/applications-tierces.md) ;
# programme nabz-<nom>.
for manifeste in "$nabz_rs"/applis/*/manifeste.json; do
  appli=${manifeste%/manifeste.json}
  appli=${appli##*/}
  [ -x "$binaires/nabz-$appli" ] || { echo "binaire absent : $binaires/nabz-$appli (./build.sh)" >&2; exit 1; }
  mkdir -p "$p/applis/$appli"
  cp "$binaires/nabz-$appli" "$nabz_rs/applis/$appli/manifeste.json" "$p/applis/$appli/"
  cp "$nabz_rs/applis/$appli/nabz-appli-$appli.socket" "$nabz_rs/applis/$appli/nabz-appli-$appli.service" \
    "$p/systemd/"
done
cp -R "$nabz_rs/nabweb-rs/static" "$p/share/nabweb/static"
# Les résolveurs DNS des services tiers (publics, fixes) : leur /etc/resolv.conf, monté en
# lecture seule par l'unité que nabz écrit (applis::SERVICE_RESOLVER).
cp "$nabz_rs/nabweb-rs/applis-resolv.conf" "$p/share/applis/resolv.conf"
# Les deux fichiers du modèle avec sa licence (CC BY-NC 4.0), ou aucun.
if [ -f "$modele_kws/kws-v1.onnx" ] && [ -f "$modele_kws/kws-v1.json" ]; then
  if [ ! -f "$modele_kws/LICENCE-MODELE.md" ]; then
    echo "licence du modèle absente : $modele_kws/LICENCE-MODELE.md" >&2
    exit 1
  fi
  mkdir -p "$p/share/kws"
  cp "$modele_kws/kws-v1.onnx" "$p/share/kws/kws.onnx"
  cp "$modele_kws/kws-v1.json" "$p/share/kws/kws.json"
  cp "$modele_kws/LICENCE-MODELE.md" "$p/share/kws/LICENCE-MODELE.md"
elif [ -e "$modele_kws/kws-v1.onnx" ] || [ -e "$modele_kws/kws-v1.json" ]; then
  echo "modèle des commandes vocales incomplet dans $modele_kws (kws-v1.onnx et kws-v1.json)" >&2
  exit 1
else
  echo "pas de modèle de commandes vocales ($modele_kws) : paquet sans commandes vocales" >&2
fi
cp "$cle_publique" "$p/share/nabz-upgrade/signature-versions.pub"
# bascule.sh (passage de comitup à nabz-wifi, et retour) et nabz-wifi.conf, le modèle de
# /etc/nabz-wifi.conf (posé par installer-paquet.sh seulement s'il n'existe pas).
cp "$nabz_rs/nabz-wifi/bascule.sh" "$nabz_rs/nabz-wifi/nabz-wifi.conf" "$p/share/nabz-wifi/"
cp "$nabz_rs/nabz.service" "$nabz_rs/nabd-rs/nabd-rs.service" "$nabz_rs/nabd-rs/nabboot.service" \
  "$nabz_rs/nabweb-rs/nabweb.service" "$nabz_rs/nabweb-rs/nabweb.socket" \
  "$nabz_rs/nabweb-rs/nabweb-upgrade.service" "$nabz_rs/nabweb-rs/nabweb-restore.service" \
  "$nabz_rs/nabweb-rs/nabweb-systeme.service" "$nabz_rs/nabweb-rs/nabweb-hand-over.service" \
  "$ici/nabz-upgrade-reprise.service" "$ici/nabz-aide-distance.path" "$ici/nabz-aide-distance.service" \
  "$nabz_rs/nabz-wifi/nabz-wifi.service" "$nabz_rs/nabzctl/nabzctl-reprise.service" \
  "$nabz_rs/nabz-bt/nabz-bt.socket" "$nabz_rs/nabz-bt/nabz-bt.service" \
  "$nabz_rs/nabz-bt/nabz-enceinte-bluetoothd.service" \
  "$nabz_rs/nabz-bt/nabz-enceinte-bluealsa.service" \
  "$nabz_rs/nabz-bt/nabz-enceinte-allumer.service" "$p/systemd/"
# Présence Bluetooth (accueil au retour à la maison) : le script lancé à la main, une fois, pour
# préparer le Bluetooth, et la règle udev qu'il pose ; jamais lancé par l'installation.
cp "$nabz_rs/nabz-bt/activer-bluetooth.sh" "$nabz_rs/nabz-bt/99-nabz-serial1.rules" "$p/share/nabz-bt/"
# L'enceinte Bluetooth (éteinte par défaut, allumée depuis la page Services) : son script, la
# configuration de son bluetoothd et sa politique D-Bus.
cp "$nabz_rs/nabz-bt/enceinte.sh" "$nabz_rs/nabz-bt/enceinte.conf" \
  "$nabz_rs/nabz-bt/nabz-enceinte-dbus.conf" "$p/share/nabz-bt/"
# NabBlockly a déménagé avec les données : la surcharge de son unité (celle de pynab).
mkdir -p "$p/systemd/nabblockly.service.d"
cp "$ici/nabblockly-nabz.conf" "$p/systemd/nabblockly.service.d/nabz.conf"
# ifupdown-pre sans le « udevadm settle » forcé par DietPi (voir le fichier).
mkdir -p "$p/systemd/ifupdown-pre.service.d"
cp "$ici/ifupdown-pre-nabz.conf" "$p/systemd/ifupdown-pre.service.d/zz-nabz.conf"
# Le chien de garde matériel, réarmé régulièrement par systemd (voir le fichier).
mkdir -p "$p/systemd/system.conf.d"
cp "$ici/chien-de-garde-nabz.conf" "$p/systemd/system.conf.d/nabz-chien-de-garde.conf"
# La bannière de DietPi à la priorité la plus basse (voir le fichier).
mkdir -p "$p/systemd/dietpi-motd.service.d"
cp "$ici/dietpi-motd-nabz.conf" "$p/systemd/dietpi-motd.service.d/nabz.conf"
# dpkg-db-backup et logrotate : pas de rattrapage pendant le démarrage (voir le fichier).
for minuteur in dpkg-db-backup.timer logrotate.timer; do
  mkdir -p "$p/systemd/$minuteur.d"
  cp "$ici/minuteur-nabz.conf" "$p/systemd/$minuteur.d/nabz.conf"
done
cp "$nabz_rs/nabd-rs/nabboot.shutdown" "$p/systemd-shutdown/nabboot"
# PostgreSQL démarré sans pg_ctlcluster (voir le fichier).
cp "$ici/nabz-postgresql-generator" "$p/systemd-generators/"
cp "$nabz_rs/nabweb-rs/nginx-site.conf" "$p/nginx/nabz"
cp "$nabz_rs/nabweb-rs/nabweb-password" "$nabz_rs/nabweb-rs/nabweb-timezone" \
  "$nabz_rs/nabweb-rs/nabweb-appli" "$nabz_rs/nabweb-rs/nabweb-ssh" \
  "$nabz_rs/nabweb-rs/nabweb-restore" "$p/sbin/"
# nabzctl dans le PATH de root et de sudo : un script qui lance /opt/nabz/bin/nabzctl.
cp "$nabz_rs/nabzctl/nabzctl.sh" "$p/sbin/nabzctl"
# La clé secrète de l'interface, générée par install.sh et au premier démarrage de l'image.
cp "$ici/nabz-cle-secrete" "$p/sbin/"
# L'outil du volume, posé seulement s'il manque (installer-paquet.sh) : pas dans sbin/.
cp "$ici/nabz-volume" "$p/share/nabz-volume"
cp "$ici/nabz-netplan" "$p/share/nabz-netplan"
cp "$nabz_rs/nabweb-rs/nabweb.sudoers" "$p/sudoers/nabweb"
cp "$nabz_rs/nabweb-rs/nabweb-password.sudoers" "$p/sudoers/nabweb-password"
cp "$nabz_rs/nabweb-rs/nabweb-volume.sudoers" "$p/sudoers/nabweb-volume"
cp "$nabz_rs/nabweb-rs/nabweb-ssh.sudoers" "$p/sudoers/nabweb-ssh"
# Sons ajoutés depuis l'archive des données (sons-paquet.txt) : dans donnees/, au même chemin
# que dans le dépôt ; posés dans /opt/nabz/donnees.
grep -v -e '^#' -e '^$' "$sons_paquet" | while read -r son; do
  case $son in
    donnees/nab*/sounds/*.mp3) ;;
    *) echo "sons-paquet.txt : chemin refusé : $son" >&2; exit 1 ;;
  esac
  case $son in *..* | *' '*) echo "sons-paquet.txt : chemin refusé : $son" >&2; exit 1 ;; esac
  [ -f "$depot/$son" ] || { echo "sons-paquet.txt : son absent : $son" >&2; exit 1; }
  mkdir -p "$p/$(dirname "$son")"
  cp "$depot/$son" "$p/$son"
done
cp "$ici/installer-paquet.sh" "$ici/install.sh" "$ici/retrait-python.sh" "$ici/postgresql-nabz.conf" "$p/"
# Les pilotes de la carte sous Trixie : le crochet du noyau, la liste des dépôts épinglés et
# les séries de noyaux validées (nabz-systeme).
cp "$ici/nabz-pilotes" "$ici/pilotes.txt" "$ici/noyaux.txt" "$p/share/nabz-pilotes/"
echo "$version" > "$p/VERSION"
chmod -R u+rwX,go+rX,go-w "$p"
chmod 755 "$p"/bin/* "$p"/sbin/* "$p"/systemd-generators/* "$p"/systemd-shutdown/* "$p"/*.sh "$p/share/nabz-pilotes/nabz-pilotes" \
  "$p/share/nabz-wifi/bascule.sh" \
  "$p/share/nabz-bt/activer-bluetooth.sh" "$p/share/nabz-bt/enceinte.sh" \
  "$p"/applis/*/nabz-*
(cd "$p" && find . -type f ! -path ./SHA256SUMS -printf '%P\0' | LC_ALL=C sort -z |
  xargs -0 sha256sum > SHA256SUMS)

# Droits sans écriture pour le groupe ni les autres, quel que soit l'umask de la copie de
# travail (souvent 002) : tar -x, en root, les pose aussi sur les dossiers existants, et
# nabzctl refuse un dossier de données modifiable par d'autres que root.
archiver() { # DOSSIER ARCHIVE NOM…
  dossier=$1 archive=$2
  shift 2
  tar -C "$dossier" --sort=name --owner=0 --group=0 --numeric-owner --mode=go-w \
    --mtime="@$date" -cf - "$@" | gzip -n -9 > "$archive"
}
mkdir -p "$sortie"
archiver "$travail" "$sortie/$nom-armv6.tar.gz" "$nom"
archives=$nom-armv6.tar.gz
# Les données des services, telles que le dépôt les range dans donnees/ (chemins de
# /opt/nabz/donnees) ; SANS_DONNEES=1 les saute (essais : 250 Mo de sons).
if [ "${SANS_DONNEES:-}" != 1 ]; then
  donnees=$(cd "$depot/donnees" && for d in nab*/sounds nab*/choreographies; do
    if [ -d "$d" ]; then echo "$d"; fi
  done)
  [ -n "$donnees" ] || { echo "aucune donnée (donnees/nab*/sounds, donnees/nab*/choreographies) dans $depot" >&2; exit 1; }
  # shellcheck disable=SC2086 # une liste de dossiers sans espaces
  archiver "$depot/donnees" "$sortie/nabz-donnees-$version.tar.gz" $donnees
  archives="$archives nabz-donnees-$version.tar.gz"
fi
# shellcheck disable=SC2086
(cd "$sortie" && sha256sum $archives > SHA256SUMS && ls -l $archives SHA256SUMS)
