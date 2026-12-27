from unittest import mock

import pytest

from nabbirthdayd.nabbirthdayd import NabBirthdayd
from nabd.tests.mock import NabdMockTestCase
from nabd.tests.utils import close_old_async_connections


@pytest.mark.django_db
class TestNabBirthdayd(NabdMockTestCase):
    def setUp(self):
        super().setUp()
        # The daemon would prepare the wishes of the (empty) test database:
        # it must neither call the voice server nor delete the real files.
        patcher = mock.patch(
            "nabbirthdayd.voice.prepare_voices", return_value=None
        )
        patcher.start()
        self.addCleanup(patcher.stop)

    def tearDown(self):
        NabdMockTestCase.tearDown(self)
        close_old_async_connections()

    def test_connect(self):
        self.do_test_connect(NabBirthdayd)
