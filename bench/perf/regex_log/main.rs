// std has no regex and this suite allows no crates, so this matches the pattern by hand:
//   \[([a-z]+)\] (GET|POST|PUT|DELETE) /api/v[0-9]+/([a-z]+)/[0-9]+ status=(5[0-9][0-9])
// trying each `[` in the line, as an unanchored regex search would.
use std::collections::HashMap;
use std::io::{self, BufRead};

/// Strips one or more bytes that satisfy `f`; None if there are none.
fn many(s: &str, f: fn(&u8) -> bool) -> Option<(&str, &str)> {
    let n = s.bytes().take_while(f).count();
    if n == 0 {
        None
    } else {
        Some(s.split_at(n))
    }
}

/// Matches the pattern at the start of `s`; returns (service, status).
fn match_at(s: &str) -> Option<(&str, &str)> {
    let s = s.strip_prefix('[')?;
    let (service, s) = many(s, u8::is_ascii_lowercase)?;
    let s = s.strip_prefix("] ")?;
    let s = ["GET ", "POST ", "PUT ", "DELETE "].iter().find_map(|m| s.strip_prefix(m))?;
    let s = s.strip_prefix("/api/v")?;
    let (_, s) = many(s, u8::is_ascii_digit)?;
    let s = s.strip_prefix('/')?;
    let (_, s) = many(s, u8::is_ascii_lowercase)?;
    let s = s.strip_prefix('/')?;
    let (_, s) = many(s, u8::is_ascii_digit)?;
    let s = s.strip_prefix(" status=")?;
    let status = s.get(..3)?;
    let b = status.as_bytes();
    if b[0] == b'5' && b[1].is_ascii_digit() && b[2].is_ascii_digit() {
        Some((service, status))
    } else {
        None
    }
}

fn main() {
    let stdin = io::stdin();
    let mut counts: HashMap<String, i64> = HashMap::new();
    let mut lines = 0;
    let mut matched = 0;
    for line in stdin.lock().lines() {
        let line = line.expect("read stdin");
        lines += 1;
        if let Some((service, status)) = line.match_indices('[').find_map(|(i, _)| match_at(&line[i..])) {
            matched += 1;
            *counts.entry(format!("{service} {status}")).or_insert(0) += 1;
        }
    }
    let mut keys: Vec<_> = counts.into_iter().collect();
    keys.sort();
    println!("{lines} lines, {matched} failed API requests");
    for (k, n) in keys {
        println!("{k}: {n}");
    }
}
