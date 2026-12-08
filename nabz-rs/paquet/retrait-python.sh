#!/bin/sh
# Retire Python et Django d'un lapin passé à nabz (Rust), quand tout marche sans eux. En root,
# depuis le dossier déballé de l'archive de nabz (il se sert d'installer-paquet.sh, à côté).
# À lancer à la main, une fois, après validation : rien ne le lance automatiquement.
# Commandes : voir usage() ci-dessous.
#
# Supprime :
#  - les unités Python : les 14 démons remplacés par nabz (masqués), nabd (remplacé par
#    nabd-rs), nabweb-boot (remplacé par nabz-upgrade-reprise), l'interface Django
#    (nabweb.service de /lib), nabboot et la mise à jour de pynab de /lib (remplacés par ceux
#    de /etc), et le script d'arrêt nabboot.py ;
#  - /opt/pynab en entier : après la 0.1.3, les données (sons, chorégraphies, tags retenus,
#    épisodes, NabBlockly) ont déménagé dans /opt/nabz/donnees (installer-paquet.sh) ; il n'y
#    reste que le code Python de pynab, ses venv (venv, venv.avant-main) et ses scripts.
# Garde :
#  - comitup-callback.sh, seul dans /opt/pynab, tant que comitup est installé ou que
#    /etc/nabz-wifi.conf l'appelle (external_callback ; sinon nabz-wifi n'en a pas besoin, il
#    fait déjà ce que le script faisait) : /etc/comitup.conf l'appelle à ce chemin ;
#  - tout ce dont nabz-wifi se sert : /var/lib/comitup (identifiant du lapin, repris par
#    nabz-wifi), NetworkManager ;
#  - l'unité de NabBlockly (/lib/systemd/system/nabblockly.service, surchargée par nabz) ;
#  - la base PostgreSQL (tables django_* et auth_* comprises), /etc/pynab (clé, mot de passe).
# Refuse si nabz n'est pas installé et actif (nabd-rs, nabz, interface et reprise de /etc),
# si la base n'a pas été adoptée par nabweb-rs migrate (version 1 dans nabz_migrations), si
# le site nginx ne sert pas les statiques de /opt/nabz/share/nabweb, si une mise à jour tourne
# (même verrou que nabz-upgrade, tenu jusqu'à la fin), s'il reste une donnée vivante dans
# /opt/pynab (installer-paquet.sh --donnees-pynab : la même règle que le déménagement ; un
# dossier pas encore déménagé, ou un lien à la place d'un dossier de données, jamais
# déménagé, à ranger à la main), ou si un lien de /opt/nabz/donnees (hors des dossiers que
# nabz et nabweb écrivent) vise encore /opt/pynab.
# Les données vivantes sont vérifiées une seconde fois juste avant de supprimer. Les fichiers
# de /etc qui citent encore /opt/pynab sont signalés (sans refus).
#
# Retour arrière : aucun par ce script ; réinstaller pynab (branche python) au besoin.
# À blanc (test-paquet.sh) : RACINE (préfixe des chemins, saute la garde « en root »),
# SYSTEMCTL, PSQL.
set -eu
# Lancé à la main dans une session SSH de Dropbear, PATH n'a pas /usr/sbin (nginx, visudo…) :
# ajoutés en fin, pour que les commandes d'essai placées en tête du PATH gardent la main.
PATH=$PATH:/usr/local/sbin:/usr/sbin:/sbin
export PATH
RACINE=${RACINE:-}
SYSTEMCTL=${SYSTEMCTL:-systemctl}
PSQL=${PSQL:-psql}
export RACINE
ICI=$(cd "$(dirname "$0")" && pwd)
# Le dossier des données, et celui de pynab. Mêmes valeurs dans installer-paquet.sh et
# nabz-upgrade.
DONNEES=/opt/nabz/donnees
DONNEES_PYNAB=/opt/pynab
# Le verrou de nabz-upgrade.
VERROU=$RACINE/run/nabz-upgrade.lock
# Les unités de pynab remplacées (démons, nabd, nabweb-boot), sans suffixe.
REMPLACEES="nabtelegramd nabmessagesd nabbirthdayd nabclockd nabweatherd nabairqualityd nabtaichid
nabsurprised nabradio nabwebhook nabiftttd nab8balld nabbookd nabmastodond nabd nabweb-boot"
# Unités de pynab dans /lib qui ont une remplaçante du même nom dans /etc (nabz).
DOUBLONS="nabweb.service nabweb.socket nabboot.service nabweb-upgrade.service"

usage() {
  cat >&2 <<'FIN'
usage : retrait-python.sh          dit ce qui sera supprimé, puis demande confirmation
        retrait-python.sh --oui    sans demander
FIN
}

confirme=0
case ${1:-} in
  --oui) confirme=1 ;;
  '') ;;
  *) usage; exit 2 ;;
esac
if [ -z "$RACINE" ] && [ "$(id -u)" -ne 0 ]; then
  echo "à lancer en root" >&2
  exit 1
fi
[ -x "$ICI/installer-paquet.sh" ] || {
  echo "installer-paquet.sh absent de $ICI : lancer retrait-python.sh depuis le dossier déballé" \
    "de l'archive de nabz (rien n'est supprimé)" >&2
  exit 1
}
# Pas de mise à jour pendant le retrait, ni de retrait pendant une mise à jour.
mkdir -p "$(dirname "$VERROU")"
# À root seul (0600), comme le font nabz-upgrade et nabzctl.
(umask 077 && : >> "$VERROU")
chmod 600 "$VERROU"
exec 9> "$VERROU"
flock -n 9 || {
  echo "une mise à jour de nabz est en cours : rien n'est supprimé (relancer après)" >&2
  exit 1
}

# Garde-fous : la relève en Rust est en place.
for service in nabd-rs.service nabz.service; do
  $SYSTEMCTL is-active --quiet "$service" || {
    echo "$service n'est pas actif : Python reste (rien n'est supprimé)" >&2
    exit 1
  }
done
for requis in /etc/systemd/system/nabweb.service /etc/systemd/system/nabboot.service \
  /etc/systemd/system/nabz-upgrade-reprise.service /opt/nabz/bin/nabweb-rs; do
  [ -e "$RACINE$requis" ] || {
    echo "$requis absent : nabz n'est pas entièrement installé (rien n'est supprimé)" >&2
    exit 1
  }
done
adoptee=$($PSQL -X -U pynab -d pynab -t -A -c "SELECT 1 FROM nabz_migrations WHERE version = 1" 2>/dev/null || true)
[ "$adoptee" = 1 ] || {
  echo "la base n'est pas adoptée par nabweb-rs (lancer /opt/nabz/bin/nabweb-rs migrate) : rien n'est supprimé" >&2
  exit 1
}
grep -q -E '^[^#]*/opt/nabz/share/nabweb' "$RACINE"/etc/nginx/sites-enabled/* 2>/dev/null || {
  echo "le site nginx ne sert pas /opt/nabz/share/nabweb/static : rien n'est supprimé" >&2
  exit 1
}
# Plus aucune donnée vivante sous /opt/pynab (voir l'en-tête). Refuse (code 1) sinon.
verifier_donnees() {
  [ -d "$RACINE$DONNEES" ] || {
    echo "$DONNEES absent : les données n'ont pas déménagé (mettre nabz à jour d'abord) ; rien" \
      "n'est supprimé" >&2
    return 1
  }
  # Appelée dans un « || » : set -e n'y agit pas, chaque échec est traité ici.
  vivantes=$("$ICI/installer-paquet.sh" --donnees-pynab) || {
    echo "installer-paquet.sh --donnees-pynab a échoué : rien n'est supprimé" >&2
    return 1
  }
  dossiers=$(echo "$vivantes" | sed -n "s|^dossier |$DONNEES_PYNAB/|p" | tr '\n' ' ')
  liens=$(echo "$vivantes" | sed -n "s|^lien |$DONNEES_PYNAB/|p" | tr '\n' ' ')
  [ -z "$dossiers" ] || {
    echo "données encore dans $DONNEES_PYNAB : $dossiers; le déménagement vers $DONNEES n'est pas" \
      "fait (mettre nabz à jour, ou les ranger à la main) : rien n'est supprimé" >&2
    return 1
  }
  [ -z "$liens" ] || {
    echo "lien jamais déménagé, à ranger à la main : $liens; rien n'est supprimé" >&2
    return 1
  }
  # Seulement hors des dossiers de nabz et nabweb (installer-paquet.sh ne les parcourt pas) :
  # un de ces services ne peut pas bloquer le retrait.
  renvois=$(echo "$vivantes" | sed -n "s|^renvoi |$DONNEES/|p" | tr '\n' ' ')
  [ -z "$renvois" ] || {
    echo "liens de $DONNEES qui visent encore $DONNEES_PYNAB : $renvois; rien n'est supprimé" >&2
    return 1
  }
}
verifier_donnees || exit 1
# Les listes, un chemin par ligne.
listes=$(mktemp -d)
trap 'rm -rf "$listes"' EXIT
unites_python=$listes/unites
doublons_lib=$listes/doublons
chemins=$listes/chemins
: > "$unites_python"
: > "$doublons_lib"
: > "$chemins"

# Unités Python (avec leur masque éventuel, un lien vers /dev/null dans /etc).
for remplacee in $REMPLACEES; do
  for suffixe in service socket; do
    for dossier in /lib/systemd/system /etc/systemd/system; do
      unite=$RACINE$dossier/$remplacee.$suffixe
      if [ -e "$unite" ] || [ -L "$unite" ]; then echo "$unite" >> "$unites_python"; fi
    done
  done
done
# Les copies de /lib ne sont pas arrêtées (c'est le même nom que celle de nabz, qui tourne),
# seulement retirées, puis réactivées si elles l'étaient (les liens d'activation peuvent viser
# la copie de /lib).
for unite in $DOUBLONS; do
  if [ -e "$RACINE/lib/systemd/system/$unite" ] && [ -e "$RACINE/etc/systemd/system/$unite" ]; then
    echo "$unite" >> "$doublons_lib"
  fi
done

a_supprimer() { if [ -e "$1" ] || [ -L "$1" ]; then echo "$1" >> "$chemins"; fi; }
a_supprimer "$RACINE/lib/systemd/system-shutdown/nabboot.py"
# comitup-callback.sh sert-il encore ? (comitup installé, ou appelé par nabz-wifi.)
comitup=0
if [ -e "$RACINE/usr/share/comitup" ] || [ -e "$RACINE/etc/comitup.conf" ]; then comitup=1; fi
if grep -q -E '^[[:space:]]*external_callback[[:space:]]*:.*comitup-callback\.sh' \
  "$RACINE/etc/nabz-wifi.conf" 2>/dev/null; then
  comitup=1
fi
# /opt/pynab en entier, ou tout son contenu sauf comitup-callback.sh s'il sert encore.
if [ $comitup -eq 0 ] || [ ! -e "$RACINE$DONNEES_PYNAB/comitup-callback.sh" ]; then
  a_supprimer "$RACINE$DONNEES_PYNAB"
elif [ -d "$RACINE$DONNEES_PYNAB" ] && [ ! -L "$RACINE$DONNEES_PYNAB" ]; then
  for entree in "$RACINE$DONNEES_PYNAB"/* "$RACINE$DONNEES_PYNAB"/.[!.]*; do
    [ "${entree##*/}" = comitup-callback.sh ] || a_supprimer "$entree"
  done
fi

if [ ! -s "$unites_python" ] && [ ! -s "$doublons_lib" ] && [ ! -s "$chemins" ]; then
  echo "Rien à supprimer : Python est déjà retiré."
  exit 0
fi
echo "Unités systemd à supprimer (elles seront arrêtées, désactivées, démasquées) :"
sed 's/^/  /' "$unites_python"
echo "Copies de pynab dans /lib à supprimer, remplacées par celles de /etc (qui restent) :"
sed "s|^|  $RACINE/lib/systemd/system/|" "$doublons_lib"
echo "Fichiers et dossiers à supprimer :"
while IFS= read -r chemin; do
  echo "  $chemin ($(du -sh "$chemin" 2>/dev/null | cut -f1))"
done < "$chemins"
gardes="les données ($DONNEES)"
if [ $comitup -eq 1 ] && [ -e "$RACINE$DONNEES_PYNAB/comitup-callback.sh" ]; then
  gardes="$gardes, $DONNEES_PYNAB/comitup-callback.sh (comitup installé, ou appelé par"
  gardes="$gardes /etc/nabz-wifi.conf)"
fi
echo "Seront gardés : $gardes, la base, /etc/pynab."
cites=$(grep -rlsI -E "^[^#]*$DONNEES_PYNAB" "$RACINE/etc" | tr '\n' ' ' || true)
if [ -n "$cites" ]; then
  echo "À vérifier : ces fichiers de /etc citent encore $DONNEES_PYNAB : $cites"
fi
if [ $confirme -eq 0 ]; then
  printf "Supprimer ? Taper « oui » pour confirmer : "
  reponse=""
  read -r reponse || true
  [ "$reponse" = oui ] || {
    echo "Abandon : rien n'est supprimé."
    exit 1
  }
fi

while IFS= read -r unite; do
  nom=${unite##*/}
  $SYSTEMCTL disable --now "$nom" < /dev/null 2>/dev/null || true
  $SYSTEMCTL unmask "$nom" < /dev/null 2>/dev/null || true
  rm -f "$unite"
done < "$unites_python"
reactiver=$listes/reactiver
: > "$reactiver"
while IFS= read -r nom; do
  if $SYSTEMCTL is-enabled --quiet "$nom" < /dev/null 2>/dev/null; then echo "$nom" >> "$reactiver"; fi
  rm -f "$RACINE/lib/systemd/system/$nom"
done < "$doublons_lib"
$SYSTEMCTL daemon-reload
while IFS= read -r nom; do $SYSTEMCTL reenable "$nom" < /dev/null; done < "$reactiver"
# Une dernière fois, juste avant de supprimer.
verifier_donnees || exit 1
while IFS= read -r chemin; do rm -rf "$chemin"; done < "$chemins"
echo "Python et Django retirés. Place libre : $(df -h "$RACINE/opt" | tail -n 1 | awk '{print $4}')"
