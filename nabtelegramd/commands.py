"""
Pairing codes of the Telegram bot, shown by the settings page (the bot itself
is in nabz).
"""

from __future__ import annotations

import datetime
import secrets

# Command menu shown by Telegram (setMyCommands): (command, description).

# Callback data of the buttons: "<kind>:<value>".

# Inline buttons of the menu: rows of (label, callback data).


# Same alphabet as the codes of the message server: no 0/O, 1/I/L.
PAIRING_ALPHABET = "ABCDEFGHJKMNPQRSTUVWXYZ23456789"
PAIRING_VALIDITY = datetime.timedelta(minutes=15)
# Wrong codes tolerated per conversation, for the pending code.
# A message waits this long for its recipient, a confirmation for its "yes".


def now() -> datetime.datetime:
    return datetime.datetime.now(datetime.timezone.utc)


def new_pairing_code() -> str:
    """One-time code, e.g. K7PM-Q3XD (8 random characters, 39 bits)."""
    chars = [secrets.choice(PAIRING_ALPHABET) for _ in range(8)]
    return "".join(chars[:4]) + "-" + "".join(chars[4:])


def code_pending(
    expected: str, expires: datetime.datetime | None, at: datetime.datetime
) -> bool:
    return bool(expected and expires is not None and at < expires)
