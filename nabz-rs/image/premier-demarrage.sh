#!/bin/sh
# Premier démarrage d'un lapin flashé avec l'image de nabz (nabz-premier-demarrage.service) :
# génère ce que l'image ne contient pas, parce que ce doit être propre à chaque lapin. Chaque
# élément n'est fait que s'il manque ou est incomplet : interrompu (coupure de courant), le
# script se relance au démarrage suivant et finit le travail. La marque
# /var/lib/nabz/premier-demarrage, posée en dernier (après un sync), arrête le service aux
# démarrages suivants ; un échec sort avec un code non nul, sans la poser.
#  - tant que DietPi n'a pas démarré (/boot/dietpi/.install_stage à -1), le nom du lapin sur le
#    réseau, nabaztag-<nnn>, donné par « nabz-wifi hostname » (les trois premiers chiffres de
#    l'identifiant du lapin, comme le point d'accès Nabaztag-<nnn> ; l'identifiant est tiré au
#    hasard et gardé dans /var/lib/nabz/wifi.json s'il n'y est pas) : seulement si
#    /boot/dietpi.txt a encore le nom de l'image (« nabaztag », AUTO_SETUP_NET_HOSTNAME), ou
#    déjà ce nom-là (un premier démarrage coupé). Le nom va d'abord au système (/etc/hostname,
#    la ligne 127.0.1.1 de /etc/hosts, hostname : avant Avahi, sinon Avahi, démarré avant que
#    DietPi applique le nom, annonçait DietPi.local pendant toute l'installation, essai réel),
#    puis dans dietpi.txt, que dietpi-firstboot applique ensuite. Un nom choisi avant le premier
#    démarrage reste ;
#  - la clé secrète de l'interface (/etc/pynab/secret_key), par nabz-cle-secrete, comme
#    install.sh ;
#  - les clés d'hôte SSH de Dropbear : DietPi (dietpi-firstboot) refait ensuite celles qui
#    existent, et seulement elles (sa boucle ne crée rien) ; sans celles-ci, Dropbear
#    n'aurait aucune clé ;
#  - le certificat « snakeoil » de PostgreSQL (ssl-cert), refait en entier si la clé ou le
#    certificat manque, avant PostgreSQL.
# Le machine-id (vide dans l'image) est généré par systemd puis par DietPi. Le mot de passe de
# root et de dietpi reste celui de l'image de DietPi : il se choisit dans l'interface (page
# Système, « Accès avancé »), seulement pour qui veut se servir de SSH.
#
# Essai à blanc (test-paquet.sh) : hors d'une copie installée (/usr, /opt, /etc),
# NABZ_ESSAI_RACINE préfixe les chemins et NABZ_ESSAI_PATH passe en tête du PATH
# (faux outils).
set -eu
PATH=/opt/nabz/bin:/usr/local/sbin:/usr/sbin:/sbin:/usr/local/bin:/usr/bin:/bin
case $0 in /usr/* | /opt/* | /etc/*) RACINE="" ;; *) RACINE=${NABZ_ESSAI_RACINE:-} PATH=${NABZ_ESSAI_PATH:+$NABZ_ESSAI_PATH:}$PATH ;; esac
export PATH
MARQUE=$RACINE/var/lib/nabz/premier-demarrage
DIETPI_TXT=$RACINE/boot/dietpi.txt
# Le nom posé par l'image (finir-image.sh), remplacé par nabaztag-<nnn>.
NOM_DE_L_IMAGE=nabaztag

# Écrit l'entrée standard dans FICHIER : à côté (FICHIER.nouveau), puis renommé, sur le disque
# (sync).
ecrire() { # FICHIER
  cat > "$1.nouveau"
  sync "$1.nouveau"
  mv -f "$1.nouveau" "$1"
  sync "$(dirname "$1")"
}

# Le nom sur le réseau, avant dietpi-firstboot (fin de ligne Windows comprise).
etat_dietpi=$(tr -d '\r' 2>/dev/null < "$RACINE/boot/dietpi/.install_stage" || echo absent)
if [ "$etat_dietpi" = -1 ]; then
  nom=$(nabz-wifi hostname)
  actuel=$(sed -n '/^[[:blank:]]*AUTO_SETUP_NET_HOSTNAME=/{s/^[^=]*=//p;q}' "$DIETPI_TXT" | tr -d '\r')
  if [ "$actuel" = "$NOM_DE_L_IMAGE" ] || [ "$actuel" = "$nom" ]; then
    printf '%s\n' "$nom" | ecrire "$RACINE/etc/hostname"
    if [ -f "$RACINE/etc/hosts" ]; then
      sed "s/^127\.0\.1\.1[[:blank:]].*/127.0.1.1 $nom/" "$RACINE/etc/hosts" | ecrire "$RACINE/etc/hosts"
      grep -q '^127\.0\.1\.1[[:blank:]]' "$RACINE/etc/hosts" ||
        printf '127.0.1.1 %s\n' "$nom" >> "$RACINE/etc/hosts"
    fi
    # Le nom du noyau, lu par Avahi à son démarrage (après ce service). Pas à blanc.
    if [ -z "$RACINE" ]; then hostname "$nom" || echo "hostname $nom refusé" >&2; fi
    sed "s/^[[:blank:]]*AUTO_SETUP_NET_HOSTNAME=.*/AUTO_SETUP_NET_HOSTNAME=$nom/" "$DIETPI_TXT" |
      ecrire "$DIETPI_TXT"
    echo "nom du lapin sur le réseau : $nom"
  fi
fi

nabz-cle-secrete

if command -v dropbearkey >/dev/null; then
  install -d -m 755 "$RACINE/etc/dropbear"
  for type in rsa ecdsa ed25519; do
    cle=$RACINE/etc/dropbear/dropbear_${type}_host_key
    if [ ! -s "$cle" ]; then
      # dropbearkey refuse d'écraser : un reste vide d'une coupure est retiré.
      rm -f "$cle" "$cle.pub"
      dropbearkey -t "$type" -f "$cle" >/dev/null
      echo "clé d'hôte SSH $type générée"
    fi
  done
fi

if command -v make-ssl-cert >/dev/null &&
  { [ ! -s "$RACINE/etc/ssl/private/ssl-cert-snakeoil.key" ] ||
    [ ! -s "$RACINE/etc/ssl/certs/ssl-cert-snakeoil.pem" ]; }; then
  make-ssl-cert generate-default-snakeoil --force-overwrite
  echo "certificat snakeoil généré"
fi

sync
install -d -m 755 "$(dirname "$MARQUE")"
date -u +%Y-%m-%dT%H:%M:%SZ | ecrire "$MARQUE"
echo "premier démarrage fait"
