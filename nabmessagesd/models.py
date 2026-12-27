from django.core import validators
from django.db import models

from nabcommon import singleton_model

from .client import RABBIT_NAME_MAX_LENGTH

# Poll interval, in minutes.
POLL_MINUTES_MIN = 1
POLL_MINUTES_MAX = 1440


class Config(singleton_model.SingletonModel):
    # Voice server (nabz-voix) base URL, e.g. https://voice.example.org
    server_url = models.CharField(max_length=200, blank=True, default="")
    # Bearer token received at enrolment; never displayed.
    token = models.CharField(max_length=100, blank=True, default="")
    rabbit_name = models.CharField(
        max_length=RABBIT_NAME_MAX_LENGTH, blank=True, default=""
    )
    # This rabbit's number on the server (to recognize it among recipients).
    rabbit_id = models.IntegerField(null=True)
    poll_minutes = models.IntegerField(
        default=5,
        validators=[
            validators.MinValueValidator(POLL_MINUTES_MIN),
            validators.MaxValueValidator(POLL_MINUTES_MAX),
        ],
    )
    next_poll = models.DateTimeField(null=True)
    last_poll = models.DateTimeField(null=True)
    last_error = models.CharField(max_length=300, blank=True, default="")

    class Meta:
        app_label = "nabmessagesd"

    @property
    def enrolled(self):
        return bool(self.server_url and self.token)


class Received(models.Model):
    """A message received from the voice server (kept for display)."""

    message_id = models.IntegerField()
    text = models.CharField(max_length=500)
    # Name of the rabbit that wrote it (empty: written by the administrator).
    sender = models.CharField(
        max_length=RABBIT_NAME_MAX_LENGTH, blank=True, default=""
    )
    received_at = models.DateTimeField(auto_now_add=True)

    class Meta:
        app_label = "nabmessagesd"
        ordering = ("-received_at",)
