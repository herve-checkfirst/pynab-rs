#!/usr/bin/env python3
"""Integration test of nabd-rs over its TCP protocol, without hardware.

Usage: start `nabd-rs run --pidfile /tmp/nabd.pid` (port 10543 free), then
run this script. It plays the packets of the services (those of pynab) and checks the
answers; it prints each check and exits 1 on the first failure.

With --simulated, against `nabd-rs run --simulated` instead: the same packets,
then a hand on the rabbit (`sim` packets): a tag on the nose, a click that
cancels a command, a choreography that turns the ears, a sound played at its
pace (it needs the sounds of nabd in the data directory, /opt/nabz/donnees,
as on the rabbit).
--remembered UID APP: the ztamp (ST25TB) UID is in nabtags/etat/tags.json
as APP.
Run by `nabd-rs/test-simule.sh` (step simule of batterie.sh), both ways.
"""

import argparse
import base64
import json
import pathlib
import socket
import sys
import time
import wave

ADDRESS = ("127.0.0.1", 10543)
# The sound played, in donnees/ of the repository and in the data directory.
SOUND = "rfid/rfid.wav"
SOUND_FILE = (
    pathlib.Path(__file__).resolve().parents[3] / "donnees/nabd/sounds" / SOUND
)

parser = argparse.ArgumentParser()
parser.add_argument("--simulated", action="store_true")
parser.add_argument("--remembered", nargs=2, metavar=("UID", "APP"))
options = parser.parse_args()
if options.remembered and not options.simulated:
    parser.error("--remembered needs --simulated")
SIMULATED = options.simulated


class Service:
    def __init__(self):
        self.socket = socket.create_connection(ADDRESS, timeout=10)
        self.buffer = b""
        self.events = []

    def send(self, packet):
        data = (
            packet
            if isinstance(packet, bytes)
            else json.dumps(packet).encode()
        )
        self.socket.sendall(data + b"\r\n")

    def read(self):
        """The next packet; a timeout is a failure."""
        try:
            return self.read_quietly()
        except socket.timeout:
            check("answer of nabd-rs", False, "timed out")

    def response(self, packet=None):
        """Sends a packet (if any), returns the next response; events kept."""
        if packet is not None:
            self.send(packet)
        while True:
            received = self.read()
            if received.get("type") == "response":
                return received
            self.events.append(received)

    def wait_event(self, matches, timeout=10, what="event"):
        """The first packet that `matches`, kept or read in `timeout` s."""
        deadline = time.time() + timeout
        self.socket.settimeout(timeout)
        while time.time() < deadline:
            for event in self.events:
                if matches(event):
                    self.events.remove(event)
                    return event
            try:
                self.events.append(self.read_quietly())
            except socket.timeout:
                break
        check(what + " received", False, f"not within {timeout} s")

    def read_quietly(self):
        """read, a timeout raised instead of reported."""
        while b"\n" not in self.buffer:
            chunk = self.socket.recv(65536)
            if not chunk:
                raise EOFError("connection closed")
            self.buffer += chunk
        line, self.buffer = self.buffer.split(b"\n", 1)
        return json.loads(line)


def wait_state(service, state):
    return service.wait_event(
        lambda e: e == {"type": "state", "state": state}, what="state " + state
    )


def check(name, condition, detail=None):
    print(
        ("ok   " if condition else "FAIL ")
        + name
        + ("" if condition else f" : {detail}")
    )
    if not condition:
        sys.exit(1)


first = Service()
state = first.read()
check(
    "state at connection", state == {"type": "state", "state": "idle"}, state
)

# A connection that just left (the probe of test-simule.sh) may still be
# counted for a moment.
for _ in range(20):
    gestalt = first.response({"type": "gestalt", "request_id": "g"})
    if gestalt.get("connections") == 1:
        break
    time.sleep(0.1)
hardware = gestalt.get("hardware") or {}
check(
    "gestalt",
    gestalt.get("request_id") == "g"
    and gestalt.get("state") == "idle"
    and gestalt.get("connections") == 1
    and hardware.get("simulated") is SIMULATED
    and hardware.get("rfid") is SIMULATED
    and hardware.get("left_ear_status")
    == ("ok (position=0)" if SIMULATED else "broken")
    and isinstance(gestalt.get("uptime"), int),
    gestalt,
)

bad = first.response(b"{not json")
check(
    "invalid JSON",
    bad.get("class") == "JSONDecodeError" and "request_id" not in bad,
    bad,
)
check(
    "missing type",
    first.response({"foo": 1}).get("message") == "Missing type slot",
)
unknown = first.response({"type": "dance", "request_id": 7})
check(
    "unknown type",
    unknown.get("message") == "Packet of unknown type (dance)"
    and unknown.get("request_id") == 7,
    unknown,
)

check(
    "info without id",
    first.response({"type": "info"}).get("message")
    == "Missing required info_id slot",
)
check(
    "info without tempo",
    first.response(
        {"type": "info", "info_id": "x", "animation": {"colors": []}}
    ).get("message")
    == "Missing required tempo slot in animation",
)
info = {
    "type": "info",
    "info_id": "weather",
    "animation": {"tempo": 10, "colors": [{"left": "ff0000"}]},
}
check("info", first.response(info).get("status") == "ok")
check(
    "info removed",
    first.response({"type": "info", "info_id": "weather"}).get("status")
    == "ok",
)

check(
    "ears invalid",
    first.response({"type": "ears", "left": "x"}).get("message")
    == "Invalid left slot, expected an int",
)
check(
    "ears",
    first.response(
        {"type": "ears", "left": 3, "right": 5, "request_id": "e"}
    ).get("status")
    == "ok",
)

check(
    "command without sequence",
    first.response({"type": "command"}).get("message")
    == "Missing required sequence slot",
)
command = {
    "type": "command",
    "request_id": "c1",
    "sequence": [{"audio": ["nabd/missing.mp3"]}],
}
played = first.response(command)
check(
    "command",
    played.get("status") == "error"
    and played.get("class") == "SoundError"
    and played.get("request_id") == "c1",
    played,
)
expired = first.response(
    dict(command, request_id="c2", expiration="2020-01-01T00:00:00Z")
)
check("expired command", expired.get("status") == "expired", expired)
message = first.response(
    {
        "type": "message",
        "request_id": "m",
        "body": [{"audio": []}],
        "signature": {},
    }
)
check("message", message.get("status") == "ok", message)

not_playing = first.response({"type": "cancel", "request_id": "nothing"})
check(
    "cancel without command",
    not_playing.get("class") == "NotPlaying",
    not_playing,
)

check(
    "mode idle",
    first.response(
        {
            "type": "mode",
            "mode": "idle",
            "events": ["asr/*", "button", "rfid/*"],
        }
    ).get("status")
    == "ok",
)
check(
    "bad mode",
    first.response({"type": "mode", "mode": "x"}).get("message")
    == "Mode packet with unknown mode slot",
)

check(
    "sleep",
    first.response({"type": "sleep", "request_id": "s"}).get("status") == "ok",
)
wait_state(first, "asleep")
check("asleep broadcast", True)
check(
    "test while asleep",
    first.response({"type": "test", "test": "nothing"}).get("status")
    == "failure",
)
check("wakeup", first.response({"type": "wakeup"}).get("status") == "ok")
wait_state(first, "idle")
check("idle broadcast", True)

second = Service()
second.read()
check(
    "interactive",
    second.response(
        {"type": "mode", "mode": "interactive", "events": ["button"]}
    ).get("status")
    == "ok",
)
wait_state(first, "interactive")
check("interactive broadcast", True)
taken = first.response({"type": "mode", "mode": "interactive"})
check(
    "interactive already taken",
    taken.get("class") == "AlreadyInInteractiveMode",
    taken,
)
quick = second.response({"type": "command", "request_id": "i", "sequence": []})
check("interactive command", quick.get("status") == "ok", quick)
second.socket.close()
wait_state(first, "idle")
check("idle after the interactive service left", True)

write = {
    "type": "rfid_write",
    "uid": "04:76:5a:12:34:56:78",
    "picture": 1,
    "app": "nabradio",
    "tech": "iso14443a_t2t",
}
if SIMULATED:
    # A reader, but no tag on the nose: it waits for the tag, 0.5 s.
    write = first.response(dict(write, timeout=0.5))
    check(
        "rfid_write without the tag", write.get("status") == "timeout", write
    )
else:
    write = first.response(write)
    check(
        "rfid_write without reader",
        write.get("class") == "NFCException",
        write,
    )
    refused = first.response({"type": "sim", "button": "click"})
    check("sim refused", refused.get("class") == "NotSimulated", refused)
check(
    "rfid_write invalid",
    first.response({"type": "rfid_write", "uid": "04", "tech": "nfcf"}).get(
        "message"
    )
    == "rfid_write packet with missing or invalid slots",
)
config = first.response(
    {"type": "config-update", "service": "nabd", "slot": "locale"}
)
check("config-update", config.get("status") == "ok", config)


def data_url(steps):
    """A choreography given in the packet (MTL opcodes, choreography.rs)."""
    return "data:application/x-nabaztag-mtl-choreography;base64," + (
        base64.b64encode(bytes(steps)).decode()
    )


def hardware_now(service):
    return service.response({"type": "gestalt"}).get("hardware") or {}


def ears_now(service):
    hardware = hardware_now(service)
    return hardware.get("left_ear_status"), hardware.get("right_ear_status")


def wait_ears(service, expected, timeout=20):
    """Polls gestalt until the ears are at `expected`; the last statuses."""
    deadline = time.time() + timeout
    while True:
        now = ears_now(service)
        if now == expected or time.time() > deadline:
            return now
        time.sleep(0.2)


if SIMULATED:
    # The hand, as nabzctl sim: its own connection; `first` listens
    # (mode idle, events rfid/* and button).
    hand = Service()
    hand.read()

    def rfid_event(kind):
        return first.wait_event(
            lambda e: e.get("type") == "rfid_event" and e.get("event") == kind,
            what="rfid_event " + kind,
        )

    uid = "d0:02:1b:05:04:03:02:01"
    put = hand.response(
        {
            "type": "sim",
            "request_id": "t",
            "tag": {"tech": "st25tb", "uid": uid},
        }
    )
    check("sim tag", put.get("status") == "ok", put)
    event = rfid_event("detected")
    check(
        "rfid_event detected",
        event.get("uid") == uid
        and event.get("support") == "empty"
        and "remembered" not in event,
        event,
    )
    hand.response({"type": "sim", "tag": None})
    event = rfid_event("removed")
    check("rfid_event removed", event.get("uid") == uid, event)

    if options.remembered:
        uid, app = options.remembered
        hand.response({"type": "sim", "tag": {"tech": "st25tb", "uid": uid}})
        event = rfid_event("detected")
        check(
            "remembered tag",
            event.get("uid") == uid
            and event.get("remembered") is True
            and event.get("app") == app,
            event,
        )
        hand.response({"type": "sim", "tag": None})
        rfid_event("removed")

    # The sound of a tag (1.6 s), played silently at its pace.
    with wave.open(str(SOUND_FILE)) as sound:
        duration = sound.getnframes() / sound.getframerate()
    start = time.time()
    played = first.response(
        {
            "type": "command",
            "request_id": "sound",
            "sequence": [{"audio": [SOUND]}],
        }
    )
    took = time.time() - start
    check(
        "sound played at its pace",
        played.get("status") == "ok"
        and 0.9 * duration <= took <= duration + 20,
        f"{played}, {took:.1f} s for {duration:.1f} s",
    )

    # A click cancels a command (cancelable by default): a choreography
    # that waits 255 * 2.55 s. The states of the sound above are dropped.
    first.events.clear()
    first.send(
        {
            "type": "command",
            "request_id": "long",
            "sequence": [{"choreography": data_url([0, 1, 255, 255, 0])}],
        }
    )
    wait_state(first, "playing")
    click = hand.response(
        {"type": "sim", "request_id": "c", "button": "click"}
    )
    check("sim button click", click.get("status") == "ok", click)
    canceled = first.wait_event(
        lambda e: e.get("type") == "response"
        and e.get("request_id") == "long",
        what="response to the command",
    )
    check("click cancels", canceled.get("status") == "canceled", canceled)
    wait_state(first, "idle")
    check("idle after the cancel", True)

    # A choreography of an interactive service: the ears go to 10 and 7,
    # the nose turns green; back to idle, the ears go back to their rest
    # positions (the ears packet above: 3 and 5).
    first.events.clear()
    dancer = Service()
    dancer.read()
    dancer.response({"type": "mode", "mode": "interactive", "events": []})
    chor = [0, 8, 0, 10, 0, 0, 8, 1, 7, 0, 0, 7, 4, 0, 255, 0, 0, 0, 0, 19]
    danced = dancer.response(
        {
            "type": "command",
            "request_id": "dance",
            "sequence": [{"choreography": data_url(chor)}],
        }
    )
    check("choreography", danced.get("status") == "ok", danced)
    hardware = hardware_now(first)
    nose = (hardware.get("leds") or [{}])[0]
    check(
        "ears and nose after the choreography",
        (hardware.get("left_ear_status"), hardware.get("right_ear_status"))
        == ("ok (position=10)", "ok (position=7)")
        and nose.get("color") == "00ff00",
        hardware,
    )
    dancer.socket.close()
    wait_state(first, "idle")
    rest = wait_ears(first, ("ok (position=3)", "ok (position=5)"))
    check(
        "ears back at rest",
        rest == ("ok (position=3)", "ok (position=5)"),
        rest,
    )
    hand.socket.close()
    time.sleep(0.2)

third = Service()
third.read()
third.send(b"x" * ((1 << 20) + 1))
try:
    third.response({"type": "gestalt"})
    check("long line refused", False, "answered")
except (EOFError, ConnectionResetError):
    check("long line refused", True)

check(
    "still alive", first.response({"type": "gestalt"}).get("connections") == 1
)
print("tout est bon")
