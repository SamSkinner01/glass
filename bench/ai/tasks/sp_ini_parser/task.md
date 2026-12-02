# Parse INI files

Write the Glass module `src/solution.gls`. It parses INI configuration text into a map from section names to maps of keys and values.

## What to implement

```glass
/// Why INI text couldn't be parsed. Line numbers start at 1.
pub enum IniError {
    BadSection(line: Int),
    MissingEquals(line: Int),
    EmptyKey(line: Int),
}

/// Parses INI text into sections of key/value pairs.
pub fn parse_ini(text: String) -> Result[Map[String, Map[String, String]], IniError]

/// The value of `key` in `section`, or None if either is missing.
pub fn lookup(ini: Map[String, Map[String, String]], section: String, key: String) -> Option[String]
```

## Rules

- Split the text into lines on `\n`; line numbers start at 1. Trim leading and trailing whitespace (including a `\r` from Windows line endings) from every line before looking at it.
- A blank line is skipped. A line whose first character is `;` or `#` is a comment and is skipped. There are no comments at the end of other lines: in `path = /tmp ; x` the value is `/tmp ; x`.
- A line starting with `[` is a **section header**. It must end with `]`; the name is the text between the brackets, trimmed, and must not be empty. Otherwise the error is `BadSection(line)`. The header makes that section current. Every section with a header appears in the result, even if it has no keys. A header that repeats an earlier name continues the same section (the keys merge).
- Any other line is `key = value`. It must contain `=` (otherwise `MissingEquals(line)`). The key is the text before the **first** `=`, trimmed, and must not be empty (otherwise `EmptyKey(line)`). The value is the text after it, trimmed. If the trimmed value is at least two characters long and both starts and ends with `"`, those two quote characters are removed and the text between them is kept exactly (`motd = "  hi # there "` gives `  hi # there `); no other quote handling or escaping exists.
- The pair goes into the current section. Before the first header, the current section is `""`; that section is in the result only if at least one key was added to it.
- A key that repeats in the same section replaces the earlier value.
- Section names and keys are case-sensitive.
- Lines are processed in order, and the first error is returned.

No capabilities are needed: the functions are pure.
