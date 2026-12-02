from dataclasses import dataclass


@dataclass
class Record:
    """One non-blank line of CSV text: its line number, counting every line from 1, and its fields."""
    line: int
    fields: list[str]


class CsvError(Exception):
    """Why CSV text couldn't be read: the line number and "unclosed quote" or
    "text after closing quote"."""

    def __init__(self, line: int, reason: str):
        super().__init__(line, reason)
        self.line = line
        self.reason = reason


def parse_csv(text: str) -> list[Record]:
    """Splits CSV text into records, one for each line that isn't empty or only whitespace.

    Raises CsvError.
    """
    records = []
    for i, line in enumerate(text.splitlines()):
        if not line.strip():
            continue
        try:
            fields = parse_line(line)
        except ValueError as e:
            raise CsvError(i + 1, str(e)) from None
        records.append(Record(line=i + 1, fields=fields))
    return records


def parse_line(line: str) -> list[str]:
    """The fields of one line, split at commas; raises ValueError(reason).

    A field whose first character is `"` is quoted: it runs to the next `"` that isn't doubled,
    and inside it `""` stands for one `"` and commas are ordinary characters. A `"` anywhere else
    is an ordinary character. Nothing is trimmed. Reasons: "unclosed quote", or "text after
    closing quote" when a quoted field's closing quote isn't followed by a comma or the end of
    the line.
    """
    fields = []
    field = ""
    quoted = False
    closed = False
    i = 0
    while i < len(line):
        c = line[i]
        if quoted:
            if c != '"':
                field += c
            elif i + 1 < len(line) and line[i + 1] == '"':
                field += '"'
                i += 1
            else:
                quoted = False
                closed = True
        elif c == ",":
            fields.append(field)
            field = ""
            closed = False
        elif closed:
            raise ValueError("text after closing quote")
        elif c == '"' and not field:
            quoted = True
        else:
            field += c
        i += 1
    if quoted:
        raise ValueError("unclosed quote")
    fields.append(field)
    return fields
