import sqlite3
from datetime import timedelta

import pytest

from nabz_voix.base import Base, CleNostrPrise, CodeInvalide, LimiteAtteinte, texte_valide
from tests.conftest import preparer_audio


def test_enrolement_une_seule_fois(base):
    code, _ = base.creer_code("Lapin de Léa", timedelta(hours=1))
    lapin, jeton = base.enroler(code, "nom saisi")
    assert lapin.nom == "Lapin de Léa"  # le nom prévu par l'administrateur l'emporte
    assert base.lapin_par_jeton(jeton) == lapin
    with pytest.raises(CodeInvalide):
        base.enroler(code, "deuxième essai")


def test_code_expire_ou_inconnu(base):
    code, _ = base.creer_code(None, timedelta(seconds=-1))
    with pytest.raises(CodeInvalide):
        base.enroler(code, "x")
    with pytest.raises(CodeInvalide):
        base.enroler("NABZ-AAAA-BBBB-CCCC", "x")


def test_revocation(base):
    code, _ = base.creer_code(None, timedelta(hours=1))
    lapin, jeton = base.enroler(code, "Lapin")
    assert base.revoquer(lapin.id)
    assert base.lapin_par_jeton(jeton) is None
    assert not base.revoquer(lapin.id)


def test_message_pour_tous_puis_remise(base):
    lapins = [base.enroler(base.creer_code(None, timedelta(hours=1))[0], n)[0] for n in "AB"]
    message_id = base.ajouter_message("Bonjour", None)
    assert base.messages_pour(lapins[0].id) == []  # pas encore synthétisé
    assert base.prendre_a_synthetiser() == (message_id, "Bonjour", "normal")
    assert base.prendre_a_synthetiser() is None  # déjà réservé
    preparer_audio(base, message_id)
    assert [m["id"] for m in base.messages_pour(lapins[0].id)] == [message_id]
    assert base.marquer_remis(message_id, lapins[0].id)
    assert not base.marquer_remis(message_id, lapins[0].id)
    assert base.messages_pour(lapins[0].id) == []
    assert len(base.messages_pour(lapins[1].id)) == 1


def test_message_destinataire_revoque_refuse(base):
    lapin, _ = base.enroler(base.creer_code(None, timedelta(hours=1))[0], "A")
    base.revoquer(lapin.id)
    with pytest.raises(ValueError):
        base.ajouter_message("x", [lapin.id])
    with pytest.raises(ValueError):
        base.ajouter_message("x", None)  # aucun lapin actif


def test_synthese_interrompue_reprise(base):
    base.enroler(base.creer_code(None, timedelta(hours=1))[0], "A")
    message_id = base.ajouter_message("x", None)
    base.prendre_a_synthetiser()
    base.reprendre_interrompus()
    assert base.prendre_a_synthetiser() == (message_id, "x", "normal")


def test_purge(base):
    base.enroler(base.creer_code(None, timedelta(hours=1))[0], "A")
    message_id = base.ajouter_message("x", None)
    preparer_audio(base, message_id)
    assert base.purger(timedelta(days=7)) == 0
    assert base.purger(timedelta(seconds=-1)) == 1
    assert not base.chemin_audio(message_id).exists()


def test_migration_ajoute_l_expediteur(tmp_path):
    import sqlite3

    from nabz_voix.base import Base

    ancienne = sqlite3.connect(tmp_path / "voix.sqlite")
    ancienne.execute(
        "CREATE TABLE messages (id INTEGER PRIMARY KEY, texte TEXT NOT NULL, "
        "cree_le TEXT NOT NULL, statut TEXT NOT NULL DEFAULT 'attente', "
        "erreur TEXT, duree_s REAL)"
    )
    ancienne.commit()
    ancienne.close()
    base = Base(tmp_path)
    with base.connexion() as cx:
        colonnes = {ligne["name"] for ligne in cx.execute("PRAGMA table_info(messages)")}
    assert "expediteur_id" in colonnes


def test_numero_jamais_reutilise_apres_purge(base):
    lapin, _ = base.enroler(base.creer_code(None, timedelta(hours=1))[0], "A")
    premier = base.ajouter_message("bonjour", [lapin.id])
    base.purger(timedelta(seconds=-1))
    assert base.ajouter_message("nouveau", [lapin.id]) > premier
    assert base.ajouter_annonce("annonce", lapin.id) > premier + 1


def test_migration_d_une_base_ancienne(tmp_path):
    """Base d'avant AUTOINCREMENT, expediteur_id et annonce : remises et numéros conservés."""
    cx = sqlite3.connect(tmp_path / "voix.sqlite")
    cx.executescript(
        """CREATE TABLE lapins (id INTEGER PRIMARY KEY, nom TEXT NOT NULL,
               jeton_hash TEXT NOT NULL UNIQUE, cree_le TEXT NOT NULL, vu_le TEXT, revoque_le TEXT);
           CREATE TABLE messages (id INTEGER PRIMARY KEY, texte TEXT NOT NULL,
               cree_le TEXT NOT NULL, statut TEXT NOT NULL DEFAULT 'attente', erreur TEXT,
               duree_s REAL);
           CREATE TABLE remises (message_id INTEGER NOT NULL REFERENCES messages(id)
               ON DELETE CASCADE, lapin_id INTEGER NOT NULL REFERENCES lapins(id)
               ON DELETE CASCADE, remis_le TEXT, PRIMARY KEY (message_id, lapin_id));
           INSERT INTO lapins VALUES (1, 'A', 'h', '2026-11-28T10:00:00+00:00', NULL, NULL);
           INSERT INTO messages (id, texte, cree_le) VALUES (7, 'x', '2026-11-28T10:00:00+00:00');
           INSERT INTO remises VALUES (7, 1, NULL);"""
    )
    cx.close()
    base = Base(tmp_path)
    with base.connexion() as cx:
        assert cx.execute("SELECT COUNT(*) FROM remises").fetchone()[0] == 1
        definition = cx.execute("SELECT sql FROM sqlite_master WHERE name = 'messages'")
        assert "AUTOINCREMENT" in definition.fetchone()[0]
        assert cx.execute("SELECT ton FROM messages WHERE id = 7").fetchone()[0] == "normal"
    base.purger(timedelta(seconds=-1))
    assert base.ajouter_message("nouveau", [1]) == 8


def test_limites_verifiees_avec_l_ajout(base):
    lapin, _ = base.enroler(base.creer_code(None, timedelta(hours=1))[0], "A")
    limites = [(timedelta(hours=1), 2)]
    base.ajouter_annonce("a", lapin.id, limites)
    base.ajouter_message("b", None, expediteur_id=lapin.id, limites=limites)
    with pytest.raises(LimiteAtteinte):
        base.ajouter_annonce("c", lapin.id, limites)


def test_texte_valide():
    assert texte_valide("  bonjour ", 10) == "bonjour"
    for mauvais in ("   ", "x" * 11):
        with pytest.raises(ValueError):
            texte_valide(mauvais, 10)


def test_ton_par_defaut_et_choisi(base):
    lapin, _ = base.enroler(base.creer_code(None, timedelta(hours=1))[0], "A")
    sans_ton = base.ajouter_message("a", [lapin.id])
    enjoue = base.ajouter_message("b", [lapin.id], ton="enjoue")
    annonce = base.ajouter_annonce("c", lapin.id, ton="calme")
    assert base.prendre_a_synthetiser() == (sans_ton, "a", "normal")
    assert base.prendre_a_synthetiser() == (enjoue, "b", "enjoue")
    assert base.prendre_a_synthetiser() == (annonce, "c", "calme")
    assert base.annonce_de(annonce, lapin.id)["ton"] == "calme"
    assert {m["id"]: m["ton"] for m in base.lister_messages()} == {
        sans_ton: "normal",
        enjoue: "enjoue",
        annonce: "calme",
    }


def test_migration_ajoute_le_ton_sans_perte(tmp_path):
    """Base de la version précédente (AUTOINCREMENT, sans ton) : messages et remises gardés."""
    cx = sqlite3.connect(tmp_path / "voix.sqlite")
    cx.executescript(
        """CREATE TABLE lapins (id INTEGER PRIMARY KEY, nom TEXT NOT NULL,
               jeton_hash TEXT NOT NULL UNIQUE, cree_le TEXT NOT NULL, vu_le TEXT, revoque_le TEXT);
           CREATE TABLE messages (id INTEGER PRIMARY KEY AUTOINCREMENT, texte TEXT NOT NULL,
               cree_le TEXT NOT NULL, statut TEXT NOT NULL DEFAULT 'attente', erreur TEXT,
               duree_s REAL, expediteur_id INTEGER REFERENCES lapins(id),
               annonce INTEGER NOT NULL DEFAULT 0);
           CREATE TABLE remises (message_id INTEGER NOT NULL REFERENCES messages(id)
               ON DELETE CASCADE, lapin_id INTEGER NOT NULL REFERENCES lapins(id)
               ON DELETE CASCADE, remis_le TEXT, PRIMARY KEY (message_id, lapin_id));
           INSERT INTO lapins VALUES (1, 'A', 'h', '2026-11-28T10:00:00+00:00', NULL, NULL);
           INSERT INTO messages (id, texte, cree_le, statut, duree_s)
               VALUES (7, 'x', '2026-11-28T10:00:00+00:00', 'pret', 1.0);
           INSERT INTO remises VALUES (7, 1, NULL);"""
    )
    cx.close()
    base = Base(tmp_path)
    with base.connexion() as cx:
        colonnes = {ligne["name"]: ligne for ligne in cx.execute("PRAGMA table_info(messages)")}
    assert colonnes["ton"]["notnull"] == 1 and colonnes["ton"]["dflt_value"] == "'normal'"
    assert [(m["id"], m["texte"], m["ton"]) for m in base.messages_pour(1)] == [(7, "x", "normal")]
    Base(tmp_path)  # un second démarrage ne migre plus rien
    assert base.ajouter_message("nouveau", [1], ton="calme") == 8


def test_migration_ajoute_la_cle_nostr_sans_perte(tmp_path):
    """Base d'avant la sonnette : la colonne cle_nostr apparaît, vide, le lapin reste actif."""
    cx = sqlite3.connect(tmp_path / "voix.sqlite")
    cx.executescript(
        """CREATE TABLE lapins (id INTEGER PRIMARY KEY, nom TEXT NOT NULL,
               jeton_hash TEXT NOT NULL UNIQUE, cree_le TEXT NOT NULL, vu_le TEXT, revoque_le TEXT);
           INSERT INTO lapins VALUES (1, 'A', 'h', '2026-11-28T10:00:00+00:00', NULL, NULL);"""
    )
    cx.close()
    base = Base(tmp_path)
    message_id = base.ajouter_message("x", None)
    assert base.cles_a_prevenir(message_id) == []
    base.enregistrer_cle_nostr(1, "ab" * 32)
    Base(tmp_path)  # un second démarrage ne migre plus rien
    assert base.cles_a_prevenir(message_id) == ["ab" * 32]
    assert [lapin["nom"] for lapin in base.lister_lapins_actifs()] == ["A"]


def test_migration_une_cle_nostr_par_lapin_actif(tmp_path):
    """Base d'avant l'index unique : une clé donnée par deux lapins actifs est oubliée des
    deux (le sien la redonne), une clé unique ou d'un lapin révoqué est gardée."""
    cx = sqlite3.connect(tmp_path / "voix.sqlite")
    cx.executescript(
        """CREATE TABLE lapins (id INTEGER PRIMARY KEY, nom TEXT NOT NULL,
               jeton_hash TEXT NOT NULL UNIQUE, cree_le TEXT NOT NULL, vu_le TEXT,
               revoque_le TEXT, cle_nostr TEXT);
           INSERT INTO lapins VALUES (1, 'A', 'h1', '2026-11-28T10:00:00+00:00', NULL, NULL,
               'aa' || substr(hex(zeroblob(31)), 1, 62));
           INSERT INTO lapins VALUES (2, 'B', 'h2', '2026-11-28T10:00:00+00:00', NULL, NULL,
               'aa' || substr(hex(zeroblob(31)), 1, 62));
           INSERT INTO lapins VALUES (3, 'C', 'h3', '2026-11-28T10:00:00+00:00', NULL,
               '2026-11-29T10:00:00+00:00', 'bb' || substr(hex(zeroblob(31)), 1, 62));
           INSERT INTO lapins VALUES (4, 'D', 'h4', '2026-11-28T10:00:00+00:00', NULL, NULL,
               'bb' || substr(hex(zeroblob(31)), 1, 62));"""
    )
    cx.close()
    base = Base(tmp_path)
    with base.connexion() as cx:
        cles = dict(cx.execute("SELECT id, cle_nostr FROM lapins").fetchall())
    assert cles == {1: None, 2: None, 3: "bb" + "0" * 62, 4: "bb" + "0" * 62}
    base.enregistrer_cle_nostr(1, "aa" + "0" * 62)
    with pytest.raises(CleNostrPrise):
        base.enregistrer_cle_nostr(2, "aa" + "0" * 62)
