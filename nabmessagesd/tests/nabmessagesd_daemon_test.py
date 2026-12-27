import datetime
from unittest import mock

from asgiref.sync import async_to_sync
from django.test import TransactionTestCase

from nabmessagesd import nabmessagesd
from nabmessagesd.models import Config
from nabmessagesd.nabmessagesd import NabMessagesd, Settings

SETTINGS = Settings(True, "https://v", "nbz_x", datetime.timedelta(minutes=5))


class TestPerform(TransactionTestCase):
    # The download runs in another thread, with its own connection: the
    # test data must be committed (a TestCase transaction would deadlock).
    def setUp(self):
        config = Config.load()
        config.server_url = "https://v"
        config.token = "nbz_x"
        config.save()
        self.service = NabMessagesd.__new__(NabMessagesd)

    def perform(self, download):
        with mock.patch.object(
            nabmessagesd, "download_ready_messages", download
        ), mock.patch.object(nabmessagesd, "remove_old_files"):
            async_to_sync(self.service.perform)(None, None, SETTINGS)

    def test_forget_during_poll_is_kept(self):
        def download(server, token):  # the user clicks "Forget" meanwhile
            config = Config.load()
            config.token = ""
            config.save()
            return []

        self.perform(download)
        config = Config.load()
        self.assertEqual(config.token, "")
        self.assertIsNotNone(config.last_poll)

    def test_server_error_is_recorded(self):
        def download(server, token):
            raise nabmessagesd.client.ServerError("HTTP 502: bad gateway")

        self.perform(download)
        self.assertIn("502", Config.load().last_error)
