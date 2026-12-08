#!/bin/sh
# nabzctl.sh, posé en /usr/local/sbin/nabzctl : nabzctl dans le PATH de root et de sudo, là
# où le paquet pose ses outils (installé par installer-paquet.sh, retiré au retour arrière
# d'une mise à jour, comme eux). Le programme est /opt/nabz/bin/nabzctl.
set -eu
exec /opt/nabz/bin/nabzctl "$@"
