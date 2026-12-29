#!/bin/sh
# Test d'intégration de la Garenne (familles de lapins par Nostr), dans Docker : un relais Nostr
# local jetable (nostr-rs-relay, image épinglée par empreinte), puis le test Rust
# garenne_relais_local (src/warren/integration.rs) : cinq lapins dans le même processus, chacun
# avec le vrai cœur du service, sa propre connexion WebSocket au relais et un faux nabd qui
# garde les paquets. Mariage de A et B (un nom de famille), naissance de C par le code de B
# (berceuse), oreilles de A reproduites par B et C, clin d'œil de C, messages NIP-17 puis NIP-04
# (Damus) d'une personne autorisée (lus) et d'une autre (ignorés), B renomme la famille, béguin
# de C et D (rencontre au pré, puis adieu), C épouse E et quitte le terrier (A la suit dans sa
# lignée).
# Aucun accès à Internet ni au lapin ; le relais est retiré avec son volume, même après un échec.
#
#   nabz-rs/test-garenne.sh
set -eu
cd "$(dirname "$0")"
# shellcheck source=SCRIPTDIR/epingles.sh
. ./epingles.sh
reseau=garenne-tests-$$
relais=garenne-relais-$$

nettoyer() {
  docker rm -fv "$relais" >/dev/null 2>&1 || true
  docker network rm "$reseau" >/dev/null 2>&1 || true
}
trap nettoyer EXIT

echo "== Relais Nostr local"
docker network create --internal "$reseau" >/dev/null
docker run -d --name "$relais" --network "$reseau" "$IMAGE_RELAIS_NOSTR" >/dev/null
echo "== Cinq lapins (test Rust garenne_relais_local)"
docker run --rm --network "$reseau" --user "$(id -u):$(id -g)" \
  -e CARGO_HOME=/cargo -e CARGO_BUILD_JOBS -e CARGO_NET_OFFLINE=true \
  -e NABZ_TEST_RELAIS="ws://$relais:8080" \
  -v nabz-cargo:/cargo -v "$PWD/..":/src -w /src/nabz-rs \
  "$IMAGE_RUST" cargo test -p nabz --locked --target x86_64-unknown-linux-gnu \
  -- --ignored --nocapture --test-threads=1 garenne_relais_local
echo "== Garenne : tout est bon"
