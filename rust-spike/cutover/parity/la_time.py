"""Los Angeles wall-clock time without a timezone database. The Windows guest's embeddable
Python ships none, so the US daylight-saving rule is applied directly."""
from datetime import datetime, timedelta, timezone


def _nth_sunday(year, month, n):
    day = datetime(year, month, 1)
    day += timedelta(days=(6 - day.weekday()) % 7)
    return day + timedelta(weeks=n - 1)


def la_now(now=None):
    """Current Los Angeles local time as a naive datetime."""
    utc = (now or datetime.now(timezone.utc)).astimezone(timezone.utc).replace(tzinfo=None)
    # DST runs from the second Sunday of March 10:00 UTC to the first Sunday of November 09:00 UTC.
    start = _nth_sunday(utc.year, 3, 2).replace(hour=10)
    end = _nth_sunday(utc.year, 11, 1).replace(hour=9)
    return utc + timedelta(hours=-7 if start <= utc < end else -8)
