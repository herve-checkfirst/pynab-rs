"""Codes d'enrôlement, jetons des lapins et limitation des essais."""

import hashlib
import secrets
import threading
import time

# Sans 0/O, 1/I/L : un code se recopie à la main sans ambiguïté.
ALPHABET_CODE = "ABCDEFGHJKMNPQRSTUVWXYZ23456789"
GROUPES_CODE = 3
TAILLE_GROUPE = 4
PREFIXE_JETON = "nbz_"


def nouveau_code() -> str:
    """Code d'enrôlement lisible, ex. NABZ-7K3F-9QPX-W2RT (≈ 60 bits d'aléa)."""
    groupes = [
        "".join(secrets.choice(ALPHABET_CODE) for _ in range(TAILLE_GROUPE))
        for _ in range(GROUPES_CODE)
    ]
    return "NABZ-" + "-".join(groupes)


def normaliser_code(saisie: str) -> str:
    """Tolère minuscules, espaces et tirets oubliés : NABZ7k3f 9qpx… -> NABZ-7K3F-9QPX-…"""
    brut = "".join(c for c in saisie.upper() if c.isalnum())
    brut = brut.removeprefix("NABZ")
    taille = GROUPES_CODE * TAILLE_GROUPE
    if len(brut) != taille:
        return ""
    groupes = [brut[i : i + TAILLE_GROUPE] for i in range(0, taille, TAILLE_GROUPE)]
    return "NABZ-" + "-".join(groupes)


def nouveau_jeton() -> str:
    """Jeton d'un lapin : 256 bits d'aléa, montré une seule fois."""
    return PREFIXE_JETON + secrets.token_urlsafe(32)


def empreinte(secret: str) -> str:
    """Empreinte SHA-256 : la base ne garde jamais un code ni un jeton en clair."""
    return hashlib.sha256(secret.encode()).hexdigest()


def jetons_egaux(a: str, b: str) -> bool:
    return secrets.compare_digest(a.encode(), b.encode())


class LimiteurEssais:
    """Au plus `essais_max` échecs par clé (adresse IP) sur une fenêtre glissante.

    Une clé sans échec récent est oubliée : la mémoire ne grossit pas avec les adresses vues.
    """

    MENAGE_AU_DELA = 1000  # clés gardées avant un tri complet

    def __init__(self, essais_max: int, fenetre_s: float, horloge=time.monotonic):
        self.essais_max = essais_max
        self.fenetre_s = fenetre_s
        self.horloge = horloge
        self.echecs: dict[str, list[float]] = {}
        self.verrou = threading.Lock()

    def _recents(self, cle: str) -> list[float]:
        limite = self.horloge() - self.fenetre_s
        recents = [t for t in self.echecs.get(cle, ()) if t > limite]
        if recents:
            self.echecs[cle] = recents
        else:
            self.echecs.pop(cle, None)
        return recents

    def bloque(self, cle: str) -> bool:
        with self.verrou:
            return len(self._recents(cle)) >= self.essais_max

    def echec(self, cle: str) -> None:
        with self.verrou:
            if len(self.echecs) > self.MENAGE_AU_DELA:
                for autre in list(self.echecs):
                    self._recents(autre)
            self.echecs[cle] = self._recents(cle) + [self.horloge()]
