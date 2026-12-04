#!/bin/sh
# Essai à blanc de bascule.sh, dans Docker : état, bascule refusée puis faite, retour, bascule
# seule (activer, fichiers posés par le paquet de nabz), sur une
# arborescence jetable (RACINE), avec un faux systemctl qui note les commandes et une fausse
# vérification ; sans systemd, sans NetworkManager, sans lapin.
#
#   nabz-rs/nabz-wifi/test-bascule.sh
set -eu
cd "$(dirname "$0")"
IMAGE=ghcr.io/rust-cross/rust-musl-cross@sha256:90fc4876d17c21346e55dfd4a344924b72c3bb38380749647461cd9595174789
docker run --rm -i -v "$PWD":/crate:ro "$IMAGE" sh -eu -c '
  dossier=$(mktemp -d) && cd "$dossier"
  cp /crate/bascule.sh /crate/nabz-wifi.service /crate/nabz-wifi.conf .
  printf "#!/bin/sh\necho binaire\n" > nabz-wifi
  sha256sum nabz-wifi nabz-wifi.service nabz-wifi.conf bascule.sh > SHA256SUMS
  export RACINE=$dossier/racine JOURNAL=$dossier/journal ETAT=$dossier/etat
  mkdir -p "$ETAT"
  # Faux systemctl : note ses arguments, garde les unités activées dans $ETAT.
  cat > systemctl <<"FIN"
#!/bin/sh
echo "$*" >> "$JOURNAL"
for unite; do :; done
case $1 in
  enable) touch "$ETAT/$unite" ;;
  disable) rm -f "$ETAT/$unite" ;;
  is-enabled) [ -f "$ETAT/$unite" ] ;;
esac
FIN
  chmod +x systemctl
  export SYSTEMCTL=$dossier/systemctl
  touch "$ETAT/comitup.service"
  verifie() { if eval "$1"; then echo "ok   $2"; else echo "ÉCHEC $2"; exit 1; fi; }

  verifie "./bascule.sh etat | grep -q \"Wi-Fi : comitup\"" "état initial : comitup"
  if ./bascule.sh n-importe-quoi 2>sortie; then echo "ÉCHEC commande inconnue acceptée"; exit 1; fi
  verifie "grep -q \"./bascule.sh retour\" sortie && ! grep -q ATTENTION sortie" "aide : les commandes"

  : > "$JOURNAL"
  if VERIFIER=false ./bascule.sh installer >sortie 2>&1; then echo "ÉCHEC bascule malgré la vérification"; exit 1; fi
  verifie "grep -q \"comitup reste en place\" sortie && [ ! -f \"$RACINE/etc/systemd/system/nabz-wifi.service\" ]" \
    "vérification en échec : pas de bascule"
  verifie "[ ! -s \"$JOURNAL\" ] && [ -f \"$ETAT/comitup.service\" ]" "aucun systemctl : comitup intact"

  # Un fichier changé après les empreintes : refusé.
  rm -f "$RACINE/opt/nabz/bin/nabz-wifi"
  cp nabz-wifi nabz-wifi.vrai && echo "# changé" >> nabz-wifi
  if VERIFIER=true ./bascule.sh installer >sortie 2>&1; then echo "ÉCHEC empreinte fausse acceptée"; exit 1; fi
  verifie "grep -q \"Empreintes fausses\" sortie && [ ! -e \"$RACINE/opt/nabz/bin/nabz-wifi\" ]" \
    "empreinte fausse : rien n est installé"
  mv nabz-wifi.vrai nabz-wifi

  echo "ap_name: Lapin-<nn>" > "$RACINE/etc/nabz-wifi.conf"
  : > "$JOURNAL"
  VERIFIER=true ./bascule.sh installer >sortie 2>&1
  verifie "[ -x \"$RACINE/opt/nabz/bin/nabz-wifi\" ]" "binaire en /opt/nabz/bin"
  verifie "cmp -s nabz-wifi.service \"$RACINE/etc/systemd/system/nabz-wifi.service\"" "unité en /etc/systemd/system"
  verifie "cmp -s bascule.sh \"$RACINE/opt/nabz/share/nabz-wifi/bascule.sh\"" \
    "bascule.sh à demeure en /opt/nabz/share/nabz-wifi"
  verifie "grep -q Lapin \"$RACINE/etc/nabz-wifi.conf\"" "configuration existante gardée"
  verifie "[ \"\$(cat \"$JOURNAL\")\" = \"\$(printf \"daemon-reload\ndisable --now comitup.service\nstop comitup-web.service\nenable nabz-wifi.service\nrestart nabz-wifi.service\")\" ]" \
    "systemctl : daemon-reload, comitup arrêté, puis nabz-wifi activé et (re)démarré"
  verifie "./bascule.sh etat | grep -q \"Wi-Fi : nabz-wifi\"" "état : nabz-wifi"

  : > "$JOURNAL"
  # Le retour par le script à demeure, sans les fichiers de la bascule.
  (cd / && "$RACINE/opt/nabz/share/nabz-wifi/bascule.sh" retour >"$dossier/sortie")
  verifie "[ \"\$(cat \"$JOURNAL\")\" = \"\$(printf \"disable --now nabz-wifi.service\nenable --now comitup.service\")\" ]" \
    "retour (script à demeure) : nabz-wifi arrêté, puis comitup démarré"
  verifie "./bascule.sh etat | grep -q \"Wi-Fi : comitup\"" "état : comitup"
  verifie "[ -x \"$RACINE/opt/nabz/bin/nabz-wifi\" ] && [ -f \"$RACINE/etc/nabz-wifi.conf\" ]" \
    "fichiers gardés pour une autre bascule"

  # activer : la bascule seule, par le script à demeure (fichiers posés par le paquet).
  : > "$JOURNAL"
  if (cd / && VERIFIER=false "$RACINE/opt/nabz/share/nabz-wifi/bascule.sh" activer >"$dossier/sortie" 2>&1); then
    echo "ÉCHEC activer malgré la vérification"; exit 1
  fi
  verifie "grep -q \"comitup reste en place\" sortie && [ ! -s \"$JOURNAL\" ]" \
    "activer, vérification en échec : aucun systemctl"
  (cd / && VERIFIER=true "$RACINE/opt/nabz/share/nabz-wifi/bascule.sh" activer >"$dossier/sortie" 2>&1)
  verifie "[ \"\$(cat \"$JOURNAL\")\" = \"\$(printf \"daemon-reload\ndisable --now comitup.service\nstop comitup-web.service\nenable nabz-wifi.service\nrestart nabz-wifi.service\")\" ]" \
    "activer : comitup arrêté, puis nabz-wifi activé et (re)démarré"
  verifie "./bascule.sh etat | grep -q \"Wi-Fi : nabz-wifi\"" "état après activer : nabz-wifi"
  (cd / && "$RACINE/opt/nabz/share/nabz-wifi/bascule.sh" retour >/dev/null)
  mv "$RACINE/etc/systemd/system/nabz-wifi.service" unite.ecartee
  : > "$JOURNAL"
  if (cd / && VERIFIER=true "$RACINE/opt/nabz/share/nabz-wifi/bascule.sh" activer >"$dossier/sortie" 2>&1); then
    echo "ÉCHEC activer sans unité"; exit 1
  fi
  verifie "grep -q \"nabz-wifi.service absent\" sortie && [ ! -s \"$JOURNAL\" ]" "activer sans unité : refus"
  mv unite.ecartee "$RACINE/etc/systemd/system/nabz-wifi.service"

  # Une deuxième installation (nouvelle version) redémarre le service déjà actif.
  : > "$JOURNAL"
  VERIFIER=true ./bascule.sh installer >sortie 2>&1
  verifie "grep -qx \"restart nabz-wifi.service\" \"$JOURNAL\"" "réinstallation : nabz-wifi redémarré"

  rm "$RACINE/etc/nabz-wifi.conf"
  FORCER=1 VERIFIER=false ./bascule.sh installer >sortie 2>&1
  verifie "grep -q \"bascule forcée\" sortie && cmp -s nabz-wifi.conf \"$RACINE/etc/nabz-wifi.conf\"" \
    "FORCER=1 passe outre ; configuration par défaut installée"
  verifie "[ \"\$(stat -c %a \"$RACINE/etc/nabz-wifi.conf\")\" = 600 ]" "configuration en 600"
'
