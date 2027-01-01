"""Compte les lapins nabz allumés, jour par jour, sur les relais Nostr.

Les lapins dont le propriétaire a dit oui publient une fois par jour un
événement kind 10937 (étiquette « nabz-census »), signé d'une clé qui change
chaque jour (nabz-rs/src/census.rs, docs/envois.md). L'outil lit ces
événements sur chaque relais, garde les bien formés, compte les clés
distinctes par jour UTC et par relais, puis prend pour chaque jour la médiane
des relais qui ont répondu (voir mediane_par_jour). Il ne peut pas compter
les lapins distincts sur un mois, exprès.

Trois façons de le lancer :

- sans option : un tableau par jour (cartes, versions), pour le projet ;
- --nombre : la moyenne des 7 derniers jours complets et la date du calcul,
  seules, pour le workflow du site (nabz-rs/paquet/github-site.yml) ;
- --site DOSSIER --lapins N --jour AAAA-MM-JJ : ce nombre écrit dans les
  pages du site construit, sans réseau (l'autre job du même workflow).

    python -I nabz-rs/paquet/compte-lapins.py [--jours 14]
        [--relais wss://… …] [--nombre]
    python -I nabz-rs/paquet/compte-lapins.py --site DOSSIER
        --lapins N --jour AAAA-MM-JJ

avec les dépendances de nabz-rs/paquet/compte-lapins-dependances.txt
(installées comme le dit docs/dev/publier.md, « Le site »).
"""

import asyncio
import hashlib
import html
import json
import re
from collections import Counter, defaultdict
from datetime import datetime, timedelta, timezone
from pathlib import Path
from statistics import median_low

import click
from websockets.asyncio.client import connect

KIND = 10937
TAG = "nabz-census"
# Les relais proposés par défaut (migration 0006 de nabweb-rs).
RELAIS = ("wss://nos.lol", "wss://relay.primal.net", "wss://nostr.mom")
# Les événements demandés par page (le « limit » du filtre) ; un relais qui en
# envoie plus voit le reste ignoré : la mémoire reste bornée.
PAGE = 500
# Le temps de lecture d'un relais, toutes ses pages comprises : un relais
# lent ou qui envoie sans fin est coupé, et compte comme en panne.
DELAI_S = 30
# La taille du contenu, en octets. Celui d'un lapin (census.rs) en fait
# moins de 60 ; plus est un faux, lu pour rien.
CONTENU_MAX = 200
# Entière (fullmatch) et en chiffres ASCII : ni « 1.20.0\n », ni chiffres d'autres écritures.
VERSION = re.compile(r"[0-9]+\.[0-9]+\.[0-9]+")
CARTES = ("zero-w", "zero-2-w", "other")
VERSIONS_MONTREES = 3

# La phrase du site : la moyenne des SEMAINE derniers jours complets, montrée
# de SEUIL à BORNE lapins (au-delà, des faux comptes sont plus probables).
SEMAINE = 7
SEUIL = 10
BORNE = 100_000
# Son modèle, un par page, dans un commentaire HTML : la page le montre
# seulement une fois rempli. {lapins}, {jour} (AAAA-MM-JJ) et {date} (en
# toutes lettres) y sont remplacés.
MODELE = re.compile(r"<!-- lapins : (.*?) -->", re.DOTALL)
LANGUE = re.compile(r'<html lang="(en|fr)"')
MOIS = {
    "en": "January February March April May June July August September "
    "October November December".split(),
    "fr": "janvier février mars avril mai juin juillet août septembre "
    "octobre novembre décembre".split(),
}
# Le séparateur des milliers : « 12 345 » (espace fine insécable), « 12,345 ».
MILLIERS = {"en": ",", "fr": " "}


async def lire_tout(page, since, until):
    """Tous les événements de [since, until], page après page.

    `page(since, until)` rend une page (au plus PAGE événements, les plus
    récents d'abord, tous dans [since, until]) ; la suivante recule `until`
    jusqu'au plus ancien nouveau reçu (inclus : il peut en rester d'autres à
    cette seconde). Dédoublonné par `id`. Une page dont rien de nouveau n'est
    plus ancien que `until` fait passer à la seconde d'avant : `until` recule
    à chaque page, la lecture finit toujours. Si cette page est pleine, le
    relais a plus d'événements à cette seconde que sa limite : dit sur la
    sortie d'erreur. S'arrête sur une page vide.
    """
    vus = {}
    while until >= since:
        lot = await page(since, until)
        if not lot:
            break
        nouveaux = [e for e in lot if e["id"] not in vus]
        vus.update((e["id"], e) for e in nouveaux)
        plus_ancien = min((e["created_at"] for e in nouveaux), default=until)
        if plus_ancien < until:
            until = plus_ancien
            continue
        if len(lot) >= PAGE:
            click.echo(
                f"{len(lot)} événements à la seconde {until} : "
                "d'autres peuvent manquer.",
                err=True,
            )
        until -= 1
    return list(vus.values())


def vaut(valeur, entier):
    """Vrai si `valeur` est l'entier `entier` lui-même (ni True, ni 1.0)."""
    return type(valeur) is int and valeur == entier


def identifiant(evenement):
    """L'id NIP-01 de l'événement : le sha256 du JSON compact de
    [0, pubkey, created_at, kind, tags, content], en UTF-8. None s'il n'a pas
    d'UTF-8 (une moitié de paire de substitution, « \\ud800 »).

    json.dumps échappe les caractères de contrôle autres que \\n, \\t, \\r,
    \\b et \\f, que NIP-01 laisse tels quels : un tel événement est écarté, et
    celui d'un lapin n'en a pas (son contenu est du JSON en ASCII).
    """
    champs = ("pubkey", "created_at", "kind", "tags", "content")
    serie = json.dumps(
        [0, *(evenement.get(c) for c in champs)],
        separators=(",", ":"),
        ensure_ascii=False,
    )
    try:
        return hashlib.sha256(serie.encode()).hexdigest()
    except UnicodeEncodeError:
        return None


def lisible(evenement, since, until):
    """Vrai si l'événement a ce qu'il faut pour être paginé et compté : un id
    qui est bien le sien, une clé, et un instant entier dans [since, until].

    La signature n'est pas vérifiée : un relais menteur peut inventer des
    événements valides, et c'est la médiane des relais qui le contient.
    """
    if not isinstance(evenement, dict):
        return False
    instant = evenement.get("created_at")
    return (
        isinstance(evenement.get("id"), str)
        and isinstance(evenement.get("pubkey"), str)
        and type(instant) is int
        and since <= instant <= until
        and evenement["id"] == identifiant(evenement)
    )


async def page_du_relais(ws, since, until):
    """Une page du relais de la connexion `ws` : les événements du comptage
    de [since, until] qu'il envoie jusqu'à sa fin de liste (EOSE), lisibles,
    PAGE au plus. Les messages inattendus sont ignorés ; un abonnement
    refusé (CLOSED) lève RuntimeError."""
    filtre = {
        "kinds": [KIND],
        "#t": [TAG],
        "since": since,
        "until": until,
        "limit": PAGE,
    }
    await ws.send(json.dumps(["REQ", "compte", filtre]))
    lot = []
    async for brut in ws:
        try:
            message = json.loads(brut)
        except (ValueError, RecursionError):
            continue
        if not isinstance(message, list):
            continue
        if message[:2] == ["EVENT", "compte"] and len(message) == 3:
            if len(lot) < PAGE and lisible(message[2], since, until):
                lot.append(message[2])
        elif message[:2] == ["EOSE", "compte"]:
            break
        elif message[:2] == ["CLOSED", "compte"]:
            raise RuntimeError(f"abonnement refusé : {message[2:]!r}"[:200])
    await ws.send(json.dumps(["CLOSE", "compte"]))
    return lot


async def lire_relais(url, since, until):
    """Tous les événements lisibles de [since, until] sur le relais `url`,
    en DELAI_S secondes au plus (TimeoutError au-delà)."""
    async with connect(url, open_timeout=10) as ws:

        async def page(s, u):
            return await page_du_relais(ws, s, u)

        return await asyncio.wait_for(lire_tout(page, since, until), DELAI_S)


def carte_et_version(evenement):
    """(carte, version) d'un événement bien formé, sinon None."""
    if not vaut(evenement.get("kind"), KIND):
        return None
    etiquettes = evenement.get("tags")
    if not isinstance(etiquettes, list) or ["t", TAG] not in etiquettes:
        return None
    texte = evenement.get("content")
    if not isinstance(texte, str) or len(texte.encode()) > CONTENU_MAX:
        return None
    try:
        contenu = json.loads(texte)
    except ValueError:
        return None
    if not isinstance(contenu, dict) or not vaut(contenu.get("v"), 1):
        return None
    version = contenu.get("version")
    if not isinstance(version, str) or not (
        version == "dev" or VERSION.fullmatch(version)
    ):
        return None
    carte = contenu.get("board")
    return (carte if carte in CARTES else "other"), version


def jour_de(evenement):
    instant = datetime.fromtimestamp(evenement["created_at"], timezone.utc)
    return instant.date()


def par_jour(evenements):
    """{jour: {pubkey: (carte, version)}} des événements bien formés, le plus
    récent par (jour, clé)."""
    jours = defaultdict(dict)
    for e in sorted(evenements, key=lambda e: e["created_at"]):
        lu = carte_et_version(e)
        if lu:
            jours[jour_de(e)][e["pubkey"]] = lu
    return jours


def mediane_par_jour(par_relais):
    """{jour: lapins} : pour chaque jour, la médiane des lapins des relais
    qui ont répondu (`par_relais`, un par_jour par relais ; un relais qui n'a
    rien ce jour-là y compte pour 0).

    La médiane plutôt que l'union : un relais menteur, qui invente des
    milliers de lapins, ne change rien tant que les autres sont plus
    nombreux. Médiane basse : entre deux relais, le plus petit des deux, un
    nombre vrai qui tient « au moins » (un relais peut perdre des
    événements, pas en inventer de vrais). Avec un seul relais, c'est le
    sien : rien ne le contredit, la BORNE seule le limite.
    """
    jours = set().union(*par_relais)
    return {
        j: median_low([len(r.get(j, {})) for r in par_relais]) for j in jours
    }


def tableau(par_relais, aujourdhui):
    """Les lignes du tableau, une par jour fini ; chaque case est la médiane
    basse des relais (voir mediane_par_jour), si bien qu'une ligne n'est pas
    toujours la somme de ses cases. Les versions montrées sont les plus vues
    sur tous les relais : un menteur peut y mettre la sienne (sa colonne
    reste alors à 0)."""
    finis = sorted({j for r in par_relais for j in r if j < aujourdhui})
    versions = Counter(
        v
        for r in par_relais
        for j in finis
        for _, v in r.get(j, {}).values()
        if v != "dev"
    )
    montrees = [v for v, _ in versions.most_common(VERSIONS_MONTREES)]
    colonnes = ["jour", "lapins", *CARTES, *montrees, "dev", "autre"]

    def cases(lapins):
        cartes = Counter(c for c, _ in lapins)
        vues = Counter(v for _, v in lapins)
        autres = len(lapins) - sum(vues[v] for v in [*montrees, "dev"])
        return (
            [len(lapins)]
            + [cartes[c] for c in CARTES]
            + [vues[v] for v in [*montrees, "dev"]]
            + [autres]
        )

    lignes = [colonnes]
    for jour in finis:
        relais = [cases(list(r.get(jour, {}).values())) for r in par_relais]
        lignes.append([str(jour), *(median_low(c) for c in zip(*relais))])
    return lignes


def arrondi(somme, nombre):
    """somme / nombre à l'entier le plus proche, un demi vers le haut."""
    return (2 * somme + nombre) // (2 * nombre)


def moyenne(lapins_par_jour, aujourdhui):
    """Lapins par jour ({jour: lapins}) sur les SEMAINE jours finis avant
    `aujourdhui`, arrondi ; None sans aucun jour.

    Un jour sans aucun lapin n'y entre pas : les relais l'ont perdu, ou le
    comptage n'existait pas encore (ses premiers jours).
    """
    semaine = (aujourdhui - timedelta(days=n) for n in range(1, SEMAINE + 1))
    comptes = [lapins_par_jour[j] for j in semaine if lapins_par_jour.get(j)]
    if not comptes:
        return None
    return arrondi(sum(comptes), len(comptes))


def en_lettres(jour, langue):
    """« 1 January 2027 », « 1er janvier 2027 »."""
    quantieme = str(jour.day)
    if langue == "fr" and jour.day == 1:
        quantieme = "1er"
    return f"{quantieme} {MOIS[langue][jour.month - 1]} {jour.year}"


def en_chiffres(nombre, langue):
    """« 12,345 », « 12 345 » (espace fine insécable)."""
    return f"{nombre:,}".replace(",", MILLIERS[langue])


def remplie(page, lapins, jour):
    """La page avec sa phrase remplie et montrée ; ValueError si elle n'a pas
    une langue connue et un seul modèle, avec {lapins}."""
    modeles = MODELE.findall(page)
    langue = LANGUE.search(page)
    if not langue or len(modeles) != 1 or "{lapins}" not in modeles[0]:
        raise ValueError("il faut une langue et un seul modèle de la phrase")
    phrase = modeles[0]
    for marque, valeur in (
        ("{lapins}", en_chiffres(lapins, langue[1])),
        ("{jour}", jour.isoformat()),
        ("{date}", en_lettres(jour, langue[1])),
    ):
        phrase = phrase.replace(marque, html.escape(valeur))
    return MODELE.sub(lambda _: phrase, page)


def ecrire_site(dossier, lapins, jour):
    """Remplit la phrase de chaque page de `dossier` qui en a un modèle ;
    rend leurs chemins. Toutes sont vérifiées avant d'en écrire une."""
    pages = {}
    for chemin in sorted(dossier.rglob("*.html")):
        texte = chemin.read_text(encoding="utf-8")
        if "<!-- lapins" in texte:
            try:
                pages[chemin] = remplie(texte, lapins, jour)
            except ValueError as erreur:
                raise ValueError(f"{chemin} : {erreur}") from None
    if not pages:
        raise ValueError(f"aucun modèle de la phrase dans {dossier}")
    for chemin, texte in pages.items():
        chemin.write_text(texte, encoding="utf-8")
    return list(pages)


def lire(relais, since, until):
    """{url: ce que le relais a rendu, ou son erreur (dite sur la sortie
    d'erreur)}."""

    async def tous():
        return await asyncio.gather(
            *(lire_relais(r, since, until) for r in relais),
            return_exceptions=True,
        )

    lus = dict(zip(relais, asyncio.run(tous())))
    for url, evenements in lus.items():
        if isinstance(evenements, BaseException):
            click.echo(f"{url} : en panne ({evenements!r:.120})", err=True)
    return lus


def nombre(lapins, aujourdhui):
    """« lapins=N » et « jour=AAAA-MM-JJ » si `lapins` est dans
    [SEUIL, BORNE] ; sinon rien, la raison sur la sortie d'erreur : la
    phrase du site reste masquée."""
    if lapins is None:
        click.echo(
            f"Aucun lapin lu sur {SEMAINE} jours : phrase masquée.", err=True
        )
    elif not SEUIL <= lapins <= BORNE:
        click.echo(
            f"Moyenne {lapins}, hors de [{SEUIL}, {BORNE}] : phrase masquée.",
            err=True,
        )
    else:
        click.echo(f"lapins={lapins}\njour={aujourdhui.isoformat()}")


@click.command()
@click.option(
    "--jours",
    type=click.IntRange(1),
    help="Les jours finis du tableau (défaut : 14).",
)
@click.option("--relais", multiple=True, help="Un relais (répétable).")
@click.option(
    "--nombre",
    "seul_nombre",
    is_flag=True,
    help="Écrire seulement la moyenne des 7 derniers jours complets et la "
    "date du calcul (« lapins=N », « jour=AAAA-MM-JJ »), au lieu du "
    "tableau ; rien si la phrase du site reste masquée.",
)
@click.option(
    "--site",
    "dossier",
    type=click.Path(exists=True, file_okay=False, path_type=Path),
    help="Écrire dans les pages du site construit la moyenne des 7 derniers "
    "jours complets, donnée par --lapins et --jour, sans lire les relais.",
)
@click.option(
    "--lapins",
    type=click.IntRange(SEUIL, BORNE),
    help="Avec --site : la moyenne (de --nombre).",
)
@click.option(
    "--jour",
    type=click.DateTime(["%Y-%m-%d"]),
    help="Avec --site : la date du calcul, AAAA-MM-JJ (de --nombre).",
)
def main(jours, relais, seul_nombre, dossier, lapins, jour):
    """Compte les lapins nabz allumés par jour."""
    if dossier:
        if lapins is None or jour is None:
            raise click.UsageError("--site demande --lapins et --jour.")
        if jours or relais or seul_nombre:
            raise click.UsageError("--site ne lit pas les relais.")
        pages = ecrire_site(dossier, lapins, jour.date())
        click.echo(f"{lapins} lapins par jour, écrit dans {len(pages)} pages.")
        return
    if lapins is not None or jour is not None:
        raise click.UsageError("--lapins et --jour vont avec --site.")
    if seul_nombre and jours:
        raise click.UsageError("--nombre compte toujours 7 jours.")
    jours = SEMAINE if seul_nombre else jours or 14
    relais = relais or RELAIS
    maintenant = datetime.now(timezone.utc)
    aujourdhui = maintenant.date()
    debut = datetime.combine(
        aujourdhui - timedelta(days=jours), datetime.min.time(), timezone.utc
    )
    lus = lire(relais, int(debut.timestamp()), int(maintenant.timestamp()))
    repondus = {
        url: evenements
        for url, evenements in lus.items()
        if not isinstance(evenements, BaseException)
    }
    jours_relais = {url: par_jour(evs) for url, evs in repondus.items()}
    lapins_par_jour = mediane_par_jour(list(jours_relais.values()))
    if seul_nombre:
        nombre(moyenne(lapins_par_jour, aujourdhui), aujourdhui)
        return

    for ligne in tableau(list(jours_relais.values()), aujourdhui):
        click.echo("  ".join(f"{str(c):>8}" for c in ligne))
    click.echo(f"({aujourdhui} en cours)")
    finis = {j: n for j, n in lapins_par_jour.items() if j < aujourdhui}
    if finis:
        pic = max(finis, key=finis.get)
        moyen = arrondi(sum(finis.values()), len(finis))
        click.echo(
            f"Sur {len(finis)} jours : {moyen} lapins par jour en moyenne, "
            f"{finis[pic]} au plus ({pic})."
        )
    hier = aujourdhui - timedelta(days=1)
    par_relais = ", ".join(
        f"{url.removeprefix('wss://')} "
        + (
            str(len(jours_relais[url].get(hier, {})))
            if url in jours_relais
            else "en panne"
        )
        for url in relais
    )
    click.echo(f"Par relais (dernier jour complet) : {par_relais}.")
    paires = {
        (j, k) for r in jours_relais.values() for j, c in r.items() for k in c
    }
    deux_jours = sum(
        1 for n in Counter(k for _, k in paires).values() if n > 1
    )
    mal_formes = {
        e["id"]
        for evs in repondus.values()
        for e in evs
        if not carte_et_version(e)
    }
    click.echo(
        f"À vérifier : {deux_jours} clé vue sur deux jours, "
        f"{len(mal_formes)} événement mal formé."
    )


if __name__ == "__main__":
    main()
