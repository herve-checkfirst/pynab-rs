#!/bin/sh
# Fabrique et signe la publication d'une application tierce de nabz, à installer depuis une
# adresse dans l'interface du lapin (docs/applications-tierces.md, « Publier une
# application »). Sur le PC de l'auteur : la clé privée ne le quitte pas.
#
#   nabz-rs/exemples/publier-appli.sh DOSSIER SORTIE
#
# DOSSIER  le dossier de l'application, nommé comme elle ([a-z][a-z0-9-]{0,30}) : son
#          manifeste.json (un service sans page web : "type": "service", sans "web"), son
#          programme nabz-NOM (statique, compilé pour ARMv6) et, s'il en faut, d'autres
#          fichiers ou dossiers (ni lien, ni nom commençant par un point) ;
# SORTIE   un dossier (créé, vide) qui reçoit les quatre fichiers à publier ensemble, sous
#          une même adresse https://… : NOM-VERSION.tar.gz, SHA256SUMS, SHA256SUMS.sig et
#          auteur.pub. Cette adresse est celle que l'utilisateur colle dans l'interface.
#
# Réglage : NABZ_CLE_APPLI, la clé privée Ed25519 de l'auteur en PEM (défaut
# ~/.config/nabz/cle-appli.pem), faite une fois pour toutes :
#   openssl genpkey -algorithm ed25519 -out ~/.config/nabz/cle-appli.pem
# (à garder : une mise à jour signée par une autre clé est refusée par les lapins).
#
# L'archive est reproductible (ordre, propriétaire root, dates SOURCE_DATE_EPOCH, 0 par défaut).
# Demande OpenSSL 3 au moins (signature Ed25519 en ligne de commande), GNU tar, gzip et
# sha256sum. Affiche l'empreinte de la clé, celle que le lapin montre à la première installation
# (à publier à part, par exemple sur la page du projet, pour que l'utilisateur la compare).
set -eu
CLE=${NABZ_CLE_APPLI:-$HOME/.config/nabz/cle-appli.pem}
usage() {
  echo "usage : publier-appli.sh DOSSIER SORTIE   (clé : NABZ_CLE_APPLI ; voir l'en-tête du script)" >&2
}
[ $# -eq 2 ] || { usage; exit 2; }
dossier=${1%/} sortie=$2
nom=$(basename "$dossier")
case $nom in
  '' | [!a-z]* | *[!a-z0-9-]*) echo "nom invalide : $nom ([a-z][a-z0-9-]{0,30})" >&2; exit 1 ;;
esac
[ "${#nom}" -le 31 ] || { echo "nom trop long : $nom" >&2; exit 1; }
[ -f "$dossier/manifeste.json" ] || { echo "manifeste absent : $dossier/manifeste.json" >&2; exit 1; }
[ -f "$dossier/nabz-$nom" ] || { echo "programme absent : $dossier/nabz-$nom" >&2; exit 1; }
[ -f "$CLE" ] || { echo "clé privée absente : $CLE (NABZ_CLE_APPLI)" >&2; exit 1; }
for outil in openssl tar gzip sha256sum; do
  command -v "$outil" >/dev/null || { echo "$outil absent" >&2; exit 1; }
done
openssl_majeure=$(openssl version | sed -n 's/^OpenSSL \([0-9]*\)\..*/\1/p')
[ "${openssl_majeure:-0}" -ge 3 ] || { echo "OpenSSL 3 au moins requis (ici : $(openssl version))" >&2; exit 1; }
# Ce que le lapin refuserait : liens, fichiers spéciaux, noms cachés ou hors de
# [A-Za-z0-9._+-].
refuses=$(find "$dossier" -mindepth 1 \( -type l -o ! \( -type f -o -type d \) -o -name '.*' \
  -o -name '*[!A-Za-z0-9._+-]*' \) -print)
[ -z "$refuses" ] || { echo "refusés par le lapin (liens, fichiers spéciaux, noms) :" >&2; echo "$refuses" >&2; exit 1; }
# Une application installée depuis une adresse est un service sans page web (une page serait
# servie sur la même origine que l'interface du lapin) : le lapin refuserait tout autre manifeste.
manifeste=$(tr -d '\n' < "$dossier/manifeste.json")
case $manifeste in
  *'"type"'*'"service"'*) ;;
  *) echo "le manifeste doit dire \"type\": \"service\" (une page n'est pas installable depuis une adresse)" >&2; exit 1 ;;
esac
if printf '%s' "$manifeste" | grep -Eq '"web"[[:space:]]*:[[:space:]]*true'; then
  echo "\"web\": true refusé : une application installée depuis une adresse n'a pas de page web" >&2
  exit 1
fi
# La version du manifeste (le lapin vérifie le reste du manifeste).
version=$(printf '%s' "$manifeste" |
  sed -n 's/.*"version"[[:space:]]*:[[:space:]]*"\([A-Za-z0-9.+-]*\)".*/\1/p')
[ -n "$version" ] || { echo "version illisible dans $dossier/manifeste.json" >&2; exit 1; }
if [ -e "$sortie" ] && [ -n "$(ls -A "$sortie")" ]; then
  echo "$sortie n'est pas vide" >&2
  exit 1
fi
mkdir -p "$sortie"
archive=$nom-$version.tar.gz

echo "== Archive $archive"
tar --sort=name --owner=0 --group=0 --numeric-owner --mtime="@${SOURCE_DATE_EPOCH:-0}" \
  --mode='u+rwX,go+rX,go-w' -C "$(dirname "$dossier")" -cf - "$nom" | gzip -n -9 > "$sortie/$archive"
(cd "$sortie" && sha256sum "$archive" > SHA256SUMS)

echo "== Signature"
openssl pkey -in "$CLE" -pubout -out "$sortie/auteur.pub"
openssl pkeyutl -sign -rawin -inkey "$CLE" -in "$sortie/SHA256SUMS" -out "$sortie/SHA256SUMS.sig"
openssl pkeyutl -verify -pubin -inkey "$sortie/auteur.pub" -rawin -in "$sortie/SHA256SUMS" \
  -sigfile "$sortie/SHA256SUMS.sig" >/dev/null || {
  echo "la signature ne se vérifie pas avec auteur.pub : rien n'est publié" >&2
  exit 1
}
echo "signature vérifiée avec $sortie/auteur.pub"
# Empreinte : SHA-256 des 32 octets de la clé publique (la fin de sa forme DER), par groupes de
# quatre chiffres, comme l'interface l'affiche.
empreinte=$(openssl pkey -pubin -in "$sortie/auteur.pub" -outform DER | tail -c 32 | sha256sum |
  cut -c1-64 | sed 's/..../& /g; s/ $//')
echo "Publication prête dans $sortie : $(ls "$sortie" | tr '\n' ' ')"
echo "Empreinte de la clé : $empreinte"
echo "Vérification comme le lapin, si nabweb-rs est compilé : nabweb-rs verify-appli $sortie"
