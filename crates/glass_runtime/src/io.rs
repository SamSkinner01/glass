//! `std.io` and the prelude's `print`/`eprint` (the `io` effect, always granted).
//!
//! [`Stdio`] is either the process's real streams or in-memory buffers (for test harnesses
//! that capture output, and for feeding stdin in tests). It is thread-safe. Invalid UTF-8 on
//! stdin is decoded lossily (U+FFFD). Write errors (a closed pipe) are ignored, so
//! `glass run app | head` doesn't crash the program.

use std::io::{BufRead, BufReader, Read, Write};
use std::sync::Mutex;

enum Sink {
    Stdout,
    Stderr,
    Buffer(Vec<u8>),
}

impl Sink {
    fn write(&mut self, bytes: &[u8]) {
        let _ = match self {
            Sink::Stdout => {
                let mut out = std::io::stdout().lock();
                out.write_all(bytes).and_then(|_| out.flush())
            }
            Sink::Stderr => std::io::stderr().lock().write_all(bytes),
            Sink::Buffer(v) => {
                v.extend_from_slice(bytes);
                Ok(())
            }
        };
    }

    fn take(&mut self) -> String {
        match self {
            Sink::Buffer(v) => String::from_utf8_lossy(&std::mem::take(v)).into_owned(),
            _ => String::new(),
        }
    }
}

/// Standard input, output and error.
pub struct Stdio {
    input: Mutex<Box<dyn BufRead + Send>>,
    out: Mutex<Sink>,
    err: Mutex<Sink>,
}

impl Stdio {
    /// The process's real stdin, stdout and stderr.
    pub fn real() -> Stdio {
        Stdio {
            input: Mutex::new(Box::new(BufReader::new(std::io::stdin()))),
            out: Mutex::new(Sink::Stdout),
            err: Mutex::new(Sink::Stderr),
        }
    }

    /// Reads stdin from `input` and captures stdout and stderr (see [`Stdio::take_stdout`]).
    pub fn captured(input: &str) -> Stdio {
        Stdio {
            input: Mutex::new(Box::new(std::io::Cursor::new(input.as_bytes().to_vec()))),
            out: Mutex::new(Sink::Buffer(Vec::new())),
            err: Mutex::new(Sink::Buffer(Vec::new())),
        }
    }

    /// `print(value)`: `text` (already formatted with `Show`) and a newline, to stdout.
    pub fn print(&self, text: &str) {
        let mut line = String::with_capacity(text.len() + 1);
        line.push_str(text);
        line.push('\n');
        self.write_stdout(&line);
    }

    /// `eprint(value)`: `text` and a newline, to stderr.
    pub fn eprint(&self, text: &str) {
        let mut line = String::with_capacity(text.len() + 1);
        line.push_str(text);
        line.push('\n');
        self.write_stderr(&line);
    }

    /// Writes to stdout without a newline.
    pub fn write_stdout(&self, text: &str) {
        lock(&self.out).write(text.as_bytes());
    }

    /// Writes to stderr without a newline (panic reports, `dbg`).
    pub fn write_stderr(&self, text: &str) {
        lock(&self.err).write(text.as_bytes());
    }

    /// `io.read_line()`: the next line without its `\n` (or `\r\n`); `None` at end of input.
    /// A last line without a newline is still returned.
    pub fn read_line(&self) -> Option<String> {
        let mut buf = Vec::new();
        let n = lock(&self.input).read_until(b'\n', &mut buf).unwrap_or(0);
        if n == 0 {
            return None;
        }
        if buf.last() == Some(&b'\n') {
            buf.pop();
            if buf.last() == Some(&b'\r') {
                buf.pop();
            }
        }
        Some(String::from_utf8_lossy(&buf).into_owned())
    }

    /// `io.read_all()`: the rest of stdin.
    pub fn read_all(&self) -> String {
        let mut buf = Vec::new();
        let _ = lock(&self.input).read_to_end(&mut buf);
        String::from_utf8_lossy(&buf).into_owned()
    }

    /// Takes what was written to a captured stdout so far (empty for real streams).
    pub fn take_stdout(&self) -> String {
        lock(&self.out).take()
    }

    /// Takes what was written to a captured stderr so far (empty for real streams).
    pub fn take_stderr(&self) -> String {
        lock(&self.err).take()
    }
}

/// Locks, ignoring poisoning (a panicking writer leaves the buffer usable).
fn lock<T: ?Sized>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captured_streams() {
        let io = Stdio::captured("first\r\nsecond\nlast");
        assert_eq!(io.read_line().as_deref(), Some("first"));
        assert_eq!(io.read_line().as_deref(), Some("second"));
        assert_eq!(io.read_line().as_deref(), Some("last"));
        assert_eq!(io.read_line(), None);
        assert_eq!(io.read_all(), "");
        io.print("hello");
        io.print("é");
        io.eprint("oops");
        assert_eq!(io.take_stdout(), "hello\né\n");
        assert_eq!(io.take_stdout(), "");
        assert_eq!(io.take_stderr(), "oops\n");
    }

    #[test]
    fn read_all_and_empty_lines() {
        let io = Stdio::captured("\nrest\nof it");
        assert_eq!(io.read_line().as_deref(), Some(""));
        assert_eq!(io.read_all(), "rest\nof it");
        assert_eq!(io.read_line(), None);
    }

    #[test]
    fn invalid_utf8_is_lossy() {
        let io = Stdio {
            input: Mutex::new(Box::new(std::io::Cursor::new(vec![b'a', 0xff, b'\n']))),
            out: Mutex::new(Sink::Buffer(Vec::new())),
            err: Mutex::new(Sink::Buffer(Vec::new())),
        };
        assert_eq!(io.read_line().as_deref(), Some("a\u{FFFD}"));
    }
}
