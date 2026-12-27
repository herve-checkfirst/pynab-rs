"""
Tools of the nabz theme (static/nabweb/nabz/nabz-outils.js): speaker volume,
sounds of the rabbit, and the "shut down" NFC tag.

Everything runs on the rabbit itself (nabweb runs as root): no server is
needed. POST requests are protected by Django's CSRF check; the shutdown
URL, called by the webhook of an NFC tag (GET, no token), only answers
requests made by the rabbit itself. Answers follow the convention of nabweb:
{"status": "ok", ...} or {"status": "error", "message": ...}.
"""

from __future__ import annotations

import asyncio
import datetime
import json
import random
import re
import subprocess
import time
from pathlib import Path

from django.conf import settings
from django.http import JsonResponse
from django.views.generic import View

from nabd.i18n import Config

from .views import NabdConnection, NabWebShutdownView

# Speaker volume (0-100), set through tagtagtag-mixerd: the daemon puts back its
# own mixer values on every change, so a plain `amixer sset` has no effect.
VOLUME_TOOL = "/usr/local/sbin/nabz-volume"
SOUND_EXTENSIONS = (".mp3", ".wav", ".ogg")
# Sound or folder of sounds, as nabd names them: app/…/file.mp3.
SOUND_PATH = re.compile(r"^[A-Za-z0-9_][A-Za-z0-9_./-]{0,200}$")
LOCALE_DIR = re.compile(r"^[a-z][a-z]_[A-Z][A-Z]/")
LOCAL_ADDRESSES = ("127.0.0.1", "::1")
SHUTDOWN_MODES = ("shutdown", "reboot")  # modes of nabd
REQUEST_ID = "nabz"
PLAY_EXPIRATION = datetime.timedelta(minutes=2)
# nabd answers a command at the end of the playback: the answer is not
# awaited longer than this (nabweb has a single worker), the sound is then
# considered as started.
PLAY_WAIT_S = 2.0
SUBPROCESS_TIMEOUT_S = 10


def ok(**data):
    return JsonResponse({"status": "ok", **data})


def error(status, message):
    return JsonResponse({"status": "error", "message": message}, status=status)


# ---------- Pure helpers ----------
def parse_volume(output: str) -> int | None:
    """Volume printed by nabz-volume (0-100), or None."""
    match = re.fullmatch(r"\s*(\d{1,3})\s*", output)
    volume = int(match.group(1)) if match else None
    return volume if volume is not None and volume <= 100 else None


def valid_sound_path(value) -> bool:
    """A sound or a folder of sounds, never outside the sounds (no "..")."""
    return (
        isinstance(value, str)
        and SOUND_PATH.match(value) is not None
        and ".." not in value.split("/")
    )


def sound_resources(base_dir: Path, locale: str) -> list[str]:
    """
    Playable resources (format nabd: app/…/file.mp3) of every service, as
    nabd finds them: in the rabbit's language, or common to all languages.
    """
    resources = set()
    for sounds in base_dir.glob("*/sounds"):
        for path in sounds.rglob("*"):
            if path.suffix not in SOUND_EXTENSIONS or not path.is_file():
                continue
            relative = path.relative_to(sounds).as_posix()
            if relative.startswith(locale + "/"):
                resources.add(relative[len(locale) + 1 :])
            elif not LOCALE_DIR.match(relative):
                resources.add(relative)
    return sorted(resources)


def folders(resources: list[str]) -> list[dict]:
    """Folders and their number of sounds: [{folder, count}]."""
    counts: dict[str, int] = {}
    for resource in resources:
        folder = resource.rpartition("/")[0]
        counts[folder] = counts.get(folder, 0) + 1
    return [{"folder": f, "count": n} for f, n in sorted(counts.items())]


def folder_sounds(base_dir: Path, locale: str, folder: str) -> list[str]:
    """
    Sounds directly in a folder, as nabd finds them: in the rabbit's
    language, or common to all languages. Reads that folder only.
    """
    names = set()
    for sounds in base_dir.glob("*/sounds"):
        for directory in (sounds / locale / folder, sounds / folder):
            if directory.is_dir():
                names.update(
                    path.name
                    for path in directory.iterdir()
                    if path.suffix in SOUND_EXTENSIONS and path.is_file()
                )
    return [f"{folder}/{name}" for name in sorted(names)]


# The list of folders reads every sound of every service (seconds on a
# Pi Zero): it is kept for a while.
_FOLDERS_CACHE: dict[str, tuple[float, list[dict]]] = {}
FOLDERS_CACHE_S = 600


def all_folders() -> list[dict]:
    locale = Config.load().locale
    cached = _FOLDERS_CACHE.get(locale)
    if cached is None or time.monotonic() - cached[0] > FOLDERS_CACHE_S:
        resources = sound_resources(Path(settings.BASE_DIR), locale)
        cached = (time.monotonic(), folders(resources))
        _FOLDERS_CACHE[locale] = cached
    return cached[1]


def sounds_of(folder: str) -> list[str]:
    return folder_sounds(Path(settings.BASE_DIR), Config.load().locale, folder)


def client_address(request) -> str:
    """
    Address of the client: the local nginx proxies every request and appends
    it to X-Forwarded-For (the last value is the one nginx saw).
    """
    forwarded = request.META.get("HTTP_X_FORWARDED_FOR", "")
    if forwarded:
        return forwarded.split(",")[-1].strip()
    return request.META.get("REMOTE_ADDR", "")


def json_body(request) -> dict:
    try:
        body = json.loads(request.body)
    except ValueError:
        return {}
    return body if isinstance(body, dict) else {}


# ---------- nabd ----------
async def _send_and_wait(reader, writer, packet, wait_s):
    packet = dict(packet, request_id=REQUEST_ID)
    writer.write((json.dumps(packet) + "\r\n").encode("utf8"))
    await writer.drain()
    try:
        while True:
            line = await asyncio.wait_for(reader.readline(), wait_s)
            if not line:
                return {"status": "error", "message": "nabd closed"}
            answer = json.loads(line.decode("utf8"))
            if (
                answer.get("type") == "response"
                and answer.get("request_id") == REQUEST_ID
            ):
                return answer
    except asyncio.TimeoutError:
        return {"status": "ok"}  # still playing


def send_to_nabd(packet, wait_s):
    return asyncio.run(
        NabdConnection.transaction(_send_and_wait, packet, wait_s)
    )


# ---------- Views ----------
class NabzVolumeView(View):
    """GET: speaker volume (0-100); POST {"volume": N}: set and keep it."""

    @staticmethod
    def run_tool(*arguments):
        """Volume after running nabz-volume (with a value: set it), or None."""
        result = subprocess.run(
            [VOLUME_TOOL, *arguments],
            capture_output=True,
            text=True,
            check=False,
            timeout=SUBPROCESS_TIMEOUT_S,
        )
        return parse_volume(result.stdout) if result.returncode == 0 else None

    def get(self, request, *args, **kwargs):
        volume = self.run_tool()
        if volume is None:
            return error(503, "volume unavailable")
        return ok(volume=volume)

    def post(self, request, *args, **kwargs):
        volume = json_body(request).get("volume")
        # type(…) is int: a bool is an int for isinstance.
        if type(volume) is not int or not 0 <= volume <= 100:
            return error(400, "volume: 0-100")
        # Kept after a reboot (mixer.conf of tagtagtag-mixerd).
        volume = self.run_tool(str(volume))
        if volume is None:
            return error(503, "volume unavailable")
        return ok(volume=volume)


class NabzSoundsView(View):
    """GET: sound folders; GET ?folder=…: the sounds of a folder."""

    def get(self, request, *args, **kwargs):
        folder = request.GET.get("folder")
        if folder is None:
            return ok(folders=all_folders())
        if not valid_sound_path(folder):
            return error(400, "invalid folder")
        return ok(sounds=sounds_of(folder))


class NabzPlayView(View):
    """
    POST {"sound": "nabsurprised/a.mp3"}: play this sound on the rabbit;
    POST {"folder": "nabsurprised"}: play one of its sounds at random (a
    wildcard would also pick subfolders and hidden files).
    """

    def post(self, request, *args, **kwargs):
        body = json_body(request)
        if "folder" in body:
            folder = body["folder"]
            choices = sounds_of(folder) if valid_sound_path(folder) else []
            if not choices:
                return error(400, "invalid or empty folder")
            sound = random.choice(choices)
        else:
            sound = body.get("sound")
            if not valid_sound_path(sound) or sound not in sounds_of(
                sound.rpartition("/")[0]
            ):
                return error(400, "unknown sound")
        expiration = (
            datetime.datetime.now(datetime.timezone.utc) + PLAY_EXPIRATION
        )
        answer = send_to_nabd(
            {
                "type": "command",
                "sequence": [{"audio": [sound]}],
                "expiration": expiration.isoformat(),
            },
            PLAY_WAIT_S,
        )
        if answer.get("status") != "ok":
            return error(502, answer.get("message", "nabd"))
        return ok(sound=sound)


class NabzShutdownView(View):
    """
    GET ?mode=shutdown|reboot: shut down or reboot the rabbit. Webhook of
    the "shut down" NFC tag, called by the rabbit itself
    (http://127.0.0.1/nabz/shutdown): refused from any other address.
    """

    def get(self, request, *args, **kwargs):
        if client_address(request) not in LOCAL_ADDRESSES:
            return error(403, "only the rabbit itself (NFC tag)")
        mode = request.GET.get("mode", "shutdown")
        if mode not in SHUTDOWN_MODES:
            return error(400, "mode: shutdown or reboot")
        answer = asyncio.run(NabWebShutdownView().os_shutdown(mode))
        if answer.get("status") != "ok":
            return error(502, answer.get("message", "nabd"))
        return ok(mode=mode)
