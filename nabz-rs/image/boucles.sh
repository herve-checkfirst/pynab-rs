# shellcheck shell=sh
# Les périphériques loop attachés au fichier de travail de la fabrication, en un seul endroit :
# lu par « . boucles.sh » dans dans-conteneur.sh (dans le conteneur, depuis /depot) et
# test-image.sh (sur la machine).
#
# boucles_attachees CHEMIN… : écrit le nom (loopN) de chaque périphérique loop dont le fichier
# (backing_file, sans le « (deleted) » d'un fichier effacé) est l'un des CHEMINs. La
# comparaison est littérale : un chemin qui contient [, * ou ? n'est pas un motif.
# BOUCLES_SYS remplace /sys (essais).
boucles_attachees() {
  for _boucle_fichier in "${BOUCLES_SYS:-/sys}"/block/loop*/loop/backing_file; do
    [ -f "$_boucle_fichier" ] || continue
    _boucle_attache=$(cat "$_boucle_fichier" 2>/dev/null) || continue
    _boucle_attache=${_boucle_attache% (deleted)}
    for _boucle_chemin; do
      if [ "$_boucle_attache" = "$_boucle_chemin" ]; then
        _boucle_fichier=${_boucle_fichier%/loop/backing_file}
        echo "${_boucle_fichier##*/}"
        break
      fi
    done
  done
}
