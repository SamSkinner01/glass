```glass path=src/solution.gls
/// A parsed semantic version.
pub struct Version {
    major: Int,
    minor: Int,
    patch: Int,
    pre: List[String],
    build: List[String],
}

/// Why a version string couldn't be parsed.
pub enum SemverError {
    BadCore(text: String),
    LeadingZero(text: String),
    BadIdentifier(text: String),
}

fn is_digits(s: String) -> Bool {
    !s.is_empty() && s.chars().all(fn(c) => c.is_digit())
}

fn ident_char(c: Char) -> Bool {
    c.is_digit() || (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || c == '-'
}

fn check_ids(ids: List[String], strict: Bool) -> Result[(), SemverError] {
    for id in ids {
        if id.is_empty() || !id.chars().all(fn(c) => ident_char(c)) {
            return Err(SemverError.BadIdentifier(text: id))
        }
        if strict && is_digits(id) && id.len() > 1 && id.starts_with("0") {
            return Err(SemverError.LeadingZero(text: id))
        }
    }
    Ok(())
}

/// Parses a version such as "1.0.0-rc.1+build.5".
pub fn parse_version(text: String) -> Result[Version, SemverError] {
    let chars = text.chars()
    let total = chars.len()
    var core_end = total
    var k = 0
    while k < total {
        if chars[k] == '-' || chars[k] == '+' {
            core_end = k
            break
        }
        k += 1
    }
    let core = text.slice(start: 0, end: core_end)
    let tail = text.slice(start: core_end, end: total)
    var pre_text: Option[String] = None
    var build_text: Option[String] = None
    if tail.starts_with("-") {
        let body = tail.slice(start: 1, end: tail.len())
        match body.index_of("+") {
            Some(p) => {
                pre_text = Some(body.slice(start: 0, end: p))
                build_text = Some(body.slice(start: p + 1, end: body.len()))
            },
            None => {
                pre_text = Some(body)
            },
        }
    } else if tail.starts_with("+") {
        build_text = Some(tail.slice(start: 1, end: tail.len()))
    }

    let parts = core.split(".")
    if parts.len() != 3 || !parts.all(fn(p) => is_digits(p)) {
        return Err(SemverError.BadCore(text: text))
    }
    for p in parts {
        if p.len() > 1 && p.starts_with("0") {
            return Err(SemverError.LeadingZero(text: p))
        }
    }
    let major = parts[0].parse_int().expect("digits were checked")
    let minor = parts[1].parse_int().expect("digits were checked")
    let patch = parts[2].parse_int().expect("digits were checked")

    let pre = match pre_text {
        Some(s) => s.split("."),
        None => [],
    }
    let build = match build_text {
        Some(s) => s.split("."),
        None => [],
    }
    check_ids(pre, strict: true)?
    check_ids(build, strict: false)?
    Ok(Version { major, minor, patch, pre, build })
}

fn sign_int(a: Int, b: Int) -> Int {
    if a < b {
        -1
    } else if a > b {
        1
    } else {
        0
    }
}

fn cmp_ident(x: String, y: String) -> Int {
    let xn = is_digits(x)
    let yn = is_digits(y)
    if xn && yn {
        let xi = x.parse_int().expect("numeric identifier")
        let yi = y.parse_int().expect("numeric identifier")
        sign_int(a: xi, b: yi)
    } else if xn {
        -1
    } else if yn {
        1
    } else if x < y {
        -1
    } else if x > y {
        1
    } else {
        0
    }
}

/// -1, 0 or 1 as `a` has lower, equal or higher precedence than `b`.
pub fn compare(a: Version, b: Version) -> Int {
    let cores = [(a.major, b.major), (a.minor, b.minor), (a.patch, b.patch)]
    for (x, y) in cores {
        let c = sign_int(a: x, b: y)
        if c != 0 {
            return c
        }
    }
    if a.pre.is_empty() && b.pre.is_empty() {
        return 0
    }
    if a.pre.is_empty() {
        return 1
    }
    if b.pre.is_empty() {
        return -1
    }
    let shared = a.pre.len().min(b.pre.len())
    for i in 0..shared {
        let c = cmp_ident(x: a.pre[i], y: b.pre[i])
        if c != 0 {
            return c
        }
    }
    sign_int(a: a.pre.len(), b: b.pre.len())
}

/// The texts sorted by precedence, lowest first.
pub fn sort_versions(texts: List[String]) -> Result[List[String], SemverError] {
    var items: List[(String, Version)] = []
    for t in texts {
        let v = parse_version(t)?
        items.push((t, v))
    }
    var out: List[(String, Version)] = []
    for item in items {
        var pos = out.len()
        while pos > 0 && compare(a: out[pos - 1].1, b: item.1) > 0 {
            pos -= 1
        }
        out.insert(at: pos, value: item)
    }
    Ok(out.map(fn(p) => p.0))
}
```
