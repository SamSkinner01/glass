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

fn pow10(n: Int) -> Int {
    var r = 1
    var i = 0
    while i < n {
        r *= 10
        i += 1
    }
    r
}

fn all_digits(text: String) -> Bool {
    text.chars().all(fn(c) => c.is_digit())
}

/// Parses an amount with at most `decimals` decimals into minor units.
pub fn parse_amount(text: String, decimals: Int) -> Result[Int, AmountError] {
    let cs = text.chars()
    var negative = false
    var body = text
    if !cs.is_empty() && (cs[0] == '+' || cs[0] == '-') {
        negative = cs[0] == '-'
        body = text.slice(start: 1, end: text.len())
    }
    let chars = body.chars()
    if chars.is_empty() || !chars.all(fn(c) => c.is_digit() || c == ',' || c == '.') {
        return Err(AmountError.Malformed)
    }
    let dots = chars.filter(fn(c) => c == '.').len()
    if dots > 1 {
        return Err(AmountError.Malformed)
    }
    var int_text = body
    var frac_text = ""
    if dots == 1 {
        let at = body.index_of(".").expect("a dot is present")
        int_text = body.slice(start: 0, end: at)
        frac_text = body.slice(start: at + 1, end: body.len())
        if int_text.is_empty() || frac_text.is_empty() || frac_text.contains(",") {
            return Err(AmountError.Malformed)
        }
    }
    if int_text.is_empty() {
        return Err(AmountError.Malformed)
    }
    if int_text.contains(",") {
        let groups = int_text.split(",")
        let first_ok = groups[0].len() >= 1 && groups[0].len() <= 3
        let ok = first_ok && groups.skip(1).all(fn(g) => g.len() == 3)
        if !ok {
            return Err(AmountError.Grouping)
        }
    }
    let digits = int_text.replace(old: ",", new: "")
    if digits.len() > 1 && digits.starts_with("0") {
        return Err(AmountError.LeadingZero)
    }
    if frac_text.len() > decimals {
        return Err(AmountError.TooManyDecimals(allowed: decimals))
    }
    if digits.len() > 9 {
        return Err(AmountError.TooLarge)
    }
    let whole = digits.parse_int().expect("digits only")
    var frac = 0
    if decimals > 0 {
        frac = frac_text.pad_right(decimals, fill: '0').parse_int().expect("digits only")
    }
    let magnitude = whole * pow10(decimals) + frac
    if negative {
        return Ok(0 - magnitude)
    }
    Ok(magnitude)
}

/// Formats minor units with thousands separators and exactly `decimals` decimals.
pub fn format_amount(minor: Int, decimals: Int) -> String {
    let sign = if minor < 0 { "-" } else { "" }
    let mag = minor.abs()
    let scale = pow10(decimals)
    let digits = "${mag / scale}".chars()
    var whole = ""
    for (i, c) in digits.enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            whole = whole + ","
        }
        whole = whole + "${c}"
    }
    if decimals > 0 {
        let frac = "${mag % scale}".pad_left(decimals, fill: '0')
        return "${sign}${whole}.${frac}"
    }
    "${sign}${whole}"
}

/// Parses an exchange rate such as "1.0843" into millionths; None if it isn't valid.
pub fn parse_rate(text: String) -> Option[Int] {
    let parts = text.split(".")
    if parts.len() > 2 {
        return None
    }
    let int_part = parts[0]
    if int_part.len() < 1 || int_part.len() > 4 || !all_digits(int_part) {
        return None
    }
    var frac = 0
    if parts.len() == 2 {
        let f = parts[1]
        if f.len() < 1 || f.len() > 6 || !all_digits(f) {
            return None
        }
        frac = f.pad_right(6, fill: '0').parse_int()?
    }
    let value = int_part.parse_int()? * 1000000 + frac
    if value == 0 {
        return None
    }
    Some(value)
}

/// Converts `minor` units at `rate` millionths into target minor units, rounding half to even.
pub fn convert(minor: Int, from_decimals: Int, to_decimals: Int, rate: Int) -> Int {
    let num = minor.abs() * rate * pow10(to_decimals)
    let den = pow10(from_decimals + 6)
    var q = num / den
    let r = num % den
    let twice = 2 * r
    if twice > den {
        q += 1
    } else if twice == den {
        if q % 2 == 1 {
            q += 1
        }
    }
    if minor < 0 {
        return 0 - q
    }
    q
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

struct Ctx {
    ever: List[String],
    current: List[String],
    rates: Map[String, Int],
    settlement: String,
    last_date: String,
}

fn located(line: Int, message: String) -> LedgerError {
    LedgerError { line: line, message: message }
}

fn all_digits(text: String) -> Bool {
    text.chars().all(fn(c) => c.is_digit())
}

fn is_lower_ascii(c: Char) -> Bool {
    c >= 'a' && c <= 'z'
}

fn valid_name(name: String) -> Bool {
    let cs = name.chars()
    if cs.is_empty() || cs.len() > 10 || !is_lower_ascii(cs[0]) {
        return false
    }
    cs.all(fn(c) => is_lower_ascii(c) || c.is_digit())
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

fn valid_date(text: String) -> Bool {
    let cs = text.chars()
    if cs.len() != 10 || cs[4] != '-' || cs[7] != '-' {
        return false
    }
    for (i, c) in cs.enumerate() {
        if i != 4 && i != 7 && !c.is_digit() {
            return false
        }
    }
    let year = text.slice(start: 0, end: 4).parse_int().unwrap_or(0)
    let month = text.slice(start: 5, end: 7).parse_int().unwrap_or(0)
    let day = text.slice(start: 8, end: 10).parse_int().unwrap_or(0)
    if year < 1 || month < 1 || month > 12 || day < 1 {
        return false
    }
    day <= days_in_month(year: year, month: month)
}

fn check_member(ctx: Ctx, name: String) -> Result[(), String] {
    if ctx.current.contains(name) {
        return Ok(())
    }
    if ctx.ever.contains(name) {
        return Err("member \"${name}\" has left")
    }
    Err("unknown member \"${name}\"")
}

fn current_in_order(ctx: Ctx) -> List[String] {
    ctx.ever.filter(fn(m) => ctx.current.contains(m))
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

/// Splits `amount` among the named weights by the largest-remainder method.
pub fn split_amount(amount: Int, weights: List[(String, Int)]) -> List[(String, Int)] {
    let mag = amount.abs()
    let total = weights.map(fn(w) => w.1).sum()
    let rows = weights.map(fn(w) => (w.0, mag * w.1 / total, mag * w.1 % total))
    let given = rows.map(fn(r) => r.1).sum()
    let leftover = mag - given
    let order = rows.sorted_by(fn(r) => (0 - r.2, r.0))
    let winners = order.take(leftover).map(fn(r) => r.0)
    rows.map(fn(r) => {
        let extra = if winners.contains(r.0) { 1 } else { 0 }
        let v = r.1 + extra
        let signed = if amount < 0 { 0 - v } else { v }
        (r.0, signed)
    })
}

fn read_members(words: List[String]) -> Result[List[String], String] {
    if words[0] != "members" {
        return Err("expected a members line")
    }
    if words.len() == 1 {
        return Err("no members")
    }
    var names: List[String] = []
    for name in words.skip(1) {
        if !valid_name(name) {
            return Err("invalid name \"${name}\"")
        }
        if names.contains(name) {
            return Err("duplicate member \"${name}\"")
        }
        names.push(name)
    }
    Ok(names)
}

fn read_join(ctx: Ctx, words: List[String], trimmed: String) -> Result[Ctx, String] {
    if words.len() != 2 {
        return Err("invalid join line \"${trimmed}\"")
    }
    let name = words[1]
    if !valid_name(name) {
        return Err("invalid name \"${name}\"")
    }
    if ctx.current.contains(name) {
        return Err("duplicate member \"${name}\"")
    }
    var next = ctx
    next.current.push(name)
    if !next.ever.contains(name) {
        next.ever.push(name)
    }
    Ok(next)
}

fn read_leave(ctx: Ctx, words: List[String], trimmed: String) -> Result[Ctx, String] {
    if words.len() != 2 {
        return Err("invalid leave line \"${trimmed}\"")
    }
    let name = words[1]
    check_member(ctx, name: name)?
    if ctx.current.len() == 1 {
        return Err("no members")
    }
    var next = ctx
    next.current = ctx.current.filter(fn(m) => m != name)
    Ok(next)
}

fn read_rate(ctx: Ctx, words: List[String], trimmed: String) -> Result[Ctx, String] {
    if words.len() != 3 {
        return Err("invalid rate line \"${trimmed}\"")
    }
    let code = words[1]
    if decimals_of(code).is_none() {
        return Err("unknown currency \"${code}\"")
    }
    let rate = parse_rate(words[2]).ok_or("invalid rate \"${words[2]}\" for ${code}")?
    var next = ctx
    if code != ctx.settlement {
        next.rates[code] = rate
    }
    Ok(next)
}

fn share_weight(mode: String, value: String, amount: Int, decimals: Int) -> Option[Int] {
    if mode == "weights" {
        if value.len() < 1 || value.len() > 6 || !all_digits(value) {
            return None
        }
        let n = value.parse_int()?
        if n == 0 {
            return None
        }
        return Some(n)
    }
    if mode == "percent" {
        let parts = value.split(".")
        if parts.len() > 2 {
            return None
        }
        let ip = parts[0]
        if ip.len() < 1 || ip.len() > 3 || !all_digits(ip) {
            return None
        }
        var hundredths = ip.parse_int()? * 100
        if parts.len() == 2 {
            let fp = parts[1]
            if fp.len() < 1 || fp.len() > 2 || !all_digits(fp) {
                return None
            }
            hundredths += fp.pad_right(2, fill: '0').parse_int()?
        }
        if hundredths < 1 || hundredths > 10000 {
            return None
        }
        return Some(hundredths)
    }
    let n = parse_amount(value, decimals: decimals).ok()?
    if n == 0 || (n < 0) != (amount < 0) {
        return None
    }
    Some(n.abs())
}

fn parse_sharing(
    ctx: Ctx,
    sharing: String,
    amount: Int,
    code: String,
    decimals: Int,
) -> Result[List[(String, Int)], String] {
    let sw = sharing.split_whitespace()
    let mode = if sw.is_empty() { "" } else { sw[0] }
    if mode != "equal" && mode != "weights" && mode != "percent" && mode != "exact" {
        return Err("unknown split mode \"${mode}\"")
    }
    let items = sw.skip(1)
    if mode != "equal" && items.is_empty() {
        return Err("no participants")
    }
    var result: List[(String, Int)] = []
    if mode == "equal" && items.is_empty() {
        for m in current_in_order(ctx) {
            result.push((m, 1))
        }
        return Ok(result)
    }
    for item in items {
        var name = item
        var value = ""
        if mode != "equal" {
            let colon = match item.index_of(":") {
                Some(k) => k,
                None => return Err("invalid share \"${item}\""),
            }
            name = item.slice(start: 0, end: colon)
            value = item.slice(start: colon + 1, end: item.len())
        }
        check_member(ctx, name: name)?
        if result.any(fn(p) => p.0 == name) {
            return Err("duplicate participant \"${name}\"")
        }
        var weight = 1
        if mode != "equal" {
            weight = share_weight(
                mode: mode,
                value: value,
                amount: amount,
                decimals: decimals,
            ).ok_or("invalid share \"${item}\"")?
        }
        result.push((name, weight))
    }
    let sum = result.map(fn(p) => p.1).sum()
    if mode == "percent" && sum != 10000 {
        return Err("percentages add up to ${format_amount(minor: sum, decimals: 2)}, not 100")
    }
    if mode == "exact" {
        let signed = if amount < 0 { 0 - sum } else { sum }
        if signed != amount {
            let got = format_amount(minor: signed, decimals: decimals)
            let want = format_amount(minor: amount, decimals: decimals)
            return Err("exact shares add up to ${got} ${code}, not ${want} ${code}")
        }
    }
    Ok(result)
}

fn parse_expense(ctx: Ctx, line: Int, text: String) -> Result[Expense, String] {
    let parts = text.split("|")
    if parts.len() < 5 {
        return Err("expected 5 fields, found ${parts.len()}")
    }
    let date = parts[0].trim()
    let payer = parts[1].trim()
    let amount_field = parts[2].trim()
    let sharing = parts[3].trim()
    let description = parts.skip(4).join("|").trim()
    if !valid_date(date) {
        return Err("invalid date \"${date}\"")
    }
    if ctx.last_date != "" && date < ctx.last_date {
        return Err("date ${date} is before ${ctx.last_date}")
    }
    check_member(ctx, name: payer)?
    let aw = amount_field.split_whitespace()
    if aw.len() != 2 {
        return Err("invalid amount field \"${amount_field}\"")
    }
    let code = aw[1]
    let dec = decimals_of(code).ok_or("unknown currency \"${code}\"")?
    let amount = parse_amount(aw[0], decimals: dec)
        .map_err(fn(e) => "invalid amount \"${aw[0]}\": ${amount_reason(e)}")?
    if amount == 0 {
        return Err("amount must not be zero")
    }
    if code != ctx.settlement && !ctx.rates.contains_key(code) {
        return Err("no rate for ${code}")
    }
    let weights = parse_sharing(
        ctx: ctx,
        sharing: sharing,
        amount: amount,
        code: code,
        decimals: dec,
    )?
    let sdec = decimals_of(ctx.settlement).expect("settlement is known")
    var converted = amount
    if code != ctx.settlement {
        converted = convert(
            minor: amount,
            from_decimals: dec,
            to_decimals: sdec,
            rate: ctx.rates[code],
        )
    }
    let shares = split_amount(amount: converted, weights: weights)
    Ok(Expense {
        line,
        date,
        payer,
        amount,
        currency: code,
        converted,
        shares,
        description,
    })
}

/// Reads, converts and shares every expense of the ledger.
pub fn parse_ledger(
    text: String,
    rates: Map[String, String],
    settlement: String,
) -> Result[Ledger, LedgerError] {
    if decimals_of(settlement).is_none() {
        return Err(located(line: 0, message: "unknown currency \"${settlement}\""))
    }
    var parsed: Map[String, Int] = [:]
    for e in rates.entries() {
        if decimals_of(e.key).is_none() {
            return Err(located(line: 0, message: "unknown currency \"${e.key}\""))
        }
        let rate = match parse_rate(e.value) {
            Some(r) => r,
            None => return Err(located(line: 0, message: "invalid rate \"${e.value}\" for ${e.key}")),
        }
        parsed[e.key] = rate
    }
    var ctx = Ctx { ever: [], current: [], rates: parsed, settlement: settlement, last_date: "" }
    var expenses: List[Expense] = []
    var started = false
    for (i, raw) in text.split("\n").enumerate() {
        let line = i + 1
        let trimmed = raw.trim()
        if trimmed.is_empty() || trimmed.starts_with("#") {
            continue
        }
        let words = trimmed.split_whitespace()
        if !started {
            started = true
            let names = read_members(words).map_err(fn(m) => located(line: line, message: m))?
            ctx.ever = names
            ctx.current = names
            continue
        }
        let verb = words[0]
        if verb == "rate" {
            ctx = read_rate(ctx, words: words, trimmed: trimmed)
                .map_err(fn(m) => located(line: line, message: m))?
        } else if verb == "join" {
            ctx = read_join(ctx, words: words, trimmed: trimmed)
                .map_err(fn(m) => located(line: line, message: m))?
        } else if verb == "leave" {
            ctx = read_leave(ctx, words: words, trimmed: trimmed)
                .map_err(fn(m) => located(line: line, message: m))?
        } else {
            let expense = parse_expense(ctx, line: line, text: trimmed)
                .map_err(fn(m) => located(line: line, message: m))?
            ctx.last_date = expense.date
            expenses.push(expense)
        }
    }
    if !started {
        return Err(located(line: 0, message: "missing members line"))
    }
    Ok(Ledger { members: ctx.ever, settlement: settlement, expenses: expenses })
}

fn paid_by(ledger: Ledger, member: String) -> Int {
    ledger.expenses.filter(fn(e) => e.payer == member).map(fn(e) => e.converted).sum()
}

fn share_of(ledger: Ledger, member: String) -> Int {
    ledger.expenses
        .map(fn(e) => e.shares.filter(fn(s) => s.0 == member).map(fn(s) => s.1).sum())
        .sum()
}

/// Each member's balance in settlement minor units, in the order of members.
pub fn balances(ledger: Ledger) -> List[(String, Int)] {
    ledger.members.map(fn(m) => (m, paid_by(ledger, member: m) - share_of(ledger, member: m)))
}

/// The transfers that bring every balance to zero: exact matches first, then the greedy rule.
pub fn settle(balances: List[(String, Int)]) -> List[Transfer] {
    var bal = balances
    var out: List[Transfer] = []
    while true {
        let debtors = bal.filter(fn(b) => b.1 < 0)
        if debtors.is_empty() {
            break
        }
        let creditors = bal.filter(fn(b) => b.1 > 0)
        let matched = debtors.filter(fn(d) => creditors.any(fn(c) => c.1 == 0 - d.1))
        let (debtor, creditor) = if !matched.is_empty() {
            let d = matched.sorted_by(fn(b) => (b.1, b.0)).first().expect("a match exists")
            let c = creditors
                .filter(fn(x) => x.1 == 0 - d.1)
                .sorted_by(fn(b) => b.0)
                .first()
                .expect("a creditor exists")
            (d, c)
        } else {
            let d = debtors.sorted_by(fn(b) => (b.1, b.0)).first().expect("a debtor exists")
            let c = creditors
                .sorted_by(fn(b) => (0 - b.1, b.0))
                .first()
                .expect("a creditor exists")
            (d, c)
        }
        let pay = (0 - debtor.1).min(creditor.1)
        out.push(Transfer { debtor: debtor.0, creditor: creditor.0, amount: pay })
        bal = bal.map(fn(b) => {
            if b.0 == debtor.0 {
                (b.0, b.1 + pay)
            } else if b.0 == creditor.0 {
                (b.0, b.1 - pay)
            } else {
                b
            }
        })
    }
    out
}

/// The expenses, balances and transfers of the ledger as text.
pub fn report(
    text: String,
    rates: Map[String, String],
    settlement: String,
) -> Result[String, LedgerError] {
    let ledger = parse_ledger(text: text, rates: rates, settlement: settlement)?
    let sdec = decimals_of(settlement).expect("settlement is known")
    var lines: List[String] = ["Expenses in ${settlement}"]
    for e in ledger.expenses {
        let dec = decimals_of(e.currency).expect("currency is known")
        let amount = format_amount(minor: e.amount, decimals: dec) + " " + e.currency
        let converted = format_amount(minor: e.converted, decimals: sdec)
        let desc = if e.description.len() > 24 {
            e.description.slice(start: 0, end: 21) + "..."
        } else {
            e.description
        }
        let payer = e.payer.pad_right(10)
        let row = "${e.date}  ${payer}  ${amount.pad_left(16)}  ${converted.pad_left(12)}  ${desc}"
        lines.push(row.trim_end())
    }
    let total = ledger.expenses.map(fn(e) => e.converted).sum()
    lines.push("Total".pad_right(42) + format_amount(minor: total, decimals: sdec).pad_left(12))
    lines.push("")
    lines.push("Balances in ${settlement}")
    lines.push(
        "member".pad_right(10) + "paid".pad_left(12) + "share".pad_left(12) + "balance".pad_left(12),
    )
    for m in ledger.members {
        let paid = paid_by(ledger, member: m)
        let share = share_of(ledger, member: m)
        let balance = paid - share
        let balance_text = format_amount(minor: balance, decimals: sdec)
        let signed = if balance > 0 { "+" + balance_text } else { balance_text }
        let paid_text = format_amount(minor: paid, decimals: sdec).pad_left(12)
        let share_text = format_amount(minor: share, decimals: sdec).pad_left(12)
        lines.push(m.pad_right(10) + paid_text + share_text + signed.pad_left(12))
    }
    lines.push("")
    lines.push("Transfers in ${settlement}")
    let transfers = settle(balances(ledger))
    if transfers.is_empty() {
        lines.push("nothing to settle")
    }
    for t in transfers {
        lines.push("${t.debtor} pays ${t.creditor} ${format_amount(minor: t.amount, decimals: sdec)}")
    }
    Ok(lines.join("\n") + "\n")
}
```
