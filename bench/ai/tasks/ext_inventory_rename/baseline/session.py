from dataclasses import dataclass, field

from commands import describe
from parse import parse_command
from store import StoreError, apply, explain


@dataclass
class Session:
    """The stock after a run of commands, and the description of each command applied."""
    stock: dict[str, int] = field(default_factory=dict)
    history: list[str] = field(default_factory=list)


def process(lines: list[str]) -> Session:
    """Parses and applies every non-blank line in order, starting from an empty stock.

    Raises ValueError("line N: message") for the first line that fails, where N counts
    every line from 1 and message is the parse error or explain(store error).
    """
    stock: dict[str, int] = {}
    history = []
    for i, line in enumerate(lines):
        if not line.strip():
            continue
        try:
            command = parse_command(line)
            stock = apply(stock, command)
        except ValueError as e:
            raise ValueError(f"line {i + 1}: {e}") from None
        except StoreError as e:
            raise ValueError(f"line {i + 1}: {explain(e)}") from None
        history.append(describe(command))
    return Session(stock=stock, history=history)
