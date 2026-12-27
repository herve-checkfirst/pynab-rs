"""
Birthday wishes said with the rabbit's voice, before the song.

The voice server is the one of nabmessagesd (the rabbit must be enrolled in
the Messages card). Each wish is synthesized in advance, as an announcement
for this rabbit only (synthesis takes tens of seconds), and kept in
sounds/nabbirthdayd/voices/ under a name derived from its text: a new text
gets a new file, and perform() finds the file from the text alone.

The voice speaks French (voice and model of the server), hence the French
default wish.
"""

from __future__ import annotations

import datetime
import hashlib
from pathlib import Path

DEFAULT_WISH = "Joyeux anniversaire {prénom} !"
PLACEHOLDER = "{prénom}"
WISH_MAX_LENGTH = 200
VOICES_DIR = (
    Path(__file__).resolve().parent / "sounds" / "nabbirthdayd" / "voices"
)
RESOURCE = "nabbirthdayd/voices/{}.mp3"
# Delay before checking a requested synthesis again, and before retrying
# after a server error (unreachable, too many requests).
CHECK_DELAY_S = 30
RETRY_DELAY_S = 600
# A synthesis refused by the server is tried again after this delay (the
# failure may be temporary: server out of memory…).
RETRY_FAILED = datetime.timedelta(days=1)

# What to do for a wish (next_action).
READY = "ready"
REQUEST = "request"
CHECK = "check"
FAILED = "failed"
# What the settings card shows (status).
PREPARING = "preparing"
OFF = "off"  # rabbit not enrolled on a voice server


def wish_text(name: str, wish: str) -> str:
    """The text said: the custom wish (or the default one), with the name."""
    return (wish.strip() or DEFAULT_WISH).replace(PLACEHOLDER, name)


def file_key(text: str) -> str:
    return hashlib.sha256(text.encode("utf8")).hexdigest()[:16]


def voice_path(text: str) -> Path:
    return VOICES_DIR / f"{file_key(text)}.mp3"


def voice_resource(text: str) -> str:
    """Resource name for nabd (it looks into every service's sounds)."""
    return RESOURCE.format(file_key(text))


def next_action(
    text: str,
    ready: bool,
    request_id: int | None,
    request_text: str,
    failed_at: datetime.datetime | None,
    now: datetime.datetime,
) -> str:
    """
    What to do for a wish: nothing (READY: the file exists; FAILED: the
    server could not synthesize this text, try again tomorrow), CHECK the
    synthesis requested for this text, or REQUEST it.
    """
    if ready:
        return READY
    if request_text == text:
        if request_id is not None:
            return CHECK
        if failed_at is not None and now - failed_at < RETRY_FAILED:
            return FAILED
    return REQUEST


def status(birthday, enrolled: bool, now: datetime.datetime) -> str:
    """READY, PREPARING, FAILED or OFF, for the settings card."""
    text = birthday.wish_text()
    action = next_action(
        text,
        voice_path(text).exists(),
        birthday.voice_request,
        birthday.voice_request_text,
        birthday.voice_failed_at,
        now,
    )
    if action == READY:
        return READY
    if not enrolled:
        return OFF
    return FAILED if action == FAILED else PREPARING


def remove_unused_files(texts: set[str]) -> None:
    """Delete the wishes no birthday says any more, and unfinished downloads."""
    kept = {f"{file_key(text)}.mp3" for text in texts}
    for path in VOICES_DIR.glob("*"):
        if path.suffix == ".part" or (
            path.suffix == ".mp3" and path.name not in kept
        ):
            path.unlink(missing_ok=True)


def prepare_voices() -> float | None:
    """
    Request, follow and download the wishes (blocking: database and HTTP).

    Returns the delay in seconds before the next call, or None when there is
    nothing left to do until the birthdays change.
    """
    from nabmessagesd import client
    from nabmessagesd.models import Config as MessagesConfig

    from .models import Birthday

    messages_config = MessagesConfig.load()
    birthdays = list(Birthday.objects.all())
    remove_unused_files({b.wish_text() for b in birthdays})
    if not messages_config.enrolled:
        return RETRY_DELAY_S  # the rabbit may be enrolled in the meantime
    server, token = messages_config.server_url, messages_config.token
    now = datetime.datetime.now(datetime.timezone.utc)
    delays = []
    for birthday in birthdays:
        text = birthday.wish_text()
        action = next_action(
            text,
            voice_path(text).exists(),
            birthday.voice_request,
            birthday.voice_request_text,
            birthday.voice_failed_at,
            now,
        )
        try:
            if action == REQUEST:
                birthday.voice_request = client.announce(server, token, text)
                birthday.voice_request_text = text
                birthday.voice_error = ""
                birthday.voice_failed_at = None
                delays.append(CHECK_DELAY_S)
            elif action == CHECK:
                state = client.announcement_state(
                    server, token, birthday.voice_request
                )
                if state.status == client.READY_STATUS:
                    VOICES_DIR.mkdir(parents=True, exist_ok=True)
                    client.download_announcement_audio(
                        server, token, state.id, voice_path(text)
                    )
                    birthday.voice_request = None
                    birthday.voice_error = ""
                elif state.status == client.FAILED_STATUS:
                    birthday.voice_request = None
                    birthday.voice_error = state.error[:300]
                    birthday.voice_failed_at = now
                else:
                    delays.append(CHECK_DELAY_S)
            elif action == FAILED:
                retry_at = birthday.voice_failed_at + RETRY_FAILED
                delays.append((retry_at - now).total_seconds())
                continue
            else:
                continue
        except client.ServerError as error:
            if error.status == 404:
                # The server forgot the request (purged): ask again.
                birthday.voice_request = None
                birthday.voice_request_text = ""
                delays.append(CHECK_DELAY_S)
            else:
                birthday.voice_error = str(error)[:300]
                delays.append(RETRY_DELAY_S)
        # Only these fields, and no error if the birthday was deleted
        # meanwhile: the settings card may change it at any time.
        Birthday.objects.filter(id=birthday.id).update(
            voice_request=birthday.voice_request,
            voice_request_text=birthday.voice_request_text,
            voice_error=birthday.voice_error,
            voice_failed_at=birthday.voice_failed_at,
        )
    return min(delays, default=None)
