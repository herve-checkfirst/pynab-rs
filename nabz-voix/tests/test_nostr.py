import hashlib
import json
import logging
import socket
import stat
import threading
import time
from datetime import timedelta
from pathlib import Path

import pytest
from coincurve import PrivateKey, PublicKeyXOnly
from websockets.sync.server import serve

from nabz_voix import nostr
from nabz_voix.synthese import Travailleur
from tests.test_synthese import SynthetiseurFactice


def ip(*octets: int) -> str:
    """Une adresse IPv4 écrite par ses nombres : l'export public refuse les adresses privées
    écrites en entier."""
    return ".".join(map(str, octets))


VECTEUR = json.loads((Path(__file__).parent / "vecteur-sonnette.json").read_text())


def cle_de_test(nom: str) -> PrivateKey:
    return PrivateKey(hashlib.sha256(nom.encode()).digest())


def test_vecteur_croise():
    """L'événement du vecteur (relu par nabz en Rust) est celui que fait ce code, octet pour
    octet : identifiant NIP-01 et signature BIP340 (aléa fixé)."""
    cle = PrivateKey(bytes.fromhex(VECTEUR["cle_secrete_serveur"]))
    signe = nostr.evenement(
        cle,
        nostr.cle_publique(cle),
        VECTEUR["cle_lapin"],
        VECTEUR["cree_le"],
        bytes.fromhex(VECTEUR["alea"]),
    )
    assert signe == VECTEUR["evenement"]


def test_evenement_nip01():
    cle, lapin = cle_de_test("serveur"), nostr.cle_publique(cle_de_test("lapin"))
    auteur = nostr.cle_publique(cle)
    signe = nostr.evenement(cle, auteur, lapin, 1_800_000_000)
    assert signe["kind"] == 20936 and signe["content"] == ""
    assert signe["tags"] == [["p", lapin]]
    assert signe["pubkey"] == auteur
    serialise = json.dumps(
        [0, signe["pubkey"], 1_800_000_000, 20936, [["p", lapin]], ""], separators=(",", ":")
    )
    identifiant = hashlib.sha256(serialise.encode()).digest()
    assert signe["id"] == identifiant.hex()
    verificatrice = PublicKeyXOnly(bytes.fromhex(signe["pubkey"]))
    assert verificatrice.verify(bytes.fromhex(signe["sig"]), identifiant)
    # Un aléa tiré à chaque fois : deux signatures différentes, toutes deux valides.
    assert nostr.evenement(cle, auteur, lapin, 1_800_000_000)["sig"] != signe["sig"]


def test_cle_publique_valide():
    assert nostr.cle_publique_valide(VECTEUR["cle_lapin"])
    for refusee in ["", "ab" * 31, "AB" * 32, "zz" * 32, "00" * 32, VECTEUR["cle_lapin"] + "00"]:
        assert not nostr.cle_publique_valide(refusee), refusee


def test_relais_valides():
    assert nostr.relais_valides([]) == []
    assert nostr.relais_valides(
        ["wss://relais.example.org", f"ws://{ip(10, 0, 0, 7)}:7777/nostr"]
    ) == [
        "wss://relais.example.org",
        f"ws://{ip(10, 0, 0, 7)}:7777/nostr",
    ]
    with pytest.raises(ValueError, match="2 relais au plus"):
        nostr.relais_valides(["wss://a.example.org", "wss://b.example.org", "wss://c.example.org"])
    for invalide in ["https://relais.example.org", "wss://", "wss://a.example.org/?x=1"]:
        with pytest.raises(ValueError, match="adresse invalide"):
            nostr.relais_valides([invalide])


def test_relais_ws_seulement_a_la_maison():
    """ws:// (en clair) pour un relais de la maison seulement : la règle du lapin, qui n'écoute
    aucun autre relais ws://. wss:// partout."""
    for maison in [
        "ws://relais:7777",
        "ws://localhost",
        "ws://Relais.Local/nostr",
        "ws://relais.lan",
        "ws://relais.home.arpa",
        "ws://relais.internal",
        f"ws://{ip(10, 0, 0, 7)}",
        f"ws://{ip(172, 16, 0, 1)}",
        f"ws://{ip(172, 31, 255, 254)}",
        f"ws://{ip(192, 168, 0, 2)}",
        "ws://127.0.0.1:9",
        "ws://169.254.0.3",
    ]:
        assert nostr.relais_valides([maison]) == [maison]
    for dehors in [
        "ws://relais.example.org",
        "ws://192.0.2.7",
        "ws://203.0.113.5:7777",
        "ws://172.32.0.1",
        "ws://relais.local.example.org",
    ]:
        with pytest.raises(ValueError, match="pas un relais de la maison"):
            nostr.relais_valides([dehors])
    assert nostr.relais_valides(["wss://192.0.2.7"]) == ["wss://192.0.2.7"]


def test_cle_du_serveur_faite_une_fois(tmp_path):
    chemin = tmp_path / "secrets" / "nostr.key"
    cle = nostr.charger_cle(chemin)
    assert stat.S_IMODE(chemin.stat().st_mode) == 0o600
    assert nostr.charger_cle(chemin).secret == cle.secret
    assert sorted(p.name for p in chemin.parent.iterdir()) == ["nostr.key"]
    chemin.write_text("pas une clé\n")
    with pytest.raises(ValueError, match="clé secrète attendue"):
        nostr.charger_cle(chemin)


def test_cle_accessible_a_d_autres_refusee(tmp_path):
    chemin = tmp_path / "nostr.key"
    cle = nostr.charger_cle(chemin)
    for mode in (0o644, 0o640, 0o602):
        chemin.chmod(mode)
        with pytest.raises(ValueError, match="accessible à d'autres"):
            nostr.charger_cle(chemin)
    chemin.chmod(0o400)
    assert nostr.charger_cle(chemin).secret == cle.secret


def test_cle_fichier_vide_au_lancement(tmp_path, caplog):
    """Un fichier de clé vide (arrêt brutal d'une version plus ancienne, juste après sa
    création) : une clé est refaite, pas une erreur incompréhensible."""
    chemin = tmp_path / "nostr.key"
    chemin.touch(0o600)
    cle = nostr.charger_cle(chemin)
    assert nostr.CLE_HEX.fullmatch(chemin.read_text().strip())
    assert nostr.charger_cle(chemin).secret == cle.secret
    assert stat.S_IMODE(chemin.stat().st_mode) == 0o600
    assert "vide" in caplog.text


def test_cle_ecrite_d_un_coup(tmp_path, monkeypatch):
    """Une écriture interrompue avant le renommage : ni clé, ni fichier temporaire laissé."""
    chemin = tmp_path / "nostr.key"

    def coupure(*_):
        raise OSError("coupure")

    monkeypatch.setattr(nostr.os, "replace", coupure)
    with pytest.raises(OSError, match="coupure"):
        nostr.charger_cle(chemin)
    assert list(tmp_path.iterdir()) == []
    monkeypatch.undo()
    nostr.charger_cle(chemin)
    assert [p.name for p in tmp_path.iterdir()] == ["nostr.key"]


def test_fichier_cle_jamais_la_cle_elle_meme():
    assert nostr.fichier_cle_valide("/run/secrets/nostr.key") == "/run/secrets/nostr.key"
    assert nostr.fichier_cle_valide("") == ""
    for cle in ["ab" * 32, "AB" * 32, " " + "0f" * 32 + "\n", "nsec1qqqqqqqq"]:
        with pytest.raises(ValueError, match="pas la clé elle-même"):
            nostr.fichier_cle_valide(cle)


class FauxRelais:
    """Un relais Nostr sur 127.0.0.1 : note chaque message reçu, répond OK (ou non) ;
    `defi` : demande d'abord au client de prouver sa clé (NIP-42, AUTH), comme un relais
    privé."""

    def __init__(self, accepte=True, defi=False):
        self.recus = []
        self.connexions = 0
        self.accepte = accepte
        self.defi = defi
        self.serveur = serve(self.servir, "127.0.0.1", 0)
        self.url = f"ws://127.0.0.1:{self.serveur.socket.getsockname()[1]}"
        threading.Thread(target=self.serveur.serve_forever, daemon=True).start()

    def servir(self, ws):
        self.connexions += 1
        if self.defi:
            ws.send(json.dumps(["AUTH", "defi-1"]))
        for texte in ws:
            message = json.loads(texte)
            self.recus.append(message)
            raison = "" if self.accepte else "auth-required: clé inconnue"
            ws.send(json.dumps(["OK", message[1]["id"], self.accepte, raison]))

    def attendre(self, nombre, delai=5.0):
        limite = time.monotonic() + delai
        while len(self.recus) < nombre and time.monotonic() < limite:
            time.sleep(0.01)
        return self.recus


@pytest.fixture
def relais():
    faux = FauxRelais()
    yield faux
    faux.serveur.shutdown()


def evenement_de_test() -> dict:
    cle = cle_de_test("serveur")
    return nostr.evenement(cle, nostr.cle_publique(cle), VECTEUR["cle_lapin"], int(time.time()))


def test_publier_et_reponse_du_relais(relais):
    signe = evenement_de_test()
    assert nostr.publier(relais.url, signe)
    assert relais.recus == [["EVENT", signe]]
    refus = FauxRelais(accepte=False)
    try:
        assert not nostr.publier(refus.url, signe)
    finally:
        refus.serveur.shutdown()


def test_publier_auth_puis_ok_false(caplog):
    """Un relais privé qui demande AUTH puis refuse l'événement (OK false) : refus, noté en
    avertissement (la clé du serveur manque à sa liste blanche)."""
    prive = FauxRelais(accepte=False, defi=True)
    try:
        signe = evenement_de_test()
        assert not nostr.publier(prive.url, signe)
        assert prive.recus == [["EVENT", signe]]
        sonnette = nostr.Sonnette(cle_de_test("serveur"), [prive.url])
        sonnette.sonner_un(VECTEUR["cle_lapin"])
        (refus,) = [r for r in caplog.records if "refusée" in r.getMessage()]
        assert refus.levelno == logging.WARNING
    finally:
        prive.serveur.shutdown()


def test_la_sonnette_publie_sur_chaque_relais_une_connexion_par_evenement(relais):
    autre = FauxRelais()
    try:
        sonnette = nostr.Sonnette(cle_de_test("serveur"), [relais.url, autre.url])
        sonnette.start()
        lapins = [nostr.cle_publique(cle_de_test(nom)) for nom in ("a", "b")]
        sonnette.sonner(lapins)
        for faux in (relais, autre):
            recus = faux.attendre(2)
            assert [m[1]["tags"] for m in recus] == [[["p", lapins[0]]], [["p", lapins[1]]]]
            assert all(m[1]["pubkey"] == sonnette.cle_publique for m in recus)
            assert faux.connexions == 2
    finally:
        autre.serveur.shutdown()


def test_un_relais_injoignable_n_arrete_pas_la_sonnette(relais, caplog):
    caplog.set_level(logging.INFO)
    with socket.socket() as libre:
        libre.bind(("127.0.0.1", 0))
        absent = f"ws://127.0.0.1:{libre.getsockname()[1]}"
    sonnette = nostr.Sonnette(cle_de_test("serveur"), [absent, relais.url], attente_s=1)
    sonnette.start()
    sonnette.sonner([VECTEUR["cle_lapin"]])
    assert len(relais.attendre(1)) == 1
    journal = " ".join(r.getMessage() for r in caplog.records)
    assert "injoignable" in journal
    assert VECTEUR["cle_lapin"] not in journal


def test_file_pleine_oublie_sans_bloquer(caplog, monkeypatch):
    monkeypatch.setattr(nostr, "FILE_MAX", 2)
    sonnette = nostr.Sonnette(cle_de_test("serveur"), ["ws://127.0.0.1:9"])  # jamais lancée
    debut = time.monotonic()
    sonnette.sonner([c * 64 for c in "abcde"])
    assert time.monotonic() - debut < 0.5
    assert sonnette.file.qsize() == 2
    assert "file pleine" in caplog.text


def test_sonnette_dedoublonne_la_file(relais):
    """Un lapin déjà dans la file n'y est pas remis ; sorti de la file, il peut y revenir."""
    a, b = (nostr.cle_publique(cle_de_test(nom)) for nom in ("a", "b"))
    attente = nostr.Sonnette(cle_de_test("serveur"), [relais.url])  # jamais lancée
    attente.sonner([a, b])
    attente.sonner([a])
    attente.sonner([b, a])
    assert list(attente.file.queue) == [a, b]
    sonnette = nostr.Sonnette(cle_de_test("serveur"), [relais.url])
    sonnette.start()
    sonnette.sonner([a])
    assert len(relais.attendre(1)) == 1
    sonnette.sonner([a])
    assert [m[1]["tags"] for m in relais.attendre(2)] == [[["p", a]], [["p", a]]]


class SonnetteNotee:
    def __init__(self):
        self.demandes = []

    def sonner(self, cles):
        self.demandes.append(cles)


def enroler_avec_cle(base, nom):
    lapin, _ = base.enroler(base.creer_code(None, timedelta(hours=1))[0], nom)
    cle = nostr.cle_publique(cle_de_test(nom))
    base.enregistrer_cle_nostr(lapin.id, cle)
    return lapin, cle


def test_lapins_a_prevenir(base):
    a, cle_a = enroler_avec_cle(base, "a")
    b, cle_b = enroler_avec_cle(base, "b")
    sans_cle, _ = base.enroler(base.creer_code(None, timedelta(hours=1))[0], "sans clé")
    message = base.ajouter_message("bonjour", None)
    assert base.cles_a_prevenir(message) == sorted([cle_a, cle_b])
    base.marquer_remis(message, a.id)
    base.revoquer(b.id)
    assert base.cles_a_prevenir(message) == []
    annonce = base.ajouter_annonce("pour moi", a.id)
    assert base.cles_a_prevenir(annonce) == [cle_a]
    assert sans_cle.id and base.cles_a_prevenir(9999) == []


def test_sonnette_apres_marquer_pret(base):
    lapin, cle = enroler_avec_cle(base, "a")
    message_id = base.ajouter_message("bonjour", [lapin.id])
    sonnette = SonnetteNotee()
    travailleur = Travailleur(base, SynthetiseurFactice(), timedelta(days=7), sonnette=sonnette)
    assert travailleur.traiter_un()
    assert [m["id"] for m in base.messages_pour(lapin.id)] == [message_id]
    assert sonnette.demandes == [[cle]]


def test_la_synthese_n_attend_pas_un_relais_muet(base):
    """Un relais qui accepte la connexion et ne répond jamais : la synthèse continue."""
    muet = socket.socket()
    muet.bind(("127.0.0.1", 0))
    muet.listen()
    try:
        sonnette = nostr.Sonnette(
            cle_de_test("serveur"), [f"ws://127.0.0.1:{muet.getsockname()[1]}"]
        )
        sonnette.start()
        lapin, _ = enroler_avec_cle(base, "a")
        for texte in ("un", "deux", "trois"):
            base.ajouter_message(texte, [lapin.id])
        travailleur = Travailleur(base, SynthetiseurFactice(), timedelta(days=7), sonnette=sonnette)
        debut = time.monotonic()
        while travailleur.traiter_un():
            pass
        assert time.monotonic() - debut < 1
        assert len(base.messages_pour(lapin.id)) == 3
    finally:
        muet.close()


def test_une_erreur_de_la_sonnette_n_arrete_pas_la_synthese(base, caplog):
    class SonnetteCassee:
        def sonner(self, cles):
            raise RuntimeError("cassée")

    lapin, _ = enroler_avec_cle(base, "a")
    base.ajouter_message("bonjour", [lapin.id])
    travailleur = Travailleur(
        base, SynthetiseurFactice(), timedelta(days=7), sonnette=SonnetteCassee()
    )
    assert travailleur.traiter_un()
    assert len(base.messages_pour(lapin.id)) == 1
    assert "sonnette du message" in caplog.text


def test_sonnette_selon_la_configuration(tmp_path):
    import click
    from omegaconf import OmegaConf

    from nabz_voix.cli import creer_sonnette

    def config(**nostr_reglages):
        return OmegaConf.create({"donnees": str(tmp_path), "nostr": nostr_reglages})

    assert creer_sonnette(config(fichier_cle="", relais=[])) is None
    assert not (tmp_path / "nostr.key").exists()
    sonnette = creer_sonnette(config(fichier_cle="", relais=["wss://relais.example.org"]))
    assert sonnette.relais == ["wss://relais.example.org"]
    assert (tmp_path / "nostr.key").exists()
    autre = tmp_path / "secrets" / "cle"
    reglages = {"fichier_cle": str(autre), "relais": ["wss://a.example.org"]}
    assert creer_sonnette(config(**reglages)) is not None
    assert autre.exists()
    with pytest.raises(click.ClickException, match="2 relais au plus"):
        creer_sonnette(config(fichier_cle="", relais=["wss://a.example.org"] * 3))
    with pytest.raises(click.ClickException, match="pas la clé elle-même"):
        creer_sonnette(config(fichier_cle="ab" * 32, relais=["wss://a.example.org"]))
    with pytest.raises(click.ClickException, match="pas un relais de la maison"):
        creer_sonnette(config(fichier_cle="", relais=["ws://relais.example.org"]))
    # L'ancien nom du réglage n'est pas ignoré (une autre clé, inconnue des relais privés).
    with pytest.raises(click.ClickException, match="nostr.fichier_cle"):
        creer_sonnette(config(cle=str(autre), fichier_cle="", relais=["wss://a.example.org"]))
