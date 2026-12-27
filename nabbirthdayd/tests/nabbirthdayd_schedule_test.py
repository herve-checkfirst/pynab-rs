import datetime
import unittest

from dateutil import tz

from nabbirthdayd import schedule
from nabbirthdayd.schedule import parse_times

PARIS = tz.gettz("Europe/Paris")
UTC = datetime.timezone.utc


def local(y, m, d, hh=0, mm=0):
    return datetime.datetime(y, m, d, hh, mm, tzinfo=PARIS)


class TestDates(unittest.TestCase):
    def test_february_29(self):
        self.assertEqual(
            schedule.celebration_date(2, 29, 2027), datetime.date(2027, 2, 28)
        )
        self.assertEqual(
            schedule.celebration_date(2, 29, 2028), datetime.date(2028, 2, 29)
        )

    def test_days_until_and_age(self):
        today = datetime.date(2026, 11, 28)
        self.assertEqual(schedule.days_until(11, 28, today), 0)
        self.assertEqual(schedule.days_until(11, 29, today), 1)
        self.assertEqual(schedule.days_until(11, 27, today), 364)
        self.assertEqual(schedule.age_at_next(11, 28, 1980, today), 46)
        self.assertEqual(schedule.age_at_next(11, 27, 2000, today), 27)
        self.assertIsNone(schedule.age_at_next(1, 1, None, today))

    def test_february_29_shown_on_28_in_common_years(self):
        today = datetime.date(2027, 2, 28)
        self.assertEqual(schedule.days_until(2, 29, today), 0)
        self.assertEqual(schedule.age_at_next(2, 29, 2000, today), 27)


class TestNextPerformance(unittest.TestCase):
    def test_same_day(self):
        when, names = schedule.next_performance(
            [(11, 28, "Léa")],
            ["09:00", "13:00", "19:00"],
            local(2026, 11, 28, 10, 0),
            PARIS,
        )
        self.assertEqual(when, local(2026, 11, 28, 13, 0))
        self.assertEqual(names, ["Léa"])

    def test_after_last_time_goes_to_next_year(self):
        when, _ = schedule.next_performance(
            [(11, 28, "Léa")], ["09:00"], local(2026, 11, 28, 20, 0), PARIS
        )
        self.assertEqual(when, local(2027, 11, 28, 9, 0))

    def test_strictly_after_now(self):
        when, _ = schedule.next_performance(
            [(11, 28, "Léa")],
            ["09:00", "13:00"],
            local(2026, 11, 28, 9, 0),
            PARIS,
        )
        self.assertEqual(when, local(2026, 11, 28, 13, 0))

    def test_same_day_names_grouped(self):
        _, names = schedule.next_performance(
            [(3, 14, "Tom"), (3, 14, "Ana"), (5, 1, "Zoé")],
            ["09:00"],
            local(2026, 1, 1),
            PARIS,
        )
        self.assertEqual(names, ["Ana", "Tom"])

    def test_no_birthday(self):
        self.assertIsNone(
            schedule.next_performance([], ["09:00"], local(2026, 1, 1), PARIS)
        )


class TestTimeZone(unittest.TestCase):
    def test_paris_time_is_not_utc(self):
        # 09:00 in Paris is 08:00 UTC in winter, 07:00 UTC in summer.
        now = datetime.datetime(2026, 1, 1, tzinfo=UTC)
        when, _ = schedule.next_performance(
            [(1, 2, "A")], ["09:00"], now, PARIS
        )
        self.assertEqual(when.astimezone(UTC).hour, 8)
        when, _ = schedule.next_performance(
            [(7, 2, "A")], ["09:00"], now, PARIS
        )
        self.assertEqual(when.astimezone(UTC).hour, 7)

    def test_time_skipped_by_spring_change_moves_forward(self):
        # 2027-03-28: clocks jump from 02:00 to 03:00 in Paris.
        when, _ = schedule.next_performance(
            [(3, 28, "A")],
            ["02:30"],
            datetime.datetime(2027, 3, 28, tzinfo=UTC),
            PARIS,
        )
        self.assertEqual(when.astimezone(PARIS).strftime("%H:%M"), "03:30")
        self.assertEqual(when.astimezone(UTC).strftime("%H:%M"), "01:30")


class TestDueOrNext(unittest.TestCase):
    birthdays = ((11, 28, "Léa"),)
    times = ("09:00", "13:00")

    def decide(self, saved_date, now):
        return schedule.due_or_next(
            saved_date,
            ["Léa"],
            list(self.birthdays),
            list(self.times),
            now,
            PARIS,
        )

    def test_due_is_kept(self):
        saved = local(2026, 11, 28, 9, 0)
        late = saved + datetime.timedelta(minutes=59)
        self.assertEqual(self.decide(saved, late)[0], saved)

    def test_too_late_is_skipped(self):
        saved = local(2026, 11, 28, 9, 0)
        late = saved + datetime.timedelta(minutes=61)
        self.assertEqual(
            self.decide(saved, late)[0], local(2026, 11, 28, 13, 0)
        )

    def test_future_is_recomputed(self):
        now = local(2026, 11, 28, 8, 0)
        self.assertEqual(
            self.decide(local(2026, 11, 28, 13, 0), now)[0],
            local(2026, 11, 28, 9, 0),
        )

    def test_nothing_saved(self):
        now = local(2026, 11, 28, 10, 0)
        self.assertEqual(self.decide(None, now)[0], local(2026, 11, 28, 13, 0))


class TestServiceLoop(unittest.TestCase):
    """
    Simulate NabRecurrentService.service_loop with a fake clock: at each
    wake-up, compute_next (due_or_next) decides; a due performance is played,
    then the saved date is reset (update_next(None, None)).
    """

    def run_loop(self, birthdays, times, start, end):
        played = []
        saved, names = None, None
        now = start
        while now < end:
            decision = schedule.due_or_next(
                saved, names, birthdays, times, now, PARIS
            )
            if decision is None:
                break
            saved, names = decision
            if saved <= now:
                played.append(saved.astimezone(PARIS))
                saved, names = None, None
            else:
                now = saved + datetime.timedelta(milliseconds=1)
        return played

    def test_every_time_every_year(self):
        played = self.run_loop(
            [(11, 28, "Léa")],
            ["09:00", "13:00", "19:00"],
            local(2026, 11, 1),
            local(2028, 1, 1),
        )
        self.assertEqual(
            [p.strftime("%Y-%m-%d %H:%M") for p in played],
            [
                "2026-11-28 09:00",
                "2026-11-28 13:00",
                "2026-11-28 19:00",
                "2027-11-28 09:00",
                "2027-11-28 13:00",
                "2027-11-28 19:00",
            ],
        )

    def test_sing_now_then_schedule_continues(self):
        # "Sing now" saves the current time: played at once, then the next.
        now = local(2026, 11, 20, 15, 0)
        decision = schedule.due_or_next(
            now, ["test"], [(11, 28, "Léa")], ["09:00"], now, PARIS
        )
        self.assertEqual(decision[0], now)
        following = schedule.due_or_next(
            None, None, [(11, 28, "Léa")], ["09:00"], now, PARIS
        )
        self.assertEqual(following[0], local(2026, 11, 28, 9, 0))


class TestParseTimes(unittest.TestCase):
    def test_normalize(self):
        self.assertEqual(
            parse_times("19:00, 9:00 ; 13h, 9h30, 09:00, 21H05"),
            ["09:00", "09:30", "13:00", "19:00", "21:05"],
        )

    def test_invalid(self):
        too_many = ",".join([f"1{i}:00" for i in range(9)])
        for bad in ["", "25:00", "9:60", "9:", "midi", too_many]:
            with self.assertRaises(ValueError):
                parse_times(bad)
