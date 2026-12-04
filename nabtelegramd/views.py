from django.core.exceptions import ValidationError
from django.shortcuts import render
from django.utils.translation import gettext as _
from django.views.generic import TemplateView

from nabcommon.services import signal_daemon

from . import commands, telegram
from .commands import now
from .models import Account, Config


class SettingsView(TemplateView):
    template_name = "nabtelegramd/settings.html"

    def get_context_data(self, **kwargs):
        context = super().get_context_data(**kwargs)
        config = Config.load()
        context["config"] = config
        context["accounts"] = Account.objects.all()
        context["pairing_minutes"] = int(
            commands.PAIRING_VALIDITY.total_seconds() // 60
        )
        if commands.code_pending(
            config.pairing_code, config.pairing_expires, now()
        ):
            context["pairing_code"] = config.pairing_code
            context["pairing_link"] = (
                f"https://t.me/{config.bot_username}"
                f"?start={config.pairing_code.replace('-', '')}"
            )
        return context

    def post(self, request, *args, **kwargs):
        actions = {
            "token": self.set_token,
            "pair": self.new_pairing_code,
            "remove": self.remove_account,
            "forget": self.forget,
        }
        action = actions.get(request.POST.get("action"))
        error = None
        if action is None:
            error = _("Unknown action")
        else:
            try:
                action(request.POST)
            except ValidationError as validation_error:
                error = validation_error.message
            else:
                signal_daemon("nabtelegramd")
        context = self.get_context_data(**kwargs)
        context["error"] = error
        return render(request, SettingsView.template_name, context=context)

    @staticmethod
    def set_token(data):
        token = data.get("token", "").strip()
        if not telegram.TOKEN_RE.match(token):
            raise ValidationError(
                _("This does not look like a token given by @BotFather.")
            )
        try:
            bot = telegram.get_me(token)
        except telegram.TelegramError as error:
            raise ValidationError(
                _("Telegram refused this token: %(error)s") % {"error": error}
            ) from error
        config = Config.load()
        config.token = token
        config.bot_username = str(bot.get("username", ""))[:64]
        config.update_offset = None
        config.save()

    @staticmethod
    def new_pairing_code(data):
        config = Config.load()
        config.pairing_code = commands.new_pairing_code()
        config.pairing_expires = now() + commands.PAIRING_VALIDITY
        config.save(update_fields=["pairing_code", "pairing_expires"])

    @staticmethod
    def remove_account(data):
        try:
            account_id = int(data.get("id", ""))
        except ValueError as error:
            raise ValidationError(_("Invalid value")) from error
        Account.objects.filter(id=account_id).delete()

    @staticmethod
    def forget(data):
        Account.objects.all().delete()
        config = Config.load()
        config.token = ""
        config.bot_username = ""
        config.pairing_code = ""
        config.update_offset = None
        config.save()
