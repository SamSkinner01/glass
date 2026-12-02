use std::collections::HashMap;
use std::io::{self, BufRead};

fn frequencies(seq: &[u8], k: usize) -> HashMap<&[u8], usize> {
    let mut counts = HashMap::new();
    for kmer in seq.windows(k) {
        *counts.entry(kmer).or_insert(0) += 1;
    }
    counts
}

fn print_frequencies(seq: &[u8], k: usize) {
    let counts = frequencies(seq, k);
    let total = (seq.len() - k + 1) as f64;
    let mut entries: Vec<(&[u8], usize)> = counts.into_iter().collect();
    entries.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    for (kmer, count) in entries {
        println!("{} {:.3}", String::from_utf8_lossy(kmer), 100.0 * count as f64 / total);
    }
    println!();
}

fn print_count(seq: &[u8], fragment: &str) {
    let counts = frequencies(seq, fragment.len());
    println!("{}\t{}", counts.get(fragment.as_bytes()).copied().unwrap_or(0), fragment);
}

fn main() {
    let stdin = io::stdin();
    let mut seq = Vec::new();
    let mut in_three = false;
    for line in stdin.lock().lines() {
        let line = line.expect("read stdin");
        if in_three {
            seq.extend(line.bytes().map(|b| b.to_ascii_uppercase()));
        } else if line.starts_with(">THREE") {
            in_three = true;
        }
    }
    print_frequencies(&seq, 1);
    print_frequencies(&seq, 2);
    for fragment in ["GGT", "GGTA", "GGTATT", "GGTATTTTAATT", "GGTATTTTAATTTATAGT"] {
        print_count(&seq, fragment);
    }
}
