#!/bin/sh
# Test des binaires ARMv6 sous qemu-arm -cpu arm1176, le processeur du Pi Zero W (ARMv6, VFPv2,
# sans NEON) : une instruction ARMv7, NEON ou VFPv3 y arrête le programme (SIGILL). Les objets
# assembleur de ring portent l'attribut ARMv7 mais choisissent leur code à l'exécution : ce
# test vérifie qu'ils restent dans ARMv6.
#
#   nabz-rs/test-armv6.sh [dossier des binaires]   (défaut : target/arm-unknown-linux-musleabihf/release)
#
# Ce qui est exercé : le démarrage de nabd-rs, nabz, nabweb-rs, nabzctl, nabz-bt et nabz-piper ;
# dans nabweb-rs, l'empreinte Argon2 d'un mot de passe, le serveur, la connexion (HMAC-SHA256),
# et une poignée de main TLS (ring : X25519 ou P-256, SHA-2, AES-GCM ou ChaCha20) contre un
# serveur openssl local au certificat auto-signé : refusé, mais après le chiffrement. Aucun
# accès à Internet.
# Et nabz-sudoku : le tirage de grilles difficiles (solveur), dont il affiche le temps moyen. Et
# le service d'exemple nabz-clignote, publié par exemples/publier-appli.sh et vérifié par
# « nabweb-rs verify-appli » (ARMv6 accepté, un programme x86 refusé).
#
# Sans qemu-arm, le script l'installe s'il est root avec apt-get (CI), sinon se relance dans
# l'image de build.sh par Docker.
set -eu
cd "$(dirname "$0")"
# shellcheck source=SCRIPTDIR/epingles.sh
. ./epingles.sh
DIR=${1:-target/arm-unknown-linux-musleabihf/release}

if ! command -v qemu-arm >/dev/null 2>&1; then
  if [ "$(id -u)" = 0 ] && command -v apt-get >/dev/null 2>&1; then
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -qq && apt-get install -y -qq --no-install-recommends qemu-user curl openssl >/dev/null
  else
    exec docker run --rm -v "$PWD":/src -w /src "$IMAGE_RUST" ./test-armv6.sh "$DIR"
  fi
fi

Q="qemu-arm -cpu arm1176"
travail=$(mktemp -d)
serveurs=""
nettoyer() {
  for pid in $serveurs; do kill "$pid" 2>/dev/null || true; done
  rm -rf "$travail"
}
trap nettoyer EXIT
echec() { echo "ÉCHEC : $*" >&2; exit 1; }

for binaire in nabd-rs nabz nabweb-rs nabzctl; do
  $Q "$DIR/$binaire" --help >/dev/null || echec "$binaire --help (code $?)"
  echo "ok   $binaire démarre"
done

# nabz-piper : démarre (dire un texte demande une voix, 60 Mo, absente de ce test).
$Q "$DIR/nabz-piper" --version | grep -q '^nabz-piper ' || echec "nabz-piper --version"
echo "ok   nabz-piper démarre"

# nabz-bt : démarre ; sans la socket de systemd, il refuse proprement (pas de panique ni de
# SIGILL), sans toucher au Bluetooth.
$Q "$DIR/nabz-bt" --version | grep -q '^nabz-bt ' || echec "nabz-bt --version"
if $Q "$DIR/nabz-bt" > "$travail/nabz-bt" 2>&1; then echec "nabz-bt sans socket de systemd : accepté"; fi
grep -q "nabz-bt.socket" "$travail/nabz-bt" || echec "nabz-bt sans socket : $(cat "$travail/nabz-bt")"
echo "ok   nabz-bt démarre, et refuse sans la socket de systemd"

# Sudoku : dix grilles difficiles, à solution unique, et le temps qu'elles prennent ici.
$Q "$DIR/nabz-sudoku" generate --level hard --count 10 > "$travail/sudoku" || echec "nabz-sudoku generate"
[ "$(grep -c ' clues ' "$travail/sudoku")" = 10 ] || echec "nabz-sudoku : $(cat "$travail/sudoku")"
echo "ok   nabz-sudoku : $(tail -n 1 "$travail/sudoku") (qemu)"

# Le service d'exemple, et sa publication signée (publier-appli.sh), vérifiée comme le lapin la
# vérifie avant de l'installer (signature Ed25519, archive, programme ARMv6 : en-tête ELF et
# attributs) ; le même service avec un programme x86 est refusé.
$Q "$DIR/nabz-clignote" --version >/dev/null || echec "nabz-clignote --version"
echo "ok   nabz-clignote démarre"
openssl genpkey -algorithm ed25519 -out "$travail/cle-appli.pem" 2>/dev/null
for programme in "$DIR/nabz-clignote" /bin/true; do
  rm -rf "$travail/appli" "$travail/publication"
  mkdir -p "$travail/appli/clignote"
  cp exemples/clignote/manifeste.json "$travail/appli/clignote/"
  cp "$programme" "$travail/appli/clignote/nabz-clignote"
  NABZ_CLE_APPLI="$travail/cle-appli.pem" exemples/publier-appli.sh "$travail/appli/clignote" "$travail/publication" \
    >/dev/null || echec "publier-appli.sh"
  if $Q "$DIR/nabweb-rs" verify-appli "$travail/publication" >"$travail/verification" 2>&1; then
    [ "$programme" != /bin/true ] || echec "programme x86 accepté par verify-appli"
    grep -qx "type: service" "$travail/verification" || echec "verify-appli : $(cat "$travail/verification")"
  else
    [ "$programme" = /bin/true ] || echec "verify-appli : $(tail -3 "$travail/verification")"
    grep -q "program: not" "$travail/verification" || echec "x86 : $(tail -3 "$travail/verification")"
  fi
done
echo "ok   publication de nabz-clignote signée, vérifiée (ARMv6 accepté, x86 refusé)"
# Une page, ou un service avec une page : refusés par publier-appli.sh (le lapin les refuserait).
for manifeste in "$(sed '/"type"/d' exemples/clignote/manifeste.json)" \
  "$(sed 's/"type": "service",/"type": "service", "web": true,/' exemples/clignote/manifeste.json)"; do
  rm -rf "$travail/appli" "$travail/publication"
  mkdir -p "$travail/appli/clignote"
  printf '%s\n' "$manifeste" > "$travail/appli/clignote/manifeste.json"
  cp "$DIR/nabz-clignote" "$travail/appli/clignote/"
  if NABZ_CLE_APPLI="$travail/cle-appli.pem" exemples/publier-appli.sh "$travail/appli/clignote" \
    "$travail/publication" >/dev/null 2>&1; then
    echec "publier-appli.sh : page acceptée"
  fi
done
echo "ok   publier-appli.sh refuse une page"

echo "cle-du-test-armv6" > "$travail/cle"
echo "mot-de-passe-armv6" | $Q "$DIR/nabweb-rs" password --file "$travail/mdp" >/dev/null 2>&1 \
  || echec "nabweb-rs password (Argon2)"
echo "ok   empreinte Argon2"

# Serveur TLS local : certificat auto-signé, que nabweb-rs refusera après la poignée de main.
openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -days 1 -subj /CN=localhost \
  -keyout "$travail/tls.key" -out "$travail/tls.crt" 2>/dev/null
openssl s_server -accept 18443 -cert "$travail/tls.crt" -key "$travail/tls.key" -www \
  >"$travail/tls.log" 2>&1 &
serveurs="$serveurs $!"

NABWEB_SECRET_KEY_FILE="$travail/cle" NABWEB_PASSWORD_FILE="$travail/mdp" \
  NABWEB_DATABASE="host=/nonexistent" NABWEB_METEOFRANCE_URL=https://127.0.0.1:18443 \
  $Q "$DIR/nabweb-rs" serve --listen 127.0.0.1:18099 >"$travail/journal" 2>&1 &
nabweb=$!
serveurs="$serveurs $nabweb"
url=http://127.0.0.1:18099
for _ in $(seq 120); do
  curl -s -o /dev/null "$url/login" && break
  kill -0 $nabweb 2>/dev/null || echec "nabweb-rs s'est arrêté : $(tail -3 "$travail/journal")"
  sleep 1
done
code=$(curl -s -o /dev/null -w '%{http_code}' -c "$travail/cookies" -H "Origin: $url" \
  -d password=mot-de-passe-armv6 "$url/login")
[ "$code" = 303 ] || echec "connexion : HTTP $code"
echo "ok   connexion (Argon2, HMAC)"
code=$(curl -s -o /dev/null -w '%{http_code}' -b "$travail/cookies" "$url/nabweatherd/settings?q=lyon")
# 502 : certificat refusé, comme prévu ; le processus doit être toujours là.
[ "$code" = 502 ] || echec "poignée de main TLS : HTTP $code"
kill -0 $nabweb 2>/dev/null || echec "nabweb-rs arrêté pendant la poignée de main TLS"
grep -q "Illegal instruction" "$travail/journal" && echec "instruction illégale"
# Le certificat a été refusé par nabweb-rs : la poignée de main est allée jusque-là.
grep -qi "alert" "$travail/tls.log" || echec "pas de poignée de main TLS : $(tail -3 "$travail/tls.log")"
echo "ok   poignée de main TLS (ring), certificat refusé comme prévu"
echo "Binaires ARMv6 : aucune instruction hors ARMv6 rencontrée."
