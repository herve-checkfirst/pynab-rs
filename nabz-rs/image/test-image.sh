#!/bin/bash
# Essai à blanc de fabriquer-image.sh, sans fabrication complète : une panne à mi-chemin, un
# Ctrl-C ou un terminal fermé ne doivent laisser ni périphérique loop, ni conteneur, ni fichier
# de travail, et l'image déjà présente dans SORTIE (s'il y en a une) reste intacte.
#
#   nabz-rs/image/test-image.sh --syntaxe
#   nabz-rs/image/test-image.sh [--carte zero|zero2] --paquet DOSSIER --sortie DOSSIER
#                               [--cache DOSSIER] [--emulation]
#
# --syntaxe : seulement ce qui se passe de Docker (quelques secondes) : sh -n ou bash -n de
# chaque script de nabz-rs/image, boucles.sh sur un faux /sys, et cartes.sh (les deux cartes,
# une carte inconnue refusée, aussi par fabriquer-image.sh). C'est aussi le début des essais
# complets.
#
# --carte : la carte des fabrications essayées (zero par défaut, comme fabriquer-image.sh) ;
# chaque carte a son image de DietPi, dans le même cache.
#
# Chaque essai complet décompresse l'image de DietPi (gardée dans le cache, SORTIE/cache par
# défaut, comme pour fabriquer-image.sh) : quelques minutes chacun, dans un conteneur
# privilégié, comme la fabrication. Les essais (variable PANNE, voir panne() dans
# dans-conteneur.sh) :
#   boucles      panne juste après la création des périphériques loop ;
#   montage      panne, partitions montées, avant l'installation ;
#   chroot       panne dans le chroot, en y laissant un processus (sleep) ;
#   confinement  essai à blanc des contrôles du confinement : tous doivent échouer sur un
#                confinement affaibli (voir dans_chroot), puis panne ;
#   Ctrl-C       SIGINT au groupe de fabriquer-image.sh (comme le terminal), partitions
#                montées, après qu'une seconde fabrication a été refusée (une seule à la fois :
#                le nom du conteneur est pris) ;
#   SIGHUP       terminal fermé, partitions montées.
#
# Code 0 si tout passe, 1 sinon ; journaux dans SORTIE/test-image-*.log.
set -euo pipefail
ici=$(cd "$(dirname "$0")" && pwd)

paquet="" sortie="" cache="" syntaxe=0 options=() nom_carte=zero
while [ $# -gt 0 ]; do
  case $1 in
    --syntaxe) syntaxe=1 ;;
    --carte) nom_carte=${2:?}; shift ;;
    --paquet) paquet=${2:?}; shift ;;
    --sortie) sortie=${2:?}; shift ;;
    --cache) cache=${2:?}; shift ;;
    --emulation) options+=(--emulation) ;;
    *) sed -n '2,/^set -euo/p' "$0" | sed -e '/^set -euo/d' -e 's/^# \{0,1\}//' >&2; exit 2 ;;
  esac
  shift
done
if [ $syntaxe -eq 0 ] && { [ -z "$paquet" ] || [ -z "$sortie" ]; }; then
  echo "--paquet et --sortie sont obligatoires (sauf avec --syntaxe)" >&2
  exit 2
fi
# shellcheck source=SCRIPTDIR/boucles.sh
. "$ici/boucles.sh"
# shellcheck source=SCRIPTDIR/verifie.sh
. "$ici/verifie.sh"
# shellcheck source=SCRIPTDIR/cartes.sh
. "$ici/cartes.sh"

echo "== Syntaxe des scripts de nabz-rs/image"
for script in "$ici"/*.sh; do
  case $(head -n1 "$script") in
    *bash*) verifie "bash -n $(basename "$script")" bash -n "$script" ;;
    *) verifie "sh -n $(basename "$script")" sh -n "$script" ;;
  esac
done

echo "== boucles.sh sur un faux /sys : comparaison littérale, chemins avec [1]"
faux_sys=$(mktemp -d)
faux_loop() { # NOM FICHIER
  mkdir -p "$faux_sys/block/$1/loop"
  echo "$2" > "$faux_sys/block/$1/loop/backing_file"
}
faux_loop loop3 "/s[1]/x.img.travail"
faux_loop loop4 "/s1/x.img.travail"
faux_loop loop5 "/s[1]/y.img.travail (deleted)"
faux_loop loop6 "/s[1]/x.img.travail-10"
boucles() { BOUCLES_SYS=$faux_sys boucles_attachees "$@" | tr '\n' ' '; }
verifie "boucles : chemin exact (ni /s1, motif, ni travail-10, préfixe)" \
  test "$(boucles "/s[1]/x.img.travail")" = "loop3 "
verifie "boucles : fichier effacé (deleted)" test "$(boucles "/s[1]/y.img.travail")" = "loop5 "
verifie "boucles : * n'est pas un motif" test -z "$(boucles "/s*/x.img.travail")"
verifie "boucles : deux chemins" \
  test "$(boucles "/s1/x.img.travail" "/s[1]/x.img.travail-10")" = "loop4 loop6 "
rm -rf "$faux_sys"

echo "== cartes.sh : les deux cartes, une carte inconnue refusée"
# Chaque essai dans un sous-shell : les variables d'une carte ne restent pas pour la suivante.
# carte_attendue CARTE ARCH KERNEL : ses variables, et son image de DietPi de la même
# architecture (DietPi_RPi1-ARMv6…), avec une somme de 64 chiffres hexadécimaux.
carte_attendue() {
  (
    carte "$1" && [ "$CARTE_ARCH" = "$2" ] && [ "$CARTE_KERNEL" = "$3" ] &&
      [[ ${DIETPI_IMAGE,,} == *-"$2"-trixie.img.xz ]] &&
      [[ $DIETPI_SHA256_EPINGLEE =~ ^[0-9a-f]{64}$ ]] && [ -n "$CARTE_MODELE" ] &&
      [ -n "$CARTE_NOYAU" ] && [ -n "$CARTE_DTB" ] && [ -n "$CARTE_MICROCODES" ]
  ) 2>/dev/null
}
verifie "carte zero : armv6, kernel.img" carte_attendue zero armv6 kernel.img
verifie "carte zero2 : armv7, kernel7.img" carte_attendue zero2 armv7 kernel7.img
carte_refusee() { # CARTE : code 2, et rien de posé
  (
    unset CARTE_ARCH
    code=0
    carte "$1" 2>/dev/null || code=$?
    [ "$code" -eq 2 ] && [ -z "${CARTE_ARCH:-}" ]
  )
}
verifie "carte zero3 refusée" carte_refusee zero3
verifie "carte vide refusée" carte_refusee ""
verifie "carte « zero zero2 » refusée" carte_refusee "zero zero2"
# Refusée avant tout (ni Docker ni téléchargement) : code 2 et le message de cartes.sh.
fabrication_refusee() {
  local sortie_essai journal code=0
  sortie_essai=$(mktemp -d)
  journal=$("$ici/fabriquer-image.sh" --carte zero3 --sortie "$sortie_essai" 2>&1) || code=$?
  rm -rf "$sortie_essai"
  [ "$code" -eq 2 ] && [[ $journal == *"carte : zero"* ]] && [[ $journal != *Docker* ]]
}
verifie "fabriquer-image.sh --carte zero3 : refusée, code 2, sans Docker" fabrication_refusee

if [ $syntaxe -eq 1 ]; then
  echo "== $reussis vérification(s) réussie(s), $echecs en échec"
  [ "$echecs" -eq 0 ]
  exit
fi

carte "$nom_carte" || exit 2
options+=(--carte "$nom_carte")
sortie=$(cd "$sortie" && pwd)
# Un seul cache pour tous les essais, celui de SORTIE par défaut (comme fabriquer-image.sh).
cache=${cache:-$sortie/cache}
mkdir -p "$cache"
cache=$(cd "$cache" && pwd)
options+=(--cache "$cache")
# La version, du nom de l'archive des programmes (une seule, comme pour fabriquer-image.sh).
archives=$(find "$paquet" -maxdepth 1 -name 'nabz-*-armv6.tar.gz' -printf '%f\n')
[ "$(echo "$archives" | grep -c .)" -eq 1 ] || {
  echo "$paquet : il faut une et une seule archive nabz-X.Y.Z-armv6.tar.gz" >&2
  exit 2
}
version=${archives#nabz-}
version=${version%-armv6.tar.gz}
# Le fichier de travail : nabz-X.Y.Z-dietpi-trixie-ARCH.img.travail ; l'image rendue :
# nabz-X.Y.Z-dietpi-trixie-ARCH-AAAAMMJJ-COMMIT.img.xz (ARCH de la carte : armv6, armv7).
fichier_image=nabz-$version-dietpi-trixie-$CARTE_ARCH

# L'image déjà fabriquée dans SORTIE (ou son absence) : rien ne doit y toucher.
# Les images de cette version (une par date et commit), toutes ensemble.
somme_image() {
  local images=("$sortie/$fichier_image"-*.img.xz)
  if [ -e "${images[0]}" ]; then cat "${images[@]}" | sha256sum | cut -d' ' -f1; else echo absente; fi
}
image_avant=$(somme_image)

# Le fichier de travail, vu de la machine ou du conteneur (le chemin qu'a vu losetup).
aucun_loop() {
  [ -z "$(boucles_attachees "$sortie/$fichier_image.img.travail" \
    "/sortie/$fichier_image.img.travail")" ]
}
aucun_conteneur() { [ -z "$(docker ps -aq --filter name='^nabz-image$')" ]; }
# Ni fichier de travail ni .nouveau, dans SORTIE ni dans le cache.
aucun_fichier_de_travail() {
  [ ! -e "$sortie/$fichier_image.img.travail" ] &&
    [ -z "$(find "$sortie" "$cache" -maxdepth 2 -name '*.nouveau' -print -quit)" ]
}
apres() { # ESSAI JOURNAL
  verifie "$1 : la fabrication échoue (code ≠ 0)" test "$code" -ne 0
  verifie "$1 : le conteneur a tout libéré" grep -q 'tous détachés' "$2"
  verifie "$1 : aucun périphérique loop sur $fichier_image" aucun_loop
  verifie "$1 : aucun conteneur nabz-image" aucun_conteneur
  verifie "$1 : ni image décompressée ni .nouveau" aucun_fichier_de_travail
  verifie "$1 : image précédente intacte ($image_avant)" test "$(somme_image)" = "$image_avant"
}
# lancer JOURNAL PANNE : fabriquer-image.sh en arrière-plan (pid dans « pid »), dans son propre
# groupe de processus, comme une commande lancée d'un terminal. Contrôle des tâches : sans lui,
# bash lancerait la commande avec SIGINT ignoré.
lancer() {
  set -m
  PANNE=$2 "$ici/fabriquer-image.sh" --paquet "$paquet" --sortie "$sortie" "${options[@]}" \
    > "$1" 2>&1 &
  pid=$!
  set +m
}
# attendre JOURNAL TEXTE PID : TEXTE dans le journal (30 minutes au plus, tant que PID vit).
attendre() {
  for _ in $(seq 1800); do
    grep -q "$2" "$1" && return 0
    kill -0 "$3" 2>/dev/null || break
    sleep 1
  done
  grep -q "$2" "$1"
}

for panne in boucles montage chroot confinement; do
  journal=$sortie/test-image-$panne.log
  echo "== Panne : $panne (journal $journal)"
  code=0
  PANNE=$panne "$ici/fabriquer-image.sh" --paquet "$paquet" --sortie "$sortie" "${options[@]}" \
    > "$journal" 2>&1 || code=$?
  verifie "$panne : la panne a bien eu lieu" grep -q "PANNE $panne (essai)" "$journal"
  apres "$panne" "$journal"
done
verifie "confinement : chaque contrôle échoue sans lui" \
  grep -Eq "^ESSAI À BLANC : les [0-9]+ contrôles du confinement échouent sans lui" \
  "$sortie/test-image-confinement.log"
verifie "confinement : aucun contrôle ne passe sans lui" \
  bash -c "! grep -q 'ESSAI À BLANC RATÉ' '$sortie/test-image-confinement.log'"

journal=$sortie/test-image-ctrl-c.log
echo "== Seconde fabrication refusée, puis Ctrl-C au groupe, partitions montées (journal $journal)"
lancer "$journal" attente-montage
verifie "Ctrl-C : la fabrication attend, partitions montées" \
  attendre "$journal" "ATTENTE montage (essai)" "$pid"
# PANNE=boucles : si la seconde passait quand même, elle s'arrêterait vite.
code=0
PANNE=boucles "$ici/fabriquer-image.sh" --paquet "$paquet" --sortie "$sortie" "${options[@]}" \
  > "$sortie/test-image-seconde.log" 2>&1 || code=$?
verifie "seconde fabrication refusée (nom nabz-image pris)" test "$code" -ne 0
verifie "seconde fabrication : jamais lancée" \
  bash -c "! grep -q '^== Outils du conteneur' '$sortie/test-image-seconde.log'"
verifie "seconde fabrication : la première tourne toujours" kill -0 "$pid"
kill -INT -- "-$pid" 2>/dev/null || true
code=0
wait "$pid" || code=$?
apres "Ctrl-C" "$journal"

journal=$sortie/test-image-sighup.log
echo "== SIGHUP (terminal fermé), partitions montées (journal $journal)"
lancer "$journal" attente-montage
attendre "$journal" "ATTENTE montage (essai)" "$pid" || true
kill -HUP "$pid" 2>/dev/null || true
code=0
wait "$pid" || code=$?
apres "SIGHUP" "$journal"

echo "== $reussis vérification(s) réussie(s), $echecs en échec"
[ "$echecs" -eq 0 ]
