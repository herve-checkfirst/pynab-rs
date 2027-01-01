"""Teste compte-lapins.py sur des réponses simulées, sans réseau.

Avec les dépendances de compte-lapins-dependances.txt, plus pytest :

    python -I -m pytest nabz-rs/paquet/test_compte_lapins.py
"""

import asyncio
import hashlib
import importlib.util
import json
import shutil
from datetime import date, datetime, timedelta, timezone
from pathlib import Path

import pytest
from click.testing import CliRunner

CHEMIN = Path(__file__).with_name("compte-lapins.py")
_spec = importlib.util.spec_from_file_location("compte_lapins", CHEMIN)
outil = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(outil)

# 2027-01-04 00:00:00 UTC.
J4 = 1799020800
JOUR = 86400


def avec_id(evenement):
    """L'événement avec son id NIP-01."""
    return {**evenement, "id": outil.identifiant(evenement)}


def evenement(pubkey, created_at, version="1.20.0", board="zero-w", v=1):
    contenu = {"v": v, "version": version, "board": board}
    return avec_id(
        {
            "pubkey": pubkey,
            "created_at": created_at,
            "kind": outil.KIND,
            "tags": [["t", outil.TAG], ["expiration", str(created_at + 1)]],
            "content": json.dumps(contenu),
        }
    )


def cles(evenements):
    return sorted(e["pubkey"] for e in evenements)


def faux_relais(evenements, taille):
    """Un relais qui rend `taille` événements au plus, les plus récents."""
    demandes = []

    async def page(since, until):
        demandes.append(until)
        dedans = [e for e in evenements if since <= e["created_at"] <= until]
        dedans.sort(key=lambda e: e["created_at"], reverse=True)
        return dedans[:taille]

    return page, demandes


def test_pagination_recule_until_et_dedoublonne():
    # Cinq événements, dont deux à la même seconde à la frontière des pages.
    tous = [
        evenement("k1", J4 + 50),
        evenement("k2", J4 + 40),
        evenement("k3", J4 + 30),
        evenement("k4", J4 + 30),
        evenement("k5", J4 + 10),
    ]
    page, demandes = faux_relais(tous, taille=3)
    lus = asyncio.run(outil.lire_tout(page, J4, J4 + 100))
    assert cles(lus) == ["k1", "k2", "k3", "k4", "k5"]
    # Chaque page part du plus ancien reçu (inclus : k3 ou k4 revient, gardé
    # une fois) ; la page qui ne rend que k5, déjà vu, passe à la seconde
    # d'avant, vide : la lecture s'arrête.
    assert demandes == [J4 + 100, J4 + 30, J4 + 10, J4 + 9]


def test_plus_d_une_page_a_la_meme_seconde():
    # Trois événements à la même seconde pour des pages de deux : le relais
    # n'en donne jamais un troisième de cette seconde ; la lecture passe
    # à la seconde d'avant au lieu de s'arrêter, et lit le plus ancien.
    tous = [
        evenement("k1", J4 + 30),
        evenement("k2", J4 + 30),
        evenement("k3", J4 + 30),
        evenement("k4", J4 + 10),
    ]
    page, demandes = faux_relais(tous, taille=2)
    lus = asyncio.run(outil.lire_tout(page, J4, J4 + 100))
    assert cles(lus) == ["k1", "k2", "k4"]
    assert demandes == [J4 + 100, J4 + 30, J4 + 29, J4 + 10, J4 + 9]


def test_un_relais_qui_rend_tout_a_la_borne():
    # since est inclus, et la lecture ne descend pas en dessous.
    page, demandes = faux_relais([evenement("k1", J4)], taille=3)
    lus = asyncio.run(outil.lire_tout(page, J4, J4 + 100))
    assert cles(lus) == ["k1"]
    assert demandes == [J4 + 100, J4]


def test_un_relais_qui_rend_sans_fin_du_neuf_a_la_meme_seconde():
    # Un menteur invente à chaque page de nouveaux événements à la seconde
    # demandée : until recule quand même, la lecture finit.
    demandes = []

    async def page(since, until):
        demandes.append(until)
        n = len(demandes)
        return [evenement(f"k{n}-{i}", until) for i in range(2)]

    lus = asyncio.run(outil.lire_tout(page, J4, J4 + 5))
    assert demandes == [J4 + 5, J4 + 4, J4 + 3, J4 + 2, J4 + 1, J4]
    assert len(lus) == 12


class FauxWs:
    """Une connexion qui rend `messages` puis plus rien ; garde ce qu'on lui
    envoie."""

    def __init__(self, messages):
        self.messages = messages
        self.envoyes = []

    async def send(self, texte):
        self.envoyes.append(json.loads(texte))

    async def __aiter__(self):
        for message in self.messages:
            yield message


def page_de(messages, since=J4, until=J4 + 100):
    ws = FauxWs([*map(json.dumps, messages), json.dumps(["EOSE", "compte"])])
    return asyncio.run(outil.page_du_relais(ws, since, until)), ws


def test_un_message_qui_n_est_pas_du_json_est_ignore():
    bon = evenement("k1", J4)
    ws = FauxWs(
        [
            "pas du json",
            b"\xff\xfe",
            "[" * 100_000,
            json.dumps({"EVENT": "compte"}),
            json.dumps(["NOTICE", "bonjour"]),
            json.dumps(["EVENT", "compte", {"id": 1}]),
            json.dumps(["EVENT", "compte", bon]),
            json.dumps(["EOSE", "compte"]),
        ]
    )
    lot = asyncio.run(outil.page_du_relais(ws, J4, J4 + 100))
    assert lot == [bon]
    assert ws.envoyes[0][0] == "REQ"
    assert ws.envoyes[-1] == ["CLOSE", "compte"]


def test_un_instant_faux_ou_hors_de_la_fenetre_est_ecarte():
    bon = evenement("k1", J4 + 50)
    faux = [
        avec_id({**bon, "created_at": 10**12}),
        avec_id({**bon, "created_at": -(10**12)}),
        avec_id({**bon, "created_at": True}),
        avec_id({**bon, "created_at": float(J4 + 50)}),
        avec_id({**bon, "created_at": str(J4 + 50)}),
        evenement("k2", J4 - 1),
        evenement("k3", J4 + 101),
    ]
    lot, _ = page_de([["EVENT", "compte", e] for e in [*faux, bon]])
    assert lot == [bon]
    # Les bornes sont incluses.
    bornes = [evenement("k4", J4), evenement("k5", J4 + 100)]
    lot, _ = page_de([["EVENT", "compte", e] for e in bornes])
    assert lot == bornes


def test_un_id_qui_n_est_pas_le_sien_est_ecarte():
    bon = evenement("k1", J4)
    faux = [
        {**bon, "id": "0" * 64},
        {**bon, "id": bon["id"].upper()},
        {**bon, "content": bon["content"] + " "},
        {**bon, "pubkey": "k2"},
        avec_id({**bon, "content": "\ud800"}),
    ]
    lot, _ = page_de([["EVENT", "compte", e] for e in [*faux, bon]])
    assert lot == [bon]


def test_l_id_est_celui_de_nip_01():
    # Le JSON compact de [0, pubkey, created_at, kind, tags, content], sans
    # échapper ce qui n'est pas ASCII.
    e = {
        "pubkey": "ab",
        "created_at": 7,
        "kind": 10937,
        "tags": [["t", "nabz-census"]],
        "content": 'é"\n',
    }
    serie = '[0,"ab",7,10937,[["t","nabz-census"]],"é\\"\\n"]'
    attendu = hashlib.sha256(serie.encode()).hexdigest()
    assert outil.identifiant(e) == attendu


def test_une_page_trop_longue_est_coupee():
    trop = [evenement(f"k{i}", J4 + i % 50) for i in range(outil.PAGE + 20)]
    lot, ws = page_de([["EVENT", "compte", e] for e in trop])
    # Lu jusqu'à la fin de liste, gardé PAGE au plus.
    assert lot == trop[: outil.PAGE]
    assert ws.envoyes[-1] == ["CLOSE", "compte"]


def test_relais_vide():
    page, demandes = faux_relais([], taille=3)
    assert asyncio.run(outil.lire_tout(page, J4, J4 + 100)) == []
    assert demandes == [J4 + 100]


def test_un_par_cle_et_par_jour_le_plus_recent():
    jours = outil.par_jour(
        [
            evenement("k1", J4 + 100, version="1.19.0"),
            evenement("k1", J4 + 200, version="1.20.0"),
            evenement("k2", J4 + JOUR + 5, board="zero-2-w"),
            {**evenement("k3", J4 + 5), "kind": 1},
        ]
    )
    assert jours[date(2027, 1, 4)] == {"k1": ("zero-w", "1.20.0")}
    assert jours[date(2027, 1, 5)] == {"k2": ("zero-2-w", "1.20.0")}


def test_mal_formes():
    bon = evenement("k1", J4)
    assert outil.carte_et_version(bon) == ("zero-w", "1.20.0")
    assert outil.carte_et_version(evenement("k", J4, version="dev")) == (
        "zero-w",
        "dev",
    )
    assert outil.carte_et_version(evenement("k", J4, board="pi-5")) == (
        "other",
        "1.20.0",
    )
    for faux in (
        {**bon, "tags": []},
        {**bon, "tags": "nabz-census"},
        {**bon, "content": "pas du json"},
        {**bon, "content": json.dumps({"v": 2, "version": "1.20.0"})},
        {**bon, "content": json.dumps(["v", 1])},
        {**bon, "content": json.dumps({"v": 1, "version": "1.20"})},
        {**bon, "content": json.dumps({"v": 1, "x": "y" * 200})},
        evenement("k", J4, v=True),
        evenement("k", J4, v=1.0),
        evenement("k", J4, v="1"),
        evenement("k", J4, version="1.20.0-rc1"),
        evenement("k", J4, version="1.20.0\n"),
        evenement("k", J4, version="１.20.0"),
        {**bon, "kind": 1},
        {**bon, "kind": float(outil.KIND)},
        {key: value for key, value in bon.items() if key != "kind"},
    ):
        assert outil.carte_et_version(faux) is None


def test_tableau_mediane_des_relais():
    honnete = outil.par_jour(
        [
            evenement("k1", J4),
            evenement("k2", J4, version="dev", board="zero-2-w"),
            evenement("k3", J4, version="1.19.0"),
            evenement("k4", J4 + JOUR),
        ]
    )
    # Un relais qui a perdu k3, un menteur qui invente cent lapins.
    perdu = outil.par_jour(
        [
            evenement("k1", J4),
            evenement("k2", J4, version="dev", board="zero-2-w"),
        ]
    )
    menteur = outil.par_jour(
        [evenement(f"faux{i}", J4, version="9.9.9") for i in range(100)]
    )
    lignes = outil.tableau([honnete, perdu, menteur], date(2027, 1, 5))
    assert lignes == [
        ["jour", "lapins", "zero-w", "zero-2-w", "other"]
        + ["9.9.9", "1.20.0", "1.19.0", "dev", "autre"],
        ["2027-01-04", 3, 2, 1, 0, 0, 1, 0, 1, 0],
    ]


def test_mediane_par_jour():
    def relais(*nombres):
        return {
            date(2027, 1, n + 1): {f"k{i}": None for i in range(x)}
            for n, x in enumerate(nombres)
            if x is not None
        }

    # Trois relais : le menteur (1000) ne compte pas, le jour perdu par un
    # relais (absent) compte pour 0.
    assert outil.mediane_par_jour(
        [relais(10, 12), relais(11, None), relais(1000, 1000)]
    ) == {date(2027, 1, 1): 11, date(2027, 1, 2): 12}
    # Deux relais : le plus petit.
    assert outil.mediane_par_jour([relais(10), relais(50)]) == {
        date(2027, 1, 1): 10
    }
    # Un seul : le sien ; aucun : rien.
    assert outil.mediane_par_jour([relais(7)]) == {date(2027, 1, 1): 7}
    assert outil.mediane_par_jour([]) == {}


def jours_de(comptes, aujourdhui):
    """{jour: lapins} avec comptes[n] lapins n + 1 jours avant `aujourdhui`
    (None : pas de jour)."""
    return {
        aujourdhui - timedelta(days=n): nombre
        for n, nombre in enumerate(comptes, start=1)
        if nombre is not None
    }


AUJOURDHUI = date(2027, 1, 11)


def test_moyenne_des_7_jours_finis():
    jours = jours_de([10, 12, 14, 16, 18, 20, 22, 1000], AUJOURDHUI)
    # Le jour en cours ne compte pas, ni le huitième jour avant.
    jours[AUJOURDHUI] = 1
    assert outil.moyenne(jours, AUJOURDHUI) == 16


def test_moyenne_sans_les_jours_vides():
    # Premiers jours du comptage, ou jours perdus par les relais.
    jours = jours_de([20, None, 0, 10], AUJOURDHUI)
    assert outil.moyenne(jours, AUJOURDHUI) == 15
    assert outil.moyenne({}, AUJOURDHUI) is None
    assert outil.moyenne(jours_de([0, 0], AUJOURDHUI), AUJOURDHUI) is None


def test_arrondi_un_demi_vers_le_haut():
    assert outil.arrondi(21, 2) == 11
    assert outil.arrondi(31, 3) == 10
    assert outil.arrondi(19, 2) == 10
    assert outil.arrondi(25, 2) == 13
    assert outil.arrondi(7, 1) == 7
    assert outil.moyenne(jours_de([10, 11], AUJOURDHUI), AUJOURDHUI) == 11


def test_en_lettres():
    assert outil.en_lettres(date(2027, 1, 1), "fr") == "1er janvier 2027"
    assert outil.en_lettres(date(2027, 8, 2), "fr") == "2 août 2027"
    assert outil.en_lettres(date(2027, 1, 1), "en") == "1 January 2027"
    assert outil.en_lettres(date(2027, 12, 31), "en") == "31 December 2027"


def test_en_chiffres():
    assert outil.en_chiffres(42, "fr") == "42"
    assert outil.en_chiffres(1234, "fr") == "1 234"
    assert outil.en_chiffres(100_000, "fr") == "100 000"
    assert outil.en_chiffres(1234, "en") == "1,234"
    assert outil.en_chiffres(100_000, "en") == "100,000"


SITE = Path(__file__).parents[2] / "site"
PAGES = ("index.html", "fr/index.html")


@pytest.fixture
def site(tmp_path):
    """Une copie des vraies pages du site, et de la 404 (sans modèle)."""
    for page in (*PAGES, "404.html"):
        (tmp_path / page).parent.mkdir(exist_ok=True)
        shutil.copy(SITE / page, tmp_path / page)
    return tmp_path


def test_les_pages_ont_un_modele_a_cote_de_la_ligne_de_version():
    for page in PAGES:
        lignes = (SITE / page).read_text(encoding="utf-8").splitlines()
        versions = [
            n for n, ligne in enumerate(lignes) if 'class="latest"' in ligne
        ]
        modeles = [
            n for n, ligne in enumerate(lignes) if "<!-- lapins" in ligne
        ]
        # Une seule ligne class="latest" : publier.sh (étape 7) l'exige.
        assert len(versions) == 1 and modeles == [versions[0] + 1], page


def test_ecrire_site_remplit_chaque_page(site):
    avant = {p: (site / p).read_text(encoding="utf-8") for p in PAGES}
    ecrites = outil.ecrire_site(site, 12345, date(2027, 1, 1))
    assert sorted(ecrites) == sorted(site / p for p in PAGES)
    en = (site / "index.html").read_text(encoding="utf-8")
    fr = (site / "fr/index.html").read_text(encoding="utf-8")
    assert (
        '<p class="census">At least <b class="data">12,345</b> rabbits use '
        "nabz every day <small>(only those whose owner agreed to count them; "
        "average of the last 7 complete days, calculated on "
        '<time datetime="2027-01-01">1 January 2027</time>)</small></p>'
    ) in en
    assert (
        '<p class="census">Au moins <b class="data">12 345</b> lapins '
        "utilisent nabz chaque jour <small>(seuls ceux dont le propriétaire "
        "a accepté qu'ils soient comptés ; moyenne des 7 derniers jours "
        'complets, calculée le <time datetime="2027-01-01">1er janvier '
        "2027</time>)</small></p>"
    ) in fr
    for page, texte in (("index.html", en), ("fr/index.html", fr)):
        assert (
            "<!-- lapins" not in texte
            and "{" not in texte.split("census")[1][:400]
        )
        assert texte.count('class="latest"') == 1
        # Rien d'autre ne change.
        debut, fin = avant[page].split("<!-- lapins")
        assert texte.startswith(debut) and texte.endswith(
            fin.split("-->", 1)[1]
        )


@pytest.mark.parametrize(
    "page",
    [
        '<html lang="fr">sans modèle',
        '<html lang="fr"><!-- lapins : {lapins} --><!-- lapins : {lapins} -->',
        '<html lang="fr"><!-- lapins : sans nombre -->',
        '<html lang="de"><!-- lapins : {lapins} -->',
        "<html><!-- lapins : {lapins} -->",
    ],
)
def test_un_modele_mal_fait_n_ecrit_aucune_page(site, page):
    (site / "z.html").write_text(page, encoding="utf-8")
    avant = {p: (site / p).read_text(encoding="utf-8") for p in PAGES}
    if "<!-- lapins" not in page:
        (site / "z.html").write_text(page + "<!-- lapins", encoding="utf-8")
    with pytest.raises(ValueError):
        outil.ecrire_site(site, 42, AUJOURDHUI)
    assert avant == {p: (site / p).read_text(encoding="utf-8") for p in PAGES}


def test_sans_aucun_modele(tmp_path):
    (tmp_path / "index.html").write_text('<html lang="en">', encoding="utf-8")
    with pytest.raises(ValueError):
        outil.ecrire_site(tmp_path, 42, AUJOURDHUI)


def faux_relais_par_url(par_url):
    """lire_relais remplacé : la liste de l'url, ou son erreur."""

    async def lire_relais(url, since, until):
        reponse = par_url[url]
        if isinstance(reponse, Exception):
            raise reponse
        return [e for e in reponse if since <= e["created_at"] <= until]

    return lire_relais


def hier_a(n, seconde):
    """L'instant `seconde` du jour n jours avant aujourd'hui (UTC)."""
    minuit = datetime.combine(
        datetime.now(timezone.utc).date(), datetime.min.time(), timezone.utc
    )
    return int((minuit - timedelta(days=n)).timestamp()) + seconde


def lanceur():
    """Un CliRunner qui sépare les deux sorties (click 8.1 : mix_stderr)."""
    try:
        return CliRunner(mix_stderr=False)
    except TypeError:
        return CliRunner()


def compter(monkeypatch, par_url, *options):
    monkeypatch.setattr(outil, "lire_relais", faux_relais_par_url(par_url))
    relais = [arg for url in par_url for arg in ("--relais", url)]
    return lanceur().invoke(outil.main, [*options, *relais])


def lapins(nombre, jour, prefixe="k"):
    return [
        evenement(f"{prefixe}{jour}-{i}", hier_a(jour, 60 + i))
        for i in range(nombre)
    ]


def aujourdhui():
    return datetime.now(timezone.utc).date().isoformat()


def test_nombre_deux_relais_dont_un_en_panne_et_doublons(monkeypatch):
    # Les mêmes dix lapins hier sur les deux premiers relais, l'un en panne
    # au troisième ; un événement d'un autre kind et un mal formé en plus.
    dix = lapins(10, 1)
    autres = [
        avec_id({**evenement("kx", hier_a(1, 5)), "kind": 1}),
        avec_id({**evenement("ky", hier_a(1, 6)), "content": "{"}),
    ]
    resultat = compter(
        monkeypatch,
        {
            "wss://a": dix + autres,
            "wss://b": list(reversed(dix)),
            "wss://c": OSError("refusé"),
        },
        "--nombre",
    )
    assert resultat.exit_code == 0, resultat.output
    assert resultat.stdout == f"lapins=10\njour={aujourdhui()}\n"


def test_nombre_un_relais_menteur_sur_trois(monkeypatch):
    # La médiane de 12, 11 et 5000.
    resultat = compter(
        monkeypatch,
        {
            "wss://a": lapins(12, 1),
            "wss://b": lapins(11, 1),
            "wss://menteur": lapins(5000, 1, prefixe="faux"),
        },
        "--nombre",
    )
    assert resultat.stdout == f"lapins=12\njour={aujourdhui()}\n"


def test_nombre_neuf_lapins_reste_masque(monkeypatch):
    resultat = compter(monkeypatch, {"wss://a": lapins(9, 1)}, "--nombre")
    assert resultat.exit_code == 0
    assert resultat.stdout == ""
    assert "masquée" in resultat.stderr


def test_nombre_aujourd_hui_ne_compte_pas(monkeypatch):
    resultat = compter(monkeypatch, {"wss://a": lapins(50, 0)}, "--nombre")
    assert resultat.exit_code == 0
    assert resultat.stdout == ""


def test_nombre_relais_tous_en_panne_ou_vides(monkeypatch):
    for par_url in (
        {"wss://a": OSError("panne"), "wss://b": TimeoutError()},
        {"wss://a": []},
    ):
        resultat = compter(monkeypatch, par_url, "--nombre")
        assert resultat.exit_code == 0
        assert resultat.stdout == ""
        assert "masquée" in resultat.stderr


def test_nombre_trop_de_lapins_reste_masque(monkeypatch):
    monkeypatch.setattr(outil, "BORNE", 20)
    resultat = compter(monkeypatch, {"wss://a": lapins(21, 1)}, "--nombre")
    assert resultat.exit_code == 0
    assert resultat.stdout == ""
    assert "hors de [10, 20]" in resultat.stderr


def test_tableau_en_ligne_de_commande(monkeypatch):
    resultat = compter(
        monkeypatch,
        {"wss://a": lapins(3, 1), "wss://b": OSError("panne")},
        "--jours",
        "2",
    )
    assert resultat.exit_code == 0, resultat.output
    assert "Par relais (dernier jour complet) : a 3, b en panne." in (
        resultat.stdout
    )


def test_site_sans_reseau(monkeypatch, site):
    def interdit(*_):
        raise AssertionError("réseau")

    monkeypatch.setattr(outil, "lire_relais", interdit)
    resultat = lanceur().invoke(
        outil.main,
        ["--site", str(site), "--lapins", "42", "--jour", "2027-01-01"],
    )
    assert resultat.exit_code == 0, resultat.output
    texte = (site / "fr/index.html").read_text(encoding="utf-8")
    assert 'Au moins <b class="data">42</b> lapins' in texte


@pytest.mark.parametrize(
    "options",
    [
        ["--site", "."],
        ["--site", ".", "--lapins", "42"],
        ["--site", ".", "--jour", "2027-01-01"],
        ["--site", ".", "--lapins", "9", "--jour", "2027-01-01"],
        ["--site", ".", "--lapins", "100001", "--jour", "2027-01-01"],
        ["--site", ".", "--lapins", "4x", "--jour", "2027-01-01"],
        ["--site", ".", "--lapins", "42", "--jour", "2027-13-01"],
        ["--site", ".", "--lapins", "42", "--jour", "2027-01-01", "--nombre"],
        ["--lapins", "42"],
        ["--nombre", "--jours", "3"],
    ],
)
def test_options_refusees(options):
    resultat = lanceur().invoke(outil.main, options)
    assert resultat.exit_code == 2, resultat.output
