"""API HTTP : publique (lapins, exposée sur Internet) et administration (réseau local seulement)."""

import ipaddress
from collections.abc import Callable
from datetime import timedelta
from pathlib import Path
from typing import Annotated

from fastapi import Depends, FastAPI, HTTPException, Request
from fastapi.responses import FileResponse, JSONResponse
from pydantic import BaseModel, Field, StringConstraints

from . import securite
from .base import (
    TON_DEFAUT,
    Base,
    CleNostrPrise,
    CodeInvalide,
    Lapin,
    LimiteAtteinte,
    Ton,
    texte_valide,
)
from .nostr import Sonnette, cle_publique_valide

# Bornes de forme, vérifiées avant tout traitement ; la longueur réelle d'un texte est
# celle de la configuration (messages.longueur_max), plus courte.
TEXTE_MAX_ABSOLU = 2000
DESTINATAIRES_MAX = 50

Texte = Annotated[str, StringConstraints(min_length=1, max_length=TEXTE_MAX_ABSOLU)]
Nom = Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=60)]


def adresse_client(request: Request, reseaux_proxy) -> str:
    """Adresse du client : X-Real-IP si la requête vient du proxy inverse, sinon l'adresse
    de connexion.

    Le proxy écrase X-Real-IP avec l'adresse qu'il voit ; seuls ses réseaux
    (public.reseaux_proxy) sont crus.
    """
    directe = request.client.host if request.client else "?"
    try:
        via_proxy = any(ipaddress.ip_address(directe) in reseau for reseau in reseaux_proxy)
    except ValueError:
        via_proxy = False
    if via_proxy:
        return request.headers.get("x-real-ip", directe)
    return directe


def jeton_porteur(request: Request) -> str:
    entete = request.headers.get("authorization", "")
    schema, _, jeton = entete.partition(" ")
    if schema.lower() != "bearer" or not jeton:
        raise HTTPException(401, "jeton manquant", headers={"WWW-Authenticate": "Bearer"})
    return jeton.strip()


def verifier_texte(texte: str, config) -> str:
    """Texte nettoyé, ou erreur 422 s'il est vide ou trop long."""
    try:
        return texte_valide(texte, config.messages.longueur_max)
    except ValueError as erreur:
        raise HTTPException(422, str(erreur)) from None


def fichier_audio(chemin: Path, nom: str) -> FileResponse:
    return FileResponse(chemin, media_type="audio/mpeg", filename=nom)


class NouveauMessage(BaseModel):
    texte: Texte
    lapins: list[int] | None = Field(default=None, max_length=DESTINATAIRES_MAX)  # None : tous
    ton: Ton = TON_DEFAUT


# ---------- API publique (lapins) ----------
class DemandeEnrolement(BaseModel):
    code: Annotated[str, StringConstraints(strip_whitespace=True, min_length=10, max_length=40)]
    nom: Nom


class Annonce(BaseModel):
    texte: Texte
    ton: Ton = TON_DEFAUT


class CleNostr(BaseModel):
    cle: Annotated[str, StringConstraints(min_length=64, max_length=64)]


def creer_app_publique(
    base: Base,
    limiteur: securite.LimiteurEssais,
    config,
    synthese_saine: Callable[[], bool] = lambda: True,
    sonnette: Sonnette | None = None,
) -> FastAPI:
    app = FastAPI(title="nabz-voix", docs_url=None, redoc_url=None, openapi_url=None)
    reseaux_proxy = [ipaddress.ip_network(r) for r in config.public.reseaux_proxy]
    taille_max = config.public.taille_max_octets
    limites = [
        (timedelta(hours=1), config.envoi.max_par_heure),
        (timedelta(days=1), config.envoi.max_par_jour),
    ]

    @app.middleware("http")
    async def limiter_taille(request: Request, suite):
        """Refuse les corps trop gros avant de les lire (le jeton n'est vérifié qu'après)."""
        if request.method in ("POST", "PUT", "PATCH"):
            longueur = request.headers.get("content-length")
            if longueur is None or not longueur.isdigit():
                return JSONResponse({"detail": "longueur du corps requise"}, status_code=411)
            if int(longueur) > taille_max:
                return JSONResponse({"detail": "corps trop gros"}, status_code=413)
        return await suite(request)

    def lapin_authentifie(jeton: Annotated[str, Depends(jeton_porteur)]) -> Lapin:
        lapin = base.lapin_par_jeton(jeton)
        if lapin is None:
            raise HTTPException(401, "jeton inconnu ou révoqué")
        return lapin

    LapinConnecte = Annotated[Lapin, Depends(lapin_authentifie)]

    @app.get("/api/v1/sante")
    def sante():
        """Le serveur répond et le fil de synthèse travaille (503 sinon)."""
        if not synthese_saine():
            return JSONResponse({"ok": False, "detail": "synthèse indisponible"}, 503)
        return {"ok": True}

    @app.post("/api/v1/enrolement")
    def enrolement(demande: DemandeEnrolement, request: Request):
        client = adresse_client(request, reseaux_proxy)
        if limiteur.bloque(client):
            raise HTTPException(429, "trop d'essais, réessayez plus tard")
        try:
            lapin, jeton = base.enroler(demande.code, demande.nom)
        except CodeInvalide:
            limiteur.echec(client)
            raise HTTPException(403, "code d'enrôlement inconnu, expiré ou déjà utilisé") from None
        return {"lapin_id": lapin.id, "nom": lapin.nom, "jeton": jeton}

    @app.get("/api/v1/messages")
    def messages(lapin: LapinConnecte):
        return {
            "lapin": lapin.nom,
            "messages": [
                {**message, "audio": f"/api/v1/messages/{message['id']}/audio"}
                for message in base.messages_pour(lapin.id)
            ],
        }

    @app.get("/api/v1/lapins")
    def lapins(lapin: LapinConnecte):
        """Destinataires possibles : lapins actifs, numéro et nom."""
        return {"lapins": base.lister_lapins_actifs()}

    @app.post("/api/v1/messages")
    def ecrire(message: NouveauMessage, lapin: LapinConnecte):
        """Un lapin écrit à un ou plusieurs lapins."""
        texte = verifier_texte(message.texte, config)
        try:
            message_id = base.ajouter_message(
                texte, message.lapins, expediteur_id=lapin.id, limites=limites, ton=message.ton
            )
        except LimiteAtteinte:
            raise HTTPException(429, "trop de messages demandés, réessayez plus tard") from None
        except ValueError as erreur:
            raise HTTPException(422, str(erreur)) from None
        return {"id": message_id}

    @app.post("/api/v1/annonces")
    def annoncer(annonce: Annonce, lapin: LapinConnecte):
        """Le lapin fait synthétiser un texte pour lui seul (ex. un vœu d'anniversaire)."""
        texte = verifier_texte(annonce.texte, config)
        try:
            return {"id": base.ajouter_annonce(texte, lapin.id, limites=limites, ton=annonce.ton)}
        except LimiteAtteinte:
            raise HTTPException(429, "trop de messages demandés, réessayez plus tard") from None

    @app.get("/api/v1/annonces/{annonce_id}")
    def etat_annonce(annonce_id: int, lapin: LapinConnecte):
        """Statut (attente, synthese, pret, erreur) ; lien vers l'audio quand il est prêt."""
        annonce = base.annonce_de(annonce_id, lapin.id)
        if annonce is None:
            raise HTTPException(404, "annonce inconnue")
        if annonce["statut"] == "erreur":
            annonce["erreur"] = "la synthèse a échoué"  # le détail reste dans le journal
        if annonce["statut"] == "pret":
            annonce["audio"] = f"/api/v1/annonces/{annonce_id}/audio"
        return annonce

    @app.get("/api/v1/annonces/{annonce_id}/audio")
    def audio_annonce(annonce_id: int, lapin: LapinConnecte):
        annonce = base.annonce_de(annonce_id, lapin.id)
        chemin = base.chemin_audio(annonce_id)
        if annonce is None or annonce["statut"] != "pret" or not chemin.exists():
            raise HTTPException(404, "annonce inconnue")
        return fichier_audio(chemin, f"{annonce_id}.mp3")

    @app.put("/api/v1/nostr")
    def nostr(demande: CleNostr, lapin: LapinConnecte):
        """Sonnette : le lapin donne sa clé publique Nostr ; le serveur rend la sienne et les
        relais où il sonne (404 : pas de sonnette sur ce serveur ; 409 : clé d'un autre lapin)."""
        if sonnette is None:
            raise HTTPException(404, "pas de sonnette sur ce serveur")
        if not cle_publique_valide(demande.cle):
            raise HTTPException(422, "clé Nostr invalide")
        try:
            base.enregistrer_cle_nostr(lapin.id, demande.cle)
        except CleNostrPrise:
            raise HTTPException(409, "clé Nostr déjà donnée par un autre lapin") from None
        return {"cle": sonnette.cle_publique, "relais": sonnette.relais}

    @app.get("/api/v1/messages/{message_id}/audio")
    def audio(message_id: int, lapin: LapinConnecte):
        chemin = base.chemin_audio(message_id)
        if not base.destine_a(message_id, lapin.id) or not chemin.exists():
            raise HTTPException(404, "message inconnu")
        return fichier_audio(chemin, f"{message_id}.mp3")

    @app.post("/api/v1/messages/{message_id}/remis")
    def remis(message_id: int, lapin: LapinConnecte):
        if not base.marquer_remis(message_id, lapin.id):
            raise HTTPException(404, "message inconnu ou déjà remis")
        return {"ok": True}

    return app


# ---------- API d'administration ----------
class DemandeCode(BaseModel):
    nom: Nom | None = None
    validite_heures: int | None = Field(default=None, ge=1, le=24 * 30)


def creer_app_admin(base: Base, jeton_admin: str, config) -> FastAPI:
    app = FastAPI(title="nabz-voix (administration)")

    def admin(jeton: Annotated[str, Depends(jeton_porteur)]) -> None:
        if not securite.jetons_egaux(jeton, jeton_admin):
            raise HTTPException(401, "jeton d'administration invalide")

    Admin = Annotated[None, Depends(admin)]

    @app.post("/admin/codes")
    def nouveau_code(demande: DemandeCode, _: Admin):
        heures = demande.validite_heures or config.enrolement.validite_heures
        code, expire = base.creer_code(demande.nom, timedelta(hours=heures))
        return {"code": code, "expire_le": expire.isoformat(timespec="seconds")}

    @app.get("/admin/lapins")
    def lapins(_: Admin):
        return {"lapins": base.lister_lapins()}

    @app.post("/admin/lapins/{lapin_id}/revoquer")
    def revoquer(lapin_id: int, _: Admin):
        if not base.revoquer(lapin_id):
            raise HTTPException(404, "lapin inconnu ou déjà révoqué")
        return {"ok": True}

    @app.post("/admin/messages")
    def nouveau_message(demande: NouveauMessage, _: Admin):
        texte = verifier_texte(demande.texte, config)
        try:
            message_id = base.ajouter_message(texte, demande.lapins, ton=demande.ton)
        except ValueError as erreur:
            raise HTTPException(422, str(erreur)) from None
        return {"id": message_id}

    @app.get("/admin/messages")
    def messages(_: Admin):
        return {"messages": base.lister_messages()}

    return app
