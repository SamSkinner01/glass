//! Package and dependency names, and "did you mean" helpers.

/// Checks a package name or dependency key: `snake_case` ASCII
/// (`[a-z][a-z0-9_]*`, at most 64 characters), not a keyword and not `std`.
/// Returns why the name is invalid.
pub fn check_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("the name is empty".into());
    }
    if name.len() > 64 {
        return Err("names are at most 64 characters".into());
    }
    let first = name.as_bytes()[0];
    if !first.is_ascii_lowercase() {
        return Err("names start with a lowercase ASCII letter".into());
    }
    if let Some(c) = name.chars().find(|c| !(c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '_')) {
        return Err(format!("names are snake_case: lowercase ASCII letters, digits and `_`, so `{c}` isn't allowed"));
    }
    if glass_syntax::token::keyword(name).is_some() {
        return Err(format!("`{name}` is a keyword"));
    }
    if name == "std" {
        return Err("`std` is the standard library".into());
    }
    Ok(())
}

/// A valid name derived from `raw` (a directory name, repository name or
/// invalid name), or `None` when nothing usable is left.
pub fn sanitize_name(raw: &str) -> Option<String> {
    let mut out = String::new();
    let mut prev_lower = false;
    for c in raw.chars() {
        if c.is_ascii_uppercase() {
            if prev_lower {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
            prev_lower = false;
        } else if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(c);
            prev_lower = c.is_ascii_lowercase();
        } else if !out.is_empty() && !out.ends_with('_') {
            out.push('_');
            prev_lower = false;
        }
    }
    let trimmed = out.trim_matches(|c: char| c == '_' || c.is_ascii_digit()).to_string();
    let mut name = trimmed;
    while name.contains("__") {
        name = name.replace("__", "_");
    }
    if name.is_empty() {
        return None;
    }
    if check_name(&name).is_err() {
        name.push_str("_pkg");
    }
    check_name(&name).ok().map(|_| name)
}

/// Levenshtein distance.
pub fn edit_distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut cur = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            let sub = prev[j] + usize::from(ca != *cb);
            cur.push(sub.min(prev[j + 1] + 1).min(cur[j] + 1));
        }
        prev = cur;
    }
    prev[b.len()]
}

/// The closest candidate within a distance of a third of the word (at least 1).
pub fn closest<'a>(word: &str, candidates: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let limit = (word.chars().count() / 3).max(1);
    candidates
        .into_iter()
        .map(|c| (edit_distance(word, c), c))
        .filter(|(d, _)| *d <= limit)
        .min_by_key(|(d, _)| *d)
        .map(|(_, c)| c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert!(check_name("textkit").is_ok());
        assert!(check_name("csv_x2").is_ok());
        assert!(check_name("Textkit").is_err());
        assert!(check_name("text-kit").is_err());
        assert!(check_name("fn").is_err());
        assert!(check_name("std").is_err());
        assert!(check_name("2fast").is_err());
        assert_eq!(sanitize_name("text-kit").as_deref(), Some("text_kit"));
        assert_eq!(sanitize_name("TextKit").as_deref(), Some("text_kit"));
        assert_eq!(sanitize_name("glass-csv.git").as_deref(), Some("glass_csv_git"));
        assert_eq!(sanitize_name("fn").as_deref(), Some("fn_pkg"));
        assert_eq!(sanitize_name("---"), None);
        assert_eq!(closest("lanugage", ["name", "language"]), Some("language"));
    }
}
