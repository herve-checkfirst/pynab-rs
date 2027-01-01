#!/bin/sh
# La batterie complète des essais de nabz, avant une demande de fusion (pull request) ou une
# version : une étape à la fois, dans l'ordre, arrêt à la première en échec. Sur la machine, il
# ne faut que Docker et shellcheck : chaque étape passe par build.sh ou par son script d'essai,
# qui lancent leurs propres conteneurs. Voir docs/dev/batterie.md.
#
#   nabz-rs/batterie.sh              toutes les étapes
#   nabz-rs/batterie.sh ÉTAPE…       seulement celles-là, dans l'ordre donné (pour en rejouer une)
#   nabz-rs/batterie.sh --rapide     les étapes rapides (environ 8 min) : pendant le travail
#                                    et après une fusion
#   nabz-rs/batterie.sh --sans-image toutes sauf l'image : avant une version qui ne publie pas
#                                    d'image (environ 30 min)
#   nabz-rs/batterie.sh --liste      les étapes, dans l'ordre
#
# Journal de chaque étape : target/batterie/ÉTAPE.log ; résumé (étape, code, durée) :
# target/batterie/resume.txt. Code de sortie : 0 si toutes les étapes passent, sinon celui de
# la première en échec ; 64 pour une étape inconnue (ou un usage faux).
#
# CARGO_BUILD_JOBS, s'il est défini, va jusqu'à cargo (build.sh le transmet).
set -eu
cd "$(dirname "$0")"

ETAPES="epingles fmt clippy-x86 tests simule piper clippy-arm arm armv6 shellcheck web nginx paquet
attente-reseau systemd sauvegarde fabrication image image-zero2"
# Les étapes rapides (--rapide) : la compilation et les tests de x86, le protocole de nabd-rs
# (simule), les épingles, shellcheck.
ETAPES_RAPIDES="epingles fmt clippy-x86 tests simule shellcheck"
# Celles de l'image, retirées par --sans-image.
ETAPES_IMAGE="fabrication image image-zero2"
CIBLE_ARM=arm-unknown-linux-musleabihf
BINAIRES=target/$CIBLE_ARM/release
TRAVAIL=$PWD/target/batterie

# Les images fabriquées sur place, jamais épinglées : nabz-voix (son compose.yaml, et l'étape
# commune de son Dockerfile) et le système de paquet/test-systemd.sh (fait à partir de
# IMAGE_DEBIAN_SYSTEMD).
IMAGES_LOCALES="nabz-voix:local nabz-voix-socle nabz-essai-systemd"

# Les scripts vérifiés par shellcheck : en entier, puis seulement les avertissements.
SCRIPTS_STRICTS="image/*.sh paquet/install.sh paquet/nabz-pilotes paquet/nabz-systeme paquet/nabz-netplan paquet/nabz-postgresql-generator
paquet/nabz-cle-secrete paquet/nabz-volume paquet/signer-version.sh nabweb-rs/nabweb-ssh nabz-bt/activer-bluetooth.sh
nabz-bt/essai-enceinte.sh nabz-bt/enceinte.sh batterie.sh test-piper.sh"
SCRIPTS_AVERTISSEMENTS="paquet/nabz-upgrade nabweb-rs/test-web.sh nabzctl/test-sauvegarde.sh
paquet/test-paquet.sh image/test-attente-reseau.sh nabd-rs/test-simule.sh"

# La version du dépôt (celle du paquet fabriqué) : [workspace.package] de Cargo.toml.
version() {
  sed -n 's/^version = "\([0-9.]*\)"$/\1/p' Cargo.toml
}

# Les images Docker : épinglées dans epingles.sh, lu par les scripts et par dev/compose.yaml.
# 1. Toute empreinte écrite dans le dépôt (les copies des workflows, du Dockerfile de nabz-voix,
#    d'un commentaire) est l'une de celles d'epingles.sh : une copie oubliée lors d'un
#    changement se voit.
# 2. Aucune image sans empreinte : une ligne « image: » ou « FROM » qui n'en a pas, ni n'est
#    une variable d'epingles.sh (${IMAGE_…}) ou une image locale ; un nom:étiquette écrit en
#    clair dans un « docker run » des scripts.
epingles() {
  # Les mots des commandes ne sont pas des motifs de fichiers.
  set -f
  connues=$(sed -n 's/^IMAGE_[A-Z0-9_]*=//p' epingles.sh)
  variables=$(sed -n 's/^\(IMAGE_[A-Z0-9_]*\)=.*/\1/p' epingles.sh)
  ko=0
  grep -r -I -h -o -E --exclude-dir=target --exclude-dir=.git \
    '[A-Za-z0-9._/:-]+@sha256:[0-9a-f]{64}' .. | sort -u | while IFS= read -r epingle; do
    if printf '%s\n' "$connues" | grep -qxF "$epingle"; then
      echo "épinglée : ${epingle%%@*}"
    else
      echo "empreinte absente d'epingles.sh : $epingle"
      echo ko
    fi
  done | tee "$TRAVAIL/epingles-empreintes" | grep -v '^ko$' || true
  grep -qx ko "$TRAVAIL/epingles-empreintes" && ko=1
  # Les valeurs des « image: » et « FROM » (YAML, Dockerfile), sans les clés nues (« image: »
  # d'un job).
  valeurs=$(grep -r -I -n -E --exclude-dir=target --exclude-dir=.git \
    --include='*.yaml' --include='*.yml' --include=Dockerfile \
    '^[[:space:]]*(image:[[:space:]]*[^[:space:]#]|FROM[[:space:]])' .. || true)
  printf '%s\n' "$valeurs" | while IFS= read -r ligne; do
    [ -n "$ligne" ] || continue
    valeur=$(printf '%s\n' "${ligne#*:*:}" | sed -E 's/^[[:space:]]*(image:|FROM)[[:space:]]*//; s/[[:space:]].*//')
    # shellcheck disable=SC2016 # « ${IMAGE_ » tel qu'il est écrit dans le YAML
    case $valeur in
      *@sha256:*) continue ;;
      '${IMAGE_'*)
        # shellcheck disable=SC2016
        nom=${valeur#'${'}
        nom=${nom%%[:\}]*}
        printf '%s\n' "$variables" | grep -qxF "$nom" && continue ;;
    esac
    for locale in $IMAGES_LOCALES; do
      case $valeur in "$locale"*) continue 2 ;; esac
    done
    echo "image sans empreinte : $ligne"
    echo ko
  done | tee "$TRAVAIL/epingles-images" | grep -v '^ko$' || true
  grep -qx ko "$TRAVAIL/epingles-images" && ko=1
  # Les « docker run » des scripts, lignes continuées jointes : un mot nom:étiquette sans « $ »
  # ni « / » dans l'étiquette (ce n'est ni un volume ni une variable).
  grep -r -l -I --exclude-dir=target --exclude-dir=.git --include='*.sh' 'docker run' .. |
    while IFS= read -r script; do
      awk '/^[[:space:]]*#/ { next }
        /\\$/ { sub(/\\$/, ""); ligne = ligne $0; next }
        { ligne = ligne $0; if (ligne ~ /docker run/) print FILENAME ": " ligne; ligne = "" }' \
        "$script"
    done | while IFS= read -r commande; do
    for mot in $(printf '%s\n' "${commande#*docker run}" | tr -d "\"'"); do
      case $mot in *'$'* | -* | */* | *@sha256:*) continue ;; esac
      printf '%s\n' "$mot" | grep -qE '^[a-z0-9][a-z0-9._-]*:[A-Za-z0-9._-]+$' || continue
      for locale in $IMAGES_LOCALES; do
        case $mot in "$locale"*) continue 2 ;; esac
      done
      echo "image en clair dans docker run : $mot (${commande%%:*})"
      echo ko
    done
  done | tee "$TRAVAIL/epingles-run" | grep -v '^ko$' || true
  grep -qx ko "$TRAVAIL/epingles-run" && ko=1
  set +f
  return "$ko"
}

# Les binaires ARM de $BINAIRES plus anciens qu'une source qui y est compilée (hors essais) :
# fabrication et image les prendraient tels quels. Dit pourquoi et rend 0 s'ils le sont.
binaires_perimes() {
  # shellcheck disable=SC2012 # des noms fixes, sans caractère spécial
  plus_ancien=$(ls -tr "$BINAIRES/nabz" "$BINAIRES/nabd-rs" "$BINAIRES/nabweb-rs" 2>/dev/null |
    head -n 1)
  if [ -z "$plus_ancien" ]; then
    echo "binaires ARM absents de $BINAIRES"
    return 0
  fi
  source=$(find . -path ./target -prune -o -path '*/tests' -prune -o -type f \
    \( -name '*.rs' -o -name Cargo.toml -o -name Cargo.lock -o -path '*/templates/*' \) \
    -newer "$plus_ancien" -print | head -n 1)
  [ -n "$source" ] || return 1
  echo "binaires ARM plus anciens que $source"
}

# Lance l'étape $1 ; sa sortie va dans son journal (redirigée par l'appelant). Appelée dans un
# « if » : set -e n'y joue pas, chaque branche enchaîne donc ses commandes par && et rend le code
# de la dernière.
lancer() {
  case $1 in
    epingles) epingles ;;
    fmt) ./build.sh fmt --all -- --check ;;
    clippy-x86) ./build.sh clippy --workspace --all-targets --locked --target x86_64-unknown-linux-gnu -- -D warnings ;;
    tests) ./build.sh test --workspace --locked --target x86_64-unknown-linux-gnu ;;
    simule) nabd-rs/test-simule.sh ;;
    piper) ./test-piper.sh ;;
    clippy-arm) ./build.sh clippy --workspace --all-targets --locked --target "$CIBLE_ARM" -- -D warnings ;;
    arm) ./build.sh ;;
    armv6) ./test-armv6.sh "$BINAIRES" ;;
    shellcheck)
      # Les motifs (image/*.sh…) sont développés ici, voulu.
      # shellcheck disable=SC2086
      shellcheck -x $SCRIPTS_STRICTS && shellcheck -S warning $SCRIPTS_AVERTISSEMENTS ;;
    web) nabweb-rs/test-web.sh ;;
    nginx) nabweb-rs/test-nginx.sh ;;
    paquet) paquet/test-paquet.sh ;;
    attente-reseau) image/test-attente-reseau.sh ;;
    systemd) paquet/test-systemd.sh ;;
    sauvegarde) nabzctl/test-sauvegarde.sh ;;
    fabrication)
      rm -rf "$TRAVAIL/paquet" &&
        paquet/fabriquer-paquet.sh "$(version)" "$BINAIRES" "$TRAVAIL/paquet" ;;
    image | image-zero2)
      # test-image.sh veut un dossier de sortie qui existe ; un cache pour les deux cartes
      # (chacune son image de DietPi).
      carte=zero
      [ "$1" = image ] || carte=zero2
      mkdir -p "$TRAVAIL/essais-$1" &&
        image/test-image.sh --carte "$carte" --paquet "$TRAVAIL/paquet" \
          --sortie "$TRAVAIL/essais-$1" --cache "$TRAVAIL/cache" ;;
  esac
}

usage() {
  sed -n '2,/^set -eu/p' "$0" | sed -e '/^set -eu/d' -e 's/^# \{0,1\}//' >&2
  exit 64
}

case ${1:-} in
  --liste) for etape in $ETAPES; do echo "$etape"; done; exit 0 ;;
  --rapide) [ $# -eq 1 ] || usage
    # shellcheck disable=SC2086 # la liste est découpée en mots, voulu
    set -- $ETAPES_RAPIDES ;;
  --sans-image) [ $# -eq 1 ] || usage
    etapes=
    for etape in $ETAPES; do
      case " $ETAPES_IMAGE " in *" $etape "*) ;; *) etapes="$etapes $etape" ;; esac
    done
    # shellcheck disable=SC2086
    set -- $etapes ;;
  -*) usage ;;
esac
# Sans argument, toutes les étapes (la liste est découpée en mots, voulu).
# shellcheck disable=SC2086
[ $# -gt 0 ] || set -- $ETAPES
for etape; do
  connue=0
  for nom in $ETAPES; do [ "$nom" != "$etape" ] || connue=1; done
  [ "$connue" -eq 1 ] || { echo "étape inconnue : $etape (voir --liste)" >&2; exit 64; }
done

mkdir -p "$TRAVAIL"
resume=$TRAVAIL/resume.txt
: >"$resume"
arm_lance=0
for etape; do
  journal=$TRAVAIL/$etape.log
  debut=$(date +%s)
  printf '%-16s ' "$etape"
  # Sans l'étape arm avant elles dans ce lancement, fabrication et image veulent des binaires à
  # jour.
  case $etape in
    fabrication | image | image-zero2)
      if [ "$arm_lance" -eq 0 ] && perimes=$(binaires_perimes); then
        echo "REFUSÉE : $perimes ; lancer « batterie.sh arm $etape »"
        exit 1
      fi ;;
  esac
  if lancer "$etape" >"$journal" 2>&1; then code=0; else code=$?; fi
  duree=$(($(date +%s) - debut))
  printf '%s code %s %ss\n' "$etape" "$code" "$duree" >>"$resume"
  if [ "$code" -ne 0 ]; then
    echo "ÉCHEC (code $code, ${duree} s) : $journal"
    tail -n 20 "$journal"
    exit "$code"
  fi
  echo "ok (${duree} s)"
  [ "$etape" != arm ] || arm_lance=1
done
echo "Toutes les étapes ont passé ($*). Résumé : $resume"
