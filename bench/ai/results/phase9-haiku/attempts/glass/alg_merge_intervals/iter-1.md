```glass path=src/solution.gls
/// The integers from `start` to `end`, both included.
pub struct Interval
    requires start <= end
{
    start: Int,
    end: Int,
}

/// The fewest intervals covering exactly the same integers, sorted by start.
pub fn merge(intervals: List[Interval]) -> List[Interval] {
    let sorted = intervals.sorted_by(fn(iv) => iv.start)
    var out: List[Interval] = []
    for iv in sorted {
        if out.is_empty() {
            out.push(iv)
            continue
        }
        let last_index = out.len() - 1
        let last = out[last_index]
        if iv.start <= last.end + 1 {
            let new_end = if iv.end > last.end { iv.end } else { last.end }
            out[last_index] = Interval { start: last.start, end: new_end }
        } else {
            out.push(iv)
        }
    }
    out
}
```
