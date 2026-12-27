"""
Telegram bot of the rabbit (bot created with @BotFather).

The daemon polls Telegram (long polling: nothing to open on the network)
and only obeys the Telegram accounts paired from the settings card, in
private conversations. It gives the health of the rabbit, has a message
said by a rabbit enrolled on the voice server (nabmessagesd), puts the
rabbit to sleep or wakes it up, plays tai chi or a mood (surprise), reboots
or shuts it down.
"""

import asyncio
import datetime
import json
import logging
import socket
import sys
from typing import NamedTuple

from nabcommon.nabservice import NabService

from . import commands, health, telegram
from .commands import now

logger = logging.getLogger(__name__)
# urllib3 logs URLs at DEBUG level, and the token is part of every URL.
logging.getLogger("urllib3").setLevel(logging.WARNING)

RETRY_DELAY_S = 60
EXPIRATION = datetime.timedelta(minutes=2)
TAICHI = {"sequence": [{"choreography": "nabtaichid/taichi.chor"}]}
MOOD = {
    "signature": {"audio": ["nabsurprised/respirations/*.mp3"]},
    "body": [{"audio": ["nabsurprised/*.mp3"]}],
}


class Writing(NamedTuple):
    """The next plain text of the conversation is a message to say."""


class ChoosingRecipient(NamedTuple):
    text: str
    valid_until: datetime.datetime


class Confirming(NamedTuple):
    command: str  # key of commands.POWER
    valid_until: datetime.datetime


class NabTelegramd(NabService):
    DAEMON_PIDFILE = "/run/nabtelegramd.pid"

    def __init__(self):
        super().__init__()
        self.config_changed = asyncio.Event()
        self.nabd_state = None
        # chat id -> Writing | ChoosingRecipient | Confirming
        self.conversations = {}
        # chat id -> wrong pairing codes sent for the pending code
        self.pairing_failures = {}
        self.pairing_code = None

    async def reload_config(self):
        self.config_changed.set()

    def start_service_loop(self, loop):
        return loop.create_task(self.bot_loop())

    async def stop_service_loop(self):
        self.running = False
        self.config_changed.set()

    async def process_nabd_packet(self, packet):
        if packet.get("type") == "state":
            self.nabd_state = packet.get("state")

    # ---------- Loop ----------
    async def bot_loop(self):
        from . import models

        commands_set_for = None
        while self.running:
            self.config_changed.clear()
            config = await models.Config.load_async()
            if not config.token:
                await self.config_changed.wait()
                continue
            try:
                if commands_set_for != config.token:
                    await self.blocking(
                        telegram.set_commands, config.token, commands.COMMANDS
                    )
                    commands_set_for = config.token
                updates = await self.blocking(
                    telegram.get_updates, config.token, config.update_offset
                )
                await self.handle_updates(config.token, updates)
            except telegram.TelegramError as error:
                logger.warning("telegram: %s", error)
                await self.wait_config_change(RETRY_DELAY_S)
            except Exception:
                logger.exception("telegram bot")
                await self.wait_config_change(RETRY_DELAY_S)

    async def wait_config_change(self, delay_s):
        try:
            await asyncio.wait_for(self.config_changed.wait(), delay_s)
        except asyncio.TimeoutError:
            pass

    async def handle_updates(self, token, updates):
        from . import models

        for update in updates:
            # The token may have changed during the long polling: these
            # updates belong to the former bot, its offset must not be kept.
            current = await models.Config.objects.filter(
                pk=1, token=token
            ).aupdate(update_offset=update["update_id"] + 1)
            if not current:
                return
            # The offset is saved before acting: a command (reboot…) is
            # never played twice.
            await self.handle_update(token, update)

    @staticmethod
    async def blocking(function, *args):
        loop = asyncio.get_running_loop()
        return await loop.run_in_executor(None, function, *args)

    async def reply(self, token, chat_id, text, buttons=None):
        await self.blocking(
            telegram.send_message, token, chat_id, text, buttons
        )

    # ---------- Updates ----------
    async def handle_update(self, token, update):
        from . import models

        if "callback_query" in update:
            query = update["callback_query"]
            try:
                await self.blocking(
                    telegram.answer_callback, token, query["id"]
                )
            except telegram.TelegramError:
                pass  # too old a button: Telegram refuses, the press counts
            message = query.get("message") or {}
            sender = query.get("from") or {}
            data, text = str(query.get("data", "")), None
        else:
            message = update.get("message") or {}
            sender = message.get("from") or {}
            data, text = None, str(message.get("text") or "")
        chat = message.get("chat") or {}
        chat_id = chat.get("id")
        # Private conversations only: in a group, anyone could drive the
        # rabbit. In a private chat, the chat id is the user id.
        if chat_id is None or chat.get("type") != "private":
            return
        if chat_id != sender.get("id"):
            return
        allowed = await models.Account.objects.filter(
            chat_id=chat_id
        ).aexists()
        if not allowed:
            if text is not None:
                await self.pair(token, chat_id, text, sender)
        elif data is not None:
            await self.handle_button(token, chat_id, data)
        else:
            await self.handle_text(token, chat_id, text)

    async def pair(self, token, chat_id, text, sender):
        """/start CODE from an unknown account: pair it if the code is good."""
        from . import models

        command, argument = commands.parse(text)
        if command != "start" or not argument:
            return  # strangers get no answer
        config = await models.Config.load_async()
        if not commands.code_pending(
            config.pairing_code, config.pairing_expires, now()
        ):
            return
        if config.pairing_code != self.pairing_code:
            self.pairing_code = config.pairing_code
            self.pairing_failures = {}
        failures = self.pairing_failures.get(chat_id, 0)
        if failures >= commands.PAIRING_MAX_FAILURES:
            return
        if not commands.code_matches(
            argument, config.pairing_code, config.pairing_expires, now()
        ):
            self.pairing_failures[chat_id] = failures + 1
            await self.reply(token, chat_id, "Code inconnu ou expiré.")
            return
        # One account per code: the code is consumed only if it is still the
        # pending one (the card may have made a new one meanwhile).
        consumed = await models.Config.objects.filter(
            pk=1, pairing_code=config.pairing_code
        ).aupdate(pairing_code="")
        if not consumed:
            return
        name = " ".join(
            part
            for part in (sender.get("first_name"), sender.get("last_name"))
            if part
        ) or str(sender.get("username") or chat_id)
        await models.Account.objects.aget_or_create(
            chat_id=chat_id, defaults={"name": name[:100]}
        )
        logger.info("paired with %s", chat_id)
        await self.reply(
            token,
            chat_id,
            "C'est noté, je t'obéis maintenant ! 🐰\n\n"
            + commands.HELP.format(name=await self.rabbit_name()),
            commands.MENU,
        )

    async def handle_text(self, token, chat_id, text):
        command, argument = commands.parse(text)
        state = self.conversations.pop(chat_id, None)
        if command is not None:
            await self.run_command(token, chat_id, command, argument)
        elif isinstance(state, Writing):
            await self.choose_recipient(token, chat_id, argument)
        else:
            await self.help(token, chat_id)

    async def handle_button(self, token, chat_id, data):
        kind, _, value = data.partition(":")
        if kind == commands.COMMAND and value in commands.NAMES:
            self.conversations.pop(chat_id, None)
            await self.run_command(token, chat_id, value, "")
        elif kind == commands.RECIPIENT:
            await self.send_voice_message(token, chat_id, value)
        elif kind == commands.CONFIRM:
            await self.confirm_power(token, chat_id, value)

    async def run_command(self, token, chat_id, command, argument):
        actions = {
            "start": self.help,
            "aide": self.help,
            "etat": self.health,
            "dormir": self.sleep,
            "reveiller": self.wake_up,
            "taichi": self.taichi,
            "humeur": self.mood,
        }
        if command in actions:
            await actions[command](token, chat_id)
        elif command == "message":
            if argument:
                await self.choose_recipient(token, chat_id, argument)
            else:
                self.conversations[chat_id] = Writing()
                await self.reply(token, chat_id, "Écris ton message :")
        elif command in commands.POWER:
            power = commands.POWER[command]
            self.conversations[chat_id] = Confirming(
                command, now() + commands.CONFIRM_VALIDITY
            )
            await self.reply(
                token,
                chat_id,
                f"Vraiment {power.verb} le lapin ?{power.warning}",
                commands.confirm_buttons(command),
            )

    async def help(self, token, chat_id):
        await self.reply(
            token,
            chat_id,
            commands.HELP.format(name=await self.rabbit_name()),
            commands.MENU,
        )

    # ---------- Actions ----------
    async def send_nabd(self, packet):
        self.writer.write((json.dumps(packet) + "\r\n").encode("utf8"))
        await self.writer.drain()

    @staticmethod
    def expiration():
        return (now() + EXPIRATION).isoformat()

    async def sleep(self, token, chat_id):
        await self.send_nabd({"type": "sleep"})
        await self.reply(token, chat_id, "Le lapin va dormir. 😴")

    async def wake_up(self, token, chat_id):
        await self.send_nabd({"type": "wakeup"})
        await self.reply(token, chat_id, "Le lapin se réveille. ☀️")

    async def taichi(self, token, chat_id):
        await self.send_nabd(
            {"type": "command", **TAICHI, "expiration": self.expiration()}
        )
        await self.reply(token, chat_id, "Tai chi ! 🥋")

    async def mood(self, token, chat_id):
        await self.send_nabd(
            {"type": "message", **MOOD, "expiration": self.expiration()}
        )
        await self.reply(token, chat_id, "Une humeur au hasard ! 🎲")

    async def rabbit_name(self):
        """Name on the voice server, or the host name."""
        from nabmessagesd.models import Config as MessagesConfig

        messages_config = await MessagesConfig.load_async()
        return messages_config.rabbit_name or socket.gethostname()

    async def health(self, token, chat_id):
        figures = await self.blocking(health.read_health)
        await self.reply(
            token,
            chat_id,
            health.format_health(
                figures, await self.rabbit_name(), self.nabd_state
            ),
        )

    async def confirm_power(self, token, chat_id, value):
        """A "yes" counts only for the question just asked, not an old one."""
        state = self.conversations.pop(chat_id, None)
        if value == commands.CANCEL:
            await self.reply(token, chat_id, "D'accord, je reste allumé.")
            return
        if (
            not isinstance(state, Confirming)
            or state.command != value
            or state.valid_until < now()
        ):
            await self.reply(
                token, chat_id, "Demande expirée, recommence la commande."
            )
            return
        power = commands.POWER[value]
        await self.reply(token, chat_id, power.answer)
        logger.info("%s asked by %s", power.nabd_mode, chat_id)
        await self.send_nabd({"type": "shutdown", "mode": power.nabd_mode})

    async def choose_recipient(self, token, chat_id, text):
        """Keep the message and ask which rabbit says it."""
        from nabmessagesd import client
        from nabmessagesd.models import Config as MessagesConfig

        messages_config = await MessagesConfig.load_async()
        if not messages_config.enrolled:
            await self.reply(
                token,
                chat_id,
                "Ce lapin n'est pas enrôlé sur un serveur de voix "
                "(carte Messages de sa page Services).",
            )
            return
        text = text.strip()
        if not text:
            self.conversations[chat_id] = Writing()
            await self.reply(token, chat_id, "Écris ton message (du texte) :")
            return
        if len(text) > client.MESSAGE_MAX_LENGTH:
            await self.reply(
                token,
                chat_id,
                f"Message trop long ({client.MESSAGE_MAX_LENGTH} caractères "
                "au plus).",
            )
            return
        try:
            rabbits = await self.blocking(
                client.list_rabbits,
                messages_config.server_url,
                messages_config.token,
            )
        except client.ServerError as error:
            await self.reply(
                token, chat_id, f"Serveur de voix indisponible : {error}"
            )
            return
        self.conversations[chat_id] = ChoosingRecipient(
            text, now() + commands.PENDING_VALIDITY
        )
        await self.reply(
            token,
            chat_id,
            f"Qui doit dire « {text} » ?",
            commands.recipients_buttons(rabbits),
        )

    async def send_voice_message(self, token, chat_id, value):
        from nabmessagesd import client
        from nabmessagesd.models import Config as MessagesConfig

        state = self.conversations.pop(chat_id, None)
        if value == commands.CANCEL:
            await self.reply(token, chat_id, "Message annulé.")
            return
        if value != commands.ALL and not value.isdigit():
            return
        if (
            not isinstance(state, ChoosingRecipient)
            or state.valid_until < now()
        ):
            await self.reply(
                token, chat_id, "Message expiré, renvoie-le avec /message."
            )
            return
        rabbit_ids = None if value == commands.ALL else [int(value)]
        messages_config = await MessagesConfig.load_async()
        try:
            await self.blocking(
                client.send_message,
                messages_config.server_url,
                messages_config.token,
                state.text,
                rabbit_ids,
            )
        except client.ServerError as error:
            await self.reply(token, chat_id, f"Échec : {error}")
            return
        await self.reply(
            token,
            chat_id,
            "C'est envoyé ! Le serveur prépare la voix ; le lapin le dira "
            "à sa prochaine relève des messages. 📨",
        )


if __name__ == "__main__":
    NabTelegramd.main(sys.argv[1:])
