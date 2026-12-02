//! `glass spec` puts LANGUAGE.md and STDLIB.md into every agent's context, so both have
//! size budgets (PROMPT.md "Engineering rules"): LANGUAGE.md at most 4,500 words, and
//! STDLIB.md within about 8,000 tokens. Tokens are estimated conservatively at one per
//! three bytes (code-heavy text tokenizes denser than prose).

use std::path::Path;

fn doc(name: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs").join(name)).unwrap()
}

#[test]
fn language_reference_is_at_most_4500_words() {
    let words = doc("LANGUAGE.md").split_whitespace().count();
    assert!(words <= 4500, "docs/LANGUAGE.md has {words} words; the budget is 4,500. Explain the feature in fewer words, or move detail to the guide.");
}

#[test]
fn stdlib_listing_is_within_8000_tokens() {
    let bytes = doc("STDLIB.md").len();
    let tokens = bytes.div_ceil(3);
    assert!(tokens <= 8000, "docs/STDLIB.md is about {tokens} tokens ({bytes} bytes); the budget is 8,000. Move prose to docs/std/*.gls docs.");
}
