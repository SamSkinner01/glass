//! Tokens produced by the lexer.
//!
//! Comments are not tokens: the lexer collects them separately (see
//! [`crate::ast::Comment`]). Newlines are not tokens either. Instead every
//! token records whether at least one line break precedes it
//! ([`Token::nl_before`]); the parser applies the statement-ending newline rule
//! (PROMPT.md §4.1) using that flag.

use glass_diag::Span;

/// The kind of a token. Keyword variants are prefixed with `Kw`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TokenKind {
    /// An identifier, including `_`, `Self`, `result` and `old`.
    Ident,
    /// An integer literal; the value is in [`TokenValue::Int`].
    Int,
    /// A float literal; the value is in [`TokenValue::Float`].
    Float,
    /// A character literal; the value is in [`TokenValue::Char`].
    Char,
    /// A string literal (plain, raw or multi-line); see [`StrToken`].
    Str,

    KwFn,
    KwLet,
    KwVar,
    KwConst,
    KwIf,
    KwElse,
    KwMatch,
    KwFor,
    KwIn,
    KwWhile,
    KwBreak,
    KwContinue,
    KwReturn,
    KwStruct,
    KwEnum,
    KwImpl,
    KwPub,
    KwUse,
    KwAs,
    KwTest,
    KwRequires,
    KwEnsures,
    KwUses,
    KwScope,
    KwSpawn,
    KwSelf,
    KwTrue,
    KwFalse,

    LParen,
    RParen,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    Comma,
    Dot,
    DotDot,
    DotDotEq,
    Colon,
    /// `::`, only ever valid as foreign syntax (E0008).
    ColonColon,
    Semi,
    Question,
    /// `->`
    Arrow,
    /// `=>`
    FatArrow,
    Eq,
    EqEq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Amp,
    AmpAmp,
    Pipe,
    PipePipe,
    Caret,
    Shl,
    Shr,
    Bang,
    /// `~`, only ever valid as foreign syntax (E0008).
    Tilde,
    PlusEq,
    MinusEq,
    StarEq,
    SlashEq,
    PercentEq,
    AmpEq,
    PipeEq,
    CaretEq,
    ShlEq,
    ShrEq,

    /// A character the lexer could not use; it already reported E0001.
    Error,
    /// End of input (or end of an interpolation's tokens).
    Eof,
    /// Never produced by the lexer: the parser reports this kind for a token
    /// that starts a line where the newline ends the statement (§4.1), so
    /// constructs can't silently run on across such a line break.
    Newline,
}

/// The 28 keywords, in the order of PROMPT.md §4.1.
pub const KEYWORDS: &[(&str, TokenKind)] = &[
    ("fn", TokenKind::KwFn),
    ("let", TokenKind::KwLet),
    ("var", TokenKind::KwVar),
    ("const", TokenKind::KwConst),
    ("if", TokenKind::KwIf),
    ("else", TokenKind::KwElse),
    ("match", TokenKind::KwMatch),
    ("for", TokenKind::KwFor),
    ("in", TokenKind::KwIn),
    ("while", TokenKind::KwWhile),
    ("break", TokenKind::KwBreak),
    ("continue", TokenKind::KwContinue),
    ("return", TokenKind::KwReturn),
    ("struct", TokenKind::KwStruct),
    ("enum", TokenKind::KwEnum),
    ("impl", TokenKind::KwImpl),
    ("pub", TokenKind::KwPub),
    ("use", TokenKind::KwUse),
    ("as", TokenKind::KwAs),
    ("test", TokenKind::KwTest),
    ("requires", TokenKind::KwRequires),
    ("ensures", TokenKind::KwEnsures),
    ("uses", TokenKind::KwUses),
    ("scope", TokenKind::KwScope),
    ("spawn", TokenKind::KwSpawn),
    ("self", TokenKind::KwSelf),
    ("true", TokenKind::KwTrue),
    ("false", TokenKind::KwFalse),
];

/// Looks up a keyword by its spelling.
pub fn keyword(text: &str) -> Option<TokenKind> {
    KEYWORDS.iter().find(|(k, _)| *k == text).map(|(_, t)| *t)
}

impl TokenKind {
    /// True for the binary operators of the expression grammar (not
    /// assignment operators).
    pub fn is_binary_op(self) -> bool {
        use TokenKind::*;
        matches!(
            self,
            Plus | Minus
                | Star
                | Slash
                | Percent
                | Shl
                | Shr
                | Amp
                | Caret
                | Pipe
                | DotDot
                | DotDotEq
                | EqEq
                | Ne
                | Lt
                | Le
                | Gt
                | Ge
                | AmpAmp
                | PipePipe
        )
    }

    /// True for `=` and the compound assignment operators.
    pub fn is_assign_op(self) -> bool {
        use TokenKind::*;
        matches!(self, Eq | PlusEq | MinusEq | StarEq | SlashEq | PercentEq | AmpEq | PipeEq | CaretEq | ShlEq | ShrEq)
    }

    /// True if a line ending with this token continues on the next line
    /// (rule (b) of §4.1, plus opening brackets).
    pub fn continues_line(self) -> bool {
        use TokenKind::*;
        self.is_binary_op() || self.is_assign_op() || matches!(self, Comma | FatArrow | Arrow | LParen | LBracket | LBrace)
    }

    /// True if a line starting with this token continues the previous line
    /// (rule (c) of §4.1): `.`, `else`, or a binary operator other than `-`.
    pub fn continues_previous_line(self) -> bool {
        matches!(self, TokenKind::Dot | TokenKind::KwElse) || (self.is_binary_op() && self != TokenKind::Minus)
    }

    /// True for keyword tokens.
    pub fn is_keyword(self) -> bool {
        KEYWORDS.iter().any(|(_, k)| *k == self)
    }

    /// The fixed spelling of a punctuation or keyword token.
    pub fn spelling(self) -> Option<&'static str> {
        use TokenKind::*;
        if let Some((s, _)) = KEYWORDS.iter().find(|(_, k)| *k == self) {
            return Some(s);
        }
        Some(match self {
            LParen => "(",
            RParen => ")",
            LBracket => "[",
            RBracket => "]",
            LBrace => "{",
            RBrace => "}",
            Comma => ",",
            Dot => ".",
            DotDot => "..",
            DotDotEq => "..=",
            Colon => ":",
            ColonColon => "::",
            Semi => ";",
            Question => "?",
            Arrow => "->",
            FatArrow => "=>",
            Eq => "=",
            EqEq => "==",
            Ne => "!=",
            Lt => "<",
            Le => "<=",
            Gt => ">",
            Ge => ">=",
            Plus => "+",
            Minus => "-",
            Star => "*",
            Slash => "/",
            Percent => "%",
            Amp => "&",
            AmpAmp => "&&",
            Pipe => "|",
            PipePipe => "||",
            Caret => "^",
            Shl => "<<",
            Shr => ">>",
            Bang => "!",
            Tilde => "~",
            PlusEq => "+=",
            MinusEq => "-=",
            StarEq => "*=",
            SlashEq => "/=",
            PercentEq => "%=",
            AmpEq => "&=",
            PipeEq => "|=",
            CaretEq => "^=",
            ShlEq => "<<=",
            ShrEq => ">>=",
            _ => return None,
        })
    }
}

/// The payload of a literal token.
#[derive(Clone, Debug, PartialEq)]
pub enum TokenValue {
    None,
    /// `None` when the literal doesn't fit in 64 bits.
    Int(Option<u64>),
    Float(f64),
    Char(char),
    Str(Box<StrToken>),
}

/// One token.
#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
    /// At least one line break separates this token from the previous one
    /// (comments in between don't matter).
    pub nl_before: bool,
    pub value: TokenValue,
}

/// Which kind of string literal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StrKind {
    /// `"..."`
    Plain,
    /// `r"..."`: no escapes, no interpolation.
    Raw,
    /// `"""..."""`: interpolates and strips the closing delimiter's indentation.
    Multiline,
}

/// A lexed string literal: its cooked text pieces and the tokens of each
/// `${...}` interpolation.
#[derive(Clone, Debug, PartialEq)]
pub struct StrToken {
    pub kind: StrKind,
    pub parts: Vec<StrTokPart>,
    pub suspects: Vec<crate::ast::Suspect>,
}

/// One piece of a lexed string.
#[derive(Clone, Debug, PartialEq)]
pub enum StrTokPart {
    /// Literal text with escapes processed.
    Text { value: String, span: Span },
    /// `${...}`: the tokens between the braces, ending with an `Eof` token
    /// positioned at the closing brace. `span` covers `${` through `}`.
    Interp { tokens: Vec<Token>, span: Span },
}
