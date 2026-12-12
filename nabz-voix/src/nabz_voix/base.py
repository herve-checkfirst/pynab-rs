"""Base SQLite : lapins, codes d'enrôlement, messages et remises."""

import sqlite3
import threading
from collections.abc import Iterator
from contextlib import contextmanager
from dataclasses import dataclass
from datetime import UTC, datetime, timedelta
from pathlib import Path
from typing import Literal, get_args

from . import securite

# Ton d'un message ou d'une annonce : choisit les réglages de la synthèse (config.yaml, tons).
Ton = Literal["normal", "enjoue", "calme"]
TONS: tuple[str, ...] = get_args(Ton)
TON_DEFAUT: Ton = "normal"

SCHEMA = """
CREATE TABLE IF NOT EXISTS lapins (
    id INTEGER PRIMARY KEY,
    nom TEXT NOT NULL,
    jeton_hash TEXT NOT NULL UNIQUE,
    cree_le TEXT NOT NULL,
    vu_le TEXT,
    revoque_le TEXT,
    cle_nostr TEXT                           -- clé publique Nostr du lapin (sonnette), ou NULL
);
CREATE TABLE IF NOT EXISTS codes (
    code_hash TEXT PRIMARY KEY,
    nom TEXT,
    cree_le TEXT NOT NULL,
    expire_le TEXT NOT NULL,
    utilise_le TEXT,
    lapin_id INTEGER REFERENCES lapins(id)
);
CREATE TABLE IF NOT EXISTS messages (
    -- AUTOINCREMENT : un numéro n'est jamais réutilisé, même après une purge (le lapin
    -- reconnaît par leur numéro les messages qu'il a déjà dits).
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    texte TEXT NOT NULL,
    cree_le TEXT NOT NULL,
    statut TEXT NOT NULL DEFAULT 'attente',  -- attente, synthese, pret, erreur
    erreur TEXT,                             -- détail technique, pour l'administrateur
    duree_s REAL,
    expediteur_id INTEGER REFERENCES lapins(id),  -- lapin auteur (NULL : l'administrateur)
    annonce INTEGER NOT NULL DEFAULT 0,      -- 1 : texte qu'un lapin fait dire pour lui seul
    ton TEXT NOT NULL DEFAULT 'normal'       -- normal, enjoue, calme
);
CREATE TABLE IF NOT EXISTS remises (
    message_id INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    lapin_id INTEGER NOT NULL REFERENCES lapins(id) ON DELETE CASCADE,
    remis_le TEXT,
    PRIMARY KEY (message_id, lapin_id)
);
"""


COLONNES_MESSAGES = "id, texte, cree_le, statut, erreur, duree_s, expediteur_id, annonce, ton"


class CodeInvalide(Exception):
    """Code d'enrôlement inconnu, expiré ou déjà utilisé."""


class LimiteAtteinte(Exception):
    """Le lapin a déjà demandé trop de synthèses sur la période."""


class CleNostrPrise(Exception):
    """Cette clé Nostr est déjà celle d'un autre lapin actif."""


# Une clé Nostr par lapin actif : un lapin ne peut pas se faire passer pour un autre auprès de
# la sonnette (il recevrait ses coups de sonnette, l'autre les siens).
INDEX_CLE_NOSTR = """CREATE UNIQUE INDEX IF NOT EXISTS lapins_cle_nostr ON lapins(cle_nostr)
    WHERE revoque_le IS NULL AND cle_nostr IS NOT NULL"""


def texte_valide(texte: str, longueur_max: int) -> str:
    """Texte à dire, sans espaces autour ; ValueError s'il est vide ou trop long."""
    texte = texte.strip()
    if not texte or len(texte) > longueur_max:
        raise ValueError(f"texte : 1 à {longueur_max} caractères")
    return texte


@dataclass(frozen=True)
class Lapin:
    id: int
    nom: str


def maintenant() -> datetime:
    return datetime.now(UTC)


def iso(moment: datetime) -> str:
    return moment.isoformat(timespec="seconds")


class Base:
    """Accès à la base ; une connexion par opération, opérations sérialisées par un verrou."""

    def __init__(self, dossier: str | Path):
        self.dossier = Path(dossier)
        self.dossier_audio = self.dossier / "audio"
        self.dossier_audio.mkdir(parents=True, exist_ok=True)
        self.chemin = self.dossier / "voix.sqlite"
        self.verrou = threading.Lock()
        self._creer_ou_migrer()

    def _creer_ou_migrer(self) -> None:
        """Crée le schéma, ou met à jour celui d'une base plus ancienne.

        Hors transaction et sans clés étrangères : reconstruire la table des messages ne
        doit pas effacer les remises en cascade.
        """
        cx = sqlite3.connect(self.chemin, timeout=30, isolation_level=None)
        try:
            cx.execute("PRAGMA foreign_keys = OFF")
            cx.execute("PRAGMA journal_mode = WAL")
            cx.executescript(SCHEMA)
            colonnes_lapins = {ligne[1] for ligne in cx.execute("PRAGMA table_info(lapins)")}
            if "cle_nostr" not in colonnes_lapins:
                # Base d'avant la sonnette : aucun lapin n'a encore donné sa clé.
                cx.execute("ALTER TABLE lapins ADD COLUMN cle_nostr TEXT")
            # Base d'avant l'index : une clé donnée par plusieurs lapins actifs est oubliée de
            # tous ; le sien la redonne dans la journée (PUT /api/v1/nostr).
            cx.execute(
                """UPDATE lapins SET cle_nostr = NULL
                   WHERE revoque_le IS NULL AND cle_nostr IN (
                       SELECT cle_nostr FROM lapins
                       WHERE revoque_le IS NULL AND cle_nostr IS NOT NULL
                       GROUP BY cle_nostr HAVING COUNT(*) > 1)"""
            )
            cx.execute(INDEX_CLE_NOSTR)
            definition = cx.execute(
                "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = 'messages'"
            ).fetchone()[0]
            colonnes = {ligne[1] for ligne in cx.execute("PRAGMA table_info(messages)")}
            if "AUTOINCREMENT" not in definition.upper():
                self._reconstruire_messages(cx, colonnes)
            elif "ton" not in colonnes:
                # Base d'avant les tons : ses messages gardent le ton normal.
                cx.execute("ALTER TABLE messages ADD COLUMN ton TEXT NOT NULL DEFAULT 'normal'")
        finally:
            cx.close()

    @staticmethod
    def _reconstruire_messages(cx: sqlite3.Connection, colonnes: set[str]) -> None:
        """Recrée la table des messages d'une base d'avant AUTOINCREMENT, sans perte.

        Les colonnes que l'ancienne table n'avait pas prennent leur valeur par défaut.
        """
        anciennes = [c.strip() for c in COLONNES_MESSAGES.split(",") if c.strip() in colonnes]
        liste = ", ".join(anciennes)
        nouvelle = SCHEMA[SCHEMA.index("CREATE TABLE IF NOT EXISTS messages") :]
        nouvelle = nouvelle[: nouvelle.index(");") + 2].replace(
            "IF NOT EXISTS messages", "messages_migration"
        )
        cx.executescript(
            f"""BEGIN;
            {nouvelle}
            INSERT INTO messages_migration ({liste}) SELECT {liste} FROM messages;
            DROP TABLE messages;
            ALTER TABLE messages_migration RENAME TO messages;
            COMMIT;"""
        )

    @contextmanager
    def connexion(self) -> Iterator[sqlite3.Connection]:
        cx = sqlite3.connect(self.chemin, timeout=30)
        cx.row_factory = sqlite3.Row
        cx.execute("PRAGMA foreign_keys = ON")
        cx.execute("PRAGMA journal_mode = WAL")
        try:
            with self.verrou, cx:
                yield cx
        finally:
            cx.close()

    def chemin_audio(self, message_id: int) -> Path:
        return self.dossier_audio / f"{message_id}.mp3"

    # ---------- Enrôlement ----------
    def creer_code(self, nom: str | None, validite: timedelta) -> tuple[str, datetime]:
        code = securite.nouveau_code()
        expire = maintenant() + validite
        with self.connexion() as cx:
            cx.execute(
                "INSERT INTO codes (code_hash, nom, cree_le, expire_le) VALUES (?, ?, ?, ?)",
                (securite.empreinte(code), nom, iso(maintenant()), iso(expire)),
            )
        return code, expire

    def enroler(self, code: str, nom: str) -> tuple[Lapin, str]:
        """Échange un code valide contre un lapin et son jeton (une seule fois, atomique)."""
        code_hash = securite.empreinte(securite.normaliser_code(code))
        jeton = securite.nouveau_jeton()
        with self.connexion() as cx:
            ligne = cx.execute(
                "SELECT nom, expire_le, utilise_le FROM codes WHERE code_hash = ?", (code_hash,)
            ).fetchone()
            if (
                ligne is None
                or ligne["utilise_le"] is not None
                or datetime.fromisoformat(ligne["expire_le"]) <= maintenant()
            ):
                raise CodeInvalide
            nom_final = ligne["nom"] or nom
            curseur = cx.execute(
                "INSERT INTO lapins (nom, jeton_hash, cree_le) VALUES (?, ?, ?)",
                (nom_final, securite.empreinte(jeton), iso(maintenant())),
            )
            cx.execute(
                "UPDATE codes SET utilise_le = ?, lapin_id = ? WHERE code_hash = ?",
                (iso(maintenant()), curseur.lastrowid, code_hash),
            )
        return Lapin(curseur.lastrowid, nom_final), jeton

    def lapin_par_jeton(self, jeton: str) -> Lapin | None:
        """Lapin actif correspondant au jeton ; note l'heure du passage."""
        with self.connexion() as cx:
            ligne = cx.execute(
                "SELECT id, nom FROM lapins WHERE jeton_hash = ? AND revoque_le IS NULL",
                (securite.empreinte(jeton),),
            ).fetchone()
            if ligne is None:
                return None
            cx.execute("UPDATE lapins SET vu_le = ? WHERE id = ?", (iso(maintenant()), ligne["id"]))
        return Lapin(ligne["id"], ligne["nom"])

    def lister_lapins(self) -> list[dict]:
        with self.connexion() as cx:
            lignes = cx.execute(
                "SELECT id, nom, cree_le, vu_le, revoque_le FROM lapins ORDER BY id"
            ).fetchall()
        return [dict(ligne) for ligne in lignes]

    def lister_lapins_actifs(self) -> list[dict]:
        """Lapins actifs, pour choisir un destinataire : numéro et nom seulement."""
        with self.connexion() as cx:
            lignes = cx.execute(
                "SELECT id, nom FROM lapins WHERE revoque_le IS NULL ORDER BY nom, id"
            ).fetchall()
        return [dict(ligne) for ligne in lignes]

    def revoquer(self, lapin_id: int) -> bool:
        with self.connexion() as cx:
            curseur = cx.execute(
                "UPDATE lapins SET revoque_le = ? WHERE id = ? AND revoque_le IS NULL",
                (iso(maintenant()), lapin_id),
            )
        return curseur.rowcount == 1

    def enregistrer_cle_nostr(self, lapin_id: int, cle: str) -> None:
        """Note la clé publique Nostr de ce lapin (vérifiée avant), qui remplace l'ancienne.

        CleNostrPrise si un autre lapin actif l'a déjà donnée.
        """
        try:
            with self.connexion() as cx:
                cx.execute("UPDATE lapins SET cle_nostr = ? WHERE id = ?", (cle, lapin_id))
        except sqlite3.IntegrityError:
            raise CleNostrPrise from None

    def cles_a_prevenir(self, message_id: int) -> list[str]:
        """Les clés Nostr des lapins actifs qu'attend ce message prêt : ses destinataires pas
        encore servis, ou, pour une annonce, le lapin qui l'a demandée."""
        with self.connexion() as cx:
            lignes = cx.execute(
                """SELECT DISTINCT l.cle_nostr FROM messages m
                   JOIN lapins l ON l.id = m.expediteur_id
                   WHERE m.id = ? AND m.annonce = 1
                         AND l.revoque_le IS NULL AND l.cle_nostr IS NOT NULL
                   UNION
                   SELECT l.cle_nostr FROM remises r JOIN lapins l ON l.id = r.lapin_id
                   WHERE r.message_id = ? AND r.remis_le IS NULL
                         AND l.revoque_le IS NULL AND l.cle_nostr IS NOT NULL""",
                (message_id, message_id),
            ).fetchall()
        return sorted(ligne[0] for ligne in lignes)

    # ---------- Messages ----------
    @staticmethod
    def _verifier_limites(
        cx: sqlite3.Connection, expediteur_id: int, limites: list[tuple[timedelta, int]]
    ) -> None:
        """LimiteAtteinte si le lapin a déjà demandé `maximum` synthèses sur la `duree`."""
        for duree, maximum in limites:
            nombre = cx.execute(
                "SELECT COUNT(*) FROM messages WHERE expediteur_id = ? AND cree_le >= ?",
                (expediteur_id, iso(maintenant() - duree)),
            ).fetchone()[0]
            if nombre >= maximum:
                raise LimiteAtteinte

    def ajouter_message(
        self,
        texte: str,
        lapins: list[int] | None,
        expediteur_id: int | None = None,
        limites: list[tuple[timedelta, int]] = (),
        ton: Ton = TON_DEFAUT,
    ) -> int:
        """Message pour ces lapins (None : tous les lapins actifs), écrit par un lapin ou non.

        Les limites d'un lapin auteur sont vérifiées dans la même transaction que l'ajout :
        des demandes simultanées ne peuvent pas les dépasser.
        """
        with self.connexion() as cx:
            if expediteur_id is not None:
                self._verifier_limites(cx, expediteur_id, limites)
            actifs = {
                ligne["id"]
                for ligne in cx.execute("SELECT id FROM lapins WHERE revoque_le IS NULL")
            }
            destinataires = actifs if lapins is None else set(lapins)
            inconnus = destinataires - actifs
            if inconnus or not destinataires:
                raise ValueError(f"lapins inconnus ou révoqués : {sorted(inconnus) or 'aucun'}")
            curseur = cx.execute(
                "INSERT INTO messages (texte, cree_le, expediteur_id, ton) VALUES (?, ?, ?, ?)",
                (texte, iso(maintenant()), expediteur_id, ton),
            )
            cx.executemany(
                "INSERT INTO remises (message_id, lapin_id) VALUES (?, ?)",
                [(curseur.lastrowid, lapin_id) for lapin_id in sorted(destinataires)],
            )
        return curseur.lastrowid

    def ajouter_annonce(
        self,
        texte: str,
        lapin_id: int,
        limites: list[tuple[timedelta, int]] = (),
        ton: Ton = TON_DEFAUT,
    ) -> int:
        """Annonce : texte que ce lapin fait synthétiser pour lui seul (jamais remis)."""
        with self.connexion() as cx:
            self._verifier_limites(cx, lapin_id, limites)
            curseur = cx.execute(
                """INSERT INTO messages (texte, cree_le, expediteur_id, annonce, ton)
                   VALUES (?, ?, ?, 1, ?)""",
                (texte, iso(maintenant()), lapin_id, ton),
            )
        return curseur.lastrowid

    def annonce_de(self, annonce_id: int, lapin_id: int) -> dict | None:
        """État d'une annonce de ce lapin (id, statut, erreur, ton), ou None."""
        with self.connexion() as cx:
            ligne = cx.execute(
                """SELECT id, statut, erreur, ton FROM messages
                   WHERE id = ? AND expediteur_id = ? AND annonce = 1""",
                (annonce_id, lapin_id),
            ).fetchone()
        return None if ligne is None else dict(ligne)

    def prendre_a_synthetiser(self) -> tuple[int, str, Ton] | None:
        """Réserve le plus ancien message en attente (statut « synthese ») : id, texte, ton."""
        with self.connexion() as cx:
            ligne = cx.execute(
                "SELECT id, texte, ton FROM messages WHERE statut = 'attente' ORDER BY id LIMIT 1"
            ).fetchone()
            if ligne is None:
                return None
            cx.execute("UPDATE messages SET statut = 'synthese' WHERE id = ?", (ligne["id"],))
        return ligne["id"], ligne["texte"], ligne["ton"]

    def reprendre_interrompus(self) -> None:
        """Au démarrage : une synthèse interrompue (arrêt du serveur) repart en attente."""
        with self.connexion() as cx:
            cx.execute("UPDATE messages SET statut = 'attente' WHERE statut = 'synthese'")

    def marquer_pret(self, message_id: int, duree_s: float) -> None:
        with self.connexion() as cx:
            cx.execute(
                "UPDATE messages SET statut = 'pret', duree_s = ? WHERE id = ?",
                (duree_s, message_id),
            )

    def marquer_erreur(self, message_id: int, erreur: str) -> None:
        with self.connexion() as cx:
            cx.execute(
                "UPDATE messages SET statut = 'erreur', erreur = ? WHERE id = ?",
                (erreur[:500], message_id),
            )

    def messages_pour(self, lapin_id: int) -> list[dict]:
        """Messages prêts et pas encore remis à ce lapin."""
        with self.connexion() as cx:
            lignes = cx.execute(
                """SELECT m.id, m.texte, m.cree_le, m.duree_s, m.ton, e.nom AS de FROM messages m
                   JOIN remises r ON r.message_id = m.id
                   LEFT JOIN lapins e ON e.id = m.expediteur_id
                   WHERE r.lapin_id = ? AND r.remis_le IS NULL AND m.statut = 'pret'
                   ORDER BY m.id""",
                (lapin_id,),
            ).fetchall()
        return [dict(ligne) for ligne in lignes]

    def destine_a(self, message_id: int, lapin_id: int) -> bool:
        with self.connexion() as cx:
            ligne = cx.execute(
                """SELECT 1 FROM remises r JOIN messages m ON m.id = r.message_id
                   WHERE r.message_id = ? AND r.lapin_id = ? AND m.statut = 'pret'""",
                (message_id, lapin_id),
            ).fetchone()
        return ligne is not None

    def marquer_remis(self, message_id: int, lapin_id: int) -> bool:
        with self.connexion() as cx:
            curseur = cx.execute(
                """UPDATE remises SET remis_le = ?
                   WHERE message_id = ? AND lapin_id = ? AND remis_le IS NULL""",
                (iso(maintenant()), message_id, lapin_id),
            )
        return curseur.rowcount == 1

    def lister_messages(self, limite: int = 50) -> list[dict]:
        with self.connexion() as cx:
            lignes = cx.execute(
                """SELECT m.id, m.texte, m.cree_le, m.statut, m.erreur, m.duree_s, m.annonce, m.ton,
                          COUNT(r.lapin_id) AS destinataires,
                          COUNT(r.remis_le) AS remis
                   FROM messages m LEFT JOIN remises r ON r.message_id = m.id
                   GROUP BY m.id ORDER BY m.id DESC LIMIT ?""",
                (limite,),
            ).fetchall()
        return [dict(ligne) for ligne in lignes]

    def purger(self, duree_vie: timedelta) -> int:
        """Supprime les messages plus vieux que duree_vie, et leur fichier audio."""
        limite = iso(maintenant() - duree_vie)
        with self.connexion() as cx:
            ids = [
                ligne["id"]
                for ligne in cx.execute("SELECT id FROM messages WHERE cree_le < ?", (limite,))
            ]
            cx.executemany("DELETE FROM messages WHERE id = ?", [(i,) for i in ids])
        for message_id in ids:
            self.chemin_audio(message_id).unlink(missing_ok=True)
        return len(ids)
