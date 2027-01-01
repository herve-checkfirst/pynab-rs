"""Les identifiants de phonèmes que Piper (piper-tts, piper1-gpl) donne aux phrases du corpus.

    python reference.py PHRASES.jsonl DOSSIER_DES_VOIX > attendu.jsonl

PHRASES.jsonl : une ligne JSON par phrase, {"langue": "fr_FR", "texte": "…"} ; DOSSIER_DES_VOIX :
les fichiers <nom>.onnx.json de voix-piper.tsv (le modèle .onnx n'est pas lu). Écrit pour chaque
phrase {"langue", "texte", "phonemes", "identifiants"} : ses phonèmes et ses identifiants, une
liste par phrase prononcée à part (comme PiperVoice.synthesize). Lancé par « test-piper.sh --refaire ».
"""

import json
import sys
from pathlib import Path

from piper.config import PiperConfig
from piper.voice import PiperVoice

VOIX = {
    "fr_FR": "fr_FR-siwis-medium",
    "en_GB": "en_GB-cori-medium",
}


def main(phrases: str, dossier: str) -> None:
    voix = {}
    for langue, nom in VOIX.items():
        reglages = json.loads(
            (Path(dossier) / f"{nom}.onnx.json").read_text(encoding="utf-8")
        )
        # Sans session ONNX : seuls phonemize et phonemes_to_ids servent.
        voix[langue] = PiperVoice(
            session=None, config=PiperConfig.from_dict(reglages)
        )
    for ligne in Path(phrases).read_text(encoding="utf-8").splitlines():
        phrase = json.loads(ligne)
        lapin = voix[phrase["langue"]]
        phonemes = lapin.phonemize(phrase["texte"])
        phrase["phonemes"] = ["".join(morceau) for morceau in phonemes]
        phrase["identifiants"] = [
            lapin.phonemes_to_ids(morceau) for morceau in phonemes if morceau
        ]
        print(json.dumps(phrase, ensure_ascii=False))


if __name__ == "__main__":
    main(*sys.argv[1:])
