from commands import Adjust, Command, Discard, JournalLine, Receive, Ship, Transfer
from dates import Date, parse_date
from validate import MAX_QTY, parse_delta, parse_quantity, valid_location, valid_lot, valid_sku


def parse_line(line: str) -> JournalLine:
    """Parses one journal line: a date, a command word and its arguments, separated by any
    whitespace.

      DATE receive SKU LOCATION QTY LOT EXPIRY
      DATE ship SKU QTY
      DATE adjust SKU LOCATION LOT DELTA
      DATE transfer SKU FROM TO QTY
      DATE discard SKU LOCATION

    Raises ValueError, checking in this order: "empty line"; "invalid date `X`"; "missing command";
    "unknown command `X`"; "`VERB` takes N arguments, got M"; then each argument from left to
    right ("invalid SKU `X`", "invalid location `X`", "invalid lot `X`",
    "invalid expiry date `X`", the quantity or adjustment message); then
    "`transfer` needs two different locations".
    """
    words = line.split()
    if not words:
        raise ValueError("empty line")
    date = parse_date(words[0])
    if date is None:
        raise ValueError(f"invalid date `{words[0]}`")
    if len(words) == 1:
        raise ValueError("missing command")
    return JournalLine(date=date, command=_parse_command(words[1], words[2:]))


def _parse_command(verb: str, args: list[str]) -> Command:
    match verb:
        case "receive":
            _expect_args(verb, args, 5)
            sku = _sku(args[0])
            location = _location(args[1])
            qty = _quantity(args[2])
            lot = _lot(args[3])
            expiry = _expiry(args[4])
            return Receive(sku=sku, location=location, qty=qty, lot=lot, expiry=expiry)
        case "ship":
            _expect_args(verb, args, 2)
            sku = _sku(args[0])
            qty = _quantity(args[1])
            return Ship(sku=sku, qty=qty)
        case "adjust":
            _expect_args(verb, args, 4)
            sku = _sku(args[0])
            location = _location(args[1])
            lot = _lot(args[2])
            delta = _delta(args[3])
            return Adjust(sku=sku, location=location, lot=lot, delta=delta)
        case "transfer":
            _expect_args(verb, args, 4)
            sku = _sku(args[0])
            source = _location(args[1])
            target = _location(args[2])
            qty = _quantity(args[3])
            if source == target:
                raise ValueError("`transfer` needs two different locations")
            return Transfer(sku=sku, source=source, target=target, qty=qty)
        case "discard":
            _expect_args(verb, args, 2)
            sku = _sku(args[0])
            location = _location(args[1])
            return Discard(sku=sku, location=location)
    raise ValueError(f"unknown command `{verb}`")


def _expect_args(verb: str, args: list[str], count: int) -> None:
    if len(args) != count:
        raise ValueError(f"`{verb}` takes {count} arguments, got {len(args)}")


def _sku(text: str) -> str:
    if not valid_sku(text):
        raise ValueError(f"invalid SKU `{text}`")
    return text


def _location(text: str) -> str:
    if not valid_location(text):
        raise ValueError(f"invalid location `{text}`")
    return text


def _lot(text: str) -> str:
    if not valid_lot(text):
        raise ValueError(f"invalid lot `{text}`")
    return text


def _expiry(text: str) -> Date:
    expiry = parse_date(text)
    if expiry is None:
        raise ValueError(f"invalid expiry date `{text}`")
    return expiry


def _quantity(text: str) -> int:
    qty = parse_quantity(text)
    if qty is None:
        raise ValueError(f"quantity must be a whole number from 1 to {MAX_QTY}, got `{text}`")
    return qty


def _delta(text: str) -> int:
    delta = parse_delta(text)
    if delta is None:
        raise ValueError(f"adjustment must be a non-zero whole number from -{MAX_QTY} to {MAX_QTY}, got `{text}`")
    return delta
