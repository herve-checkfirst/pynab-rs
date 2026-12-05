import shutil
import time
from datetime import timedelta

import pytest

from nabz_voix.base import TONS
from nabz_voix.config import TONS_DEFAUT
from nabz_voix.synthese import Synthetiseur, Travailleur


class SynthetiseurCasse:
    """La voix ne se charge pas (fichier absent)."""

    pret = False

    def charger(self):
        raise FileNotFoundError("/voix/absente.onnx")

    def synthetiser(self, texte, sortie, ton):
        raise AssertionError("jamais appelé sans voix")


class SynthetiseurFactice:
    pret = True

    def __init__(self):
        self.tons = []

    def charger(self):
        pass

    def synthetiser(self, texte, sortie, ton):
        self.tons.append(ton)
        sortie.write_bytes(b"ID3")
        return 1.0


class PiperFactice:
    """Remplace la voix Piper (jamais chargée dans les tests) : note les réglages reçus."""

    def __init__(self):
        self.appels = []

    def synthesize_wav(self, texte, wav_file, syn_config):
        self.appels.append(syn_config)
        wav_file.setnchannels(1)
        wav_file.setsampwidth(2)
        wav_file.setframerate(22050)
        wav_file.writeframes(b"\0\0" * 2205)  # 0,1 s de silence


def synthetiseur_factice():
    synthetiseur = Synthetiseur("/voix/absente.onnx", TONS_DEFAUT)
    synthetiseur._piper = PiperFactice()
    return synthetiseur


def test_le_fil_survit_a_un_echec_et_se_dit_malade(base):
    travailleur = Travailleur(
        base, SynthetiseurCasse(), timedelta(days=7), pause_s=0.01, reprise_s=0.01
    )
    travailleur.start()
    time.sleep(0.2)
    assert travailleur.is_alive()
    assert not travailleur.sain


def test_le_fil_synthetise_les_messages(base):
    lapin, _ = base.enroler(base.creer_code(None, timedelta(hours=1))[0], "A")
    message_id = base.ajouter_message("bonjour", [lapin.id], ton="calme")
    synthetiseur = SynthetiseurFactice()
    travailleur = Travailleur(base, synthetiseur, timedelta(days=7), pause_s=0.01)
    travailleur.start()
    for _ in range(100):
        if base.messages_pour(lapin.id):
            break
        time.sleep(0.02)
    assert [m["id"] for m in base.messages_pour(lapin.id)] == [message_id]
    assert synthetiseur.tons == ["calme"]
    assert travailleur.sain


def test_chaque_ton_a_ses_reglages():
    assert set(TONS_DEFAUT) == set(TONS)
    assert TONS_DEFAUT["normal"] == {
        "length_scale": 1.0,
        "noise_scale": 0.667,
        "noise_w_scale": 0.8,
    }


def test_synthese_sans_voix_chargee(tmp_path):
    pytest.importorskip("piper")
    synthetiseur = Synthetiseur("/voix/absente.onnx", TONS_DEFAUT)
    with pytest.raises(RuntimeError, match="voix non chargée"):
        synthetiseur.synthetiser("bonjour", tmp_path / "1.mp3")


@pytest.mark.skipif(shutil.which("ffmpeg") is None, reason="ffmpeg absent")
@pytest.mark.parametrize("ton", TONS)
def test_le_ton_regle_la_synthese(tmp_path, ton):
    pytest.importorskip("piper")
    synthetiseur = synthetiseur_factice()
    sortie = tmp_path / "1.mp3"
    assert synthetiseur.synthetiser("bonjour", sortie, ton) == pytest.approx(0.1)
    assert sortie.read_bytes()[:3] == b"ID3"
    assert not (tmp_path / "1.tmp.mp3").exists()
    (reglages,) = synthetiseur._piper.appels
    for nom, valeur in TONS_DEFAUT[ton].items():
        assert getattr(reglages, nom) == valeur


def test_ton_inconnu_refuse_avant_la_synthese(tmp_path):
    pytest.importorskip("piper")
    synthetiseur = synthetiseur_factice()
    with pytest.raises(ValueError, match="ton inconnu"):
        synthetiseur.synthetiser("bonjour", tmp_path / "1.mp3", "joyeux")
    assert synthetiseur._piper.appels == []


def test_un_reglage_inconnu_est_refuse(tmp_path):
    """Une faute de frappe dans config.yaml (tons) se voit à la première synthèse."""
    pytest.importorskip("piper")
    synthetiseur = Synthetiseur("/voix/absente.onnx", {"normal": {"vitesse": 1.0}})
    synthetiseur._piper = PiperFactice()
    with pytest.raises(TypeError):
        synthetiseur.synthetiser("bonjour", tmp_path / "1.mp3")
