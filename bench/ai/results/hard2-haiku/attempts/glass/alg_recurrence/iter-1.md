```glass path=src/recurrence.gls
/// A date in the proleptic Gregorian calendar, from 0001-01-01 to 9999-12-31.
pub struct Date {
    year: Int,
    month: Int,
    day: Int,
}

/// Why a rule couldn't be parsed (see "Errors").
pub enum RuleError {
    Malformed(index: Int),
    UnknownPart(name: String),
    DuplicatePart(name: String),
    BadValue(name: String, value: String),
    MissingFreq,
    CountAndUntil,
    PartNotAllowed(name: String),
    OrdinalNotAllowed(value: String),
}

/// A parsed recurrence rule. Dates are stored as day ordinals (1 is 0001-01-01); `count` and
/// `until_day` are 0 when absent, and an empty list means no filter.
pub struct Rule {
    freq: Int,
    interval: Int,
    count: Int,
    until_day: Int,
    bymonth: List[Int],
    byweekno: List[Int],
    byyearday: List[Int],
    bymonthday: List[Int],
    byday: List[(Int, Int)],
    bysetpos: List[Int],
    wkst: Int,
    rdate: List[Int],
    exdate: List[Int],
}

const MAXORD: Int = 3652059

const PARTS: List[String] = [
    "FREQ", "INTERVAL", "COUNT", "UNTIL", "BYMONTH", "BYWEEKNO", "BYYEARDAY", "BYMONTHDAY",
    "BYDAY", "BYSETPOS", "WKST", "RDATE", "EXDATE",
]

/// Parses a date written `YYYY-MM-DD`.
pub fn parse_date(text: String) -> Option[Date] {
    if text.len() != 10 {
        return None
    }
    let cs = text.chars()
    if cs[4] != '-' || cs[7] != '-' {
        return None
    }
    if !all_digits(text: text.slice(start: 0, end: 4)) || !all_digits(text: text.slice(start: 5, end: 7)) || !all_digits(text: text.slice(start: 8, end: 10)) {
        return None
    }
    let year = text.slice(start: 0, end: 4).parse_int()?
    let month = text.slice(start: 5, end: 7).parse_int()?
    let day = text.slice(start: 8, end: 10).parse_int()?
    if !valid_ymd(year: year, month: month, day: day) {
        return None
    }
    Some(Date { year, month, day })
}

/// Formats a date as `YYYY-MM-DD`.
pub fn format_date(date: Date) -> String {
    let y = "${date.year}".pad_left(4, fill: '0')
    let m = "${date.month}".pad_left(2, fill: '0')
    let d = "${date.day}".pad_left(2, fill: '0')
    "${y}-${m}-${d}"
}

/// Parses a rule.
pub fn parse_rule(text: String) -> Result[Rule, RuleError] {
    if text.is_empty() {
        return Err(RuleError.Malformed(index: 1))
    }
    var seen: List[String] = []
    var freq = -1
    var interval = 1
    var count = 0
    var until_day = 0
    var bymonth: List[Int] = []
    var byweekno: List[Int] = []
    var byyearday: List[Int] = []
    var bymonthday: List[Int] = []
    var byday: List[(Int, Int)] = []
    var byday_text = ""
    var bysetpos: List[Int] = []
    var wkst = 0
    var rdate: List[Int] = []
    var exdate: List[Int] = []
    var index = 0
    for part in text.split(";") {
        index += 1
        let at = match part.index_of("=") {
            Some(i) => i,
            None => return Err(RuleError.Malformed(index: index)),
        }
        if at == 0 {
            return Err(RuleError.Malformed(index: index))
        }
        let name = part.slice(start: 0, end: at)
        let value = part.slice(start: at + 1, end: part.len())
        if !PARTS.contains(name) {
            return Err(RuleError.UnknownPart(name: name))
        }
        if seen.contains(name) {
            return Err(RuleError.DuplicatePart(name: name))
        }
        seen.push(name)
        match name {
            "FREQ" => {
                freq = match value {
                    "DAILY" => 0,
                    "WEEKLY" => 1,
                    "MONTHLY" => 2,
                    "YEARLY" => 3,
                    _ => return bad_value(name: name, value: value),
                }
            },
            "INTERVAL" => {
                interval = match unsigned_in(text: value, low: 1, high: 1000) {
                    Some(n) => n,
                    None => return bad_value(name: name, value: value),
                }
            },
            "COUNT" => {
                count = match unsigned_in(text: value, low: 1, high: 100000) {
                    Some(n) => n,
                    None => return bad_value(name: name, value: value),
                }
            },
            "UNTIL" => {
                until_day = match compact_ord(text: value) {
                    Some(d) => d,
                    None => return bad_value(name: name, value: value),
                }
            },
            "BYMONTH" => {
                bymonth = match parse_items(text: value, item: fn(s) => unsigned_in(text: s, low: 1, high: 12)) {
                    Ok(v) => v,
                    Err(bad) => return bad_value(name: name, value: bad),
                }
            },
            "BYWEEKNO" => {
                byweekno = match parse_items(text: value, item: fn(s) => signed_mag(text: s, max: 53)) {
                    Ok(v) => v,
                    Err(bad) => return bad_value(name: name, value: bad),
                }
            },
            "BYYEARDAY" => {
                byyearday = match parse_items(text: value, item: fn(s) => signed_mag(text: s, max: 366)) {
                    Ok(v) => v,
                    Err(bad) => return bad_value(name: name, value: bad),
                }
            },
            "BYMONTHDAY" => {
                bymonthday = match parse_items(text: value, item: fn(s) => signed_mag(text: s, max: 31)) {
                    Ok(v) => v,
                    Err(bad) => return bad_value(name: name, value: bad),
                }
            },
            "BYDAY" => {
                byday = match parse_byday(text: value) {
                    Ok(v) => v,
                    Err(bad) => return bad_value(name: name, value: bad),
                }
                byday_text = value
            },
            "BYSETPOS" => {
                bysetpos = match parse_items(text: value, item: fn(s) => signed_mag(text: s, max: 366)) {
                    Ok(v) => v,
                    Err(bad) => return bad_value(name: name, value: bad),
                }
            },
            "WKST" => {
                wkst = match weekday_code(text: value) {
                    Some(d) => d,
                    None => return bad_value(name: name, value: value),
                }
            },
            "RDATE" => {
                rdate = match parse_items(text: value, item: fn(s) => compact_ord(text: s)) {
                    Ok(v) => v,
                    Err(bad) => return bad_value(name: name, value: bad),
                }
            },
            "EXDATE" => {
                exdate = match parse_items(text: value, item: fn(s) => compact_ord(text: s)) {
                    Ok(v) => v,
                    Err(bad) => return bad_value(name: name, value: bad),
                }
            },
            _ => {},
        }
    }
    if freq < 0 {
        return Err(RuleError.MissingFreq)
    }
    if count > 0 && until_day > 0 {
        return Err(RuleError.CountAndUntil)
    }
    if freq != 3 && (!byweekno.is_empty() || !byyearday.is_empty()) {
        match seen.find(fn(n) => n == "BYWEEKNO" || n == "BYYEARDAY") {
            Some(n) => return Err(RuleError.PartNotAllowed(name: n)),
            None => {},
        }
    }
    if (freq <= 1 || !byweekno.is_empty()) && byday.any(fn(item) => item.1 != 0) {
        match byday_text.split(",").find(fn(p) => p.len() > 2) {
            Some(v) => return Err(RuleError.OrdinalNotAllowed(value: v)),
            None => {},
        }
    }
    Ok(Rule {
        freq: freq,
        interval: interval,
        count: count,
        until_day: until_day,
        bymonth: bymonth,
        byweekno: byweekno,
        byyearday: byyearday,
        bymonthday: bymonthday,
        byday: byday,
        bysetpos: bysetpos,
        wkst: wkst,
        rdate: rdate,
        exdate: exdate,
    })
}

/// The first `limit` occurrences of `rule` from `start`, fewer if there are fewer.
pub fn occurrences(rule: Rule, start: Date, limit: Int) -> List[Date] {
    if limit <= 0 {
        return []
    }
    let cap = limit + rule.exdate.len()
    let seq = sequence(rule, start: ord_of(date: start), cap: cap, bound: MAXORD)
    seq.take(limit).map(fn(d) => ymd(n: d))
}

/// The occurrences of `rule` from `start` that fall from `first` to `last`, both included.
pub fn between(rule: Rule, start: Date, first: Date, last: Date) -> List[Date] {
    let fo = ord_of(date: first)
    let lo = ord_of(date: last)
    if fo > lo {
        return []
    }
    let seq = sequence(rule, start: ord_of(date: start), cap: MAXORD, bound: lo)
    seq.filter(fn(d) => d >= fo && d <= lo).map(fn(d) => ymd(n: d))
}

fn bad_value(name: String, value: String) -> Result[Rule, RuleError] {
    Err(RuleError.BadValue(name: name, value: value))
}

fn all_digits(text: String) -> Bool {
    !text.is_empty() && text.chars().all(fn(c) => c.is_digit())
}

fn unsigned_in(text: String, low: Int, high: Int) -> Option[Int] {
    if !all_digits(text: text) {
        return None
    }
    let n = text.parse_int()?
    if n >= low && n <= high { Some(n) } else { None }
}

fn signed_mag(text: String, max: Int) -> Option[Int] {
    let neg = text.starts_with("-")
    let digits = if neg || text.starts_with("+") {
        text.slice(start: 1, end: text.len())
    } else {
        text
    }
    let n = unsigned_in(text: digits, low: 1, high: max)?
    Some(if neg { -n } else { n })
}

fn parse_items(text: String, item: fn(String) -> Option[Int]) -> Result[List[Int], String] {
    var out: List[Int] = []
    for piece in text.split(",") {
        match item(piece) {
            Some(n) => out.push(n),
            None => return Err(piece),
        }
    }
    Ok(out)
}

fn parse_byday(text: String) -> Result[List[(Int, Int)], String] {
    var out: List[(Int, Int)] = []
    for piece in text.split(",") {
        let n = piece.len()
        let code = if n < 2 { None } else { weekday_code(text: piece.slice(start: n - 2, end: n)) }
        let wd = match code {
            Some(d) => d,
            None => return Err(piece),
        }
        let prefix = piece.slice(start: 0, end: n - 2)
        let ordinal = if prefix.is_empty() {
            0
        } else {
            match signed_mag(text: prefix, max: 53) {
                Some(o) => o,
                None => return Err(piece),
            }
        }
        out.push((wd, ordinal))
    }
    Ok(out)
}

fn weekday_code(text: String) -> Option[Int] {
    match text {
        "MO" => Some(0),
        "TU" => Some(1),
        "WE" => Some(2),
        "TH" => Some(3),
        "FR" => Some(4),
        "SA" => Some(5),
        "SU" => Some(6),
        _ => None,
    }
}

fn valid_ymd(year: Int, month: Int, day: Int) -> Bool {
    year >= 1 && year <= 9999 && month >= 1 && month <= 12 && day >= 1 && day <= dim(year: year, month: month)
}

fn compact_ord(text: String) -> Option[Int] {
    if text.len() != 8 || !all_digits(text: text) {
        return None
    }
    let year = text.slice(start: 0, end: 4).parse_int()?
    let month = text.slice(start: 4, end: 6).parse_int()?
    let day = text.slice(start: 6, end: 8).parse_int()?
    if !valid_ymd(year: year, month: month, day: day) {
        return None
    }
    Some(ord(year: year, month: month, day: day))
}

fn is_leap(year: Int) -> Bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

fn dim(year: Int, month: Int) -> Int {
    match month {
        2 => if is_leap(year: year) { 29 } else { 28 },
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

fn days_before_year(year: Int) -> Int {
    let p = year - 1
    p * 365 + p / 4 - p / 100 + p / 400
}

/// The day ordinal of a date (1 is 0001-01-01).
fn ord(year: Int, month: Int, day: Int) -> Int {
    var total = days_before_year(year: year) + day
    for m in 1..month {
        total += dim(year: year, month: m)
    }
    total
}

fn ord_of(date: Date) -> Int {
    ord(year: date.year, month: date.month, day: date.day)
}

fn ymd(n: Int) -> Date {
    var y = (n - 1) * 400 / 146097 + 1
    if y < 1 {
        y = 1
    }
    while days_before_year(year: y + 1) < n {
        y += 1
    }
    while days_before_year(year: y) >= n {
        y -= 1
    }
    var rem = n - days_before_year(year: y)
    var m = 1
    while rem > dim(year: y, month: m) {
        rem -= dim(year: y, month: m)
        m += 1
    }
    Date { year: y, month: m, day: rem }
}

/// 0 for Monday up to 6 for Sunday.
fn weekday(n: Int) -> Int {
    ((n - 1) % 7 + 7) % 7
}

fn week_start(date: Int, wkst: Int) -> Int {
    date - ((weekday(n: date) - wkst + 7) % 7)
}

fn week1(year: Int, wkst: Int) -> Int {
    week_start(date: ord(year: year, month: 1, day: 4), wkst: wkst)
}

fn with_defaults(rule: Rule, start: Int) -> Rule {
    let s = ymd(n: start)
    var byday = rule.byday
    var bymonthday = rule.bymonthday
    var bymonth = rule.bymonth
    if rule.byday.is_empty() && rule.bymonthday.is_empty() && rule.byyearday.is_empty() && rule.byweekno.is_empty() {
        match rule.freq {
            1 => byday = [(weekday(n: start), 0)],
            2 => bymonthday = [s.day],
            3 => {
                bymonthday = [s.day]
                if bymonth.is_empty() {
                    bymonth = [s.month]
                }
            },
            _ => {},
        }
    }
    Rule {
        freq: rule.freq,
        interval: rule.interval,
        count: rule.count,
        until_day: rule.until_day,
        bymonth: bymonth,
        byweekno: rule.byweekno,
        byyearday: rule.byyearday,
        bymonthday: bymonthday,
        byday: byday,
        bysetpos: rule.bysetpos,
        wkst: rule.wkst,
        rdate: rule.rdate,
        exdate: rule.exdate,
    }
}

/// The first day ordinal of the period `steps` periods after the one containing `start`.
fn period_first(rule: Rule, start: Int, steps: Int) -> Int {
    match rule.freq {
        0 => start + steps,
        1 => week_start(date: start, wkst: rule.wkst) + 7 * steps,
        2 => {
            let s = ymd(n: start)
            let mi = s.year * 12 + (s.month - 1) + steps
            ord(year: mi / 12, month: mi % 12 + 1, day: 1)
        },
        _ => ord(year: ymd(n: start).year + steps, month: 1, day: 1),
    }
}

/// The last day ordinal of the period that begins at `first`.
fn period_last(rule: Rule, first: Int) -> Int {
    match rule.freq {
        0 => first,
        1 => first + 6,
        2 => {
            let d = ymd(n: first)
            first + dim(year: d.year, month: d.month) - 1
        },
        _ => {
            let d = ymd(n: first)
            first + (ord(year: d.year + 1, month: 1, day: 1) - first) - 1
        },
    }
}

fn ordinal_ok(ordinal: Int, pos: Int, back: Int) -> Bool {
    if ordinal == 0 {
        true
    } else if ordinal > 0 {
        pos == ordinal
    } else {
        back == -ordinal
    }
}

/// Whether the day `day` passes every filter of the rule (defaults already applied).
fn matches(rule: Rule, day: Int) -> Bool {
    let date = ymd(n: day)
    let y = date.year
    let m = date.month
    let dd = date.day
    let ys = ord(year: y, month: 1, day: 1)
    let doy = day - ys + 1
    let diy = ord(year: y + 1, month: 1, day: 1) - ys
    let dm = dim(year: y, month: m)
    let wd = weekday(n: day)
    if !rule.bymonth.is_empty() && !rule.bymonth.contains(m) {
        return false
    }
    if !rule.byyearday.is_empty() {
        let ok = rule.byyearday.any(fn(n) => if n > 0 { doy == n } else { diy + n + 1 == doy })
        if !ok {
            return false
        }
    }
    if !rule.byweekno.is_empty() {
        let ws = week_start(date: day, wkst: rule.wkst)
        let yy = if ws >= week1(year: y + 1, wkst: rule.wkst) {
            y + 1
        } else if ws >= week1(year: y, wkst: rule.wkst) {
            y
        } else {
            y - 1
        }
        let first_week = week1(year: yy, wkst: rule.wkst)
        let weekno = (ws - first_week) / 7 + 1
        let nweeks = (week1(year: yy + 1, wkst: rule.wkst) - first_week) / 7
        let ok = rule.byweekno.any(fn(n) => if n > 0 { weekno == n } else { weekno - nweeks - 1 == n })
        if !ok {
            return false
        }
    }
    if !rule.bymonthday.is_empty() {
        let ok = rule.bymonthday.any(fn(n) => if n > 0 { dd == n } else { dm + n + 1 == dd })
        if !ok {
            return false
        }
    }
    if !rule.byday.is_empty() {
        let year_scope = rule.freq == 3 && rule.bymonth.is_empty()
        let ok = rule.byday.any(fn(item) => {
            if item.0 != wd {
                false
            } else {
                let pos = if year_scope { (doy - 1) / 7 + 1 } else { (dd - 1) / 7 + 1 }
                let back = if year_scope { (diy - doy) / 7 + 1 } else { (dm - dd) / 7 + 1 }
                ordinal_ok(ordinal: item.1, pos: pos, back: back)
            }
        })
        if !ok {
            return false
        }
    }
    true
}

fn candidates(rule: Rule, from: Int, to: Int) -> List[Int] {
    var out: List[Int] = []
    let lo = if from < 1 { 1 } else { from }
    let hi = if to > MAXORD { MAXORD } else { to }
    for d in lo..=hi {
        if matches(rule, day: d) {
            out.push(d)
        }
    }
    out
}

fn set_pos(positions: List[Int], cands: List[Int]) -> List[Int] {
    if positions.is_empty() {
        return cands
    }
    var picked: List[Int] = []
    let n = cands.len()
    for p in positions {
        if p > 0 && p <= n {
            picked.push(cands[p - 1])
        } else if p < 0 && -p <= n {
            picked.push(cands[n + p])
        }
    }
    picked.sorted().unique()
}

/// The rule dates: at most `cap` of them, in order, none after `bound`.
fn rule_dates(rule: Rule, start: Int, cap: Int, bound: Int) -> List[Int] {
    let r = with_defaults(rule, start: start)
    let limit = if r.count > 0 { r.count.min(cap) } else { cap }
    var out: List[Int] = []
    var idle = 0
    var k = 0
    var done = false
    while !done {
        let first = period_first(r, start: start, steps: k * r.interval)
        if first > bound || first > MAXORD || (r.until_day > 0 && first > r.until_day) {
            break
        }
        let last = period_last(r, first: first)
        let cands = candidates(r, from: first, to: last)
        var added = 0
        for d in set_pos(positions: r.bysetpos, cands: cands) {
            if d < start || (r.until_day > 0 && d > r.until_day) {
                continue
            }
            if d > bound {
                done = true
                break
            }
            out.push(d)
            added += 1
            if out.len() >= limit {
                done = true
                break
            }
        }
        if added == 0 {
            idle += 1
        } else {
            idle = 0
        }
        if idle >= 1000 {
            done = true
        }
        k += 1
    }
    out
}

/// Rule dates plus RDATE, minus EXDATE, sorted, each once.
fn sequence(rule: Rule, start: Int, cap: Int, bound: Int) -> List[Int] {
    var all = rule_dates(rule, start: start, cap: cap, bound: bound)
    for d in rule.rdate {
        if d >= start && d <= bound {
            all.push(d)
        }
    }
    all.filter(fn(d) => !rule.exdate.contains(d)).sorted().unique()
}
```
