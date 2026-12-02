```python path=stats.py
def moving_average(values: list[int], window: int) -> list[float]:
    """The mean of each run of `window` consecutive values, in order."""
    assert window > 0
    out = []
    for i in range(len(values) - window + 1):
        out.append(sum(values[i:i + window]) / window)
    return out


def median(values: list[int]) -> float | None:
    """The middle value once the values are sorted, or the mean of the two middle values
    when there is an even number of them. None for an empty list."""
    if not values:
        return None
    s = sorted(values)
    n = len(s)
    if n % 2 == 1:
        return float(s[n // 2])
    return (s[n // 2 - 1] + s[n // 2]) / 2.0


def percent_change(before: int, after: int) -> float | None:
    """The change from `before` to `after` as a percentage of `before`. None when `before` is 0."""
    if before == 0:
        return None
    return (after - before) / before * 100.0
```
