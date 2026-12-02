Bugs fixed: the loop bound dropped the last window, the mean used integer division, and the median did not sort.

```glass path=src/stats.gls
/// The mean of each run of `window` consecutive values, in order.
pub fn moving_average(values: List[Int], window: Int) -> List[Float]
    requires window > 0
{
    var out: List[Float] = []
    var i = 0
    while i + window <= values.len() {
        let total = values.slice(start: i, end: i + window).sum()
        out.push(total.to_float() / window.to_float())
        i += 1
    }
    out
}

/// The middle value once the values are sorted, or the mean of the two middle values
/// when there is an even number of them. `None` for an empty list.
pub fn median(values: List[Int]) -> Option[Float] {
    if values.is_empty() {
        return None
    }
    let sorted = values.sorted()
    let n = sorted.len()
    if n % 2 == 1 {
        Some(sorted[n / 2].to_float())
    } else {
        Some((sorted[n / 2 - 1] + sorted[n / 2]).to_float() / 2.0)
    }
}

/// The change from `before` to `after` as a percentage of `before`. `None` when `before` is 0.
pub fn percent_change(before: Int, after: Int) -> Option[Float] {
    if before == 0 {
        return None
    }
    Some((after - before).to_float() / before.to_float() * 100.0)
}
```
