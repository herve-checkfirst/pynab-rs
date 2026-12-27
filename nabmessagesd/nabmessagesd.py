import asyncio
import datetime
import json
import logging
import sys
import time
from pathlib import Path
from typing import NamedTuple

from nabcommon.nabservice import NabRecurrentService

from . import client
from .polling import poll_due

logger = logging.getLogger(__name__)

# Downloaded messages; nabd finds them as "nabmessagesd/received/<id>.mp3".
RECEIVED_DIR = (
    Path(__file__).resolve().parent / "sounds" / "nabmessagesd" / "received"
)
RESOURCE = "nabmessagesd/received/{}.mp3"
CHOREOGRAPHY = "urn:x-chor:streaming"
# A message waits this long for the rabbit to wake up.
MESSAGE_EXPIRATION = datetime.timedelta(days=1)
# Downloaded files older than this are deleted.
KEEP_FILES_S = 2 * 24 * 3600


class Settings(NamedTuple):
    """What the daemon needs from Config (read once per reload)."""

    enrolled: bool
    server_url: str
    token: str
    interval: datetime.timedelta


def download_ready_messages(server, token) -> list[client.Message]:
    """Download ready messages (blocking); ServerError on any failure."""
    RECEIVED_DIR.mkdir(parents=True, exist_ok=True)
    messages = client.fetch_messages(server, token)
    for message in messages:
        client.download_message_audio(
            server, token, message.id, RECEIVED_DIR / f"{message.id}.mp3"
        )
    return messages


def remove_old_files(now_s):
    """Delete old messages, and downloads left unfinished (.part)."""
    for path in RECEIVED_DIR.glob("*"):
        if path.suffix in (".mp3", ".part") and (
            now_s - path.stat().st_mtime > KEEP_FILES_S
        ):
            path.unlink(missing_ok=True)


class NabMessagesd(NabRecurrentService):
    DAEMON_PIDFILE = "/run/nabmessagesd.pid"

    async def get_config(self):
        from . import models

        config = await models.Config.load_async()
        settings = Settings(
            config.enrolled,
            config.server_url,
            config.token,
            datetime.timedelta(minutes=config.poll_minutes),
        )
        return (config.next_poll, None, settings)

    async def update_next(self, next_date, next_args):
        from . import models

        config = await models.Config.load_async()
        config.next_poll = next_date
        # Only this field: the settings card may save the others meanwhile.
        await config.save_async(update_fields=["next_poll"])

    def compute_next(self, saved_date, saved_args, settings, reason):
        now = datetime.datetime.now(datetime.timezone.utc)
        after_poll = reason == NabRecurrentService.Reason.PERFORMANCE_PLAYED
        when = poll_due(
            saved_date, settings.enrolled, settings.interval, after_poll, now
        )
        return None if when is None else (when, None)

    async def perform(self, expiration, args, settings):
        from . import models

        loop = asyncio.get_running_loop()
        last_poll = datetime.datetime.now(datetime.timezone.utc)
        try:
            messages = await loop.run_in_executor(
                None,
                download_ready_messages,
                settings.server_url,
                settings.token,
            )
            for message in messages:
                # Already said but not acknowledged (server unreachable last
                # time): acknowledge only, never say a message twice.
                said = await models.Received.objects.filter(
                    message_id=message.id
                ).aexists()
                if not said:
                    await self.say(message.id)
                    await models.Received.objects.acreate(
                        message_id=message.id,
                        text=message.text,
                        sender=message.sender,
                    )
                await loop.run_in_executor(
                    None,
                    client.acknowledge,
                    settings.server_url,
                    settings.token,
                    message.id,
                )
                logger.info("message %s delivered", message.id)
            last_error = ""
        except client.ServerError as error:
            logger.warning("voice server: %s", error)
            last_error = str(error)[:300]
        # Only these fields: the settings card may save the others meanwhile
        # (a "Forget this server" must not be undone by a running poll).
        await models.Config.objects.filter(pk=1).aupdate(
            last_poll=last_poll, last_error=last_error
        )
        await loop.run_in_executor(None, remove_old_files, time.time())

    async def say(self, message_id):
        expiration = (
            datetime.datetime.now(datetime.timezone.utc) + MESSAGE_EXPIRATION
        )
        packet = {
            "type": "command",
            "sequence": [
                {
                    "audio": [RESOURCE.format(message_id)],
                    "choreography": CHOREOGRAPHY,
                }
            ],
            "expiration": expiration.isoformat(),
        }
        self.writer.write((json.dumps(packet) + "\r\n").encode("utf8"))
        await self.writer.drain()


if __name__ == "__main__":
    NabMessagesd.main(sys.argv[1:])
