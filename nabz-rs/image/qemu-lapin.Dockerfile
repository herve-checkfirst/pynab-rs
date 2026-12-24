# Le conteneur du lapin émulé de dev/compose.yaml : l'image Debian de ../epingles.sh
# (IMAGE_DOCKER, celle d'essai-qemu.sh), avec qemu et les outils de qemu-lapin.sh déjà installés,
# pour ne pas les réinstaller à chaque lancement. La liste des paquets reste celle de
# qemu_installer : un seul endroit.
ARG IMAGE_DOCKER
FROM ${IMAGE_DOCKER}
COPY qemu-lapin.sh /tmp/qemu-lapin.sh
RUN bash -euc '. /tmp/qemu-lapin.sh; qemu_installer; rm -rf /var/lib/apt/lists/* /tmp/qemu-lapin.sh'
