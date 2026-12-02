```glass path=src/money.gls
/// The most digits an amount may have before the decimal point.
pub const MAX_DIGITS: Int = 12

/// The currency codes the ledger knows.
pub const CURRENCIES: List[String] = ["CAD", "CHF", "EUR", "GBP", "USD"]

/// An amount of money: cents in a currency.
pub struct Money {
    cents: Int,
    currency: String,
}

/// Whether `code` is one of the known currency codes (uppercase only).
pub fn known_currency(code: String) -> Bool {
    CURRENCIES.contains(code)
}

/// Parses an amount such as "12.50", "-3", "0.7" or "1000" into cents.
/// An amount is an optional `-`, 1 to MAX_DIGITS digits, and optionally a `.` followed by one
/// or two digits. Anything else ("+5", "1.", ".5", "1.234", "1,000", "") gives None.
pub fn parse_amount(text: String) -> Option[Int] {
    let negative = text.starts_with("-")
    let body = if negative { text.slice(start: 1, end: text.len()) } else { text }
    let parts = body.split(".")
    if parts.len() > 2 {
        return None
    }
    let whole = parts[0]
    if whole.is_empty() || whole.len() > MAX_DIGITS || !all_digits(whole) {
        return None
    }
    var cents = whole.parse_int()? * 100
    if parts.len() == 2 {
        let fraction = parts[1]
        if fraction.is_empty() || fraction.len() > 2 || !all_digits(fraction) {
            return None
        }
        let digits = fraction.parse_int()?
        cents += if fraction.len() == 1 { digits * 10 } else { digits }
    }
    Some(if negative { -cents } else { cents })
}

/// Formats cents with thousands separators and two decimals: -123456 is "-1,234.56", 5 is "0.05".
pub fn format_amount(cents: Int) -> String {
    let sign = if cents < 0 { "-" } else { "" }
    let magnitude = cents.abs()
    let fraction = "${magnitude % 100}".pad_left(2, fill: '0')
    "${sign}${group_thousands("${magnitude / 100}")}.${fraction}"
}

fn all_digits(text: String) -> Bool {
    text.chars().all(fn(c) => c.is_digit())
}

fn group_thousands(digits: String) -> String {
    var out = ""
    let n = digits.len()
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (n - i) % 3 == 0 {
            out = out + ","
        }
        out = out + "${c}"
    }
    out
}
```

```glass path=src/errors.gls
use money.{format_amount}

/// What is wrong with a line of a journal.
pub enum Problem {
    BadDate(text: String),
    BadAmount(text: String),
    BadAccount(name: String),
    UnknownAccount(name: String),
    UnknownCurrency(currency: String),
    Duplicate(name: String),
    Unexpected(text: String),
    Orphan,
    TooFewPostings,
    TwoElided,
    MixedElision,
    Unbalanced(cents: Int, currency: String),
    OutOfOrder(date: String),
}

/// A problem and the line, counting from 1, where it was found. Problems with a whole
/// transaction are reported on the line of its header.
pub struct JournalError {
    line: Int,
    problem: Problem,
}

/// A message for people, such as "line 4: transaction is off by 1.00 USD".
pub fn explain(error: JournalError) -> String {
    let message = match error.problem {
        Problem.BadDate(text) => "invalid date `${text}`",
        Problem.BadAmount(text) => "invalid amount `${text}`",
        Problem.BadAccount(name) => "invalid account name `${name}`",
        Problem.UnknownAccount(name) => "unknown account `${name}`",
        Problem.UnknownCurrency(currency) => "unknown currency `${currency}`",
        Problem.Duplicate(name) => "account `${name}` is declared twice",
        Problem.Unexpected(text) => "unexpected line `${text}`",
        Problem.Orphan => "posting outside a transaction",
        Problem.TooFewPostings => "a transaction needs at least two postings",
        Problem.TwoElided => "only one posting may omit its amount",
        Problem.MixedElision => "can't infer an amount from more than one currency",
        Problem.Unbalanced(cents, currency) => {
            "transaction is off by ${format_amount(cents)} ${currency}"
        },
        Problem.OutOfOrder(date) => "date ${date} is earlier than the previous transaction",
    }
    "line ${error.line}: ${message}"
}
```

```glass path=src/journal.gls
use money.{Money}

/// One leg of a transaction: an amount moved into an account (negative: out of it).
pub struct Posting {
    account: String,
    amount: Money,
}

/// A dated transaction whose postings sum to zero in every currency. `line` is the line number
/// of its header.
pub struct Transaction {
    line: Int,
    date: String,
    description: String,
    postings: List[Posting],
}

/// A parsed journal: the declared accounts in declaration order and the transactions in file order.
pub struct Journal {
    accounts: List[String],
    transactions: List[Transaction],
}
```

```glass path=src/balancing.gls
use errors.{Problem}
use journal.{Posting}
use money.{Money}

/// A posting as written: its amount is None when the line leaves it out.
pub struct Draft {
    account: String,
    amount: Option[Money],
}

/// Checks a transaction's postings and fills in the one left without an amount.
/// A transaction needs at least two postings (TooFewPostings), at most one may omit its amount
/// (TwoElided). If one does, the others must be in one currency (MixedElision) and it gets their
/// negated sum. Without one, the amounts in each currency must sum to zero (Unbalanced).
pub fn complete(drafts: List[Draft]) -> Result[List[Posting], Problem] {
    if drafts.len() < 2 {
        return Err(Problem.TooFewPostings)
    }
    if drafts.filter(fn(d) => d.amount.is_none()).len() > 1 {
        return Err(Problem.TwoElided)
    }
    var amounts: List[Money] = []
    for d in drafts {
        match d.amount {
            Some(m) => amounts.push(m),
            None => {},
        }
    }
    let codes = amounts.map(fn(m) => m.currency).unique()
    if amounts.len() < drafts.len() {
        if codes.len() > 1 {
            return Err(Problem.MixedElision)
        }
        let code = codes[0]
        let sum = amounts.map(fn(m) => m.cents).sum()
        let fill = Money { cents: -sum, currency: code }
        return Ok(
            drafts.map(fn(d) => Posting { account: d.account, amount: d.amount.unwrap_or(fill) }),
        )
    }
    for code in codes {
        let sum = amounts.filter(fn(m) => m.currency == code).map(fn(m) => m.cents).sum()
        if sum != 0 {
            return Err(Problem.Unbalanced(cents: sum, currency: code))
        }
    }
    Ok(
        drafts.map(
            fn(d) => Posting {
                account: d.account,
                amount: d.amount.expect("every amount is present here"),
            },
        ),
    )
}
```

```glass path=src/lines.gls
use accounts.{valid_account}
use dates.{valid_date}
use errors.{Problem}
use money.{known_currency, parse_amount}

/// What one line of a journal says.
pub enum Line {
    /// Empty or only whitespace. Ends the current transaction.
    Blank,
    /// Starts with `;` after any indentation. Ignored.
    Comment,
    /// `account NAME`, not indented.
    Account(name: String),
    /// `currency CODE`, not indented: sets the default currency.
    Currency(code: String),
    /// `DATE DESCRIPTION`, not indented: a transaction starts.
    Header(date: String, description: String),
    /// An indented `ACCOUNT [AMOUNT [CODE]]`.
    Posting(account: String, cents: Option[Int], currency: Option[String]),
}

/// Classifies one line of a journal. Indented lines are postings, and other lines are
/// directives (`account`, `currency`) or transaction headers (anything starting with a digit).
pub fn classify(text: String) -> Result[Line, Problem] {
    let trimmed = text.trim()
    if trimmed.is_empty() {
        return Ok(Line.Blank)
    }
    if trimmed.starts_with(";") {
        return Ok(Line.Comment)
    }
    if text.starts_with(" ") || text.starts_with("\t") {
        return posting(trimmed)
    }
    let words = trimmed.split_whitespace()
    match words[0] {
        "account" => {
            if words.len() != 2 {
                return Err(Problem.Unexpected(text: trimmed))
            }
            if !valid_account(words[1]) {
                return Err(Problem.BadAccount(name: words[1]))
            }
            Ok(Line.Account(name: words[1]))
        },
        "currency" => {
            if words.len() != 2 {
                return Err(Problem.Unexpected(text: trimmed))
            }
            if !known_currency(words[1]) {
                return Err(Problem.UnknownCurrency(currency: words[1]))
            }
            Ok(Line.Currency(code: words[1]))
        },
        first if first.chars()[0].is_digit() => header(trimmed: trimmed, date: first),
        _ => Err(Problem.Unexpected(text: trimmed)),
    }
}

fn header(trimmed: String, date: String) -> Result[Line, Problem] {
    if !valid_date(date) {
        return Err(Problem.BadDate(text: date))
    }
    let description = trimmed.slice(start: date.len(), end: trimmed.len()).trim()
    Ok(Line.Header(date: date, description: description))
}

fn posting(trimmed: String) -> Result[Line, Problem] {
    let words = trimmed.split_whitespace()
    if words.len() > 3 {
        return Err(Problem.Unexpected(text: trimmed))
    }
    let account = words[0]
    if !valid_account(account) {
        return Err(Problem.BadAccount(name: account))
    }
    if words.len() == 1 {
        return Ok(Line.Posting(account: account, cents: None, currency: None))
    }
    let cents = parse_amount(words[1]).ok_or(Problem.BadAmount(text: words[1]))?
    if words.len() == 2 {
        return Ok(Line.Posting(account: account, cents: Some(cents), currency: None))
    }
    let code = words[2]
    if !known_currency(code) {
        return Err(Problem.UnknownCurrency(currency: code))
    }
    Ok(Line.Posting(account: account, cents: Some(cents), currency: Some(code)))
}
```

```glass path=src/parser.gls
use balancing.{Draft, complete}
use errors.{JournalError, Problem}
use journal.{Journal, Transaction}
use lines.{Line, classify}
use money.{Money}

/// Parses a journal. Accounts must be declared before a posting names them, transactions must
/// be in date order, and each transaction is checked with `complete` when it ends: at a blank
/// line, the next directive or header, or the end of the text. The first error found is returned.
pub fn parse_journal(text: String) -> Result[Journal, JournalError] {
    var builder = Builder {}
    for (i, raw) in text.lines().enumerate() {
        let number = i + 1
        let line = classify(raw).map_err(fn(p) => JournalError { line: number, problem: p })?
        builder.take(line, number: number)?
    }
    builder.finish()?
    Ok(Journal { accounts: builder.accounts, transactions: builder.transactions })
}

/// The state of a parse: what has been read so far, and the transaction being read.
struct Builder {
    accounts: List[String] = [],
    transactions: List[Transaction] = [],
    open: Option[Transaction] = None,
    drafts: List[Draft] = [],
    last_date: String = "",
    default_currency: String = "USD",
}

impl Builder {
    /// Handles the line numbered `number`.
    fn take(var self, line: Line, number: Int) -> Result[(), JournalError] {
        let fail = fn(problem: Problem) => JournalError { line: number, problem: problem }
        match line {
            Line.Comment => {},
            Line.Blank => self.finish()?,
            Line.Account(name) => {
                self.finish()?
                if self.accounts.contains(name) {
                    return Err(fail(Problem.Duplicate(name: name)))
                }
                self.accounts.push(name)
            },
            Line.Currency(code) => {
                self.finish()?
                self.default_currency = code
            },
            Line.Header(date, description) => {
                self.finish()?
                if date < self.last_date {
                    return Err(fail(Problem.OutOfOrder(date: date)))
                }
                self.last_date = date
                self.open = Some(
                    Transaction {
                        line: number,
                        date: date,
                        description: description,
                        postings: [],
                    },
                )
            },
            Line.Posting(account, cents, currency) => {
                if self.open.is_none() {
                    return Err(fail(Problem.Orphan))
                }
                if !self.accounts.contains(account) {
                    return Err(fail(Problem.UnknownAccount(name: account)))
                }
                let code = currency.unwrap_or(self.default_currency)
                let amount: Option[Money] = match cents {
                    Some(c) => Some(Money { cents: c, currency: code }),
                    None => None,
                }
                self.drafts.push(Draft { account: account, amount: amount })
            },
        }
        Ok(())
    }

    /// Checks and stores the open transaction, if there is one.
    fn finish(var self) -> Result[(), JournalError] {
        match self.open {
            Some(t) => {
                let postings = complete(self.drafts)
                    .map_err(fn(p) => JournalError { line: t.line, problem: p })?
                var done = t
                done.postings = postings
                self.transactions.push(done)
            },
            None => {},
        }
        self.open = None
        self.drafts = []
        Ok(())
    }
}
```

```glass path=src/ledger.gls
use accounts.{lineage}
use journal.{Journal}

/// The balance in cents of every declared account, per currency, in declaration order. A currency
/// appears for every currency the account has a posting in; unused accounts map to an empty map.
pub fn balances(journal: Journal) -> Map[String, Map[String, Int]] {
    var out: Map[String, Map[String, Int]] = [:]
    for name in journal.accounts {
        out[name] = [:]
    }
    for t in journal.transactions {
        for p in t.postings {
            out[p.account].update(key: p.amount.currency, default: 0, fn(n) => n + p.amount.cents)
        }
    }
    out
}

/// The balances with every ancestor account added: each account in `balances` and each of its
/// ancestors maps to the per-currency sums of its own balances and those of all accounts below it.
pub fn rollup(balances: Map[String, Map[String, Int]]) -> Map[String, Map[String, Int]] {
    var out: Map[String, Map[String, Int]] = [:]
    for e in balances.entries() {
        for name in lineage(e.key) {
            if !out.contains_key(name) {
                out[name] = [:]
            }
            for c in e.value.entries() {
                out[name].update(key: c.key, default: 0, fn(n) => n + c.value)
            }
        }
    }
    out
}
```

```glass path=src/report.gls
use accounts.{depth, leaf, tree_key, within}
use journal.{Journal}
use ledger.{balances, rollup}
use money.{format_amount}

/// Width of the account column in the balance report.
pub const NAME_WIDTH: Int = 28

/// Width of the amount column in the balance report.
pub const AMOUNT_WIDTH: Int = 14

/// The balances of `root` and every account below it, or of all accounts when `root` is "".
///
/// Each account gets one row per currency whose rolled-up balance isn't zero (in order of code),
/// ordered so each account follows its parent: the leaf name indented two spaces per level and
/// padded to NAME_WIDTH on the first row only, then the amount right-aligned in AMOUNT_WIDTH and
/// the code. Then a line of dashes, and one `Total` row per currency of the total. "no postings"
/// when no posting is to a selected account.
pub fn balance_report(journal: Journal, root: String) -> String {
    let posted = journal.transactions.any(
        fn(t) => t.postings.any(fn(p) => selected(name: p.account, root: root)),
    )
    if !posted {
        return "no postings"
    }
    let totals = rollup(balances(journal))
    let names = totals.keys().filter(fn(n) => selected(name: n, root: root)).sorted_by(tree_key)
    var rows: List[String] = []
    for name in names {
        let by_currency = totals[name]
        let codes = by_currency.keys().filter(fn(c) => by_currency[c] != 0).sorted()
        for (i, code) in codes.enumerate() {
            let label = if i == 0 { "  ".repeat(depth(name)) + leaf(name) } else { "" }
            rows.push(row(label: label, cents: by_currency[code], currency: code))
        }
    }
    rows.push("-".repeat(NAME_WIDTH + AMOUNT_WIDTH))
    var total: Map[String, Int] = [:]
    if root == "" {
        for name in names {
            if depth(name) == 0 {
                for e in totals[name].entries() {
                    total.update(key: e.key, default: 0, fn(n) => n + e.value)
                }
            }
        }
    } else {
        total = totals[root]
    }
    for (i, code) in total.keys().sorted().enumerate() {
        let label = if i == 0 { "Total" } else { "" }
        rows.push(row(label: label, cents: total[code], currency: code))
    }
    rows.join("\n")
}

/// Every posting to `account` or an account below it, in journal order: the date, the
/// description and the posting's account (each cut to 20 characters by `fit`), the amount and
/// the running balance in that posting's currency, each right-aligned in 12 characters and
/// followed by the currency code. "no postings" when there are none.
pub fn register_report(journal: Journal, account: String) -> String {
    var rows: List[String] = []
    var running: Map[String, Int] = [:]
    for t in journal.transactions {
        for p in t.postings {
            if within(name: p.account, root: account) {
                let code = p.amount.currency
                running.update(key: code, default: 0, fn(n) => n + p.amount.cents)
                let amount = format_amount(p.amount.cents).pad_left(12) + " ${code}"
                let balance = format_amount(running[code]).pad_left(12) + " ${code}"
                let what = "${fit(t.description, width: 20)}  ${fit(p.account, width: 20)}"
                rows.push("${t.date}  ${what}${amount}${balance}")
            }
        }
    }
    if rows.is_empty() {
        return "no postings"
    }
    rows.join("\n")
}

fn selected(name: String, root: String) -> Bool {
    root == "" || within(name: name, root: root)
}

fn row(label: String, cents: Int, currency: String) -> String {
    label.pad_right(NAME_WIDTH) + format_amount(cents).pad_left(AMOUNT_WIDTH) + " ${currency}"
}

/// `text` padded to `width`, or cut to `width - 2` characters and ".." when it is longer.
fn fit(text: String, width: Int) -> String {
    if text.len() > width {
        return text.slice(start: 0, end: width - 2) + ".."
    }
    text.pad_right(width)
}
```
