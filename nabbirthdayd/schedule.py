"""
Scheduling helpers of the birthdays card (no database): the performances
themselves are planned by nabz.

Times are "HH:MM" strings in the rabbit's time zone. February 29 birthdays
are celebrated on February 28 in non-leap years.
"""

from __future__ import annotations

import calendar
import datetime
import re

from dateutil import tz

MAX_TIMES = 8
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
