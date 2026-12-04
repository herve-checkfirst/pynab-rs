#!/bin/sh
# Signe une version publiée en brouillon par la CI GitHub (github-release.yml), puis la publie.
# Sur le PC de celui qui publie, jamais en CI : la clé privée ne quitte pas ce PC.
#
#   nabz-rs/paquet/signer-version.sh vX.Y.Z
#
# 1. télécharge SHA256SUMS et les archives du brouillon de l'étiquette (gh) ;
# 2. vérifie les sommes des archives ;
# 3. signe SHA256SUMS (Ed25519, openssl : la phrase de passe de la clé est demandée par
#    openssl, jamais affichée), puis vérifie la signature avec la clé publique du dépôt
#    (signature-versions.pub, celle que les lapins emploient) ;
# 4. joint SHA256SUMS.sig au brouillon, puis le publie : il devient la dernière version, que
#    nabz-upgrade trouve.
#
# Réglages : NABZ_CLE_SIGNATURE (clé privée, défaut ~/.config/nabz/signature-versions.pem),
# NABZ_DEPOT_GITHUB (dépôt des versions, défaut herve-checkfirst/pynab-rs). Demande gh (connecté
# au dépôt), OpenSSL 3 au moins et sha256sum. Voir nabz-rs/README.md, « Signature des versions ».
set -eu
ici=$(cd "$(dirname "$0")" && pwd)
CLE=${NABZ_CLE_SIGNATURE:-$HOME/.config/nabz/signature-versions.pem}
DEPOT=${NABZ_DEPOT_GITHUB:-herve-checkfirst/pynab-rs}
CLE_PUBLIQUE=$ici/signature-versions.pub

usage() {
  echo "usage : signer-version.sh vX.Y.Z   (l'étiquette d'une version en brouillon)" >&2
}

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

brouillon=$(gh release view "$etiquette" --repo "$DEPOT" --json isDraft --jq .isDraft)
[ "$brouillon" = true ] || {
  echo "$etiquette n'est pas un brouillon sur $DEPOT : rien n'est signé" >&2
  exit 1
}

travail=$(mktemp -d)
trap 'rm -rf "$travail"' EXIT HUP INT TERM
archive=nabz-$version-armv6.tar.gz
echo "== Téléchargement du brouillon $etiquette"
gh release download "$etiquette" --repo "$DEPOT" --dir "$travail" \
  --pattern SHA256SUMS --pattern "$archive" --pattern "nabz-donnees-$version.tar.gz"
[ ! -e "$travail/SHA256SUMS.sig" ] || { echo "$etiquette est déjà signée" >&2; exit 1; }

echo "== Sommes"
grep -q "  $archive\$" "$travail/SHA256SUMS" || { echo "$archive absente de SHA256SUMS" >&2; exit 1; }
(cd "$travail" && sha256sum -c SHA256SUMS)

echo "== Signature"
openssl pkeyutl -sign -rawin -inkey "$CLE" -in "$travail/SHA256SUMS" -out "$travail/SHA256SUMS.sig"
openssl pkeyutl -verify -pubin -inkey "$CLE_PUBLIQUE" -rawin -in "$travail/SHA256SUMS" \
  -sigfile "$travail/SHA256SUMS.sig" >/dev/null || {
  echo "la signature ne correspond pas à $CLE_PUBLIQUE : rien n'est publié" >&2
  exit 1
}
echo "signature vérifiée avec $CLE_PUBLIQUE"

echo "== Publication"
gh release upload "$etiquette" --repo "$DEPOT" "$travail/SHA256SUMS.sig"
gh release edit "$etiquette" --repo "$DEPOT" --draft=false
echo "$etiquette signée et publiée sur $DEPOT"
