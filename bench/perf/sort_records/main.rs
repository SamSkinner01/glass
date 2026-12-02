struct Record {
    id: i64,
    name: String,
    score: i64,
    balance: f64,
}

/// One step of a 64-bit linear congruential generator; returns the top 31 bits.
fn next(seed: &mut u64) -> u64 {
    *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    (*seed >> 33) & 0x7FFF_FFFF
}

fn names() -> Vec<String> {
    let syllables = ["ka", "lo", "mi", "re", "su", "ta", "ve", "no", "pi", "da", "go", "be", "zu", "ri", "an", "el"];
    let mut out = Vec::new();
    for a in syllables {
        for b in syllables {
            for c in syllables {
                out.push(format!("{a}{b}{c}"));
            }
        }
    }
    out
}

fn show(r: &Record) -> String {
    format!("{} {} {} {:.2}", r.id, r.name, r.score, r.balance)
}

fn main() {
    let n: usize = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(10_000_000);
    let names = names();
    let mut seed = 42u64;
    let mut records = Vec::with_capacity(n);
    for i in 0..n {
        let name = names[next(&mut seed) as usize % names.len()].clone();
        let score = (next(&mut seed) % 1_000_000) as i64;
        let balance = (next(&mut seed) % 10_000_000) as f64 / 100.0;
        records.push(Record { id: i as i64, name, score, balance });
    }
    records.sort_by_key(|r| (r.score, r.id));
    let checksum = records.iter().fold(0i64, |c, r| (c * 31 + r.id) % 1_000_000_007);
    println!("{} records, checksum {}", records.len(), checksum);
    for r in records.iter().take(3) {
        println!("{}", show(r));
    }
    for r in &records[records.len() - 3..] {
        println!("{}", show(r));
    }
}
