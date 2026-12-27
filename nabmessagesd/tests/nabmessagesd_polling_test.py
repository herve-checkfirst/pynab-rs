import datetime
import unittest

from nabmessagesd.polling import poll_due

UTC = datetime.timezone.utc
NOW = datetime.datetime(2026, 11, 28, 12, 0, tzinfo=UTC)
FIVE_MINUTES = datetime.timedelta(minutes=5)


class TestPollDue(unittest.TestCase):
    def test_not_enrolled(self):
        self.assertIsNone(poll_due(None, False, FIVE_MINUTES, False, NOW))

    def test_boot_or_enrolment_polls_at_once(self):
        self.assertEqual(poll_due(None, True, FIVE_MINUTES, False, NOW), NOW)

    def test_after_poll_waits_one_interval(self):
        self.assertEqual(
            poll_due(None, True, FIVE_MINUTES, True, NOW), NOW + FIVE_MINUTES
        )

    def test_saved_date_kept(self):
        saved = NOW - datetime.timedelta(minutes=1)
        self.assertEqual(poll_due(saved, True, FIVE_MINUTES, True, NOW), saved)
