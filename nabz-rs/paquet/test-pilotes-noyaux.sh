#!/bin/sh
# Compile les pilotes TagTagTag de pilotes.txt (à leur commit épinglé) contre des noyaux
# Raspberry Pi à venir, comme nabz-pilotes le fait sur le lapin, pour savoir avant le lapin
# quel noyau les casse. Tout se passe dans Docker (rien sur la machine) :
#  - le noyau : clone superficiel d'une branche de github.com/raspberrypi/linux, configuré
#    pour le Pi Zero W (armv6, bcmrpi_defconfig) et le Pi Zero 2 W (armv7, bcm2709_defconfig),
#    puis « make modules_prepare » : de quoi compiler des modules externes, comme les
#    en-têtes linux-headers du lapin ;
#  - chaque pilote : « make KERNELRELEASE=… » dans son dossier, la commande de nabz-pilotes,
#    avec /usr/src/linux-headers-<version> et /lib/modules/<version>/build qui mènent au
#    noyau préparé (les Makefile emploient l'un ou l'autre) ; puis « make -n
#    install » : tout ce que l'installation copie doit exister (un overlay .dtbo que le
#    Makefile ne sait plus faire pour cette version fait échouer l'essai).
#
#   nabz-rs/paquet/test-pilotes-noyaux.sh [BRANCHE…]
#
#   BRANCHE  branches de raspberrypi/linux (rpi-7.4.y…). Défaut : rpi-<série>.y pour chaque
#            série de noyaux.txt (celles que les lapins peuvent installer : la CI doit au moins
#            les compiler), et les deux plus récentes du dépôt, trouvées à chaque lancement
#            (celles qui viennent : une série n'entre dans noyaux.txt qu'après les avoir passées
#            ici, puis sur un lapin, voir docs/dev/publier.md).
#
# Les clones et les noyaux préparés restent dans le cache (NABZ_CACHE_NOYAUX, défaut
# ~/.cache/nabz-noyaux, quelques Go) : un second lancement ne refait que ce qui a changé.
# Journaux : <cache>/journaux/<branche>-<arch>-<pilote>.txt. Code de sortie 1 si un pilote
# ne compile pas, avec le tableau des résultats.
set -eu
if [ "${1:-}" != --dedans ]; then
  cd "$(dirname "$0")"
  # shellcheck source=SCRIPTDIR/../epingles.sh
  . ../epingles.sh
  depot=$(cd ../.. && pwd)
  cache=${NABZ_CACHE_NOYAUX:-$HOME/.cache/nabz-noyaux}
  mkdir -p "$cache"
  # Les outils de compilation du noyau (croisée armhf, dtc, et cc avec libasound pour
  # tagtagtag-mixerd, programme du dépôt wm8960) ; /usr/src et /lib/modules ouverts pour y poser les liens
  # sans être root dans le conteneur (les fichiers du cache restent à l'utilisateur).
  docker build -q -t nabz-test-pilotes-noyaux - >/dev/null <<EOF
FROM $IMAGE_DOCKER
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
    bc bison ca-certificates cpio crossbuild-essential-armhf device-tree-compiler flex gcc git \
    kmod libasound2-dev libc6-dev libssl-dev make && rm -rf /var/lib/apt/lists/* \
    && mkdir -p /lib/modules && chmod 1777 /usr/src /lib/modules
EOF
  exec docker run --rm --user "$(id -u):$(id -g)" -e HOME=/cache -v "$depot":/depot:ro \
    -v "$cache":/cache nabz-test-pilotes-noyaux sh -eu /depot/nabz-rs/paquet/test-pilotes-noyaux.sh \
    --dedans "$@"
fi

# ---- Dans le conteneur.
shift
LINUX=https://github.com/raspberrypi/linux
LISTE=/depot/nabz-rs/paquet/pilotes.txt
NOYAUX=/depot/nabz-rs/paquet/noyaux.txt
mkdir -p /cache/journaux
if [ $# -eq 0 ]; then
  # Les branches rpi-X.Y.y, triées par version ; on garde les deux dernières.
  recentes=$(git ls-remote --heads "$LINUX" 'rpi-*.y' | sed -n 's|.*refs/heads/\(rpi-[0-9]*\.[0-9]*\.y\)$|\1|p' \
    | sort -t- -k2 -V | tail -n 2)
  # Les séries de noyaux.txt (sans commentaires ni blancs), puis les récentes, sans doublon.
  validees=$(sed -e 's/#.*//' -e 's/[[:space:]]//g' "$NOYAUX" | sed -n 's/^\([0-9][0-9]*\.[0-9][0-9]*\)$/rpi-\1.y/p')
  [ -n "$validees" ] || { echo "noyaux.txt : aucune série" >&2; exit 1; }
  # shellcheck disable=SC2046,SC2086 # une branche par mot
  set -- $(printf '%s\n' $validees $recentes | awk '!vu[$0]++')
fi

# Clone superficiel d'une branche du noyau, ou mise à jour s'il existe.
noyau() {
  source=/cache/linux/$1
  if [ -d "$source/.git" ]; then
    git -C "$source" fetch -q --depth 1 origin "$1" && git -C "$source" reset -q --hard FETCH_HEAD
  else
    git clone -q --depth 1 -b "$1" "$LINUX" "$source"
  fi
}

# Le pilote à son commit épinglé, dans une copie propre (comme le clone du lapin).
pilote_propre() {
  clone=/cache/pilotes/$1
  [ -d "$clone/.git" ] || git clone -q "$2" "$clone"
  git -C "$clone" cat-file -e "$3^{commit}" 2>/dev/null || git -C "$clone" fetch -q origin
  copie=$(mktemp -d)
  git -C "$clone" archive "$3" | tar -x -C "$copie"
  echo "$copie"
}

resultats="" echecs=0
for branche in "$@"; do
  if ! noyau "$branche" > "/cache/journaux/$branche-clone.txt" 2>&1; then
    resultats="$resultats$branche - - clone-impossible
"
    echecs=$((echecs + 1))
    continue
  fi
  for arch in armv6 armv7; do
    case $arch in armv6) defconfig=bcmrpi_defconfig ;; armv7) defconfig=bcm2709_defconfig ;; esac
    sortie=/cache/o/$branche-$arch
    prep=/cache/journaux/$branche-$arch-noyau.txt
    export ARCH=arm CROSS_COMPILE=arm-linux-gnueabihf-
    if ! make -C "/cache/linux/$branche" O="$sortie" -j"$(nproc)" "$defconfig" modules_prepare \
      > "$prep" 2>&1; then
      resultats="$resultats$branche $arch - noyau-non-préparé
"
      echecs=$((echecs + 1))
      continue
    fi
    version=$(make -s -C "/cache/linux/$branche" O="$sortie" kernelrelease)
    ln -sfn "$sortie" "/usr/src/linux-headers-$version"
    mkdir -p "/lib/modules/$version"
    ln -sfn "$sortie" "/lib/modules/$version/build"
    while read -r pilote depot commit; do
      case $pilote in '' | '#'*) continue ;; esac
      journal=/cache/journaux/$branche-$arch-$pilote.txt
      dossier=$(pilote_propre "$pilote" "$depot" "$commit")
      # KBUILD_MODPOST_WARN : les symboles du noyau ne sont pas tous connus sans
      # « make modules » complet (Module.symvers vide) ; une vraie erreur de compilation
      # reste une erreur.
      if (cd "$dossier" && KBUILD_MODPOST_WARN=1 make KERNELRELEASE="$version" \
        && make -n install KERNELRELEASE="$version") > "$journal" 2>&1; then
        etat=ok
        grep -q 'warning:' "$journal" && etat=ok-avertissements
      else
        etat=ÉCHEC
        echecs=$((echecs + 1))
      fi
      resultats="$resultats$branche $arch $pilote $etat
"
      rm -rf "$dossier"
    done < "$LISTE"
  done
done

echo
printf '%-12s %-6s %-15s %s\n' branche arch pilote résultat
printf '%s' "$resultats" | while read -r b a p e; do printf '%-12s %-6s %-15s %s\n' "$b" "$a" "$p" "$e"; done
echo "Journaux : <cache>/journaux/"
[ "$echecs" -eq 0 ]
