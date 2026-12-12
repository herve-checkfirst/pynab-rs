# shellcheck shell=sh
# Les images Docker épinglées des scripts de nabz-rs/image (fabriquer-image.sh, essai-qemu.sh,
# test-image.sh), lues par « . epingles.sh » : à changer ici seulement. Les autres épingles
# (image et clé de DietPi, pilotes) : README.md, « Les épingles ».
#
# L'image de fabrication et d'essai : Debian 13 slim (mêmes outils que le système du lapin :
# systemd 257 pour systemd-analyze, e2fsprogs).
# shellcheck disable=SC2034 # lues par les scripts qui incluent ce fichier
IMAGE_DOCKER=debian@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0
# L'émulation ARM (qemu-user 9.2.2) pour binfmt_misc, enregistrée avec le drapeau F (le chroot
# n'a pas besoin de qemu).
# shellcheck disable=SC2034
IMAGE_BINFMT=tonistiigi/binfmt@sha256:1b804311fe87047a4c96d38b4b3ef6f62fca8cd125265917a9e3dc3c996c39e6
