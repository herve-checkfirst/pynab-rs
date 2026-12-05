import pytest
from fastapi.testclient import TestClient
from omegaconf import OmegaConf

from nabz_voix import securite
from nabz_voix.api import creer_app_admin, creer_app_publique
from nabz_voix.base import Base

JETON_ADMIN = "a" * 40


@pytest.fixture
def base(tmp_path):
    return Base(tmp_path)


@pytest.fixture
def config():
    return OmegaConf.create(
        {
            "enrolement": {"validite_heures": 24, "essais_max": 3, "fenetre_minutes": 15},
            "messages": {"longueur_max": 300, "duree_vie_jours": 7},
            "envoi": {"max_par_heure": 3, "max_par_jour": 5},
            "public": {"taille_max_octets": 16384, "reseaux_proxy": ["192.0.2.0/24"]},
        }
    )


@pytest.fixture
def public(base, config):
    return TestClient(creer_app_publique(base, securite.LimiteurEssais(3, 900), config))


@pytest.fixture
def admin(base, config):
    client = TestClient(creer_app_admin(base, JETON_ADMIN, config))
    client.headers["Authorization"] = f"Bearer {JETON_ADMIN}"
    return client


def preparer_audio(base, message_id):
    """Simule la synthèse : fichier mp3 factice, message prêt."""
    base.chemin_audio(message_id).write_bytes(b"ID3 faux mp3")
    base.marquer_pret(message_id, 1.5)
