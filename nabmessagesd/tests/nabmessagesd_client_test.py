import tempfile
import unittest
from pathlib import Path
from unittest import mock

import requests

from nabmessagesd import client


class TestNormalizeUrl(unittest.TestCase):
    def test_valid(self):
        self.assertEqual(
            client.normalize_url(" https://voice.example.org/ "),
            "https://voice.example.org",
        )
        self.assertEqual(
            client.normalize_url("http://192.0.2.2:8080"),
            "http://192.0.2.2:8080",
        )

    def test_invalid(self):
        for bad in [
            "",
            "voice.example.org",
            "ftp://x",
            "https://x/api",
            "https://x?a=1",
            "http://voice.example.org",  # token in clear text on the Internet
        ]:
            with self.assertRaises(ValueError):
                client.normalize_url(bad)


def response(status=200, json_data=None, chunks=()):
    fake = mock.Mock(status_code=status)
    fake.json.return_value = {} if json_data is None else json_data
    fake.text = ""
    fake.iter_content.return_value = list(chunks)
    return fake


def answering(fake):
    return mock.patch.object(client.requests, "request", return_value=fake)


class TestCall(unittest.TestCase):
    def test_error_is_reported(self):
        with answering(response(403, {"detail": "code expiré"})):
            with self.assertRaisesRegex(
                client.ServerError, "403: code expiré"
            ):
                client.enrol("https://s", "NABZ-AAAA-BBBB-CCCC", "Lapin")

    def test_validation_errors_are_readable(self):
        detail = [{"type": "string_too_short", "msg": "String too short"}]
        with answering(response(422, {"detail": detail})):
            with self.assertRaisesRegex(
                client.ServerError, "422: String too short$"
            ):
                client.enrol("https://s", "x", "Lapin")

    def test_unreachable(self):
        with mock.patch.object(
            client.requests,
            "request",
            side_effect=requests.ConnectionError("refused"),
        ):
            with self.assertRaisesRegex(client.ServerError, "unreachable"):
                client.fetch_messages("https://s", "nbz_x")

    def test_redirection_not_followed(self):
        with answering(response(302)) as request:
            with self.assertRaisesRegex(client.ServerError, "302"):
                client.fetch_messages("https://s", "nbz_x")
        self.assertIs(request.call_args.kwargs["allow_redirects"], False)

    def test_html_page_is_a_server_error(self):
        page = response(200)
        page.json.side_effect = ValueError("html")
        with answering(page):
            with self.assertRaises(client.ServerError):
                client.fetch_messages("https://s", "nbz_x")

    def test_unexpected_fields_are_a_server_error(self):
        with answering(response(200, {"messages": [{"id": 1}]})):
            with self.assertRaises(client.ServerError):
                client.fetch_messages("https://s", "nbz_x")

    def test_token_sent(self):
        with answering(response(200, {"messages": []})) as request:
            self.assertEqual(client.fetch_messages("https://s", "nbz_x"), [])
        self.assertEqual(
            request.call_args.kwargs["headers"],
            {"Authorization": "Bearer nbz_x"},
        )


class TestMessages(unittest.TestCase):
    def test_english_fields(self):
        answer = {
            "messages": [
                {"id": 3, "texte": "Coucou", "de": "Nabz", "audio": "/x"},
                {"id": 4, "texte": "Bonjour", "de": None},
            ]
        }
        with answering(response(200, answer)):
            self.assertEqual(
                client.fetch_messages("https://s", "nbz_x"),
                [
                    client.Message(3, "Coucou", "Nabz"),
                    client.Message(4, "Bonjour", ""),
                ],
            )

    def test_enrolment(self):
        answer = {"lapin_id": 2, "nom": "Nabz", "jeton": "nbz_t"}
        with answering(response(200, answer)):
            self.assertEqual(
                client.enrol("https://s", "NABZ-AAAA-BBBB-CCCC", "Nabz"),
                client.Enrolment(2, "Nabz", "nbz_t"),
            )


class TestDownload(unittest.TestCase):
    def test_path_built_from_the_number(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "3.mp3"
            with answering(response(chunks=[b"ID3", b"x"])) as request:
                client.download_message_audio("https://s", "nbz_x", 3, path)
            self.assertEqual(path.read_bytes(), b"ID3x")
        self.assertEqual(
            request.call_args.args[1], "https://s/api/v1/messages/3/audio"
        )

    def test_size_limit(self):
        too_big = [b"x" * 65536] * (client.MAX_AUDIO_BYTES // 65536 + 2)
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "3.mp3"
            with answering(response(chunks=too_big)):
                with self.assertRaises(client.ServerError):
                    client.download_message_audio("https://s", "t", 3, path)
            self.assertEqual(list(Path(folder).iterdir()), [])

    def test_broken_stream_is_a_server_error(self):
        broken = response(200)
        broken.iter_content.side_effect = (
            requests.exceptions.ChunkedEncodingError("cut")
        )
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "1.mp3"
            with answering(broken):
                with self.assertRaises(client.ServerError):
                    client.download_message_audio("https://s", "t", 1, path)
            self.assertEqual(list(Path(folder).iterdir()), [])  # no .part


class TestSend(unittest.TestCase):
    def test_list_rabbits(self):
        answer = {"lapins": [{"id": 2, "nom": "Nabz"}]}
        with answering(response(200, answer)) as request:
            self.assertEqual(
                client.list_rabbits("https://s", "nbz_x"),
                [client.Rabbit(2, "Nabz")],
            )
        self.assertEqual(request.call_args.args[1], "https://s/api/v1/lapins")

    def test_send_to_one_or_all(self):
        with answering(response(200, {"id": 7})) as request:
            self.assertEqual(
                client.send_message("https://s", "nbz_x", "Bisous", [2]), 7
            )
            self.assertEqual(
                request.call_args.kwargs["json"],
                {"texte": "Bisous", "lapins": [2]},
            )
            client.send_message("https://s", "nbz_x", "Coucou", None)
            self.assertIsNone(request.call_args.kwargs["json"]["lapins"])

    def test_rate_limited(self):
        with answering(response(429, {"detail": "trop de messages"})):
            with self.assertRaisesRegex(client.ServerError, "429"):
                client.send_message("https://s", "nbz_x", "x", None)


class TestAnnouncements(unittest.TestCase):
    def test_announce(self):
        with answering(response(200, {"id": 9})) as request:
            self.assertEqual(client.announce("https://s", "t", "Bravo"), 9)
        self.assertEqual(
            request.call_args.args[1], "https://s/api/v1/annonces"
        )
        self.assertEqual(request.call_args.kwargs["json"], {"texte": "Bravo"})

    def test_states(self):
        for status, expected in (
            ("attente", client.WAITING_STATUS),
            ("synthese", client.WAITING_STATUS),
            ("pret", client.READY_STATUS),
            ("erreur", client.FAILED_STATUS),
        ):
            with answering(response(200, {"id": 9, "statut": status})):
                state = client.announcement_state("https://s", "t", 9)
            self.assertEqual(state.status, expected)

    def test_unknown_state_is_a_server_error(self):
        with answering(response(200, {"id": 9, "statut": "bizarre"})):
            with self.assertRaises(client.ServerError):
                client.announcement_state("https://s", "t", 9)
