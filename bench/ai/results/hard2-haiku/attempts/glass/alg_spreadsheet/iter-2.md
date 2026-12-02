```glass path=src/sheet.gls
/// A parsed formula.
pub enum Expr {
    /// A number literal in units of 0.0001: 2.5 is Num(units: 25000).
    Num(units: Int),
    /// A string literal, with "" already turned into ".
    Str(text: String),
    /// A cell reference, normalized: b07 is Ref(cell: "B7").
    Ref(cell: String),
    /// first:last, both corners normalized, in the order written.
    Range(first: String, last: String),
    /// Unary minus.
    Neg(operand: Expr),
    /// Postfix %.
    Percent(operand: Expr),
    /// op is one of + - * / ^ & = <> < <= > >=.
    Binary(op: String, left: Expr, right: Expr),
    /// name is upper-cased.
    Call(name: String, args: List[Expr]),
}

/// A value while a sheet is evaluated.
enum Val {
    Num(units: Int),
    Text(text: String),
    Error(code: String),
    Empty,
}

/// A token of a formula.
enum Tok {
    Number(units: Int),
    Str(text: String),
    Word(text: String),
    Sym(text: String),
}

const ALPHA: String = "ABCDEFGHIJKLMNOPQRSTUVWXYZ"

fn is_letter(c: Char) -> Bool {
    (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z')
}

fn all_digits(s: String) -> Bool {
    s.chars().all(fn(c) => c.is_digit())
}

fn join_chars(chars: List[Char]) -> String {
    chars.map(fn(c) => "${c}").join("")
}

fn pow10(k: Int) -> Int {
    var r = 1
    for _ in 0..k {
        r = r * 10
    }
    r
}

/// x / d rounded to a whole number, halves away from zero.
fn round_div(x: Int, d: Int) -> Int {
    let ax = x.abs()
    let ad = d.abs()
    var q = ax / ad
    if 2 * (ax % ad) >= ad {
        q += 1
    }
    if (x < 0) != (d < 0) { -q } else { q }
}

/// The units of the decimal with integer digits `int_digits` and fraction digits `frac_digits`,
/// rounded to 4 places, halves away from zero (the number is never negative here).
fn number_units(int_digits: String, frac_digits: String) -> Int {
    let whole = int_digits.parse_int().expect("digits")
    var kept = frac_digits.slice(start: 0, end: frac_digits.len().min(4))
    kept = kept + "0".repeat(4 - kept.len())
    var units = whole * 10000 + kept.parse_int().expect("digits")
    if frac_digits.len() > 4 && frac_digits.slice(start: 4, end: 5) >= "5" {
        units += 1
    }
    units
}

/// The number that text `text` is in the syntax of number cells: an optional `-`, digits, and an
/// optional `.` with digits. None for anything else.
fn number_syntax(text: String) -> Option[Int] {
    let neg = text.starts_with("-")
    let body = if neg { text.slice(start: 1, end: text.len()) } else { text }
    let parts = body.split(".")
    if parts.len() > 2 {
        return None
    }
    let whole = parts[0]
    if whole.is_empty() || !all_digits(whole) {
        return None
    }
    var frac = ""
    if parts.len() == 2 {
        frac = parts[1]
        if frac.is_empty() || !all_digits(frac) {
            return None
        }
    }
    let units = number_units(int_digits: whole, frac_digits: frac)
    Some(if neg { -units } else { units })
}

/// Splits a word into its letters and its digits, if it is letters followed by digits.
fn ref_split(word: String) -> Option[(String, String)] {
    let cs = word.chars()
    var k = 0
    while k < cs.len() && is_letter(cs[k]) {
        k += 1
    }
    if k == 0 || k == cs.len() {
        return None
    }
    let digits = word.slice(start: k, end: word.len())
    if !all_digits(digits) {
        return None
    }
    Some((word.slice(start: 0, end: k), digits))
}

fn strip_zeros(digits: String) -> String {
    var k = 0
    while k < digits.len() - 1 && digits.slice(start: k, end: k + 1) == "0" {
        k += 1
    }
    digits.slice(start: k, end: digits.len())
}

/// A reference word in normal form: upper-case letters, then the digits without leading zeros.
fn normalize(word: String) -> String {
    match ref_split(word) {
        Some((letters, digits)) => letters.to_upper() + strip_zeros(digits),
        None => word,
    }
}

/// The (column, row) of a normalized cell name, with A as column 0, if it is on the grid.
fn position(name: String) -> Option[(Int, Int)] {
    match ref_split(name) {
        Some((letters, digits)) => {
            if letters.len() != 1 {
                return None
            }
            match digits.parse_int() {
                Some(row) => {
                    if row >= 1 && row <= 99 {
                        Some((ALPHA.index_of(letters).expect("a letter"), row))
                    } else {
                        None
                    }
                },
                None => None,
            }
        },
        None => None,
    }
}

fn cell_name(col: Int, row: Int) -> String {
    ALPHA.slice(start: col, end: col + 1) + "${row}"
}

/// The corners (column, row, column, row) of a Ref or Range with valid references, in order.
fn rect_of(e: Expr) -> Option[(Int, Int, Int, Int)] {
    match e {
        Expr.Ref(cell) => match position(name: cell) {
            Some((c, r)) => Some((c, r, c, r)),
            None => None,
        },
        Expr.Range(first, last) => match (position(name: first), position(name: last)) {
            (Some((ca, ra)), Some((cb, rb))) => Some((ca.min(cb), ra.min(rb), ca.max(cb), ra.max(rb))),
            _ => None,
        },
        Expr.Num(..) | Expr.Str(..) | Expr.Neg(..) | Expr.Percent(..) | Expr.Binary(..) | Expr.Call(..) => None,
    }
}

/// Every cell of a rectangle, row by row from the top, left to right within a row.
fn rect_cells(r: (Int, Int, Int, Int)) -> List[String] {
    let (c1, r1, c2, r2) = r
    var out: List[String] = []
    for row in r1..(r2 + 1) {
        for col in c1..(c2 + 1) {
            out.push(cell_name(col: col, row: row))
        }
    }
    out
}

/// The cells of the sum area of SUMIF(range, criterion, sum_range), those inside the grid.
fn sum_area_cells(range: Expr, sum_range: Expr) -> List[String] {
    match (rect_of(e: range), rect_of(e: sum_range)) {
        (Some((c1, r1, c2, r2)), Some((sc, sr, _, _))) => {
            var out: List[String] = []
            for dr in 0..(r2 - r1 + 1) {
                for dc in 0..(c2 - c1 + 1) {
                    if sc + dc <= 25 && sr + dr <= 99 {
                        out.push(cell_name(col: sc + dc, row: sr + dr))
                    }
                }
            }
            out
        },
        _ => [],
    }
}

/// Tokenizes a formula's text, or None if a character or a token is malformed.
fn tokenize(text: String) -> Option[List[Tok]] {
    let cs = text.chars()
    var out: List[Tok] = []
    var i = 0
    while i < cs.len() {
        let c = cs[i]
        if c == ' ' || c == '\t' {
            i += 1
        } else if c.is_digit() {
            var j = i
            while j < cs.len() && cs[j].is_digit() {
                j += 1
            }
            let whole = join_chars(cs.slice(start: i, end: j))
            var frac = ""
            if j < cs.len() && cs[j] == '.' {
                var k = j + 1
                while k < cs.len() && cs[k].is_digit() {
                    k += 1
                }
                if k == j + 1 {
                    return None
                }
                frac = join_chars(cs.slice(start: j + 1, end: k))
                j = k
            }
            out.push(Tok.Number(units: number_units(int_digits: whole, frac_digits: frac)))
            i = j
        } else if c == '"' {
            var s = ""
            var j = i + 1
            var closed = false
            while j < cs.len() && !closed {
                if cs[j] == '"' {
                    if j + 1 < cs.len() && cs[j + 1] == '"' {
                        s = s + "\""
                        j += 2
                    } else {
                        closed = true
                        j += 1
                    }
                } else {
                    s = s + "${cs[j]}"
                    j += 1
                }
            }
            if !closed {
                return None
            }
            out.push(Tok.Str(text: s))
            i = j
        } else if is_letter(c) {
            var j = i
            while j < cs.len() && (is_letter(cs[j]) || cs[j].is_digit()) {
                j += 1
            }
            out.push(Tok.Word(text: join_chars(cs.slice(start: i, end: j))))
            i = j
        } else {
            let next = if i + 1 < cs.len() { "${cs[i + 1]}" } else { "" }
            let pair = "${c}${next}"
            if pair == "<>" || pair == "<=" || pair == ">=" {
                out.push(Tok.Sym(text: pair))
                i += 2
            } else if "+-*/^&=<>(),:%".chars().contains(c) {
                out.push(Tok.Sym(text: "${c}"))
                i += 1
            } else {
                return None
            }
        }
    }
    Some(out)
}

fn sym_at(toks: List[Tok], at: Int, text: String) -> Bool {
    match toks.get(at) {
        Some(Tok.Sym(text: t)) => t == text,
        _ => false,
    }
}

/// The operator at `at` if it is one of `ops`.
fn op_in(toks: List[Tok], at: Int, ops: List[String]) -> Option[String] {
    match toks.get(at) {
        Some(Tok.Sym(text: t)) => if ops.contains(t) { Some(t) } else { None },
        _ => None,
    }
}

/// Comparisons, the loosest level: left-grouping.
fn cmp_expr(toks: List[Tok], at: Int) -> Option[(Expr, Int)] {
    let (first, p0) = concat_expr(toks: toks, at: at)?
    var left = first
    var p = p0
    while true {
        match op_in(toks: toks, at: p, ops: ["=", "<>", "<", "<=", ">", ">="]) {
            Some(op) => {
                let (right, q) = concat_expr(toks: toks, at: p + 1)?
                left = Expr.Binary(op: op, left: left, right: right)
                p = q
            },
            None => break,
        }
    }
    Some((left, p))
}

fn concat_expr(toks: List[Tok], at: Int) -> Option[(Expr, Int)] {
    let (first, p0) = add_expr(toks: toks, at: at)?
    var left = first
    var p = p0
    while true {
        match op_in(toks: toks, at: p, ops: ["&"]) {
            Some(op) => {
                let (right, q) = add_expr(toks: toks, at: p + 1)?
                left = Expr.Binary(op: op, left: left, right: right)
                p = q
            },
            None => break,
        }
    }
    Some((left, p))
}

fn add_expr(toks: List[Tok], at: Int) -> Option[(Expr, Int)] {
    let (first, p0) = mul_expr(toks: toks, at: at)?
    var left = first
    var p = p0
    while true {
        match op_in(toks: toks, at: p, ops: ["+", "-"]) {
            Some(op) => {
                let (right, q) = mul_expr(toks: toks, at: p + 1)?
                left = Expr.Binary(op: op, left: left, right: right)
                p = q
            },
            None => break,
        }
    }
    Some((left, p))
}

fn mul_expr(toks: List[Tok], at: Int) -> Option[(Expr, Int)] {
    let (first, p0) = pow_expr(toks: toks, at: at)?
    var left = first
    var p = p0
    while true {
        match op_in(toks: toks, at: p, ops: ["*", "/"]) {
            Some(op) => {
                let (right, q) = pow_expr(toks: toks, at: p + 1)?
                left = Expr.Binary(op: op, left: left, right: right)
                p = q
            },
            None => break,
        }
    }
    Some((left, p))
}

/// `^` groups to the left, and its operands may end in `%`.
fn pow_expr(toks: List[Tok], at: Int) -> Option[(Expr, Int)] {
    let (first, p0) = pct_expr(toks: toks, at: at)?
    var left = first
    var p = p0
    while true {
        match op_in(toks: toks, at: p, ops: ["^"]) {
            Some(op) => {
                let (right, q) = pct_expr(toks: toks, at: p + 1)?
                left = Expr.Binary(op: op, left: left, right: right)
                p = q
            },
            None => break,
        }
    }
    Some((left, p))
}

/// A unary expression, then any number of postfix `%`.
fn pct_expr(toks: List[Tok], at: Int) -> Option[(Expr, Int)] {
    let (first, p0) = unary_expr(toks: toks, at: at)?
    var e = first
    var p = p0
    while sym_at(toks: toks, at: p, text: "%") {
        e = Expr.Percent(operand: e)
        p += 1
    }
    Some((e, p))
}

fn unary_expr(toks: List[Tok], at: Int) -> Option[(Expr, Int)] {
    if sym_at(toks: toks, at: at, text: "-") {
        let (operand, p) = unary_expr(toks: toks, at: at + 1)?
        return Some((Expr.Neg(operand: operand), p))
    }
    primary_expr(toks: toks, at: at)
}

fn primary_expr(toks: List[Tok], at: Int) -> Option[(Expr, Int)] {
    match toks.get(at) {
        Some(Tok.Number(units)) => Some((Expr.Num(units: units), at + 1)),
        Some(Tok.Str(text)) => Some((Expr.Str(text: text), at + 1)),
        Some(Tok.Word(text)) => word_expr(toks: toks, at: at, word: text),
        Some(Tok.Sym(text: t)) => {
            if t != "(" {
                return None
            }
            let (inner, p) = cmp_expr(toks: toks, at: at + 1)?
            if sym_at(toks: toks, at: p, text: ")") {
                Some((inner, p + 1))
            } else {
                None
            }
        },
        None => None,
    }
}

/// A call `NAME(args)`, or a reference or range starting with the word at `at`.
fn word_expr(toks: List[Tok], at: Int, word: String) -> Option[(Expr, Int)] {
    if sym_at(toks: toks, at: at + 1, text: "(") {
        let name = word.to_upper()
        if sym_at(toks: toks, at: at + 2, text: ")") {
            return Some((Expr.Call(name: name, args: []), at + 3))
        }
        var args: List[Expr] = []
        var p = at + 2
        while true {
            let (arg, q) = cmp_expr(toks: toks, at: p)?
            args.push(arg)
            if sym_at(toks: toks, at: q, text: ",") {
                p = q + 1
            } else if sym_at(toks: toks, at: q, text: ")") {
                return Some((Expr.Call(name: name, args: args), q + 1))
            } else {
                return None
            }
        }
        return None
    }
    if ref_split(word).is_none() {
        return None
    }
    let first = normalize(word)
    if sym_at(toks: toks, at: at + 1, text: ":") {
        match toks.get(at + 2) {
            Some(Tok.Word(text: other)) => {
                if ref_split(other).is_none() {
                    return None
                }
                Some((Expr.Range(first: first, last: normalize(other)), at + 3))
            },
            _ => None,
        }
    } else {
        Some((Expr.Ref(cell: first), at + 1))
    }
}

/// Parses a formula's text (everything after the leading `=`); None if it is malformed.
pub fn parse_formula(text: String) -> Option[Expr] {
    let toks = tokenize(text)?
    let (e, p) = cmp_expr(toks: toks, at: 0)?
    if p == toks.len() { Some(e) } else { None }
}

/// The display form of a number given in units of 0.0001.
pub fn format_number(units: Int) -> String {
    let a = units.abs()
    var s = "${a / 10000}"
    let frac = a % 10000
    if frac != 0 {
        let f = "${frac}".pad_left(width: 4, fill: '0')
        var end = f.len()
        while end > 0 && f.slice(start: end - 1, end: end) == "0" {
            end -= 1
        }
        s = s + "." + f.slice(start: 0, end: end)
    }
    if units < 0 { "-" + s } else { s }
}

fn is_error(v: Val) -> Bool {
    match v {
        Val.Error(..) => true,
        Val.Num(..) | Val.Text(..) | Val.Empty => false,
    }
}

/// A value as a number: an error stays, the empty value is 0, and a text must be a number.
fn to_number(v: Val) -> Val {
    match v {
        Val.Num(..) => v,
        Val.Empty => Val.Num(units: 0),
        Val.Text(text) => match number_syntax(text: text) {
            Some(units) => Val.Num(units: units),
            None => Val.Error(code: "#VALUE!"),
        },
        Val.Error(..) => v,
    }
}

/// A value as text, for `&`.
fn to_text(v: Val) -> String {
    match v {
        Val.Num(units) => format_number(units: units),
        Val.Text(text) => text,
        Val.Empty => "",
        Val.Error(code) => code,
    }
}

/// ASCII A to Z made lower case; other characters are unchanged.
fn ascii_lower(s: String) -> String {
    var out = ""
    for c in s.chars() {
        if c >= 'A' && c <= 'Z' {
            let shifted = Char.from_code(code: c.code() + 32).expect("an ASCII letter")
            out = out + "${shifted}"
        } else {
            out = out + "${c}"
        }
    }
    out
}

/// -1, 0 or 1: how two texts compare, ignoring the case of ASCII letters.
fn text_order(a: String, b: String) -> Int {
    let la = ascii_lower(s: a)
    let lb = ascii_lower(s: b)
    if la < lb {
        -1
    } else if la > lb {
        1
    } else {
        0
    }
}

/// -1, 0 or 1 for two values that are numbers or texts: numbers by value, texts by `text_order`,
/// and a number before every text.
fn order(x: Val, y: Val) -> Int {
    match (x, y) {
        (Val.Num(units: a), Val.Num(units: b)) => {
            if a < b { -1 } else if a > b { 1 } else { 0 }
        },
        (Val.Text(text: a), Val.Text(text: b)) => text_order(a: a, b: b),
        (Val.Num(..), _) => -1,
        _ => 1,
    }
}

/// The empty value of a comparison: "" next to a text, else 0.
fn fill_empty(v: Val, other: Val) -> Val {
    match v {
        Val.Empty => match other {
            Val.Text(..) => Val.Text(text: ""),
            Val.Num(..) | Val.Empty | Val.Error(..) => Val.Num(units: 0),
        },
        Val.Num(..) | Val.Text(..) | Val.Error(..) => v,
    }
}

/// A comparison operator on two values: 1 when it holds, else 0.
fn compare_vals(op: String, a: Val, b: Val) -> Val {
    let c = order(x: fill_empty(v: a, other: b), y: fill_empty(v: b, other: a))
    let holds = match op {
        "=" => c == 0,
        "<>" => c != 0,
        "<" => c < 0,
        "<=" => c <= 0,
        ">" => c > 0,
        _ => c >= 0,
    }
    Val.Num(units: if holds { 10000 } else { 0 })
}

/// `base` to the power `n` (negative too), multiplying as `*` does, then dividing as `/` does.
fn power_units(base: Int, n: Int) -> Val {
    let times = n.abs()
    var result = 10000
    for _ in 0..times {
        result = round_div(x: result * base, d: 10000)
    }
    if n >= 0 {
        Val.Num(units: result)
    } else if result == 0 {
        Val.Error(code: "#DIV/0!")
    } else {
        Val.Num(units: round_div(x: 100000000, d: result))
    }
}

fn power_of(x: Int, y: Int) -> Val {
    if y % 10000 != 0 {
        return Val.Error(code: "#VALUE!")
    }
    power_units(base: x, n: y / 10000)
}

/// + - * / ^ on two values, which are converted to numbers first.
fn arith(op: String, a: Val, b: Val) -> Val {
    let na = to_number(v: a)
    let nb = to_number(v: b)
    match (na, nb) {
        (Val.Num(units: x), Val.Num(units: y)) => match op {
            "+" => Val.Num(units: x + y),
            "-" => Val.Num(units: x - y),
            "*" => Val.Num(units: round_div(x: x * y, d: 10000)),
            "/" => if y == 0 {
                Val.Error(code: "#DIV/0!")
            } else {
                Val.Num(units: round_div(x: x * 10000, d: y))
            },
            _ => power_of(x: x, y: y),
        },
        (Val.Error(..), _) => na,
        _ => nb,
    }
}

/// A binary operator on two evaluated operands. An error operand is the result.
fn binary_val(op: String, a: Val, b: Val) -> Val {
    if is_error(v: a) {
        return a
    }
    if is_error(v: b) {
        return b
    }
    if op == "&" {
        return Val.Text(text: to_text(v: a) + to_text(v: b))
    }
    if ["=", "<>", "<", "<=", ">", ">="].contains(op) {
        return compare_vals(op: op, a: a, b: b)
    }
    arith(op: op, a: a, b: b)
}

/// The value of a reference: #REF! if it is invalid, else the cell's value (empty if none).
fn lookup(vals: Map[String, Val], cell: String) -> Val {
    if position(name: cell).is_none() {
        return Val.Error(code: "#REF!")
    }
    vals.get(cell).unwrap_or(Val.Empty)
}

/// The value of a formula. `vals` holds the values of the cells already known.
fn eval(e: Expr, vals: Map[String, Val]) -> Val {
    match e {
        Expr.Num(units: units) => Val.Num(units: units),
        Expr.Str(text: text) => Val.Text(text: text),
        Expr.Ref(cell: cell) => lookup(vals: vals, cell: cell),
        Expr.Range(first: _, last: _) => Val.Error(code: "#VALUE!"),
        Expr.Neg(operand: operand) => match to_number(v: eval(e: operand, vals: vals)) {
            Val.Num(units: units) => Val.Num(units: -units),
            other => other,
        },
        Expr.Percent(operand: operand) => match to_number(v: eval(e: operand, vals: vals)) {
            Val.Num(units: units) => Val.Num(units: round_div(x: units, d: 100)),
            other => other,
        },
        Expr.Binary(op: op, left: left, right: right) => {
            let a = eval(e: left, vals: vals)
            let b = eval(e: right, vals: vals)
            binary_val(op: op, a: a, b: b)
        },
        Expr.Call(name: name, args: args) => call_fn(name: name, args: args, vals: vals),
    }
}

/// The result of a function call: an unknown name, then a wrong argument count, then the function.
fn call_fn(name: String, args: List[Expr], vals: Map[String, Val]) -> Val {
    let arity_ok = match name {
        "SUM" | "MIN" | "MAX" | "COUNT" | "AVERAGE" => args.len() >= 1,
        "ROUND" | "COUNTIF" => args.len() == 2,
        "SUMIF" => args.len() == 2 || args.len() == 3,
        "IF" => args.len() == 3,
        _ => return Val.Error(code: "#NAME?"),
    }
    if !arity_ok {
        return Val.Error(code: "#VALUE!")
    }
    match name {
        "ROUND" => round_fn(args: args, vals: vals),
        "IF" => if_fn(args: args, vals: vals),
        "COUNTIF" => countif_fn(args: args, vals: vals),
        "SUMIF" => sumif_fn(args: args, vals: vals),
        _ => aggregate_fn(name: name, args: args, vals: vals),
    }
}

/// The error for a range argument that isn't a valid Ref or Range.
fn area_error(e: Expr) -> Val {
    match e {
        Expr.Ref(..) | Expr.Range(..) => Val.Error(code: "#REF!"),
        Expr.Num(..) | Expr.Str(..) | Expr.Neg(..) | Expr.Percent(..) | Expr.Binary(..) | Expr.Call(..) => {
            Val.Error(code: "#VALUE!")
        },
    }
}

/// The numbers and errors of SUM, MIN, MAX, COUNT and AVERAGE, in argument order.
fn items_of(args: List[Expr], vals: Map[String, Val]) -> List[Val] {
    var items: List[Val] = []
    for arg in args {
        match arg {
            Expr.Ref(..) | Expr.Range(..) => match rect_of(e: arg) {
                Some(r) => {
                    for cell in rect_cells(r: r) {
                        match lookup(vals: vals, cell: cell) {
                            Val.Num(units: units) => items.push(Val.Num(units: units)),
                            Val.Error(code: code) => items.push(Val.Error(code: code)),
                            Val.Empty | Val.Text(..) => {},
                        }
                    }
                },
                None => items.push(Val.Error(code: "#REF!")),
            },
            Expr.Num(..) | Expr.Str(..) | Expr.Neg(..) | Expr.Percent(..) | Expr.Binary(..) | Expr.Call(..) => {
                items.push(to_number(v: eval(e: arg, vals: vals)))
            },
        }
    }
    items
}

fn aggregate_fn(name: String, args: List[Expr], vals: Map[String, Val]) -> Val {
    var nums: List[Int] = []
    var first_error: Option[String] = None
    for item in items_of(args: args, vals: vals) {
        match item {
            Val.Num(units: units) => nums.push(units),
            Val.Error(code: code) => {
                if first_error.is_none() {
                    first_error = Some(code)
                }
            },
            Val.Empty | Val.Text(..) => {},
        }
    }
    if name == "COUNT" {
        return Val.Num(units: nums.len() * 10000)
    }
    match first_error {
        Some(code) => return Val.Error(code: code),
        None => {},
    }
    if name == "SUM" {
        return Val.Num(units: nums.sum())
    }
    if name == "MIN" {
        return Val.Num(units: nums.min().unwrap_or(0))
    }
    if name == "MAX" {
        return Val.Num(units: nums.max().unwrap_or(0))
    }
    if nums.is_empty() {
        return Val.Error(code: "#DIV/0!")
    }
    Val.Num(units: round_div(x: nums.sum(), d: nums.len()))
}

/// `round_to` for ROUND(x, digits): digits is truncated toward zero, and 4 or more leaves x alone.
fn round_to(x: Int, digits: Int) -> Int {
    if digits >= 4 {
        return x
    }
    let unit = if digits >= 0 { pow10(4 - digits) } else { 10000 * pow10(-digits) }
    round_div(x: x, d: unit) * unit
}

fn round_fn(args: List[Expr], vals: Map[String, Val]) -> Val {
    let x = to_number(v: eval(e: args[0], vals: vals))
    let d = to_number(v: eval(e: args[1], vals: vals))
    match (x, d) {
        (Val.Num(units: u), Val.Num(units: du)) => Val.Num(units: round_to(x: u, digits: du / 10000)),
        (Val.Error(..), _) => x,
        _ => d,
    }
}

fn if_fn(args: List[Expr], vals: Map[String, Val]) -> Val {
    match to_number(v: eval(e: args[0], vals: vals)) {
        Val.Num(units: units) => if units != 0 {
            eval(e: args[1], vals: vals)
        } else {
            eval(e: args[2], vals: vals)
        },
        other => other,
    }
}

/// A criterion's text split into its operator and the rest.
fn split_op(text: String) -> (String, String) {
    for op in ["<=", ">=", "<>", "<", ">", "="] {
        if text.starts_with(op) {
            return (op, text.slice(start: op.len(), end: text.len()))
        }
    }
    ("=", text)
}

/// The operator and operand of a criterion value.
fn criterion_of(c: Val) -> (String, Val) {
    match c {
        Val.Num(units: units) => ("=", Val.Num(units: units)),
        Val.Text(text: text) => {
            let (op, rest) = split_op(text: text)
            match number_syntax(text: rest) {
                Some(units) => (op, Val.Num(units: units)),
                None => (op, Val.Text(text: rest)),
            }
        },
        Val.Empty | Val.Error(..) => ("=", Val.Text(text: "")),
    }
}

fn compare_num(op: String, x: Int, y: Int) -> Bool {
    match op {
        "<" => x < y,
        "<=" => x <= y,
        ">" => x > y,
        _ => x >= y,
    }
}

fn text_cmp(op: String, a: String, b: String) -> Bool {
    let c = text_order(a: a, b: b)
    match op {
        "<" => c < 0,
        "<=" => c <= 0,
        ">" => c > 0,
        _ => c >= 0,
    }
}

/// Whether `text` matches `pattern` as a whole, with `*`, `?` and `~` escapes, ignoring ASCII case.
fn pattern_match(pattern: String, text: String) -> Bool {
    matches_at(
        p: ascii_lower(s: pattern).chars(),
        pi: 0,
        t: ascii_lower(s: text).chars(),
        ti: 0,
    )
}

fn matches_at(p: List[Char], pi: Int, t: List[Char], ti: Int) -> Bool {
    if pi == p.len() {
        return ti == t.len()
    }
    let c = p[pi]
    if c == '*' {
        var k = ti
        while k <= t.len() {
            if matches_at(p: p, pi: pi + 1, t: t, ti: k) {
                return true
            }
            k += 1
        }
        return false
    }
    if c == '?' {
        return ti < t.len() && matches_at(p: p, pi: pi + 1, t: t, ti: ti + 1)
    }
    if c == '~' && pi + 1 < p.len() && (p[pi + 1] == '*' || p[pi + 1] == '?' || p[pi + 1] == '~') {
        return ti < t.len() && t[ti] == p[pi + 1] && matches_at(p: p, pi: pi + 2, t: t, ti: ti + 1)
    }
    ti < t.len() && t[ti] == c && matches_at(p: p, pi: pi + 1, t: t, ti: ti + 1)
}

/// Whether a cell value meets a criterion with operator `op` and operand `operand`.
fn meets(v: Val, op: String, operand: Val) -> Bool {
    if op == "<>" {
        return !meets(v: v, op: "=", operand: operand)
    }
    if is_error(v: v) {
        return false
    }
    match operand {
        Val.Num(units: units) => match op {
            "=" => match v {
                Val.Num(units: x) => x == units,
                Val.Text(text: t) => number_syntax(text: t) == Some(units),
                Val.Empty | Val.Error(..) => false,
            },
            _ => match v {
                Val.Num(units: x) => compare_num(op: op, x: x, y: units),
                Val.Text(..) | Val.Empty | Val.Error(..) => false,
            },
        },
        Val.Text(text: text) => match op {
            "=" => match v {
                Val.Empty => text == "",
                Val.Text(text: t) => if text == "" { t == "" } else { pattern_match(pattern: text, text: t) },
                Val.Num(..) | Val.Error(..) => false,
            },
            _ => match v {
                Val.Text(text: t) => text_cmp(op: op, a: t, b: text),
                Val.Num(..) | Val.Empty | Val.Error(..) => false,
            },
        },
        Val.Empty | Val.Error(..) => false,
    }
}

fn countif_fn(args: List[Expr], vals: Map[String, Val]) -> Val {
    let area = match rect_of(e: args[0]) {
        Some(r) => r,
        None => return area_error(e: args[0]),
    }
    let crit = eval(e: args[1], vals: vals)
    if is_error(v: crit) {
        return crit
    }
    let (op, operand) = criterion_of(c: crit)
    var count = 0
    for cell in rect_cells(r: area) {
        if meets(v: lookup(vals: vals, cell: cell), op: op, operand: operand) {
            count += 1
        }
    }
    Val.Num(units: count * 10000)
}

fn sumif_fn(args: List[Expr], vals: Map[String, Val]) -> Val {
    let area = match rect_of(e: args[0]) {
        Some(r) => r,
        None => return area_error(e: args[0]),
    }
    let sum_area = if args.len() == 3 {
        match rect_of(e: args[2]) {
            Some(r) => r,
            None => return area_error(e: args[2]),
        }
    } else {
        area
    }
    let (c1, r1, c2, r2) = area
    let (sc, sr, _, _) = sum_area
    if sc + (c2 - c1) > 25 || sr + (r2 - r1) > 99 {
        return Val.Error(code: "#REF!")
    }
    let crit = eval(e: args[1], vals: vals)
    if is_error(v: crit) {
        return crit
    }
    let (op, operand) = criterion_of(c: crit)
    var total = 0
    for row in r1..(r2 + 1) {
        for col in c1..(c2 + 1) {
            if meets(v: lookup(vals: vals, cell: cell_name(col: col, row: row)), op: op, operand: operand) {
                let partner = cell_name(col: sc + col - c1, row: sr + row - r1)
                match lookup(vals: vals, cell: partner) {
                    Val.Num(units: units) => total += units,
                    Val.Error(code: code) => return Val.Error(code: code),
                    Val.Empty | Val.Text(..) => {},
                }
            }
        }
    }
    Val.Num(units: total)
}

/// The cells a formula refers to: every valid reference and range corner, the cells of SUMIF's
/// sum area, and everything inside the arguments, branches not taken included.
fn refs_of(e: Expr) -> List[String] {
    match e {
        Expr.Num(..) => [],
        Expr.Str(..) => [],
        Expr.Ref(cell: cell) => match position(name: cell) {
            Some(_) => [cell],
            None => [],
        },
        Expr.Range(first: first, last: last) => match rect_of(e: Expr.Range(first: first, last: last)) {
            Some(r) => rect_cells(r: r),
            None => [],
        },
        Expr.Neg(operand: operand) => refs_of(e: operand),
        Expr.Percent(operand: operand) => refs_of(e: operand),
        Expr.Binary(op: _, left: left, right: right) => refs_of(e: left) + refs_of(e: right),
        Expr.Call(name: name, args: args) => {
            var out: List[String] = []
            for arg in args {
                out = out + refs_of(e: arg)
            }
            if name == "SUMIF" && args.len() == 3 {
                out = out + sum_area_cells(range: args[0], sum_range: args[2])
            }
            out
        },
    }
}

/// Whether `target` can be reached from the cells in `from` by following `deps`.
fn reaches(from: List[String], target: String, deps: Map[String, List[String]]) -> Bool {
    var stack = from
    var seen: Set[String] = Set.new()
    while stack.len() > 0 {
        let c = stack.pop().expect("the stack is not empty")
        if c == target {
            return true
        }
        if seen.contains(c) {
            continue
        }
        seen.insert(c)
        if deps.contains_key(c) {
            for d in deps[c] {
                stack.push(d)
            }
        }
    }
    false
}

/// Whether every formula cell that `name` refers to already has its value in `vals`.
fn ready(name: String, deps: Map[String, List[String]], vals: Map[String, Val]) -> Bool {
    for d in deps[name] {
        if !vals.contains_key(d) && deps.contains_key(d) {
            return false
        }
    }
    true
}

/// Evaluates a sheet: cell name -> raw text in, cell name -> display text out.
pub fn evaluate(cells: Map[String, String]) -> Map[String, String] {
    // Normalized names, without the empty cells.
    var raw: Map[String, String] = [:]
    for key in cells.keys() {
        let text = cells[key]
        if text != "" {
            raw[normalize(key)] = text
        }
    }
    // Plain cells hold their value; formula cells hold their parsed formula and the cells it names.
    var plain: Map[String, Val] = [:]
    var formulas: Map[String, Option[Expr]] = [:]
    var deps: Map[String, List[String]] = [:]
    for name in raw.keys() {
        let text = raw[name]
        if text.starts_with("=") {
            let parsed = parse_formula(text: text.slice(start: 1, end: text.len()))
            formulas[name] = parsed
            deps[name] = match parsed {
                Some(e) => refs_of(e: e),
                None => [],
            }
        } else {
            match number_syntax(text: text) {
                Some(units) => plain[name] = Val.Num(units: units),
                None => plain[name] = Val.Text(text: text),
            }
        }
    }
    // Cells on a cycle are #CYCLE!; the others are evaluated after the cells they name.
    var vals: Map[String, Val] = plain
    var pending: List[String] = []
    for name in formulas.keys() {
        if reaches(from: deps[name], target: name, deps: deps) {
            vals[name] = Val.Error(code: "#CYCLE!")
        } else {
            pending.push(name)
        }
    }
    while pending.len() > 0 {
        var chosen = -1
        for k in 0..pending.len() {
            if chosen < 0 && ready(name: pending[k], deps: deps, vals: vals) {
                chosen = k
            }
        }
        if chosen < 0 {
            break
        }
        let name = pending[chosen]
        pending.remove_at(chosen)
        let v = match formulas[name] {
            Some(e) => match eval(e: e, vals: vals) {
                Val.Empty => Val.Num(units: 0),
                other => other,
            },
            None => Val.Error(code: "#PARSE!"),
        }
        vals[name] = v
    }
    var out: Map[String, String] = [:]
    for name in vals.keys() {
        match vals[name] {
            Val.Num(units: units) => out[name] = format_number(units: units),
            Val.Text(text: text) => out[name] = text,
            Val.Error(code: code) => out[name] = code,
            Val.Empty => {},
        }
    }
    out
}
```
