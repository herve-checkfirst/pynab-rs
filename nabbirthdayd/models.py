from django.core import validators
from django.core.exceptions import ValidationError
from django.db import models

from nabcommon import singleton_model
from nabmessagesd.client import MESSAGE_MAX_LENGTH

from . import schedule, voice

NAME_MAX_LENGTH = 60


def validate_times(value):
    """Django validator for Config.times (see schedule.parse_times)."""
    try:
        schedule.parse_times(value)
    except ValueError as error:
        raise ValidationError(str(error)) from error


class Config(singleton_model.SingletonModel):
    # Singing times (HH:MM, rabbit's time zone), shared by every birthday.
    times = models.CharField(
        max_length=64, default="09:00", validators=[validate_times]
    )
    next_performance = models.DateTimeField(null=True)
    # Names of the people celebrated at next_performance.
    next_names = models.JSONField(null=True)

    class Meta:
        app_label = "nabbirthdayd"

    def times_list(self):
        """Sorted HH:MM singing times (the field is validated on save)."""
        return schedule.parse_times(self.times)


class Birthday(models.Model):
    name = models.CharField(max_length=NAME_MAX_LENGTH)
    month = models.IntegerField(
        validators=[
            validators.MinValueValidator(1),
            validators.MaxValueValidator(12),
        ]
    )
    day = models.IntegerField(
        validators=[
            validators.MinValueValidator(1),
            validators.MaxValueValidator(31),
        ]
    )
    # Optional birth year, to display the age.
    year = models.IntegerField(null=True, blank=True)
    # Custom wish said before the song (voice.PLACEHOLDER: the name);
    # empty: voice.DEFAULT_WISH.
    wish = models.CharField(
        max_length=voice.WISH_MAX_LENGTH, blank=True, default=""
    )
    # Synthesis requested from the message server (see voice.prepare_voices):
    # announcement id and text, last error, time of a refused synthesis.
    voice_request = models.IntegerField(null=True, blank=True)
    voice_request_text = models.CharField(
        max_length=MESSAGE_MAX_LENGTH, blank=True, default=""
    )
    voice_error = models.CharField(max_length=300, blank=True, default="")
    voice_failed_at = models.DateTimeField(null=True, blank=True)

    class Meta:
        app_label = "nabbirthdayd"
        ordering = ("month", "day", "name")

    def __str__(self):
        return f"{self.name} ({self.day:02d}/{self.month:02d})"

    def wish_text(self):
        return voice.wish_text(self.name, self.wish)
