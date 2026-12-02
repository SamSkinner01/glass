use std::collections::HashMap;
use std::io::{self, BufRead};

fn main() {
    let stdin = io::stdin();
    let mut counts: HashMap<String, i64> = HashMap::new();
    let mut total = 0;
    for line in stdin.lock().lines() {
        let line = line.expect("read stdin").to_lowercase();
        for word in line.split_whitespace() {
            *counts.entry(word.to_string()).or_insert(0) += 1;
            total += 1;
        }
    }
    let mut entries: Vec<(&String, &i64)> = counts.iter().collect();
    entries.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
    println!("{} words, {} distinct", total, counts.len());
    for (w, c) in entries.iter().take(10) {
        println!("{}: {}", w, c);
    }
}
