"""Synthèse vocale Piper, et fil de travail de la file des messages."""

import logging
import subprocess
import tempfile
import threading
import time
import wave
from collections.abc import Mapping
from datetime import timedelta
from pathlib import Path

from .base import TON_DEFAUT, Base
from .nostr import Sonnette

log = logging.getLogger(__name__)
PURGE_PERIODE_S = 3600
REPRISE_S = 60  # après une erreur du fil de synthèse (voix absente, disque plein…)


def charger_piper(voix: str):
    """Charge une voix Piper (le .onnx, avec son .onnx.json à côté) ; importé ici car lourd."""
    from piper import PiperVoice

    return PiperVoice.load(voix)


class Synthetiseur:
    """Charge la voix une fois ; transforme un texte en mp3.

    `voix` est le fichier .onnx d'une voix Piper ; `tons` donne pour chaque ton les réglages
    `length_scale` (durée : plus grand, plus lent), `noise_scale` et `noise_w_scale`
    (variations du timbre et du rythme) de Piper (config.yaml).
    """

    def __init__(self, voix: str, tons: Mapping[str, Mapping]):
        self.voix = voix
        self.tons = tons
        self._piper = None

    @property
    def pret(self) -> bool:
        return self._piper is not None

    def charger(self) -> None:
        """Charge la voix (moins d'une seconde)."""
        self._piper = charger_piper(self.voix)
        log.info("voix %s chargée", self.voix)

    def synthetiser(self, texte: str, sortie: Path, ton: str = TON_DEFAUT) -> float:
        """Écrit le mp3 dit sur ce ton et renvoie sa durée en secondes (charger() d'abord)."""
        from piper import SynthesisConfig

        if not self.pret:
            raise RuntimeError("voix non chargée")
        if ton not in self.tons:
            raise ValueError(f"ton inconnu : {ton}")
        reglages = SynthesisConfig(**self.tons[ton])
        with tempfile.NamedTemporaryFile(suffix=".wav") as wav:
            with wave.open(wav.name, "wb") as ecriture:
                self._piper.synthesize_wav(texte, ecriture, syn_config=reglages)
            with wave.open(wav.name, "rb") as lecture:
                duree = lecture.getnframes() / lecture.getframerate()
            temporaire = sortie.with_suffix(".tmp.mp3")
            subprocess.run(
                [
                    "ffmpeg",
                    "-v",
                    "error",
                    "-y",
                    "-i",
                    wav.name,
                    "-ac",
                    "1",
                    "-ar",
                    "22050",
                    "-b:a",
                    "64k",
                    str(temporaire),
                ],
                check=True,
            )
            temporaire.replace(sortie)
        return duree


class Travailleur(threading.Thread):
    """Prend les messages en attente un par un et les synthétise.

    `sonnette` (facultative) : prévenue de chaque message prêt, sans jamais faire attendre la
    synthèse (nostr.Sonnette).
    """

    daemon = True

    def __init__(
        self,
        base: Base,
        synthetiseur: Synthetiseur,
        duree_vie: timedelta,
        pause_s: float = 2.0,
        reprise_s: float = REPRISE_S,
        sonnette: Sonnette | None = None,
    ):
        super().__init__(name="synthese")
        self.base = base
        self.synthetiseur = synthetiseur
        self.duree_vie = duree_vie
        self.pause_s = pause_s
        self.reprise_s = reprise_s
        self.sonnette = sonnette
        self.derniere_purge = 0.0
        self.en_erreur = False

    @property
    def sain(self) -> bool:
        """Le fil tourne, la voix est chargée et le dernier tour s'est bien passé."""
        return self.is_alive() and self.synthetiseur.pret and not self.en_erreur

    def traiter_un(self) -> bool:
        """Traite un message ; renvoie False s'il n'y en avait aucun."""
        tache = self.base.prendre_a_synthetiser()
        if tache is None:
            return False
        message_id, texte, ton = tache
        debut = time.monotonic()
        try:
            duree = self.synthetiseur.synthetiser(texte, self.base.chemin_audio(message_id), ton)
        except Exception as erreur:
            log.exception("synthèse du message %s impossible", message_id)
            # Détail pour l'administrateur ; le lapin ne reçoit qu'un statut « erreur ».
            self.base.marquer_erreur(message_id, f"{type(erreur).__name__}: {erreur}")
            return True
        self.base.marquer_pret(message_id, duree)
        log.info(
            "message %s prêt : %.1f s d'audio en %.1f s",
            message_id,
            duree,
            time.monotonic() - debut,
        )
        self.sonner(message_id)
        return True

    def sonner(self, message_id: int) -> None:
        """Prévient les lapins qu'attend ce message prêt ; une erreur n'arrête pas la synthèse."""
        if self.sonnette is None:
            return
        try:
            self.sonnette.sonner(self.base.cles_a_prevenir(message_id))
        except Exception:
            log.exception("sonnette du message %s impossible", message_id)

    def purger_si_besoin(self) -> None:
        """Une fois par heure : supprime les messages trop vieux."""
        if time.monotonic() - self.derniere_purge >= PURGE_PERIODE_S:
            supprimes = self.base.purger(self.duree_vie)
            if supprimes:
                log.info("%s message(s) ancien(s) supprimé(s)", supprimes)
            self.derniere_purge = time.monotonic()

    def run(self):
        """Ne s'arrête jamais : une erreur est journalisée, puis le fil réessaie."""
        while True:
            try:
                if not self.synthetiseur.pret:
                    self.base.reprendre_interrompus()
                    self.synthetiseur.charger()
                self.purger_si_besoin()
                travail = self.traiter_un()
                self.en_erreur = False
            except Exception:
                log.exception("fil de synthèse en erreur, nouvel essai dans %s s", self.reprise_s)
                self.en_erreur = True
                time.sleep(self.reprise_s)
                continue
            if not travail:
                time.sleep(self.pause_s)
