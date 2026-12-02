```glass path=src/solution.gls
/// Why a duration couldn't be parsed.
pub enum DurationError {
    Empty,
    Invalid(position: Int),
    Repeated(unit: String),
    OutOfOrder(unit: String),
}

/// The index of the first character at or after `start` that isn't whitespace.
fn skip_spaces(chars: List[Char], start: Int) -> Int {
    var i = start
    while i < chars.len() && chars[i].is_whitespace() {
        i += 1
    }
    i
}

/// Rank of a unit: larger units have smaller ranks; -1 for anything else.
fn unit_rank(unit: Char) -> Int {
    match unit {
        'd' => 0,
        'h' => 1,
        'm' => 2,
        's' => 3,
        _ => -1,
    }
}

fn unit_seconds(unit: Char) -> Int {
    match unit {
        'd' => 86400,
        'h' => 3600,
        'm' => 60,
        _ => 1,
    }
}

/// Parses `text` into whole seconds.
pub fn parse_duration(text: String) -> Result[Int, DurationError] {
    let chars = text.chars()
    let n = chars.len()
    var i = skip_spaces(chars, start: 0)
    if i >= n {
        return Err(DurationError.Empty)
    }
    var total = 0
    var last_rank = -1
    var seen: List[String] = []
    while i < n {
        if !chars[i].is_digit() {
            return Err(DurationError.Invalid(position: i))
        }
        var value = 0
        while i < n && chars[i].is_digit() {
            value = value * 10 + chars[i].to_digit().expect("checked digit")
            i += 1
        }
        if i >= n {
            return Err(DurationError.Invalid(position: i))
        }
        let unit = chars[i]
        let rank = unit_rank(unit: unit)
        if rank < 0 {
            return Err(DurationError.Invalid(position: i))
        }
        let name = "${unit}"
        if seen.contains(name) {
            return Err(DurationError.Repeated(unit: name))
        }
        if rank < last_rank {
            return Err(DurationError.OutOfOrder(unit: name))
        }
        seen.push(name)
        last_rank = rank
        total += value * unit_seconds(unit)
        i = skip_spaces(chars, start: i + 1)
    }
    Ok(total)
}
```
