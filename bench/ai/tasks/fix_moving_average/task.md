# Fix the statistics module

`src/stats.gls` (shown below) is a small statistics module used by a dashboard. It type-checks, but users report wrong numbers. Find and fix the bugs so that every function does what is described here. Keep the signatures as they are.

## Intended behavior

- `moving_average(values, window)` returns the mean of every run of `window` consecutive values, in order: the first run is `values[0]` to `values[window - 1]`, then each run starts one later, up to the run that ends with the last value. A list with `n` values gives `n - window + 1` means, or none when `n < window`. Each mean is exact (not rounded to a whole number). `window` is always at least 1.
- `median(values)` returns the middle value of the values once they are sorted in ascending order; when there is an even number of values, it returns the mean of the two middle values. It returns `None` for an empty list.
- `percent_change(before, after)` returns `(after - before) / before * 100`, computed with Floats, or `None` when `before` is 0.

## Reported problems

- `moving_average([1, 2, 3, 4], window: 2)` returns `[1.0, 2.0]`, but it should be `[1.5, 2.5, 3.5]`.
- `median([5, 1, 3])` returns `Some(1.0)`, but it should be `Some(3.0)`.

There may be more bugs than these reports show. The hidden tests call `moving_average`, `median` and `percent_change` from the module `stats`. No capabilities are needed.

Reply with the fixed `src/stats.gls`, in full.
