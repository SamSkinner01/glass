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
    let k = c.code()
    (k >= 48 && k <= 57) || (k >= 65 && k <= 90) || (k >= 97 && k <= 122) || k == 45
}

fn is_ident(s: String) -> Bool {
    !s.is_empty() && s.chars().all(fn(c) => ident_char(c: c))
}

/// Splits dot-separated identifiers; an empty section gives one empty identifier.
fn split_ids(s: String) -> List[String] {
    if s.is_empty() {
        return [""]
    }
    s.split(".")
}

/// Parses a version such as "1.0.0-rc.1+build.5".
pub fn parse_version(text: String) -> Result[Version, SemverError] {
    let plus_parts = text.split("+")
    let head = plus_parts[0]
    let has_build = plus_parts.len() > 1
    let build_text = plus_parts.skip(1).join("+")

    let dash_parts = head.split("-")
    let core = dash_parts[0]
    let has_pre = dash_parts.len() > 1
    let pre_text = dash_parts.skip(1).join("-")

    let nums = core.split(".")
    if nums.len() != 3 || !nums.all(fn(p) => is_digits(p)) {
        return Err(SemverError.BadCore(text: text))
    }
    for p in nums {
        if p.len() > 1 && p.starts_with("0") {
            return Err(SemverError.LeadingZero(text: p))
        }
    }
    var pre: List[String] = []
    if has_pre {
        for id in split_ids(pre_text) {
            if !is_ident(id) {
                return Err(SemverError.BadIdentifier(text: id))
            }
            if is_digits(id) && id.len() > 1 && id.starts_with("0") {
                return Err(SemverError.LeadingZero(text: id))
            }
            pre.push(id)
        }
    }
    var build: List[String] = []
    if has_build {
        for id in split_ids(build_text) {
            if !is_ident(id) {
                return Err(SemverError.BadIdentifier(text: id))
            }
            build.push(id)
        }
    }
    Ok(Version {
        major: nums[0].parse_int().unwrap_or(0),
        minor: nums[1].parse_int().unwrap_or(0),
        patch: nums[2].parse_int().unwrap_or(0),
        pre: pre,
        build: build,
    })
}

fn cmp_int(x: Int, y: Int) -> Int {
    if x < y {
        -1
    } else if x > y {
        1
    } else {
        0
    }
}

fn compare_ident(a: String, b: String) -> Int {
    let a_num = is_digits(a)
    let b_num = is_digits(b)
    if a_num && b_num {
        return cmp_int(x: a.parse_int().unwrap_or(0), y: b.parse_int().unwrap_or(0))
    }
    if a_num {
        return -1
    }
    if b_num {
        return 1
    }
    if a < b {
        -1
    } else if a > b {
        1
    } else {
        0
    }
}

/// -1, 0 or 1 as `a` has lower, equal or higher precedence than `b`.
pub fn compare(a: Version, b: Version) -> Int {
    if a.major != b.major {
        return cmp_int(x: a.major, y: b.major)
    }
    if a.minor != b.minor {
        return cmp_int(x: a.minor, y: b.minor)
    }
    if a.patch != b.patch {
        return cmp_int(x: a.patch, y: b.patch)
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
    var i = 0
    while i < a.pre.len() && i < b.pre.len() {
        let c = compare_ident(a: a.pre[i], b: b.pre[i])
        if c != 0 {
            return c
        }
        i += 1
    }
    cmp_int(x: a.pre.len(), y: b.pre.len())
}

/// The texts sorted by precedence, lowest first.
pub fn sort_versions(texts: List[String]) -> Result[List[String], SemverError] {
    var parsed: List[Version] = []
    for t in texts {
        parsed.push(parse_version(t)?)
    }
    var order: List[Int] = []
    for i in 0..parsed.len() {
        var pos = order.len()
        var j = 0
        while j < order.len() {
            if compare(a: parsed[i], b: parsed[order[j]]) < 0 {
                pos = j
                break
            }
            j += 1
        }
        order.insert(at: pos, value: i)
    }
    var out: List[String] = []
    for i in order {
        out.push(texts[i])
    }
    Ok(out)
}
```
