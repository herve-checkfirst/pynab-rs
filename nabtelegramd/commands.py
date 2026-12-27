"""
Commands of the Telegram bot: parsing, menu, pairing codes and power actions
(no I/O).

The bot speaks French: it is meant for the family of the rabbit's owner. Its
user-facing texts are therefore written here in French, without gettext.
Command names are French too (they are typed by users); callback data of
the buttons, internal, is English.
"""

from __future__ import annotations

import datetime
import secrets
from typing import NamedTuple

# Command menu shown by Telegram (setMyCommands): (command, description).
COMMANDS = [
    ("etat", "État de santé du lapin"),
    ("message", "Faire dire un message à un lapin"),
    ("dormir", "Endormir le lapin"),
    ("reveiller", "Réveiller le lapin"),
    ("taichi", "Tai chi"),
    ("humeur", "Une humeur au hasard"),
    ("redemarrer", "Redémarrer le lapin"),
    ("eteindre", "Éteindre le lapin"),
    ("aide", "Ce que je sais faire"),
]
NAMES = {command for command, _ in COMMANDS} | {"start"}

# Callback data of the buttons: "<kind>:<value>".
COMMAND = "cmd"  # cmd:<command>
RECIPIENT = "to"  # to:<rabbit id> | to:all | to:cancel
CONFIRM = "confirm"  # confirm:<command> | confirm:cancel
ALL = "all"
CANCEL = "cancel"

# Inline buttons of the menu: rows of (label, callback data).
MENU = [
    [("🩺 État", "cmd:etat"), ("💬 Message", "cmd:message")],
    [("😴 Dormir", "cmd:dormir"), ("☀️ Réveiller", "cmd:reveiller")],
    [("🥋 Tai chi", "cmd:taichi"), ("🎲 Humeur", "cmd:humeur")],
    [("🔄 Redémarrer", "cmd:redemarrer"), ("⏻ Éteindre", "cmd:eteindre")],
]

HELP = (
    "Je suis {name}. Choisis ci-dessous, ou tape une commande :\n"
    "/etat : santé du lapin (mémoire, Wi-Fi, mises à jour…)\n"
    "/message texte : le faire dire, avec sa voix, à un lapin\n"
    "/dormir, /reveiller\n"
    "/taichi, /humeur\n"
    "/redemarrer, /eteindre"
)


class Power(NamedTuple):
    """Reboot or shut-down: words of the bot and mode of nabd."""

    verb: str
    nabd_mode: str
    warning: str
    answer: str


POWER = {
    "eteindre": Power(
        "éteindre",
        "shutdown",
        "\nUne fois éteint, il faudra le débrancher et le rebrancher pour "
        "le rallumer.",
        "Le lapin s'éteint. Bonne nuit ! 💤",
    ),
    "redemarrer": Power(
        "redémarrer",
        "reboot",
        "",
        "Le lapin redémarre, il revient dans 2 à 3 minutes.",
    ),
}

# Same alphabet as the codes of the voice server: no 0/O, 1/I/L.
PAIRING_ALPHABET = "ABCDEFGHJKMNPQRSTUVWXYZ23456789"
PAIRING_VALIDITY = datetime.timedelta(minutes=15)
# Wrong codes tolerated per conversation, for the pending code.
PAIRING_MAX_FAILURES = 5
# A message waits this long for its recipient, a confirmation for its "yes".
PENDING_VALIDITY = datetime.timedelta(minutes=10)
CONFIRM_VALIDITY = datetime.timedelta(minutes=2)


def now() -> datetime.datetime:
    return datetime.datetime.now(datetime.timezone.utc)


def parse(text: str) -> tuple[str | None, str]:
    """
    ("command", "argument") for "/command@bot argument" (the argument may
    start on the next line); (None, text) for plain text and unknown
    commands.
    """
    text = text.strip()
    if not text.startswith("/"):
        return None, text
    head, *rest = text.split(maxsplit=1)
    command = head[1:].partition("@")[0].lower()
    if command not in NAMES:
        return None, text
    return command, rest[0].strip() if rest else ""


def new_pairing_code() -> str:
    """One-time code, e.g. K7PM-Q3XD (8 random characters, 39 bits)."""
    chars = [secrets.choice(PAIRING_ALPHABET) for _ in range(8)]
    return "".join(chars[:4]) + "-" + "".join(chars[4:])


def normalize_code(code: str) -> str:
    """Code as typed or sent by a t.me link (with or without dash)."""
    code = "".join(c for c in code.upper() if c in PAIRING_ALPHABET)
    return f"{code[:4]}-{code[4:]}" if len(code) == 8 else ""


def code_pending(
    expected: str, expires: datetime.datetime | None, at: datetime.datetime
) -> bool:
    return bool(expected and expires is not None and at < expires)


def code_matches(
    entered: str,
    expected: str,
    expires: datetime.datetime | None,
    at: datetime.datetime,
) -> bool:
    """The entered code is the pending pairing code, not expired."""
    return code_pending(expected, expires, at) and secrets.compare_digest(
        normalize_code(entered), expected
    )


def recipients_buttons(rabbits) -> list[list[tuple[str, str]]]:
    """Buttons to choose who says the message (rabbits: client.Rabbit)."""
    rows = [
        [(rabbit.name[:40], f"{RECIPIENT}:{rabbit.id}")] for rabbit in rabbits
    ]
    rows.append(
        [
            ("Tous les lapins", f"{RECIPIENT}:{ALL}"),
            ("Annuler", f"{RECIPIENT}:{CANCEL}"),
        ]
    )
    return rows


def confirm_buttons(command: str) -> list[list[tuple[str, str]]]:
    power = POWER[command]
    return [
        [
            (f"Oui, {power.verb}", f"{CONFIRM}:{command}"),
            ("Non", f"{CONFIRM}:{CANCEL}"),
        ]
    ]
