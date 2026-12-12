# shellcheck shell=sh
# Les images Docker épinglées par empreinte, en un seul endroit. Lu par les scripts
# (« . epingles.sh ») et par dev/compose.yaml (dev/.env est un lien vers ce fichier) : une
# affectation par ligne, sans guillemets ni « export », pour les deux. Quelques copies restent là
# où ce fichier ne peut pas être lu, à changer avec lui : les workflows (paquet/github-release.yml,
# la CI de la forge), le Dockerfile de nabz-voix, un commentaire de
# nabweb-rs/migrations/reference-pynab.sql ; l'étape « epingles » de batterie.sh vérifie qu'elles
# sont les mêmes. Les autres épingles (image et clé de DietPi, pilotes) : image/README.md,
# « Les épingles ».
# shellcheck disable=SC2034 # lues par les scripts qui incluent ce fichier

# Compilation et essais Rust (build.sh, les tests, la CI) : rust-musl-cross, cible ARMv6.
IMAGE_RUST=ghcr.io/rust-cross/rust-musl-cross@sha256:90fc4876d17c21346e55dfd4a344924b72c3bb38380749647461cd9595174789

# PostgreSQL : 17, celui de l'image de carte SD (Trixie) ; 15 ; 13, celui de Raspbian 11. Leur psql
# doit connaître \restrict (13.22, 15.14 et 17.6 au moins).
IMAGE_POSTGRES_17=postgres:17-alpine@sha256:cc4e2396139bef278ab10859a6c70354cdf388d845381a01ca0aadce12f104c0
IMAGE_POSTGRES_15=postgres:15-alpine@sha256:e18480a22d6e48f4d816a6696769b1ec09ac73a824c5649e49c7d8b684913f3d
IMAGE_POSTGRES_13=postgres:13-alpine@sha256:fb9065b6e3e213bdc07edd372a5b2a26245840b7fb65d1fd8b6700106d51805c

# nginx 1.18, celui de Raspbian 11 (nabweb-rs/test-nginx.sh, dev/compose.yaml).
IMAGE_NGINX=nginx:1.18@sha256:e90ac5331fe095cea01b121a3627174b2e33e06e83720e9a934c7b8ccc9c55a0

# Le relais Nostr local de test-garenne.sh.
IMAGE_RELAIS_NOSTR=scsibug/nostr-rs-relay@sha256:48d54c2d2781577cf3ed2951112f0953dc2c5e7c9d2ea20c64e8c0fa37d16e4d

# Le système sous un vrai systemd de paquet/test-systemd.sh (Debian, comme le lapin).
IMAGE_DEBIAN_SYSTEMD=debian@sha256:e5b6442dd2e9684cf5e87d8338b5968f3b348636fc0be6d7850a381e3731a2bd

# L'image de fabrication et d'essai de l'image de carte SD (image/fabriquer-image.sh et
# essai-qemu.sh) : Debian 13 slim (mêmes outils que le système du lapin :
# systemd 257 pour systemd-analyze, e2fsprogs).
IMAGE_DOCKER=debian@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0
# L'émulation ARM (qemu-user 9.2.2) pour binfmt_misc, enregistrée avec le drapeau F (le chroot
# n'a pas besoin de qemu).
IMAGE_BINFMT=tonistiigi/binfmt@sha256:1b804311fe87047a4c96d38b4b3ef6f62fca8cd125265917a9e3dc3c996c39e6

# Python : 3.9, celui de pynab (la base de référence, la CI) ; 3.11, celui de nabz-voix.
IMAGE_PYTHON_39=python:3.9-slim@sha256:2d97f6910b16bd338d3060f261f53f144965f755599aab1acda1e13cf1731b1b
IMAGE_PYTHON_311=python:3.11-slim@sha256:7032841967d07aa3353905945dc186901c89b6b319c61425f4439f677a4a8a34
