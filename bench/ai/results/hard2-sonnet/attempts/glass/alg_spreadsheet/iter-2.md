```glass path=src/sheet.gls
/// A parsed formula.
pub enum Expr {
    Num(units: Int),
    Str(text: String),
    Ref(cell: String),
    Range(first: String, last: String),
    Neg(operand: Expr),
    Percent(operand: Expr),
    Binary(op: String, left: Expr, right: Expr),
    Call(name: String, args: List[Expr]),
}

/// A value while evaluating.
enum Val {
    Empty,
    N(units: Int),
    T(text: String),
    E(code: String),
}

/// What a cell holds.
enum Cell {
    Num(units: Int),
    Text(text: String),
    Formula(expr: Expr),
    Bad,
}

/// What an argument names, if it is a reference or a range.
enum Area {
    NotRange,
    Invalid,
    Rect(c1: Int, r1: Int, c2: Int, r2: Int),
}

enum Tok {
    Num(units: Int),
    Str(text: String),
    Word(text: String),
    Op(text: String),
}

// ---------------------------------------------------------------------------------------------
// Small helpers
// ---------------------------------------------------------------------------------------------

fn is_letter(c: Char) -> Bool {
    (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z')
}

fn join_chars(cs: List[Char], start: Int, end: Int) -> String {
    var s = ""
    for i in start..end {
        s = s + "${cs[i]}"
    }
    s
}

fn is_n(v: Val) -> Bool {
    match v {
        Val.N(..) => true,
        Val.Empty | Val.T(..) | Val.E(..) => false,
    }
}

fn is_e(v: Val) -> Bool {
    match v {
        Val.E(..) => true,
        Val.Empty | Val.N(..) | Val.T(..) => false,
    }
}

fn is_t(v: Val) -> Bool {
    match v {
        Val.T(..) => true,
        Val.Empty | Val.N(..) | Val.E(..) => false,
    }
}

fn is_blank(v: Val) -> Bool {
    match v {
        Val.Empty => true,
        Val.N(..) | Val.T(..) | Val.E(..) => false,
    }
}

fn num_val(v: Val) -> Int {
    match v {
        Val.N(units) => units,
        Val.Empty | Val.T(..) | Val.E(..) => 0,
    }
}

/// `num / den` rounded to the nearest whole number, halves away from zero. `den` is not 0.
fn round_div(num: Int, den: Int) -> Int {
    let n = num.abs()
    let d = den.abs()
    let r = (2 * n + d) / (2 * d)
    if (num < 0) != (den < 0) { -r } else { r }
}

fn cmp_int(a: Int, b: Int) -> Int {
    if a < b {
        -1
    } else if a > b {
        1
    } else {
        0
    }
}

/// The units of a decimal given as digit strings, rounded half up on its magnitude.
fn decimal_units(int_part: String, frac: String) -> Int {
    let ip = int_part.parse_int().unwrap_or(0)
    var f4 = frac.pad_right(width: 4, fill: '0')
    var bump = 0
    if frac.len() > 4 {
        f4 = frac.slice(start: 0, end: 4)
        if frac.slice(start: 4, end: 5) >= "5" {
            bump = 1
        }
    }
    let fu = f4.parse_int().unwrap_or(0)
    ip * 10000 + fu + bump
}

/// Splits text that is exactly `-?digits(.digits)?` into its sign, integer and fraction digits.
fn split_number(s: String) -> Option[(Bool, String, String)] {
    let cs = s.chars()
    let n = cs.len()
    var i = 0
    var neg = false
    if n > 0 && cs[0] == '-' {
        neg = true
        i = 1
    }
    var j = i
    while j < n && cs[j].is_digit() {
        j += 1
    }
    if j == i {
        return None
    }
    let int_part = join_chars(cs, start: i, end: j)
    if j == n {
        return Some((neg, int_part, ""))
    }
    if cs[j] != '.' {
        return None
    }
    var k = j + 1
    while k < n && cs[k].is_digit() {
        k += 1
    }
    if k == j + 1 || k != n {
        return None
    }
    Some((neg, int_part, join_chars(cs, start: j + 1, end: k)))
}

/// The number in units that the text is exactly, if it is a number.
fn parse_number_text(s: String) -> Option[Int] {
    let parts = split_number(s)?
    let (neg, ip, fp) = parts
    let m = decimal_units(int_part: ip, frac: fp)
    Some(if neg { -m } else { m })
}

/// The display form of a number given in units of 0.0001.
pub fn format_number(units: Int) -> String {
    let neg = units < 0
    let m = if neg { -units } else { units }
    let ip = m / 10000
    let fp = m % 10000
    var s = "${ip}"
    if fp != 0 {
        var f = "${fp}".pad_left(width: 4, fill: '0')
        while f.ends_with("0") {
            f = f.slice(start: 0, end: f.len() - 1)
        }
        s = s + "." + f
    }
    if neg { "-" + s } else { s }
}

fn to_text(v: Val) -> String {
    match v {
        Val.N(units) => format_number(units),
        Val.T(text) => text,
        Val.E(code) => code,
        Val.Empty => "",
    }
}

fn to_number(v: Val) -> Val {
    match v {
        Val.N(..) => v,
        Val.E(..) => v,
        Val.Empty => Val.N(units: 0),
        Val.T(text) => {
            match parse_number_text(text) {
                Some(u) => Val.N(units: u),
                None => Val.E(code: "#VALUE!"),
            }
        },
    }
}

fn lower_code(k: Int) -> Int {
    if k >= 65 && k <= 90 { k + 32 } else { k }
}

fn lower_codes(s: String) -> List[Int] {
    s.chars().map(fn(c) => lower_code(c.code()))
}

fn compare_text(a: String, b: String) -> Int {
    let x = lower_codes(a)
    let y = lower_codes(b)
    var i = 0
    while i < x.len() && i < y.len() {
        if x[i] < y[i] {
            return -1
        }
        if x[i] > y[i] {
            return 1
        }
        i += 1
    }
    cmp_int(a: x.len(), b: y.len())
}

/// Compares two values that are numbers, texts or empty (no errors).
fn compare_vals(l: Val, r: Val) -> Int {
    if is_blank(l) && is_blank(r) {
        return 0
    }
    var a = l
    var b = r
    if is_blank(l) {
        a = if is_t(r) { Val.T(text: "") } else { Val.N(units: 0) }
    }
    if is_blank(r) {
        b = if is_t(l) { Val.T(text: "") } else { Val.N(units: 0) }
    }
    if is_n(a) && is_n(b) {
        return cmp_int(a: num_val(a), b: num_val(b))
    }
    if is_n(a) {
        return -1
    }
    if is_n(b) {
        return 1
    }
    compare_text(a: to_text(a), b: to_text(b))
}

fn cmp_holds(op: String, c: Int) -> Bool {
    if op == "=" {
        c == 0
    } else if op == "<>" {
        c != 0
    } else if op == "<" {
        c < 0
    } else if op == "<=" {
        c <= 0
    } else if op == ">" {
        c > 0
    } else {
        c >= 0
    }
}

fn strip_zeros(d: String) -> String {
    var k = 0
    while k < d.len() - 1 && d.slice(start: k, end: k + 1) == "0" {
        k += 1
    }
    d.slice(start: k, end: d.len())
}

/// A word that is letters then digits, as a normalized reference.
fn normalize_ref(w: String) -> Option[String] {
    let cs = w.chars()
    var i = 0
    while i < cs.len() && is_letter(cs[i]) {
        i += 1
    }
    if i == 0 || i == cs.len() {
        return None
    }
    for k in i..cs.len() {
        if !cs[k].is_digit() {
            return None
        }
    }
    let letters = join_chars(cs, start: 0, end: i).to_upper()
    let digits = join_chars(cs, start: i, end: cs.len())
    Some(letters + strip_zeros(digits))
}

/// Column (0 to 25) and row (1 to 99) of a normalized reference, if it names a cell of the grid.
fn cell_parts(s: String) -> Option[(Int, Int)] {
    let cs = s.chars()
    if cs.len() < 2 || cs.len() > 3 {
        return None
    }
    let c = cs[0]
    if c < 'A' || c > 'Z' {
        return None
    }
    for k in 1..cs.len() {
        if !cs[k].is_digit() {
            return None
        }
    }
    let row = s.slice(start: 1, end: s.len()).parse_int()?
    if row < 1 || row > 99 {
        return None
    }
    Some((c.code() - 65, row))
}

fn cell_name(col: Int, row: Int) -> String {
    let ch = Char.from_code(65 + col).expect("column in range")
    "${ch}${row}"
}

fn rect_names(c1: Int, r1: Int, c2: Int, r2: Int) -> List[String] {
    var out: List[String] = []
    for r in r1..=r2 {
        for c in c1..=c2 {
            out.push(cell_name(col: c, row: r))
        }
    }
    out
}

fn area_of(e: Expr) -> Area {
    match e {
        Expr.Ref(cell) => {
            match cell_parts(cell) {
                Some((cc, rr)) => Area.Rect(c1: cc, r1: rr, c2: cc, r2: rr),
                None => Area.Invalid,
            }
        },
        Expr.Range(first, last) => {
            match (cell_parts(first), cell_parts(last)) {
                (Some((ac, ar)), Some((bc, br))) => {
                    Area.Rect(c1: ac.min(bc), r1: ar.min(br), c2: ac.max(bc), r2: ar.max(br))
                },
                _ => Area.Invalid,
            }
        },
        Expr.Num(..) | Expr.Str(..) | Expr.Neg(..) | Expr.Percent(..) | Expr.Binary(..) | Expr.Call(..) => {
            Area.NotRange
        },
    }
}

fn area_error(a: Area) -> Option[Val] {
    match a {
        Area.NotRange => Some(Val.E(code: "#VALUE!")),
        Area.Invalid => Some(Val.E(code: "#REF!")),
        Area.Rect(..) => None,
    }
}

fn area_rect(a: Area) -> (Int, Int, Int, Int) {
    match a {
        Area.Rect(c1, r1, c2, r2) => (c1, r1, c2, r2),
        Area.NotRange | Area.Invalid => (0, 0, 0, 0),
    }
}

// ---------------------------------------------------------------------------------------------
// Parsing
// ---------------------------------------------------------------------------------------------

fn tokenize(text: String) -> Option[List[Tok]] {
    let cs = text.chars()
    let n = cs.len()
    var out: List[Tok] = []
    var i = 0
    while i < n {
        let c = cs[i]
        if c == ' ' || c == '\t' {
            i += 1
        } else if c.is_digit() {
            var j = i
            while j < n && cs[j].is_digit() {
                j += 1
            }
            let int_part = join_chars(cs, start: i, end: j)
            var frac = ""
            if j < n && cs[j] == '.' {
                var k = j + 1
                while k < n && cs[k].is_digit() {
                    k += 1
                }
                if k == j + 1 {
                    return None
                }
                frac = join_chars(cs, start: j + 1, end: k)
                j = k
            }
            out.push(Tok.Num(units: decimal_units(int_part: int_part, frac: frac)))
            i = j
        } else if is_letter(c) {
            var j = i
            while j < n && (is_letter(cs[j]) || cs[j].is_digit()) {
                j += 1
            }
            out.push(Tok.Word(text: join_chars(cs, start: i, end: j)))
            i = j
        } else if c == '"' {
            var j = i + 1
            var buf = ""
            var closed = false
            while j < n && !closed {
                if cs[j] == '"' {
                    if j + 1 < n && cs[j + 1] == '"' {
                        buf = buf + "\""
                        j += 2
                    } else {
                        closed = true
                        j += 1
                    }
                } else {
                    buf = buf + "${cs[j]}"
                    j += 1
                }
            }
            if !closed {
                return None
            }
            out.push(Tok.Str(text: buf))
            i = j
        } else if c == '<' || c == '>' {
            if i + 1 < n && (cs[i + 1] == '=' || (c == '<' && cs[i + 1] == '>')) {
                out.push(Tok.Op(text: "${c}${cs[i + 1]}"))
                i += 2
            } else {
                out.push(Tok.Op(text: "${c}"))
                i += 1
            }
        } else if "+-*/^%&=(),:".contains("${c}") {
            out.push(Tok.Op(text: "${c}"))
            i += 1
        } else {
            return None
        }
    }
    Some(out)
}

struct Parser {
    toks: List[Tok],
    at: Int,
}

impl Parser {
    fn current_op(self) -> String {
        if self.at >= self.toks.len() {
            return ""
        }
        match self.toks[self.at] {
            Tok.Op(text) => text,
            Tok.Num(..) | Tok.Str(..) | Tok.Word(..) => "",
        }
    }

    fn op_is(self, text: String) -> Bool {
        if self.at >= self.toks.len() {
            return false
        }
        match self.toks[self.at] {
            Tok.Op(text: t) => t == text,
            Tok.Num(..) | Tok.Str(..) | Tok.Word(..) => false,
        }
    }

    fn comparison(var self) -> Option[Expr] {
        var left = self.concat()?
        while ["=", "<>", "<", "<=", ">", ">="].contains(self.current_op()) {
            let op = self.current_op()
            self.at += 1
            let right = self.concat()?
            left = Expr.Binary(op: op, left: left, right: right)
        }
        Some(left)
    }

    fn concat(var self) -> Option[Expr] {
        var left = self.additive()?
        while self.op_is("&") {
            self.at += 1
            let right = self.additive()?
            left = Expr.Binary(op: "&", left: left, right: right)
        }
        Some(left)
    }

    fn additive(var self) -> Option[Expr] {
        var left = self.multiplicative()?
        while self.op_is("+") || self.op_is("-") {
            let op = self.current_op()
            self.at += 1
            let right = self.multiplicative()?
            left = Expr.Binary(op: op, left: left, right: right)
        }
        Some(left)
    }

    fn multiplicative(var self) -> Option[Expr] {
        var left = self.power()?
        while self.op_is("*") || self.op_is("/") {
            let op = self.current_op()
            self.at += 1
            let right = self.power()?
            left = Expr.Binary(op: op, left: left, right: right)
        }
        Some(left)
    }

    fn power(var self) -> Option[Expr] {
        var left = self.percent()?
        while self.op_is("^") {
            self.at += 1
            let right = self.percent()?
            left = Expr.Binary(op: "^", left: left, right: right)
        }
        Some(left)
    }

    fn percent(var self) -> Option[Expr] {
        var e = self.negation()?
        while self.op_is("%") {
            self.at += 1
            e = Expr.Percent(operand: e)
        }
        Some(e)
    }

    fn negation(var self) -> Option[Expr] {
        if self.op_is("-") {
            self.at += 1
            let inner = self.negation()?
            return Some(Expr.Neg(operand: inner))
        }
        self.primary()
    }

    fn primary(var self) -> Option[Expr] {
        if self.at >= self.toks.len() {
            return None
        }
        let t = self.toks[self.at]
        self.at += 1
        match t {
            Tok.Num(units) => Some(Expr.Num(units: units)),
            Tok.Str(text) => Some(Expr.Str(text: text)),
            Tok.Op(text) => {
                if text == "(" {
                    let inner = self.comparison()?
                    if !self.op_is(")") {
                        return None
                    }
                    self.at += 1
                    Some(inner)
                } else {
                    None
                }
            },
            Tok.Word(text) => self.word(text),
        }
    }

    fn word(var self, text: String) -> Option[Expr] {
        if self.op_is("(") {
            self.at += 1
            var args: List[Expr] = []
            if self.op_is(")") {
                self.at += 1
                return Some(Expr.Call(name: text.to_upper(), args: args))
            }
            var more = true
            while more {
                let a = self.comparison()?
                args.push(a)
                if self.op_is(",") {
                    self.at += 1
                } else if self.op_is(")") {
                    self.at += 1
                    more = false
                } else {
                    return None
                }
            }
            return Some(Expr.Call(name: text.to_upper(), args: args))
        }
        let first = normalize_ref(text)?
        if !self.op_is(":") {
            return Some(Expr.Ref(cell: first))
        }
        self.at += 1
        if self.at >= self.toks.len() {
            return None
        }
        let t2 = self.toks[self.at]
        let second = match t2 {
            Tok.Word(text: w) => normalize_ref(w)?,
            Tok.Num(..) | Tok.Str(..) | Tok.Op(..) => return None,
        }
        self.at += 1
        if self.op_is("(") {
            return None
        }
        Some(Expr.Range(first: first, last: second))
    }
}

/// Parses a formula's text (everything after the leading `=`); None if it is malformed.
pub fn parse_formula(text: String) -> Option[Expr] {
    let toks = tokenize(text)?
    var p = Parser { toks: toks, at: 0 }
    let e = p.comparison()?
    if p.at != p.toks.len() {
        return None
    }
    Some(e)
}

// ---------------------------------------------------------------------------------------------
// Operators, criteria and patterns
// ---------------------------------------------------------------------------------------------

fn binary_op(op: String, l: Val, r: Val) -> Val {
    if is_e(l) {
        return l
    }
    if is_e(r) {
        return r
    }
    if op == "&" {
        return Val.T(text: to_text(l) + to_text(r))
    }
    if op == "=" || op == "<>" || op == "<" || op == "<=" || op == ">" || op == ">=" {
        let c = compare_vals(l: l, r: r)
        return Val.N(units: if cmp_holds(op: op, c: c) { 10000 } else { 0 })
    }
    let a = to_number(l)
    if is_e(a) {
        return a
    }
    let b = to_number(r)
    if is_e(b) {
        return b
    }
    let x = num_val(a)
    let y = num_val(b)
    if op == "+" {
        return Val.N(units: x + y)
    }
    if op == "-" {
        return Val.N(units: x - y)
    }
    if op == "*" {
        return Val.N(units: round_div(num: x * y, den: 10000))
    }
    if op == "/" {
        if y == 0 {
            return Val.E(code: "#DIV/0!")
        }
        return Val.N(units: round_div(num: x * 10000, den: y))
    }
    if op == "^" {
        if y % 10000 != 0 {
            return Val.E(code: "#VALUE!")
        }
        let n = y / 10000
        let m = n.abs()
        var p = 10000
        for _ in 0..m {
            p = round_div(num: p * x, den: 10000)
        }
        if n >= 0 {
            return Val.N(units: p)
        }
        if p == 0 {
            return Val.E(code: "#DIV/0!")
        }
        return Val.N(units: round_div(num: 10000 * 10000, den: p))
    }
    Val.E(code: "#VALUE!")
}

/// The operator and operand a criterion value stands for.
fn criterion(crit: Val) -> (String, Val) {
    match crit {
        Val.N(..) => ("=", crit),
        Val.E(..) => ("=", crit),
        Val.Empty => ("=", Val.T(text: "")),
        Val.T(text) => {
            var op = "="
            var rest = text
            if text.starts_with("<=") || text.starts_with(">=") || text.starts_with("<>") {
                op = text.slice(start: 0, end: 2)
                rest = text.slice(start: 2, end: text.len())
            } else if text.starts_with("<") || text.starts_with(">") || text.starts_with("=") {
                op = text.slice(start: 0, end: 1)
                rest = text.slice(start: 1, end: text.len())
            }
            match parse_number_text(rest) {
                Some(u) => (op, Val.N(units: u)),
                None => (op, Val.T(text: rest)),
            }
        },
    }
}

fn pattern_matches(pattern: String, text: String) -> Bool {
    let pcs = pattern.chars()
    var items: List[Int] = []
    var i = 0
    while i < pcs.len() {
        let c = pcs[i]
        if c == '*' {
            items.push(-1)
            i += 1
        } else if c == '?' {
            items.push(-2)
            i += 1
        } else if c == '~' && i + 1 < pcs.len() && (pcs[i + 1] == '*' || pcs[i + 1] == '?' || pcs[i + 1] == '~') {
            items.push(lower_code(pcs[i + 1].code()))
            i += 2
        } else {
            items.push(lower_code(c.code()))
            i += 1
        }
    }
    let tc = lower_codes(text)
    let m = tc.len()
    var prev: List[Bool] = [true]
    for _ in 0..m {
        prev.push(false)
    }
    for it in items {
        var cur: List[Bool] = []
        if it == -1 {
            cur.push(prev[0])
        } else {
            cur.push(false)
        }
        for j in 1..=m {
            if it == -1 {
                cur.push(prev[j] || cur[j - 1])
            } else if it == -2 {
                cur.push(prev[j - 1])
            } else {
                cur.push(prev[j - 1] && tc[j - 1] == it)
            }
        }
        prev = cur
    }
    prev[m]
}

/// Whether `v` meets `=` with `operand`.
fn meets_eq(v: Val, operand: Val) -> Bool {
    match operand {
        Val.N(units: x) => {
            match v {
                Val.N(units: y) => y == x,
                Val.T(text: s) => {
                    match parse_number_text(s) {
                        Some(y) => y == x,
                        None => false,
                    }
                },
                Val.Empty | Val.E(..) => false,
            }
        },
        Val.T(text: p) => {
            if p.is_empty() {
                match v {
                    Val.Empty => true,
                    Val.T(text: s) => s.is_empty(),
                    Val.N(..) | Val.E(..) => false,
                }
            } else {
                match v {
                    Val.T(text: s) => pattern_matches(pattern: p, text: s),
                    Val.N(..) | Val.Empty | Val.E(..) => false,
                }
            }
        },
        Val.Empty | Val.E(..) => false,
    }
}

fn meets(v: Val, op: String, operand: Val) -> Bool {
    if op == "=" {
        return meets_eq(v: v, operand: operand)
    }
    if op == "<>" {
        return !meets_eq(v: v, operand: operand)
    }
    match operand {
        Val.N(units: x) => {
            match v {
                Val.N(units: y) => cmp_holds(op: op, c: cmp_int(a: y, b: x)),
                Val.Empty | Val.T(..) | Val.E(..) => false,
            }
        },
        Val.T(text: s) => {
            match v {
                Val.T(text: t) => cmp_holds(op: op, c: compare_text(a: t, b: s)),
                Val.Empty | Val.N(..) | Val.E(..) => false,
            }
        },
        Val.Empty | Val.E(..) => false,
    }
}

// ---------------------------------------------------------------------------------------------
// References, for cycle detection
// ---------------------------------------------------------------------------------------------

fn sumif_area_refs(args: List[Expr]) -> List[String] {
    let a0 = area_of(args[0])
    let a2 = area_of(args[2])
    if area_error(a0).is_some() || area_error(a2).is_some() {
        return []
    }
    let (c1, r1, c2, r2) = area_rect(a0)
    let (tc, tr, _, _) = area_rect(a2)
    var out: List[String] = []
    for dr in 0..(r2 - r1 + 1) {
        for dc in 0..(c2 - c1 + 1) {
            let c = tc + dc
            let r = tr + dr
            if c <= 25 && r <= 99 {
                out.push(cell_name(col: c, row: r))
            }
        }
    }
    out
}

fn collect_refs(e: Expr) -> List[String] {
    match e {
        Expr.Num(..) | Expr.Str(..) => [],
        Expr.Ref(cell) => {
            if cell_parts(cell).is_some() {
                [cell]
            } else {
                []
            }
        },
        Expr.Range(..) => {
            match area_of(e) {
                Area.Rect(c1, r1, c2, r2) => rect_names(c1: c1, r1: r1, c2: c2, r2: r2),
                Area.NotRange | Area.Invalid => [],
            }
        },
        Expr.Neg(operand) => collect_refs(operand),
        Expr.Percent(operand) => collect_refs(operand),
        Expr.Binary(op: _, left, right) => collect_refs(left) + collect_refs(right),
        Expr.Call(name, args) => {
            var out: List[String] = []
            for a in args {
                out = out + collect_refs(a)
            }
            if name == "SUMIF" && args.len() == 3 {
                out = out + sumif_area_refs(args)
            }
            out
        },
    }
}

struct Tarjan {
    adj: List[List[Int]],
    index: List[Int],
    low: List[Int],
    on_stack: List[Bool],
    stack: List[Int],
    counter: Int,
    cyc: List[Bool],
}

impl Tarjan {
    fn visit(var self, v: Int) {
        self.index[v] = self.counter
        self.low[v] = self.counter
        self.counter += 1
        self.stack.push(v)
        self.on_stack[v] = true
        let outs = self.adj[v]
        for w in outs {
            if self.index[w] < 0 {
                self.visit(w)
                self.low[v] = self.low[v].min(self.low[w])
            } else if self.on_stack[w] {
                self.low[v] = self.low[v].min(self.index[w])
            }
        }
        if self.low[v] == self.index[v] {
            var comp: List[Int] = []
            var done = false
            while !done {
                let w = self.stack.pop().expect("v is on the stack")
                self.on_stack[w] = false
                comp.push(w)
                if w == v {
                    done = true
                }
            }
            if comp.len() > 1 || outs.contains(v) {
                for w in comp {
                    self.cyc[w] = true
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Evaluation
// ---------------------------------------------------------------------------------------------

struct Sheet {
    cells: Map[String, Cell],
    cyc: Set[String],
    memo: Map[String, Val],
}

impl Sheet {
    fn cell_value(var self, name: String) -> Val {
        if self.memo.contains_key(name) {
            return self.memo[name]
        }
        let v = self.compute(name)
        self.memo[name] = v
        v
    }

    fn compute(var self, name: String) -> Val {
        let found = self.cells.get(name)
        if found.is_none() {
            return Val.Empty
        }
        match found.expect("present") {
            Cell.Num(units) => Val.N(units: units),
            Cell.Text(text) => Val.T(text: text),
            Cell.Bad => Val.E(code: "#PARSE!"),
            Cell.Formula(expr) => {
                if self.cyc.contains(name) {
                    Val.E(code: "#CYCLE!")
                } else {
                    let v = self.eval(expr)
                    if is_blank(v) { Val.N(units: 0) } else { v }
                }
            },
        }
    }

    fn eval(var self, e: Expr) -> Val {
        match e {
            Expr.Num(units) => Val.N(units: units),
            Expr.Str(text) => Val.T(text: text),
            Expr.Ref(cell) => {
                if cell_parts(cell).is_none() {
                    Val.E(code: "#REF!")
                } else {
                    self.cell_value(cell)
                }
            },
            Expr.Range(..) => Val.E(code: "#VALUE!"),
            Expr.Neg(operand) => {
                let n = to_number(self.eval(operand))
                if is_n(n) { Val.N(units: -num_val(n)) } else { n }
            },
            Expr.Percent(operand) => {
                let n = to_number(self.eval(operand))
                if is_n(n) { Val.N(units: round_div(num: num_val(n), den: 100)) } else { n }
            },
            Expr.Binary(op, left, right) => {
                let l = self.eval(left)
                let r = self.eval(right)
                binary_op(op: op, l: l, r: r)
            },
            Expr.Call(name, args) => self.call(name: name, args: args),
        }
    }

    fn call(var self, name: String, args: List[Expr]) -> Val {
        let known = ["SUM", "MIN", "MAX", "COUNT", "AVERAGE", "ROUND", "IF", "COUNTIF", "SUMIF"]
        if !known.contains(name) {
            return Val.E(code: "#NAME?")
        }
        let n = args.len()
        if name == "SUM" || name == "MIN" || name == "MAX" || name == "COUNT" || name == "AVERAGE" {
            if n < 1 {
                return Val.E(code: "#VALUE!")
            }
            return self.aggregate(name: name, args: args)
        }
        if name == "ROUND" {
            if n != 2 {
                return Val.E(code: "#VALUE!")
            }
            return self.round_fn(args)
        }
        if name == "IF" {
            if n != 3 {
                return Val.E(code: "#VALUE!")
            }
            return self.if_fn(args)
        }
        if name == "COUNTIF" {
            if n != 2 {
                return Val.E(code: "#VALUE!")
            }
            return self.countif(args)
        }
        if n != 2 && n != 3 {
            return Val.E(code: "#VALUE!")
        }
        self.sumif(args)
    }

    fn aggregate(var self, name: String, args: List[Expr]) -> Val {
        var items: List[Val] = []
        for a in args {
            match area_of(a) {
                Area.NotRange => {
                    let v = to_number(self.eval(a))
                    items.push(v)
                },
                Area.Invalid => {
                    items.push(Val.E(code: "#REF!"))
                },
                Area.Rect(c1, r1, c2, r2) => {
                    for cell in rect_names(c1: c1, r1: r1, c2: c2, r2: r2) {
                        let v = self.cell_value(cell)
                        if is_n(v) || is_e(v) {
                            items.push(v)
                        }
                    }
                },
            }
        }
        if name == "COUNT" {
            var c = 0
            for v in items {
                if is_n(v) {
                    c += 1
                }
            }
            return Val.N(units: c * 10000)
        }
        for v in items {
            if is_e(v) {
                return v
            }
        }
        var total = 0
        var count = 0
        var lo = 0
        var hi = 0
        for v in items {
            let u = num_val(v)
            total += u
            if count == 0 || u < lo {
                lo = u
            }
            if count == 0 || u > hi {
                hi = u
            }
            count += 1
        }
        if name == "SUM" {
            Val.N(units: total)
        } else if name == "MIN" {
            Val.N(units: lo)
        } else if name == "MAX" {
            Val.N(units: hi)
        } else if count == 0 {
            Val.E(code: "#DIV/0!")
        } else {
            Val.N(units: round_div(num: total, den: count))
        }
    }

    fn round_fn(var self, args: List[Expr]) -> Val {
        let x = to_number(self.eval(args[0]))
        let d = to_number(self.eval(args[1]))
        if is_e(x) {
            return x
        }
        if is_e(d) {
            return d
        }
        let digits = num_val(d) / 10000
        if digits >= 4 {
            return x
        }
        let base = 10
        let step = base.pow(4 - digits)
        Val.N(units: round_div(num: num_val(x), den: step) * step)
    }

    fn if_fn(var self, args: List[Expr]) -> Val {
        let c = to_number(self.eval(args[0]))
        if is_e(c) {
            return c
        }
        if num_val(c) != 0 {
            self.eval(args[1])
        } else {
            self.eval(args[2])
        }
    }

    fn countif(var self, args: List[Expr]) -> Val {
        let a0 = area_of(args[0])
        let e0 = area_error(a0)
        if e0.is_some() {
            return e0.expect("checked")
        }
        let (c1, r1, c2, r2) = area_rect(a0)
        let crit = self.eval(args[1])
        if is_e(crit) {
            return crit
        }
        let (op, operand) = criterion(crit)
        var count = 0
        for cell in rect_names(c1: c1, r1: r1, c2: c2, r2: r2) {
            if meets(v: self.cell_value(cell), op: op, operand: operand) {
                count += 1
            }
        }
        Val.N(units: count * 10000)
    }

    fn sumif(var self, args: List[Expr]) -> Val {
        let a0 = area_of(args[0])
        let e0 = area_error(a0)
        if e0.is_some() {
            return e0.expect("checked")
        }
        let (c1, r1, c2, r2) = area_rect(a0)
        let h = r2 - r1 + 1
        let w = c2 - c1 + 1
        var sc = c1
        var sr = r1
        if args.len() == 3 {
            let a2 = area_of(args[2])
            let e2 = area_error(a2)
            if e2.is_some() {
                return e2.expect("checked")
            }
            let (tc, tr, _, _) = area_rect(a2)
            sc = tc
            sr = tr
        }
        if sc + w - 1 > 25 || sr + h - 1 > 99 {
            return Val.E(code: "#REF!")
        }
        let crit = self.eval(args[1])
        if is_e(crit) {
            return crit
        }
        let (op, operand) = criterion(crit)
        var total = 0
        for dr in 0..h {
            for dc in 0..w {
                let v = self.cell_value(cell_name(col: c1 + dc, row: r1 + dr))
                if meets(v: v, op: op, operand: operand) {
                    let pv = self.cell_value(cell_name(col: sc + dc, row: sr + dr))
                    if is_e(pv) {
                        return pv
                    }
                    if is_n(pv) {
                        total += num_val(pv)
                    }
                }
            }
        }
        Val.N(units: total)
    }

    fn display(var self, name: String) -> String {
        to_text(self.cell_value(name))
    }
}

fn classify(raw: String) -> Cell {
    if raw.starts_with("=") {
        match parse_formula(raw.slice(start: 1, end: raw.len())) {
            Some(e) => Cell.Formula(expr: e),
            None => Cell.Bad,
        }
    } else {
        match parse_number_text(raw) {
            Some(u) => Cell.Num(units: u),
            None => Cell.Text(text: raw),
        }
    }
}

/// Evaluates a sheet: cell name -> raw text in, cell name -> display text out.
pub fn evaluate(cells: Map[String, String]) -> Map[String, String] {
    var parsed: Map[String, Cell] = [:]
    var order: List[String] = []
    for entry in cells.entries() {
        let raw = entry.value
        if raw.is_empty() {
            continue
        }
        let name = entry.key.to_upper()
        order.push(name)
        parsed[name] = classify(raw)
    }
    var node_of: Map[String, Int] = [:]
    var node_names: List[String] = []
    var exprs: List[Expr] = []
    for name in order {
        match parsed[name] {
            Cell.Formula(expr) => {
                node_of[name] = node_names.len()
                node_names.push(name)
                exprs.push(expr)
            },
            Cell.Num(..) | Cell.Text(..) | Cell.Bad => {},
        }
    }
    var adj: List[List[Int]] = []
    for ex in exprs {
        var outs: List[Int] = []
        for r in collect_refs(ex) {
            match node_of.get(r) {
                Some(k) => outs.push(k),
                None => {},
            }
        }
        adj.push(outs)
    }
    let nn = node_names.len()
    var idx: List[Int] = []
    var lows: List[Int] = []
    var onst: List[Bool] = []
    var flags: List[Bool] = []
    for _ in 0..nn {
        idx.push(-1)
        lows.push(0)
        onst.push(false)
        flags.push(false)
    }
    var tj = Tarjan {
        adj: adj,
        index: idx,
        low: lows,
        on_stack: onst,
        stack: [],
        counter: 0,
        cyc: flags,
    }
    for v in 0..nn {
        if tj.index[v] < 0 {
            tj.visit(v)
        }
    }
    var cyc_names: Set[String] = Set.new()
    for v in 0..nn {
        if tj.cyc[v] {
            cyc_names.insert(node_names[v])
        }
    }
    var sheet = Sheet { cells: parsed, cyc: cyc_names, memo: [:] }
    var out: Map[String, String] = [:]
    for name in order {
        out[name] = sheet.display(name)
    }
    out
}
```
