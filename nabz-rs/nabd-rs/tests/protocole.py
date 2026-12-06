#!/usr/bin/env python3
"""Integration test of nabd-rs over its TCP protocol, without hardware.

Usage: start `nabd-rs run --pidfile /tmp/nabd.pid` (port 10543 free), then
run this script. It plays the packets of the services (those of pynab) and checks the
answers; it prints each check and exits 1 on the first failure.
"""

import json
import socket
import sys
import time

ADDRESS = ("127.0.0.1", 10543)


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
        while b"\n" not in self.buffer:
            chunk = self.socket.recv(65536)
            if not chunk:
                raise EOFError("connection closed")
            self.buffer += chunk
        line, self.buffer = self.buffer.split(b"\n", 1)
        return json.loads(line)

    def response(self, packet=None):
        """Sends a packet (if any), returns the next response; events kept."""
        if packet is not None:
            self.send(packet)
        while True:
            received = self.read()
            if received.get("type") == "response":
                return received
            self.events.append(received)

    def wait_event(self, check, timeout=10):
        deadline = time.time() + timeout
        self.socket.settimeout(timeout)
        while time.time() < deadline:
            for event in self.events:
                if check(event):
                    self.events.remove(event)
                    return event
            self.events.append(self.read())
        raise TimeoutError("event not received")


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

gestalt = first.response({"type": "gestalt", "request_id": "g"})
check(
    "gestalt",
    gestalt.get("request_id") == "g"
    and gestalt.get("state") == "idle"
    and gestalt.get("connections") == 1
    and gestalt["hardware"]["left_ear_status"] == "broken"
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
first.wait_event(lambda e: e == {"type": "state", "state": "asleep"})
check("asleep broadcast", True)
check(
    "test while asleep",
    first.response({"type": "test", "test": "nothing"}).get("status")
    == "failure",
)
check("wakeup", first.response({"type": "wakeup"}).get("status") == "ok")
first.wait_event(lambda e: e == {"type": "state", "state": "idle"})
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
first.wait_event(lambda e: e == {"type": "state", "state": "interactive"})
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
first.wait_event(lambda e: e == {"type": "state", "state": "idle"})
check("idle after the interactive service left", True)

write = first.response(
    {
        "type": "rfid_write",
        "uid": "04:76:5a:12:34:56:78",
        "picture": 1,
        "app": "nabradio",
        "tech": "iso14443a_t2t",
    }
)
check("rfid_write without reader", write.get("class") == "NFCException", write)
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
