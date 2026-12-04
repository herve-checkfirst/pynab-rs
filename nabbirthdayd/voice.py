"""
Birthday wishes said with the rabbit's voice, before the song.

The message server is the one of nabmessagesd (the rabbit must be enrolled in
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
# Delay before checking a requested synthesis again, and before retrying
# after a server error (unreachable, too many requests).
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
OFF = "off"  # rabbit not enrolled on a message server


def wish_text(name: str, wish: str) -> str:
    """The text said: the custom wish (or the default one), with the name."""
    return (wish.strip() or DEFAULT_WISH).replace(PLACEHOLDER, name)


def file_key(text: str) -> str:
    return hashlib.sha256(text.encode("utf8")).hexdigest()[:16]


def voice_path(text: str) -> Path:
    return VOICES_DIR / f"{file_key(text)}.mp3"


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
