use std::collections::HashMap;
use std::sync::Arc;
use std::thread;

/// The key stored for entry i: a scrambled 32-bit number, so the keys aren't a dense range.
fn key(i: u64) -> u64 {
    i * 2654435761 % 4294967296
}

/// Looks up the keys of queries from..to; half of them are in the table.
fn scan(table: &HashMap<u64, u64>, from: u64, to: u64, size: u64) -> (u64, u64) {
    let mut hits = 0;
    let mut sum = 0;
    for q in from..to {
        if let Some(v) = table.get(&key(q * 7 % (2 * size))) {
            hits += 1;
            sum += v;
        }
    }
    (hits, sum)
}

fn main() {
    let args: Vec<u64> = std::env::args().skip(1).map(|a| a.parse().expect("a number")).collect();
    let size = args.first().copied().unwrap_or(4_000_000);
    let workers = args.get(1).copied().unwrap_or(8);
    let mut table = HashMap::new();
    for i in 0..size {
        table.insert(key(i), i % 1000);
    }
    let table = Arc::new(table);
    let lookups = 16 * size;
    let handles: Vec<_> = (0..workers)
        .map(|w| {
            let table = Arc::clone(&table);
            thread::spawn(move || scan(&table, w * lookups / workers, (w + 1) * lookups / workers, size))
        })
        .collect();
    let (mut hits, mut sum) = (0, 0);
    for h in handles {
        let (h, s) = h.join().expect("worker panicked");
        hits += h;
        sum += s;
    }
    println!("{size} entries, {lookups} lookups, {hits} hits, sum {sum}");
}
