Three bugs: the last word was never flushed at the end of input, `<=` was missing from the two-character operators, and an escape sequence advanced by one character instead of two.

```glass path=src/lexer.gls
/// One token of the expression language.
pub enum Token {
    Number(text: String),
    Ident(name: String),
    Str(value: String),
    Op(symbol: String),
    LParen,
    RParen,
}

/// Why a source text couldn't be tokenized. Positions are 0-based character indices.
pub enum LexError {
    UnexpectedChar(ch: Char, position: Int),
    UnterminatedString(position: Int),
    BadEscape(position: Int),
}

/// Splits `source` into tokens.
pub fn tokenize(source: String) -> Result[List[Token], LexError] {
    let chars = source.chars()
    var tokens: List[Token] = []
    var word = ""
    var word_start = 0
    var i = 0
    while i < chars.len() {
        let c = chars[i]
        if is_word_char(c) {
            if word.is_empty() {
                word_start = i
            }
            word = word + "${c}"
            i += 1
            continue
        }
        if !word.is_empty() {
            tokens.push(classify(word, start: word_start)?)
            word = ""
        }
        if c == ' ' || c == '\t' || c == '\r' || c == '\n' {
            i += 1
        } else if c == '#' {
            while i < chars.len() && chars[i] != '\n' {
                i += 1
            }
        } else if c == '(' {
            tokens.push(Token.LParen)
            i += 1
        } else if c == ')' {
            tokens.push(Token.RParen)
            i += 1
        } else if c == '"' {
            let (value, next) = read_string(chars, start: i)?
            tokens.push(Token.Str(value: value))
            i = next
        } else {
            let two = if i + 1 < chars.len() { "${c}${chars[i + 1]}" } else { "" }
            if two_char_ops().contains(two) {
                tokens.push(Token.Op(symbol: two))
                i += 2
            } else if "+-*/%=!<>".contains("${c}") {
                tokens.push(Token.Op(symbol: "${c}"))
                i += 1
            } else {
                return Err(LexError.UnexpectedChar(ch: c, position: i))
            }
        }
    }
    if !word.is_empty() {
        tokens.push(classify(word, start: word_start)?)
    }
    Ok(tokens)
}

fn two_char_ops() -> List[String] {
    ["==", "!=", "<=", ">=", "&&", "||"]
}

fn is_word_char(c: Char) -> Bool {
    (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || c.is_digit() || c == '_' || c == '.'
}

/// Turns a run of word characters that started at `start` into a number or an identifier.
fn classify(word: String, start: Int) -> Result[Token, LexError] {
    let chars = word.chars()
    if !chars[0].is_digit() {
        for (j, ch) in chars.enumerate() {
            if ch == '.' {
                return Err(LexError.UnexpectedChar(ch: ch, position: start + j))
            }
        }
        return Ok(Token.Ident(name: word))
    }
    var j = 0
    while j < chars.len() && chars[j].is_digit() {
        j += 1
    }
    if j + 1 < chars.len() && chars[j] == '.' && chars[j + 1].is_digit() {
        j += 1
        while j < chars.len() && chars[j].is_digit() {
            j += 1
        }
    }
    if j < chars.len() {
        return Err(LexError.UnexpectedChar(ch: chars[j], position: start + j))
    }
    Ok(Token.Number(text: word))
}

/// Reads the string literal whose opening quote is at `start`. Returns its value and the
/// position just after the closing quote.
fn read_string(chars: List[Char], start: Int) -> Result[(String, Int), LexError] {
    var value = ""
    var i = start + 1
    while i < chars.len() {
        let c = chars[i]
        if c == '"' {
            return Ok((value, i + 1))
        }
        if c == '\\' {
            if i + 1 >= chars.len() {
                return Err(LexError.UnterminatedString(position: start))
            }
            let decoded = match chars[i + 1] {
                '"' => '"',
                '\\' => '\\',
                'n' => '\n',
                't' => '\t',
                _ => return Err(LexError.BadEscape(position: i)),
            }
            value = value + "${decoded}"
            i += 2
        } else {
            value = value + "${c}"
            i += 1
        }
    }
    Err(LexError.UnterminatedString(position: start))
}
```
