"""Sonnette Nostr : prévient un lapin qu'un message ou une annonce l'attend.

Quand une synthèse est prête, le serveur publie pour chaque lapin concerné un événement
éphémère (kind 20936, NIP-01) à contenu vide, signé par la clé du serveur et adressé au lapin
par une étiquette `p`. Le lapin, abonné à ces événements sur les relais que le serveur lui a
donnés (`PUT /api/v1/nostr`), relève alors ses messages tout de suite. L'événement ne dit que
« va voir » : le lapin ne croit que ce qu'il relève ensuite avec son jeton.

La publication se fait dans un fil à part, une connexion WebSocket par événement et par relais :
elle ne retarde jamais la synthèse, et son échec n'est qu'une ligne du journal (le lapin relève
de toute façon ses messages à intervalle régulier).
"""

import hashlib
import ipaddress
import json
import logging
import os
import queue
import re
import tempfile
import threading
import time
from pathlib import Path

from coincurve import PrivateKey, PublicKeyXOnly
from websockets.exceptions import WebSocketException
from websockets.sync.client import connect

log = logging.getLogger(__name__)

KIND_SONNETTE = 20936
RELAIS_MAX = 2
# Une clé Nostr (publique ou secrète) : 32 octets en hexadécimal, minuscules.
CLE_HEX = re.compile(r"[0-9a-f]{64}")
# Une adresse de relais : wss:// ou ws://, un nom ou une adresse IPv4, un port, un chemin.
ADRESSE_RELAIS = re.compile(r"(wss?)://([A-Za-z0-9.-]+)(:[0-9]{1,5})?(/[A-Za-z0-9/._~-]*)?")
# Les réseaux de la maison, où un relais peut être en ws:// (non chiffré) : la même règle que
# le lapin (RelayUrl, nabz-rs/nabpresence/src/warren.rs), qui refuse tout autre relais ws://.
# Ses réseaux privés (Ipv4Addr::is_private, RFC 1918) : 10/8, 172.16/12, 192.168/16, donnés
# par leurs nombres (l'`is_private` de Python prend aussi les adresses de documentation) ;
# le reste est `is_loopback` (127/8) et `is_link_local` (169.254/16).
RESEAUX_PRIVES = [
    ipaddress.IPv4Network((premier << 24 | second << 16, prefixe))
    for premier, second, prefixe in ((10, 0, 8), (172, 16, 12), (192, 168, 16))
]
SUFFIXES_MAISON = (".local", ".lan", ".home.arpa", ".internal")
ATTENTE_S = 10  # ouverture d'une connexion, puis réponse du relais
FILE_MAX = 256  # coups de sonnette en attente ; au-delà, oubliés (le relevé régulier suit)


def cle_publique_valide(cle: str) -> bool:
    """Clé publique d'un lapin : 64 chiffres hexadécimaux, et un point de la courbe."""
    if not CLE_HEX.fullmatch(cle):
        return False
    try:
        PublicKeyXOnly(bytes.fromhex(cle))
    except ValueError:
        return False
    return True


def de_la_maison(hote: str) -> bool:
    """L'hôte d'un relais est-il sur le réseau de la maison ? Un nom sans point, `localhost`,
    un nom en .local, .lan, .home.arpa ou .internal, une adresse IPv4 privée ou locale."""
    hote = hote.lower()
    try:
        adresse = ipaddress.IPv4Address(hote)
    except ValueError:
        return "." not in hote or hote.endswith(SUFFIXES_MAISON)
    return (
        adresse.is_loopback
        or adresse.is_link_local
        or any(adresse in reseau for reseau in RESEAUX_PRIVES)
    )


def relais_valides(relais) -> list[str]:
    """Les relais de la configuration, vérifiés : deux au plus, en `wss://`, ou en `ws://`
    pour un relais de la maison seulement (le lapin n'en écoute pas d'autre en clair)."""
    liste = [str(r) for r in relais]
    if len(liste) > RELAIS_MAX:
        raise ValueError(f"nostr.relais : {RELAIS_MAX} relais au plus")
    for adresse in liste:
        forme = ADRESSE_RELAIS.fullmatch(adresse)
        if not forme:
            raise ValueError(f"nostr.relais : adresse invalide {adresse!r}")
        if forme[1] == "ws" and not de_la_maison(forme[2]):
            raise ValueError(
                f"nostr.relais : {adresse!r} en ws:// n'est pas un relais de la maison "
                "(le lapin le refuserait) : wss:// attendu"
            )
    return liste


def fichier_cle_valide(valeur: str) -> str:
    """Le réglage nostr.fichier_cle : un chemin de fichier, jamais la clé elle-même."""
    texte = valeur.strip().lower()
    if CLE_HEX.fullmatch(texte) or texte.startswith("nsec1"):
        raise ValueError(
            "nostr.fichier_cle : un chemin de fichier est attendu, pas la clé elle-même "
            "(la mettre dans un fichier 0600)"
        )
    return valeur


def ecrire_cle(chemin: Path) -> None:
    """Écrit une clé secrète neuve dans `chemin`, d'un coup : un fichier temporaire (0600) du
    même dossier, écrit sur le disque, puis renommé. Un arrêt brutal ne laisse jamais un
    fichier de clé vide ou à moitié écrit."""
    chemin.parent.mkdir(parents=True, exist_ok=True)
    # mkstemp crée le fichier en 0600.
    descripteur, temporaire = tempfile.mkstemp(dir=chemin.parent, prefix=".nostr-", suffix=".tmp")
    try:
        with os.fdopen(descripteur, "w") as fichier:
            fichier.write(PrivateKey().secret.hex() + "\n")
            fichier.flush()
            os.fsync(fichier.fileno())
        os.replace(temporaire, chemin)
    except BaseException:
        Path(temporaire).unlink(missing_ok=True)
        raise
    dossier = os.open(chemin.parent, os.O_RDONLY)
    try:
        os.fsync(dossier)
    finally:
        os.close(dossier)


def charger_cle(chemin: str | Path) -> PrivateKey:
    """La clé secrète du serveur (64 chiffres hexadécimaux), faite au premier lancement.

    Une clé faite n'est jamais remplacée, sauf un fichier vide (laissé par un arrêt brutal
    d'une version plus ancienne : aucune clé n'y a jamais été lue). Un fichier que d'autres que
    son propriétaire peuvent lire ou écrire est refusé.
    """
    chemin = Path(chemin)
    if not chemin.exists():
        ecrire_cle(chemin)
        log.info("clé Nostr du serveur créée")
    elif chemin.is_file() and chemin.stat().st_size == 0:
        ecrire_cle(chemin)
        log.warning("fichier de clé Nostr vide : clé du serveur refaite")
    if chemin.stat().st_mode & 0o077:
        raise ValueError(
            f"{chemin} : clé secrète accessible à d'autres que son propriétaire (chmod 600)"
        )
    texte = chemin.read_text().strip().lower()
    if not CLE_HEX.fullmatch(texte):
        raise ValueError(f"{chemin} : clé secrète attendue (64 chiffres hexadécimaux)")
    return PrivateKey(bytes.fromhex(texte))


def cle_publique(cle: PrivateKey) -> str:
    """La clé publique Nostr (x seul, BIP340) de cette clé, en hexadécimal."""
    return PublicKeyXOnly.from_secret(cle.secret).format().hex()


def evenement(
    cle: PrivateKey, auteur: str, destinataire: str, cree_le: int, alea: bytes | None = None
) -> dict:
    """L'événement de sonnette pour le lapin `destinataire`, signé (NIP-01, BIP340).

    `auteur` : la clé publique de `cle` (cle_publique, calculée une fois par l'appelant).
    `alea` : les 32 octets d'aléa de la signature (tests seulement ; sinon tirés au hasard).
    """
    etiquettes = [["p", destinataire]]
    serialise = json.dumps(
        [0, auteur, cree_le, KIND_SONNETTE, etiquettes, ""],
        separators=(",", ":"),
        ensure_ascii=False,
    )
    identifiant = hashlib.sha256(serialise.encode()).digest()
    signature = cle.sign_schnorr(identifiant, alea if alea is not None else os.urandom(32))
    return {
        "id": identifiant.hex(),
        "pubkey": auteur,
        "created_at": cree_le,
        "kind": KIND_SONNETTE,
        "tags": etiquettes,
        "content": "",
        "sig": signature.hex(),
    }


def publier(relais: str, evenement_signe: dict, attente_s: float = ATTENTE_S) -> bool:
    """Envoie l'événement au relais (une connexion à lui) ; True si le relais l'accepte.

    La réponse du relais (OK) est attendue `attente_s` au plus ; un relais muet compte pour
    un refus.
    """
    with connect(relais, open_timeout=attente_s, close_timeout=2, max_size=64 * 1024) as ws:
        ws.send(json.dumps(["EVENT", evenement_signe]))
        limite = time.monotonic() + attente_s
        while (reste := limite - time.monotonic()) > 0:
            reponse = json.loads(ws.recv(timeout=reste))
            if isinstance(reponse, list) and reponse[:2] == ["OK", evenement_signe["id"]]:
                return len(reponse) > 2 and reponse[2] is True
    return False


class Sonnette(threading.Thread):
    """Fil de la sonnette : publie les coups de sonnette demandés, l'un après l'autre.

    `sonner` ne bloque jamais : la demande va dans une file, oubliée si la file est pleine.
    Un lapin déjà dans la file n'y est pas remis : un coup de sonnette suffit pour tout ce
    qui l'attend.
    """

    daemon = True

    def __init__(self, cle: PrivateKey, relais: list[str], attente_s: float = ATTENTE_S):
        super().__init__(name="sonnette")
        self.cle = cle
        self.cle_publique = cle_publique(cle)
        self.relais = relais
        self.attente_s = attente_s
        self.file: queue.Queue[str] = queue.Queue(FILE_MAX)
        # Les lapins dans la file, sous le verrou (sonner et run sont dans deux fils).
        self.en_file: set[str] = set()
        self.verrou = threading.Lock()

    def sonner(self, cles: list[str]) -> None:
        """Demande un coup de sonnette pour chacun de ces lapins (leurs clés publiques)."""
        for cle in cles:
            with self.verrou:
                if cle in self.en_file:
                    continue
                try:
                    self.file.put_nowait(cle)
                except queue.Full:
                    log.warning("sonnette : file pleine, un coup de sonnette oublié")
                    continue
                self.en_file.add(cle)

    def sonner_un(self, destinataire: str) -> None:
        """Publie le coup de sonnette d'un lapin sur chaque relais ; une erreur est notée."""
        signe = evenement(self.cle, self.cle_publique, destinataire, int(time.time()))
        for relais in self.relais:
            try:
                if not publier(relais, signe, self.attente_s):
                    log.warning("sonnette : refusée par %s", relais)
            except (OSError, WebSocketException, ValueError) as erreur:
                # Ni clé ni contenu : le relais et le type de l'erreur (délai dépassé, refus,
                # réponse illisible…).
                log.info("sonnette : %s injoignable (%s)", relais, type(erreur).__name__)

    def run(self):
        """Ne s'arrête jamais : une erreur imprévue est notée, le coup suivant part."""
        while True:
            destinataire = self.file.get()
            with self.verrou:
                # Sorti de la file : un message prêt pendant la publication sonne à nouveau.
                self.en_file.discard(destinataire)
            try:
                self.sonner_un(destinataire)
            except Exception:
                log.exception("sonnette : coup de sonnette impossible")
