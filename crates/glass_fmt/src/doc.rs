//! A small pretty-printing document algebra (Wadler/prettier style).
//!
//! A [`Doc`] describes text with optional line breaks. A [`Doc::Group`] is
//! printed flat (every `Line` a space, every `SoftLine` nothing) when it fits
//! in the remaining width and contains no forced break; otherwise its breaks
//! become newlines. `HardLine` and `LineSuffix` (a trailing `//` comment)
//! force every enclosing group to break.

/// A document.
#[derive(Clone, Debug)]
pub enum Doc {
    Nil,
    /// Text without newlines.
    Text(String),
    /// A space when flat, a newline when broken.
    Line,
    /// Nothing when flat, a newline when broken.
    SoftLine,
    /// Always a newline; breaks enclosing groups.
    HardLine,
    /// Always a newline, but doesn't break enclosing groups (inside `"""` strings).
    LiteralLine,
    /// Indents the line breaks inside by one level.
    Indent(Box<Doc>),
    /// Flat if it fits; `bool` is set when it must break.
    Group(Box<Doc>, bool),
    Concat(Vec<Doc>),
    /// `(broken, flat)`: chooses by the enclosing group's mode.
    IfBreak(Box<Doc>, Box<Doc>),
    /// Text printed just before the next newline (a trailing comment).
    LineSuffix(String),
    /// A space when flat. When broken, a space if the next `usize` columns still fit on
    /// the line, otherwise a newline: rows of short list elements (rustfmt's layout).
    FillLine(usize),
}

pub fn text(s: impl Into<String>) -> Doc {
    Doc::Text(s.into())
}
pub fn concat(v: Vec<Doc>) -> Doc {
    Doc::Concat(v)
}
pub fn group(d: Doc) -> Doc {
    Doc::Group(Box::new(d), false)
}
pub fn indent(d: Doc) -> Doc {
    Doc::Indent(Box::new(d))
}
pub fn if_break(broken: Doc, flat: Doc) -> Doc {
    Doc::IfBreak(Box::new(broken), Box::new(flat))
}

/// Marks groups that contain forced breaks. Returns true if `d` contains one.
fn propagate(d: &mut Doc) -> bool {
    match d {
        Doc::HardLine | Doc::LineSuffix(_) => true,
        Doc::Nil | Doc::Text(_) | Doc::Line | Doc::SoftLine | Doc::LiteralLine | Doc::FillLine(_) => false,
        Doc::Indent(inner) => propagate(inner),
        Doc::Group(inner, broken) => {
            let b = propagate(inner);
            *broken = *broken || b;
            b
        }
        Doc::Concat(v) => {
            let mut any = false;
            for x in v {
                any |= propagate(x);
            }
            any
        }
        Doc::IfBreak(a, b) => {
            let x = propagate(a);
            let y = propagate(b);
            x || y
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Flat,
    Break,
}

const INDENT: usize = 4;

/// Renders `doc` with the given line width.
pub fn render(mut doc: Doc, width: usize) -> String {
    propagate(&mut doc);
    let mut out = String::new();
    let mut col = 0usize;
    let mut pending_indent: Option<usize> = Some(0);
    let mut suffix: Vec<String> = Vec::new();
    let mut stack: Vec<(usize, Mode, &Doc)> = vec![(0, Mode::Break, &doc)];
    while let Some((ind, mode, d)) = stack.pop() {
        match d {
            Doc::Nil => {}
            Doc::Text(s) => {
                if s.is_empty() {
                    continue;
                }
                if let Some(n) = pending_indent.take() {
                    out.extend(std::iter::repeat_n(' ', n));
                    col = n;
                }
                out.push_str(s);
                col += s.chars().count();
            }
            Doc::Concat(v) => {
                for x in v.iter().rev() {
                    stack.push((ind, mode, x));
                }
            }
            Doc::Indent(inner) => stack.push((ind + INDENT, mode, inner)),
            Doc::Group(inner, broken) => {
                if mode == Mode::Flat && !*broken {
                    stack.push((ind, Mode::Flat, inner));
                } else if *broken {
                    stack.push((ind, Mode::Break, inner));
                } else {
                    let rem = width as isize - col as isize;
                    let m = if fits(inner, &stack, rem) { Mode::Flat } else { Mode::Break };
                    stack.push((ind, m, inner));
                }
            }
            Doc::IfBreak(b, f) => stack.push((ind, mode, if mode == Mode::Break { b } else { f })),
            Doc::LineSuffix(s) => suffix.push(s.clone()),
            Doc::FillLine(next) if mode == Mode::Flat || col + 1 + next <= width => {
                let _ = next;
                out.push(' ');
                col += 1;
            }
            Doc::Line | Doc::SoftLine if mode == Mode::Flat => {
                if matches!(d, Doc::Line) {
                    if let Some(n) = pending_indent.take() {
                        out.extend(std::iter::repeat_n(' ', n));
                        col = n;
                    }
                    out.push(' ');
                    col += 1;
                }
            }
            Doc::Line | Doc::SoftLine | Doc::HardLine | Doc::LiteralLine | Doc::FillLine(_) => {
                for s in suffix.drain(..) {
                    out.push_str(&s);
                }
                if !matches!(d, Doc::LiteralLine) {
                    while out.ends_with(' ') {
                        out.pop();
                    }
                }
                out.push('\n');
                col = 0;
                pending_indent = Some(ind);
            }
        }
    }
    for s in suffix.drain(..) {
        out.push_str(&s);
    }
    out
}

/// Does `doc`, printed flat, fit in `rem` columns, together with whatever
/// follows it up to the next possible line break?
fn fits(doc: &Doc, rest: &[(usize, Mode, &Doc)], mut rem: isize) -> bool {
    let mut stack: Vec<(Mode, &Doc)> = vec![(Mode::Flat, doc)];
    let mut rest_i = rest.len();
    loop {
        if rem < 0 {
            return false;
        }
        let (mode, d) = match stack.pop() {
            Some(x) => x,
            None => {
                if rest_i == 0 {
                    return true;
                }
                rest_i -= 1;
                (rest[rest_i].1, rest[rest_i].2)
            }
        };
        match d {
            Doc::Nil | Doc::LineSuffix(_) => {}
            Doc::Text(s) => rem -= s.chars().count() as isize,
            Doc::Concat(v) => {
                for x in v.iter().rev() {
                    stack.push((mode, x));
                }
            }
            Doc::Indent(inner) => stack.push((mode, inner)),
            Doc::Group(inner, broken) => stack.push((if *broken { Mode::Break } else { mode }, inner)),
            Doc::IfBreak(b, f) => stack.push((mode, if mode == Mode::Break { b } else { f })),
            Doc::Line | Doc::FillLine(_) => {
                if mode == Mode::Break {
                    return true;
                }
                rem -= 1;
            }
            Doc::SoftLine => {
                if mode == Mode::Break {
                    return true;
                }
            }
            Doc::HardLine | Doc::LiteralLine => return true,
        }
    }
}
