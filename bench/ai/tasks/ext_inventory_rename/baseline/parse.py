from commands import Add, Command, Delete, Remove, Rename

MAX_QTY = 1_000_000


def valid_sku(text: str) -> bool:
    """A SKU is an uppercase ASCII letter followed by uppercase letters, digits and `-`."""
    if not text or not ("A" <= text[0] <= "Z"):
        return False
    return all("A" <= c <= "Z" or "0" <= c <= "9" or c == "-" for c in text)


def parse_command(line: str) -> Command:
    """Parses "add SKU QTY", "remove SKU QTY", "delete SKU" or "rename OLD NEW"; raises ValueError."""
    words = line.split()
    if not words:
        raise ValueError("empty command")
    verb, args = words[0], words[1:]
    match verb:
        case "add" | "remove":
            if len(args) != 2:
                raise ValueError(f"`{verb}` takes 2 arguments, got {len(args)}")
            sku = _sku(args[0])
            qty = _quantity(args[1])
            return Add(sku=sku, qty=qty) if verb == "add" else Remove(sku=sku, qty=qty)
        case "delete":
            if len(args) != 1:
                raise ValueError(f"`delete` takes 1 argument, got {len(args)}")
            return Delete(sku=_sku(args[0]))
        case "rename":
            if len(args) != 2:
                raise ValueError(f"`rename` takes 2 arguments, got {len(args)}")
            old = _sku(args[0])
            new = _sku(args[1])
            if old == new:
                raise ValueError("`rename` needs two different SKUs")
            return Rename(old=old, new=new)
        case _:
            raise ValueError(f"unknown command `{verb}`")


def _sku(text: str) -> str:
    if not valid_sku(text):
        raise ValueError(f"invalid SKU `{text}`")
    return text


def _quantity(text: str) -> int:
    if not text or not all("0" <= c <= "9" for c in text) or len(text) > 7 or not (1 <= int(text) <= MAX_QTY):
        raise ValueError(f"quantity must be a whole number from 1 to {MAX_QTY}, got `{text}`")
    return int(text)
