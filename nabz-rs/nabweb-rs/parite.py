"""
Parity of nabweb-rs with Django: the same pages, on the same database,
rendered by both, must hold the same HTML once normalized (whitespace,
CSRF tokens, ?v= of the static files, entities, quotes of attributes); the
same requests must answer the same JSON and leave the same rows.

Run by test-web.sh, in the container of Django (psycopg2 is there):

    python parite.py DJANGO_URL RUST_URL PASSWORD MESSAGES_URL

MESSAGES_URL: address of the fake message server this script starts (port
8002), as both interfaces reach it.

What only nabweb-rs shows (the logout button, the card of nabblockly on
the Services page, the tone of a message in the Messages card) sits
between the comments <!-- nabweb-rs --> and <!-- /nabweb-rs -->, and is
left out. Wanted differences are normalized (see NORMALIZED).
"""

import difflib
import http.cookiejar
import http.server
import json
import re
import socketserver
import sys
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
from html.parser import HTMLParser

import psycopg2

ONLY_RUST_BEGIN = "nabweb-rs"
ONLY_RUST_END = "/nabweb-rs"
STATIC_VERSION = re.compile(r"\?v=\d+")
SPACES = re.compile(r"\s+")
MAX_DIFF_LINES = 60
MESSAGES_PORT = 8002
# Wanted differences: the Mastodon card reloads itself from its own URL
# (Django: the URL of the request, sometimes one without GET).
# The computer of the System page, out of a Raspberry Pi: Django adds the
# C library (platform.platform()).
# The card of the language also changes the password with nabweb-rs (the
# fields sit between the markers of nabweb-rs, its title says so).
# The upgrade badge of every page reads "newer" (Django: commits_count),
# and has its own translated message when /upgrade/status gives none.
# The Messages card also sends the tone of a message (its radio buttons sit
# between the markers of nabweb-rs; the script line is removed here).
NORMALIZED = [
    (
        re.compile(
            r"\s*tone: form\.find\('input\[name=\"tone\"\]:checked'\)\.val\(\),"
        ),
        "",
    ),
    (
        re.compile(
            r"if \(data\.commits_count > 0\)\s*\{\s*"
            r"upgradeBadge\.text\(data\.commits_count\);"
        ),
        "if (data.newer) { upgradeBadge.text('1');",
    ),
    (re.compile(r"data\.message \|\| '[^']*'\)"), "data.message)"),
    (re.compile(r"Langue et mot de passe"), "Langue"),
    (re.compile(r"Language and password"), "Language"),
    (
        re.compile(r'\$\.get\("/nabmastodond/(connect|wedding)"'),
        '$.get("/nabmastodond/settings"',
    ),
    (re.compile(r"(Linux-[^<\s]+?)-with-glibc[0-9.]+"), r"\1"),
]
NABD_PORT = 10543


class Tokens(HTMLParser):
    """The HTML as a list of lines: tags, attributes and texts."""

    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.lines = []
        self.skipping = False

    def add(self, line):
        if not self.skipping:
            self.lines.append(line)

    def handle_starttag(self, tag, attrs):
        self.add(f"<{tag} {normalized_attributes(tag, attrs)}>")

    def handle_startendtag(self, tag, attrs):
        self.handle_starttag(tag, attrs)

    def handle_endtag(self, tag):
        self.add(f"</{tag}>")

    def handle_data(self, data):
        text = SPACES.sub(" ", data).strip()
        if text:
            self.add(text)

    def handle_comment(self, data):
        comment = data.strip()
        if comment == ONLY_RUST_BEGIN:
            self.skipping = True
        elif comment == ONLY_RUST_END:
            self.skipping = False
        else:
            self.add(f"<!-- {SPACES.sub(' ', comment)} -->")


def normalized_attributes(tag, attrs):
    names = dict(attrs)
    result = []
    for name, value in attrs:
        value = SPACES.sub(" ", value or "").strip()
        value = STATIC_VERSION.sub("?v=N", value)
        is_token = (
            tag == "input" and names.get("name") == "csrfmiddlewaretoken"
        ) or (tag == "meta" and names.get("name") == "csrf-token")
        if is_token and name in ("value", "content"):
            value = "CSRF"
        result.append(f'{name}="{value}"')
    return " ".join(result)


def tokens(html):
    # The token of the page, also written in its scripts.
    token = csrf_token(html)
    if token:
        html = html.replace(token, "CSRF")
    for pattern, replacement in NORMALIZED:
        html = pattern.sub(replacement, html)
    parser = Tokens()
    parser.feed(html)
    parser.close()
    return parser.lines


def csrf_token(html):
    match = re.search(r'name="csrfmiddlewaretoken" value="([^"]+)"', html)
    if match is None:
        match = re.search(r'name="csrf-token" content="([^"]+)"', html)
    return match.group(1) if match else ""


class Site:
    """A server, with its cookies; `send` returns the body."""

    def __init__(self, name, url):
        self.name = name
        self.url = url.rstrip("/")
        self.host = urllib.parse.urlsplit(self.url).netloc
        self.opener = urllib.request.build_opener(
            urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar())
        )
        self.token = ""

    def send(self, method, path, form=None, body=None):
        """A request; `form`: urlencoded fields, `body`: JSON."""
        headers = {"Accept": "text/html"}
        data = None
        if method != "GET":
            if not self.token:
                self.send("GET", "/")
            headers["Origin"] = f"http://{self.host}"
            headers["X-CSRFToken"] = self.token
        if form is not None:
            headers["Content-Type"] = "application/x-www-form-urlencoded"
            data = urllib.parse.urlencode(form).encode()
        elif body is not None:
            headers["Content-Type"] = "application/json"
            data = json.dumps(body).encode()
        request = urllib.request.Request(
            self.url + path, data=data, headers=headers, method=method
        )
        try:
            with self.opener.open(request, timeout=30) as response:
                text = response.read().decode()
        except urllib.error.HTTPError as error:
            # Compared too: both must refuse the same way.
            return f"HTTP {error.code}"
        self.token = csrf_token(text) or self.token
        return text

    def get(self, path):
        return self.send("GET", path)

    def wait(self):
        for _ in range(60):
            try:
                self.get("/login" if self.name == "nabweb-rs" else "/")
                return
            except (urllib.error.URLError, ConnectionError):
                time.sleep(1)
        raise SystemExit(f"{self.name}: no answer at {self.url}")


class Database:
    """The database shared by both servers (PG* variables)."""

    TABLES = (
        "nabd_config nabclockd_config nab8balld_config nabsurprised_config "
        "nabtaichid_config nabweatherd_config nabairqualityd_config "
        "nabiftttd_config nabradio_config nabwebhook_config "
        "nabbirthdayd_config nabbirthdayd_birthday nabmessagesd_config "
        "nabmessagesd_received nabtelegramd_config nabtelegramd_account "
        "nabmastodond_config"
    ).split()

    def __init__(self):
        self.connection = psycopg2.connect("")
        self.connection.autocommit = True

    def run(self, query, parameters=()):
        with self.connection.cursor() as cursor:
            cursor.execute(query, parameters)

    def rows(self, query):
        with self.connection.cursor() as cursor:
            cursor.execute(query)
            return cursor.fetchall()

    def reset(self, locale):
        """Empty settings, in this language; ids from 1 again."""
        self.run(f"TRUNCATE {', '.join(self.TABLES)} RESTART IDENTITY")
        self.run(
            "INSERT INTO nabd_config (id, locale) VALUES (1, %s)", [locale]
        )


class MessagesServer(http.server.BaseHTTPRequestHandler):
    """Fake message server: two rabbits."""

    def do_GET(self):  # noqa: N802 (name of http.server)
        body = json.dumps(
            {"lapins": [{"id": 7, "nom": "Nabz"}, {"id": 8, "nom": "Pom"}]}
        ).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):
        pass


def start_messages_server():
    server = http.server.ThreadingHTTPServer(
        ("", MESSAGES_PORT), MessagesServer
    )
    threading.Thread(target=server.serve_forever, daemon=True).start()


class FakeNabd(socketserver.StreamRequestHandler):
    """Fake nabd (PROTOCOL.md): an idle rabbit with an NFC reader, a tag
    put on its nose as soon as it is read."""

    GESTALT = {
        "state": "idle",
        "connections": 2,
        "uptime": 3725,
        "hardware": {
            "model": "TagTagTag 2022",
            "sound_card": "tagtagtagsound",
            "sound_input": True,
            "rfid": True,
            "left_ear_status": "ok (position=3)",
            "right_ear_status": "broken",
        },
    }
    TAG = {
        "type": "rfid_event",
        "event": "detected",
        "uid": "d0:02:1a:2b:3c:4d:5e:6f",
        "tech": "st25tb",
        "support": "formatted",
        "picture": 8,
        "app": "nabclockd",
        "data": "\u0001",
    }

    def send(self, packet):
        self.wfile.write((json.dumps(packet) + "\r\n").encode())

    def handle(self):
        self.send({"type": "state", "state": "idle"})
        for line in self.rfile:
            packet = json.loads(line)
            answer = {"type": "response", "status": "ok"}
            answer["request_id"] = packet.get("request_id")
            if packet.get("type") == "gestalt":
                answer.update(self.GESTALT)
            if packet.get("type") == "rfid_write":
                answer.update(status="error", message="MalformedPacket")
            if packet.get("type") == "command":
                self.send(self.TAG)
            else:
                self.send(answer)


def start_fake_nabd():
    socketserver.ThreadingTCPServer.allow_reuse_address = True
    server = socketserver.ThreadingTCPServer(
        ("127.0.0.1", NABD_PORT), FakeNabd
    )
    threading.Thread(target=server.serve_forever, daemon=True).start()


def compare(label, django_html, rust_html):
    """Prints the differences; True if none."""
    django_lines, rust_lines = tokens(django_html), tokens(rust_html)
    if django_lines == rust_lines:
        print(f"ok   {label} ({len(rust_lines)} tokens)")
        return True
    print(f"DIFF {label}")
    diff = difflib.unified_diff(
        django_lines, rust_lines, "django", "nabweb-rs", lineterm="", n=2
    )
    for line in list(diff)[:MAX_DIFF_LINES]:
        print("     " + line)
    return False


def parsed(answer):
    """A JSON answer, or the HTTP error; without the date of the git
    information (both servers made it at their time)."""
    if answer.startswith("HTTP"):
        return answer
    value = json.loads(answer)
    if isinstance(value, dict):
        value.pop("info_date", None)
    return value


def same(label, django_value, rust_value):
    if django_value == rust_value:
        print(f"ok   {label}")
        return True
    print(f"DIFF {label}\n     django:    {django_value!r}")
    print(f"     nabweb-rs: {rust_value!r}")
    return False


# ---------- Data of the cases ----------
CLOCK_FORM = {
    "chime_hour": "false",
    "settings_per_day": "true",
    "wakeup_time": "06:30",
    "sleep_time": "21:45",
    "wakeup_time_monday": "05:05",
    "sleep_time_saturday": "23:59",
    "timezone": "Europe/Paris",
    "play_wakeup_sleep_sounds": "false",
}
LYON = {
    "insee": "69123",
    "name": "Lyon",
    "lat": 45.75,
    "lon": 4.85,
    "country": "FR",
    "admin": "Rhône-Alpes",
    "admin2": "69",
    "postCode": "69001",
}


def filled(database, messages_url):
    """Settings of every card, not the defaults."""
    run = database.run
    run(
        "INSERT INTO nabairqualityd_config (id, localisation, "
        "index_airquality, visual_airquality) "
        "VALUES (1, '\"Lyon Centre\"', 'pm25', 'alert')"
    )
    run(
        "INSERT INTO nabiftttd_config (id, ifttt_key, json_data_base) "
        "VALUES (1, 'k<e>y', '{\"d0:01\": \"my_keys\"}')"
    )
    run(
        "INSERT INTO nabradio_config (id, streaming_url, json_data_base) "
        "VALUES (1, '', '{\"d0:02\": \"http://radio.example/fip.mp3\"}')"
    )
    run(
        "INSERT INTO nabbirthdayd_config (id, times, next_performance, "
        "next_names) VALUES (1, '08:00, 19:30', "
        "'2026-02-28 18:30:00+00', '[\"Léa\", \"Tom\"]')"
    )
    today = "(now() AT TIME ZONE 'Europe/Paris')"
    for name, month, day, year, wish in (
        (
            "Léa",
            f"extract(month from {today})",
            f"extract(day from {today})",
            "2001",
            "",
        ),
        ("tom", "2", "29", "NULL", "Bravo {prénom} !"),
        ("Zoé", "12", "31", "1990", ""),
    ):
        run(
            "INSERT INTO nabbirthdayd_birthday (name, month, day, year, wish, "
            "voice_request_text, voice_error) "
            f"VALUES (%s, {month}, {day}, {year}, %s, '', 'busy')",
            [name, wish],
        )
    run(
        "INSERT INTO nabmessagesd_config (id, server_url, token, rabbit_name, "
        "rabbit_id, poll_minutes, last_poll, last_error) VALUES (1, %s, "
        "'t0k', 'Nabz', 7, 10, '2026-03-05 09:07+00', 'HTTP 500: oops')",
        [messages_url],
    )
    run(
        "INSERT INTO nabmessagesd_received (message_id, text, sender, "
        "received_at) VALUES (1, 'Bonjour <b>', 'Pom', '2026-03-05 09:07+00'),"
        " (2, 'Salut', '', '2026-03-06 21:00+00')"
    )
    run(
        "INSERT INTO nabtelegramd_config (id, token, bot_username, "
        "pairing_code, pairing_expires) VALUES (1, '1:x', 'LapinBot', "
        "'ABCD-EFGH', now() + interval '10 minutes')"
    )
    run(
        "INSERT INTO nabtelegramd_account (chat_id, name, paired_at) "
        "VALUES (42, 'Élise', '2026-03-05 10:00+00')"
    )


def mastodon_state(database, state):
    """The Mastodon card: connected, and married, proposed…"""
    database.run(
        "INSERT INTO nabmastodond_config (id, instance, client_id, "
        "client_secret, redirect_uri, access_token, username, display_name, "
        "avatar, spouse_handle, spouse_pairing_state) VALUES (1, "
        "'mastodon.social', 'c', 's', 'http://x/nabmastodond/oauthcb', 't', "
        "'lapin', '', 'https://a/b.png', 'pom@ailleurs.social', %s)",
        [state],
    )


CARDS = [
    "/nab8balld/settings",
    "/nab8balld/rfid-data?data=%02",
    "/nabsurprised/settings",
    "/nabsurprised/rfid-data?data=%03%01",
    "/nabsurprised/rfid-data",
    "/nabtaichid/settings",
    "/nabtaichid/rfid-data",
    "/nabweatherd/settings",
    "/nabweatherd/rfid-data?data=%02",
    "/nabairqualityd/settings",
    "/nabairqualityd/rfid-data",
    "/nabiftttd/settings",
    "/nabiftttd/rfid-data?uid=d0:01",
    "/nabiftttd/rfid-data",
    "/nabradio/rfid-data?uid=d0:02",
    "/nabwebhook/rfid-data?uid=d0:03",
    "/nabbookd/settings",
    "/nabbookd/rfid-data?data=nabaztag/9782070548064",
    "/nabbirthdayd/settings",
    "/nabmessagesd/settings",
    "/nabtelegramd/settings",
    "/nabmastodond/settings",
]

# (label, preparation, method, path, form, JSON body, rows compared)
CHANGES = [
    (
        "8 ball off",
        None,
        "POST",
        "/nab8balld/settings",
        {"enabled": "false"},
        None,
        "SELECT * FROM nab8balld_config",
    ),
    (
        "surprises",
        None,
        "POST",
        "/nabsurprised/settings",
        {"surprise_frequency": "125"},
        None,
        "SELECT surprise_frequency FROM nabsurprised_config",
    ),
    (
        "surprise now",
        None,
        "PUT",
        "/nabsurprised/settings",
        None,
        None,
        "SELECT next_surprise IS NOT NULL FROM nabsurprised_config",
    ),
    (
        "tai chi",
        None,
        "POST",
        "/nabtaichid/settings",
        {"taichi_frequency": "250"},
        None,
        "SELECT taichi_frequency FROM nabtaichid_config",
    ),
    (
        "tai chi now",
        None,
        "PUT",
        "/nabtaichid/settings",
        None,
        None,
        "SELECT next_taichi IS NOT NULL FROM nabtaichid_config",
    ),
    (
        "weather",
        None,
        "POST",
        "/nabweatherd/settings",
        {
            "unit": "2",
            "weather_frequency": "3",
            "weather_animation_type": "rain_only",
        },
        None,
        "SELECT location, location_user_friendly, unit, weather_frequency, "
        "weather_animation_type FROM nabweatherd_config",
    ),
    (
        "weather now",
        None,
        "PUT",
        "/nabweatherd/settings",
        {"type": "tomorrow"},
        None,
        "SELECT next_performance_type, next_performance_date IS NOT NULL "
        "FROM nabweatherd_config",
    ),
    (
        "air quality",
        None,
        "POST",
        "/nabairqualityd/settings",
        {"index_airquality": "pm25", "visual_airquality": "nothing"},
        None,
        "SELECT index_airquality, visual_airquality FROM nabairqualityd_config",
    ),
    (
        "air quality now",
        None,
        "PUT",
        "/nabairqualityd/settings",
        None,
        None,
        "SELECT next_performance_type FROM nabairqualityd_config",
    ),
    (
        "IFTTT key",
        None,
        "POST",
        "/nabiftttd/settings",
        {"ifttt_key": "abc"},
        None,
        "SELECT ifttt_key FROM nabiftttd_config",
    ),
    (
        "IFTTT tag",
        None,
        "POST",
        "/nabiftttd/rfid-data",
        {"ifttt_uid": "d0:04", "event_name": "my keys"},
        None,
        "SELECT json_data_base::jsonb FROM nabiftttd_config",
    ),
    (
        "radio tag",
        None,
        "POST",
        "/nabradio/rfid-data",
        {"radio_uid": "d0:05"},
        None,
        "SELECT json_data_base::jsonb FROM nabradio_config",
    ),
    (
        "webhook tag",
        None,
        "POST",
        "/nabwebhook/rfid-data",
        {"webhook_uid": "d0:06", "webhook_url": "http://127.0.0.1/x"},
        None,
        "SELECT json_data_base::jsonb FROM nabwebhook_config",
    ),
    (
        "8 ball tag",
        None,
        "POST",
        "/nab8balld/rfid-data",
        {"lang": "es_ES"},
        None,
        None,
    ),
    (
        "surprise tag",
        None,
        "POST",
        "/nabsurprised/rfid-data",
        {"lang": "ja_JP", "type": "birthday"},
        None,
        None,
    ),
    ("tai chi tag", None, "POST", "/nabtaichid/rfid-data", {}, None, None),
    (
        "weather tag",
        None,
        "POST",
        "/nabweatherd/rfid-data",
        {"type": "tomorrow"},
        None,
        None,
    ),
    (
        "air quality tag",
        None,
        "POST",
        "/nabairqualityd/rfid-data",
        {},
        None,
        None,
    ),
    (
        "book tag",
        None,
        "POST",
        "/nabbookd/rfid-data",
        {"book": "9782092512593", "voice": "default"},
        None,
        None,
    ),
    (
        "book tag, bad ISBN",
        None,
        "POST",
        "/nabbookd/rfid-data",
        {"book": "978-2092512593"},
        None,
        None,
    ),
    (
        "birthday added",
        None,
        "POST",
        "/nabbirthdayd/settings",
        {
            "action": "save",
            "name": " Léa ",
            "date": "2001-02-03",
            "unknown_year": "",
            "wish_kind": "custom",
            "wish": "Bravo {prénom}",
        },
        None,
        "SELECT name, month, day, year, wish FROM nabbirthdayd_birthday",
    ),
    (
        "birthday in the future",
        None,
        "POST",
        "/nabbirthdayd/settings",
        {"action": "save", "name": "Bob", "date": "2999-01-01"},
        None,
        "SELECT count(*) FROM nabbirthdayd_birthday",
    ),
    (
        "birthday name too long",
        None,
        "POST",
        "/nabbirthdayd/settings",
        {"action": "save", "name": "x" * 61, "date": "2001-01-01"},
        None,
        None,
    ),
    (
        "singing times",
        None,
        "POST",
        "/nabbirthdayd/settings",
        {"action": "times", "times": "19h30; 8:00"},
        None,
        "SELECT times FROM nabbirthdayd_config",
    ),
    (
        "bad singing times",
        None,
        "POST",
        "/nabbirthdayd/settings",
        {"action": "times", "times": "midi"},
        None,
        "SELECT times FROM nabbirthdayd_config",
    ),
    (
        "birthday unknown action",
        None,
        "POST",
        "/nabbirthdayd/settings",
        {"action": "dance"},
        None,
        None,
    ),
    (
        "sing now",
        None,
        "PUT",
        "/nabbirthdayd/settings",
        None,
        None,
        "SELECT next_names FROM nabbirthdayd_config",
    ),
    (
        "messages interval",
        "filled",
        "POST",
        "/nabmessagesd/settings",
        {"action": "interval", "poll_minutes": "30"},
        None,
        "SELECT poll_minutes, next_poll FROM nabmessagesd_config",
    ),
    (
        "messages bad interval",
        "filled",
        "POST",
        "/nabmessagesd/settings",
        {"action": "interval", "poll_minutes": "0"},
        None,
        None,
    ),
    (
        "messages bad server",
        None,
        "POST",
        "/nabmessagesd/settings",
        {
            "action": "enrol",
            "server_url": "http://messages.example.org",
            "code": "NABZ",
            "rabbit_name": "Nabz",
        },
        None,
        None,
    ),
    (
        "messages forgotten",
        "filled",
        "POST",
        "/nabmessagesd/settings",
        {"action": "forget"},
        None,
        "SELECT token FROM nabmessagesd_config",
    ),
    (
        "messages now",
        None,
        "PUT",
        "/nabmessagesd/settings",
        None,
        None,
        "SELECT next_poll IS NOT NULL FROM nabmessagesd_config",
    ),
    (
        "Telegram bad token",
        None,
        "POST",
        "/nabtelegramd/settings",
        {"action": "token", "token": "nope"},
        None,
        None,
    ),
    (
        "Telegram forgotten",
        "filled",
        "POST",
        "/nabtelegramd/settings",
        {"action": "forget"},
        None,
        "SELECT token, bot_username, (SELECT count(*) FROM "
        "nabtelegramd_account) FROM nabtelegramd_config",
    ),
    (
        "Mastodon disconnected",
        "married",
        "DELETE",
        "/nabmastodond/connect",
        None,
        None,
        "SELECT access_token, spouse_handle FROM nabmastodond_config",
    ),
    (
        "Mastodon wedding, other spouse",
        "married",
        "DELETE",
        "/nabmastodond/wedding",
        None,
        {"spouse": "bob@x.social"},
        "SELECT spouse_handle FROM nabmastodond_config",
    ),
]


def prepare(database, preparation, messages_url):
    if preparation == "filled":
        filled(database, messages_url)
    elif preparation is not None:
        mastodon_state(database, preparation)


# Pages of nabweb: NFC, System, Help. The Upgrade page differs on purpose
# (nabz-upgrade and its releases, no git repository): tested in Rust.
NABWEB_PAGES = [
    "/rfid/",
    "/system-info/",
    "/help/",
    "/help/weather",
    "/help/airquality",
]

# Their JSON views: method, path, form.
NABWEB_VIEWS = [
    ("POST", "/rfid/read", {}),
    (
        "POST",
        "/rfid/write",
        {
            "tech": "st25tb",
            "uid": "d0:02",
            "picture": "8",
            "app": "nabclockd",
            "data": "\u0001",
        },
    ),
    ("POST", "/rfid/write", {"tech": "st25tb"}),
    (
        "POST",
        "/rfid/write",
        {"tech": "a", "uid": "b", "picture": "x", "app": "1"},
    ),
    ("POST", "/system-info/test/leds", {}),
    ("POST", "/system-info/test/sound", {}),
    ("POST", "/system-info/shutdown/reboot", {}),
    ("POST", "/system-info/shutdown/halt", {}),
]


def main(django_url, rust_url, password, messages_url):
    start_messages_server()
    start_fake_nabd()
    django = Site("django", django_url)
    rust = Site("nabweb-rs", rust_url)
    django.wait()
    rust.wait()
    rust.send("POST", "/login", {"password": password})
    database = Database()
    results = []

    def same_page(label, path):
        results.append(compare(label, django.get(path), rust.get(path)))

    for locale in ("fr_FR", "en_US"):
        database.reset(locale)
        same_page(f"{locale} /", "/")
        same_page(f"{locale} /services/", "/services/")
        same_page(f"{locale} /nabclockd/settings", "/nabclockd/settings")
        database.run("UPDATE nabclockd_config SET settings_per_day = true")
        same_page(
            f"{locale} /nabclockd/settings (per day)", "/nabclockd/settings"
        )
        for data in ("", "%01", "%00"):
            path = f"/nabclockd/rfid-data?data={data}"
            same_page(f"{locale} {path}", path)
        for state in ("defaults", "filled"):
            database.reset(locale)
            if state == "filled":
                filled(database, messages_url)
            for path in CARDS:
                same_page(f"{locale} {path} ({state})", path)
        for state in (None, "proposed", "waiting_approval", "married"):
            database.reset(locale)
            mastodon_state(database, state)
            same_page(
                f"{locale} /nabmastodond/settings ({state})",
                "/nabmastodond/settings",
            )
        database.reset(locale)
        database.run(
            "INSERT INTO nabmastodond_config (id, instance, access_token) "
            "VALUES (1, 'm.social', 't')"
        )
        same_page(
            f"{locale} /nabmastodond/settings (fetching)",
            "/nabmastodond/settings",
        )

    # Changes: same answer, same rows.
    for label, preparation, method, path, form, body, query in CHANGES:
        for locale in ("fr_FR", "en_US"):
            answers, rows = [], []
            for site in (django, rust):
                database.reset(locale)
                prepare(database, preparation, messages_url)
                site.get("/")
                answers.append(site.send(method, path, form, body))
                rows.append(database.rows(query) if query else None)
            name = f"{locale} {method} {path} ({label})"
            if answers[0].lstrip().startswith(("{", "[", "HTTP")):
                results.append(
                    same(name, parsed(answers[0]), parsed(answers[1]))
                )
            else:
                results.append(compare(name, *answers))
            if query:
                results.append(same(f"{name}: rows", *rows))

    # The weather place: Django exchanged the Python repr of the place,
    # nabweb-rs its JSON.
    answers, rows = [], []
    for site, location in (
        (django, str(LYON)),
        (rust, json.dumps(LYON)),
    ):
        database.reset("fr_FR")
        site.get("/nabweatherd/settings")
        answers.append(
            site.send("POST", "/nabweatherd/settings", {"location": location})
        )
        rows.append(
            database.rows(
                "SELECT location, location_user_friendly "
                "FROM nabweatherd_config"
            )
        )
    results.append(compare("POST /nabweatherd/settings (place)", *answers))
    results.append(same("POST /nabweatherd/settings (place): rows", *rows))

    # Phase 3: NFC, System, Help.
    for locale in ("fr_FR", "en_US"):
        database.reset(locale)
        for path in NABWEB_PAGES:
            same_page(f"{locale} {path}", path)
    for method, path, form in NABWEB_VIEWS:
        answers = [
            parsed(site.send(method, path, form)) for site in (django, rust)
        ]
        results.append(same(f"{method} {path} {form or ''}", *answers))

    # Phase 1: clock and language.
    database.reset("fr_FR")
    rows, pages = [], []
    for site in (django, rust):
        database.reset("fr_FR")
        site.get("/nabclockd/settings")
        pages.append(site.send("POST", "/nabclockd/settings", CLOCK_FORM))
        rows.append(database.rows("SELECT * FROM nabclockd_config"))
    results.append(compare("POST /nabclockd/settings", *pages))
    results.append(same("nabclockd_config after POST", *rows))
    answers = [
        json.loads(
            site.send("POST", "/nabclockd/rfid-data", {"type": "wakeup"})
        )
        for site in (django, rust)
    ]
    results.append(same("POST /nabclockd/rfid-data", *answers))
    pages = []
    for site in (django, rust):
        database.reset("fr_FR")
        pages.append(site.send("POST", "/", {"locale": "en_GB"}))
    results.append(compare("POST / (locale)", *pages))

    failed = results.count(False)
    print(f"{len(results) - failed}/{len(results)} identical")
    return 1 if failed else 0


if __name__ == "__main__":
    if len(sys.argv) != 5:
        raise SystemExit(__doc__)
    sys.exit(main(*sys.argv[1:]))
