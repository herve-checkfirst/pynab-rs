#!/bin/sh
# Signe une version publiée en brouillon par la CI GitHub (github-release.yml), puis la publie.
# Sur le PC de celui qui publie, jamais en CI : la clé privée ne quitte pas ce PC.
#
#   nabz-rs/paquet/signer-version.sh vX.Y.Z
#   nabz-rs/paquet/signer-version.sh --image vX.Y.Z [armv6|armv7]
#
# 1. télécharge SHA256SUMS et les archives du brouillon de l'étiquette (gh) ;
# 2. vérifie les sommes des archives ;
# 3. signe SHA256SUMS (Ed25519, openssl : la phrase de passe de la clé est demandée par
#    openssl, jamais affichée), puis vérifie la signature avec la clé publique du dépôt
#    (signature-versions.pub, celle que les lapins emploient) ;
# 4. joint SHA256SUMS.sig au brouillon, puis le publie : il devient la dernière version, que
#    nabz-upgrade trouve.
#
# Avec --image, une fois l'image de carte SD jointe à la version publiée (github-image.yml) :
# télécharge l'image et sa somme (nabz-X.Y.Z-dietpi-trixie-ARCH-AAAAMMJJ-COMMIT.img.xz et
# .sha256 : une seule image par version et par architecture), vérifie la somme, signe le fichier .sha256 et joint sa signature (.sha256.sig), vérifiée de même.
# Elle atteste que celui qui publie a vérifié l'image produite par la CI (à partir des archives
# signées) et l'a prise pour la sienne ; pas que la CI elle-même était saine. L'architecture
# désigne la carte : armv6 (Pi Zero W, par défaut) ou armv7 (Pi Zero 2 W) ; on signe chaque
# image par un appel. Elle se vérifie
# avec la clé publique du dépôt (docs/installation.md, « Vérifier l'image »).
#
# Réglages : NABZ_CLE_SIGNATURE (clé privée, défaut ~/.config/nabz/signature-versions.pem),
# NABZ_DEPOT_GITHUB (dépôt des versions, défaut herve-checkfirst/pynab-rs). Demande gh (connecté
# au dépôt), OpenSSL 3 au moins et sha256sum. Voir docs/dev/publier.md, « Signature des versions ».
set -eu
ici=$(cd "$(dirname "$0")" && pwd)
CLE=${NABZ_CLE_SIGNATURE:-$HOME/.config/nabz/signature-versions.pem}
DEPOT=${NABZ_DEPOT_GITHUB:-herve-checkfirst/pynab-rs}
CLE_PUBLIQUE=$ici/signature-versions.pub

usage() {
  echo "usage : signer-version.sh vX.Y.Z           (l'étiquette d'une version en brouillon)" >&2
  echo "        signer-version.sh --image vX.Y.Z [armv6|armv7]" >&2
  echo "                                   (son image de carte SD, une fois jointe ; armv6 par défaut)" >&2
}

image=0
arch=armv6
if [ "${1:-}" = --image ]; then
  image=1
  shift
  case ${2:-armv6} in
    armv6 | armv7) arch=${2:-armv6} ;;
    *) usage; exit 2 ;;
  esac
  [ $# -le 2 ] || { usage; exit 2; }
else
  [ $# -le 1 ] || { usage; exit 2; }
fi
etiquette=${1:-}
version=${etiquette#v}
# Même règle que version_valide de nabz-upgrade : trois nombres.
case $etiquette in
  v*) ;;
  *) usage; exit 2 ;;
esac
case $version in
  '' | *[!0-9.]* | .* | *. | *..*) usage; exit 2 ;;
esac
[ "$(echo "$version" | tr -cd . | wc -c)" -eq 2 ] || { usage; exit 2; }
for outil in gh openssl sha256sum; do
  command -v "$outil" >/dev/null || { echo "$outil absent" >&2; exit 1; }
done
# Signature Ed25519 en ligne de commande (pkeyutl -rawin) : OpenSSL 3 au moins.
openssl_majeure=$(openssl version | sed -n 's/^OpenSSL \([0-9]*\)\..*/\1/p')
[ "${openssl_majeure:-0}" -ge 3 ] || {
  echo "OpenSSL 3 au moins requis pour signer en Ed25519 (ici : $(openssl version))" >&2
  exit 1
}
[ -f "$CLE" ] || { echo "clé privée absente : $CLE (voir README, Signature)" >&2; exit 1; }
[ -f "$CLE_PUBLIQUE" ] || { echo "clé publique absente : $CLE_PUBLIQUE (voir README, Signature)" >&2; exit 1; }

# Signe FICHIER dans FICHIER.sig, puis vérifie la signature avec la clé publique du dépôt.
signer() { # FICHIER
  openssl pkeyutl -sign -rawin -inkey "$CLE" -in "$1" -out "$1.sig"
  openssl pkeyutl -verify -pubin -inkey "$CLE_PUBLIQUE" -rawin -in "$1" -sigfile "$1.sig" \
    >/dev/null || {
    echo "la signature ne correspond pas à $CLE_PUBLIQUE : rien n'est publié" >&2
    exit 1
  }
  echo "signature vérifiée avec $CLE_PUBLIQUE"
}

travail=$(mktemp -d)
trap 'rm -rf "$travail"' EXIT HUP INT TERM

if [ $image -eq 1 ]; then
  # Le nom porte la date de fabrication et le commit (fabriquer-image.sh) : lu dans la release.
  motif="nabz-$version-dietpi-trixie-$arch-*.img.xz"
  echo "== Téléchargement de l'image de $etiquette"
  gh release download "$etiquette" --repo "$DEPOT" --dir "$travail" \
    --pattern "$motif" --pattern "$motif.sha256" --pattern "$motif.sha256.sig" || {
    echo "image absente de $etiquette (github-image.yml a-t-il fini ?)" >&2
    exit 1
  }
  set -- "$travail"/nabz-"$version"-dietpi-trixie-"$arch"-*.img.xz
  [ $# -eq 1 ] && [ -f "$1" ] || {
    echo "$etiquette : une et une seule image $motif attendue" >&2
    exit 1
  }
  image=$(basename "$1")
  somme=$image.sha256
  [ -f "$travail/$somme" ] || { echo "$somme absente de $etiquette" >&2; exit 1; }
  [ ! -e "$travail/$somme.sig" ] || { echo "l'image $arch de $etiquette est déjà signée" >&2; exit 1; }
  echo "== Somme"
  # Exactement une ligne, au bon format, pour l'image elle-même : la signature ne couvre rien
  # d'autre (une seconde ligne ferait « vérifier » un autre fichier sous la même signature).
  grep -Eqx "[0-9a-f]{64}  $(printf '%s' "$image" | sed 's/\./\\./g')" "$travail/$somme" &&
    [ "$(grep -c '' "$travail/$somme")" -eq 1 ] || {
    echo "$somme : une seule ligne « <sha256>  $image » attendue" >&2
    exit 1
  }
  (cd "$travail" && sha256sum --strict -c "$somme")
  echo "== Signature"
  signer "$travail/$somme"
  echo "== Publication"
  gh release upload "$etiquette" --repo "$DEPOT" "$travail/$somme.sig"
  echo "image $arch de $etiquette signée sur $DEPOT"
  exit 0
fi

brouillon=$(gh release view "$etiquette" --repo "$DEPOT" --json isDraft --jq .isDraft)
[ "$brouillon" = true ] || {
  echo "$etiquette n'est pas un brouillon sur $DEPOT : rien n'est signé" >&2
  exit 1
}

archive=nabz-$version-armv6.tar.gz
echo "== Téléchargement du brouillon $etiquette"
gh release download "$etiquette" --repo "$DEPOT" --dir "$travail" \
  --pattern SHA256SUMS --pattern "$archive" --pattern "nabz-donnees-$version.tar.gz"
[ ! -e "$travail/SHA256SUMS.sig" ] || { echo "$etiquette est déjà signée" >&2; exit 1; }

echo "== Sommes"
grep -q "  $archive\$" "$travail/SHA256SUMS" || { echo "$archive absente de SHA256SUMS" >&2; exit 1; }
(cd "$travail" && sha256sum -c SHA256SUMS)

echo "== Signature"
signer "$travail/SHA256SUMS"

echo "== Publication"
gh release upload "$etiquette" --repo "$DEPOT" "$travail/SHA256SUMS.sig"
gh release edit "$etiquette" --repo "$DEPOT" --draft=false
echo "$etiquette signée et publiée sur $DEPOT"
