```glass path=src/solution.gls
/// Why INI text couldn't be parsed. Line numbers start at 1.
pub enum IniError {
    BadSection(line: Int),
    MissingEquals(line: Int),
    EmptyKey(line: Int),
}

/// Parses INI text into sections of key/value pairs.
pub fn parse_ini(text: String) -> Result[Map[String, Map[String, String]], IniError] {
    var result: Map[String, Map[String, String]] = [:]
    var current = ""
    for (i, raw) in text.split("\n").enumerate() {
        let n = i + 1
        let line = raw.trim()
        if line.is_empty() || line.starts_with(";") || line.starts_with("#") {
            continue
        }
        if line.starts_with("[") {
            if !line.ends_with("]") || line.len() < 2 {
                return Err(IniError.BadSection(line: n))
            }
            let name = line.slice(start: 1, end: line.len() - 1).trim()
            if name.is_empty() {
                return Err(IniError.BadSection(line: n))
            }
            current = name
            if !result.contains_key(name) {
                result[name] = [:]
            }
            continue
        }
        let p = match line.index_of("=") {
            Some(p) => p,
            None => return Err(IniError.MissingEquals(line: n)),
        }
        let key = line.slice(start: 0, end: p).trim()
        if key.is_empty() {
            return Err(IniError.EmptyKey(line: n))
        }
        var value = line.slice(start: p + 1, end: line.len()).trim()
        if value.len() >= 2 && value.starts_with("\"") && value.ends_with("\"") {
            value = value.slice(start: 1, end: value.len() - 1)
        }
        if !result.contains_key(current) {
            result[current] = [:]
        }
        result[current][key] = value
    }
    Ok(result)
}

/// The value of `key` in `section`, or None if either is missing.
pub fn lookup(ini: Map[String, Map[String, String]], section: String, key: String) -> Option[String] {
    ini.get(section).and_then(fn(m) => m.get(key))
}
```
