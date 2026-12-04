#!/bin/sh
# Retire Python et Django d'un lapin passé à nabz (Rust), quand tout marche sans eux. En root.
# À lancer à la main, une fois, après validation : rien ne le lance automatiquement.
# Commandes : voir usage() ci-dessous.
#
# Supprime :
#  - les unités Python : les 14 démons remplacés par nabz (masqués), nabd (remplacé par
#    nabd-rs), nabweb-boot (remplacé par nabz-upgrade-reprise), l'interface Django
#    (nabweb.service de /lib), nabboot et la mise à jour de pynab de /lib (remplacés par ceux
#    de /etc), et le script d'arrêt nabboot.py ;
#  - /opt/pynab/venv et /opt/pynab/venv.avant-main ;
#  - le code Python de /opt/pynab : tout, sauf les données.
# Garde :
#  - les sons et chorégraphies (/opt/pynab/<app>/sounds et choreographies), lus par nabd-rs,
#    nabz et nabweb-rs ;
#  - NabBlockly (/opt/pynab/nabblockly) ;
#  - comitup-callback.sh tant que comitup est installé, ou que /etc/nabz-wifi.conf l'appelle
#    (external_callback ; nabz-wifi fait déjà ce qu'il faisait, il n'en a pas besoin sinon) ;
#  - tout ce dont nabz-wifi se sert : rien sous /opt/pynab hors des chorégraphies du nez
#    (nabd/choreographies, jouées par nabd-rs), ni /var/lib/comitup (identifiant du lapin,
#    repris par nabz-wifi), ni NetworkManager ;
#  - la base PostgreSQL (tables django_* et auth_* comprises), /etc/pynab (clé, mot de passe).
# Refuse si nabz n'est pas installé et actif (nabd-rs, nabz, interface et reprise de /etc),
# si la base n'a pas été adoptée par nabweb-rs migrate (version 1 dans nabz_migrations), ou
# si le site nginx ne sert pas les statiques de /opt/nabz/share/nabweb.
#
# Retour arrière : aucun par ce script ; réinstaller pynab (branche python) au besoin.
# À blanc (test-paquet.sh) : RACINE (préfixe des chemins, saute la garde « en root »),
# SYSTEMCTL, PSQL.
set -eu
RACINE=${RACINE:-}
SYSTEMCTL=${SYSTEMCTL:-systemctl}
PSQL=${PSQL:-psql}
PYNAB=$RACINE/opt/pynab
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
a_supprimer "$PYNAB/venv"
a_supprimer "$PYNAB/venv.avant-main"
# comitup-callback.sh sert-il encore ? (comitup installé, ou appelé par nabz-wifi.)
comitup=0
if [ -e "$RACINE/usr/share/comitup" ] || [ -e "$RACINE/etc/comitup.conf" ]; then comitup=1; fi
if grep -q -E '^[[:space:]]*external_callback[[:space:]]*:.*comitup-callback\.sh' \
  "$RACINE/etc/nabz-wifi.conf" 2>/dev/null; then
  comitup=1
fi
if [ -d "$PYNAB" ]; then
  for entree in "$PYNAB"/* "$PYNAB"/.[!.]*; do
    [ -e "$entree" ] || [ -L "$entree" ] || continue
    case ${entree##*/} in
      nabblockly | venv | venv.avant-main) ;;
      comitup-callback.sh) [ $comitup -eq 1 ] || a_supprimer "$entree" ;;
      nab*)
        # Une application avec des données : elles restent, le reste part. Sans données
        # (nabweb, nabcommon…), elle part entière.
        if [ ! -L "$entree" ] && { [ -d "$entree/sounds" ] || [ -d "$entree/choreographies" ]; }; then
          for contenu in "$entree"/* "$entree"/.[!.]*; do
            [ -e "$contenu" ] || [ -L "$contenu" ] || continue
            case ${contenu##*/} in
              sounds | choreographies) ;;
              *) a_supprimer "$contenu" ;;
            esac
          done
        else
          a_supprimer "$entree"
        fi
        ;;
      *) a_supprimer "$entree" ;;
    esac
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
gardes="$PYNAB/*/sounds, $PYNAB/*/choreographies, $PYNAB/nabblockly"
if [ $comitup -eq 1 ]; then gardes="$gardes, $PYNAB/comitup-callback.sh"; fi
echo "Seront gardés : $gardes, la base, /etc/pynab."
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
while IFS= read -r chemin; do rm -rf "$chemin"; done < "$chemins"
echo "Python et Django retirés. Place libre : $(df -h "$RACINE/opt" | tail -n 1 | awk '{print $4}')"
