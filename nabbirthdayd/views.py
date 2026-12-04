import datetime

from django.core.exceptions import ValidationError
from django.http import JsonResponse
from django.shortcuts import render
from django.utils.translation import gettext as _
from django.utils.translation import gettext_lazy
from django.views.generic import TemplateView

from nabcommon.services import signal_daemon
from nabmessagesd.client import MESSAGE_MAX_LENGTH

from . import schedule, voice
from .models import NAME_MAX_LENGTH, Birthday, Config

PRESETS = (
    ("09:00", gettext_lazy("Once (9 am)")),
    ("09:00, 13:00, 19:00", gettext_lazy("Three times (9 am, 1 pm, 7 pm)")),
    ("08:00, 19:30", gettext_lazy("Morning and evening (8 am, 7:30 pm)")),
)


def rabbit_now():
    """Current time in the rabbit's time zone."""
    return datetime.datetime.now(schedule.system_tz())


def voice_server_enrolled():
    """The wishes need the message server of the Messages service."""
    from nabmessagesd.models import Config as MessagesConfig

    return MessagesConfig.load().enrolled


def next_names(today):
    """Names of the next birthday (several people may share it)."""
    birthdays = list(Birthday.objects.all())
    if not birthdays:
        return []
    soonest = min(
        schedule.days_until(b.month, b.day, today) for b in birthdays
    )
    return [
        b.name
        for b in birthdays
        if schedule.days_until(b.month, b.day, today) == soonest
    ]


class SettingsView(TemplateView):
    template_name = "nabbirthdayd/settings.html"

    def get_context_data(self, **kwargs):
        context = super().get_context_data(**kwargs)
        config = Config.load()
        now = rabbit_now()
        enrolled = voice_server_enrolled()
        utc_now = datetime.datetime.now(datetime.timezone.utc)
        birthdays = [
            {
                "id": b.id,
                "name": b.name,
                "wish": b.wish,
                "wish_text": b.wish_text(),
                "voice": voice.status(b, enrolled, utc_now),
                "voice_error": b.voice_error,
                "year": b.year,
                "date": datetime.date(schedule.LEAP_YEAR, b.month, b.day),
                "days": schedule.days_until(b.month, b.day, now.date()),
                "age": schedule.age_at_next(
                    b.month, b.day, b.year, now.date()
                ),
            }
            for b in Birthday.objects.all()
        ]
        birthdays.sort(key=lambda b: (b["days"], b["name"].lower()))
        context["config"] = config
        context["times"] = ", ".join(config.times_list())
        context["birthdays"] = birthdays
        context["presets"] = PRESETS
        context["max_times"] = schedule.MAX_TIMES
        context["name_max_length"] = NAME_MAX_LENGTH
        context["wish_max_length"] = voice.WISH_MAX_LENGTH
        context["default_wish"] = voice.DEFAULT_WISH
        context["placeholder"] = voice.PLACEHOLDER
        context["voice_enrolled"] = enrolled
        if config.next_performance:
            # Naive local time: Django would render aware datetimes in UTC.
            context["next_performance"] = config.next_performance.astimezone(
                now.tzinfo
            ).replace(tzinfo=None)
            context["next_names"] = ", ".join(config.next_names or [])
        return context

    def post(self, request, *args, **kwargs):
        actions = {
            "save": self.save_birthday,
            "delete": self.delete,
            "times": self.set_times,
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
                signal_daemon("nabbirthdayd")
        context = self.get_context_data(**kwargs)
        context["error"] = error
        return render(request, SettingsView.template_name, context=context)

    @staticmethod
    def save_birthday(data):
        """Add a birthday, or change it when data has its id."""
        name = data.get("name", "").strip()
        if not 0 < len(name) <= NAME_MAX_LENGTH:
            raise ValidationError(
                _("Please enter a name (%(max)s characters at most).")
                % {"max": NAME_MAX_LENGTH}
            )
        try:
            date = datetime.date.fromisoformat(data.get("date", ""))
        except ValueError as error:
            raise ValidationError(_("Please enter a valid date.")) from error
        unknown_year = bool(data.get("unknown_year"))
        if not unknown_year and date > rabbit_now().date():
            raise ValidationError(_("The date of birth is in the future."))
        wish = ""
        if data.get("wish_kind") == "custom":
            wish = data.get("wish", "").strip()
            if not 0 < len(wish) <= voice.WISH_MAX_LENGTH:
                raise ValidationError(
                    _("Please enter a wish (%(max)s characters at most).")
                    % {"max": voice.WISH_MAX_LENGTH}
                )
        if len(voice.wish_text(name, wish)) > MESSAGE_MAX_LENGTH:
            raise ValidationError(
                _(
                    "The wish is too long once the name is put in "
                    "(%(max)s characters at most)."
                )
                % {"max": MESSAGE_MAX_LENGTH}
            )
        fields = {
            "name": name,
            "month": date.month,
            "day": date.day,
            "year": None if unknown_year else date.year,
            "wish": wish,
        }
        if data.get("id"):
            try:
                birthday = Birthday.objects.get(id=int(data["id"]))
            except (ValueError, Birthday.DoesNotExist) as error:
                raise ValidationError(_("Invalid value")) from error
            for field, value in fields.items():
                setattr(birthday, field, value)
            # Only these fields: the daemon may save the voice_* ones meanwhile.
            birthday.save(update_fields=list(fields))
        else:
            Birthday.objects.create(**fields)

    @staticmethod
    def delete(data):
        try:
            birthday_id = int(data.get("id", ""))
        except ValueError as error:
            raise ValidationError(_("Invalid value")) from error
        Birthday.objects.filter(id=birthday_id).delete()

    @staticmethod
    def set_times(data):
        try:
            times = schedule.parse_times(data.get("times", ""))
        except ValueError as error:
            raise ValidationError(
                _(
                    "Invalid times: use HH:MM, 9h or 9h30, separated by "
                    "commas (at most %(max)s)."
                )
                % {"max": schedule.MAX_TIMES}
            ) from error
        config = Config.load()
        config.times = ", ".join(times)
        config.save(update_fields=["times"])

    def put(self, request, *args, **kwargs):
        """
        Sing now (test): due at once, played by the daemon on reload, with
        the wishes of the next birthday.
        """
        config = Config.load()
        # To the second, as nabz writes it.
        config.next_performance = datetime.datetime.now(
            datetime.timezone.utc
        ).replace(microsecond=0)
        config.next_names = next_names(rabbit_now().date()) or [_("test")]
        config.save(update_fields=["next_performance", "next_names"])
        signal_daemon("nabbirthdayd")
        return JsonResponse({"status": "ok"})
