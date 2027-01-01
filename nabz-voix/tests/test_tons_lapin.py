"""Le lapin dit ses voix locales (nabz-piper) sur les mêmes tons que le serveur.

Les réglages de chaque ton sont écrits deux fois : TONS_DEFAUT ici (et config.yaml, vérifié par
test_config.py), Tone::scales dans nabz-rs/nabvoices/src/piper.rs. Ce test les compare ; hors du
dépôt (l'image de test de nabz-voix, qui n'a que ce dossier), il est sauté.
"""

import re
from pathlib import Path

import pytest

from nabz_voix.config import TONS_DEFAUT

TONS_DU_LAPIN = Path(__file__).resolve().parents[2] / "nabz-rs" / "nabvoices" / "src" / "piper.rs"
# « Tone::Normal => Scales { length_scale: 1.0, noise_scale: 0.667, noise_w: 0.8 } », sur une ou
# plusieurs lignes.
TON = re.compile(
    r"Tone::(\w+)\s*=>\s*Scales\s*\{\s*length_scale:\s*([\d.]+),\s*"
    r"noise_scale:\s*([\d.]+),\s*noise_w:\s*([\d.]+),?\s*\}"
)


@pytest.mark.skipif(not TONS_DU_LAPIN.exists(), reason="nabz-rs absent (hors du dépôt)")
def test_les_tons_du_lapin_sont_ceux_du_serveur():
    tons = {
        nom.lower(): {
            "length_scale": float(duree),
            "noise_scale": float(bruit),
            "noise_w_scale": float(rythme),
        }
        for nom, duree, bruit, rythme in TON.findall(TONS_DU_LAPIN.read_text(encoding="utf-8"))
    }
    assert tons == TONS_DEFAUT
