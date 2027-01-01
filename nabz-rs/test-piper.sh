#!/bin/sh
# nabz-piper comparé à Piper : les identifiants de phonèmes qu'il donne aux phrases du corpus
# (nabz-piper/corpus/phrases.jsonl : chiffres, dates, prénoms, apostrophes, émojis, mots
# anglais, ponctuation) doivent être ceux de Piper lui-même (attendu.jsonl), à la lettre. Le
# modèle n'est pas lancé (nabz-piper --identifiants) : seuls les réglages des voix (.onnx.json,
# quelques Ko) sont téléchargés depuis nabvoices/voix-piper.tsv et vérifiés par leur empreinte,
# gardés dans target/piper-voix.
#
#   nabz-rs/test-piper.sh            compare, dans Debian 13 Trixie avec son espeak-ng (1.52,
#                                    celui du lapin) ; étape « piper » de batterie.sh
#   nabz-rs/test-piper.sh --refaire  refait attendu.jsonl avec piper-tts, celui du serveur de
#                                    voix (nabz-voix/requirements.lock, son espeak-ng embarqué) :
#                                    après un changement de phrases.jsonl, de voix-piper.tsv ou
#                                    de la version de piper-tts
#
# Les phrases de corpus/ecarts-connus.txt (une par ligne) peuvent différer : les dictionnaires
# de l'espeak-ng de Trixie et de celui de piper-tts ne sont pas les mêmes partout. Une autre
# différence fait échouer l'essai.
set -eu
cd "$(dirname "$0")"
# shellcheck source=SCRIPTDIR/epingles.sh
. ./epingles.sh
corpus=nabz-piper/corpus
voix=target/piper-voix
# Les voix de voix-piper.tsv : langue nom url_onnx sha256_onnx taille_onnx url_json sha256_json
# taille_json.
lignes_voix() { tail -n +2 nabvoices/voix-piper.tsv; }
tab=$(printf '\t')

# Dans le conteneur : chaque phrase dite par nabz-piper, comparée à celle de Piper.
if [ "${1:-}" = --comparer ]; then
  export DEBIAN_FRONTEND=noninteractive
  apt-get update -qq && apt-get install -y -qq --no-install-recommends espeak-ng jq >/dev/null
  espeak-ng --version
  egales=0
  connus=0
  autres=0
  while IFS= read -r phrase; do
    langue=$(printf '%s\n' "$phrase" | jq -r .langue)
    texte=$(printf '%s\n' "$phrase" | jq -r .texte)
    nom=$(lignes_voix | awk -F "$tab" -v langue="$langue" '$1 == langue { print $2 }')
    attendu=$(printf '%s\n' "$phrase" | jq -c .identifiants)
    obtenu=$(printf '%s\n' "$phrase" |
      jq -c '{text: .texte, length_scale: 1, noise_scale: 0.667, noise_w: 0.8}' |
      target/x86_64-unknown-linux-gnu/debug/nabz-piper --voix "$voix/$nom.onnx" --identifiants)
    if [ "$(printf '%s\n' "$obtenu" | jq -c .identifiants)" = "$attendu" ]; then
      egales=$((egales + 1))
      continue
    fi
    if grep -qxF -- "$texte" "$corpus/ecarts-connus.txt"; then
      connus=$((connus + 1))
      echo "écart connu : $texte"
    else
      autres=$((autres + 1))
      echo "ÉCART : $texte"
    fi
    echo "  Piper      : $(printf '%s\n' "$phrase" | jq -c .phonemes)"
    echo "  nabz-piper : $(printf '%s\n' "$obtenu" | jq -c .phonemes)"
  done <"$corpus/attendu.jsonl"
  echo "$egales phrases égales, $connus écarts connus, $autres autres écarts"
  [ "$autres" -eq 0 ]
  exit
fi

# Les réglages des voix, vérifiés (gardés d'un lancement à l'autre).
mkdir -p "$voix"
lignes_voix | while IFS="$tab" read -r _ nom _ _ _ url somme _; do
  fichier=$voix/$nom.onnx.json
  if ! echo "$somme  $fichier" | sha256sum -c --quiet >/dev/null 2>&1; then
    curl -fsSL --proto '=https' -o "$fichier.part" "$url"
    echo "$somme  $fichier.part" | sha256sum -c --quiet
    mv "$fichier.part" "$fichier"
  fi
done

if [ "${1:-}" = --refaire ]; then
  # Les paquets du serveur de voix, vérifiés par leurs empreintes ; la sortie seule va dans le
  # corpus.
  docker run --rm -v "$PWD/$corpus":/corpus:ro -v "$PWD/$voix":/voix:ro \
    -v "$PWD/../nabz-voix/requirements.lock":/requirements.lock:ro \
    "$IMAGE_PYTHON_311" sh -c '
      pip install --quiet --no-cache-dir --root-user-action=ignore --require-hashes --no-deps \
        -r /requirements.lock >&2
      python -I /corpus/reference.py /corpus/phrases.jsonl /voix' >"$corpus/attendu.jsonl.part"
  mv "$corpus/attendu.jsonl.part" "$corpus/attendu.jsonl"
  echo "$(wc -l <"$corpus/attendu.jsonl") phrases dans $corpus/attendu.jsonl"
  exit
fi
[ $# -eq 0 ] || { sed -n '2,/^set -eu/p' "$0" | sed -e '/^set -eu/d' -e 's/^# \{0,1\}//' >&2; exit 64; }

./build.sh build -p nabz-piper --locked --target x86_64-unknown-linux-gnu
docker run --rm -v "$PWD/..":/src -w /src/nabz-rs "$IMAGE_DOCKER" ./test-piper.sh --comparer
