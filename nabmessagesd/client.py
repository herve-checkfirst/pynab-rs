"""
HTTP client of the voice server nabz-voix (no database, no Django).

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
from pathlib import Path
from typing import NamedTuple
from urllib.parse import urlsplit

import requests

TIMEOUT_S = 20
MAX_AUDIO_BYTES = 5 * 1024 * 1024
API = "/api/v1"
# Limits of the server (config.yaml of nabz-voix).
MESSAGE_MAX_LENGTH = 300
RABBIT_NAME_MAX_LENGTH = 60


class ServerError(Exception):
    """
    The voice server refused the request (status: HTTP code), could not be
    reached or gave an unexpected answer (status: None).
    """

    def __init__(self, message: str, status: int | None = None):
        super().__init__(message)
        self.status = status


class Enrolment(NamedTuple):
    rabbit_id: int
    name: str
    token: str


class Message(NamedTuple):
    id: int
    text: str
    sender: str  # name of the rabbit that wrote it, "" for the administrator


class Rabbit(NamedTuple):
    id: int
    name: str


class Announcement(NamedTuple):
    """State of an announcement (text said for this rabbit only)."""

    id: int
    status: str  # WAITING_STATUS, READY_STATUS or FAILED_STATUS
    error: str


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


def fetch_messages(server: str, token: str) -> list[Message]:
    """Messages ready for this rabbit and not delivered yet."""
    data = _json(_call("GET", f"{server}{API}/messages", token))
    return _read(
        data,
        lambda d: [
            Message(
                int(m["id"]),
                str(m["texte"])[:MESSAGE_MAX_LENGTH],
                str(m.get("de") or "")[:RABBIT_NAME_MAX_LENGTH],
            )
            for m in d["messages"]
        ],
    )


def _download(server: str, token: str, audio_path: str, path: Path) -> None:
    """Download an mp3 (at most MAX_AUDIO_BYTES) to path, atomically."""
    temporary = path.with_suffix(".part")
    try:
        response = _call("GET", f"{server}{audio_path}", token, stream=True)
        size = 0
        with open(temporary, "wb") as file:
            for chunk in response.iter_content(65536):
                size += len(chunk)
                if size > MAX_AUDIO_BYTES:
                    raise ServerError("audio file too large")
                file.write(chunk)
        temporary.replace(path)
    except requests.RequestException as error:
        raise ServerError(f"download interrupted: {error}") from error
    finally:
        temporary.unlink(missing_ok=True)


def download_message_audio(
    server: str, token: str, message_id: int, path: Path
) -> None:
    _download(server, token, f"{API}/messages/{int(message_id)}/audio", path)


def download_announcement_audio(
    server: str, token: str, announcement_id: int, path: Path
) -> None:
    _download(
        server, token, f"{API}/annonces/{int(announcement_id)}/audio", path
    )


def acknowledge(server: str, token: str, message_id: int) -> None:
    """Tell the server the message was handed to the rabbit."""
    _call("POST", f"{server}{API}/messages/{int(message_id)}/remis", token)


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


def announce(server: str, token: str, text: str) -> int:
    """
    Ask the server to say a text for this rabbit only (an announcement,
    never delivered as a message); return its id.
    """
    data = _json(
        _call("POST", f"{server}{API}/annonces", token, json={"texte": text})
    )
    return _read(data, lambda d: int(d["id"]))


def announcement_state(
    server: str, token: str, announcement_id: int
) -> Announcement:
    data = _json(
        _call("GET", f"{server}{API}/annonces/{int(announcement_id)}", token)
    )
    return _read(
        data,
        lambda d: Announcement(
            int(d["id"]),
            _STATUSES[d["statut"]],
            str(d.get("erreur") or ""),
        ),
    )
