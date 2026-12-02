// Micro-benchmark that splits k-nucleotide's per-position cost (analysis only; not timed by
// run.py). Usage: cargo run --release --offline --example micro [--features sso|fastalloc] -- <fasta>
use glass_spike::gmap::{GKey, GMap};
use glass_spike::gstr::GStr;
use std::hint::black_box;
use std::time::Instant;

fn main() {
    let path = std::env::args().nth(1).unwrap_or_else(|| "../data/fasta.txt".to_string());
    let text = GStr::read_file(&path).unwrap();
    let lines = text.lines();
    let mut parts = glass_spike::glist::GList::new();
    let mut on = false;
    for l in lines.iter() { if l.starts_with(">") { on = l.starts_with(">THREE"); } else if on { parts.push(l.clone()); } }
    let seq = GStr::join(&parts, "").to_upper();
    let n = seq.len();
    for k in [1i64, 12] {
        let t = Instant::now();
        for i in 0..(n - k + 1) { let s = seq.slice(i, i + k); black_box(&s); }
        let a = t.elapsed().as_secs_f64();
        let t = Instant::now();
        let mut acc = 0u64;
        for i in 0..(n - k + 1) { let s = seq.slice(i, i + k); acc ^= s.ghash(); }
        black_box(acc);
        let b = t.elapsed().as_secs_f64();
        let t = Instant::now();
        let mut acc = 0u64;
        let bytes = seq.as_bytes();
        for i in 0..(n - k + 1) { acc ^= glass_spike::hash::hash_bytes(&bytes[i as usize..(i + k) as usize]); }
        black_box(acc);
        let c = t.elapsed().as_secs_f64();
        // update with a pre-existing key (clone = count increment), no slice creation
        let mut m: GMap<GStr, i64> = GMap::new();
        let keys: Vec<GStr> = (0..(n - k + 1)).take(200_000).map(|i| seq.slice(i, i + k)).collect();
        let t = Instant::now();
        for i in 0..(n - k + 1) as usize { m.update(keys[i % keys.len()].clone(), 0, |v| v + 1); }
        let d = t.elapsed().as_secs_f64();
        let t = Instant::now();
        let mut m2: GMap<GStr, i64> = GMap::new();
        for i in 0..(n - k + 1) as usize { let kk = &keys[i % keys.len()]; m2.update_view(kk.as_bytes(), || kk.clone(), 0, |v| v + 1); }
        let e = t.elapsed().as_secs_f64();
        let per = |x: f64| x / n as f64 * 1e9;
        println!("k={k}: slice+drop {:.1} ns | slice+hash+drop {:.1} | hash view {:.1} | update(cloned key) {:.1} | update_view {:.1}", per(a), per(b), per(c), per(d), per(e));
    }
}
