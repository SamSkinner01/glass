```glass path=src/solution.gls
/// Why a duration couldn't be parsed.
pub enum DurationError {
    Empty,
    Invalid(position: Int),
    Repeated(unit: String),
    OutOfOrder(unit: String),
}

fn skip_spaces(chars: List[Char], start: Int) -> Int {
    var i = start
    while i < chars.len() && chars[i].is_whitespace() {
        i += 1
    }
    i
}

/// Parses `text` into whole seconds.
pub fn parse_duration(text: String) -> Result[Int, DurationError] {
    let chars = text.chars()
    let n = chars.len()
    var i = skip_spaces(chars, 0)
    if i >= n {
        return Err(DurationError.Empty)
    }
    var total = 0
    var last_rank = -1
    var seen: List[Int] = []
    while i < n {
        if !chars[i].is_digit() {
            return Err(DurationError.Invalid(position: i))
        }
        var amount = 0
        while i < n && chars[i].is_digit() {
            amount = amount * 10 + chars[i].to_digit().expect("is a digit")
            i += 1
        }
        if i >= n {
            return Err(DurationError.Invalid(position: i))
        }
        let unit = chars[i]
        let (rank, seconds) = match unit {
            'd' => (0, 86400),
            'h' => (1, 3600),
            'm' => (2, 60),
            's' => (3, 1),
            _ => return Err(DurationError.Invalid(position: i)),
        }
        if seen.contains(rank) {
            return Err(DurationError.Repeated(unit: "${unit}"))
        }
        if rank < last_rank {
            return Err(DurationError.OutOfOrder(unit: "${unit}"))
        }
        seen.push(rank)
        last_rank = rank
        total += amount * seconds
        i += 1
        i = skip_spaces(chars, i)
    }
    Ok(total)
}
```
