from django.db import models

from nabcommon import singleton_model


class Config(singleton_model.SingletonModel):
    # Token given by @BotFather; never displayed.
    token = models.CharField(max_length=100, blank=True, default="")
    bot_username = models.CharField(max_length=64, blank=True, default="")
    # One-time code to pair a Telegram account (see commands.code_matches).
    pairing_code = models.CharField(max_length=9, blank=True, default="")
    pairing_expires = models.DateTimeField(null=True)
    # Next update to fetch: saved before acting on an update, so that a
    # command (e.g. reboot) is never played twice.
    update_offset = models.BigIntegerField(null=True)

    class Meta:
        app_label = "nabtelegramd"


class Account(models.Model):
    """Telegram account allowed to use the bot."""

    chat_id = models.BigIntegerField(unique=True)
    name = models.CharField(max_length=100)
    paired_at = models.DateTimeField(auto_now_add=True)

    class Meta:
        app_label = "nabtelegramd"
        ordering = ("paired_at",)
