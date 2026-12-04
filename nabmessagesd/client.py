"""
HTTP client of the message server (no database, no Django).

The rabbit polls the server: enrolment with a one-time code, then a bearer
token for every call. The server speaks French (texte, nom, statut…): this
module is the only one to know its field names, and returns English named
tuples to the rest of pynab.

The server is reachable from the Internet: its answers are not trusted
blindly. Redirections are not followed, audio paths are built here from
message numbers, and every failure becomes a ServerError.
"""

from __future__ import annotations

import ipaddress
from typing import NamedTuple
from urllib.parse import urlsplit

import requests

TIMEOUT_S = 20
API = "/api/v1"
# Limits of the server (configuration of the message server).
MESSAGE_MAX_LENGTH = 300
RABBIT_NAME_MAX_LENGTH = 60


class ServerError(Exception):
    """
    The message server refused the request (status: HTTP code), could not be
    reached or gave an unexpected answer (status: None).
    """

    def __init__(self, message: str, status: int | None = None):
        super().__init__(message)
        self.status = status


class Enrolment(NamedTuple):
    rabbit_id: int
    name: str
    token: str


class Rabbit(NamedTuple):
    id: int
    name: str


WAITING_STATUS = "waiting"
READY_STATUS = "ready"
FAILED_STATUS = "failed"
_STATUSES = {
    "attente": WAITING_STATUS,
    "synthese": WAITING_STATUS,
    "pret": READY_STATUS,
    "erreur": FAILED_STATUS,
}


def _is_private(host: str) -> bool:
    if host == "localhost" or host.endswith((".local", ".lan", ".vpn")):
        return True
    try:
        return ipaddress.ip_address(host).is_private
    except ValueError:
        return False


def normalize_url(url: str) -> str:
    """
    Return the server base URL (https://host[:port]) or raise ValueError.
    Plain http is only accepted on a private network: the token would
    otherwise travel in clear text.
    """
    parts = urlsplit(url.strip())
    if not parts.hostname or parts.scheme not in ("https", "http"):
        raise ValueError(f"invalid server URL: {url}")
    if parts.scheme == "http" and not _is_private(parts.hostname):
        raise ValueError(f"https required: {url}")
    if parts.path not in ("", "/") or parts.query or parts.fragment:
        raise ValueError(f"server URL must not have a path: {url}")
    return f"{parts.scheme}://{parts.netloc}"


def _detail(response) -> str:
    """Error message of the server (FastAPI: a text, or a list of errors)."""
    try:
        detail = response.json().get("detail", "")
    except (ValueError, AttributeError):
        return response.text[:200]
    if isinstance(detail, list):
        return "; ".join(str(item.get("msg", item)) for item in detail)[:200]
    return str(detail)[:200]


def _call(method: str, url: str, token: str | None = None, **kwargs):
    headers = {"Authorization": f"Bearer {token}"} if token else {}
    try:
        response = requests.request(
            method,
            url,
            headers=headers,
            timeout=TIMEOUT_S,
            allow_redirects=False,
            **kwargs,
        )
    except requests.RequestException as error:
        raise ServerError(f"server unreachable: {error}") from error
    if response.status_code >= 300:
        raise ServerError(
            f"HTTP {response.status_code}: {_detail(response)}",
            response.status_code,
        )
    return response


def _json(response) -> dict:
    try:
        data = response.json()
    except ValueError as error:
        raise ServerError("unexpected answer (not JSON)") from error
    if not isinstance(data, dict):
        raise ServerError("unexpected answer")
    return data


def _read(data: dict, convert):
    """Fields of an answer, or ServerError if the server sent something else."""
    try:
        return convert(data)
    except (KeyError, TypeError, ValueError) as error:
        raise ServerError(f"unexpected answer ({error!r})") from error


def enrol(server: str, code: str, name: str) -> Enrolment:
    """Exchange a one-time code for this rabbit's token."""
    data = _json(
        _call(
            "POST",
            f"{server}{API}/enrolement",
            json={"code": code, "nom": name},
        )
    )
    return _read(
        data,
        lambda d: Enrolment(
            int(d["lapin_id"]), str(d["nom"]), str(d["jeton"])
        ),
    )


def list_rabbits(server: str, token: str) -> list[Rabbit]:
    """Active rabbits (not revoked) that can receive a message."""
    data = _json(_call("GET", f"{server}{API}/lapins", token))
    return _read(
        data,
        lambda d: [Rabbit(int(r["id"]), str(r["nom"])) for r in d["lapins"]],
    )


def send_message(
    server: str, token: str, text: str, rabbit_ids: list[int] | None
) -> int:
    """Write a message to these rabbits (None: every rabbit); return its id."""
    data = _json(
        _call(
            "POST",
            f"{server}{API}/messages",
            token,
            json={"texte": text, "lapins": rabbit_ids},
        )
    )
    return _read(data, lambda d: int(d["id"]))
