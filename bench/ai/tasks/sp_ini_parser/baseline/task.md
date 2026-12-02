# Parse INI files

Write the Python module `solution.py`. It parses INI configuration text into a dict from section names to dicts of keys and values. Don't use `configparser`; implement the rules below.

## What to implement

```python
class IniError(Exception):
    """Why INI text couldn't be parsed.

    kind is "bad_section", "missing_equals" or "empty_key"; line is 1-based.
    """

    def __init__(self, kind: str, line: int):
        super().__init__(kind, line)
        self.kind = kind
        self.line = line


def parse_ini(text: str) -> dict[str, dict[str, str]]:
    """Parses INI text into sections of key/value pairs; raises IniError."""


def lookup(ini: dict[str, dict[str, str]], section: str, key: str) -> str | None:
    """The value of `key` in `section`, or None if either is missing."""
```

Include the `IniError` class exactly as shown.

## Rules

- Split the text into lines on `\n`; line numbers start at 1. Trim leading and trailing whitespace (including a `\r` from Windows line endings) from every line before looking at it.
- A blank line is skipped. A line whose first character is `;` or `#` is a comment and is skipped. There are no comments at the end of other lines: in `path = /tmp ; x` the value is `/tmp ; x`.
- A line starting with `[` is a **section header**. It must end with `]`; the name is the text between the brackets, trimmed, and must not be empty. Otherwise raise `IniError("bad_section", line)`. The header makes that section current. Every section with a header appears in the result, even if it has no keys. A header that repeats an earlier name continues the same section (the keys merge).
- Any other line is `key = value`. It must contain `=` (otherwise `IniError("missing_equals", line)`). The key is the text before the **first** `=`, trimmed, and must not be empty (otherwise `IniError("empty_key", line)`). The value is the text after it, trimmed. If the trimmed value is at least two characters long and both starts and ends with `"`, those two quote characters are removed and the text between them is kept exactly (`motd = "  hi # there "` gives `  hi # there `); no other quote handling or escaping exists.
- The pair goes into the current section. Before the first header, the current section is `""`; that section is in the result only if at least one key was added to it.
- A key that repeats in the same section replaces the earlier value.
- Section names and keys are case-sensitive.
- Lines are processed in order, and the first error is raised.
