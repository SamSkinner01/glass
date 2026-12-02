//! `std.csv` (STDLIB.md, decision D15): RFC 4180 parsing and encoding.
//!
//! * Fields are separated by `,`; records end with `\n`, `\r\n` or a lone `\r`.
//! * A field may be quoted with `"`; inside quotes, `""` is a quote, and commas and newlines
//!   are literal. A quote inside an unquoted field, or text after a closing quote, is a
//!   `Syntax` error (strict RFC 4180).
//! * Nothing is trimmed. Blank lines are skipped (a single-column row with an empty value
//!   is written `""`, see [`CsvWriter`]). A trailing newline doesn't add a row.
//! * Line numbers are 1-based physical lines; a record's line is the line it starts on.
//!   `Syntax` details also give the character column.
//!
//! [`parse`] backs `csv.parse` (raw rows, header included; rows may differ in length).
//! [`parse_table`] backs `csv.decode`: the VM maps header names to struct fields (wire
//! names, matched exactly) and converts cells with [`cell_int`], [`cell_float`],
//! [`cell_bool`] (an empty cell is `None` for `Option` fields). [`CsvWriter`] backs
//! `csv.encode`.

use crate::show;
use crate::str::parse_float;
use crate::str::parse_int;
use std::fmt;

/// Mirrors Glass `csv.CsvError`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CsvError {
    /// The text isn't valid CSV.
    Syntax { line: i64, detail: String },
    /// A cell couldn't become its field's type, or a required column is missing.
    Field { line: i64, column: String, detail: String },
}

impl fmt::Display for CsvError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use show::Field::*;
        match self {
            CsvError::Syntax { line, detail } => {
                show::fmt_variant(f, "CsvError", "Syntax", &[("line", Int(*line)), ("detail", Str(detail))])
            }
            CsvError::Field { line, column, detail } => show::fmt_variant(
                f,
                "CsvError",
                "Field",
                &[("line", Int(*line)), ("column", Str(column)), ("detail", Str(detail))],
            ),
        }
    }
}

impl std::error::Error for CsvError {}

/// One record and the line it starts on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CsvRecord {
    pub line: i64,
    pub fields: Vec<String>,
}

struct Scanner<'a> {
    text: &'a str,
    b: &'a [u8],
    pos: usize,
    line: i64,
    line_start: usize,
}

impl Scanner<'_> {
    fn col(&self, pos: usize) -> usize {
        self.text[self.line_start..pos].chars().count() + 1
    }

    fn syntax(&self, line: i64, pos: usize, detail: &str) -> CsvError {
        CsvError::Syntax { line, detail: format!("column {}: {detail}", self.col(pos)) }
    }

    /// Consumes a record terminator at `pos` (if any) and starts a new line.
    fn end_line(&mut self) {
        match self.b.get(self.pos) {
            Some(b'\r') => {
                self.pos += 1;
                if self.b.get(self.pos) == Some(&b'\n') {
                    self.pos += 1;
                }
            }
            Some(b'\n') => self.pos += 1,
            _ => return,
        }
        self.line += 1;
        self.line_start = self.pos;
    }

    fn quoted_field(&mut self) -> Result<String, CsvError> {
        let (open_line, open_pos) = (self.line, self.pos);
        let open_col = self.col(open_pos);
        self.pos += 1;
        let mut field = String::new();
        loop {
            let rest = &self.b[self.pos..];
            let Some(q) = rest.iter().position(|&c| c == b'"') else {
                return Err(CsvError::Syntax {
                    line: open_line,
                    detail: format!("column {open_col}: the quoted field that starts here has no closing quote"),
                });
            };
            let chunk = &self.text[self.pos..self.pos + q];
            for (i, c) in chunk.bytes().enumerate() {
                let next = chunk.as_bytes().get(i + 1);
                if c == b'\n' || (c == b'\r' && next != Some(&b'\n')) {
                    self.line += 1;
                    self.line_start = self.pos + i + 1;
                }
            }
            field.push_str(chunk);
            self.pos += q + 1;
            if self.b.get(self.pos) == Some(&b'"') {
                field.push('"');
                self.pos += 1;
            } else {
                return Ok(field);
            }
        }
    }

    fn unquoted_field(&mut self) -> Result<String, CsvError> {
        let start = self.pos;
        while let Some(&c) = self.b.get(self.pos) {
            match c {
                b',' | b'\n' | b'\r' => break,
                b'"' => {
                    return Err(self.syntax(
                        self.line,
                        self.pos,
                        "`\"` inside an unquoted field; quote the whole field and double the quote (\"\")",
                    ))
                }
                _ => self.pos += 1,
            }
        }
        Ok(self.text[start..self.pos].to_owned())
    }
}

/// Parses every record, with its line number. Blank lines are skipped.
pub fn parse_records(text: &str) -> Result<Vec<CsvRecord>, CsvError> {
    let mut s = Scanner { text, b: text.as_bytes(), pos: 0, line: 1, line_start: 0 };
    let mut records = Vec::new();
    while s.pos < s.b.len() {
        if matches!(s.b[s.pos], b'\n' | b'\r') {
            s.end_line();
            continue;
        }
        let line = s.line;
        let mut fields = Vec::new();
        loop {
            let field = if s.b.get(s.pos) == Some(&b'"') { s.quoted_field()? } else { s.unquoted_field()? };
            fields.push(field);
            match s.b.get(s.pos) {
                Some(b',') => s.pos += 1,
                None | Some(b'\n' | b'\r') => break,
                Some(_) => {
                    let found = s.text[s.pos..].chars().next().unwrap_or(' ');
                    return Err(s.syntax(s.line, s.pos, &format!("unexpected `{found}` after a closing quote; expected `,` or the end of the line")));
                }
            }
        }
        s.end_line();
        records.push(CsvRecord { line, fields });
    }
    Ok(records)
}

/// `csv.parse`: raw rows, header included. Rows may have different lengths.
pub fn parse(text: &str) -> Result<Vec<Vec<String>>, CsvError> {
    Ok(parse_records(text)?.into_iter().map(|r| r.fields).collect())
}

/// A header row and the records under it, every one with exactly the header's field count.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CsvTable {
    pub header: Vec<String>,
    pub rows: Vec<CsvRecord>,
}

impl CsvTable {
    /// The index of the column named exactly `name`.
    pub fn column(&self, name: &str) -> Option<usize> {
        self.header.iter().position(|h| h == name)
    }

    /// The error for a required field whose column is absent from the header.
    pub fn missing_column(&self, name: &str) -> CsvError {
        CsvError::Field { line: 1, column: name.to_owned(), detail: "the header has no such column".into() }
    }
}

/// Parses text with a header row, for `csv.decode`. Empty text is an empty table. Errors:
/// duplicate header names, and rows whose field count differs from the header's.
pub fn parse_table(text: &str) -> Result<CsvTable, CsvError> {
    let mut records = parse_records(text)?.into_iter();
    let Some(head) = records.next() else {
        return Ok(CsvTable { header: Vec::new(), rows: Vec::new() });
    };
    for (i, h) in head.fields.iter().enumerate() {
        if head.fields[..i].contains(h) {
            return Err(CsvError::Syntax { line: head.line, detail: format!("duplicate column `{h}` in the header") });
        }
    }
    let rows: Vec<CsvRecord> = records.collect();
    for r in &rows {
        if r.fields.len() != head.fields.len() {
            return Err(CsvError::Syntax {
                line: r.line,
                detail: format!("the row has {} fields but the header has {}", r.fields.len(), head.fields.len()),
            });
        }
    }
    Ok(CsvTable { header: head.fields, rows })
}

fn field_err(line: i64, column: &str, cell: &str, ty: &str) -> CsvError {
    let mut shown = String::new();
    show::write_quoted_str(&mut shown, cell);
    CsvError::Field { line, column: column.to_owned(), detail: format!("expected {ty}, found {shown}") }
}

/// A cell for an `Int` field ([`parse_int`] rules: no trimming).
pub fn cell_int(line: i64, column: &str, cell: &str) -> Result<i64, CsvError> {
    parse_int(cell).ok_or_else(|| field_err(line, column, cell, "an Int"))
}

/// A cell for a `Float` field ([`parse_float`] rules).
pub fn cell_float(line: i64, column: &str, cell: &str) -> Result<f64, CsvError> {
    parse_float(cell).ok_or_else(|| field_err(line, column, cell, "a Float"))
}

/// A cell for a `Bool` field: exactly `true` or `false`.
pub fn cell_bool(line: i64, column: &str, cell: &str) -> Result<bool, CsvError> {
    match cell {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(field_err(line, column, cell, "true or false")),
    }
}

/// True when a cell means `None` for an `Option` field: it is empty.
pub fn cell_is_none(cell: &str) -> bool {
    cell.is_empty()
}

/// Writes one field, quoting it when it contains `,`, `"`, `\n` or `\r`.
pub fn write_field(out: &mut String, field: &str) {
    if field.bytes().any(|c| matches!(c, b',' | b'"' | b'\n' | b'\r')) {
        out.push('"');
        out.push_str(&field.replace('"', "\"\""));
        out.push('"');
    } else {
        out.push_str(field);
    }
}

/// Builds CSV text for `csv.encode`: a header row, then one row per value. Records end with
/// `\n`. Cells are text: the VM formats `Int` with `show::int`, `Float` with [`show::float`],
/// `Bool` as `true`/`false`, and `None` as an empty cell. A row with a single empty field is
/// written `""` so it isn't read back as a blank line.
#[derive(Debug, Default)]
pub struct CsvWriter {
    out: String,
}

impl CsvWriter {
    pub fn new() -> CsvWriter {
        CsvWriter::default()
    }

    /// Writes one record (the header is just the first record).
    pub fn row<S: AsRef<str>>(&mut self, fields: &[S]) {
        if let [only] = fields {
            if only.as_ref().is_empty() {
                self.out.push_str("\"\"\n");
                return;
            }
        }
        for (i, f) in fields.iter().enumerate() {
            if i > 0 {
                self.out.push(',');
            }
            write_field(&mut self.out, f.as_ref());
        }
        self.out.push('\n');
    }

    pub fn finish(self) -> String {
        self.out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(text: &str) -> Vec<Vec<String>> {
        parse(text).unwrap()
    }

    fn syntax_err(text: &str) -> (i64, String) {
        match parse(text).unwrap_err() {
            CsvError::Syntax { line, detail } => (line, detail),
            e => panic!("{e:?}"),
        }
    }

    #[test]
    fn basic_records() {
        assert_eq!(rows("a,b\n1,2\n"), [["a", "b"], ["1", "2"]]);
        assert_eq!(rows("a,b\r\n1,2"), [["a", "b"], ["1", "2"]]);
        assert_eq!(rows("a,b\r1,2\r"), [["a", "b"], ["1", "2"]]);
        assert_eq!(rows("a,,c,"), [["a", "", "c", ""]]);
        assert!(rows("").is_empty());
        assert_eq!(rows("x\n\n\ny\n"), [["x"], ["y"]]);
        assert_eq!(rows("  a , b "), [["  a ", " b "]]);
        assert_eq!(rows("a\n1,2,3"), vec![vec!["a"], vec!["1", "2", "3"]]);
    }

    #[test]
    fn quoted_fields() {
        assert_eq!(rows("\"a,b\",\"say \"\"hi\"\"\"\n"), [["a,b", "say \"hi\""]]);
        assert_eq!(rows("\"line1\nline2\",x"), [["line1\nline2", "x"]]);
        assert_eq!(rows("\"\""), [[""]]);
        assert_eq!(rows("\"é\",\"\""), [["é", ""]]);
    }

    #[test]
    fn strict_errors_with_lines_and_columns() {
        let (line, d) = syntax_err("a,b\nx,y\"z\n");
        assert_eq!(line, 2);
        assert!(d.starts_with("column 4:") && d.contains("unquoted"), "{d}");
        let (line, d) = syntax_err("a\n\"abc\"x,1\n");
        assert_eq!(line, 2);
        assert!(d.contains("after a closing quote") && d.starts_with("column 6"), "{d}");
        let (line, d) = syntax_err("a\nb\n\"never closed\nmore\n");
        assert_eq!(line, 3);
        assert!(d.contains("no closing quote"), "{d}");
    }

    #[test]
    fn record_lines_account_for_quoted_newlines() {
        let recs = parse_records("h\n\"a\nb\"\nc\n").unwrap();
        assert_eq!(recs.iter().map(|r| r.line).collect::<Vec<_>>(), [1, 2, 4]);
        let (line, _) = syntax_err("\"a\r\nb\"\nx\"y");
        assert_eq!(line, 3);
    }

    #[test]
    fn tables_for_decode() {
        let t = parse_table("name,age\nAda,36\nBob,\n").unwrap();
        assert_eq!(t.header, ["name", "age"]);
        assert_eq!(t.column("age"), Some(1));
        assert_eq!(t.column("Age"), None);
        assert_eq!(t.rows[1].line, 3);
        assert!(cell_is_none(&t.rows[1].fields[1]));
        assert_eq!(cell_int(2, "age", &t.rows[0].fields[1]).unwrap(), 36);
        let e = cell_int(3, "age", " 36").unwrap_err();
        assert_eq!(
            e.to_string(),
            r#"CsvError.Field(line: 3, column: "age", detail: "expected an Int, found \" 36\"")"#
        );
        assert_eq!(cell_float(1, "x", "2.5").unwrap(), 2.5);
        assert!(cell_float(1, "x", "abc").is_err());
        assert!(cell_bool(1, "x", "true").unwrap());
        assert!(cell_bool(1, "x", "True").is_err());
        assert!(matches!(t.missing_column("email"), CsvError::Field { line: 1, .. }));
        assert_eq!(parse_table("").unwrap().rows.len(), 0);
        let bad = parse_table("a,b\n1\n").unwrap_err();
        assert_eq!(bad, CsvError::Syntax { line: 2, detail: "the row has 1 fields but the header has 2".into() });
        assert!(matches!(parse_table("a,a\n").unwrap_err(), CsvError::Syntax { line: 1, .. }));
    }

    #[test]
    fn encode_round_trips() {
        let mut w = CsvWriter::new();
        w.row(&["name", "note"]);
        w.row(&["Ada", "likes, commas"]);
        w.row(&["Bob", "say \"hi\"\nbye"]);
        w.row(&["", ""]);
        let text = w.finish();
        assert_eq!(text, "name,note\nAda,\"likes, commas\"\nBob,\"say \"\"hi\"\"\nbye\"\n,\n");
        assert_eq!(
            rows(&text),
            [["name", "note"], ["Ada", "likes, commas"], ["Bob", "say \"hi\"\nbye"], ["", ""]]
        );
        let mut one = CsvWriter::new();
        one.row(&["x"]);
        one.row(&[""]);
        let t = one.finish();
        assert_eq!(t, "x\n\"\"\n");
        assert_eq!(rows(&t), [["x"], [""]]);
    }
}
