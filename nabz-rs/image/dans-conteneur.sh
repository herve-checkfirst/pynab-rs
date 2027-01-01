#!/bin/bash
# Fabrication de l'image, dans le conteneur privilégié lancé par fabriquer-image.sh (Debian 13,
# root). Ne se lance pas à la main. Variables : CARTE (zero ou zero2, voir cartes.sh), VERSION,
# COMMIT, HOTE (uid:gid du propriétaire des fichiers écrits), PAQUET_LOCAL (1 : le paquet est
# dans /paquet), DIETPI_SHA256 (une autre somme de l'image de DietPi, pour en essayer une plus
# récente ; sa signature reste vérifiée), PANNE (essais de test-image.sh, voir panne()).
# Montages : /depot (le dépôt, en lecture seule), /sortie, /cache, /paquet.
#
# Étapes :
#  1. outils du conteneur ; image de DietPi téléchargée (ou reprise du cache), somme et
#     signature GPG vérifiées ; paquet de nabz téléchargé et vérifié (signature, sommes) ;
#     voix Piper du français téléchargée (ou reprise du cache), taille et somme vérifiées ;
#  2. image décompressée dans un fichier de travail (IMG), agrandie
#     de AGRANDIR_MIO, partitions montées par deux périphériques loop (décalage et taille de
#     chaque partition dans le fichier : aucun autre périphérique n'est touché) : / sur RACINE,
#     la partition FAT sur RACINE/boot/firmware ;
#  3. dans_chroot (bubblewrap) : l'image devient la racine d'un espace confiné, ARM émulé
#     (voir dans_chroot) ; dans-image.sh y installe nabz ; finir-image.sh y règle dietpi.txt et
#     y nettoie tout ce qui est unique ou propre à la fabrication. Le conteneur n'écrit plus
#     rien dans l'image ensuite : un lien symbolique laissé par un paquet ne le mène nulle part ;
#  4. vérifications (échec si l'une rate) de ce que dans-image.sh a installé, et du
#     confinement (controles_du_confinement) ;
#  5. démontage, système de fichiers et partition réduits au plus juste (DietPi les agrandit au
#     premier démarrage), compression xz, somme SHA256.
# Le piège de sortie démonte et libère les périphériques loop dans tous les cas (sauf
# SIGKILL : voir fabriquer-image.sh). Une seule fabrication à la fois sur la machine : le
# conteneur porte un nom fixe (nabz-image), que Docker refuse de donner deux fois.
#
# Limites du confinement (risque résiduel, accepté : seuls les paquets signés de Debian, de
# DietPi et de nabz tournent dedans) : pas de filtre seccomp (bubblewrap n'en pose pas sans
# programme fourni), le réseau du conteneur, et le noyau de la machine partagé.
set -euo pipefail
# Une erreur dans $(…) arrête aussi le script.
shopt -s inherit_errexit
export LC_ALL=C.UTF-8 DEBIAN_FRONTEND=noninteractive

# --- Épingles ---------------------------------------------------------------------------------
# L'image de DietPi de chaque carte et sa somme : cartes.sh (carte, plus bas).
# Clé principale de MichaIng (DietPi), qui signe les images par une de ses sous-clés, gardée
# dans le dépôt (dietpi-michaing.asc : rien n'est téléchargé pour la vérifier). Source : notes
# de version de DietPi v8.22 (dépôt MichaIng/DietPi-Docs, docs/releases/v8_22.md : « Our public
# GPG keyring can be found at https://github.com/MichaIng.gpg »), copie prise le 2026-12-09 ;
# empreinte et sous-clés recoupées le 2026-12-10 avec keys.openpgp.org et keyserver.ubuntu.com.
DIETPI_CLE=/depot/nabz-rs/image/dietpi-michaing.asc
DIETPI_CLE_EMPREINTE=974105F494304547F1A9E5E00442B9ADE65643FE
# Les versions publiées de nabz (assets de la page Releases) : le même dépôt que
# NABZ_DEPOT_GITHUB de paquet/signer-version.sh et RELEASES_URL de paquet/nabz-upgrade.
DEPOT_PUBLIC=https://github.com/herve-checkfirst/pynab-rs
# La voix Piper de l'image, celle du français : sa ligne de la table des voix (une ligne
# d'en-tête, puis « langue nom url_onnx sha256_onnx taille_onnx url_json sha256_json
# taille_json », séparés par des tabulations), la même que lit nabz. Les adresses sont celles
# d'un commit de rhasspy/piper-voices sur Hugging Face.
VOIX_TABLE=/depot/nabz-rs/nabvoices/voix-piper.tsv
VOIX_LANGUE=fr_FR
# Place ajoutée à la partition racine le temps de l'installation (en-têtes du noyau,
# compilateur, PostgreSQL, sons…), puis rendue.
AGRANDIR_MIO=2560
# Place laissée libre dans le système de fichiers réduit (DietPi l'agrandit au premier
# démarrage, mais le premier démarrage écrit avant).
MARGE_MIO=128
# Les seules capacités de root dans le chroot (bubblewrap : toutes retirées, puis celles-ci ;
# no_new_privs : aucun programme lancé dedans n'en regagne). Chacune pour une raison :
#  - CAP_CHOWN, CAP_FOWNER, CAP_FSETID, CAP_DAC_OVERRIDE : dpkg et apt (fichiers d'autres
#    utilisateurs, droits et bits setuid gardés), install -o, chown des scripts des paquets ;
#  - CAP_SETUID, CAP_SETGID : apt (utilisateur _apt), runuser -u postgres (pg_ctlcluster,
#    psql), useradd ;
#  - CAP_KILL : pg_ctlcluster stop (signal au serveur, qui appartient à postgres) ;
#  - CAP_SETFCAP : dpkg et les scripts des paquets qui posent des capacités de fichier (setcap) ;
#  - CAP_AUDIT_WRITE : PAM de runuser (journal d'audit).
# Refusées, entre autres : CAP_SYS_CHROOT (un chroot dans le chroot, pour en sortir),
# CAP_SYS_ADMIN (mount…), CAP_MKNOD, CAP_SYS_MODULE, CAP_SYS_RAWIO, CAP_SYS_PTRACE,
# CAP_NET_ADMIN, CAP_NET_RAW, CAP_SYS_BOOT, CAP_SYS_TIME, CAP_NET_BIND_SERVICE.
CAPACITES_CHROOT=(CAP_CHOWN CAP_DAC_OVERRIDE CAP_FOWNER CAP_FSETID CAP_KILL CAP_SETGID CAP_SETUID
  CAP_SETFCAP CAP_AUDIT_WRITE)
# ----------------------------------------------------------------------------------------------

# Les variables de fabriquer-image.sh, vérifiées avant de servir dans des chemins, dans
# nabz-image.txt ou dans chown.
# variable_conforme NOM REGEX : la variable NOM correspond à REGEX (expression étendue, entière).
variable_conforme() {
  [[ ${!1:-} =~ $2 ]] || { echo "$1 refusée : « ${!1:-} »" >&2; exit 2; }
}
variable_conforme CARTE '^(zero|zero2)$'
variable_conforme VERSION '^[0-9]+\.[0-9]+\.[0-9]+$'
variable_conforme HOTE '^[0-9]+:[0-9]+$'
variable_conforme COMMIT '^([0-9a-f]{12}( \+ modifié)?|inconnu)$'
variable_conforme DIETPI_SHA256 '^([0-9a-f]{64})?$'
# shellcheck source=SCRIPTDIR/cartes.sh
. /depot/nabz-rs/image/cartes.sh
carte "$CARTE"
DIETPI_URL=https://dietpi.com/downloads/images/$DIETPI_IMAGE
DIETPI_SHA256=${DIETPI_SHA256:-$DIETPI_SHA256_EPINGLEE}
NOM=nabz-$VERSION-dietpi-trixie-$CARTE_ARCH
# Le nom de l'image rendue : NOM, puis la date de fabrication (UTC) et le commit court du dépôt
# (« -modifie » s'il y avait des changements pas enregistrés). Deux images différentes n'ont
# jamais le même nom : on ne grave pas l'ancienne par erreur. Noté aussi dans nabz-image.txt.
RENDU=$NOM-$(date -u +%Y%m%d)
if [[ $COMMIT != inconnu ]]; then RENDU+=-${COMMIT:0:7}; fi
if [[ $COMMIT == *modifié ]]; then RENDU+=-modifie; fi
# Le fichier de travail : une image .img que l'utilisateur aurait décompressée dans SORTIE
# n'est jamais touchée.
IMG=/sortie/$NOM.img.travail
# Le suffixe des fichiers écrits à côté avant d'être renommés (SORTIE, cache).
NOUVEAU=.nouveau
RACINE=/mnt/nabz
TRAVAIL=$(mktemp -d)
montages=()
image_ecrite=0
# shellcheck source=SCRIPTDIR/boucles.sh
. /depot/nabz-rs/image/boucles.sh
# shellcheck source=SCRIPTDIR/verifie.sh
. /depot/nabz-rs/image/verifie.sh

# Sortie, réussie ou non : démontages dans l'ordre inverse, puis chaque périphérique loop
# attaché au fichier de travail libéré (échec s'il en reste). Plus rien ne tourne dans l'image :
# dans_chroot emporte tout ce qu'il a lancé. En cas d'échec, seul ce que cette fabrication a
# créé est retiré (le fichier de travail et les .nouveau) : une image réussie avant reste. Un
# second Ctrl-C n'interrompt pas ce nettoyage.
fin() {
  code=$?
  trap '' INT TERM
  set +e
  for ((i = ${#montages[@]} - 1; i >= 0; i--)); do
    umount "${montages[i]}" 2>/dev/null || umount -l "${montages[i]}"
  done
  for boucle in $(boucles_attachees "$IMG"); do liberer "/dev/$boucle" || code=1; done
  if [ -z "$(boucles_attachees "$IMG")" ]; then
    echo "périphériques loop de la fabrication : tous détachés"
  fi
  if [ "$code" -ne 0 ] && [ $image_ecrite -eq 1 ]; then
    echo "ÉCHEC (code $code) après l'écriture de /sortie/$RENDU.img.xz : l'image est complète," \
      "mais un périphérique loop n'a pas pu être libéré (voir plus haut)" >&2
  elif [ "$code" -ne 0 ]; then
    rm -f "$IMG" "/sortie/$RENDU.img.xz$NOUVEAU" "/sortie/$RENDU.img.xz.sha256$NOUVEAU"
    echo "ÉCHEC (code $code) : rien de cette fabrication n'est gardé dans /sortie" >&2
  fi
  rm -rf "$TRAVAIL"
  exit "$code"
}
trap fin EXIT
# Ctrl-C, terminal fermé ou arrêt du conteneur (docker run les transmet) : sortie, donc fin().
trap 'exit 130' INT
trap 'exit 129' HUP
trap 'exit 143' TERM
# Essai (test-image.sh) : PANNE=ÉTAPE fait échouer la fabrication à cette étape ; « attente »
# l'y arrête (pour un Ctrl-C). PANNE=confinement : l'essai à blanc des contrôles du
# confinement (voir plus bas), puis échec.
panne() { # ÉTAPE
  if [ "${PANNE:-}" = "$1" ]; then
    echo "PANNE $1 (essai)" >&2
    exit 1
  fi
  if [ "${PANNE:-}" = "attente-$1" ]; then
    echo "ATTENTE $1 (essai)" >&2
    sleep 600
  fi
}
# Un fichier téléchargé : à côté (FICHIER.nouveau), puis renommé, rendu au
# propriétaire.
telecharger() { # URL FICHIER
  curl -fsSL --retry 3 -o "$2$NOUVEAU" "$1"
  mv -f "$2$NOUVEAU" "$2"
  chown "$HOTE" "$2"
}
# Détache un périphérique loop, et vérifie qu'il l'est : une ouverture passagère (udev de la
# machine qui sonde le nouveau périphérique) peut faire échouer le détachement ; il est retenté.
liberer() { # PÉRIPHÉRIQUE
  for _ in 1 2 3 4 5 6 7 8 9 10; do
    losetup -d "$1" 2>/dev/null
    [ -e "/sys/block/${1#/dev/}/loop/backing_file" ] || return 0
    sleep 1
  done
  echo "ATTENTION : $1 n'a pas pu être détaché (losetup -d $1 dans un conteneur privilégié)" >&2
  return 1
}
monter() { # mount ARGUMENTS… POINT
  mount "$@"
  montages+=("${!#}")
}
etape() { echo "== $*"; }
# bubblewrap, copié sous un autre nom que /usr/bin/bwrap : sur une machine Ubuntu (24.04 et
# après), le profil AppArmor bwrap-userns-restrict s'attache à ce chemin, même dans un
# conteneur, et retire toute capacité à ce qui tourne dedans (dpkg ne pourrait plus rien changer
# de propriétaire). Ce profil vise les espaces de noms des utilisateurs ordinaires ; root, ici,
# n'en crée pas.
BWRAP=/usr/local/sbin/bwrap-fabrication
# Lance une commande dans l'image, confinée par bubblewrap : RACINE devient / (pivot_root :
# l'arbre du conteneur n'y est plus monté, et /proc/1/root est cette racine) ; /dev minimal
# (null, zero, random, tty… : aucun disque de la machine) ; un /proc neuf, celui de son espace
# de PID, où bubblewrap remonte de lui-même sysrq-trigger, irq et bus en lecture seule, et
# /proc/sys en lecture seule (--ro-bind) ; /sys en lecture seule ; /run, /tmp et /dev/shm en
# mémoire, neufs à chaque appel, /tmp et /dev/shm ouverts à tous (1777, comme sur un système :
# apt y vérifie les signatures sous l'utilisateur _apt, PostgreSQL y met sa mémoire partagée) ;
# le resolv.conf du conteneur par-dessus celui de l'image (en lecture seule : celui de DietPi
# reste dans l'image). Espaces de PID, d'IPC et de nom d'hôte à elle : à sa sortie (ou à celle
# du script : --die-with-parent), le noyau tue tout ce qui reste dedans (un serveur oublié, un
# démon lancé par un paquet). Nouvelle session (pas de terminal à piloter), capacités réduites à
# CAPACITES_CHROOT, environnement neuf. Le réseau reste celui du conteneur (apt).
# SYSTEMD_OFFLINE=1 : systemctl n'essaie pas de parler à un systemd (il n'y en a pas).
# CONFINEMENT=affaibli (essai à blanc seulement, PANNE=confinement) : /dev, /proc et /sys du
# conteneur, /depot et /sortie visibles, toutes les capacités ; les contrôles du confinement
# doivent alors tous échouer.
CONFINEMENT=entier
dans_chroot() { # COMMANDE ARGUMENTS…
  local confinement=() c
  if [ "$CONFINEMENT" = entier ]; then
    confinement=(--dev /dev --proc /proc --ro-bind /proc/sys /proc/sys --ro-bind /sys /sys
      --cap-drop ALL)
    for c in "${CAPACITES_CHROOT[@]}"; do confinement+=(--cap-add "$c"); done
  else
    confinement=(--dev-bind /dev /dev --bind /proc /proc --bind /sys /sys
      --ro-bind /depot /depot --ro-bind /sortie /sortie --cap-add ALL)
  fi
  "$BWRAP" --bind "$RACINE" / "${confinement[@]}" --perms 1777 --tmpfs /dev/shm \
    --tmpfs /run --perms 1777 --tmpfs /tmp --ro-bind /etc/resolv.conf /etc/resolv.conf \
    --unshare-pid --unshare-ipc --unshare-uts --die-with-parent --new-session --clearenv \
    --setenv PATH /usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin \
    --setenv HOME /root --setenv LC_ALL C.UTF-8 --setenv DEBIAN_FRONTEND noninteractive \
    --setenv SYSTEMD_OFFLINE 1 -- "$@"
}
# Le chemin, dans le conteneur, du fichier CHEMIN de l'image (absolu dans l'image), liens
# résolus : échec s'il mène hors de RACINE. Pour lire l'image depuis le conteneur sans qu'un
# lien laissé par un paquet n'y fasse lire un fichier du conteneur.
sur_l_image() { # CHEMIN
  local vrai
  vrai=$(readlink -f -- "$RACINE$1") || return 1
  case $vrai in
    "$RACINE"/*) echo "$vrai" ;;
    *) echo "$1 : mène hors de l'image ($vrai), refusé" >&2; return 1 ;;
  esac
}

etape "Outils du conteneur"
apt-get update -q >/dev/null
apt-get install -y -q --no-install-recommends ca-certificates curl gpg gpgv xz-utils fdisk \
  e2fsprogs openssl systemd kmod binutils device-tree-compiler bubblewrap >/dev/null
install -m 755 /usr/bin/bwrap "$BWRAP"

etape "Image de DietPi : $DIETPI_IMAGE"
base=/cache/$DIETPI_IMAGE
# L'image et sa signature, gardées ensemble dans le cache ; reprises si la somme convient.
if ! echo "$DIETPI_SHA256  $base" | sha256sum -c --status 2>/dev/null || [ ! -s "$base.asc" ]; then
  telecharger "$DIETPI_URL" "$base"
  telecharger "$DIETPI_URL.asc" "$base.asc"
fi
echo "$DIETPI_SHA256  $base" | sha256sum -c --status || {
  echo "somme de $DIETPI_IMAGE : $(sha256sum "$base" | cut -d' ' -f1)," \
    "épinglée : $DIETPI_SHA256" >&2
  echo "DietPi a sans doute publié une nouvelle image : voir README.md," \
    "« Mettre à jour l'image de DietPi »" >&2
  exit 1
}
echo "somme vérifiée : $DIETPI_SHA256"
# La signature : par une clé (ou sous-clé) dont la clé principale est celle épinglée.
# gpgv et un trousseau qui ne contient que cette clé (ni agent, ni confiance à régler). Il faut
# GOODSIG et VALIDSIG, et aucun des statuts d'une clé expirée, révoquée, d'une signature
# mauvaise ou invérifiable (EXPKEYSIG, REVKEYSIG, EXPSIG, BADSIG, ERRSIG).
gpg --batch --dearmor < "$DIETPI_CLE" > "$TRAVAIL/dietpi.gpg"
signature_valide() {
  statut=$(gpgv --status-fd 1 --keyring "$TRAVAIL/dietpi.gpg" "$base.asc" "$base" 2>/dev/null ||
    true)
  # VALIDSIG <empreinte de la sous-clé> … <empreinte de la clé principale> (dernier champ).
  principale=$(echo "$statut" | awk '$2 == "VALIDSIG" { print $NF }')
  [ "$principale" = "$DIETPI_CLE_EMPREINTE" ] && echo "$statut" | grep -q '^\[GNUPG:\] GOODSIG ' &&
    ! echo "$statut" | grep -Eq '^\[GNUPG:\] (EXPKEYSIG|REVKEYSIG|EXPSIG|BADSIG|ERRSIG) '
}
# Une signature refusée est effacée du cache : la fabrication suivante la retélécharge (un
# téléchargement coupé ne bloque pas toutes les suivantes).
if ! signature_valide; then
  rm -f "$base.asc"
  echo "signature GPG de $DIETPI_IMAGE refusée (abîmée, ou pas de la clé de DietPi" \
    "$DIETPI_CLE_EMPREINTE) : effacée du cache, retéléchargée à la prochaine fabrication" >&2
  echo "$statut" >&2
  exit 1
fi
echo "signature GPG vérifiée : clé de DietPi $DIETPI_CLE_EMPREINTE"

etape "Paquet de nabz $VERSION"
paquet=$TRAVAIL/paquet
mkdir "$paquet"
fichiers="nabz-$VERSION-armv6.tar.gz nabz-donnees-$VERSION.tar.gz SHA256SUMS"
signe=1
if [ "${PAQUET_LOCAL:-}" = 1 ]; then
  source_paquet="paquet local, dépôt $COMMIT"
  for f in $fichiers; do cp "/paquet/$f" "$paquet/"; done
  if [ -f /paquet/SHA256SUMS.sig ]; then cp /paquet/SHA256SUMS.sig "$paquet/"; else signe=0; fi
else
  source_paquet="version publiée v$VERSION ($DEPOT_PUBLIC)"
  publies=/cache/nabz-$VERSION
  if [ ! -d "$publies" ]; then
    mkdir "$publies"
    chown "$HOTE" "$publies"
  fi
  for f in $fichiers SHA256SUMS.sig; do
    [ -s "$publies/$f" ] || telecharger "$DEPOT_PUBLIC/releases/download/v$VERSION/$f" "$publies/$f"
    cp "$publies/$f" "$paquet/"
  done
fi
if [ $signe -eq 1 ]; then
  # La clé du dépôt, pas celle de l'archive : c'est elle que le lapin croira ensuite.
  openssl pkeyutl -verify -pubin -inkey /depot/nabz-rs/paquet/signature-versions.pub -rawin \
    -in "$paquet/SHA256SUMS" -sigfile "$paquet/SHA256SUMS.sig" >/dev/null || {
    echo "signature de SHA256SUMS fausse (clé nabz-rs/paquet/signature-versions.pub)" >&2
    exit 1
  }
  echo "signature de SHA256SUMS vérifiée (nabz-rs/paquet/signature-versions.pub)"
else
  echo "ATTENTION : paquet local sans SHA256SUMS.sig : vérifié par ses seules sommes"
  source_paquet="$source_paquet, non signé"
fi
(cd "$paquet" && sha256sum -c --quiet SHA256SUMS)
cmp -s <(tar -xzOf "$paquet/nabz-$VERSION-armv6.tar.gz" "nabz-$VERSION/VERSION" | tr -d ' \r\n') \
  <(printf %s "$VERSION") || { echo "l'archive n'est pas la version $VERSION" >&2; exit 1; }

etape "Voix Piper ($VOIX_LANGUE, $VOIX_TABLE)"
# Sa ligne, vérifiée avant de servir dans une adresse ou un nom de fichier.
IFS=$'\t' read -r _langue VOIX_NOM url_onnx somme_onnx taille_onnx url_json somme_json taille_json \
  < <(awk -F '\t' -v langue="$VOIX_LANGUE" 'NR > 1 && $1 == langue' "$VOIX_TABLE") || {
  echo "pas de voix $VOIX_LANGUE dans $VOIX_TABLE" >&2
  exit 1
}
ADRESSE_VOIX='^https://huggingface\.co/rhasspy/piper-voices/resolve/[0-9a-f]{40}/[A-Za-z0-9_./-]+$'
variable_conforme VOIX_NOM '^[A-Za-z0-9_-]+$'
for v in url_onnx url_json; do
  variable_conforme "$v" "$ADRESSE_VOIX"
  [[ ${!v} != *..* ]] || { echo "$v refusée : « ${!v} »" >&2; exit 2; }
done
for v in somme_onnx somme_json; do variable_conforme "$v" '^[0-9a-f]{64}$'; done
for v in taille_onnx taille_json; do variable_conforme "$v" '^[0-9]+$'; done
# Vrai si FICHIER a la TAILLE et la SOMME (SHA-256) de la table.
conforme() { # FICHIER TAILLE SOMME
  [ -f "$1" ] && [ "$(stat -c %s "$1")" = "$2" ] && echo "$3  $1" | sha256sum -c --status
}
# Reprise du cache (rangée sous sa somme) si elle est conforme, sinon téléchargée ; une copie
# qui ne l'est pas est effacée du cache, et la fabrication échoue.
voix=$TRAVAIL/voix-piper
mkdir -p "$voix" /cache/voix-piper
chown "$HOTE" /cache/voix-piper
voix_fichier() { # URL TAILLE SOMME NOM
  local cache=/cache/voix-piper/$3
  if ! conforme "$cache" "$2" "$3"; then
    telecharger "$1" "$cache"
    conforme "$cache" "$2" "$3" || {
      rm -f "$cache"
      echo "$4 : taille ou somme SHA-256 fausse ($1), effacé du cache" >&2
      exit 1
    }
  fi
  cp "$cache" "$voix/$4"
}
voix_fichier "$url_onnx" "$taille_onnx" "$somme_onnx" "$VOIX_NOM.onnx"
voix_fichier "$url_json" "$taille_json" "$somme_json" "$VOIX_NOM.onnx.json"
echo "voix $VOIX_NOM : taille et somme SHA-256 vérifiées"

etape "Image décompressée et agrandie de $AGRANDIR_MIO Mio"
# Le fichier de travail ; l'image finale n'est écrite qu'à la fin.
xz -dc "$base" > "$IMG"
truncate -s "+${AGRANDIR_MIO}M" "$IMG"
# Les partitions : 1, FAT (démarrage) ; 2, ext4 (racine), la dernière, agrandie jusqu'au bout.
# sfdisk les nomme FICHIER1, FICHIER2 : le nom du fichier de travail (.img.travail) ne finit pas
# par un chiffre (sinon ce serait FICHIERp1).
nb_partitions=$(sfdisk -l -o Device "$IMG" | grep -c "^${IMG}[0-9]" || true)
[ "$nb_partitions" -eq 2 ] || {
  echo "image : deux partitions attendues, $nb_partitions trouvée(s)" >&2
  exit 1
}
echo ', +' | sfdisk -q --no-reread --no-tell-kernel -N 2 "$IMG"
partition() { # NUMÉRO : « début taille » en secteurs de 512 octets
  sfdisk -d "$IMG" | sed -n "s|^${IMG}$1 : start= *\([0-9]*\), size= *\([0-9]*\),.*|\1 \2|p"
}
# Un périphérique loop sur la partition NUMÉRO du fichier, et elle seule (libéré par fin(),
# comme tout périphérique attaché au fichier de travail).
boucle() { # NUMÉRO
  local debut taille
  read -r debut taille <<< "$(partition "$1")"
  [ -n "$taille" ] || { echo "partition $1 introuvable dans $IMG" >&2; exit 1; }
  # Le premier libre. Si tous sont pris (les snaps de la machine en tiennent souvent des
  # dizaines), le noyau en ajoute un, dont le nœud n'apparaît que dans le /dev de la machine :
  # celui du conteneur est une copie faite à son démarrage. Le nœud est alors créé ici.
  local libre
  libre=$(losetup --find) || exit 1
  [ -b "$libre" ] || mknod "$libre" b 7 "${libre#/dev/loop}"
  losetup --offset $((debut * 512)) --sizelimit $((taille * 512)) "$libre" "$IMG" || exit 1
  echo "$libre"
}
# Vrai si PÉRIPHÉRIQUE est un périphérique loop attaché au fichier de travail : vérifié avant
# chaque commande qui l'écrit (e2fsck, resize2fs, mount).
notre_boucle() { # PÉRIPHÉRIQUE
  if [[ $1 != /dev/loop[0-9]* ]] ||
    ! boucles_attachees "$IMG" | grep -x "${1#/dev/}" >/dev/null; then
    echo "$1 : pas un périphérique loop de $IMG, refusé" >&2
    exit 1
  fi
}
racine=$(boucle 2)
demarrage=$(boucle 1)
notre_boucle "$racine"
notre_boucle "$demarrage"
panne boucles
echo "périphériques loop : racine $racine, démarrage $demarrage (fichier $IMG)"
# e2fsck : code 1, erreurs corrigées (attendu après agrandissement ou réduction) ; au-delà, échec.
e2fsck -fy "$racine" >/dev/null || [ $? -le 1 ]
resize2fs "$racine" >/dev/null

etape "Partitions montées sur $RACINE"
mkdir -p "$RACINE"
monter "$racine" "$RACINE"
monter "$demarrage" "$RACINE/boot/firmware"
noyau=$(ls "$RACINE/lib/modules")
[ "$(echo "$noyau" | wc -l)" -eq 1 ] || {
  echo "un seul noyau attendu dans l'image : $noyau" >&2
  exit 1
}
# Celui de la carte : une autre image de DietPi (DIETPI_SHA256) ne passe pas pour la bonne.
[[ $noyau == *-"$CARTE_NOYAU" ]] || {
  echo "noyau de l'image : $noyau, pas un noyau $CARTE_NOYAU ($CARTE_MODELE)" >&2
  exit 1
}
echo "noyau de l'image : $noyau ($CARTE_MODELE)"
# dans_chroot pose le resolv.conf du conteneur par-dessus celui de l'image : il faut un fichier.
[ -f "$RACINE/etc/resolv.conf" ] && [ ! -L "$RACINE/etc/resolv.conf" ] || {
  echo "/etc/resolv.conf de l'image : un fichier ordinaire attendu" >&2
  exit 1
}

# Les contrôles du confinement, vus de dedans : chacun doit être refusé dans le chroot (sauf
# les capacités, comparées au masque exact). L'essai à blanc (PANNE=confinement) les lance sur
# un confinement affaibli (voir dans_chroot), où chacun doit échouer : un contrôle qui passerait
# quand même ne prouverait rien.
# Les numéros des capacités de CAPACITES_CHROOT (linux/capability.h).
declare -A NUMERO_CAPACITE=([CAP_CHOWN]=0 [CAP_DAC_OVERRIDE]=1 [CAP_FOWNER]=3 [CAP_FSETID]=4
  [CAP_KILL]=5 [CAP_SETGID]=6 [CAP_SETUID]=7 [CAP_AUDIT_WRITE]=29 [CAP_SETFCAP]=31)
# Capacités effectives et permises exactement CAPACITES_CHROOT, et no_new_privs. La limite
# (bounding set) n'est pas comparée : bubblewrap, lancé par root, la laisse entière, et rien ne
# peut la réduire après lui sans CAP_SETPCAP ; no_new_privs la rend sans effet (aucun
# programme setuid ni à capacités de fichier n'en regagne, les capacités permises ne font que
# décroître).
capacites_exactes() {
  local masque=0 c attendu
  for c in "${CAPACITES_CHROOT[@]}"; do
    # Une capacité ajoutée à CAPACITES_CHROOT sans son numéro ici : échec, pas un bit 0.
    [ -n "${NUMERO_CAPACITE[$c]:-}" ] || return 1
    masque=$((masque | 1 << NUMERO_CAPACITE[$c]))
  done
  attendu=$(printf 'CapPrm: %016x\nCapEff: %016x\nNoNewPrivs: 1' "$masque" "$masque")
  [ "$(dans_chroot /bin/sh -c 'grep -E "^(CapPrm|CapEff|NoNewPrivs):" /proc/self/status' |
    tr -s '\t ' ' ')" = "$attendu" ]
}
# « refusé » doit être écrit : un chroot qui ne se lance pas du tout ne passe pas pour un refus.
refuse_dans_le_chroot() { # COMMANDE (sh)
  [ "$(dans_chroot /bin/sh -c "{ $1 ; } >/dev/null 2>&1 && echo permis || echo refusé")" = refusé ]
}
# chroot(1) sort en 125 si l'appel chroot lui-même échoue (127 : la commande introuvable dans
# le nouveau /, ce qui prouverait que l'appel a réussi).
chroot_refuse() {
  [ "$(dans_chroot /bin/sh -c 'mkdir -p /tmp/c; chroot /tmp/c /bin/true >/dev/null 2>&1
    echo "$?"')" = 125 ]
}
controles_du_confinement() {
  verifie "chroot : capacités exactement celles de CAPACITES_CHROOT, no_new_privs" \
    capacites_exactes
  verifie "chroot : /depot et /sortie du conteneur invisibles (aussi par /proc/1/root)" \
    refuse_dans_le_chroot "test -e /depot || test -e /sortie || test -e /proc/1/root/depot ||
      test -e /proc/1/root/sortie"
  verifie "chroot : pas de chroot dans le chroot (sortie classique)" chroot_refuse
  verifie "chroot : mknod refusé" refuse_dans_le_chroot "mknod /tmp/n c 1 3"
  verifie "chroot : mount refusé" refuse_dans_le_chroot "mount -t tmpfs essai /mnt"
  # Ouverts en écriture sans rien y écrire (true >>) : refusés, puisqu'en lecture seule. Pas
  # « : >> » : un échec de redirection sur une commande spéciale comme « : » fait sortir sh
  # (POSIX), sans écrire « refusé ».
  verifie "chroot : /proc/sys en lecture seule" \
    refuse_dans_le_chroot "true >> /proc/sys/kernel/hostname"
  verifie "chroot : /proc/sysrq-trigger en lecture seule" \
    refuse_dans_le_chroot "true >> /proc/sysrq-trigger"
  verifie "chroot : /sys en lecture seule" \
    refuse_dans_le_chroot "true >> /sys/kernel/uevent_helper"
  verifie "chroot : aucun disque de la machine dans /dev" \
    refuse_dans_le_chroot "ls /dev | grep -Eq '^(sd|nvme|mmcblk|loop|vd|dm-)'"
}
if [ "${PANNE:-}" = confinement ]; then
  etape "Essai à blanc des contrôles du confinement, confinement affaibli"
  CONFINEMENT=affaibli
  controles_du_confinement
  if [ $reussis -eq 0 ]; then
    echo "ESSAI À BLANC : les $echecs contrôles du confinement échouent sans lui"
  else
    echo "ESSAI À BLANC RATÉ : $reussis contrôle(s) du confinement passent sans lui" >&2
  fi
  CONFINEMENT=entier
fi
panne confinement
panne montage
etape "Installation dans l'image (chroot ARM émulé)"
dans=$RACINE/root/nabz-image
mkdir -m 700 "$dans"
cp "$paquet"/* /depot/nabz-rs/image/* "$dans/"
cp -R "$voix" "$dans/"
# Essai : un processus laissé dans le chroot, puis un échec (fin() doit tout libérer quand même).
if [ "${PANNE:-}" = chroot ]; then
  dans_chroot /bin/sh -c 'sleep 600 & echo "PANNE chroot (essai)" >&2; exit 1'
fi
dans_chroot /bin/sh /root/nabz-image/dans-image.sh "$VERSION"
# Les noyaux installés après coup : celui de DietPi et, d'ordinaire, un plus récent, tiré par le
# méta-paquet des en-têtes (voir dans-image.sh). Le Pi démarre celui de CARTE_KERNEL
# (kernel.img pour le Zero W, kernel7.img pour le Zero 2 W).
noyaux=()
for n in "$RACINE"/lib/modules/*/kernel; do
  n=${n%/kernel}
  noyaux+=("${n##*/}")
done
noyau_demarre=""
for n in "${noyaux[@]}"; do
  if cmp -s "$(sur_l_image "/boot/vmlinuz-$n")" "$(sur_l_image "/boot/firmware/$CARTE_KERNEL")"; then
    noyau_demarre=$n
  fi
done
echo "noyaux installés : ${noyaux[*]} ; démarré ($CARTE_KERNEL) : ${noyau_demarre:-inconnu}"

etape "Réglages de DietPi et nettoyage (finir-image.sh, dans le chroot)"
dans_chroot /bin/sh /root/nabz-image/finir-image.sh "$VERSION" "$source_paquet" "$DIETPI_IMAGE" \
  "$DIETPI_SHA256" "${noyau_demarre:-inconnu}" "${noyaux[*]}" "$RENDU.img.xz" "$COMMIT" \
  "ARMv${CARTE_ARCH#armv} pour $CARTE_MODELE"

etape "Vérifications"
# Ce que dans-image.sh et install.sh ont installé, lu depuis le conteneur : ce qui dépend des
# paquets, de DietPi ou de la compilation (pas les simples copies de fichiers de dans-image.sh,
# qui échoue s'il en rate une). Pas de secret laissé par install.sh :
absent() { [ ! -e "$RACINE$1" ] && [ ! -L "$RACINE$1" ]; }
verifie "pas de clé secrète de l'interface" absent /etc/pynab/secret_key
verifie "pas de mot de passe de l'interface" absent /etc/pynab/nabweb-password
verifie "pas de policy-rc.d" absent /usr/sbin/policy-rc.d
# La voix Piper (dans-image.sh) : à nabz, comme son dossier, et telle que la table la décrit ;
# espeak-ng (install.sh), qui en donne les phonèmes.
voix_dans_l_image() { # FICHIER TAILLE SOMME
  local f nabz
  nabz=$(awk -F: '$1 == "nabz" { print $3 }' "$(sur_l_image /etc/passwd)")
  f=$(sur_l_image "/opt/nabz/donnees/voix-piper/$1") && [ -n "$nabz" ] &&
    [ "$(stat -c %u "$f")" = "$nabz" ] && [ "$(stat -c %u "${f%/*}")" = "$nabz" ] &&
    conforme "$f" "$2" "$3"
}
verifie "voix Piper $VOIX_NOM.onnx (à nabz, taille et somme)" \
  voix_dans_l_image "$VOIX_NOM.onnx" "$taille_onnx" "$somme_onnx"
verifie "voix Piper $VOIX_NOM.onnx.json (à nabz, taille et somme)" \
  voix_dans_l_image "$VOIX_NOM.onnx.json" "$taille_json" "$somme_json"
verifie "espeak-ng installé" test -x "$RACINE/usr/bin/espeak-ng"
# Les modules des quatre pilotes, pour le noyau démarré (vermagic) : nabz-pilotes ne compile
# que pour le plus récent de la variante (celui que z50-raspi-firmware copie dans
# /boot/firmware), pas pour celui de DietPi qu'il remplace.
verifie "$CARTE_KERNEL : un des noyaux installés" test -n "$noyau_demarre"
le_plus_recent() {
  [ "$noyau_demarre" = "$(printf '%s\n' "${noyaux[@]}" | sort -V | tail -n 1)" ]
}
verifie "$CARTE_KERNEL : le plus récent des noyaux installés" le_plus_recent
# Ceux de la carte seulement (le méta-paquet des en-têtes n'en tire pas d'une autre variante).
noyaux_de_la_carte() {
  local n
  for n in "${noyaux[@]}"; do [[ $n == *-"$CARTE_NOYAU" ]] || return 1; done
}
verifie "noyaux installés : tous $CARTE_NOYAU" noyaux_de_la_carte
module() { # NOYAU CHEMIN dans /lib/modules/<noyau>
  local f
  f=$(sur_l_image "/lib/modules/$1/$2") &&
    [ -f "$f" ] && [ "$(modinfo -F vermagic "$f" | cut -d' ' -f1)" = "$1" ]
}
# Les lignes « pilote commit » de pilotes.txt : la marque de nabz-pilotes pour le noyau
# compilé (gardée dans l'image : le crochet ne le recompile pas au premier démarrage).
pilotes_attendus=$(awk '$1 != "" && $1 !~ /^#/ { print $1, $3 }' /depot/nabz-rs/paquet/pilotes.txt)
marque_des_pilotes() { # NOYAU
  local f
  f=$(sur_l_image "/var/lib/nabz/pilotes/$1") && [ "$(cat "$f")" = "$pilotes_attendus" ]
}
n=$noyau_demarre
# Le son : le wm8960 du noyau (compressé, réactivé par l'install du fork, plus de copie à
# côté) ; nos modules max9759 et volume-gpio dans updates/.
for m in kernel/sound/soc/codecs/snd-soc-wm8960.ko.xz updates/snd-soc-max9759.ko \
  updates/snd-soc-volume-gpio.ko kernel/input/misc/tagtagtag-ears.ko \
  kernel/input/misc/st25r391x.ko kernel/input/misc/cr14.ko; do
  verifie "module $(basename "$m") pour $n" module "$n" "$m"
done
wm8960_du_noyau_seul() { # NOYAU
  local codecs
  codecs=$(sur_l_image "/lib/modules/$1/kernel/sound/soc/codecs") &&
    [ ! -e "$codecs/snd-soc-wm8960.ko" ] && [ ! -e "$codecs/snd-soc-wm8960.ko.xz.disabled" ]
}
verifie "wm8960 du noyau seul (ni ancienne copie ni .disabled)" wm8960_du_noyau_seul "$n"
verifie "modules.dep de $n à jour" \
  grep -q 'tagtagtag-ears.ko' "$(sur_l_image "/lib/modules/$n/modules.dep")"
verifie "marque des pilotes pour $n : les commits de pilotes.txt" marque_des_pilotes "$n"
# Le noyau bloqué avant le premier démarrage (nabz-systeme bloquer, par installer-paquet.sh) :
# ni DietPi ni apt upgrade ne le changent ; sa série est une de celles que nabz laisse passer.
bloque() { # PAQUET : « hold ok installed » dans la base dpkg de l'image
  awk -v paquet="$1" '$1 == "Package:" { ici = ($2 == paquet) } ici && $1 == "Status:" { print; exit }' \
    "$(sur_l_image /var/lib/dpkg/status)" | grep -qx 'Status: hold ok installed'
}
for m in "linux-image-$CARTE_NOYAU" "linux-headers-$CARTE_NOYAU"; do
  verifie "$m bloqué (apt-mark hold)" bloque "$m"
done
serie_du_noyau() { # NOYAU : sa série (6.18) est dans noyaux.txt
  sed -e 's/#.*//' -e 's/[[:space:]]//g' /depot/nabz-rs/paquet/noyaux.txt |
    grep -qxF "$(echo "${1%%[+-]*}" | cut -d. -f1,2)"
}
verifie "série du noyau $n dans noyaux.txt" serie_du_noyau "$n"
for o in tagtagtag-sound tagtagtag-ears st25r391x cr14; do
  verifie "overlay $o.dtbo dans /boot/firmware/overlays" \
    dtc -q -I dtb -O dts -o /dev/null "$(sur_l_image "/boot/firmware/overlays/$o.dtbo")"
done
config=$(sur_l_image /boot/firmware/config.txt)
for ligne in dtparam=i2c_arm=on dtparam=i2c_arm_baudrate=400000 dtparam=i2s=on dtoverlay=i2s-mmap \
  dtoverlay=tagtagtag-sound dtoverlay=tagtagtag-ears dtoverlay=cr14 '#dtoverlay=st25r391x'; do
  verifie "config.txt : $ligne" grep -qx -- "$ligne" "$config"
done
# Un système 32 bits : arm_64bit=1 ferait chercher au Zero 2 W un noyau 64 bits (kernel8.img).
verifie "config.txt sans arm_64bit=1" bash -c "! grep -q '^[[:blank:]]*arm_64bit=1' '$config'"
# Le Bluetooth : activer-bluetooth.sh --image pose la règle udev de /dev/serial1 d'après l'arbre
# du Pi Zero W ; celui de la carte doit dire la même chose (puce sur l'UART PL011, ttyAMA0).
serial1_de_la_carte() {
  [ "$(fdtget -t s "$(sur_l_image "/boot/firmware/$CARTE_DTB")" /aliases serial1)" = \
    /soc/serial@7e201000 ]
}
verifie "$CARTE_DTB : Bluetooth sur l'UART PL011 (serial1)" serial1_de_la_carte
verifie "règle udev 99-nabz-serial1.rules posée" \
  test -f "$(sur_l_image /etc/udev/rules.d/99-nabz-serial1.rules)"
verifie "règle udev de la lecture anticipée posée" \
  test -f "$(sur_l_image /etc/udev/rules.d/60-nabz-lecture-anticipee.rules)"
microcode() { # CHEMIN dans l'image (lien résolu)
  local f
  f=$(sur_l_image "$1") && [ -s "$f" ]
}
for m in $CARTE_MICROCODES; do
  verifie "microcode $(basename "$m")" microcode "$m"
done
for c in postinst.d header_postinst.d; do
  verifie "crochet du noyau $c/nabz-pilotes : lien vers /opt/nabz/share/nabz-pilotes" test \
    "$(readlink "$RACINE/etc/kernel/$c/nabz-pilotes")" = /opt/nabz/share/nabz-pilotes/nabz-pilotes
done
verifie "nabz-pilotes exécutable" test -x "$RACINE/opt/nabz/share/nabz-pilotes/nabz-pilotes"
# Les sources, pour le crochet : à leur commit épinglé (HEAD détachée par install.sh).
while read -r p _depot epingle; do
  case $p in '' | '#'*) continue ;; esac
  verifie "sources du pilote $p dans /opt, au commit ${epingle:0:12}" \
    grep -qx "$epingle" "$(sur_l_image "/opt/$p/.git/HEAD")"
done < /depot/nabz-rs/paquet/pilotes.txt
# Les Makefile des pilotes posent leurs overlays dans /boot/overlays : un lien vers ceux du
# microprogramme (z50-raspi-firmware les met à jour par rsync, sans effacer les nôtres).
lien_overlays() {
  case $(readlink "$RACINE/boot/overlays") in
    firmware/overlays | /boot/firmware/overlays) ;;
    *) return 1 ;;
  esac
}
verifie "/boot/overlays : lien vers firmware/overlays" lien_overlays
inactive() { ! active "$1"; }
# Unités : activées (« + »), et celles de nabz valides pour systemd 257 (celui de l'image, lu
# depuis le conteneur).
active() {
  [ -n "$(find "$RACINE/etc/systemd/system" -name "$1" -path '*.wants/*' -print -quit)" ]
}
unites=()
for u in nabboot.service+ nabd-rs.service+ nabz.service+ nabweb.socket+ nabweb.service \
  nabz-bt.socket+ nabz-bt.service nabz-upgrade-reprise.service+ nabzctl-reprise.service+ \
  nabz-premier-demarrage.service+ nabz-wifi.service+ nabz-attente-reseau.service \
  nabz-suivi-installation.service+; do
  unites+=("/etc/systemd/system/${u%+}")
  if [[ $u == *+ ]]; then verifie "${u%+} activée" active "${u%+}"; fi
done
# mixerd n'est plus activé : udev le démarre quand la carte son apparaît (règle du fork).
verifie "règle udev de tagtagtag-mixerd" test -f "$RACINE/etc/udev/rules.d/90-tagtagtag-sound.rules"
for u in hciuart.service NetworkManager.service; do
  verifie "$u activée" active "$u"
done
# netplan, s'il est là (tiré par le NetworkManager de Raspberry Pi) : détourné, remplacé par
# celui de nabz (installer-paquet.sh, netplan_rapide), le vrai gardé à côté.
netplan_de_nabz() {
  grep -qx /usr/sbin/netplan.debian "$RACINE/var/lib/dpkg/diversions" &&
    { [ -e "$RACINE/usr/sbin/netplan.debian" ] || [ -L "$RACINE/usr/sbin/netplan.debian" ]; } &&
    cmp -s "$RACINE/usr/sbin/netplan" /depot/nabz-rs/paquet/nabz-netplan
}
if [ -e "$RACINE/usr/sbin/netplan" ] || [ -L "$RACINE/usr/sbin/netplan" ]; then
  verifie "netplan : /usr/sbin/netplan de nabz, le vrai détourné vers netplan.debian" netplan_de_nabz
fi
blockly=/opt/nabz/donnees/nabblockly
verifie "nabblockly compilé" test -x "$RACINE$blockly/_build/default/rel/nabblockly/bin/nabblockly"
verifie "nabblockly.service présent, désactivé" \
  bash -c "test -f '$RACINE/lib/systemd/system/nabblockly.service' && ! find '$RACINE/etc/systemd/system' -name nabblockly.service -path '*.wants/*' | grep -q ."
verifie "nabblockly : distribution Erlang sur 127.0.0.1" \
  grep -q '^-kernel inet_dist_use_interface {127,0,0,1}$' "$RACINE$blockly/config/vm.args"
verifie "epmd sur 127.0.0.1 seulement" \
  grep -qx 'ListenStream=127.0.0.1:4369' "$RACINE/etc/systemd/system/epmd.socket.d/nabz.conf"
verifie "nabblockly sans root" grep -qx 'User=nabz' "$RACINE/lib/systemd/system/nabblockly.service"
verifie "epmd.service désactivé, epmd.socket activé (lancé à la demande)" \
  bash -c "! find '$RACINE/etc/systemd/system' -name epmd.service -path '*.wants/*' | grep -q . && find '$RACINE/etc/systemd/system' -name epmd.socket -path '*.wants/*' | grep -q ."
verifie "dietpi-motd.service désactivé" inactive dietpi-motd.service
# PostgreSQL démarré sans pg_ctlcluster (installer-paquet.sh) : le générateur, et ce qu'il
# écrit pour les clusters de l'image, lancé dans le chroot (les comptes de l'image).
generateur=/etc/systemd/system-generators/nabz-postgresql-generator
surcharges_postgresql() {
  # shellcheck disable=SC2016 # développé dans le chroot
  dans_chroot /bin/sh -euc 'sortie=$(mktemp -d) code=0
    "$1" "$sortie"
    grep -qx Type=notify "$sortie"/postgresql@*-main.service.d/nabz-direct.conf || code=1
    rm -rf "$sortie"
    exit $code' sh "$generateur"
}
verifie "générateur de PostgreSQL posé, exécutable" test -x "$RACINE$generateur"
verifie "générateur de PostgreSQL : le cluster main de l'image démarré directement" surcharges_postgresql
verifie "bluetoothd masqué" \
  test "$(readlink "$RACINE/etc/systemd/system/bluetooth.service")" = /dev/null
# Le Wi-Fi : nabz-wifi (activé plus haut) ; DietPi à l'écart du réseau, sa suite après le Wi-Fi.
verifie "dnsmasq et wpa_supplicant pour nabz-wifi" \
  test -x "$RACINE/usr/sbin/dnsmasq" -a -x "$RACINE/usr/sbin/wpa_supplicant"
verifie "liste noire Wi-Fi de DietPi retirée" absent /etc/modprobe.d/dietpi-disable_wifi.conf
verifie "config.txt sans dtoverlay=disable-wifi" bash -c \
  "! grep -q '^[[:blank:]]*dtoverlay=disable-wifi' '$config'"
for reglage in AUTO_SETUP_NET_WIFI_ENABLED=0 AUTO_SETUP_NET_ETHERNET_ENABLED=0 \
  AUTO_SETUP_BOOT_WAIT_FOR_NETWORK=0 CONFIG_NTP_MODE=4 AUTO_SETUP_TIMEZONE=Europe/Paris \
  AUTO_SETUP_LOCALE=fr_FR.UTF-8; do
  verifie "dietpi.txt : $reglage" grep -qx "$reglage" "$(sur_l_image /boot/dietpi.txt)"
done
verifie "une seule copie de dietpi.txt (aucune sur la partition FAT)" \
  absent /boot/firmware/dietpi.txt
# Le serveur SSH arrêté (« Accès avancé (SSH) » de l'interface l'active) : ni unité activée,
# ni lien de démarrage SysV.
verifie "dropbear.service désactivé" inactive dropbear.service
sans_lien_sysv() {
  [ -z "$(find "$RACINE"/etc/rc[2-5].d -name 'S*dropbear' -print -quit 2>/dev/null)" ]
}
verifie "dropbear sans lien de démarrage SysV" sans_lien_sysv
verifie "cmdline.txt : cfg80211.ieee80211_regdom=FR" \
  grep -qw cfg80211.ieee80211_regdom=FR "$(sur_l_image /boot/firmware/cmdline.txt)"
# Le matériel simulé de nabd-rs ne se demande que sur la ligne donnée à qemu (qemu-lapin.sh),
# jamais sur la carte : une carte gravée pour un vrai lapin n'en porte pas.
verifie "cmdline.txt : pas de NABD_SIMULATED" \
  bash -c "! grep -q NABD_SIMULATED '$(sur_l_image /boot/firmware/cmdline.txt)'"
# Le journal sur la carte (pas de DietPi-RAMlog) : logrotate et son timer le bornent.
verifie "logrotate installé" test -x "$RACINE/usr/sbin/logrotate"
verifie "logrotate.timer activé" active logrotate.timer
# Le journal sur la carte dès le premier démarrage (pas de DietPi-RAMlog), nginx et PostgreSQL
# laissés en marche pendant les installations de DietPi.
# La partition de démarrage montée avant local-fs.target, pas à la demande (finir-image.sh).
verifie "fstab : /boot/firmware lisible par root seul, sans x-systemd.automount" bash -c \
  "awk '\$1 !~ /^#/ && \$2 == \"/boot/firmware\" && \$4 ~ /fmask=0077/ && \$4 !~ /x-systemd\\.automount/ { n++ } END { exit n != 1 }' '$(sur_l_image /etc/fstab)'"
verifie "/var/log pas en tmpfs (fstab)" bash -c \
  "! grep -q '^[^#]*[[:blank:]]/var/log[[:blank:]]' '$(sur_l_image /etc/fstab)'"
verifie "dietpi-ramlog désactivé" inactive dietpi-ramlog.service
for service in nginx postgresql; do
  verifie "$service exclu des arrêts de dietpi-services" grep -qx -- "- $service" \
    "$(sur_l_image /boot/dietpi/.dietpi-services_include_exclude)"
done
verifie "systemd-analyze verify des unités de nabz" \
  systemd-analyze verify --root="$RACINE" --man=no --recursive-errors=no "${unites[@]}"
# Les programmes ARMv6 s'exécutent (émulés).
verifie "nabzctl --version" dans_chroot /opt/nabz/bin/nabzctl --version
verifie "nabd-rs --version" dans_chroot /opt/nabz/bin/nabd-rs --version
verifie "/opt/nabz/VERSION = $VERSION" \
  test "$(cat "$(sur_l_image /opt/nabz/VERSION)")" = "$VERSION"
verifie "DietPi pas encore démarré (.install_stage = -1)" \
  grep -qx -- -1 "$(sur_l_image /boot/dietpi/.install_stage)"
# Le confinement : le contrôle positif d'abord (sans lui, un chroot qui ne lance rien ferait
# passer tous les refus), puis les contrôles.
verifie "chroot : /proc/1/root est la racine de l'image" \
  dans_chroot test -f /proc/1/root/boot/dietpi/.install_stage
controles_du_confinement
[ $echecs -eq 0 ] || { echo "$echecs vérification(s) en échec" >&2; exit 1; }

etape "Démontage et réduction"
# La place libre remplie de zéros, que xz compresse à rien, au lieu des restes des paquets
# téléchargés et effacés (fstrim ne passe pas : les périphériques loop à décalage refusent
# discard). Dans le chroot, comme toute écriture dans l'image ; dd s'arrête sur « plus de
# place » : c'est voulu.
# shellcheck disable=SC2016 # développé dans le chroot
dans_chroot /bin/sh -euc '
  for vide in /boot/firmware/nabz-zeros /nabz-zeros; do
    [ ! -e "$vide" ] && [ ! -L "$vide" ] || { echo "$vide existe déjà" >&2; exit 1; }
    dd if=/dev/zero of="$vide" bs=4M status=none conv=excl 2>/dev/null || true
    sync
    rm -f "$vide"
  done'
for ((i = ${#montages[@]} - 1; i >= 0; i--)); do umount "${montages[i]}"; done
montages=()
notre_boucle "$racine"
e2fsck -fy "$racine" >/dev/null || [ $? -le 1 ]
# Au plus juste selon resize2fs (-M), puis la marge, sans dépasser la taille d'avant. Après
# l'agrandissement, son estimation du minimum reste proche de la taille d'avant : la réduction
# gagne peu (la place libre, remplie de zéros, ne pèse presque rien une fois compressée).
blocs_racine() { dumpe2fs -h "$racine" 2>/dev/null | awk -F: '/^Block count/ { print $2 + 0 }'; }
taille_bloc=$(dumpe2fs -h "$racine" 2>/dev/null | awk -F: '/^Block size/ { print $2 + 0 }')
avant=$(blocs_racine)
resize2fs -M "$racine" >/dev/null 2>&1
blocs=$(($(blocs_racine) + MARGE_MIO * 1024 * 1024 / taille_bloc))
[ "$blocs" -le "$avant" ] || blocs=$avant
resize2fs "$racine" "$blocs" >/dev/null 2>&1
echo "système de fichiers racine : $((avant * taille_bloc / 1048576)) Mio," \
  "réduit à $((blocs * taille_bloc / 1048576)) Mio"
e2fsck -fy "$racine" >/dev/null || [ $? -le 1 ]
for boucle in $(boucles_attachees "$IMG"); do liberer "/dev/$boucle" || exit 1; done
read -r debut _ <<< "$(partition 2)"
secteurs=$((blocs * taille_bloc / 512))
echo ", $secteurs" | sfdisk -q --no-reread --no-tell-kernel -N 2 "$IMG"
truncate -s $(((debut + secteurs) * 512)) "$IMG"
# La table relue après coup : DOS, la racine finit au bout du fichier, et son système de
# fichiers a la taille de la partition.
read -r debut taille <<< "$(partition 2)"
[ "$(sfdisk -d "$IMG" | sed -n 's/^label: //p')" = dos ] &&
  [ $(((debut + taille) * 512)) -eq "$(stat -c %s "$IMG")" ] &&
  [ $((taille * 512)) -eq $((blocs * taille_bloc)) ] ||
  { echo "table des partitions incohérente après réduction" >&2; exit 1; }
echo "image : $(($(stat -c %s "$IMG") / 1024 / 1024)) Mio"

etape "Compression"
xz -T0 -6 -c "$IMG" > "/sortie/$RENDU.img.xz$NOUVEAU"
rm -f "$IMG"
# La somme porte le nom final ; les deux fichiers rendus au propriétaire, puis renommés.
somme=$(sha256sum < "/sortie/$RENDU.img.xz$NOUVEAU" | cut -d' ' -f1)
echo "$somme  $RENDU.img.xz" > "/sortie/$RENDU.img.xz.sha256$NOUVEAU"
chown "$HOTE" "/sortie/$RENDU.img.xz$NOUVEAU" "/sortie/$RENDU.img.xz.sha256$NOUVEAU"
mv -f "/sortie/$RENDU.img.xz$NOUVEAU" "/sortie/$RENDU.img.xz"
mv -f "/sortie/$RENDU.img.xz.sha256$NOUVEAU" "/sortie/$RENDU.img.xz.sha256"
image_ecrite=1
ls -l "/sortie/$RENDU.img.xz"
cat "/sortie/$RENDU.img.xz.sha256"
