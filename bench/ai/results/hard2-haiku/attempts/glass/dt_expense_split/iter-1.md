```glass path=src/money.gls
/// Why an amount couldn't be parsed.
pub enum AmountError {
    Malformed,
    Grouping,
    LeadingZero,
    TooManyDecimals(allowed: Int),
    TooLarge,
}

/// The number of decimals of the currency `code`, or None if the code isn't known.
pub fn decimals_of(code: String) -> Option[Int] {
    match code {
        "USD" => Some(2),
        "EUR" => Some(2),
        "GBP" => Some(2),
        "CHF" => Some(2),
        "JPY" => Some(0),
        "KWD" => Some(3),
        _ => None,
    }
}

/// Parses an amount with at most `decimals` decimals into minor units.
pub fn parse_amount(text: String, decimals: Int) -> Result[Int, AmountError] {
    let neg = text.starts_with("-")
    let body = if neg || text.starts_with("+") {
        text.slice(start: 1, end: text.len())
    } else {
        text
    }
    if body.is_empty() {
        return Err(AmountError.Malformed)
    }
    let cs = body.chars()
    if !cs.all(fn(c) => c.is_digit() || c == ',' || c == '.') {
        return Err(AmountError.Malformed)
    }
    let dots = cs.filter(fn(c) => c == '.').len()
    if dots > 1 {
        return Err(AmountError.Malformed)
    }
    let has_dot = dots == 1
    let parts = body.split(".")
    let int_part = parts[0]
    let frac = if has_dot { parts[1] } else { "" }
    if int_part.is_empty() {
        return Err(AmountError.Malformed)
    }
    if has_dot && (frac.is_empty() || frac.contains(",")) {
        return Err(AmountError.Malformed)
    }
    if int_part.contains(",") {
        let groups = int_part.split(",")
        var ok = groups[0].len() >= 1 && groups[0].len() <= 3
        for g in groups.skip(1) {
            if g.len() != 3 {
                ok = false
            }
        }
        if !ok {
            return Err(AmountError.Grouping)
        }
    }
    let digits = int_part.replace(old: ",", new: "")
    if digits.len() > 1 && digits.slice(start: 0, end: 1) == "0" {
        return Err(AmountError.LeadingZero)
    }
    if frac.len() > decimals {
        return Err(AmountError.TooManyDecimals(allowed: decimals))
    }
    if digits.len() > 9 {
        return Err(AmountError.TooLarge)
    }
    let whole = digits.parse_int().unwrap_or(0)
    var scale = 1
    for _ in 0..decimals {
        scale *= 10
    }
    let fcs = frac.chars()
    var fraction = 0
    for i in 0..decimals {
        let d = if i < fcs.len() { fcs[i].to_digit().unwrap_or(0) } else { 0 }
        fraction = fraction * 10 + d
    }
    let value = whole * scale + fraction
    Ok(if neg { -value } else { value })
}

/// Formats minor units with thousands separators and exactly `decimals` decimals.
pub fn format_amount(minor: Int, decimals: Int) -> String {
    let sign = if minor < 0 { "-" } else { "" }
    var scale = 1
    for _ in 0..decimals {
        scale *= 10
    }
    let n = minor.abs()
    let digits = "${n / scale}".chars()
    var units = ""
    for (i, c) in digits.enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            units = units + ","
        }
        units = units + "${c}"
    }
    if decimals == 0 {
        return "${sign}${units}"
    }
    let frac = "${n % scale}".pad_left(decimals, fill: '0')
    "${sign}${units}.${frac}"
}

/// Parses an exchange rate such as "1.0843" into millionths; None if it isn't valid.
pub fn parse_rate(text: String) -> Option[Int] {
    let parts = text.split(".")
    if parts.len() > 2 {
        return None
    }
    let whole = parts[0]
    if whole.len() < 1 || whole.len() > 4 || !all_digits(text: whole) {
        return None
    }
    var value = whole.parse_int()? * 1000000
    if parts.len() == 2 {
        let frac = parts[1]
        if frac.len() < 1 || frac.len() > 6 || !all_digits(text: frac) {
            return None
        }
        var scale = 100000
        for c in frac.chars() {
            value += c.to_digit()? * scale
            scale = scale / 10
        }
    }
    if value == 0 {
        None
    } else {
        Some(value)
    }
}

/// Converts `minor` units at `rate` millionths into target minor units, rounding half to even.
pub fn convert(minor: Int, from_decimals: Int, to_decimals: Int, rate: Int) -> Int {
    let n = minor.abs() * rate * pow10(exp: to_decimals)
    let d = pow10(exp: from_decimals + 6)
    var q = n / d
    let r = n % d
    if 2 * r > d || (2 * r == d && q % 2 == 1) {
        q += 1
    }
    if minor < 0 { -q } else { q }
}

fn pow10(exp: Int) -> Int {
    var p = 1
    for _ in 0..exp {
        p *= 10
    }
    p
}

fn all_digits(text: String) -> Bool {
    !text.is_empty() && text.chars().all(fn(c) => c.is_digit())
}
```

```glass path=src/split.gls
use money.{AmountError, convert, decimals_of, format_amount, parse_amount, parse_rate}

/// One expense line of the ledger, converted and shared.
pub struct Expense {
    line: Int,
    date: String,
    payer: String,
    amount: Int,
    currency: String,
    converted: Int,
    shares: List[(String, Int)],
    description: String,
}

/// A whole ledger after parsing.
pub struct Ledger {
    members: List[String],
    settlement: String,
    expenses: List[Expense],
}

/// One payment of the settlement: `debtor` pays `creditor` `amount` settlement minor units.
pub struct Transfer {
    debtor: String,
    creditor: String,
    amount: Int,
}

/// Why a ledger was rejected: `line` is 1-based, or 0 for a problem that isn't on a line.
pub struct LedgerError {
    line: Int,
    message: String,
}

/// Splits `amount` among the named weights by the largest-remainder method.
pub fn split_amount(amount: Int, weights: List[(String, Int)]) -> List[(String, Int)] {
    let neg = amount < 0
    let a = amount.abs()
    var total = 0
    for w in weights {
        total += w.1
    }
    let rows = weights.map(fn(w) => (w.0, a * w.1 / total, a * w.1 % total))
    var given = 0
    for r in rows {
        given += r.1
    }
    let left = a - given
    let order = rows.sorted_by(fn(r) => r.0).sorted_by(fn(r) => -r.2)
    var extra: List[String] = []
    for (i, r) in order.enumerate() {
        if i < left {
            extra.push(r.0)
        }
    }
    rows.map(fn(r) => {
        let v = if extra.contains(r.0) { r.1 + 1 } else { r.1 }
        (r.0, if neg { -v } else { v })
    })
}

/// Reads, converts and shares every expense of the ledger.
pub fn parse_ledger(text: String, rates: Map[String, String], settlement: String) -> Result[Ledger, LedgerError] {
    match decimals_of(code: settlement) {
        Some(_) => {},
        None => return Err(failure(line: 0, message: "unknown currency \"${settlement}\"")),
    }
    var rate_now: Map[String, Int] = [:]
    for e in rates.entries() {
        match decimals_of(code: e.key) {
            Some(_) => {},
            None => return Err(failure(line: 0, message: "unknown currency \"${e.key}\"")),
        }
        let value = match parse_rate(text: e.value) {
            Some(r) => r,
            None => return Err(failure(line: 0, message: "invalid rate \"${e.value}\" for ${e.key}")),
        }
        rate_now[e.key] = value
    }
    var members: List[String] = []
    var present: List[String] = []
    var expenses: List[Expense] = []
    var found = false
    for (i, raw) in text.split("\n").enumerate() {
        let n = i + 1
        let line = raw.trim()
        if line.is_empty() || line.starts_with("#") {
            continue
        }
        let words = line.split_whitespace()
        if !found {
            found = true
            if words[0] != "members" {
                return Err(failure(line: n, message: "expected a members line"))
            }
            let names = words.skip(1)
            if names.is_empty() {
                return Err(failure(line: n, message: "no members"))
            }
            for name in names {
                if !valid_name(text: name) {
                    return Err(failure(line: n, message: "invalid name \"${name}\""))
                }
                if members.contains(name) {
                    return Err(failure(line: n, message: "duplicate member \"${name}\""))
                }
                members.push(name)
            }
            present = members
            continue
        }
        match words[0] {
            "rate" => {
                if words.len() != 3 {
                    return Err(failure(line: n, message: "invalid rate line \"${line}\""))
                }
                let code = words[1]
                match decimals_of(code: code) {
                    Some(_) => {},
                    None => return Err(failure(line: n, message: "unknown currency \"${code}\"")),
                }
                let value = match parse_rate(text: words[2]) {
                    Some(r) => r,
                    None => return Err(failure(line: n, message: "invalid rate \"${words[2]}\" for ${code}")),
                }
                if code != settlement {
                    rate_now[code] = value
                }
            },
            "join" => {
                if words.len() != 2 {
                    return Err(failure(line: n, message: "invalid join line \"${line}\""))
                }
                let name = words[1]
                if !valid_name(text: name) {
                    return Err(failure(line: n, message: "invalid name \"${name}\""))
                }
                if present.contains(name) {
                    return Err(failure(line: n, message: "duplicate member \"${name}\""))
                }
                present.push(name)
                if !members.contains(name) {
                    members.push(name)
                }
            },
            "leave" => {
                if words.len() != 2 {
                    return Err(failure(line: n, message: "invalid leave line \"${line}\""))
                }
                let name = words[1]
                check_member(name: name, present: present, members: members)
                    .map_err(fn(m) => failure(line: n, message: m))?
                if present.len() == 1 {
                    return Err(failure(line: n, message: "no members"))
                }
                present = present.filter(fn(p) => p != name)
            },
            _ => {
                let last = if expenses.is_empty() { "" } else { expenses[expenses.len() - 1].date }
                let e = expense_of(
                    n: n,
                    line: line,
                    members: members,
                    present: present,
                    last: last,
                    rates: rate_now,
                    settlement: settlement,
                )?
                expenses.push(e)
            },
        }
    }
    if !found {
        return Err(failure(line: 0, message: "missing members line"))
    }
    Ok(Ledger { members: members, settlement: settlement, expenses: expenses })
}

/// Each member's balance in settlement minor units, in the order of members.
pub fn balances(ledger: Ledger) -> List[(String, Int)] {
    ledger.members.map(fn(m) => (m, paid_of(ledger: ledger, member: m) - share_of(ledger: ledger, member: m)))
}

/// The transfers that bring every balance to zero: exact matches first, then the greedy rule.
pub fn settle(balances: List[(String, Int)]) -> List[Transfer] {
    var bal = balances
    var out: List[Transfer] = []
    while bal.any(fn(b) => b.1 < 0) {
        let debtors = bal.filter(fn(b) => b.1 < 0)
        let creditors = bal.filter(fn(b) => b.1 > 0)
        let matched = debtors.filter(fn(d) => creditors.any(fn(c) => c.1 == -d.1))
        var debtor = ""
        var creditor = ""
        if !matched.is_empty() {
            let d = matched.sorted_by(fn(x) => x.0).sorted_by(fn(x) => x.1)[0]
            let cs = creditors.filter(fn(c) => c.1 == -d.1).sorted_by(fn(x) => x.0)
            debtor = d.0
            creditor = cs[0].0
        } else {
            let d = debtors.sorted_by(fn(x) => x.0).sorted_by(fn(x) => x.1)[0]
            let c = creditors.sorted_by(fn(x) => x.0).sorted_by(fn(x) => -x.1)[0]
            debtor = d.0
            creditor = c.0
        }
        let owe = -bal.filter(fn(b) => b.0 == debtor)[0].1
        let due = bal.filter(fn(b) => b.0 == creditor)[0].1
        let pay = owe.min(due)
        bal = bal.map(fn(b) => {
            if b.0 == debtor {
                (b.0, b.1 + pay)
            } else if b.0 == creditor {
                (b.0, b.1 - pay)
            } else {
                b
            }
        })
        out.push(Transfer { debtor: debtor, creditor: creditor, amount: pay })
    }
    out
}

/// The expenses, balances and transfers of the ledger as text.
pub fn report(text: String, rates: Map[String, String], settlement: String) -> Result[String, LedgerError] {
    let ledger = parse_ledger(text: text, rates: rates, settlement: settlement)?
    let dec = decimals_of(code: settlement).unwrap_or(2)
    var lines: List[String] = ["Expenses in ${settlement}"]
    for e in ledger.expenses {
        let edec = decimals_of(code: e.currency).unwrap_or(2)
        let original = format_amount(minor: e.amount, decimals: edec) + " " + e.currency
        let desc = if e.description.len() > 24 {
            e.description.slice(start: 0, end: 21) + "..."
        } else {
            e.description
        }
        let row = "${e.date}  "
            + e.payer.pad_right(10)
            + "  "
            + original.pad_left(16)
            + "  "
            + format_amount(minor: e.converted, decimals: dec).pad_left(12)
            + "  "
            + desc
        lines.push(row.trim_end())
    }
    let total = ledger.expenses.map(fn(e) => e.converted).sum()
    lines.push("Total".pad_right(42) + format_amount(minor: total, decimals: dec).pad_left(12))
    lines.push("")
    lines.push("Balances in ${settlement}")
    lines.push("member".pad_right(10) + "paid".pad_left(12) + "share".pad_left(12) + "balance".pad_left(12))
    let bals = balances(ledger: ledger)
    for (name, bal) in bals {
        let paid = paid_of(ledger: ledger, member: name)
        let share = share_of(ledger: ledger, member: name)
        let shown = if bal > 0 {
            "+" + format_amount(minor: bal, decimals: dec)
        } else {
            format_amount(minor: bal, decimals: dec)
        }
        lines.push(
            name.pad_right(10)
                + format_amount(minor: paid, decimals: dec).pad_left(12)
                + format_amount(minor: share, decimals: dec).pad_left(12)
                + shown.pad_left(12),
        )
    }
    lines.push("")
    lines.push("Transfers in ${settlement}")
    let transfers = settle(balances: bals)
    if transfers.is_empty() {
        lines.push("nothing to settle")
    }
    for t in transfers {
        lines.push("${t.debtor} pays ${t.creditor} ${format_amount(minor: t.amount, decimals: dec)}")
    }
    Ok(lines.join("\n") + "\n")
}

fn failure(line: Int, message: String) -> LedgerError {
    LedgerError { line: line, message: message }
}

fn valid_name(text: String) -> Bool {
    let cs = text.chars()
    cs.len() >= 1 && cs.len() <= 10 && is_lower(c: cs[0]) && cs.all(fn(c) => is_lower(c: c) || c.is_digit())
}

fn is_lower(c: Char) -> Bool {
    c >= 'a' && c <= 'z'
}

fn all_digits(text: String) -> Bool {
    !text.is_empty() && text.chars().all(fn(c) => c.is_digit())
}

fn valid_date(text: String) -> Bool {
    if text.len() != 10 {
        return false
    }
    let cs = text.chars()
    if cs[4] != '-' || cs[7] != '-' {
        return false
    }
    if !all_digits(text: text.slice(start: 0, end: 4)) || !all_digits(text: text.slice(start: 5, end: 7)) || !all_digits(text: text.slice(start: 8, end: 10)) {
        return false
    }
    let year = text.slice(start: 0, end: 4).parse_int().unwrap_or(0)
    let month = text.slice(start: 5, end: 7).parse_int().unwrap_or(0)
    let day = text.slice(start: 8, end: 10).parse_int().unwrap_or(0)
    year >= 1 && month >= 1 && month <= 12 && day >= 1 && day <= days_in(year: year, month: month)
}

fn days_in(year: Int, month: Int) -> Int {
    match month {
        2 => if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) { 29 } else { 28 },
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

fn check_member(name: String, present: List[String], members: List[String]) -> Result[(), String] {
    if present.contains(name) {
        return Ok(())
    }
    if members.contains(name) {
        return Err("member \"${name}\" has left")
    }
    Err("unknown member \"${name}\"")
}

fn paid_of(ledger: Ledger, member: String) -> Int {
    ledger.expenses.filter(fn(e) => e.payer == member).map(fn(e) => e.converted).sum()
}

fn share_of(ledger: Ledger, member: String) -> Int {
    ledger.expenses.map(fn(e) => e.shares.filter(fn(s) => s.0 == member).map(fn(s) => s.1).sum()).sum()
}

fn amount_reason(error: AmountError) -> String {
    match error {
        AmountError.Malformed => "not a number",
        AmountError.Grouping => "misplaced thousands separator",
        AmountError.LeadingZero => "leading zero",
        AmountError.TooManyDecimals(allowed) => "at most ${allowed} decimals",
        AmountError.TooLarge => "more than 9 digits before the decimal point",
    }
}

fn expense_of(
    n: Int,
    line: String,
    members: List[String],
    present: List[String],
    last: String,
    rates: Map[String, Int],
    settlement: String,
) -> Result[Expense, LedgerError] {
    let parts = line.split("|")
    if parts.len() < 5 {
        return Err(failure(line: n, message: "expected 5 fields, found ${parts.len()}"))
    }
    let date = parts[0].trim()
    let payer = parts[1].trim()
    let amount_field = parts[2].trim()
    let sharing = parts[3].trim()
    let description = parts.skip(4).join("|").trim()
    if !valid_date(text: date) {
        return Err(failure(line: n, message: "invalid date \"${date}\""))
    }
    if last != "" && date < last {
        return Err(failure(line: n, message: "date ${date} is before ${last}"))
    }
    check_member(name: payer, present: present, members: members)
        .map_err(fn(m) => failure(line: n, message: m))?
    let fields = amount_field.split_whitespace()
    if fields.len() != 2 {
        return Err(failure(line: n, message: "invalid amount field \"${amount_field}\""))
    }
    let code = fields[1]
    let dec = match decimals_of(code: code) {
        Some(d) => d,
        None => return Err(failure(line: n, message: "unknown currency \"${code}\"")),
    }
    let amount = match parse_amount(text: fields[0], decimals: dec) {
        Ok(v) => v,
        Err(e) => return Err(failure(line: n, message: "invalid amount \"${fields[0]}\": ${amount_reason(error: e)}")),
    }
    if amount == 0 {
        return Err(failure(line: n, message: "amount must not be zero"))
    }
    let settle_dec = decimals_of(code: settlement).unwrap_or(2)
    var converted = amount
    if code != settlement {
        let rate = match rates.get(code) {
            Some(r) => r,
            None => return Err(failure(line: n, message: "no rate for ${code}")),
        }
        converted = convert(minor: amount, from_decimals: dec, to_decimals: settle_dec, rate: rate)
    }
    let weights = parse_sharing(
        text: sharing,
        amount: amount,
        dec: dec,
        code: code,
        present: present,
        members: members,
    ).map_err(fn(m) => failure(line: n, message: m))?
    let shares = split_amount(amount: converted, weights: weights)
    Ok(Expense {
        line: n,
        date: date,
        payer: payer,
        amount: amount,
        currency: code,
        converted: converted,
        shares: shares,
        description: description,
    })
}

fn whole_weight(text: String) -> Option[Int] {
    if text.len() > 6 || !all_digits(text: text) {
        return None
    }
    let n = text.parse_int()?
    if n > 0 { Some(n) } else { None }
}

fn percent_hundredths(text: String) -> Option[Int] {
    let parts = text.split(".")
    if parts.len() > 2 {
        return None
    }
    let whole = parts[0]
    if whole.len() < 1 || whole.len() > 3 || !all_digits(text: whole) {
        return None
    }
    var hundredths = whole.parse_int()? * 100
    if parts.len() == 2 {
        let frac = parts[1]
        if frac.len() < 1 || frac.len() > 2 || !all_digits(text: frac) {
            return None
        }
        let f = frac.parse_int()?
        let add = if frac.len() == 1 { f * 10 } else { f }
        hundredths += add
    }
    if hundredths > 0 && hundredths <= 10000 { Some(hundredths) } else { None }
}

fn parse_sharing(
    text: String,
    amount: Int,
    dec: Int,
    code: String,
    present: List[String],
    members: List[String],
) -> Result[List[(String, Int)], String] {
    let words = text.split_whitespace()
    let mode = if words.is_empty() { "" } else { words[0] }
    let items = words.skip(1)
    if mode == "equal" {
        var out: List[(String, Int)] = []
        if items.is_empty() {
            for name in members {
                if present.contains(name) {
                    out.push((name, 1))
                }
            }
            return Ok(out)
        }
        for name in items {
            check_member(name: name, present: present, members: members)?
            if out.any(fn(p) => p.0 == name) {
                return Err("duplicate participant \"${name}\"")
            }
            out.push((name, 1))
        }
        return Ok(out)
    }
    if mode != "weights" && mode != "percent" && mode != "exact" {
        return Err("unknown split mode \"${mode}\"")
    }
    if items.is_empty() {
        return Err("no participants")
    }
    var out: List[(String, Int)] = []
    for item in items {
        let at = match item.index_of(":") {
            Some(i) => i,
            None => return Err("invalid share \"${item}\""),
        }
        let name = item.slice(start: 0, end: at)
        let value = item.slice(start: at + 1, end: item.len())
        check_member(name: name, present: present, members: members)?
        if out.any(fn(p) => p.0 == name) {
            return Err("duplicate participant \"${name}\"")
        }
        let weight = match mode {
            "weights" => match whole_weight(text: value) {
                Some(w) => w,
                None => return Err("invalid share \"${item}\""),
            },
            "percent" => match percent_hundredths(text: value) {
                Some(w) => w,
                None => return Err("invalid share \"${item}\""),
            },
            _ => match parse_amount(text: value, decimals: dec) {
                Ok(v) => if v != 0 && ((v > 0) == (amount > 0)) { v.abs() } else { return Err("invalid share \"${item}\"") },
                Err(_) => return Err("invalid share \"${item}\""),
            },
        }
        out.push((name, weight))
    }
    let total = out.map(fn(p) => p.1).sum()
    if mode == "percent" && total != 10000 {
        return Err("percentages add up to ${format_amount(minor: total, decimals: 2)}, not 100")
    }
    if mode == "exact" && total != amount.abs() {
        let signed = if amount < 0 { -total } else { total }
        return Err(
            "exact shares add up to ${format_amount(minor: signed, decimals: dec)} ${code}, not ${format_amount(minor: amount, decimals: dec)} ${code}",
        )
    }
    Ok(out)
}
```
