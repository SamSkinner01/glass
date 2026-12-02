```glass path=src/lexer.gls
use errors.{Diagnostic, fail}
use position.{Pos, advance, start, step}
use tokens.{Kind, Token, is_keyword}

/// Operators and punctuation two characters long. They win over their first character alone.
const TWO_CHAR: List[String] = ["==", "!=", "<=", ">=", "**"]

/// Operators and punctuation one character long.
const ONE_CHAR: List[String] = [
    "(", ")", "[", "]", "{", "}", ",", ";", "=", "<", ">", "+", "-", "*", "/", "%",
]

/// Splits a program into tokens. The last token is always `End`, at the position just after the
/// last character of the source.
/// - Spaces, tabs, carriage returns and newlines separate tokens, and `#` starts a comment that
///   runs to the end of the line.
/// - A name is an ASCII letter or `_`, then ASCII letters, digits and `_`; keywords are names too.
/// - An integer is a run of ASCII digits, at most 9223372036854775807.
/// - A string is in double quotes, may span lines, and knows the escapes `\n`, `\t`, `\\`, `\"`.
pub fn tokenize(source: String) -> Result[List[Token], Diagnostic] {
    let chars = source.chars()
    var out: List[Token] = []
    var pos = start()
    var i = 0
    while i < chars.len() {
        let c = chars[i]
        if c == ' ' || c == '\t' || c == '\r' || c == '\n' {
            pos = step(pos, c: c)
            i += 1
        } else if c == '#' {
            while i < chars.len() && chars[i] != '\n' {
                pos = step(pos, c: chars[i])
                i += 1
            }
        } else if c == '"' {
            let (value, end) = scan_string(chars, from: i, pos: pos)?
            let text = join(chars.slice(start: i, end: end))
            out.push(Token { kind: Kind.Str(value: value), text: text, pos: pos })
            pos = advance(pos, chars: chars.slice(start: i, end: end))
            i = end
        } else if c.is_digit() {
            let end = skip_digits(chars, from: i)
            let text = join(chars.slice(start: i, end: end))
            let value = match text.parse_int() {
                Some(n) => n,
                None => return fail(pos, message: "integer literal too large"),
            }
            out.push(Token { kind: Kind.Int(value: value), text: text, pos: pos })
            pos = Pos { line: pos.line, column: pos.column + end - i }
            i = end
        } else if starts_name(c) {
            var end = i + 1
            while end < chars.len() && (starts_name(chars[end]) || chars[end].is_digit()) {
                end += 1
            }
            let text = join(chars.slice(start: i, end: end))
            let kind = if is_keyword(text) {
                Kind.Keyword(word: text)
            } else {
                Kind.Name(name: text)
            }
            out.push(Token { kind: kind, text: text, pos: pos })
            pos = Pos { line: pos.line, column: pos.column + end - i }
            i = end
        } else {
            let pair = if i + 1 < chars.len() { "${c}${chars[i + 1]}" } else { "" }
            let text = if TWO_CHAR.contains(pair) {
                pair
            } else if ONE_CHAR.contains("${c}") {
                "${c}"
            } else {
                return fail(pos, message: "unexpected character `${c}`")
            }
            out.push(Token { kind: Kind.Symbol(text: text), text: text, pos: pos })
            pos = Pos { line: pos.line, column: pos.column + text.len() }
            i += text.len()
        }
    }
    out.push(Token { kind: Kind.End, text: "", pos: pos })
    Ok(out)
}

/// Reads the string literal whose opening quote is `chars[from]`, at `pos`. Returns its value
/// and the index just after its closing quote.
fn scan_string(chars: List[Char], from: Int, pos: Pos) -> Result[(String, Int), Diagnostic] {
    var value = ""
    var p = step(pos, c: '"')
    var i = from + 1
    while i < chars.len() {
        let c = chars[i]
        if c == '"' {
            return Ok((value, i + 1))
        }
        if c == '\\' {
            if i + 1 >= chars.len() {
                break
            }
            let e = chars[i + 1]
            let decoded = match e {
                'n' => "\n",
                't' => "\t",
                '\\' => "\\",
                '"' => "\"",
                other => return fail(p, message: "invalid escape `\\${other}`"),
            }
            value = value + decoded
            p = advance(p, chars: [c, e])
            i += 2
        } else {
            value = value + "${c}"
            p = step(p, c: c)
            i += 1
        }
    }
    fail(pos, message: "unterminated string")
}

fn starts_name(c: Char) -> Bool {
    (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || c == '_'
}

fn skip_digits(chars: List[Char], from: Int) -> Int {
    var i = from
    while i < chars.len() && chars[i].is_digit() {
        i += 1
    }
    i
}

fn join(chars: List[Char]) -> String {
    chars.map(fn(c) => "${c}").join("")
}
```

```glass path=src/ops.gls
use errors.{Diagnostic, fail}
use position.{Pos}
use prec.{symbol}
use syntax.{BinOp, UnOp}
use values.{Value, equal, type_name}

/// Applies a binary operator other than `and` and `or`, which the evaluator handles itself, to two
/// values. `pos` is the operator's position, for errors.
pub fn binary(op: BinOp, left: Value, right: Value, pos: Pos) -> Result[Value, Diagnostic] {
    match op {
        BinOp.Eq => Ok(Value.Bool(value: equal(a: left, b: right))),
        BinOp.Ne => Ok(Value.Bool(value: !equal(a: left, b: right))),
        BinOp.Lt | BinOp.Le | BinOp.Gt | BinOp.Ge => compare(
            op,
            left: left,
            right: right,
            pos: pos,
        ),
        BinOp.Add => add(left: left, right: right, pos: pos),
        BinOp.Sub | BinOp.Mul | BinOp.Div | BinOp.Mod | BinOp.Pow => {
            arithmetic(op, left: left, right: right, pos: pos)
        },
        BinOp.And | BinOp.Or => panic("`and` and `or` are evaluated by the evaluator"),
    }
}

/// Applies `-` to an int or `not` to a bool.
pub fn unary(op: UnOp, operand: Value, pos: Pos) -> Result[Value, Diagnostic] {
    match (op, operand) {
        (UnOp.Neg, Value.Int(value)) => Ok(Value.Int(value: -value)),
        (UnOp.Not, Value.Bool(value)) => Ok(Value.Bool(value: !value)),
        (UnOp.Neg, other) => fail(pos, message: "cannot apply `-` to ${type_name(other)}"),
        (UnOp.Not, other) => fail(pos, message: "cannot apply `not` to ${type_name(other)}"),
    }
}

/// `a / b` rounded down, toward negative infinity: `7 / 2` is 3, `-7 / 2` is -4 and `7 / -2` is -4.
pub fn floor_div(a: Int, b: Int) -> Int {
    let q = a / b
    // Glass's `/` truncates toward zero, which is one too high for a negative quotient that isn't
    // exact. That happens when the operands have different signs.
    if q * b != a && ((a < 0) != (b < 0)) { q - 1 } else { q }
}

/// What is left of `a` after `floor_div`: it has the sign of `b`.
pub fn floor_mod(a: Int, b: Int) -> Int {
    a - b * floor_div(a: a, b: b)
}

fn mismatch(op: BinOp, left: Value, right: Value, pos: Pos) -> Result[Value, Diagnostic] {
    fail(pos, message: "cannot apply `${symbol(op)}` to ${type_name(left)} and ${type_name(right)}")
}

fn compare(op: BinOp, left: Value, right: Value, pos: Pos) -> Result[Value, Diagnostic] {
    let (less, greater) = match (left, right) {
        (Value.Int(value: a), Value.Int(value: b)) => (a < b, a > b),
        (Value.Str(value: a), Value.Str(value: b)) => (a < b, a > b),
        _ => return mismatch(op, left: left, right: right, pos: pos),
    }
    let result = match op {
        BinOp.Lt => less,
        BinOp.Le => !greater,
        BinOp.Gt => greater,
        BinOp.Ge => !less,
        BinOp.Or | BinOp.And | BinOp.Eq | BinOp.Ne | BinOp.Add | BinOp.Sub | BinOp.Mul | BinOp.Div | BinOp.Mod | BinOp.Pow => {
            panic("not a comparison")
        },
    }
    Ok(Value.Bool(value: result))
}

fn add(left: Value, right: Value, pos: Pos) -> Result[Value, Diagnostic] {
    match (left, right) {
        (Value.Int(value: a), Value.Int(value: b)) => Ok(Value.Int(value: a + b)),
        (Value.Str(value: a), Value.Str(value: b)) => Ok(Value.Str(value: a + b)),
        (Value.List(items: a), Value.List(items: b)) => Ok(Value.List(items: a + b)),
        _ => mismatch(BinOp.Add, left: left, right: right, pos: pos),
    }
}

fn arithmetic(op: BinOp, left: Value, right: Value, pos: Pos) -> Result[Value, Diagnostic] {
    let (a, b) = match (left, right) {
        (Value.Int(value: a), Value.Int(value: b)) => (a, b),
        _ => return mismatch(op, left: left, right: right, pos: pos),
    }
    let result = match op {
        BinOp.Sub => a - b,
        BinOp.Mul => a * b,
        BinOp.Div | BinOp.Mod => {
            if b == 0 {
                return fail(pos, message: "division by zero")
            }
            if op == BinOp.Div { floor_div(a: a, b: b) } else { floor_mod(a: a, b: b) }
        },
        BinOp.Pow => {
            if b < 0 {
                return fail(pos, message: "negative exponent")
            }
            a.pow(b)
        },
        BinOp.Or | BinOp.And | BinOp.Eq | BinOp.Ne | BinOp.Lt | BinOp.Le | BinOp.Gt | BinOp.Ge | BinOp.Add => {
            panic("not arithmetic")
        },
    }
    Ok(Value.Int(value: result))
}
```

```glass path=src/parsing.gls
use errors.{Diagnostic, fail}
use prec.{Assoc, LEVEL_NEG, LEVEL_NOT, assoc, binop_of, is_comparison, level}
use syntax.{BinOp, Expr, Param, Stmt, UnOp}
use tokens.{Kind, Token, describe_token, token_is}

/// The level that admits every expression.
const LOWEST: Int = 1

/// Builds the syntax tree of a program from its tokens, which end with an `End` token.
pub fn parse_program(tokens: List[Token]) -> Result[List[Stmt], Diagnostic] {
    var p = Parser { tokens: tokens, at: 0 }
    var out: List[Stmt] = []
    while !p.at_end() {
        out.push(p.statement()?)
    }
    Ok(out)
}

/// The level of the right operand of `op`: one above the operator's own level, except for the
/// right-associative `**`, whose right operand is read like the operand of a prefix `-`.
fn right_level(op: BinOp) -> Int {
    match assoc(op) {
        Assoc.Left | Assoc.NonAssoc => level(op) + 1,
        Assoc.Right => LEVEL_NEG,
    }
}

/// The binary operator a token stands for, if any.
fn binop_token(t: Token) -> Option[BinOp] {
    match t.kind {
        Kind.Symbol(..) | Kind.Keyword(..) => binop_of(t.text),
        Kind.Int(..) | Kind.Str(..) | Kind.Name(..) | Kind.End => None,
    }
}

fn is_name(t: Token) -> Bool {
    match t.kind {
        Kind.Name(..) => true,
        Kind.Int(..) | Kind.Str(..) | Kind.Keyword(..) | Kind.Symbol(..) | Kind.End => false,
    }
}

/// Reads tokens from left to right.
struct Parser {
    tokens: List[Token],
    at: Int,
}

impl Parser {
    fn peek(self) -> Token {
        self.tokens[self.at]
    }

    /// The token after the next one (the `End` token if there is none).
    fn peek_second(self) -> Token {
        self.tokens[(self.at + 1).min(self.tokens.len() - 1)]
    }

    fn at_end(self) -> Bool {
        match self.peek().kind {
            Kind.End => true,
            Kind.Int(..) | Kind.Str(..) | Kind.Name(..) | Kind.Keyword(..) | Kind.Symbol(..) => false,
        }
    }

    /// Whether the next token is the symbol or keyword `text`.
    fn check(self, text: String) -> Bool {
        token_is(self.peek(), text: text)
    }

    /// Takes the next token. The `End` token is never passed.
    fn bump(var self) -> Token {
        let t = self.tokens[self.at]
        if self.at < self.tokens.len() - 1 {
            self.at += 1
        }
        t
    }

    /// "expected WHAT, found TOKEN", at the next token.
    fn unexpected(self, what: String) -> Diagnostic {
        let t = self.peek()
        Diagnostic { pos: t.pos, message: "expected ${what}, found ${describe_token(t)}" }
    }

    /// Takes the symbol or keyword `text`.
    fn expect(var self, text: String) -> Result[Token, Diagnostic] {
        if self.check(text) { Ok(self.bump()) } else { Err(self.unexpected("`${text}`")) }
    }

    /// Takes a name.
    fn name(var self) -> Result[Param, Diagnostic] {
        let t = self.peek()
        match t.kind {
            Kind.Name(name) => {
                let _ = self.bump()
                Ok(Param { name: name, pos: t.pos })
            },
            Kind.Int(..) | Kind.Str(..) | Kind.Keyword(..) | Kind.Symbol(..) | Kind.End => {
                Err(self.unexpected("a name"))
            },
        }
    }

    fn statement(var self) -> Result[Stmt, Diagnostic] {
        let t = self.peek()
        if self.check("let") {
            let _ = self.bump()
            let name = self.name()?
            let _ = self.expect("=")?
            let value = self.expression(LOWEST)?
            let _ = self.expect(";")?
            return Ok(Stmt.Let(name: name.name, value: value, pos: name.pos))
        }
        if self.check("fn") && is_name(self.peek_second()) {
            let _ = self.bump()
            let name = self.name()?
            let params = self.params()?
            let body = self.block()?
            return Ok(Stmt.FnDecl(name: name.name, params: params, body: body, pos: name.pos))
        }
        if self.check("if") {
            return self.if_statement()
        }
        if self.check("while") {
            let _ = self.bump()
            let cond = self.expression(LOWEST)?
            let body = self.block()?
            return Ok(Stmt.While(cond: cond, body: body, pos: t.pos))
        }
        if self.check("for") {
            let _ = self.bump()
            let name = self.name()?
            let _ = self.expect("in")?
            let items = self.expression(LOWEST)?
            let body = self.block()?
            return Ok(Stmt.For(name: name.name, items: items, body: body, pos: t.pos))
        }
        if self.check("return") {
            let _ = self.bump()
            if self.check(";") {
                let _ = self.bump()
                return Ok(Stmt.Return(value: None, pos: t.pos))
            }
            let value = self.expression(LOWEST)?
            let _ = self.expect(";")?
            return Ok(Stmt.Return(value: Some(value), pos: t.pos))
        }
        if self.check("{") {
            return Ok(Stmt.Block(body: self.block()?))
        }
        if is_name(t) && token_is(self.peek_second(), text: "=") {
            let name = self.name()?
            let _ = self.bump()
            let value = self.expression(LOWEST)?
            let _ = self.expect(";")?
            return Ok(Stmt.Assign(name: name.name, value: value, pos: name.pos))
        }
        let e = self.expression(LOWEST)?
        let _ = self.expect(";")?
        Ok(Stmt.Eval(expr: e))
    }

    fn if_statement(var self) -> Result[Stmt, Diagnostic] {
        let t = self.bump()
        let cond = self.expression(LOWEST)?
        let then_body = self.block()?
        var else_body: Option[List[Stmt]] = None
        if self.check("else") {
            let _ = self.bump()
            if self.check("if") {
                else_body = Some([self.if_statement()?])
            } else {
                else_body = Some(self.block()?)
            }
        }
        Ok(Stmt.If(cond: cond, then_body: then_body, else_body: else_body, pos: t.pos))
    }

    /// `{`, statements, `}`.
    fn block(var self) -> Result[List[Stmt], Diagnostic] {
        let _ = self.expect("{")?
        var body: List[Stmt] = []
        while !self.check("}") {
            if self.at_end() {
                return Err(self.unexpected("`}`"))
            }
            body.push(self.statement()?)
        }
        let _ = self.bump()
        Ok(body)
    }

    /// `(`, names separated by commas, `)`.
    fn params(var self) -> Result[List[Param], Diagnostic] {
        let _ = self.expect("(")?
        var out: List[Param] = []
        if self.check(")") {
            let _ = self.bump()
            return Ok(out)
        }
        out.push(self.name()?)
        while self.check(",") {
            let _ = self.bump()
            out.push(self.name()?)
        }
        let _ = self.expect(")")?
        Ok(out)
    }

    /// Expressions separated by commas, then `close`.
    fn expressions(var self, close: String) -> Result[List[Expr], Diagnostic] {
        var out: List[Expr] = []
        if self.check(close) {
            let _ = self.bump()
            return Ok(out)
        }
        out.push(self.expression(LOWEST)?)
        while self.check(",") {
            let _ = self.bump()
            out.push(self.expression(LOWEST)?)
        }
        let _ = self.expect(close)?
        Ok(out)
    }

    /// An expression whose binary operators outside parentheses all have a level of at least
    /// `min`. Operators of one level group as `assoc` says, and a comparison can't follow another
    /// comparison of the same chain.
    fn expression(var self, min: Int) -> Result[Expr, Diagnostic] {
        var left = self.prefix()?
        var after_comparison = false
        while true {
            let t = self.peek()
            let op = match binop_token(t) {
                Some(op) => op,
                None => break,
            }
            if level(op) < min {
                break
            }
            if is_comparison(op) && after_comparison {
                return fail(t.pos, message: "comparison operators cannot be chained")
            }
            let _ = self.bump()
            let right = self.expression(right_level(op))?
            left = Expr.Binary(op: op, left: left, right: right, pos: t.pos)
            after_comparison = is_comparison(op)
        }
        Ok(left)
    }

    /// A prefix operator and its operand, or a primary expression and its calls and indexing.
    fn prefix(var self) -> Result[Expr, Diagnostic] {
        let t = self.peek()
        if self.check("-") {
            let _ = self.bump()
            let operand = self.expression(LEVEL_NEG)?
            return Ok(Expr.Unary(op: UnOp.Neg, operand: operand, pos: t.pos))
        }
        if self.check("not") {
            let _ = self.bump()
            // `not` takes in every operator from level 3 up: `not a == b` is `not (a == b)`.
            let operand = self.expression(LEVEL_NOT)?
            return Ok(Expr.Unary(op: UnOp.Not, operand: operand, pos: t.pos))
        }
        let e = self.primary()?
        self.postfix(e)
    }

    fn primary(var self) -> Result[Expr, Diagnostic] {
        let t = self.bump()
        let pos = t.pos
        match t.kind {
            Kind.Int(value) => Ok(Expr.Int(value: value, pos: pos)),
            Kind.Str(value) => Ok(Expr.Str(value: value, pos: pos)),
            Kind.Name(name) => Ok(Expr.Name(name: name, pos: pos)),
            Kind.Keyword(word: "true") => Ok(Expr.Bool(value: true, pos: pos)),
            Kind.Keyword(word: "false") => Ok(Expr.Bool(value: false, pos: pos)),
            Kind.Keyword(word: "nil") => Ok(Expr.Nil(pos: pos)),
            Kind.Keyword(word: "fn") => {
                let params = self.params()?
                Ok(Expr.Func(params: params, body: self.block()?, pos: pos))
            },
            Kind.Symbol(text: "(") => {
                let inner = self.expression(LOWEST)?
                let _ = self.expect(")")?
                Ok(inner)
            },
            Kind.Symbol(text: "[") => Ok(Expr.ListLit(items: self.expressions("]")?, pos: pos)),
            Kind.Keyword(..) | Kind.Symbol(..) | Kind.End => {
                Err(
                    Diagnostic {
                        pos: pos,
                        message: "expected an expression, found ${describe_token(t)}",
                    },
                )
            },
        }
    }

    /// Calls `f(a, b)` and indexing `xs[i]` after `e`, any number of them.
    fn postfix(var self, e: Expr) -> Result[Expr, Diagnostic] {
        var out = e
        while self.check("(") || self.check("[") {
            let t = self.bump()
            if t.text == "(" {
                let args = self.expressions(")")?
                out = Expr.Call(callee: out, args: args, pos: t.pos)
            } else {
                let index = self.expression(LOWEST)?
                let _ = self.expect("]")?
                out = Expr.Index(target: out, index: index, pos: t.pos)
            }
        }
        Ok(out)
    }
}
```

```glass path=src/pretty.gls
use prec.{LEVEL_NEG, LEVEL_NOT, LEVEL_POSTFIX, level, symbol}
use syntax.{BinOp, Expr, Param, Stmt, UnOp}
use tokens.{quote}

/// Writes a program in the canonical layout: one statement per line, four spaces of indentation
/// per block, single spaces around binary operators and after commas, and only the parentheses the
/// tree needs. Every line ends with a newline.
pub fn format_program(program: List[Stmt]) -> String {
    var out = ""
    for s in program {
        out = out + statement(s, depth: 0)
    }
    out
}

fn indent(depth: Int) -> String {
    "    ".repeat(depth)
}

/// A statement at `depth` levels of indentation, with its newline.
fn statement(s: Stmt, depth: Int) -> String {
    let pad = indent(depth)
    let text = match s {
        Stmt.Let(name, value, pos: _) => "let ${name} = ${expr(value, depth: depth)};",
        Stmt.Assign(name, value, pos: _) => "${name} = ${expr(value, depth: depth)};",
        Stmt.FnDecl(name, params, body, pos: _) => {
            "fn ${name}(${param_list(params)}) ${block(body, depth: depth)}"
        },
        Stmt.If(cond, then_body, else_body, pos: _) => {
            if_chain(cond, then_body: then_body, else_body: else_body, depth: depth)
        },
        Stmt.While(cond, body, pos: _) => "while ${expr(cond, depth: depth)} ${block(body, depth: depth)}",
        Stmt.For(name, items, body, pos: _) => {
            "for ${name} in ${expr(items, depth: depth)} ${block(body, depth: depth)}"
        },
        Stmt.Return(value, pos: _) => {
            match value {
                Some(e) => "return ${expr(e, depth: depth)};",
                None => "return;",
            }
        },
        Stmt.Block(body) => block(body, depth: depth),
        Stmt.Eval(expr: e) => "${expr(e, depth: depth)};",
    }
    "${pad}${text}\n"
}

/// `if ... { ... }`, then ` else if ...` for an else body that is just one `if`, or
/// ` else { ... }`.
fn if_chain(
    cond: Expr,
    then_body: List[Stmt],
    else_body: Option[List[Stmt]],
    depth: Int,
) -> String {
    let head = "if ${expr(cond, depth: depth)} ${block(then_body, depth: depth)}"
    match else_body {
        None => head,
        Some(body) => {
            if body.len() == 1 {
                match body[0] {
                    Stmt.If(cond: c, then_body: t, else_body: e, pos: _) => {
                        return "${head} else ${if_chain(c, then_body: t, else_body: e, depth: depth)}"
                    },
                    Stmt.Let(..) | Stmt.Assign(..) | Stmt.FnDecl(..) | Stmt.While(..) | Stmt.For(..) | Stmt.Return(..) | Stmt.Block(..) | Stmt.Eval(..) => {},
                }
            }
            "${head} else ${block(body, depth: depth)}"
        },
    }
}

/// `{`, the statements one level deeper, then `}` at `depth` (with no newline after it).
fn block(body: List[Stmt], depth: Int) -> String {
    var out = "{\n"
    for s in body {
        out = out + statement(s, depth: depth + 1)
    }
    out + indent(depth) + "}"
}

fn param_list(params: List[Param]) -> String {
    params.map(fn(p) => p.name).join(", ")
}

/// How tightly an expression binds, on the levels of `prec`.
fn expr_level(e: Expr) -> Int {
    match e {
        Expr.Binary(op, ..) => level(op),
        Expr.Unary(op, ..) => {
            match op {
                UnOp.Neg => LEVEL_NEG,
                UnOp.Not => LEVEL_NOT,
            }
        },
        Expr.Int(..) | Expr.Str(..) | Expr.Bool(..) | Expr.Nil(..) | Expr.Name(..) | Expr.ListLit(..) | Expr.Func(..) | Expr.Call(..) | Expr.Index(..) => {
            LEVEL_POSTFIX
        },
    }
}

/// An expression in a statement at `depth`; the body of a function literal goes one level deeper.
fn expr(e: Expr, depth: Int) -> String {
    match e {
        Expr.Int(value, pos: _) => "${value}",
        Expr.Str(value, pos: _) => quote(value),
        Expr.Bool(value, pos: _) => if value { "true" } else { "false" },
        Expr.Nil(..) => "nil",
        Expr.Name(name, pos: _) => name,
        Expr.ListLit(items, pos: _) => "[${items.map(fn(i) => expr(i, depth: depth)).join(", ")}]",
        Expr.Func(params, body, pos: _) => "fn(${param_list(params)}) ${block(body, depth: depth)}",
        Expr.Unary(op, operand, pos: _) => {
            match op {
                UnOp.Neg => "-${operand_text(operand, min: LEVEL_NEG, depth: depth)}",
                UnOp.Not => "not ${operand_text(operand, min: LEVEL_NOT, depth: depth)}",
            }
        },
        Expr.Binary(op, left, right, pos: _) => {
            // The minimum levels of the operands, from the grouping of the operator: `**` groups to
            // the right, comparisons don't chain, and the other operators group to the left.
            let p = level(op)
            let (left_min, right_min) = match op {
                BinOp.Pow => (LEVEL_POSTFIX, LEVEL_NEG),
                BinOp.Eq | BinOp.Ne | BinOp.Lt | BinOp.Le | BinOp.Gt | BinOp.Ge => (p + 1, p + 1),
                _ => (p, p + 1),
            }
            let a = operand_text(left, min: left_min, depth: depth)
            let b = operand_text(right, min: right_min, depth: depth)
            "${a} ${symbol(op)} ${b}"
        },
        Expr.Call(callee, args, pos: _) => {
            let f = operand_text(callee, min: LEVEL_POSTFIX, depth: depth)
            "${f}(${args.map(fn(a) => expr(a, depth: depth)).join(", ")})"
        },
        Expr.Index(target, index, pos: _) => {
            "${operand_text(target, min: LEVEL_POSTFIX, depth: depth)}[${expr(index, depth: depth)}]"
        },
    }
}

/// An operand written in parentheses when it binds less tightly than `min`.
fn operand_text(e: Expr, min: Int, depth: Int) -> String {
    let text = expr(e, depth: depth)
    if expr_level(e) < min { "(${text})" } else { text }
}
```

```glass path=src/evaluator.gls
use errors.{Diagnostic, fail}
use frames.{Frames}
use natives.{BUILTINS, arity_message, call_builtin, print_line}
use ops.{binary, unary}
use position.{Pos}
use syntax.{BinOp, Expr, Param, Stmt}
use values.{Value, type_name}

/// The frame of the program's top level. Frame 0, around it, holds the builtins.
const GLOBALS: Int = 1

/// How a statement finished.
enum Flow {
    Normal,
    /// A `return` ran, with this value.
    Return(value: Value),
}

/// A running program: its frames, the scope depths the resolver found, and the output so far.
pub struct Machine {
    frames: Frames,
    depths: Map[Pos, Int],
    out: String,
    /// The `id` of the next function value created.
    next_id: Int,
}

impl Machine {
    /// A machine with the builtins defined and an empty top-level frame.
    pub fn new(depths: Map[Pos, Int]) -> Self {
        var frames = Frames.new()
        let builtins = frames.open(parent: -1)
        for name in BUILTINS {
            frames.define(frame: builtins, name: name, value: Value.Builtin(name: name))
        }
        let _ = frames.open(parent: builtins)
        Machine { frames: frames, depths: depths, out: "", next_id: 0 }
    }

    /// Runs a resolved program's statements in the top-level frame.
    pub fn run(var self, program: List[Stmt]) -> Result[(), Diagnostic] {
        let _ = self.statements(program, env: GLOBALS)?
        Ok(())
    }

    fn statements(var self, body: List[Stmt], env: Int) -> Result[Flow, Diagnostic] {
        for s in body {
            match self.statement(s, env: env)? {
                Flow.Return(value) => return Ok(Flow.Return(value: value)),
                Flow.Normal => {},
            }
        }
        Ok(Flow.Normal)
    }

    /// Runs a block's statements in a new frame inside `env`.
    fn block(var self, body: List[Stmt], env: Int) -> Result[Flow, Diagnostic] {
        let inner = self.frames.open(parent: env)
        self.statements(body, env: inner)
    }

    fn statement(var self, s: Stmt, env: Int) -> Result[Flow, Diagnostic] {
        match s {
            Stmt.Let(name, value, pos: _) => {
                let v = self.eval(value, env: env)?
                self.frames.define(frame: env, name: name, value: v)
                Ok(Flow.Normal)
            },
            Stmt.Assign(name, value, pos) => {
                let v = self.eval(value, env: env)?
                self.frames.set(frame: env, depth: self.depths[pos], name: name, value: v)
                Ok(Flow.Normal)
            },
            Stmt.FnDecl(name, params, body, pos: _) => {
                let f = self.closure(name, params: params, body: body, env: env)
                self.frames.define(frame: env, name: name, value: f)
                Ok(Flow.Normal)
            },
            Stmt.If(cond, then_body, else_body, pos) => {
                if self.condition(cond, env: env, pos: pos)? {
                    return self.block(then_body, env: env)
                }
                match else_body {
                    Some(body) => self.block(body, env: env),
                    None => Ok(Flow.Normal),
                }
            },
            Stmt.While(cond, body, pos) => {
                while self.condition(cond, env: env, pos: pos)? {
                    match self.block(body, env: env)? {
                        Flow.Return(value) => return Ok(Flow.Return(value: value)),
                        Flow.Normal => {},
                    }
                }
                Ok(Flow.Normal)
            },
            Stmt.For(name, items, body, pos) => {
                let list = match self.eval(items, env: env)? {
                    Value.List(items) => items,
                    other => return fail(
                        pos,
                        message: "`for` needs a list, got ${type_name(other)}",
                    ),
                }
                // Each iteration gets a loop variable of its own, in a frame around the body's frame,
                // so a function created in the body keeps the item of its own iteration.
                for item in list {
                    let frame = self.frames.open(parent: env)
                    self.frames.define(frame: frame, name: name, value: item)
                    match self.block(body, env: frame)? {
                        Flow.Return(value) => return Ok(Flow.Return(value: value)),
                        Flow.Normal => {},
                    }
                }
                Ok(Flow.Normal)
            },
            Stmt.Return(value, pos: _) => {
                let v = match value {
                    Some(e) => self.eval(e, env: env)?,
                    None => Value.Nil,
                }
                Ok(Flow.Return(value: v))
            },
            Stmt.Block(body) => self.block(body, env: env),
            Stmt.Eval(expr) => {
                let _ = self.eval(expr, env: env)?
                Ok(Flow.Normal)
            },
        }
    }

    /// An `if` or `while` condition, which must be a bool. `pos` is the keyword's position.
    fn condition(var self, cond: Expr, env: Int, pos: Pos) -> Result[Bool, Diagnostic] {
        match self.eval(cond, env: env)? {
            Value.Bool(value) => Ok(value),
            other => fail(pos, message: "condition must be a bool, got ${type_name(other)}"),
        }
    }

    fn closure(var self, name: String, params: List[Param], body: List[Stmt], env: Int) -> Value {
        self.next_id += 1
        Value.Closure(id: self.next_id, name: name, params: params, body: body, env: env)
    }

    fn eval(var self, e: Expr, env: Int) -> Result[Value, Diagnostic] {
        match e {
            Expr.Int(value, pos: _) => Ok(Value.Int(value: value)),
            Expr.Str(value, pos: _) => Ok(Value.Str(value: value)),
            Expr.Bool(value, pos: _) => Ok(Value.Bool(value: value)),
            Expr.Nil(..) => Ok(Value.Nil),
            Expr.Name(name, pos) => {
                let depth = self.depths[pos]
                Ok(
                    self.frames.get(frame: env, depth: depth, name: name).expect("the resolver checked it"),
                )
            },
            Expr.ListLit(items, pos: _) => {
                var values: List[Value] = []
                for item in items {
                    values.push(self.eval(item, env: env)?)
                }
                Ok(Value.List(items: values))
            },
            Expr.Func(params, body, pos: _) => Ok(
                self.closure("", params: params, body: body, env: env),
            ),
            Expr.Unary(op, operand, pos) => {
                let v = self.eval(operand, env: env)?
                unary(op, operand: v, pos: pos)
            },
            Expr.Binary(op, left, right, pos) => {
                if op == BinOp.And || op == BinOp.Or {
                    return self.logical(op, left: left, right: right, env: env, pos: pos)
                }
                let a = self.eval(left, env: env)?
                let b = self.eval(right, env: env)?
                binary(op, left: a, right: b, pos: pos)
            },
            Expr.Call(callee, args, pos) => {
                let f = self.eval(callee, env: env)?
                var values: List[Value] = []
                for arg in args {
                    values.push(self.eval(arg, env: env)?)
                }
                self.call(f, args: values, pos: pos)
            },
            Expr.Index(target, index, pos) => {
                let t = self.eval(target, env: env)?
                let i = self.eval(index, env: env)?
                index_value(target: t, index: i, pos: pos)
            },
        }
    }

    /// `and` and `or`: the left operand decides alone when it can, and the right one isn't
    /// evaluated then. Both must be bools.
    fn logical(
        var self,
        op: BinOp,
        left: Expr,
        right: Expr,
        env: Int,
        pos: Pos,
    ) -> Result[Value, Diagnostic] {
        let word = if op == BinOp.And { "and" } else { "or" }
        let a = expect_bool(self.eval(left, env: env)?, word: word, pos: pos)?
        if (op == BinOp.And && !a) || (op == BinOp.Or && a) {
            return Ok(Value.Bool(value: a))
        }
        let b = expect_bool(self.eval(right, env: env)?, word: word, pos: pos)?
        Ok(Value.Bool(value: b))
    }

    fn call(var self, f: Value, args: List[Value], pos: Pos) -> Result[Value, Diagnostic] {
        match f {
            Value.Builtin(name) => {
                if name == "print" {
                    self.out = self.out + print_line(args)
                    return Ok(Value.Nil)
                }
                call_builtin(name, args: args, pos: pos)
            },
            Value.Closure(id: _, name: _, params, body, env) => {
                if args.len() != params.len() {
                    return fail(
                        pos,
                        message: arity_message(expected: params.len(), got: args.len()),
                    )
                }
                let frame = self.frames.open(parent: env)
                for (p, v) in params.zip(args) {
                    self.frames.define(frame: frame, name: p.name, value: v)
                }
                match self.statements(body, env: frame)? {
                    Flow.Return(value) => Ok(value),
                    Flow.Normal => Ok(Value.Nil),
                }
            },
            other => fail(pos, message: "cannot call ${type_name(other)}"),
        }
    }
}

fn expect_bool(v: Value, word: String, pos: Pos) -> Result[Bool, Diagnostic] {
    match v {
        Value.Bool(value) => Ok(value),
        other => fail(pos, message: "cannot apply `${word}` to ${type_name(other)}"),
    }
}

/// `target[index]` for a list or a string (whose items are one-character strings).
fn index_value(target: Value, index: Value, pos: Pos) -> Result[Value, Diagnostic] {
    let length = match target {
        Value.List(items) => items.len(),
        Value.Str(value) => value.len(),
        other => return fail(pos, message: "cannot index ${type_name(other)}"),
    }
    let i = match index {
        Value.Int(value) => value,
        other => return fail(pos, message: "index must be an int, got ${type_name(other)}"),
    }
    if i < 0 || i >= length {
        return fail(pos, message: "index ${i} is out of range for length ${length}")
    }
    match target {
        Value.List(items) => Ok(items[i]),
        Value.Str(value) => Ok(Value.Str(value: value.slice(start: i, end: i + 1))),
        other => fail(pos, message: "cannot index ${type_name(other)}"),
    }
}
```
