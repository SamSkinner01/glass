use std::collections::HashMap;
use std::io::{self, BufRead};

struct Sale {
    #[allow(dead_code)]
    region: String,
    product: String,
    qty: i64,
    price: f64,
}

struct Summary {
    region: String,
    orders: usize,
    units: i64,
    revenue: f64,
    top_product: String,
}

fn parse(line: &str) -> Option<Sale> {
    let f: Vec<&str> = line.split(',').collect();
    if f.len() != 5 {
        return None;
    }
    let qty = f[3].parse().ok()?;
    let price = f[4].parse().ok()?;
    Some(Sale { region: f[1].to_string(), product: f[2].to_string(), qty, price })
}

fn summarize(region: &str, rows: &[Sale]) -> Summary {
    let mut units = 0;
    let mut revenue = 0.0;
    let mut by_product: HashMap<&str, i64> = HashMap::new();
    for r in rows {
        units += r.qty;
        revenue += r.qty as f64 * r.price;
        *by_product.entry(&r.product).or_insert(0) += r.qty;
    }
    let (top, _) = by_product
        .iter()
        .max_by(|a, b| a.1.cmp(b.1).then_with(|| b.0.cmp(a.0)))
        .map(|(k, v)| (k.to_string(), *v))
        .unwrap_or_default();
    Summary { region: region.to_string(), orders: rows.len(), units, revenue, top_product: top }
}

fn main() {
    let stdin = io::stdin();
    let mut groups: HashMap<String, Vec<Sale>> = HashMap::new();
    let mut bad = 0;
    for line in stdin.lock().lines().skip(1) {
        let line = line.expect("read stdin");
        match parse(&line) {
            Some(sale) => groups.entry(sale.region.clone()).or_default().push(sale),
            None => bad += 1,
        }
    }
    let mut summaries: Vec<Summary> = groups.iter().map(|(k, v)| summarize(k, v)).collect();
    summaries.sort_by(|a, b| a.region.cmp(&b.region));
    for s in &summaries {
        println!("{}: {} orders, {} units, revenue {:.2}, top {}", s.region, s.orders, s.units, s.revenue, s.top_product);
    }
    println!("skipped {} bad rows", bad);
}
