use std::thread;

const BLOCK: i64 = 1000;
const LIMIT: i64 = 10_000_000;

#[derive(Clone, Copy)]
struct Best {
    start: i64,
    steps: i64,
    total: i64,
}

const NONE: Best = Best { start: 0, steps: -1, total: 0 };

fn collatz_steps(start: i64) -> i64 {
    let mut n = start;
    let mut steps = 0;
    while n != 1 {
        n = if n % 2 == 0 { n / 2 } else { 3 * n + 1 };
        steps += 1;
    }
    steps
}

fn block(b: i64) -> Best {
    let mut best = NONE;
    for i in b * BLOCK..(b + 1) * BLOCK {
        let start = i * 2654435761 % LIMIT + 1;
        let steps = collatz_steps(start);
        best.total += steps;
        if steps > best.steps {
            best.start = start;
            best.steps = steps;
        }
    }
    best
}

fn main() {
    let blocks: usize = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(40000);
    let threads = thread::available_parallelism().map_or(1, |n| n.get());
    let mut results = vec![NONE; blocks];
    let chunk = blocks.div_ceil(threads).max(1);
    thread::scope(|s| {
        for (c, out) in results.chunks_mut(chunk).enumerate() {
            s.spawn(move || {
                for (j, r) in out.iter_mut().enumerate() {
                    *r = block((c * chunk + j) as i64);
                }
            });
        }
    });
    let mut best = NONE;
    let mut checksum = 0;
    for r in &results {
        best.total += r.total;
        if r.steps > best.steps {
            best.start = r.start;
            best.steps = r.steps;
        }
        checksum = (checksum * 31 + r.steps) % 1_000_000_007;
    }
    println!("{blocks} blocks, {} steps in total, checksum {checksum}", best.total);
    println!("longest chain: {} takes {} steps", best.start, best.steps);
}
