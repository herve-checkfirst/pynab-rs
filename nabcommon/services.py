"""
Links of the web interface with the daemons in Rust (nabd-rs and nabz), and
the convention of its JSON answers.

JSON views answer {"status": "ok", ...} on success, and
{"status": "error", "message": ...} on failure, with an HTTP error code:
use ok() and error(). (Older views of pynab also answer "timeout" or
"done", and errors with the code 200: their pages expect it.)
"""

import asyncio
import contextlib
import json
import logging
import subprocess

from django.http import JsonResponse

# The JSON protocol of nabd (PROTOCOL.md).
NABD_HOST = "127.0.0.1"
NABD_PORT = 10543
NABD_CONNECT_TIMEOUT_S = 0.5
# nabd sends its state as soon as a client connects.
NABD_STATE_TIMEOUT_S = 1.0


def ok(**data) -> JsonResponse:
    return JsonResponse({"status": "ok", **data})


def error(status: int, message: str) -> JsonResponse:
    return JsonResponse({"status": "error", "message": message}, status=status)


class NabdError(Exception):
    """nabd did not answer: not running, connection closed, or busy."""


class NabdTimeout(NabdError):
    """nabd did not answer the request in time."""


@contextlib.asynccontextmanager
async def nabd_connection():
    """(reader, writer) of a connection to nabd, closed at the end."""
    try:
        # The port is read at each connection: the tests move it.
        reader, writer = await asyncio.wait_for(
            asyncio.open_connection(NABD_HOST, NABD_PORT),
            NABD_CONNECT_TIMEOUT_S,
        )
    except asyncio.TimeoutError:
        raise NabdError("Communication with Nabd timed out.") from None
    except OSError:
        raise NabdError("Nabd is not running.") from None
    try:
        yield reader, writer
    finally:
        writer.close()


def send_packet(writer, packet: dict) -> None:
    """Write a packet (one JSON line); flushed by the next drain()."""
    writer.write((json.dumps(packet) + "\r\n").encode("utf8"))


async def read_packet(reader) -> dict:
    line = await reader.readline()
    if not line:
        raise NabdError("Nabd closed the connection.")
    return json.loads(line)


async def expect_idle(reader) -> None:
    """Check the state sent by nabd on connection: the rabbit is idle."""
    try:
        packet = await asyncio.wait_for(
            read_packet(reader), NABD_STATE_TIMEOUT_S
        )
    except asyncio.TimeoutError:
        raise NabdError("Communication with Nabd timed out.") from None
    if packet.get("type") != "state" or "state" not in packet:
        raise NabdError("Expected state packet")
    if packet["state"] != "idle":
        raise NabdError(f"Nabaztag is busy ({packet['state']})")


async def exchange(reader, writer, packet: dict, timeout: float) -> dict:
    """
    Send a packet and return the response of nabd to it (same request_id,
    by default the type of the packet); other packets are skipped.
    """
    request_id = packet.get("request_id", packet["type"])
    send_packet(writer, {**packet, "request_id": request_id})
    await writer.drain()

    async def response():
        while True:
            answer = await read_packet(reader)
            if (
                answer.get("type") == "response"
                and answer.get("request_id") == request_id
            ):
                return answer

    try:
        return await asyncio.wait_for(response(), timeout)
    except asyncio.TimeoutError:
        raise NabdTimeout(
            f"Communication with Nabd timed out ({packet['type']})."
        ) from None


def nabd_request(packet: dict, timeout: float, idle=False) -> dict:
    """
    Send a packet to nabd and return its response (PROTOCOL.md), waiting at
    most `timeout` seconds for it. With `idle`, the rabbit must be idle.
    Raises NabdError (NabdTimeout when the answer is late).
    """

    async def request():
        async with nabd_connection() as (reader, writer):
            if idle:
                await expect_idle(reader)
            return await exchange(reader, writer, packet, timeout)

    return asyncio.run(request())


# nabz runs every service in one process (nabz.service), whose PID is known
# by systemd: no PID file is trusted. Through sudo, so that nabweb can do it
# without root (nabweb/sudoers); the path is the one of the sudoers rule.
RELOAD_COMMAND = [
    "sudo",
    "-n",
    "/bin/systemctl",
    "kill",
    "--signal=SIGUSR1",
    "--kill-who=main",
    "nabz.service",
]
RELOAD_TIMEOUT_S = 10


def signal_daemon(service: str) -> None:
    """
    Ask a service to read its settings again: SIGUSR1 to nabz, which
    reloads all its services (a single signal for all of them). Services
    reading the database at each event (nabiftttd) need nothing. Nothing
    happens if nabz does not run; `service` only names the caller in the
    log.
    """
    try:
        result = subprocess.run(
            RELOAD_COMMAND,
            capture_output=True,
            text=True,
            check=False,
            timeout=RELOAD_TIMEOUT_S,
        )
    except (OSError, subprocess.SubprocessError) as error:
        logging.warning("reloading %s: %s", service, error)
        return
    if result.returncode != 0:
        logging.warning(
            "reloading %s: %s", service, result.stderr.strip()[-200:]
        )
