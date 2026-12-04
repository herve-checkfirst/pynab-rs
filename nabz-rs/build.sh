#!/bin/sh
# Compile tout l'espace de travail nabz-rs (nabz, nabd-rs, nabweb-rs, nabz-kws…) pour le
# Pi Zero W (ARMv6, musl statique) dans Docker, sans rien installer sur le serveur.
# Usage : ./build.sh [cargo …]
# (défaut : build --release --workspace --locked --target arm-unknown-linux-musleabihf)
# Le registre cargo reste dans le volume Docker nabz-cargo, la compilation dans target/.
# Tout le dépôt est monté : les tests lisent quelques fichiers hors de nabz-rs (migrations
# Django, __init__.py des applications).
# CARGO_HOME est déplacé hors de l'image : l'éditeur de liens ARM est donc redonné ici.
# CARGO_BUILD_JOBS, s'il est défini, est transmis (CARGO_BUILD_JOBS=2 ./build.sh …).
set -eu
cd "$(dirname "$0")"
IMAGE=ghcr.io/rust-cross/rust-musl-cross@sha256:90fc4876d17c21346e55dfd4a344924b72c3bb38380749647461cd9595174789
[ $# -gt 0 ] || set -- build --release --workspace --locked --target arm-unknown-linux-musleabihf
exec docker run --rm --user "$(id -u):$(id -g)" \
  -e CARGO_HOME=/cargo -e CARGO_BUILD_JOBS -e CARGO_TARGET_ARM_UNKNOWN_LINUX_MUSLEABIHF_LINKER=arm-unknown-linux-musleabihf-gcc \
  -v nabz-cargo:/cargo -v "$PWD/..":/src -w /src/nabz-rs \
  "$IMAGE" cargo "$@"
