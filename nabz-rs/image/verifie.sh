# shellcheck shell=sh
# L'assistant de vérification des scripts de nabz-rs/image, en un seul endroit : lu par
# « . verifie.sh » dans dans-conteneur.sh, test-image.sh et essai-qemu.sh (dans leur
# conteneur, depuis le dépôt monté).
#
# verifie LIBELLÉ COMMANDE… : lance la COMMANDE ; écrit « ok    LIBELLÉ » ou « ÉCHEC LIBELLÉ »
# (sur la sortie standard, alignés), et compte dans reussis et echecs.
reussis=0 echecs=0
verifie() {
  _verifie_libelle=$1
  shift
  if "$@"; then
    echo "ok    $_verifie_libelle"
    reussis=$((reussis + 1))
  else
    echo "ÉCHEC $_verifie_libelle"
    echecs=$((echecs + 1))
  fi
}
