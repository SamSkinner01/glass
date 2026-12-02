```glass path=src/recurrence.gls
const MAX_ORD: Int = 3652058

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

/// A parsed recurrence rule. Build one with `parse_rule`.
pub struct Rule {
    freq: Int,
    interval: Int,
    count: Int,
    until: Option[Int],
    bymonth: List[Int],
    byweekno: List[Int],
    byyearday: List[Int],
    bymonthday: List[Int],
    byday: List[Int],
    byday_text: List[String],
    bysetpos: List[Int],
    wkst: Int,
    rdate: List[Int],
    exdate: List[Int],
    names: List[String],
}

fn is_leap(year: Int) -> Bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

fn days_in_month(year: Int, month: Int) -> Int {
    match month {
        2 => if is_leap(year) { 29 } else { 28 },
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

fn days_before_year(year: Int) -> Int {
    if year < 1 {
        return -366
    }
    let y = year - 1
    365 * y + y / 4 - y / 100 + y / 400
}

/// Days since 0001-01-01 (which is day 0, a Monday).
fn ord_of(year: Int, month: Int, day: Int) -> Int {
    var n = days_before_year(year)
    var m = 1
    while m < month {
        n += days_in_month(year: year, month: m)
        m += 1
    }
    n + day - 1
}

fn to_ord(date: Date) -> Int {
    ord_of(year: date.year, month: date.month, day: date.day)
}

fn civil(n: Int) -> Date {
    var year = n * 400 / 146097 + 1
    while days_before_year(year) > n {
        year -= 1
    }
    while days_before_year(year + 1) <= n {
        year += 1
    }
    var left = n - days_before_year(year)
    var month = 1
    while left >= days_in_month(year: year, month: month) {
        left -= days_in_month(year: year, month: month)
        month += 1
    }
    Date { year, month, day: left + 1 }
}

/// Weekday of a day number: 0 is Monday.
fn wday(n: Int) -> Int {
    ((n % 7) + 7) % 7
}

fn num(cs: List[Char]) -> Int {
    cs.fold(0, fn(a, c) => a * 10 + c.to_digit().unwrap_or(0))
}

fn all_digits(cs: List[Char]) -> Bool {
    cs.all(fn(c) => c.is_digit())
}

fn make_date(year: Int, month: Int, day: Int) -> Option[Date] {
    if year < 1 || year > 9999 || month < 1 || month > 12 || day < 1 {
        return None
    }
    if day > days_in_month(year: year, month: month) {
        return None
    }
    Some(Date { year, month, day })
}

/// Parses a date written `YYYY-MM-DD`.
pub fn parse_date(text: String) -> Option[Date] {
    let cs = text.chars()
    if cs.len() != 10 || cs[4] != '-' || cs[7] != '-' {
        return None
    }
    let y = cs.slice(start: 0, end: 4)
    let m = cs.slice(start: 5, end: 7)
    let d = cs.slice(start: 8, end: 10)
    if !all_digits(y + m + d) {
        return None
    }
    make_date(year: num(y), month: num(m), day: num(d))
}

/// Formats a date as `YYYY-MM-DD`.
pub fn format_date(date: Date) -> String {
    let year = "${date.year}".pad_left(4, fill: '0')
    let month = "${date.month}".pad_left(2, fill: '0')
    let day = "${date.day}".pad_left(2, fill: '0')
    "${year}-${month}-${day}"
}

fn parse_compact(text: String) -> Option[Int] {
    let cs = text.chars()
    if cs.len() != 8 || !all_digits(cs) {
        return None
    }
    let date = make_date(
        year: num(cs.slice(start: 0, end: 4)),
        month: num(cs.slice(start: 4, end: 6)),
        day: num(cs.slice(start: 6, end: 8)),
    )?
    Some(to_ord(date))
}

fn parse_unsigned(text: String) -> Option[Int] {
    if text.is_empty() {
        return None
    }
    var n = 0
    for c in text.chars() {
        if !c.is_digit() {
            return None
        }
        n = (n * 10 + c.to_digit().unwrap_or(0)).min(1000000000)
    }
    Some(n)
}

fn parse_signed(text: String) -> Option[Int] {
    let cs = text.chars()
    if cs.is_empty() {
        return None
    }
    if cs[0] == '+' {
        return parse_unsigned(text.slice(start: 1, end: text.len()))
    }
    if cs[0] == '-' {
        let v = parse_unsigned(text.slice(start: 1, end: text.len()))?
        return Some(0 - v)
    }
    parse_unsigned(text)
}

fn unsigned_in(text: String, low: Int, high: Int) -> Option[Int] {
    let n = parse_unsigned(text)?
    if n < low || n > high {
        return None
    }
    Some(n)
}

fn signed_nz(text: String, max: Int) -> Option[Int] {
    let n = parse_signed(text)?
    if n == 0 || n.abs() > max {
        return None
    }
    Some(n)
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

/// A BYDAY item as one number: (ordinal + 60) * 7 + weekday, with ordinal 0 for none.
fn parse_byday_item(text: String) -> Option[Int] {
    let n = text.len()
    if n < 2 {
        return None
    }
    let wd = weekday_code(text.slice(start: n - 2, end: n))?
    if n == 2 {
        return Some(60 * 7 + wd)
    }
    let o = signed_nz(text: text.slice(start: 0, end: n - 2), max: 53)?
    Some((o + 60) * 7 + wd)
}

fn parse_list(value: String, f: fn(String) -> Option[Int]) -> Result[List[Int], String] {
    var out: List[Int] = []
    for item in value.split(",") {
        match f(item) {
            Some(n) => out.push(n),
            None => return Err(item),
        }
    }
    Ok(out)
}

fn list_part(
    name: String,
    value: String,
    f: fn(String) -> Option[Int],
) -> Result[List[Int], RuleError] {
    parse_list(value, f).map_err(fn(item) => RuleError.BadValue(name: name, value: item))
}

fn is_known(name: String) -> Bool {
    [
        "FREQ",
        "INTERVAL",
        "COUNT",
        "UNTIL",
        "BYMONTH",
        "BYWEEKNO",
        "BYYEARDAY",
        "BYMONTHDAY",
        "BYDAY",
        "BYSETPOS",
        "WKST",
        "RDATE",
        "EXDATE",
    ].contains(name)
}

/// Parses a rule.
pub fn parse_rule(text: String) -> Result[Rule, RuleError] {
    var rule = Rule {
        freq: -1,
        interval: 1,
        count: 0,
        until: None,
        bymonth: [],
        byweekno: [],
        byyearday: [],
        bymonthday: [],
        byday: [],
        byday_text: [],
        bysetpos: [],
        wkst: 0,
        rdate: [],
        exdate: [],
        names: [],
    }
    for (i, part) in text.split(";").enumerate() {
        let eq = match part.index_of("=") {
            Some(k) => k,
            None => return Err(RuleError.Malformed(index: i + 1)),
        }
        if eq == 0 {
            return Err(RuleError.Malformed(index: i + 1))
        }
        let name = part.slice(start: 0, end: eq)
        let value = part.slice(start: eq + 1, end: part.len())
        if !is_known(name) {
            return Err(RuleError.UnknownPart(name: name))
        }
        if rule.names.contains(name) {
            return Err(RuleError.DuplicatePart(name: name))
        }
        rule.names.push(name)
        let bad = RuleError.BadValue(name: name, value: value)
        match name {
            "FREQ" => {
                rule.freq = match value {
                    "DAILY" => 0,
                    "WEEKLY" => 1,
                    "MONTHLY" => 2,
                    "YEARLY" => 3,
                    _ => return Err(bad),
                }
            },
            "INTERVAL" => {
                rule.interval = unsigned_in(text: value, low: 1, high: 1000).ok_or(bad)?
            },
            "COUNT" => {
                rule.count = unsigned_in(text: value, low: 1, high: 100000).ok_or(bad)?
            },
            "UNTIL" => {
                rule.until = Some(parse_compact(value).ok_or(bad)?)
            },
            "WKST" => {
                rule.wkst = weekday_code(value).ok_or(bad)?
            },
            "BYMONTH" => {
                rule.bymonth = list_part(
                    name: name,
                    value: value,
                    f: fn(s) => unsigned_in(text: s, low: 1, high: 12),
                )?
            },
            "BYWEEKNO" => {
                rule.byweekno = list_part(
                    name: name,
                    value: value,
                    f: fn(s) => signed_nz(text: s, max: 53),
                )?
            },
            "BYYEARDAY" => {
                rule.byyearday = list_part(
                    name: name,
                    value: value,
                    f: fn(s) => signed_nz(text: s, max: 366),
                )?
            },
            "BYMONTHDAY" => {
                rule.bymonthday = list_part(
                    name: name,
                    value: value,
                    f: fn(s) => signed_nz(text: s, max: 31),
                )?
            },
            "BYSETPOS" => {
                rule.bysetpos = list_part(
                    name: name,
                    value: value,
                    f: fn(s) => signed_nz(text: s, max: 366),
                )?
            },
            "BYDAY" => {
                rule.byday = list_part(name: name, value: value, f: parse_byday_item)?
                rule.byday_text = value.split(",")
            },
            "RDATE" => {
                rule.rdate = list_part(name: name, value: value, f: parse_compact)?
            },
            "EXDATE" => {
                rule.exdate = list_part(name: name, value: value, f: parse_compact)?
            },
            _ => {},
        }
    }
    if rule.freq < 0 {
        return Err(RuleError.MissingFreq)
    }
    if rule.count > 0 && rule.until.is_some() {
        return Err(RuleError.CountAndUntil)
    }
    if rule.freq != 3 {
        for n in rule.names {
            if n == "BYWEEKNO" || n == "BYYEARDAY" {
                return Err(RuleError.PartNotAllowed(name: n))
            }
        }
    }
    if rule.freq == 0 || rule.freq == 1 || !rule.byweekno.is_empty() {
        for item in rule.byday_text {
            if item.len() > 2 {
                return Err(RuleError.OrdinalNotAllowed(value: item))
            }
        }
    }
    Ok(rule)
}

fn with_defaults(rule: Rule, start: Int) -> Rule {
    var r = rule
    if r.byday.is_empty() && r.bymonthday.is_empty() && r.byyearday.is_empty() && r.byweekno.is_empty() {
        let sd = civil(start)
        if r.freq == 1 {
            r.byday = [60 * 7 + wday(start)]
        } else if r.freq == 2 {
            r.bymonthday = [sd.day]
        } else if r.freq == 3 {
            r.bymonthday = [sd.day]
            if r.bymonth.is_empty() {
                r.bymonth = [sd.month]
            }
        }
    }
    r
}

/// The first day of week 1 of `year`: the week containing January 4.
fn week1_start(year: Int, wkst: Int) -> Int {
    let j4 = ord_of(year: year, month: 1, day: 4)
    j4 - ((wday(j4) - wkst + 7) % 7)
}

fn week_matches(r: Rule, d: Int, year: Int) -> Bool {
    var wy = year
    if d >= week1_start(year: year + 1, wkst: r.wkst) {
        wy = year + 1
    } else if d < week1_start(year: year, wkst: r.wkst) {
        wy = year - 1
    }
    let first = week1_start(year: wy, wkst: r.wkst)
    let weeks = (week1_start(year: wy + 1, wkst: r.wkst) - first) / 7
    let week = (d - first) / 7 + 1
    r.byweekno.any(fn(n) => if n > 0 { n == week } else { weeks + n + 1 == week })
}

fn matches(r: Rule, d: Int) -> Bool {
    let date = civil(d)
    if !r.bymonth.is_empty() && !r.bymonth.contains(date.month) {
        return false
    }
    let dim = days_in_month(year: date.year, month: date.month)
    if !r.bymonthday.is_empty() {
        let ok = r.bymonthday.any(fn(n) => if n > 0 { n == date.day } else { dim + n + 1 == date.day })
        if !ok {
            return false
        }
    }
    let yday = d - days_before_year(date.year) + 1
    let ylen = if is_leap(date.year) { 366 } else { 365 }
    if !r.byyearday.is_empty() {
        let ok = r.byyearday.any(fn(n) => if n > 0 { n == yday } else { ylen + n + 1 == yday })
        if !ok {
            return false
        }
    }
    if !r.byweekno.is_empty() && !week_matches(r: r, d: d, year: date.year) {
        return false
    }
    if !r.byday.is_empty() {
        let wd = wday(d)
        let month_scope = r.freq == 2 || (r.freq == 3 && !r.bymonth.is_empty())
        let ok = r.byday.any(fn(code) => {
            let o = code / 7 - 60
            let w = code % 7
            if w != wd {
                false
            } else if o == 0 {
                true
            } else if month_scope {
                if o > 0 { (date.day - 1) / 7 + 1 == o } else { (dim - date.day) / 7 + 1 == 0 - o }
            } else {
                if o > 0 { (yday - 1) / 7 + 1 == o } else { (ylen - yday) / 7 + 1 == 0 - o }
            }
        })
        if !ok {
            return false
        }
    }
    true
}

/// The first and last day of period `k` (unclipped to the calendar range).
fn period(r: Rule, sd: Date, start: Int, k: Int) -> (Int, Int) {
    if r.freq == 0 {
        let day = start + k
        return (day, day)
    }
    if r.freq == 1 {
        let ws = start - ((wday(start) - r.wkst + 7) % 7) + 7 * k
        return (ws, ws + 6)
    }
    if r.freq == 2 {
        let mi = sd.year * 12 + sd.month - 1 + k
        let y = mi / 12
        if y > 9999 {
            return (MAX_ORD + 1, MAX_ORD + 1)
        }
        let m = mi % 12 + 1
        let ps = ord_of(year: y, month: m, day: 1)
        return (ps, ps + days_in_month(year: y, month: m) - 1)
    }
    let y = sd.year + k
    if y > 9999 {
        return (MAX_ORD + 1, MAX_ORD + 1)
    }
    let ps = ord_of(year: y, month: 1, day: 1)
    let len = if is_leap(y) { 366 } else { 365 }
    (ps, ps + len - 1)
}

fn pick_positions(cands: List[Int], positions: List[Int]) -> List[Int] {
    let n = cands.len()
    cands.enumerate()
        .filter(fn(e) => positions.any(fn(p) => if p > 0 { p - 1 == e.0 } else { n + p == e.0 }))
        .map(fn(e) => e.1)
}

/// The rule dates, in order, stopping early once `need` of them are not in EXDATE, or once
/// they pass `upto`.
fn rule_dates(rule: Rule, start: Int, need: Int, upto: Int) -> List[Int] {
    let r = with_defaults(rule: rule, start: start)
    let sd = civil(start)
    let until_ord = match r.until {
        Some(u) => u,
        None => MAX_ORD,
    }
    let limit = upto.min(until_ord).min(MAX_ORD)
    var out: List[Int] = []
    var kept = 0
    var j = 0
    var empty = 0
    while true {
        let (pstart, pend) = period(r: r, sd: sd, start: start, k: j * r.interval)
        if pstart > limit {
            break
        }
        var cands: List[Int] = []
        var d = pstart.max(0)
        let last_day = pend.min(MAX_ORD)
        while d <= last_day {
            if matches(r: r, d: d) {
                cands.push(d)
            }
            d += 1
        }
        let chosen = if r.bysetpos.is_empty() {
            cands
        } else {
            pick_positions(cands: cands, positions: r.bysetpos)
        }
        let fresh = chosen.filter(fn(x) => x >= start && x <= until_ord)
        if fresh.is_empty() {
            empty += 1
            if empty >= 1000 {
                break
            }
        } else {
            empty = 0
            for x in fresh {
                if x > upto {
                    return out
                }
                out.push(x)
                if !rule.exdate.contains(x) {
                    kept += 1
                }
                if r.count > 0 && out.len() >= r.count {
                    return out
                }
                if kept >= need {
                    return out
                }
            }
        }
        j += 1
    }
    out
}

fn combine(rule: Rule, ruled: List[Int], lo: Int, hi: Int) -> List[Int] {
    let all = ruled + rule.rdate
    all.filter(fn(d) => d >= lo && d <= hi && !rule.exdate.contains(d)).sorted().unique()
}

/// The first `limit` occurrences of `rule` from `start`, fewer if there are fewer.
pub fn occurrences(rule: Rule, start: Date, limit: Int) -> List[Date] {
    if limit <= 0 {
        return []
    }
    let s = to_ord(start)
    let dates = rule_dates(rule: rule, start: s, need: limit, upto: MAX_ORD)
    combine(rule: rule, ruled: dates, lo: s, hi: MAX_ORD).take(limit).map(fn(n) => civil(n))
}

/// The occurrences of `rule` from `start` that fall from `first` to `last`, both included.
pub fn between(rule: Rule, start: Date, first: Date, last: Date) -> List[Date] {
    let s = to_ord(start)
    let f = to_ord(first)
    let l = to_ord(last)
    if f > l {
        return []
    }
    let dates = rule_dates(rule: rule, start: s, need: Int.MAX, upto: l)
    combine(rule: rule, ruled: dates, lo: f.max(s), hi: l).map(fn(n) => civil(n))
}
```
