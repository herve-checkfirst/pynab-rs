import pytest
from coincurve import PrivateKey
from fastapi.testclient import TestClient

from nabz_voix import securite
from nabz_voix.api import creer_app_publique
from nabz_voix.nostr import Sonnette
from tests.conftest import preparer_audio


def enroler(public, admin, nom="Lapin"):
    code = admin.post("/admin/codes", json={}).json()["code"]
    reponse = public.post("/api/v1/enrolement", json={"code": code, "nom": nom})
    assert reponse.status_code == 200
    return reponse.json()


def test_sante_sans_jeton(public):
    assert public.get("/api/v1/sante").json() == {"ok": True}


def test_pas_de_documentation_publique(public):
    assert public.get("/docs").status_code == 404
    assert public.get("/openapi.json").status_code == 404


def test_admin_exige_son_jeton(admin):
    assert admin.get("/admin/lapins", headers={"Authorization": "Bearer faux"}).status_code == 401
    assert admin.get("/admin/lapins", headers={"Authorization": ""}).status_code == 401


def test_enrolement_et_limitation(public, admin):
    lapin = enroler(public, admin, "Lapin de Tom")
    assert lapin["nom"] == "Lapin de Tom" and lapin["jeton"].startswith("nbz_")
    for _ in range(3):
        refus = public.post("/api/v1/enrolement", json={"code": "NABZ-AAAA-BBBB-CCCC", "nom": "x"})
        assert refus.status_code == 403
    bloque = public.post("/api/v1/enrolement", json={"code": "NABZ-AAAA-BBBB-CCCC", "nom": "x"})
    assert bloque.status_code == 429


def test_parcours_message(public, admin, base):
    lapin = enroler(public, admin)
    entetes = {"Authorization": f"Bearer {lapin['jeton']}"}
    message_id = admin.post("/admin/messages", json={"texte": "Bonne nuit !"}).json()["id"]
    assert public.get("/api/v1/messages", headers=entetes).json()["messages"] == []
    base.prendre_a_synthetiser()
    preparer_audio(base, message_id)
    messages = public.get("/api/v1/messages", headers=entetes).json()["messages"]
    assert [m["texte"] for m in messages] == ["Bonne nuit !"]
    audio = public.get(messages[0]["audio"], headers=entetes)
    assert audio.status_code == 200 and audio.headers["content-type"] == "audio/mpeg"
    assert public.post(f"/api/v1/messages/{message_id}/remis", headers=entetes).status_code == 200
    assert public.get("/api/v1/messages", headers=entetes).json()["messages"] == []


def test_un_lapin_ne_lit_pas_les_messages_d_un_autre(public, admin, base):
    a, b = enroler(public, admin, "A"), enroler(public, admin, "B")
    message_id = admin.post(
        "/admin/messages", json={"texte": "pour A", "lapins": [a["lapin_id"]]}
    ).json()["id"]
    base.prendre_a_synthetiser()
    preparer_audio(base, message_id)
    entetes_b = {"Authorization": f"Bearer {b['jeton']}"}
    assert public.get(f"/api/v1/messages/{message_id}/audio", headers=entetes_b).status_code == 404
    assert public.post(f"/api/v1/messages/{message_id}/remis", headers=entetes_b).status_code == 404


def test_jeton_revoque(public, admin):
    lapin = enroler(public, admin)
    admin.post(f"/admin/lapins/{lapin['lapin_id']}/revoquer")
    entetes = {"Authorization": f"Bearer {lapin['jeton']}"}
    assert public.get("/api/v1/messages", headers=entetes).status_code == 401


def test_message_trop_long(admin, public):
    enroler(public, admin)
    assert admin.post("/admin/messages", json={"texte": "x" * 301}).status_code == 422


def test_un_lapin_ecrit_a_un_autre(public, admin, base):
    a, b = enroler(public, admin, "Papa"), enroler(public, admin, "Léa")
    entetes_a = {"Authorization": f"Bearer {a['jeton']}"}
    entetes_b = {"Authorization": f"Bearer {b['jeton']}"}
    noms = [
        lapin["nom"] for lapin in public.get("/api/v1/lapins", headers=entetes_a).json()["lapins"]
    ]
    assert noms == ["Léa", "Papa"]
    reponse = public.post(
        "/api/v1/messages", headers=entetes_a, json={"texte": "Bisous !", "lapins": [b["lapin_id"]]}
    )
    message_id = reponse.json()["id"]
    base.prendre_a_synthetiser()
    preparer_audio(base, message_id)
    recus = public.get("/api/v1/messages", headers=entetes_b).json()["messages"]
    assert [(m["texte"], m["de"]) for m in recus] == [("Bisous !", "Papa")]
    assert public.get("/api/v1/messages", headers=entetes_a).json()["messages"] == []


def test_ecrire_exige_un_jeton_et_un_texte_valide(public, admin):
    a = enroler(public, admin)
    assert public.post("/api/v1/messages", json={"texte": "x"}).status_code == 401
    entetes = {"Authorization": f"Bearer {a['jeton']}"}
    assert public.post("/api/v1/messages", headers=entetes, json={"texte": "  "}).status_code == 422
    assert (
        public.post("/api/v1/messages", headers=entetes, json={"texte": "x" * 301}).status_code
        == 422
    )
    revoque = public.post("/api/v1/messages", headers=entetes, json={"texte": "x", "lapins": [999]})
    assert revoque.status_code == 422


def test_limite_d_envoi_par_heure(public, admin):
    a = enroler(public, admin)
    entetes = {"Authorization": f"Bearer {a['jeton']}"}
    for _ in range(3):
        assert (
            public.post("/api/v1/messages", headers=entetes, json={"texte": "x"}).status_code == 200
        )
    assert public.post("/api/v1/messages", headers=entetes, json={"texte": "x"}).status_code == 429


def test_lapins_exige_un_jeton(public):
    assert public.get("/api/v1/lapins").status_code == 401


def test_parcours_annonce(public, admin, base):
    lapin = enroler(public, admin)
    entetes = {"Authorization": f"Bearer {lapin['jeton']}"}
    annonce_id = public.post(
        "/api/v1/annonces", json={"texte": "Joyeux anniversaire Tom !"}, headers=entetes
    ).json()["id"]
    assert (
        public.get(f"/api/v1/annonces/{annonce_id}", headers=entetes).json()["statut"] == "attente"
    )
    assert public.get(f"/api/v1/annonces/{annonce_id}/audio", headers=entetes).status_code == 404
    base.prendre_a_synthetiser()
    preparer_audio(base, annonce_id)
    etat = public.get(f"/api/v1/annonces/{annonce_id}", headers=entetes).json()
    assert etat["statut"] == "pret"
    audio = public.get(etat["audio"], headers=entetes)
    assert audio.status_code == 200 and audio.headers["content-type"] == "audio/mpeg"
    # Une annonce n'est jamais remise comme un message.
    assert public.get("/api/v1/messages", headers=entetes).json()["messages"] == []


def test_une_annonce_reste_privee(public, admin, base):
    a, b = enroler(public, admin, "A"), enroler(public, admin, "B")
    annonce_id = public.post(
        "/api/v1/annonces",
        json={"texte": "secret"},
        headers={"Authorization": f"Bearer {a['jeton']}"},
    ).json()["id"]
    base.prendre_a_synthetiser()
    preparer_audio(base, annonce_id)
    entetes_b = {"Authorization": f"Bearer {b['jeton']}"}
    assert public.get(f"/api/v1/annonces/{annonce_id}", headers=entetes_b).status_code == 404
    assert public.get(f"/api/v1/annonces/{annonce_id}/audio", headers=entetes_b).status_code == 404
    assert public.get(f"/api/v1/messages/{annonce_id}/audio", headers=entetes_b).status_code == 404


def test_annonces_et_messages_partagent_la_limite(public, admin):
    lapin = enroler(public, admin)
    entetes = {"Authorization": f"Bearer {lapin['jeton']}"}
    for _ in range(2):
        assert (
            public.post("/api/v1/annonces", json={"texte": "x"}, headers=entetes).status_code == 200
        )
    assert public.post("/api/v1/messages", json={"texte": "y"}, headers=entetes).status_code == 200
    assert public.post("/api/v1/annonces", json={"texte": "z"}, headers=entetes).status_code == 429


def test_annonce_sans_jeton_ou_trop_longue(public, admin):
    assert public.post("/api/v1/annonces", json={"texte": "x"}).status_code == 401
    lapin = enroler(public, admin)
    entetes = {"Authorization": f"Bearer {lapin['jeton']}"}
    assert (
        public.post("/api/v1/annonces", json={"texte": "x" * 301}, headers=entetes).status_code
        == 422
    )


def test_limite_tient_sous_requetes_simultanees(public, admin):
    import threading

    lapin = enroler(public, admin)
    entetes = {"Authorization": f"Bearer {lapin['jeton']}"}
    barriere = threading.Barrier(10)
    codes = []

    def poster():
        barriere.wait()
        codes.append(
            public.post("/api/v1/annonces", json={"texte": "x"}, headers=entetes).status_code
        )

    fils = [threading.Thread(target=poster) for _ in range(10)]
    for fil in fils:
        fil.start()
    for fil in fils:
        fil.join()
    assert codes.count(200) == 3 and codes.count(429) == 7


def test_nom_fait_d_espaces_refuse(public, admin):
    code = admin.post("/admin/codes", json={}).json()["code"]
    reponse = public.post("/api/v1/enrolement", json={"code": code, "nom": "   "})
    assert reponse.status_code == 422


def test_corps_trop_gros_refuse_sans_jeton(public):
    reponse = public.post(
        "/api/v1/messages",
        content=b'{"texte": "' + b"x" * 20000 + b'"}',
        headers={"Content-Type": "application/json"},
    )
    assert reponse.status_code == 413


def test_sante_signale_une_synthese_en_panne(base, config):
    from fastapi.testclient import TestClient

    from nabz_voix import securite
    from nabz_voix.api import creer_app_publique

    app = creer_app_publique(base, securite.LimiteurEssais(3, 900), config, lambda: False)
    assert TestClient(app).get("/api/v1/sante").status_code == 503


def test_erreur_de_synthese_generique_pour_le_lapin(public, admin, base):
    lapin = enroler(public, admin)
    entetes = {"Authorization": f"Bearer {lapin['jeton']}"}
    annonce_id = public.post("/api/v1/annonces", json={"texte": "x"}, headers=entetes).json()["id"]
    base.marquer_erreur(annonce_id, "RuntimeError: /voix/fr_FR-siwis-medium.onnx introuvable")
    etat = public.get(f"/api/v1/annonces/{annonce_id}", headers=entetes).json()
    assert etat["statut"] == "erreur" and "/modeles" not in etat["erreur"]


def test_admin_enveloppe_ses_listes(admin):
    assert "lapins" in admin.get("/admin/lapins").json()
    assert "messages" in admin.get("/admin/messages").json()


def test_ton_absent_vaut_normal(public, admin, base):
    lapin = enroler(public, admin)
    entetes = {"Authorization": f"Bearer {lapin['jeton']}"}
    message_id = admin.post("/admin/messages", json={"texte": "Bonne nuit !"}).json()["id"]
    annonce_id = public.post("/api/v1/annonces", json={"texte": "x"}, headers=entetes).json()["id"]
    for identifiant in (message_id, annonce_id):
        base.prendre_a_synthetiser()
        preparer_audio(base, identifiant)
    assert [
        m["ton"] for m in public.get("/api/v1/messages", headers=entetes).json()["messages"]
    ] == ["normal"]
    assert public.get(f"/api/v1/annonces/{annonce_id}", headers=entetes).json()["ton"] == "normal"
    assert {m["ton"] for m in admin.get("/admin/messages").json()["messages"]} == {"normal"}


def test_ton_choisi(public, admin, base):
    a, b = enroler(public, admin, "A"), enroler(public, admin, "B")
    entetes_a = {"Authorization": f"Bearer {a['jeton']}"}
    entetes_b = {"Authorization": f"Bearer {b['jeton']}"}
    envoi = {"texte": "Youpi !", "lapins": [b["lapin_id"]], "ton": "enjoue"}
    message_id = public.post("/api/v1/messages", headers=entetes_a, json=envoi).json()["id"]
    annonce_id = public.post(
        "/api/v1/annonces", json={"texte": "Chut", "ton": "calme"}, headers=entetes_a
    ).json()["id"]
    admin_id = admin.post("/admin/messages", json={"texte": "Dodo", "ton": "calme"}).json()["id"]
    assert [base.prendre_a_synthetiser()[2] for _ in range(3)] == ["enjoue", "calme", "calme"]
    for identifiant in (message_id, annonce_id, admin_id):
        preparer_audio(base, identifiant)
    recus = public.get("/api/v1/messages", headers=entetes_b).json()["messages"]
    assert [(m["texte"], m["ton"]) for m in recus] == [("Youpi !", "enjoue"), ("Dodo", "calme")]
    assert public.get(f"/api/v1/annonces/{annonce_id}", headers=entetes_a).json()["ton"] == "calme"


def test_ton_inconnu_refuse(public, admin, base):
    lapin = enroler(public, admin)
    entetes = {"Authorization": f"Bearer {lapin['jeton']}"}
    for client, chemin, autres in (
        (public, "/api/v1/messages", {"headers": entetes}),
        (public, "/api/v1/annonces", {"headers": entetes}),
        (admin, "/admin/messages", {}),
    ):
        for ton in ("joyeux", "Normal", "", None, 1):
            reponse = client.post(chemin, json={"texte": "x", "ton": ton}, **autres)
            assert reponse.status_code == 422, (chemin, ton)
            (erreur,) = reponse.json()["detail"]
            assert erreur["loc"] == ["body", "ton"]
            assert "'normal', 'enjoue' or 'calme'" in erreur["msg"]
    assert admin.get("/admin/messages").json()["messages"] == []


def test_sonnette_absente_404(public, admin, base):
    """Un serveur sans sonnette répond 404 : le lapin relève seulement ses messages."""
    lapin = enroler(public, admin)
    entetes = {"Authorization": f"Bearer {lapin['jeton']}"}
    cle = "412ec007262522991216f8dff7458d837ff4a52cc9848b8a4d71f9a56a3052d4"
    reponse = public.put("/api/v1/nostr", json={"cle": cle}, headers=entetes)
    assert reponse.status_code == 404
    assert base.cles_a_prevenir(base.ajouter_message("x", None)) == []


@pytest.fixture
def public_sonnette(base, config):
    sonnette = Sonnette(PrivateKey(b"\x01" * 32), ["wss://relais.example.org"])  # jamais lancée
    app = creer_app_publique(base, securite.LimiteurEssais(3, 900), config, sonnette=sonnette)
    return TestClient(app), sonnette


def test_sonnette_enregistre_la_cle_du_lapin(public_sonnette, admin, base):
    public, sonnette = public_sonnette
    lapin = enroler(public, admin)
    entetes = {"Authorization": f"Bearer {lapin['jeton']}"}
    cle = "412ec007262522991216f8dff7458d837ff4a52cc9848b8a4d71f9a56a3052d4"
    reponse = public.put("/api/v1/nostr", json={"cle": cle}, headers=entetes)
    assert reponse.status_code == 200
    assert reponse.json() == {"cle": sonnette.cle_publique, "relais": ["wss://relais.example.org"]}
    assert base.cles_a_prevenir(base.ajouter_message("x", None)) == [cle]


def test_sonnette_une_cle_par_lapin_actif(public_sonnette, admin, base):
    """Un lapin ne peut pas donner la clé d'un autre lapin actif (409) ; il peut redonner la
    sienne, et la clé d'un lapin révoqué est libre."""
    public, _ = public_sonnette
    a, b = enroler(public, admin, "A"), enroler(public, admin, "B")
    cle = "412ec007262522991216f8dff7458d837ff4a52cc9848b8a4d71f9a56a3052d4"

    def donner(lapin):
        entetes = {"Authorization": f"Bearer {lapin['jeton']}"}
        return public.put("/api/v1/nostr", json={"cle": cle}, headers=entetes).status_code

    assert donner(a) == 200
    assert donner(a) == 200
    assert donner(b) == 409
    assert base.cles_a_prevenir(base.ajouter_message("x", None)) == [cle]
    admin.post(f"/admin/lapins/{a['lapin_id']}/revoquer")
    assert donner(b) == 200
    assert base.cles_a_prevenir(base.ajouter_message("y", [b["lapin_id"]])) == [cle]


def test_sonnette_refuse_sans_jeton_ou_cle_invalide(public_sonnette, admin, base):
    public, _ = public_sonnette
    lapin = enroler(public, admin)
    cle = "412ec007262522991216f8dff7458d837ff4a52cc9848b8a4d71f9a56a3052d4"
    assert public.put("/api/v1/nostr", json={"cle": cle}).status_code == 401
    faux = {"Authorization": "Bearer nbz_faux"}
    assert public.put("/api/v1/nostr", json={"cle": cle}, headers=faux).status_code == 401
    entetes = {"Authorization": f"Bearer {lapin['jeton']}"}
    for invalide in ("", "ab" * 32 + "00", "zz" * 32, "AB" * 32, "00" * 32, None):
        reponse = public.put("/api/v1/nostr", json={"cle": invalide}, headers=entetes)
        assert reponse.status_code == 422, invalide
    assert base.cles_a_prevenir(base.ajouter_message("x", None)) == []
