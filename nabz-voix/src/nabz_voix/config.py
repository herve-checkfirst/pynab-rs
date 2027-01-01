"""Chargement de la configuration (omegaconf)."""

import os
from pathlib import Path

from omegaconf import DictConfig, OmegaConf

CHEMIN_DEFAUT = Path(__file__).resolve().parents[2] / "config.yaml"

# Réglages Piper de chaque ton ; une configuration sans section « tons » (ou à qui il en
# manque un) prend ceux-ci. normal : les valeurs par défaut des voix Piper.
# Les mêmes que la voix locale du lapin (nabz-rs/nabvoices/src/piper.rs, Tone::scales) :
# tests/test_tons_lapin.py le vérifie.
TONS_DEFAUT = {
    "normal": {"length_scale": 1.0, "noise_scale": 0.667, "noise_w_scale": 0.8},
    "enjoue": {"length_scale": 0.9, "noise_scale": 0.8, "noise_w_scale": 0.9},
    "calme": {"length_scale": 1.15, "noise_scale": 0.5, "noise_w_scale": 0.6},
}

# Sonnette Nostr : désactivée sans relais ; sans fichier de clé, nostr.key dans les données.
NOSTR_DEFAUT = {"fichier_cle": "", "relais": []}


def charger(chemin: str | None = None) -> DictConfig:
    """Lit config.yaml (ou NABZ_VOIX_CONFIG) et résout les variables d'environnement.

    Les tons absents du fichier prennent leurs réglages par défaut (TONS_DEFAUT) ; sans
    section nostr, la sonnette est désactivée (NOSTR_DEFAUT).
    """
    fichier = chemin or os.environ.get("NABZ_VOIX_CONFIG") or str(CHEMIN_DEFAUT)
    config = OmegaConf.merge({"tons": TONS_DEFAUT, "nostr": NOSTR_DEFAUT}, OmegaConf.load(fichier))
    OmegaConf.resolve(config)
    return config
