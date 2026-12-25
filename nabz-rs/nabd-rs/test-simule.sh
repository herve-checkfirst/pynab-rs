#!/bin/sh
# Le protocole de nabd-rs de bout en bout (tests/protocole.py), dans un conteneur : nabd-rs
# compilé pour la machine, lancé deux fois, sans matériel puis en simulé (NABD_SIMULATED=1),
# avec les sons et chorégraphies de nabd (donnees/nabd) dans /opt/nabz/donnees comme sur le
# lapin, et un tag retenu (nabtags/etat/tags.json). En simulé : un tag posé, un clic qui annule
# une commande, une chorégraphie qui tourne les oreilles, un son joué à son rythme. Ni
# PostgreSQL ni nabz : nabd-rs le dit dans son journal, et répond quand même. L'étape simule
# de batterie.sh.
#
#   nabz-rs/nabd-rs/test-simule.sh
#
# Compilé et lancé pour l'architecture du moteur Docker, même si DOCKER_DEFAULT_PLATFORM en
# demande une autre (linux/amd64 sur un Mac Apple Silicon) : sous Rosetta, le décodeur des sons
# (nabd-rs decode) s'arrête par moments (« rosetta error: mmap_anonymous_rw mmap failed »), et
# l'essai du son échouerait sans raison. Binaires dans target/x86_64-unknown-linux-gnu/debug ou
# target/aarch64-unknown-linux-gnu/debug.
#
# --dedans (la partie qui tourne dans le conteneur, où elle remplace /opt/nabz/donnees) est
# refusé hors de son conteneur : le docker run ci-dessous pose NABZ_ESSAI_CONTENEUR=1.
set -eu
# Le tag retenu, et son application.
RETENU=d0:02:1b:0a:0b:0c:0d:0e
APPLI=nabtaichid
if [ "${1:-}" = --dedans ] && [ "${NABZ_ESSAI_CONTENEUR:-}" != 1 ]; then
  echo "--dedans : seulement dans le conteneur de l'essai (il remplace /opt/nabz/donnees)" >&2
  exit 2
fi
if [ "${1:-}" != --dedans ]; then
  ici=$(cd "$(dirname "$0")" && pwd)
  # shellcheck source=SCRIPTDIR/../epingles.sh
  . "$ici/../epingles.sh"
  arch=$(docker version -f '{{.Server.Arch}}')
  case $arch in
    amd64) cible=x86_64-unknown-linux-gnu ;;
    arm64) cible=aarch64-unknown-linux-gnu ;;
    *) echo "moteur Docker $arch : seuls amd64 et arm64 sont pris en charge" >&2; exit 2 ;;
  esac
  DOCKER_DEFAULT_PLATFORM=linux/$arch
  export DOCKER_DEFAULT_PLATFORM
  "$ici/../build.sh" build --locked -p nabd-rs --target "$cible"
  # En root dans le conteneur, comme nabd sur le lapin ; le dépôt n'y est qu'en lecture.
  exec docker run --rm -v "$ici/../..:/src:ro" -e NABZ_ESSAI_CONTENEUR=1 "$IMAGE_RUST" \
    sh /src/nabz-rs/nabd-rs/test-simule.sh --dedans "/src/nabz-rs/target/$cible/debug/nabd-rs"
fi

# ---- Dans le conteneur.
nabd=$2
mkdir -p /opt/nabz/donnees/nabtags/etat /var/lib/nabz
cp -r /src/donnees/nabd /opt/nabz/donnees/
printf '{"tags": {"%s": {"app": "%s", "picture": 8}}}\n' "$RETENU" "$APPLI" \
  > /opt/nabz/donnees/nabtags/etat/tags.json

# essai OPTIONS : lance nabd-rs run, attend son port, joue protocole.py avec ses OPTIONS, puis
# l'arrête ; son journal suit en cas d'échec.
essai() {
  options=$1
  "$nabd" run --pidfile /tmp/nabd.pid > /tmp/nabd.log 2>&1 &
  pid=$!
  n=0
  until python3 -c 'import socket; socket.create_connection(("127.0.0.1", 10543), 1)' 2>/dev/null; do
    n=$((n + 1))
    if [ "$n" -gt 100 ] || ! kill -0 "$pid" 2>/dev/null; then
      echo "nabd-rs n'écoute pas sur 10543" >&2
      cat /tmp/nabd.log >&2
      return 1
    fi
    sleep 0.2
  done
  # shellcheck disable=SC2086 # les options sont découpées en mots, voulu
  if python3 -u /src/nabz-rs/nabd-rs/tests/protocole.py $options; then code=0; else code=$?; fi
  # nabd-rs a pu s'arrêter de lui-même (son journal suit alors).
  kill "$pid" 2>/dev/null || true
  wait "$pid" || true
  if [ "$code" -ne 0 ]; then
    echo "== journal de nabd-rs" >&2
    cat /tmp/nabd.log >&2
  fi
  return "$code"
}

echo "== sans matériel"
essai ""
# Demandé par la variable, comme sous qemu (systemd.setenv) et dans dev/compose.yaml.
echo "== simulé (NABD_SIMULATED=1)"
NABD_SIMULATED=1
export NABD_SIMULATED
essai "--simulated --remembered $RETENU $APPLI"
