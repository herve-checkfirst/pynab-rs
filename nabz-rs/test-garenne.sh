#!/bin/sh
# Test d'intégration de la Garenne (familles de lapins par Nostr), dans Docker : un relais Nostr
# local jetable (nostr-rs-relay, image épinglée par empreinte), puis le test Rust
# garenne_relais_local (src/warren/integration.rs) : trois lapins dans le même processus, chacun
# avec le vrai cœur du service, sa propre connexion WebSocket au relais et un faux nabd qui
# garde les paquets. Appairage A → B puis B → C, oreilles de A reproduites par B et C, clin d'œil
# de C, messages NIP-17 puis NIP-04 (Damus) d'une personne autorisée (lus) et d'une autre
# (ignorés), départ de C.
# Aucun accès à Internet ni au lapin ; le relais est retiré avec son volume, même après un échec.
#
#   nabz-rs/test-garenne.sh
set -eu
cd "$(dirname "$0")"
RELAIS=scsibug/nostr-rs-relay@sha256:48d54c2d2781577cf3ed2951112f0953dc2c5e7c9d2ea20c64e8c0fa37d16e4d
RUST=ghcr.io/rust-cross/rust-musl-cross@sha256:90fc4876d17c21346e55dfd4a344924b72c3bb38380749647461cd9595174789
reseau=garenne-tests-$$
relais=garenne-relais-$$

nettoyer() {
  docker rm -fv "$relais" >/dev/null 2>&1 || true
  docker network rm "$reseau" >/dev/null 2>&1 || true
}
trap nettoyer EXIT

echo "== Relais Nostr local"
docker network create --internal "$reseau" >/dev/null
docker run -d --name "$relais" --network "$reseau" "$RELAIS" >/dev/null
echo "== Trois lapins (test Rust garenne_relais_local)"
docker run --rm --network "$reseau" --user "$(id -u):$(id -g)" \
  -e CARGO_HOME=/cargo -e CARGO_BUILD_JOBS -e CARGO_NET_OFFLINE=true \
  -e NABZ_TEST_RELAIS="ws://$relais:8080" \
  -v nabz-cargo:/cargo -v "$PWD/..":/src -w /src/nabz-rs \
  "$RUST" cargo test -p nabz --locked --target x86_64-unknown-linux-gnu \
  -- --ignored --nocapture --test-threads=1 garenne_relais_local
echo "== Garenne : tout est bon"
