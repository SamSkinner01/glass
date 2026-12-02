```glass path=src/solution.gls
/// Why INI text couldn't be parsed. Line numbers start at 1.
pub enum IniError {
    BadSection(line: Int),
    MissingEquals(line: Int),
    EmptyKey(line: Int),
}

/// Parses INI text into sections of key/value pairs.
pub fn parse_ini(text: String) -> Result[Map[String, Map[String, String]], IniError] {
    var sections: Map[String, Map[String, String]] = [:]
    var current = ""
    var line_no = 0
    for raw in text.split("\n") {
        line_no += 1
        let line = raw.trim()
        if line.is_empty() || line.starts_with(";") || line.starts_with("#") {
            continue
        }
        if line.starts_with("[") {
            if !line.ends_with("]") {
                return Err(IniError.BadSection(line: line_no))
            }
            let name = line.slice(start: 1, end: line.len() - 1).trim()
            if name.is_empty() {
                return Err(IniError.BadSection(line: line_no))
            }
            current = name
            if !sections.contains_key(current) {
                sections[current] = [:]
            }
            continue
        }
        let parts = line.split("=")
        if parts.len() < 2 {
            return Err(IniError.MissingEquals(line: line_no))
        }
        let key = parts[0].trim()
        if key.is_empty() {
            return Err(IniError.EmptyKey(line: line_no))
        }
        var value = parts.skip(1).join("=").trim()
        if value.len() >= 2 && value.starts_with("\"") && value.ends_with("\"") {
            value = value.slice(start: 1, end: value.len() - 1)
        }
        if !sections.contains_key(current) {
            sections[current] = [:]
        }
        sections[current][key] = value
    }
    Ok(sections)
}

/// The value of `key` in `section`, or None if either is missing.
pub fn lookup(ini: Map[String, Map[String, String]], section: String, key: String) -> Option[String] {
    match ini.get(section) {
        None => None,
        Some(keys) => keys.get(key),
    }
}
```
