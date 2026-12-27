import asyncio
import datetime
import json
import logging
import sys
from typing import NamedTuple

from nabcommon.nabservice import NabRecurrentService

from . import schedule, voice

logger = logging.getLogger(__name__)

# Song shipped with nabsurprised (nabd looks into every service's sounds).
BIRTHDAY_SONG = "nabsurprised/birthday/*.mp3"
CHOREOGRAPHY = "urn:x-chor:streaming"


class Wish(NamedTuple):
    month: int
    day: int
    name: str
    text: str


class Settings(NamedTuple):
    """What the daemon needs from the database (read once per reload)."""

    times: list[str]
    birthdays: list[schedule.Birthday]
    wishes: list[Wish]


def wish_sounds(names, wishes, date):
    """
    Wishes ready to be said for these names on this date (the others are
    skipped). Two people with the same name may have different wishes: the
    one celebrated on that date is chosen; "Sing now!" (another date) says
    every wish of the name.
    """
    texts = []
    for name in names or []:
        same_name = [w for w in wishes if w.name == name]
        today = [
            w
            for w in same_name
            if schedule.celebrated_on(w.month, w.day, date)
        ]
        texts += [w.text for w in today or same_name]
    return [
        voice.voice_resource(text)
        for text in dict.fromkeys(texts)
        if voice.voice_path(text).exists()
    ]


class NabBirthdayd(NabRecurrentService):
    DAEMON_PIDFILE = "/run/nabbirthdayd.pid"

    def __init__(self):
        super().__init__()
        # Set when the birthdays change: prepare their wishes again.
        self.voices_changed = asyncio.Event()

    async def get_config(self):
        from . import models

        config = await models.Config.load_async()
        birthdays = []
        wishes = []
        async for b in models.Birthday.objects.all():
            birthdays.append((b.month, b.day, b.name))
            wishes.append(Wish(b.month, b.day, b.name, b.wish_text()))
        return (
            config.next_performance,
            config.next_names,
            Settings(config.times_list(), birthdays, wishes),
        )

    async def reload_config(self):
        self.voices_changed.set()
        await super().reload_config()

    def start_service_loop(self, loop):
        self.voices_task = loop.create_task(self.voices_loop())
        return super().start_service_loop(loop)

    async def stop_service_loop(self):
        self.voices_task.cancel()
        await super().stop_service_loop()

    async def voices_loop(self):
        """Prepare the wishes in the background (see voice.prepare_voices)."""
        loop = asyncio.get_running_loop()
        while self.running:
            self.voices_changed.clear()
            try:
                delay = await loop.run_in_executor(None, voice.prepare_voices)
            except Exception:  # never stop singing because of the voice
                logger.exception("could not prepare the wishes")
                delay = voice.RETRY_DELAY_S
            try:
                await asyncio.wait_for(self.voices_changed.wait(), delay)
            except asyncio.TimeoutError:
                pass

    async def update_next(self, next_date, next_args):
        from . import models

        config = await models.Config.load_async()
        config.next_performance = next_date
        config.next_names = next_args
        await config.save_async(
            update_fields=["next_performance", "next_names"]
        )

    def compute_next(self, saved_date, saved_args, settings, reason):
        # Same decision for every reason: a due performance is played, even
        # right after another one (see schedule.due_or_next).
        return schedule.due_or_next(
            saved_date,
            saved_args,
            settings.birthdays,
            settings.times,
            datetime.datetime.now(datetime.timezone.utc),
            schedule.system_tz(),
        )

    async def perform(self, expiration, args, settings):
        # NabRecurrentService passes the scheduled time plus one minute. If
        # the rabbit is asleep, it sings when it wakes up, until the end of
        # the day of the scheduled time.
        zone = schedule.system_tz()
        scheduled = (expiration - datetime.timedelta(minutes=1)).astimezone(
            zone
        )
        end_of_day = scheduled.replace(
            hour=23, minute=59, second=59, microsecond=0
        )
        expiration = max(
            expiration, end_of_day.astimezone(datetime.timezone.utc)
        )
        logger.info("happy birthday to %s", args)
        sounds = wish_sounds(args, settings.wishes, scheduled.date())
        packet = {
            "type": "command",
            "sequence": [
                {
                    "audio": sounds + [BIRTHDAY_SONG],
                    "choreography": CHOREOGRAPHY,
                }
            ],
            "expiration": expiration.isoformat(),
        }
        self.writer.write((json.dumps(packet) + "\r\n").encode("utf8"))
        await self.writer.drain()


if __name__ == "__main__":
    NabBirthdayd.main(sys.argv[1:])
