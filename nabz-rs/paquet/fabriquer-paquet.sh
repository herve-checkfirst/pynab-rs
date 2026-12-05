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
#   nabz-VERSION-armv6.tar.gz     les programmes (dossier nabz-VERSION/ : bin, share (dont la
#                                 clé publique des versions, et bascule.sh et la configuration
#                                 par défaut de nabz-wifi), systemd, systemd-shutdown, nginx,
#                                 sbin, sudoers, scripts, pynab (les sons de sons-paquet.txt),
#                                 VERSION, SHA256SUMS du contenu)
#   nabz-donnees-VERSION.tar.gz   les sons et chorégraphies (<app>/sounds, <app>/choreographies,
#                                 à déballer dans /opt/pynab), pour un lapin neuf seulement
#   SHA256SUMS                    les sommes des deux archives (signées ensuite hors de la CI,
#                                 par signer-version.sh)
# Les archives sont reproductibles (ordre, dates et propriétaires fixés). Employé par la CI
# (github-release.yml dans le dépôt public, et la CI de la forge).
#
# La clé publique des versions (signature-versions.pub, voir nabz-rs/README.md, « Signature
# des versions ») est obligatoire : c'est avec elle que le lapin vérifiera les versions
# suivantes. CLE_PUBLIQUE en désigne une autre (essais : test-paquet.sh).
#
# Le modèle des commandes vocales (kws-v1.onnx et kws-v1.json de nabz-rs/kws/modele, ou du
# dossier MODELE_KWS) est facultatif : il n'est pas dans le dépôt public (corpus privé). Sans
# lui, l'archive n'a pas de share/kws : la mise à jour garde le modèle déjà installé sur le
# lapin, et nabd-rs, sans modèle, désactive les commandes vocales.
#
# Les sons ajoutés depuis l'archive des données (sons-paquet.txt, ou le fichier SONS_PAQUET)
# sont aussi dans celle des programmes : une mise à jour les pose dans /opt/pynab.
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
mkdir -p "$p/bin" "$p/share/nabweb" "$p/share/nabz-upgrade" "$p/share/nabz-wifi" "$p/systemd" \
  "$p/systemd-shutdown" "$p/nginx" "$p/sbin" "$p/sudoers"

for binaire in nabz nabd-rs nabz-kws nabweb-rs nabz-wifi; do
  [ -x "$binaires/$binaire" ] || { echo "binaire absent : $binaires/$binaire (./build.sh)" >&2; exit 1; }
  cp "$binaires/$binaire" "$p/bin/"
done
cp "$ici/nabz-upgrade" "$p/bin/"
cp -R "$nabz_rs/nabweb-rs/static" "$p/share/nabweb/static"
# Les deux fichiers du modèle, ou aucun.
if [ -f "$modele_kws/kws-v1.onnx" ] && [ -f "$modele_kws/kws-v1.json" ]; then
  mkdir -p "$p/share/kws"
  cp "$modele_kws/kws-v1.onnx" "$p/share/kws/kws.onnx"
  cp "$modele_kws/kws-v1.json" "$p/share/kws/kws.json"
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
  "$nabz_rs/nabweb-rs/nabweb-upgrade.service" "$ici/nabz-upgrade-reprise.service" \
  "$nabz_rs/nabz-wifi/nabz-wifi.service" "$p/systemd/"
cp "$nabz_rs/nabd-rs/nabboot.shutdown" "$p/systemd-shutdown/nabboot"
cp "$nabz_rs/nabweb-rs/nginx-site.conf" "$p/nginx/nabz"
cp "$nabz_rs/nabweb-rs/nabweb-password" "$nabz_rs/nabweb-rs/nabweb-timezone" "$p/sbin/"
cp "$nabz_rs/nabweb-rs/nabweb.sudoers" "$p/sudoers/nabweb"
cp "$nabz_rs/nabweb-rs/nabweb-password.sudoers" "$p/sudoers/nabweb-password"
cp "$nabz_rs/nabweb-rs/nabweb-volume.sudoers" "$p/sudoers/nabweb-volume"
# Sons ajoutés depuis l'archive des données (sons-paquet.txt) : dans pynab/, au chemin
# qu'ils auront sous /opt/pynab.
grep -v -e '^#' -e '^$' "$sons_paquet" | while read -r son; do
  case $son in
    nab*/sounds/*.mp3) ;;
    *) echo "sons-paquet.txt : chemin refusé : $son" >&2; exit 1 ;;
  esac
  case $son in *..* | *' '*) echo "sons-paquet.txt : chemin refusé : $son" >&2; exit 1 ;; esac
  [ -f "$depot/$son" ] || { echo "sons-paquet.txt : son absent : $son" >&2; exit 1; }
  mkdir -p "$p/pynab/$(dirname "$son")"
  cp "$depot/$son" "$p/pynab/$son"
done
cp "$ici/installer-paquet.sh" "$ici/install.sh" "$ici/retrait-python.sh" "$ici/postgresql-nabz.conf" "$p/"
echo "$version" > "$p/VERSION"
chmod -R u+rwX,go+rX,go-w "$p"
chmod 755 "$p"/bin/* "$p"/sbin/* "$p"/systemd-shutdown/* "$p"/*.sh "$p/share/nabz-wifi/bascule.sh"
(cd "$p" && find . -type f ! -path ./SHA256SUMS -printf '%P\0' | LC_ALL=C sort -z |
  xargs -0 sha256sum > SHA256SUMS)

archiver() { # DOSSIER ARCHIVE NOM…
  dossier=$1 archive=$2
  shift 2
  tar -C "$dossier" --sort=name --owner=0 --group=0 --numeric-owner --mtime="@$date" \
    -cf - "$@" | gzip -n -9 > "$archive"
}
mkdir -p "$sortie"
archiver "$travail" "$sortie/$nom-armv6.tar.gz" "$nom"
archives=$nom-armv6.tar.gz
# Les données des applications, telles que le dépôt les range (chemins de /opt/pynab) ;
# SANS_DONNEES=1 les saute (essais : 250 Mo de sons).
if [ "${SANS_DONNEES:-}" != 1 ]; then
  donnees=$(cd "$depot" && for d in nab*/sounds nab*/choreographies; do
    if [ -d "$d" ]; then echo "$d"; fi
  done)
  [ -n "$donnees" ] || { echo "aucune donnée (nab*/sounds, nab*/choreographies) dans $depot" >&2; exit 1; }
  # shellcheck disable=SC2086 # une liste de dossiers sans espaces
  archiver "$depot" "$sortie/nabz-donnees-$version.tar.gz" $donnees
  archives="$archives nabz-donnees-$version.tar.gz"
fi
# shellcheck disable=SC2086
(cd "$sortie" && sha256sum $archives > SHA256SUMS && ls -l $archives SHA256SUMS)
