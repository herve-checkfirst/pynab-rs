#!/bin/sh
# Essai à blanc de bascule.sh, dans Docker : bascule, état, retour, sur une arborescence
# jetable (RACINE), systemctl remplacé par echo, sans systemd ni lapin. Le binaire est celui
# de la machine (x86_64, compilé par test-web.sh ou ./build.sh build -p nabweb-rs).
#
#   nabz-rs/nabweb-rs/test-bascule.sh
set -eu
cd "$(dirname "$0")"
IMAGE=ghcr.io/rust-cross/rust-musl-cross@sha256:90fc4876d17c21346e55dfd4a344924b72c3bb38380749647461cd9595174789
BINAIRE=../target/x86_64-unknown-linux-gnu/debug/nabweb-rs
[ -x "$BINAIRE" ] || { echo "Compiler d'abord : ./build.sh build -p nabweb-rs --target x86_64-unknown-linux-gnu" >&2; exit 1; }
docker run --rm -i -v "$PWD":/crate:ro -v "$PWD/$BINAIRE":/nabweb-rs:ro "$IMAGE" sh -eu -c '
  dossier=$(mktemp -d) && cd "$dossier"
  cp /crate/bascule.sh /crate/nabweb.service /crate/nabweb-password /crate/nabweb-password.sudoers .
  cp /nabweb-rs nabweb-rs
  export RACINE=$dossier/racine SYSTEMCTL=echo EN_NABWEB= VISUDO=true FORCER=1
  mkdir -p "$RACINE/lib/systemd/system" "$RACINE/etc/pynab"
  echo "Django" > "$RACINE/lib/systemd/system/nabweb.service"
  verifie() { if eval "$1"; then echo "ok   $2"; else echo "ÉCHEC $2"; exit 1; fi; }
  ./bascule.sh etat | grep -q "Interface : Django"
  verifie true "état initial : Django"
  if ./bascule.sh installer >sortie 2>&1; then echo "ÉCHEC bascule sans mot de passe"; exit 1; fi
  verifie "grep -q \"Aucun mot de passe\" sortie && [ ! -f \"$RACINE/etc/systemd/system/nabweb.service\" ]" \
    "bascule refusée sans mot de passe"
  echo "mot-de-passe-du-lapin" | ./bascule.sh mot-de-passe >/dev/null
  verifie "grep -q argon2id \"$RACINE/etc/pynab/nabweb-password\"" "mot de passe réglé"
  ./bascule.sh installer >sortie 2>&1
  verifie "cmp -s nabweb.service \"$RACINE/etc/systemd/system/nabweb.service\"" "unité nabweb-rs en /etc"
  verifie "grep -q \"^daemon-reload\" sortie && grep -q \"^stop nabweb.service\" sortie" \
    "systemctl daemon-reload, stop nabweb.service"
  verifie "grep -q \"FAILED\" sortie" "vérification lancée (en échec ici, sans lapin)"
  verifie "[ -x \"$RACINE/opt/nabz/bin/nabweb-rs\" ]" "binaire en /opt/nabz/bin"
  verifie "[ -x \"$RACINE/usr/local/sbin/nabweb-password\" ]" "outil du mot de passe en /usr/local/sbin"
  verifie "cmp -s nabweb-password.sudoers \"$RACINE/etc/sudoers.d/nabweb-password\"" "règle sudo de l outil"
  verifie "[ \"\$(stat -c %a \"$RACINE/etc/sudoers.d/nabweb-password\")\" = 440 ]" "règle sudo en 0440"
  verifie "./bascule.sh etat | grep -q \"Interface : nabweb-rs\"" "état : nabweb-rs"
  ./bascule.sh retour >sortie
  verifie "[ ! -f \"$RACINE/etc/systemd/system/nabweb.service\" ] && [ -f \"$RACINE/lib/systemd/system/nabweb.service\" ]" \
    "retour : unité de Django seule"
  verifie "./bascule.sh etat | grep -q \"Interface : Django\"" "état : Django"
  verifie "[ -s \"$RACINE/etc/pynab/nabweb-password\" ]" "mot de passe gardé pour une autre bascule"
  unset FORCER
  if ./bascule.sh installer >sortie 2>&1; then echo "ÉCHEC bascule malgré la vérification"; exit 1; fi
  verifie "grep -q \"rien n.est changé\" sortie" "sans FORCER, une vérification en échec bloque"
'
