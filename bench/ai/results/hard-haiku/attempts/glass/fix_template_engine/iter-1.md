```glass path=src/lexer.gls
use errors.{TemplateError}
use source.{Pos, advance, start}

/// A piece of a template's source.
pub enum Token {
    /// Text to copy to the output, with each `\{{` already turned into `{{`.
    Text(text: String),
    /// A tag other than a comment: the text between `{{` and `}}`, trimmed, and where its `{{` is.
    Tag(body: String, pos: Pos),
}

/// Splits a template into text and tags, and reports the first problem in the lexing, if any. The
/// tokens are those before that problem, so the parser can report an earlier error first.
/// - A tag runs from `{{` to the next `}}`. A tag whose trimmed text starts with `!` is a comment:
///   it may span lines and produces no token.
/// - `\{{` is the text `{{`, and starts no tag. A `\` anywhere else is an ordinary character.
/// - `}}` outside a tag is ordinary text.
pub fn scan(source: String) -> (List[Token], Option[TemplateError]) {
    let chars = source.chars()
    var tokens: List[Token] = []
    var text = ""
    var pos = start()
    var i = 0
    while i < chars.len() {
        if chars[i] == '\\' && opens_tag(chars, at: i + 1) {
            text = text + "{{"
            pos = advance(pos, text: "\\{{")
            i += 3
        } else if !opens_tag(chars, at: i) {
            text = text + "${chars[i]}"
            pos = advance(pos, text: "${chars[i]}")
            i += 1
        } else {
            match closing(chars, from: i + 2) {
                None => return (tokens, Some(TemplateError.UnclosedTag(pos: pos))),
                Some(end) => {
                    let body = join(chars.slice(start: i + 2, end: end)).trim()
                    if body.is_empty() {
                        return (tokens, Some(TemplateError.EmptyTag(pos: pos)))
                    }
                    if !text.is_empty() {
                        tokens.push(Token.Text(text: text))
                        text = ""
                    }
                    if !body.starts_with("!") {
                        tokens.push(Token.Tag(body: body, pos: pos))
                    }
                    pos = advance(pos, text: join(chars.slice(start: i, end: end + 2)))
                    i = end + 2
                },
            }
        }
    }
    if !text.is_empty() {
        tokens.push(Token.Text(text: text))
    }
    (tokens, None)
}

/// Splits a template into text and tags, or gives the first lexing error.
pub fn tokenize(source: String) -> Result[List[Token], TemplateError] {
    match scan(source) {
        (tokens, None) => Ok(tokens),
        (_, Some(error)) => Err(error),
    }
}

fn opens_tag(chars: List[Char], at: Int) -> Bool {
    at + 1 < chars.len() && chars[at] == '{' && chars[at + 1] == '{'
}

/// The index of the first `}}` at or after `from`.
fn closing(chars: List[Char], from: Int) -> Option[Int] {
    var i = from
    while i + 1 < chars.len() {
        if chars[i] == '}' && chars[i + 1] == '}' {
            return Some(i)
        }
        i += 1
    }
    None
}

fn join(chars: List[Char]) -> String {
    chars.map(fn(c) => "${c}").join("")
}
```


```glass path=src/template.gls
use errors.{TemplateError, explain}
use lexer.{scan}
use parser.{Node, parse}
use renderer.{render_nodes}
use context.{Context}
use value.{Value}

/// A compiled template, ready to render with any data.
pub struct Template {
    nodes: List[Node],
}

/// Compiles a template's source. The first problem in the source is the one reported: a lexing
/// error is reported only when no parse error comes before it (an unclosed section at the end is
/// not reported ahead of it, since the template may still close it).
pub fn compile_template(source: String) -> Result[Template, TemplateError] {
    let (tokens, problem) = scan(source)
    match problem {
        None => Ok(Template { nodes: parse(tokens)? }),
        Some(error) => match parse(tokens) {
            Ok(_) => Err(error),
            Err(TemplateError.Unclosed(..)) => Err(error),
            Err(earlier) => Err(earlier),
        },
    }
}

/// Renders a compiled template with `data` as the outermost frame.
pub fn render(template: Template, data: Value) -> Result[String, TemplateError] {
    render_nodes(template.nodes, ctx: Context.new(data))
}

/// Compiles and renders in one step; an error is given as `explain` puts it.
pub fn render_string(source: String, data: Value) -> Result[String, String] {
    let template = compile_template(source).map_err(explain)?
    render(template, data: data).map_err(explain)
}
```


```glass path=src/context.gls
use value.{Value}

/// The values a template can see while it renders: the data, then the value of each section
/// entered, innermost last.
pub struct Context {
    frames: List[Value],
}

impl Context {
    /// The context at the top of a template: just the data.
    pub fn new(root: Value) -> Self {
        Context { frames: [root] }
    }

    /// This context with `value` as the innermost frame.
    pub fn with(self, value: Value) -> Context {
        Context { frames: self.frames + [value] }
    }

    /// The innermost frame's value, which `.` names.
    pub fn current(self) -> Value {
        self.frames[self.frames.len() - 1]
    }

    /// Looks up a dotted name, given as its parts ([] for `.`). The first part is searched for from
    /// the innermost frame outward; later parts must be fields of the value found, with no fallback.
    pub fn lookup(self, path: List[String]) -> Option[Value] {
        if path.is_empty() {
            return Some(self.current())
        }
        for frame in self.frames.reversed() {
            match field(frame, name: path[0]) {
                Some(found) => return descend(found, path: path.skip(1)),
                None => {},
            }
        }
        None
    }
}

fn descend(value: Value, path: List[String]) -> Option[Value] {
    var current = value
    for name in path {
        current = field(current, name: name)?
    }
    Some(current)
}

fn field(value: Value, name: String) -> Option[Value] {
    match value {
        Value.Record(fields) => fields.get(name),
        Value.Text(..) | Value.Number(..) | Value.Flag(..) | Value.Items(..) => None,
    }
}
```


```glass path=src/filters.gls
/// A filter in a variable tag: `{{ name | upper | default:none }}`.
pub enum Filter {
    Upper,
    Lower,
    Trim,
    /// Replaces empty text (or a missing value) with `text`.
    Default(text: String),
    /// HTML-escapes the text, and marks it as escaped.
    Escape,
    /// Leaves the text as it is, and marks it as escaped.
    Raw,
}

/// The text of a variable while its filters run, and whether it's already escaped (or raw).
pub struct Piece {
    text: String,
    escaped: Bool,
}

/// Reads a filter as written between `|`s, already trimmed: `upper`, `lower`, `trim`, `escape`,
/// `raw`, or `default:TEXT`, where TEXT is the rest of the filter with surrounding whitespace removed.
pub fn parse_filter(text: String) -> Option[Filter] {
    match text {
        "upper" => Some(Filter.Upper),
        "lower" => Some(Filter.Lower),
        "trim" => Some(Filter.Trim),
        "escape" => Some(Filter.Escape),
        "raw" => Some(Filter.Raw),
        other => {
            if other.starts_with("default:") {
                Some(Filter.Default(text: other.slice(start: 8, end: other.len()).trim()))
            } else {
                None
            }
        },
    }
}

/// Runs one filter.
pub fn apply(filter: Filter, piece: Piece) -> Piece {
    match filter {
        Filter.Upper => Piece { text: piece.text.to_upper(), escaped: piece.escaped },
        Filter.Lower => Piece { text: piece.text.to_lower(), escaped: piece.escaped },
        Filter.Trim => Piece { text: piece.text.trim(), escaped: piece.escaped },
        Filter.Default(text) => {
            if piece.text.is_empty() { Piece { text: text, escaped: piece.escaped } } else { piece }
        },
        Filter.Escape => Piece { text: html_escape(piece.text), escaped: true },
        Filter.Raw => Piece { text: piece.text, escaped: true },
    }
}

/// Whether a filter is `default`, which lets a variable have no value.
pub fn is_default(filter: Filter) -> Bool {
    match filter {
        Filter.Default(..) => true,
        Filter.Upper | Filter.Lower | Filter.Trim | Filter.Escape | Filter.Raw => false,
    }
}

/// Replaces `&`, `<`, `>`, `"` and `'` with `&amp;`, `&lt;`, `&gt;`, `&quot;` and `&#39;`.
pub fn html_escape(text: String) -> String {
    var out = ""
    for c in text.chars() {
        out = out +
            match c {
                '&' => "&amp;",
                '<' => "&lt;",
                '>' => "&gt;",
                '"' => "&quot;",
                '\'' => "&#39;",
                other => "${other}",
            }
    }
    out
}
```


```glass path=src/value.gls
use std.json

/// The data a template is rendered with.
pub enum Value {
    Text(value: String),
    Number(value: Int),
    Flag(value: Bool),
    Items(items: List[Value]),
    Record(fields: Map[String, Value]),
}

/// How a value prints: text as is, a number in decimal, a flag as "true" or "false".
/// Lists and records don't print.
pub fn to_text(value: Value) -> Option[String] {
    match value {
        Value.Text(value) => Some(value),
        Value.Number(value) => Some("${value}"),
        Value.Flag(value) => Some(if value { "true" } else { "false" }),
        Value.Items(..) | Value.Record(..) => None,
    }
}

/// Whether a section shows: false, "", 0 and [] don't; everything else, records included, does.
pub fn truthy(value: Value) -> Bool {
    match value {
        Value.Text(value) => !value.is_empty(),
        Value.Number(value) => value != 0,
        Value.Flag(value) => value,
        Value.Items(items) => !items.is_empty(),
        Value.Record(..) => true,
    }
}

/// Converts JSON text: strings, booleans, arrays and objects map to Text, Flag, Items and Record,
/// and numbers must be whole (Number). `null` and fractional numbers are errors.
pub fn from_json(text: String) -> Result[Value, String] {
    let parsed: json.Value = json.decode(text).map_err(fn(e) => "invalid JSON: ${e}")?
    convert(parsed)
}

fn convert(value: json.Value) -> Result[Value, String] {
    match value {
        json.Value.Null => Err("null is not supported"),
        json.Value.Bool(value) => Ok(Value.Flag(value: value)),
        json.Value.Number(value) => {
            if value != value.floor() || value.abs() > 9.0e18 {
                return Err("${value} is not a whole number")
            }
            Ok(Value.Number(value: value.to_int()))
        },
        json.Value.Text(value) => Ok(Value.Text(value: value)),
        json.Value.Array(items) => {
            var out: List[Value] = []
            for item in items {
                out.push(convert(item)?)
            }
            Ok(Value.Items(items: out))
        },
        json.Value.Object(fields) => {
            var out: Map[String, Value] = [:]
            for e in fields.entries() {
                out[e.key] = convert(e.value)?
            }
            Ok(Value.Record(fields: out))
        },
    }
}
```
