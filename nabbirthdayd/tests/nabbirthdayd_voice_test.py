import datetime
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from nabbirthdayd import voice
from nabbirthdayd.nabbirthdayd import Wish, wish_sounds

NOW = datetime.datetime(2026, 11, 28, 12, 0, tzinfo=datetime.timezone.utc)
TEXT = "Joyeux anniversaire Léa !"


class TestWishText(unittest.TestCase):
    def test_default_wish(self):
        self.assertEqual(voice.wish_text("Léa", ""), TEXT)

    def test_blank_wish_is_default(self):
        self.assertEqual(voice.wish_text("Léa", "  "), TEXT)

    def test_custom_wish_with_name(self):
        self.assertEqual(
            voice.wish_text("Tom", "Bravo {prénom}, {prénom} !"),
            "Bravo Tom, Tom !",
        )

    def test_custom_wish_without_name(self):
        self.assertEqual(voice.wish_text("Tom", "Hourra !"), "Hourra !")


class TestNextAction(unittest.TestCase):
    def action(self, ready=False, request=None, request_text="", failed=None):
        return voice.next_action(
            TEXT, ready, request, request_text, failed, NOW
        )

    def test_ready(self):
        self.assertEqual(self.action(ready=True), voice.READY)

    def test_nothing_requested(self):
        self.assertEqual(self.action(), voice.REQUEST)

    def test_request_pending(self):
        self.assertEqual(
            self.action(request=7, request_text=TEXT), voice.CHECK
        )

    def test_text_changed_requests_again(self):
        self.assertEqual(
            self.action(request=7, request_text="ancien texte"), voice.REQUEST
        )

    def test_failed_synthesis_waits_a_day(self):
        failed = NOW - datetime.timedelta(hours=2)
        self.assertEqual(
            self.action(request_text=TEXT, failed=failed), voice.FAILED
        )

    def test_failed_synthesis_retried_after_a_day(self):
        failed = NOW - voice.RETRY_FAILED - datetime.timedelta(minutes=1)
        self.assertEqual(
            self.action(request_text=TEXT, failed=failed), voice.REQUEST
        )

    def test_failed_then_new_text(self):
        self.assertEqual(
            self.action(request_text="Autre !", failed=NOW), voice.REQUEST
        )


class TestWishSounds(unittest.TestCase):
    def sounds(self, names, wishes, date, ready):
        with mock.patch.object(
            voice,
            "voice_path",
            side_effect=lambda text: mock.Mock(
                exists=mock.Mock(return_value=text in ready)
            ),
        ):
            return wish_sounds(names, wishes, date)

    def test_only_ready_wishes_unique_and_in_order(self):
        wishes = [
            Wish(3, 4, "Léa", "A"),
            Wish(3, 4, "Tom", "A"),
            Wish(3, 4, "Zoé", "C"),
            Wish(3, 4, "Zoé", "D"),
        ]
        self.assertEqual(
            self.sounds(
                ["Léa", "Tom", "Zoé"],
                wishes,
                datetime.date(2027, 3, 4),
                {"A", "C"},
            ),
            [voice.voice_resource("A"), voice.voice_resource("C")],
        )

    def test_two_people_with_the_same_name(self):
        wishes = [Wish(3, 4, "Léa", "A"), Wish(9, 1, "Léa", "B")]
        self.assertEqual(
            self.sounds(
                ["Léa"], wishes, datetime.date(2027, 9, 1), {"A", "B"}
            ),
            [voice.voice_resource("B")],
        )

    def test_sing_now_says_every_wish_of_the_name(self):
        wishes = [Wish(3, 4, "Léa", "A"), Wish(9, 1, "Léa", "B")]
        self.assertEqual(
            self.sounds(
                ["Léa"], wishes, datetime.date(2027, 6, 1), {"A", "B"}
            ),
            [voice.voice_resource("A"), voice.voice_resource("B")],
        )

    def test_test_name_has_no_wish(self):
        wishes = [Wish(3, 4, "Léa", "A")]
        self.assertEqual(
            self.sounds(["test"], wishes, datetime.date(2027, 3, 4), {"A"}), []
        )

    def test_no_names(self):
        self.assertEqual(wish_sounds(None, [], datetime.date(2027, 3, 4)), [])


class TestFiles(unittest.TestCase):
    def test_resource_matches_path(self):
        self.assertEqual(
            voice.voice_resource(TEXT),
            "nabbirthdayd/voices/" + voice.voice_path(TEXT).name,
        )

    def test_new_text_new_file(self):
        self.assertNotEqual(voice.file_key("a"), voice.file_key("b"))

    def test_remove_unused_files_and_unfinished_downloads(self):
        with tempfile.TemporaryDirectory() as folder:
            folder = Path(folder)
            kept = folder / f"{voice.file_key(TEXT)}.mp3"
            old = folder / f"{voice.file_key('ancien')}.mp3"
            part = folder / f"{voice.file_key(TEXT)}.part"
            for path in (kept, old, part):
                path.write_bytes(b"")
            with mock.patch.object(voice, "VOICES_DIR", folder):
                voice.remove_unused_files({TEXT})
            self.assertEqual(sorted(folder.iterdir()), [kept])
