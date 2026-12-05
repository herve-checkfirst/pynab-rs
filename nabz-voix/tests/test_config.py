from pathlib import Path

from nabz_voix import config as configuration
from nabz_voix.config import TONS_DEFAUT

CONFIG_DU_PROJET = Path(__file__).resolve().parents[1] / "config.yaml"


def test_config_du_projet_regle_les_trois_tons(monkeypatch):
    monkeypatch.setenv("NABZ_VOIX_JETON_ADMIN", "x" * 40)
    config = configuration.charger(str(CONFIG_DU_PROJET))
    assert config.tons == TONS_DEFAUT
    assert config.voix.endswith(".onnx")
    assert list(config.public.reseaux_proxy) == []


def test_config_sans_tons(tmp_path):
    fichier = tmp_path / "config.yaml"
    fichier.write_text("voix: /voix/v.onnx\n")
    assert configuration.charger(str(fichier)).tons == TONS_DEFAUT


def test_ton_partiellement_regle(tmp_path):
    fichier = tmp_path / "config.yaml"
    fichier.write_text("tons:\n  enjoue: {length_scale: 0.8}\n")
    tons = configuration.charger(str(fichier)).tons
    assert tons.enjoue == {**TONS_DEFAUT["enjoue"], "length_scale": 0.8}
    assert tons.normal == TONS_DEFAUT["normal"]
