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
    let ordered = intervals.sorted_by(fn(i) => i.start)
    var out: List[Interval] = []
    for iv in ordered {
        match out.last() {
            Some(last) => {
                if iv.start <= last.end + 1 {
                    let new_end = last.end.max(iv.end)
                    out[out.len() - 1] = Interval { start: last.start, end: new_end }
                } else {
                    out.push(iv)
                }
            },
            None => out.push(iv),
        }
    }
    out
}
```
