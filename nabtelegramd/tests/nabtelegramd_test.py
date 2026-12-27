import datetime
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import requests
from django.test import Client, TestCase

from asgiref.sync import async_to_sync

from nabmessagesd.client import Rabbit
from nabtelegramd import commands, health, telegram
from nabtelegramd.models import Account, Config
from nabtelegramd.nabtelegramd import Confirming, NabTelegramd

UTC = datetime.timezone.utc
NOW = datetime.datetime(2026, 11, 28, 12, 0, tzinfo=UTC)
TOKEN = "123456789:" + "A" * 35


class TestParse(unittest.TestCase):
    def test_command_with_argument(self):
        self.assertEqual(
            commands.parse("/message Bonne nuit !"),
            ("message", "Bonne nuit !"),
        )

    def test_command_addressed_to_the_bot(self):
        self.assertEqual(commands.parse("/etat@NabzBot"), ("etat", ""))

    def test_argument_on_the_next_line(self):
        self.assertEqual(
            commands.parse("/message\nBonjour mamie"),
            ("message", "Bonjour mamie"),
        )

    def test_plain_text_and_unknown_command(self):
        self.assertEqual(commands.parse("coucou"), (None, "coucou"))
        self.assertEqual(commands.parse("/rm -rf"), (None, "/rm -rf"))


class TestPairing(unittest.TestCase):
    def test_new_code_format(self):
        code = commands.new_pairing_code()
        self.assertRegex(code, r"^[A-HJ-NP-Z2-9]{4}-[A-HJ-NP-Z2-9]{4}$")

    def test_code_from_link_or_typed(self):
        expires = NOW + datetime.timedelta(minutes=1)
        for entered in ("K7PM-Q3XD", "k7pmq3xd", " K7PM Q3XD "):
            self.assertTrue(
                commands.code_matches(entered, "K7PM-Q3XD", expires, NOW)
            )

    def test_wrong_expired_or_no_code(self):
        later = NOW + datetime.timedelta(minutes=1)
        self.assertFalse(
            commands.code_matches("AAAA-BBBB", "K7PM-Q3XD", later, NOW)
        )
        self.assertFalse(
            commands.code_matches("K7PM-Q3XD", "K7PM-Q3XD", NOW, NOW)
        )
        self.assertFalse(commands.code_matches("", "", later, NOW))

    def test_recipient_buttons(self):
        rows = commands.recipients_buttons([Rabbit(2, "Nabz")])
        self.assertEqual(rows[0], [("Nabz", "to:2")])
        self.assertEqual(rows[-1][0][1], "to:all")

    def test_same_alphabet_as_the_voice_server(self):
        for ambiguous in "01ILO":
            self.assertNotIn(ambiguous, commands.PAIRING_ALPHABET)


class TestHealth(unittest.TestCase):
    def test_read_and_format(self):
        with tempfile.TemporaryDirectory() as root:
            root = Path(root)
            files = {
                "proc/uptime": "93784.5 100.0",
                "proc/loadavg": "1.10 1.36 1.38 1/175 22249",
                "proc/meminfo": "MemTotal: 438000 kB\nMemAvailable: 238000 kB",
                "sys/class/thermal/thermal_zone0/temp": "50800",
                "proc/net/wireless": "h\nh\n wlan0: 0000   63.  -40.  -256",
                "boot/dietpi/.version": "G_DIETPI_VERSION_CORE=9\n"
                "G_DIETPI_VERSION_SUB=20\nG_DIETPI_VERSION_RC=2",
                "run/dietpi/.apt_updates": "4",
            }
            for name, content in files.items():
                (root / name).parent.mkdir(parents=True, exist_ok=True)
                (root / name).write_text(content)
            figures = health.read_health(root, pynab_dir=root)
        self.assertEqual(figures["wifi_quality"], 90)
        self.assertEqual(figures["dietpi_version"], "9.20.2")
        self.assertIsNone(figures["dietpi_update"])
        text = health.format_health(figures, "Nabz", "asleep")
        for expected in (
            "État : endormi",
            "Allumé depuis : 1 j 2 h",
            "Mémoire : 195 / 427 Mo",
            "Température : 51 °C",
            "DietPi 9.20.2",
            "Paquets à mettre à jour : 4",
        ):
            self.assertIn(expected, text)

    def test_missing_files(self):
        with tempfile.TemporaryDirectory() as root:
            figures = health.read_health(Path(root), pynab_dir=Path(root))
        self.assertIsNone(figures["uptime_s"])
        text = health.format_health(figures, "Nabz", None)
        self.assertTrue(text.startswith("🐰 Nabz"))
        for absent in ("État", "Allumé", "Mémoire", "DietPi", "Wi-Fi"):
            self.assertNotIn(absent, text)


class TestTelegram(unittest.TestCase):
    def test_error_never_shows_the_token(self):
        failure = requests.ConnectionError(
            f"https://api.telegram.org/bot{TOKEN}/getMe failed"
        )
        with mock.patch.object(telegram.requests, "post", side_effect=failure):
            with self.assertRaises(telegram.TelegramError) as raised:
                telegram.get_me(TOKEN)
        self.assertNotIn(TOKEN, str(raised.exception))

    def test_refusal(self):
        response = mock.Mock(status_code=401)
        response.json.return_value = {
            "ok": False,
            "description": "Unauthorized",
        }
        with mock.patch.object(
            telegram.requests, "post", return_value=response
        ):
            with self.assertRaisesRegex(
                telegram.TelegramError, "Unauthorized"
            ):
                telegram.get_me(TOKEN)


class TestSettingsView(TestCase):
    def post(self, **data):
        with mock.patch("nabtelegramd.views.NabTelegramd.signal_daemon"):
            return Client().post("/nabtelegramd/settings", data)

    def test_rejects_malformed_token(self):
        with mock.patch.object(telegram, "get_me") as get_me:
            response = self.post(action="token", token="hello")
        get_me.assert_not_called()
        self.assertIsNotNone(response.context["error"])
        self.assertEqual(Config.load().token, "")

    def test_saves_token_checked_by_telegram(self):
        with mock.patch.object(
            telegram, "get_me", return_value={"username": "NabzBot"}
        ):
            self.post(action="token", token=TOKEN)
        config = Config.load()
        self.assertEqual(
            (config.token, config.bot_username), (TOKEN, "NabzBot")
        )

    def test_token_is_never_displayed(self):
        config = Config.load()
        config.token = TOKEN
        config.bot_username = "NabzBot"
        config.save()
        response = Client().get("/nabtelegramd/settings")
        self.assertNotContains(response, TOKEN)
        self.assertContains(response, "@NabzBot")

    def test_pairing_code_shown_with_link(self):
        config = Config.load()
        config.token = TOKEN
        config.bot_username = "NabzBot"
        config.save()
        response = self.post(action="pair")
        code = Config.load().pairing_code
        self.assertContains(response, f"/start {code}")
        self.assertContains(
            response, f"https://t.me/NabzBot?start={code.replace('-', '')}"
        )

    def test_forget_removes_accounts(self):
        Account.objects.create(chat_id=42, name="Léa")
        self.post(action="forget")
        self.assertFalse(Account.objects.exists())


def private_update(chat_id, text=None, data=None, chat_type="private"):
    chat = {"id": chat_id, "type": chat_type}
    sender = {
        "id": chat_id if chat_type == "private" else 7,
        "first_name": "Léa",
    }
    if data is not None:
        return {
            "update_id": 1,
            "callback_query": {
                "id": "q",
                "from": sender,
                "message": {"chat": chat},
                "data": data,
            },
        }
    return {
        "update_id": 1,
        "message": {"chat": chat, "from": sender, "text": text},
    }


class TestBot(TestCase):
    def service(self):
        service = NabTelegramd.__new__(NabTelegramd)
        service.conversations = {}
        service.pairing_failures = {}
        service.pairing_code = None
        service.nabd_state = None
        service.writer = mock.Mock()
        service.writer.drain = mock.AsyncMock()
        service.replies = []

        async def reply(token, chat_id, text, buttons=None):
            service.replies.append(text)

        service.reply = reply
        service.blocking = mock.AsyncMock()
        service.rabbit_name = mock.AsyncMock(return_value="Nabz")
        return service

    def pairing(self, code="K7PM-Q3XD"):
        config = Config.load()
        config.token = TOKEN
        config.pairing_code = code
        config.pairing_expires = commands.now() + datetime.timedelta(minutes=5)
        config.save()

    def test_pairing_consumes_the_code(self):
        self.pairing()
        service = self.service()
        async_to_sync(service.handle_update)(
            TOKEN, private_update(42, "/start K7PMQ3XD")
        )
        self.assertTrue(Account.objects.filter(chat_id=42).exists())
        self.assertEqual(Config.load().pairing_code, "")

    def test_pairing_refused_in_a_group(self):
        self.pairing()
        service = self.service()
        async_to_sync(service.handle_update)(
            TOKEN, private_update(-100, "/start K7PMQ3XD", chat_type="group")
        )
        self.assertFalse(Account.objects.exists())
        self.assertEqual(service.replies, [])

    def test_strangers_get_no_answer_without_pending_code(self):
        service = self.service()
        async_to_sync(service.handle_update)(
            TOKEN, private_update(42, "/start AAAA-BBBB")
        )
        self.assertEqual(service.replies, [])

    def test_failures_counted_per_conversation(self):
        self.pairing()
        service = self.service()
        for _ in range(commands.PAIRING_MAX_FAILURES + 2):
            async_to_sync(service.handle_update)(
                TOKEN, private_update(13, "/start AAAA-BBBB")
            )
        self.assertEqual(len(service.replies), commands.PAIRING_MAX_FAILURES)
        # Another account can still pair: the code was not cancelled.
        async_to_sync(service.handle_update)(
            TOKEN, private_update(42, "/start K7PM-Q3XD")
        )
        self.assertTrue(Account.objects.filter(chat_id=42).exists())

    def test_stale_shutdown_button_is_ignored(self):
        Account.objects.create(chat_id=42, name="Léa")
        service = self.service()
        async_to_sync(service.handle_update)(
            TOKEN, private_update(42, data="confirm:eteindre")
        )
        service.writer.write.assert_not_called()

    def test_expired_confirmation_is_ignored(self):
        Account.objects.create(chat_id=42, name="Léa")
        service = self.service()
        service.conversations[42] = Confirming(
            "eteindre", commands.now() - datetime.timedelta(seconds=1)
        )
        async_to_sync(service.handle_update)(
            TOKEN, private_update(42, data="confirm:eteindre")
        )
        service.writer.write.assert_not_called()

    def test_confirmed_reboot(self):
        Account.objects.create(chat_id=42, name="Léa")
        service = self.service()
        async_to_sync(service.handle_update)(
            TOKEN, private_update(42, "/redemarrer")
        )
        async_to_sync(service.handle_update)(
            TOKEN, private_update(42, data="confirm:redemarrer")
        )
        packet = service.writer.write.call_args[0][0]
        self.assertIn(b'"mode": "reboot"', packet)

    def test_offset_of_a_former_bot_is_not_kept(self):
        config = Config.load()
        config.token = "999999:" + "B" * 35
        config.save()
        service = self.service()
        service.handle_update = mock.AsyncMock()
        async_to_sync(service.handle_updates)(TOKEN, [{"update_id": 50}])
        service.handle_update.assert_not_called()
        self.assertIsNone(Config.load().update_offset)
