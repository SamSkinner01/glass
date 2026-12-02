//! Debug helper: `cargo run --example parse -- FILE [outline|snippet]`
//! prints diagnostics and the span-free tree.
use glass_diag::{render_human, SourceFile};
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let text = std::fs::read_to_string(&args[1]).unwrap();
    let file = SourceFile::new(args[1].clone(), text);
    let mode = args.get(2).map(|s| s.as_str()).unwrap_or("snippet");
    let (ast, diags) = match mode {
        "outline" => glass_syntax::parse_outline(&file),
        "normal" => glass_syntax::parse_file(&file),
        _ => glass_syntax::parse_snippet(&file),
    };
    for d in &diags {
        eprintln!("{}", render_human(d, false));
    }
    if std::env::var("DUMP").is_ok() {
        println!("{}", glass_syntax::dump_without_spans(&ast));
    }
}
