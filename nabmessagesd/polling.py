"""Pure helper for nabmessagesd: when to poll the voice server next."""

from __future__ import annotations

import datetime


def poll_due(
    saved_date: datetime.datetime | None,
    enrolled: bool,
    interval: datetime.timedelta,
    after_poll: bool,
    now: datetime.datetime,
) -> datetime.datetime | None:
    """
    Next poll time (NabRecurrentService.compute_next).

    Nothing while not enrolled; a saved time (due, or "poll now" from the
    website) is kept; right after a poll, the next one is one interval later;
    at boot, after enrolment or after a change of interval, poll at once.
    """
    if not enrolled:
        return None
    if saved_date is not None:
        return saved_date
    if after_poll:
        return now + interval
    return now
