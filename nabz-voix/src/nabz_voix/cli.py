"""Ligne de commande : servir, et administration directe sur la base."""

import asyncio
import json
import logging
from datetime import timedelta
from pathlib import Path

import click
import uvicorn

from . import config as configuration
from . import securite
from .api import creer_app_admin, creer_app_publique
from .base import TON_DEFAUT, TONS, Base, texte_valide
from .nostr import Sonnette, charger_cle, fichier_cle_valide, relais_valides
from .synthese import Synthetiseur, Travailleur


def afficher(donnees) -> None:
    click.echo(json.dumps(donnees, ensure_ascii=False, indent=2))


@click.group()
@click.option("--config", "chemin_config", help="Fichier config.yaml (défaut : NABZ_VOIX_CONFIG).")
@click.pass_context
def cli(ctx, chemin_config):
    """Serveur de voix des Nabaztag."""
    logging.basicConfig(level=logging.INFO, format="%(asctime)s %(levelname)s %(name)s %(message)s")
    ctx.obj = configuration.charger(chemin_config)


def creer_sonnette(config) -> Sonnette | None:
    """La sonnette Nostr, lancée, si la configuration donne des relais (section nostr)."""
    try:
        if config.nostr.get("cle"):
            # L'ancien nom du réglage : l'ignorer ferait une autre clé, inconnue des relais.
            raise ValueError("nostr.cle s'appelle maintenant nostr.fichier_cle")
        relais = relais_valides(config.nostr.relais)
        if not relais:
            return None
        fichier = fichier_cle_valide(config.nostr.fichier_cle)
        sonnette = Sonnette(charger_cle(fichier or Path(config.donnees) / "nostr.key"), relais)
    except ValueError as erreur:
        raise click.ClickException(str(erreur)) from None
    sonnette.start()
    logging.getLogger(__name__).info("sonnette Nostr sur %s", ", ".join(relais))
    return sonnette


@cli.command()
@click.pass_obj
def servir(config):
    """Lance la synthèse et les API publique (lapins) et d'administration."""
    jeton_admin = config.admin.jeton
    if not jeton_admin or len(jeton_admin) < 32:
        raise click.ClickException(
            "NABZ_VOIX_JETON_ADMIN manquant ou trop court (32 caractères au moins)"
        )
    base = Base(config.donnees)
    sonnette = creer_sonnette(config)
    synthetiseur = Synthetiseur(config.voix, config.tons)
    travailleur = Travailleur(
        base, synthetiseur, timedelta(days=config.messages.duree_vie_jours), sonnette=sonnette
    )
    travailleur.start()
    limiteur = securite.LimiteurEssais(
        config.enrolement.essais_max, config.enrolement.fenetre_minutes * 60
    )
    serveurs = [
        uvicorn.Server(
            uvicorn.Config(
                creer_app_publique(base, limiteur, config, lambda: travailleur.sain, sonnette),
                host="0.0.0.0",
                port=config.public.port,
                # L'adresse du client est lue dans X-Real-IP, pour le proxy inverse
                # seulement (api.adresse_client) : uvicorn ne doit croire aucun en-tête.
                proxy_headers=False,
                server_header=False,
            )
        ),
        uvicorn.Server(
            uvicorn.Config(
                creer_app_admin(base, jeton_admin, config),
                host="0.0.0.0",
                port=config.admin.port,
                server_header=False,
            )
        ),
    ]

    async def lancer():
        await asyncio.gather(*(serveur.serve() for serveur in serveurs))

    asyncio.run(lancer())


@cli.command()
@click.option("--nom", help="Nom donné au lapin (sinon celui saisi sur le lapin).")
@click.option("--heures", type=click.IntRange(1, 24 * 30), help="Validité du code.")
@click.pass_obj
def code(config, nom, heures):
    """Crée un code d'enrôlement à usage unique."""
    validite = timedelta(hours=heures or config.enrolement.validite_heures)
    valeur, expire = Base(config.donnees).creer_code(nom, validite)
    click.echo(f"Code : {valeur}")
    click.echo(f"Valable jusqu'au {expire.astimezone():%d/%m/%Y %H:%M}, une seule fois.")


@cli.command()
@click.pass_obj
def lapins(config):
    """Liste les lapins enrôlés."""
    afficher(Base(config.donnees).lister_lapins())


@cli.command()
@click.argument("lapin_id", type=int)
@click.pass_obj
def revoquer(config, lapin_id):
    """Révoque un lapin : son jeton cesse de fonctionner."""
    if not Base(config.donnees).revoquer(lapin_id):
        raise click.ClickException("lapin inconnu ou déjà révoqué")
    click.echo(f"Lapin {lapin_id} révoqué.")


@cli.command()
@click.argument("texte")
@click.option(
    "--lapin", "ids", type=int, multiple=True, help="Destinataire (répétable ; défaut : tous)."
)
@click.option(
    "--ton", type=click.Choice(TONS), default=TON_DEFAUT, show_default=True, help="Ton de la voix."
)
@click.pass_obj
def dire(config, texte, ids, ton):
    """Met un message dans la file de synthèse."""
    try:
        texte = texte_valide(texte, config.messages.longueur_max)
        message_id = Base(config.donnees).ajouter_message(texte, list(ids) or None, ton=ton)
    except ValueError as erreur:
        raise click.ClickException(str(erreur)) from None
    click.echo(f"Message {message_id} en file de synthèse.")


@cli.command()
@click.pass_obj
def messages(config):
    """Liste les derniers messages et leur état."""
    afficher(Base(config.donnees).lister_messages())
