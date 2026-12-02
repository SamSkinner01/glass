//! "Did you mean" suggestions: edit distance and the foreign-name alias
//! table of §5.1 rule 4.

use glass_diag::Diagnostic;

/// Levenshtein distance (case-insensitive, on bytes; names are ASCII).
pub fn distance(a: &str, b: &str) -> usize {
    let a: Vec<u8> = a.bytes().map(|c| c.to_ascii_lowercase()).collect();
    let b: Vec<u8> = b.bytes().map(|c| c.to_ascii_lowercase()).collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0; b.len() + 1];
    for i in 1..=a.len() {
        cur[0] = i;
        for j in 1..=b.len() {
            let cost = if a[i - 1] == b[j - 1] { 0 } else { 1 };
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

/// Normalizes a name for comparison across naming conventions:
/// `toUpperCase`, `to_upper_case` and `TO_UPPER_CASE` all become `touppercase`.
fn squash(s: &str) -> String {
    s.chars().filter(|c| *c != '_').map(|c| c.to_ascii_lowercase()).collect()
}

/// The candidates closest to `name`, best first (at most 3). When none is
/// within the edit-distance limit, candidates that extend `name` or that
/// `name` extends (`network` → `net`) are offered instead.
pub fn closest<'a>(name: &str, candidates: impl IntoIterator<Item = &'a str>) -> Vec<&'a str> {
    let sq = squash(name);
    let limit = (name.len() / 3).max(1);
    let cands: Vec<&str> = candidates.into_iter().filter(|c| *c != name && !c.is_empty()).collect();
    let mut scored: Vec<(usize, &str)> = cands
        .iter()
        .filter_map(|c| {
            let d = if squash(c) == sq { 0 } else { distance(name, c) };
            (d <= limit).then_some((d, *c))
        })
        .collect();
    if scored.is_empty() {
        scored = cands
            .iter()
            .filter(|c| {
                let sc = squash(c);
                sc.len() >= 3 && sq.len() >= 3 && (sq.starts_with(&sc) || sc.starts_with(&sq))
            })
            .map(|c| (c.len().abs_diff(name.len()), *c))
            .collect();
    }
    scored.sort();
    scored.dedup();
    scored.into_iter().take(3).map(|(_, c)| c).collect()
}

/// Adds "available: a, b, c" (up to 10) to a diagnostic.
pub fn list_available(d: Diagnostic, what: &str, names: &[String]) -> Diagnostic {
    if names.is_empty() {
        return d;
    }
    let shown: Vec<&str> = names.iter().take(10).map(|s| s.as_str()).collect();
    let more = if names.len() > 10 { format!(" (and {} more)", names.len() - 10) } else { String::new() };
    d.note(format!("{what}: {}{more}", shown.join(", ")))
}

/// A foreign method name and its Glass replacement.
pub enum MethodAlias {
    /// Rename to this method (certain when it exists on the receiver).
    Rename(&'static str),
    /// `x.to_string()` → `"${x}"`.
    Interpolate,
    /// Remove the call: `.iter()`, `.collect()`, `.clone()` (no lazy iterators,
    /// values are copied).
    Remove(&'static str),
    /// An in-place operation from another language whose Glass method
    /// returns a new value: `xs.sort()` → `xs.sorted()` (as a statement,
    /// `xs = xs.sorted()`).
    Pure(&'static str),
    /// No mechanical fix; explain.
    Explain(&'static str),
}

/// The alias table for methods (§5.1 rule 4).
pub fn method_alias(name: &str) -> Option<MethodAlias> {
    use MethodAlias::*;
    Some(match name {
        "length" | "size" | "count" | "len_" | "length_" => Rename("len"),
        "append" | "push_back" | "add_last" => Rename("push"),
        "includes" | "has" => Rename("contains"),
        "contains_key_" | "has_key" | "containsKey" | "hasKey" => Rename("contains_key"),
        "toUpperCase" | "upper" | "uppercase" | "to_uppercase" | "toUpper" => Rename("to_upper"),
        "toLowerCase" | "lower" | "lowercase" | "to_lowercase" | "toLower" => Rename("to_lower"),
        "indexOf" | "find_index" | "index" => Rename("index_of"),
        "startsWith" | "startswith" => Rename("starts_with"),
        "endsWith" | "endswith" => Rename("ends_with"),
        "trimStart" | "trim_left" | "lstrip" => Rename("trim_start"),
        "trimEnd" | "trim_right" | "rstrip" => Rename("trim_end"),
        "strip" => Rename("trim"),
        "toFixed" => Rename("to_fixed"),
        "reverse" => Pure("reversed"),
        "sort" => Pure("sorted"),
        "sort_by" | "sortBy" | "sort_by_key" => Pure("sorted_by"),
        "unwrap" => Explain("Glass has no `unwrap`: write `.expect(\"why this can't fail\")`, stating the invariant, or handle the case with `match`, `?` or `unwrap_or`"),
        "to_string" | "toString" | "str" | "string" | "to_str" | "as_str" => Interpolate,
        "iter" | "into_iter" | "iter_mut" | "collect" | "to_vec" | "toList" | "tolist" | "list" | "cloned" | "copied" => Remove("Glass has no lazy iterators: collection methods work on lists directly"),
        "clone" => Remove("values are copied on assignment, so there's nothing to clone"),
        "remove" => Explain("a `List` has `remove_at(i)` to remove by position; to remove by value, use `filter`"),
        "forEach" | "for_each" | "each" => Explain("use a `for` loop: `for x in xs { ... }`"),
        "extend" | "concat" | "push_all" | "addAll" => Explain("join lists with `+`: `xs = xs + ys`"),
        "items" | "entrySet" | "iteritems" => Rename("entries"),
        "add" | "put" => Explain("use `m[k] = v` for a Map, or `insert` for a Set"),
        "insert_at" => Rename("insert"),
        "get_or" | "getOrDefault" | "get_or_default" => Explain("write `m.get(k).unwrap_or(default)`"),
        "parse" | "parseInt" | "to_int" | "toInt" | "atoi" => Explain("strings have `parse_int()` and `parse_float()`, which return an `Option`"),
        "parseFloat" | "to_float_" => Rename("parse_float"),
        "substring" | "substr" | "slice_" | "charAt" | "char_at" => Explain("use `s.slice(start: i, end: j)` (character positions)"),
        "isEmpty" | "empty" => Rename("is_empty"),
        "isdigit" | "isDigit" | "is_numeric" => Rename("is_digit"),
        "isalpha" | "isAlpha" | "is_alphabetic" => Rename("is_alpha"),
        "isspace" | "isWhitespace" | "is_space" => Rename("is_whitespace"),
        "pop_back" | "popLast" => Rename("pop"),
        "first_" | "head" => Rename("first"),
        "last_" | "tail" => Rename("last"),
        "keySet" => Rename("keys"),
        "flatMap" | "flat_map_" => Rename("flat_map"),
        "reduce" | "foldl" | "inject" => Rename("fold"),
        "some" | "any_" => Rename("any"),
        "every" | "all_" => Rename("all"),
        "mapErr" | "map_error" => Rename("map_err"),
        "andThen" | "flatten_map" => Rename("and_then"),
        "unwrapOr" | "or_else" | "orElse" | "unwrap_or_default" => Rename("unwrap_or"),
        "okOr" | "ok_or_else" => Rename("ok_or"),
        "isSome" => Rename("is_some"),
        "isNone" => Rename("is_none"),
        "isOk" => Rename("is_ok"),
        "isErr" => Rename("is_err"),
        "splitWhitespace" => Rename("split_whitespace"),
        "padStart" | "rjust" => Rename("pad_left"),
        "padEnd" | "ljust" => Rename("pad_right"),
        "replaceAll" | "replace_all" => Rename("replace"),
        "abs_" => Rename("abs"),
        _ => return None,
    })
}

/// A foreign free-function name and what Glass writes instead.
pub fn function_alias(name: &str) -> Option<(&'static str, Option<FnAliasFix>)> {
    use FnAliasFix::*;
    Some(match name {
        "println" | "puts" | "console_log" | "printf" | "echo" | "say" => ("write `print(...)`", Some(RenameTo("print"))),
        "eprintln" => ("write `eprint(...)`", Some(RenameTo("eprint"))),
        "len" | "length" | "size" | "count" => ("use the method: `xs.len()`", Some(ToMethod("len"))),
        "str" | "string" | "String" | "to_string" | "toString" => ("interpolate instead: `\"${x}\"`", Some(Interpolate)),
        "int" | "parseInt" | "atoi" => ("use `s.parse_int()`, which returns an `Option[Int]`", None),
        "float" | "parseFloat" => ("use `s.parse_float()`, which returns an `Option[Float]`", None),
        "sorted" | "sort" => ("use the method: `xs.sorted()`", Some(ToMethod("sorted"))),
        "reversed" | "reverse" => ("use the method: `xs.reversed()`", Some(ToMethod("reversed"))),
        "sum" => ("use the method: `xs.sum()`", Some(ToMethod("sum"))),
        "enumerate" => ("use the method: `xs.enumerate()`", Some(ToMethod("enumerate"))),
        "abs" => ("use the method: `x.abs()`", Some(ToMethod("abs"))),
        "max" => ("use the method: `a.max(b)`, or `xs.max()` for a list", None),
        "min" => ("use the method: `a.min(b)`, or `xs.min()` for a list", None),
        "zip" => ("use the method: `a.zip(b)`", None),
        "range" => ("write a range: `0..n`", None),
        "assert_eq" | "assertEqual" | "assert_equal" | "expect_eq" => ("Glass has one assertion: `assert(a == b)`", Some(AssertEq)),
        "unreachable" => ("call `panic(\"why this can't happen\")`", None),
        "args" | "argv" => ("command-line arguments are the parameter of `fn main(args: List[String])`", None),
        "unwrap" => ("Glass has no `unwrap`: write `x.expect(\"why this can't fail\")`", None),
        "input" | "readline" | "read_line" | "gets" | "scanf" => ("use `std.io`: `io.read_line()`", None),
        "exit" => ("return from `main`: `Ok(())` exits with 0 and `Err(e)` with 1", None),
        "format" | "sprintf" => ("interpolate: `\"${a} and ${b}\"`", None),
        _ => return None,
    })
}

pub enum FnAliasFix {
    RenameTo(&'static str),
    /// `len(x)` → `x.len()`.
    ToMethod(&'static str),
    /// `str(x)` → `"${x}"`.
    Interpolate,
    /// `assert_eq(a, b)` → `assert(a == b)`.
    AssertEq,
}

/// Type names from other languages.
pub fn type_alias(name: &str) -> Option<&'static str> {
    Some(match name {
        "int" | "i8" | "i16" | "i32" | "i64" | "i128" | "isize" | "u8" | "u16" | "u32" | "u64" | "usize" | "Integer" | "long"
        | "Long" | "number" | "Number" | "Int64" | "Int32" => "Int",
        "float" | "f32" | "f64" | "double" | "Double" | "Float64" | "Float32" => "Float",
        "bool" | "boolean" | "Boolean" => "Bool",
        "char" | "rune" | "Character" => "Char",
        "string" | "str" | "Str" | "&str" => "String",
        "Vec" | "Array" | "ArrayList" | "list" | "array" | "Slice" | "Sequence" | "Seq" => "List",
        "HashMap" | "BTreeMap" | "Dict" | "dict" | "Dictionary" | "HashTable" | "Hashtable" | "map" | "Record" => "Map",
        "HashSet" | "BTreeSet" | "set" => "Set",
        "Optional" | "Maybe" | "Nullable" => "Option",
        "Either" | "Expected" => "Result",
        "Byte" | "ByteArray" | "bytes" | "Buffer" => "Bytes",
        "void" | "Void" | "Unit" | "None" => "()",
        _ => return None,
    })
}

/// Converts a name to `snake_case`.
pub fn to_snake(s: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = s.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if c.is_ascii_uppercase() {
            let prev = if i > 0 { chars[i - 1] } else { '_' };
            let next = chars.get(i + 1).copied().unwrap_or('_');
            if i > 0 && prev != '_' && (prev.is_ascii_lowercase() || prev.is_ascii_digit() || next.is_ascii_lowercase()) {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    let lead = s.len() - s.trim_start_matches('_').len();
    let core: String = out.trim_matches('_').split('_').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("_");
    format!("{}{}", "_".repeat(lead), core)
}

/// Converts a name to `PascalCase`.
pub fn to_pascal(s: &str) -> String {
    let snake = to_snake(s);
    snake
        .split('_')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let mut c = p.chars();
            match c.next() {
                Some(f) => f.to_ascii_uppercase().to_string() + c.as_str(),
                None => String::new(),
            }
        })
        .collect()
}

/// Converts a name to `SCREAMING_SNAKE_CASE`.
pub fn to_screaming(s: &str) -> String {
    to_snake(s).to_ascii_uppercase()
}

pub fn is_snake(s: &str) -> bool {
    let core = s.trim_start_matches('_');
    core.is_empty() || (core.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') && !core.starts_with(|c: char| c.is_ascii_digit()))
}

pub fn is_pascal(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_uppercase()) && !s.contains('_') && !(s.len() > 1 && s.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()) && s.len() > 3)
}

pub fn is_screaming(s: &str) -> bool {
    s.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_') && s.starts_with(|c: char| c.is_ascii_uppercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn case_conversions() {
        assert_eq!(to_snake("getUserName"), "get_user_name");
        assert_eq!(to_snake("HTTPServer"), "http_server");
        assert_eq!(to_snake("already_snake"), "already_snake");
        assert_eq!(to_pascal("my_type"), "MyType");
        assert_eq!(to_pascal("myType"), "MyType");
        assert_eq!(to_screaming("maxSize"), "MAX_SIZE");
        assert!(is_snake("top_words"));
        assert!(!is_snake("topWords"));
        assert!(is_pascal("WordCount"));
        assert!(is_pascal("T"));
        assert!(!is_pascal("Word_Count"));
        assert!(is_screaming("MAX_RETRIES"));
    }

    #[test]
    fn closest_names() {
        assert_eq!(closest("lenght", ["len", "length", "last"]), vec!["length"]);
        assert_eq!(closest("toUpper", ["to_upper", "to_lower"]), vec!["to_upper"]);
    }
}
