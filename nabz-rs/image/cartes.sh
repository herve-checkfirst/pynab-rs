# shellcheck shell=sh
# shellcheck disable=SC2034 # des variables lues par les scripts qui lisent ce fichier
# Les cartes que l'image sait viser, en un seul endroit : lu par « . cartes.sh » dans
# fabriquer-image.sh, test-image.sh et dans-conteneur.sh (dans son conteneur, depuis le dépôt
# monté). Une carte SD préparée pour l'une ne démarre pas l'autre : le noyau, l'arbre des
# périphériques et l'image de DietPi diffèrent. Le paquet de nabz, lui, est le même (binaires
# ARMv6, que l'ARMv7 exécute).
#
# carte CARTE : pose les variables de la CARTE (zero ou zero2) ; code 2 sinon, sans rien poser.
#   CARTE_MODELE      le modèle de Raspberry Pi (messages, nabz-image.txt) ;
#   CARTE_ARCH        l'architecture du système de l'image (son nom : …-trixie-armv6-…) ;
#   CARTE_NOYAU       la variante des noyaux de Raspberry Pi (linux-image-rpi-v6…) : tout noyau
#                     de l'image finit par « -CARTE_NOYAU » ;
#   CARTE_KERNEL      le fichier du noyau que le microprogramme de la carte démarre (partition
#                     FAT) ;
#   CARTE_DTB         l'arbre des périphériques de la carte (partition FAT) ;
#   CARTE_MICROCODES  les microcodes du Wi-Fi et du Bluetooth de la carte (chemins dans
#                     l'image, séparés par des espaces) : la puce varie d'un lot à l'autre sur le
#                     Zero 2 W (43436, 43436s, 43430b0), d'où plusieurs ;
#   DIETPI_IMAGE      l'image officielle de DietPi de la carte (Debian 13 Trixie) ;
#   DIETPI_SHA256_EPINGLEE  sa somme. DietPi remplace l'image sous le même nom : la nouvelle
#                     est refusée tant que cette somme n'est pas mise à jour (voir README.md,
#                     « Mettre à jour l'image de DietPi »). DIETPI_SHA256 dans l'environnement
#                     en essaie une autre sans changer le script.
carte() { # CARTE
  case $1 in
    zero)
      CARTE_MODELE="Raspberry Pi Zero W"
      CARTE_ARCH=armv6
      CARTE_NOYAU=rpi-v6
      CARTE_KERNEL=kernel.img
      CARTE_DTB=bcm2708-rpi-zero-w.dtb
      CARTE_MICROCODES="/lib/firmware/brcm/brcmfmac43430-sdio.bin
        /lib/firmware/brcm/BCM43430A1.hcd"
      # Raspberry Pi 1 et Zero (ARMv6, dépôt de Raspbian). DietPi 10.10.2, publiée le 2026-12-28
      # (noyau 6.18.65+rpt-rpi-v6), vérifiée le 2026-12-29 (somme et signature GPG).
      DIETPI_IMAGE=DietPi_RPi1-ARMv6-Trixie.img.xz
      DIETPI_SHA256_EPINGLEE=1934898677e21e43910b2a8c329c0cbab8186400c3dc1600f370fbc6ed91d74c
      ;;
    zero2)
      CARTE_MODELE="Raspberry Pi Zero 2 W"
      CARTE_ARCH=armv7
      CARTE_NOYAU=rpi-v7
      CARTE_KERNEL=kernel7.img
      CARTE_DTB=bcm2710-rpi-zero-2-w.dtb
      CARTE_MICROCODES="/lib/firmware/brcm/brcmfmac43436-sdio.bin
        /lib/firmware/brcm/brcmfmac43436s-sdio.bin
        /lib/firmware/brcm/brcmfmac43430b0-sdio.raspberrypi,model-zero-2-w.bin
        /lib/firmware/brcm/BCM43430A1.raspberrypi,model-zero-2-w.hcd
        /lib/firmware/brcm/BCM43430B0.raspberrypi,model-zero-2-w.hcd"
      # Raspberry Pi 2, 3, 4 et Zero 2 W en 32 bits (ARMv7, Debian armhf ; la même base que
      # l'image zero2 de Wulfaz/pynab). DietPi 10.10.2, publiée le 2026-12-28 (noyau
      # 6.18.65+rpt-rpi-v7, seul noyau, kernel7.img), vérifiée le 2026-12-29 (somme et signature GPG).
      DIETPI_IMAGE=DietPi_RPi2-ARMv7-Trixie.img.xz
      DIETPI_SHA256_EPINGLEE=e249f2b00a91d092a84d91a7ffb4fe6cadef18bf9dce25360439e5320891b16a
      ;;
    *)
      echo "carte : zero (Raspberry Pi Zero W) ou zero2 (Raspberry Pi Zero 2 W), pas « $1 »" >&2
      return 2
      ;;
  esac
}
