import tempfile
import unittest
from pathlib import Path
from unittest import mock

from django.test import Client, TestCase

from nabweb import nabz


class TestHelpers(unittest.TestCase):
    def test_parse_volume(self):
        self.assertEqual(nabz.parse_volume("47\n"), 47)
        self.assertEqual(nabz.parse_volume("0"), 0)
        self.assertIsNone(nabz.parse_volume("101"))
        self.assertIsNone(nabz.parse_volume("volume : 0-100"))
        self.assertIsNone(nabz.parse_volume(""))

    def test_sound_resources_language_and_common(self):
        with tempfile.TemporaryDirectory() as base:
            base = Path(base)
            for name in (
                "nabclockd/sounds/fr_FR/nabclockd/9/1.mp3",
                "nabclockd/sounds/en_US/nabclockd/9/1.mp3",
                "nabsurprised/sounds/nabsurprised/a.mp3",
                "nabsurprised/sounds/nabsurprised/notes.txt",
            ):
                (base / name).parent.mkdir(parents=True, exist_ok=True)
                (base / name).write_bytes(b"")
            resources = nabz.sound_resources(base, "fr_FR")
        self.assertEqual(
            resources, ["nabclockd/9/1.mp3", "nabsurprised/a.mp3"]
        )

    def test_folders_and_content(self):
        resources = ["a/1.mp3", "a/2.mp3", "a/b/3.mp3"]
        self.assertEqual(
            nabz.folders(resources),
            [{"folder": "a", "count": 2}, {"folder": "a/b", "count": 1}],
        )

    def test_folder_sounds_language_and_common(self):
        with tempfile.TemporaryDirectory() as base:
            base = Path(base)
            for name in (
                "nabclockd/sounds/fr_FR/nabclockd/9/1.mp3",
                "nabclockd/sounds/en_US/nabclockd/9/2.mp3",
                "nabsurprised/sounds/nabsurprised/a.mp3",
                "nabsurprised/sounds/nabsurprised/birthday/b.mp3",
                "nabsurprised/sounds/nabsurprised/.gitkeep",
            ):
                (base / name).parent.mkdir(parents=True, exist_ok=True)
                (base / name).write_bytes(b"")
            self.assertEqual(
                nabz.folder_sounds(base, "fr_FR", "nabclockd/9"),
                ["nabclockd/9/1.mp3"],
            )
            self.assertEqual(
                nabz.folder_sounds(base, "fr_FR", "nabsurprised"),
                ["nabsurprised/a.mp3"],
            )

    def test_client_address_last_forwarded(self):
        request = mock.Mock(
            META={
                "HTTP_X_FORWARDED_FOR": "127.0.0.1, 192.0.2.20",
                "REMOTE_ADDR": "127.0.0.1",
            }
        )
        self.assertEqual(nabz.client_address(request), "192.0.2.20")


class TestViews(TestCase):
    def test_shutdown_refused_from_the_network(self):
        with mock.patch.object(nabz, "send_to_nabd") as send:
            response = Client().get(
                "/nabz/shutdown",
                HTTP_X_FORWARDED_FOR="127.0.0.1, 192.0.2.20",
            )
        self.assertEqual(response.status_code, 403)
        send.assert_not_called()

    def test_shutdown_from_the_rabbit(self):
        with mock.patch.object(
            nabz.NabWebShutdownView,
            "os_shutdown",
            mock.AsyncMock(return_value={"status": "ok"}),
        ) as shutdown:
            response = Client().get(
                "/nabz/shutdown?mode=reboot",
                HTTP_X_FORWARDED_FOR="127.0.0.1",
            )
        self.assertEqual(response.status_code, 200)
        shutdown.assert_awaited_once_with("reboot")

    def test_shutdown_unknown_mode(self):
        response = Client().get(
            "/nabz/shutdown?mode=arret", HTTP_X_FORWARDED_FOR="127.0.0.1"
        )
        self.assertEqual(response.status_code, 400)

    def test_post_needs_csrf_token(self):
        client = Client(enforce_csrf_checks=True)
        response = client.post(
            "/nabz/volume", {"volume": 50}, content_type="application/json"
        )
        self.assertEqual(response.status_code, 403)

    def test_play_rejects_parent_folder(self):
        with mock.patch.object(nabz, "send_to_nabd") as send:
            for body in (
                {"sound": "nabsurprised/../../etc/passwd"},
                {"folder": "../etc"},
                {"sound": "nabsurprised/*.mp3"},
            ):
                response = Client().post(
                    "/nabz/sounds/play", body, content_type="application/json"
                )
                self.assertEqual(response.status_code, 400)
        send.assert_not_called()

    def test_random_sound_is_a_file_of_the_folder(self):
        sounds = ["nabsurprised/a.mp3", "nabsurprised/birthday/b.mp3"]
        with mock.patch.object(
            nabz, "sounds_of", return_value=sounds[:1]
        ), mock.patch.object(
            nabz, "send_to_nabd", return_value={"status": "ok"}
        ) as send:
            for _ in range(10):
                response = Client().post(
                    "/nabz/sounds/play",
                    {"folder": "nabsurprised"},
                    content_type="application/json",
                )
                self.assertEqual(
                    response.json()["sound"], "nabsurprised/a.mp3"
                )
        packet = send.call_args[0][0]
        self.assertEqual(
            packet["sequence"][0]["audio"], ["nabsurprised/a.mp3"]
        )

    def test_volume_rejects_out_of_range(self):
        with mock.patch.object(nabz.subprocess, "run") as run:
            for value in (101, -1, "50", True):
                response = Client().post(
                    "/nabz/volume",
                    {"volume": value},
                    content_type="application/json",
                )
                self.assertEqual(response.status_code, 400)
        run.assert_not_called()

    def test_volume_goes_through_the_mixer_daemon_tool(self):
        done = mock.Mock(returncode=0, stdout="40\n")
        with mock.patch.object(
            nabz.subprocess, "run", return_value=done
        ) as run:
            response = Client().post(
                "/nabz/volume", {"volume": 40}, content_type="application/json"
            )
        self.assertEqual(response.json()["volume"], 40)
        self.assertEqual(run.call_args[0][0], [nabz.VOLUME_TOOL, "40"])

    def test_volume_unavailable_without_the_tool(self):
        failed = mock.Mock(returncode=1, stdout="")
        with mock.patch.object(nabz.subprocess, "run", return_value=failed):
            response = Client().get("/nabz/volume")
        self.assertEqual(response.status_code, 503)

    def test_pages_include_the_theme(self):
        response = Client().get("/")
        self.assertContains(response, "nabweb/nabz/nabz.css?v=")
        self.assertContains(response, 'name="csrf-token"')
