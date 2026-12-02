import json
import sys

from methods import decode_method
from receipt import Charge, receipt


def main() -> int:
    """Reads a JSON array of {"amount_cents": N, "paid_with": METHOD} from standard input and prints a receipt."""
    try:
        items = json.loads(sys.stdin.read())
        charges = [Charge(amount_cents=item["amount_cents"], paid_with=decode_method(json.dumps(item["paid_with"])))
                   for item in items]
    except (ValueError, KeyError, TypeError) as e:
        print(f"error: {e}", file=sys.stderr)
        return 1
    print(receipt(charges))
    return 0


if __name__ == "__main__":
    sys.exit(main())
