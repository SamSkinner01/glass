The bugs: `\{{` skipped too few characters, lookup searched outermost frames first, `escape` didn't mark the text as escaped, and comments broke positions (and split adjacent text).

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

    /// Looks up a dotted name, given as its parts ([] for `.`). The first part is searched for
    /// from the innermost frame outward.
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
    /// HTML-escapes the text.
    Escape,
    /// Leaves the text as it is.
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

/// Splits a template into text and tags.
/// - A tag runs from `{{` to the next `}}`. A tag whose trimmed text starts with `!` is a comment:
///   it may span lines and produces no token.
/// - `\{{` is the text `{{`, and starts no tag. A `\` anywhere else is an ordinary character.
/// - `}}` outside a tag is ordinary text.
/// Adjacent text is merged into one token.
pub fn tokenize(source: String) -> Result[List[Token], TemplateError] {
    let chars = source.chars()
    var tokens: List[Token] = []
    var text = ""
    var pos = start()
    var i = 0
    while i < chars.len() {
        var next = i + 1
        if chars[i] == '\\' && opens_tag(chars, at: i + 1) {
            text = text + "{{"
            next = i + 3
        } else if !opens_tag(chars, at: i) {
            text = text + "${chars[i]}"
        } else {
            let end = closing(chars, from: i + 2).ok_or(TemplateError.UnclosedTag(pos: pos))?
            let body = join(chars.slice(start: i + 2, end: end)).trim()
            if body.is_empty() {
                return Err(TemplateError.EmptyTag(pos: pos))
            }
            if body.starts_with("!") {
                // A comment: step over all of it, counting every character.
                pos = advance(pos, text: join(chars.slice(start: i, end: end + 2)))
                i = end + 2
                continue
            }
            if !text.is_empty() {
                tokens.push(Token.Text(text: text))
                text = ""
            }
            tokens.push(Token.Tag(body: body, pos: pos))
            next = end + 2
        }
        pos = advance(pos, text: join(chars.slice(start: i, end: next)))
        i = next
    }
    if !text.is_empty() {
        tokens.push(Token.Text(text: text))
    }
    Ok(tokens)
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
