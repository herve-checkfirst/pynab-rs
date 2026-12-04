import datetime

from django.core.exceptions import ValidationError
from django.http import JsonResponse
from django.shortcuts import render
from django.utils.translation import gettext as _
from django.views.generic import TemplateView

from nabcommon.services import signal_daemon

from . import client
from .client import MESSAGE_MAX_LENGTH, RABBIT_NAME_MAX_LENGTH
from .models import POLL_MINUTES_MAX, POLL_MINUTES_MIN, Config, Received

RECENT_MESSAGES = 10
ALL_RABBITS = "all"
# NABZ-XXXX-XXXX-XXXX without dashes (the server accepts both).
CODE_MIN_LENGTH = 16


class SettingsView(TemplateView):
    template_name = "nabmessagesd/settings.html"

    def get_context_data(self, **kwargs):
        context = super().get_context_data(**kwargs)
        config = Config.load()
        context["config"] = config
        context["received"] = Received.objects.all()[:RECENT_MESSAGES]
        context["message_max_length"] = MESSAGE_MAX_LENGTH
        context["rabbit_name_max_length"] = RABBIT_NAME_MAX_LENGTH
        context["poll_minutes_min"] = POLL_MINUTES_MIN
        context["poll_minutes_max"] = POLL_MINUTES_MAX
        context["all_rabbits"] = ALL_RABBITS
        context["code_min_length"] = CODE_MIN_LENGTH
        if config.enrolled:
            try:
                context["rabbits"] = client.list_rabbits(
                    config.server_url, config.token
                )
            except client.ServerError as error:
                context["rabbits_error"] = str(error)
        return context

    def post(self, request, *args, **kwargs):
        actions = {
            "enrol": self.enrol,
            "forget": self.forget,
            "interval": self.set_interval,
            "send": self.send,
        }
        action = actions.get(request.POST.get("action"))
        error = None
        if action is None:
            error = _("Unknown action")
        else:
            try:
                notice = action(request.POST)
            except ValidationError as validation_error:
                error = validation_error.message
            else:
                signal_daemon("nabmessagesd")
        context = self.get_context_data(**kwargs)
        context["error"] = error
        context["notice"] = None if error else notice
        return render(request, SettingsView.template_name, context=context)

    @staticmethod
    def enrol(data):
        try:
            server = client.normalize_url(data.get("server_url", ""))
        except ValueError as error:
            raise ValidationError(
                _("Invalid server address (e.g. https://voice.example.org).")
            ) from error
        name = data.get("rabbit_name", "").strip()
        if not 0 < len(name) <= RABBIT_NAME_MAX_LENGTH:
            raise ValidationError(
                _("Please enter a name (%(max)s characters at most).")
                % {"max": RABBIT_NAME_MAX_LENGTH}
            )
        code = data.get("code", "").strip()
        if len(code) < CODE_MIN_LENGTH:
            raise ValidationError(
                _("Please enter the code given by the administrator.")
            )
        try:
            answer = client.enrol(server, code, name)
        except client.ServerError as error:
            raise ValidationError(
                _("Enrolment refused: %(error)s") % {"error": error}
            ) from error
        config = Config.load()
        config.server_url = server
        config.token = answer.token
        config.rabbit_name = answer.name
        config.rabbit_id = answer.rabbit_id
        config.next_poll = None  # poll at once
        config.last_error = ""
        config.save()

    @staticmethod
    def send(data):
        """Write a message to a rabbit (or every rabbit) through the server."""
        text = data.get("text", "").strip()
        if not 0 < len(text) <= MESSAGE_MAX_LENGTH:
            raise ValidationError(
                _("Please write a message (%(max)s characters at most).")
                % {"max": MESSAGE_MAX_LENGTH}
            )
        recipient = data.get("recipient", "")
        if recipient == ALL_RABBITS:
            rabbit_ids = None
        else:
            try:
                rabbit_ids = [int(recipient)]
            except ValueError as error:
                raise ValidationError(_("Please choose a rabbit.")) from error
        config = Config.load()
        try:
            client.send_message(
                config.server_url, config.token, text, rabbit_ids
            )
        except client.ServerError as error:
            raise ValidationError(
                _("Message refused: %(error)s") % {"error": error}
            ) from error
        return _(
            "Message sent. It will be said in a few minutes, once its voice "
            "is ready and the rabbit has checked its messages."
        )

    @staticmethod
    def forget(data):
        config = Config.load()
        config.token = ""
        config.next_poll = None
        config.save()

    @staticmethod
    def set_interval(data):
        try:
            minutes = int(data.get("poll_minutes", ""))
        except ValueError as error:
            raise ValidationError(_("Invalid value")) from error
        if not POLL_MINUTES_MIN <= minutes <= POLL_MINUTES_MAX:
            raise ValidationError(_("Invalid value"))
        config = Config.load()
        config.poll_minutes = minutes
        config.next_poll = None  # recomputed from the new interval
        config.save()

    def put(self, request, *args, **kwargs):
        """Poll now."""
        config = Config.load()
        config.next_poll = datetime.datetime.now(datetime.timezone.utc)
        config.save()
        signal_daemon("nabmessagesd")
        return JsonResponse({"status": "ok"})
