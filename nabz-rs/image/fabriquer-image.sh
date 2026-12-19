#!/bin/sh
# Fabrique une image de carte SD prête à flasher pour le lapin (Raspberry Pi Zero W, ou Zero 2
# W) : l'image officielle de DietPi de la carte (Debian 13 Trixie ; ARMv6 pour le Zero W, ARMv7
# pour le Zero 2 W), avec nabz installé, les pilotes de la carte TagTagTag compilés pour son
# noyau et le Bluetooth préparé, sans rien d'unique (clés, identifiants, mot de passe : générés
# au premier démarrage du lapin).
#
#   nabz-rs/image/fabriquer-image.sh [--carte zero|zero2] [--paquet DOSSIER] [--sortie DOSSIER]
#                                    [--cache DOSSIER] [--emulation]
#
#   --carte CARTE     la carte du lapin (cartes.sh) : zero, Raspberry Pi Zero W (défaut) ;
#                     zero2, Raspberry Pi Zero 2 W. Une image ne démarre que la sienne. Le
#                     paquet de nabz est le même (binaires ARMv6) ;
#   --paquet DOSSIER  un paquet local (fabriquer-paquet.sh : nabz-X.Y.Z-armv6.tar.gz,
#                     nabz-donnees-X.Y.Z.tar.gz et SHA256SUMS ; SHA256SUMS.sig s'il est signé) ;
#                     sa version est lue dans le nom de l'archive. Sans lui : la version du
#                     dépôt (nabz-rs/Cargo.toml), publiée (page Releases du dépôt public), dont
#                     la signature est vérifiée avec nabz-rs/paquet/signature-versions.pub.
#   --sortie DOSSIER  où écrire l'image (défaut : nabz-rs/target/image) ;
#   --cache DOSSIER   où garder les téléchargements (défaut : SORTIE/cache) ;
#   --emulation       enregistre d'abord l'émulation ARM dans binfmt_misc de la machine
#                     (tonistiigi/binfmt, épinglé dans ../epingles.sh ; jusqu'au prochain
#                     redémarrage). Sans elle, l'émulation doit déjà être là (vérifié).
#
# Écrit dans SORTIE : nabz-X.Y.Z-dietpi-trixie-ARCH-AAAAMMJJ-COMMIT.img.xz et son .sha256 (ARCH :
# armv6 pour zero, armv7 pour zero2 ; la date de fabrication et le commit court du dépôt,
# « -modifie » après s'il y avait des changements pas enregistrés : deux images différentes
# n'ont jamais le même nom), écrits seulement si la fabrication réussit.
#
# Tout se passe dans un conteneur Docker (Debian 13, épinglée par empreinte dans ../epingles.sh)
# PRIVILÉGIÉ : il lui faut des périphériques loop pour monter les partitions de l'image. Il
# n'utilise que ceux qu'il crée, sur son propre fichier, et les libère toujours en sortant (voir
# dans-conteneur.sh). Son nom est fixe (nabz-image) : une seule fabrication à la fois sur la
# machine (Docker refuse un second conteneur du même nom). Ctrl-C ou un terminal fermé
# l'arrêtent proprement (docker run lui transmet le signal ; --init le donne à tout ce qui y
# tourne). Seul un conteneur tué net (docker kill -s KILL) laisse ses périphériques loop : à
# détacher à la main (docker run --rm --privileged IMAGE_DOCKER losetup -d /dev/loopN).
# L'installation elle-même se fait dans un chroot ARM confiné (bubblewrap, capacités
# réduites), par l'émulation qemu-arm du noyau de la machine : comptez trois quarts d'heure sur
# un PC à 8 cœurs (compilation des pilotes et paquets émulés).
#
# Ce qui est vérifié avant tout (dans-conteneur.sh) : la somme de l'image de DietPi, épinglée
# (cartes.sh), et sa signature GPG, par la clé de DietPi du dépôt (dietpi-michaing.asc),
# épinglée par son empreinte ; la signature et les sommes du paquet de nabz. Ce qui est vérifié à la fin, l'image
# montée (échec sinon) : voir README.md, « Les vérifications ».
#
# Essai (test-image.sh) : PANNE=ÉTAPE fait échouer la fabrication à cette étape
# (dans-conteneur.sh, panne()).
set -eu
ici=$(cd "$(dirname "$0")" && pwd)
nabz_rs=$(dirname "$ici")
depot=$(dirname "$nabz_rs")
# shellcheck source=SCRIPTDIR/../epingles.sh
. "$ici/../epingles.sh"
# shellcheck source=SCRIPTDIR/cartes.sh
. "$ici/cartes.sh"

usage() {
  sed -n '2,/^set -eu/p' "$0" | sed -e '/^set -eu/d' -e 's/^# \{0,1\}//' >&2
  exit 2
}
paquet="" sortie="" cache="" emulation=0 nom_carte=zero
while [ $# -gt 0 ]; do
  case $1 in
    --carte) nom_carte=${2:?}; shift ;;
    --paquet) paquet=${2:?}; shift ;;
    --sortie) sortie=${2:?}; shift ;;
    --cache) cache=${2:?}; shift ;;
    --emulation) emulation=1 ;;
    *) usage ;;
  esac
  shift
done
carte "$nom_carte" || exit 2
if [ -n "$paquet" ]; then
  paquet=$(cd "$paquet" && pwd)
  # La version, du nom de l'archive des programmes (une seule).
  archives=$(cd "$paquet" && ls nabz-*-armv6.tar.gz 2>/dev/null || true)
  [ "$(echo "$archives" | grep -c .)" -eq 1 ] || {
    echo "$paquet : il faut une et une seule archive nabz-X.Y.Z-armv6.tar.gz" >&2
    exit 2
  }
  version=${archives#nabz-}
  version=${version%-armv6.tar.gz}
else
  # Celle du paquet nabz ([package] de nabz-rs/Cargo.toml : [workspace.package] n'en a pas).
  version=$(sed -n '/^\[package\]/,/^\[/s/^version = "\(.*\)"$/\1/p' "$nabz_rs/Cargo.toml")
fi
# Même règle que version_valide de nabz-upgrade : trois nombres.
echo "$version" | grep -Eqx '[0-9]+\.[0-9]+\.[0-9]+' || {
  echo "version : trois nombres (ex. 1.5.0), pas « $version »" >&2
  exit 2
}
sortie=${sortie:-$nabz_rs/target/image}
mkdir -p "$sortie"
sortie=$(cd "$sortie" && pwd)
cache=${cache:-$sortie/cache}
mkdir -p "$cache"
cache=$(cd "$cache" && pwd)

if [ $emulation -eq 1 ]; then
  echo "== Émulation ARM enregistrée dans binfmt_misc ($IMAGE_BINFMT)"
  docker run --rm --privileged "$IMAGE_BINFMT" --install arm >/dev/null
fi
# L'émulation doit être enregistrée avec le drapeau F : l'interpréteur est chargé une fois pour
# toutes, et sert aussi dans le chroot.
if ! grep -q '^enabled' /proc/sys/fs/binfmt_misc/qemu-arm 2>/dev/null ||
  ! grep -q '^flags:.*F' /proc/sys/fs/binfmt_misc/qemu-arm; then
  echo "émulation ARM absente de binfmt_misc : relancer avec --emulation (enregistre" \
    "$IMAGE_BINFMT, jusqu'au prochain redémarrage)" >&2
  exit 1
fi

# Le commit du dépôt, noté dans l'image (nabz-image.txt), avec « + modifié » s'il y a des
# changements pas encore enregistrés.
commit=$(git -C "$depot" rev-parse --short=12 HEAD 2>/dev/null || echo inconnu)
if [ -n "$(git -C "$depot" status --porcelain 2>/dev/null)" ]; then commit="$commit + modifié"; fi

echo "== Fabrication de nabz $version pour $CARTE_MODELE dans Docker ($IMAGE_DOCKER, privilégié)"
# --init et TINI_KILL_PROCESS_GROUP : un signal va à tout ce qui tourne dans le conteneur (apt,
# xz, le chroot), pas seulement à bash, qui attendrait sinon la fin de la commande en cours.
# shellcheck disable=SC2086 # le montage du paquet, ou rien
exec docker run --rm --init -e TINI_KILL_PROCESS_GROUP=1 --name nabz-image \
  --privileged --network bridge \
  -e CARTE="$nom_carte" -e VERSION="$version" -e COMMIT="$commit" -e HOTE="$(id -u):$(id -g)" \
  -e PAQUET_LOCAL="${paquet:+1}" -e DIETPI_SHA256="${DIETPI_SHA256:-}" -e PANNE="${PANNE:-}" \
  -v "$depot":/depot:ro -v "$sortie":/sortie -v "$cache":/cache \
  ${paquet:+-v "$paquet":/paquet:ro} \
  "$IMAGE_DOCKER" bash /depot/nabz-rs/image/dans-conteneur.sh
