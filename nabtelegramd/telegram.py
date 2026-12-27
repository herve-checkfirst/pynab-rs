"""
Minimal blocking client of the Telegram Bot API
(https://core.telegram.org/bots/api), with requests.

The token is part of every URL: error messages never include the URL.
"""

from __future__ import annotations

import re

import requests

API = "https://api.telegram.org/bot{token}/{method}"
TIMEOUT_S = 15
# Long polling: Telegram keeps getUpdates open until a message comes.
LONG_POLL_S = 25
TOKEN_RE = re.compile(r"^\d{5,12}:[A-Za-z0-9_-]{30,50}$")


class TelegramError(Exception):
    """
    Telegram refused the request (status: HTTP code) or could not be reached
    (status: None).
    """

    def __init__(self, message: str, status: int | None = None):
        super().__init__(message)
        self.status = status


def call(
    token: str,
    method: str,
    params: dict | None = None,
    timeout: float = TIMEOUT_S,
):
    """Result of a Bot API method, or TelegramError."""
    try:
        response = requests.post(
            API.format(token=token, method=method),
            json=params or {},
            timeout=timeout,
        )
    except requests.RequestException as error:
        # The message of requests would include the URL, hence the token.
        raise TelegramError(
            f"Telegram unreachable ({type(error).__name__})"
        ) from None
    try:
        data = response.json()
    except ValueError:
        raise TelegramError(
            f"HTTP {response.status_code}", response.status_code
        ) from None
    if not data.get("ok"):
        raise TelegramError(
            str(data.get("description") or f"HTTP {response.status_code}"),
            response.status_code,
        )
    return data["result"]


def get_me(token: str) -> dict:
    """The bot: {id, username, first_name, …}."""
    return call(token, "getMe")


def get_updates(token: str, offset: int | None) -> list[dict]:
    """Messages and button presses after offset (waits LONG_POLL_S)."""
    return call(
        token,
        "getUpdates",
        {
            "offset": offset,
            "timeout": LONG_POLL_S,
            "allowed_updates": ["message", "callback_query"],
        },
        timeout=LONG_POLL_S + TIMEOUT_S,
    )


def send_message(
    token: str, chat_id: int, text: str, buttons: list | None = None
) -> None:
    """
    Plain text (no Markdown: nothing in the text is interpreted), with
    optional inline buttons: rows of (label, callback data).
    """
    params = {"chat_id": chat_id, "text": text[:4000]}
    if buttons:
        params["reply_markup"] = {
            "inline_keyboard": [
                [{"text": label, "callback_data": data} for label, data in row]
                for row in buttons
            ]
        }
    call(token, "sendMessage", params)


def answer_callback(token: str, callback_id: str) -> None:
    """Stop the spinner of a pressed button."""
    call(token, "answerCallbackQuery", {"callback_query_id": callback_id})


def set_commands(token: str, commands: list[tuple[str, str]]) -> None:
    """The command menu shown by Telegram: [(command, description)]."""
    call(
        token,
        "setMyCommands",
        {
            "commands": [
                {"command": command, "description": description}
                for command, description in commands
            ]
        },
    )
