"""
Pure scheduling helpers for nabbirthdayd (no database, no I/O).

A birthday is a (month, day, name) tuple. Times are "HH:MM" strings in the
rabbit's time zone. February 29 birthdays are celebrated on February 28 in
non-leap years.
"""

from __future__ import annotations

import calendar
import datetime
import re

from dateutil import tz

Birthday = tuple[int, int, str]

# Look one year and a day ahead: enough to reach every birthday.
SEARCH_DAYS = 367
MAX_TIMES = 8
# A performance missed by at most this delay (reboot, "sing now" from the
# website) is still played.
CATCH_UP = datetime.timedelta(hours=1)
# A leap year, so that any (month, day) of a birthday, February 29
# included, makes a valid date (used to display birthdays).
LEAP_YEAR = 2000
# Accepted input: 9:00, 09:00, 9h, 9h30, 21H05 (not "9:" alone).
_INPUT_RE = re.compile(r"^(\d{1,2})(?::(\d{2})|[hH](\d{2})?)$")


def normalize_time(text: str) -> str:
    """Return HH:MM for 9:00, 09:00, 9h, 9h30... or raise ValueError."""
    match = _INPUT_RE.match(text.strip())
    if match:
        hour = int(match.group(1))
        minute = int(match.group(2) or match.group(3) or 0)
        if hour < 24 and minute < 60:
            return f"{hour:02d}:{minute:02d}"
    raise ValueError(f"invalid time: {text.strip()}")


def parse_times(value: str) -> list[str]:
    """
    Parse times separated by commas or semicolons (9:00, 09:00, 9h, 9h30...).
    Return a sorted list of HH:MM without duplicates, or raise ValueError.
    """
    parts = [t for t in str(value).replace(";", ",").split(",") if t.strip()]
    times = sorted({normalize_time(t) for t in parts})
    if not times:
        raise ValueError("at least one time is required")
    if len(times) > MAX_TIMES:
        raise ValueError(f"at most {MAX_TIMES} times per day")
    return times


def celebration_date(month: int, day: int, year: int) -> datetime.date:
    """Date on which a birthday is celebrated in a given year."""
    if month == 2 and day == 29 and not calendar.isleap(year):
        return datetime.date(year, 2, 28)
    return datetime.date(year, month, day)


def celebrated_on(month: int, day: int, date: datetime.date) -> bool:
    """Whether a birthday is celebrated on this date."""
    return celebration_date(month, day, date.year) == date


def days_until(month: int, day: int, today: datetime.date) -> int:
    """Days before the next celebration (0 = today)."""
    this_year = celebration_date(month, day, today.year)
    if this_year >= today:
        return (this_year - today).days
    return (celebration_date(month, day, today.year + 1) - today).days


def age_at_next(
    month: int, day: int, year: int | None, today: datetime.date
) -> int | None:
    """Age reached at the next celebration, if the birth year is known."""
    if not year:
        return None
    next_date = today + datetime.timedelta(days=days_until(month, day, today))
    return next_date.year - year


def system_tz() -> datetime.tzinfo:
    """
    The rabbit's time zone, as nabclockd reads it (/etc/timezone).
    Django sets the process time zone to UTC, so astimezone() can't be used.
    """
    try:
        with open("/etc/timezone") as f:
            zone = tz.gettz(f.read().strip())
    except OSError:
        zone = None
    return zone or tz.tzlocal()


def local_datetime(
    date: datetime.date, hhmm: str, zone: datetime.tzinfo
) -> datetime.datetime:
    """
    Aware datetime for a date and HH:MM time in the given time zone.
    A time skipped by the spring clock change (02:30 when clocks jump from
    02:00 to 03:00) is moved forward by the gap (03:30).
    """
    hour, minute = (int(x) for x in hhmm.split(":"))
    when = datetime.datetime.combine(
        date, datetime.time(hour, minute), tzinfo=zone
    )
    return tz.resolve_imaginary(when)


def next_performance(
    birthdays: list[Birthday],
    times: list[str],
    now: datetime.datetime,
    zone: datetime.tzinfo,
) -> tuple[datetime.datetime, list[str]] | None:
    """
    First (datetime, names) strictly after now, or None if there is no
    birthday. now must be aware; times are sorted HH:MM strings in zone.
    """
    if not birthdays:
        return None
    today = now.astimezone(zone).date()
    for offset in range(SEARCH_DAYS):
        date = today + datetime.timedelta(days=offset)
        names = sorted(
            name
            for (month, day, name) in birthdays
            if celebrated_on(month, day, date)
        )
        if not names:
            continue
        for hhmm in times:
            when = local_datetime(date, hhmm, zone)
            if when > now:
                return when, names
    return None


def due_or_next(
    saved_date: datetime.datetime | None,
    saved_names: list[str] | None,
    birthdays: list[Birthday],
    times: list[str],
    now: datetime.datetime,
    zone: datetime.tzinfo,
) -> tuple[datetime.datetime, list[str] | None] | None:
    """
    Decision of the daemon at each wake-up (NabRecurrentService.compute_next).

    A saved performance that is due, and late by at most CATCH_UP, is kept so
    that the service loop plays it. Otherwise the next performance is
    computed. The service loop resets the saved date after each performance,
    so a performance is never played twice.
    """
    if (
        saved_date is not None
        and saved_date <= now
        and now - saved_date <= CATCH_UP
    ):
        return saved_date, saved_names
    return next_performance(birthdays, times, now, zone)
