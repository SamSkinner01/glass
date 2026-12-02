#!/usr/bin/env python3
"""Generates the inputs of the data benchmarks, deterministically (fixed seeds).

    gen_data.py DIR [--scale F] [--only FILE,...]

writes into DIR:
  sales.csv   CSV group-by                     2,000,000 rows   (≈ 57 MB)
  words.txt   word frequency                   500,000 lines    (≈ 39 MB)
  fasta.txt   k-nucleotide (Benchmarks Game fasta output, N = 2,500,000; ≈ 25 MB)
  orders.json JSON decode/encode               220,000 orders   (≈ 100 MB)
  app.log     regex log scan                   1,000,000 lines  (≈ 96 MB)
  source.txt  tokenizer                        ≈ 30 MB of Glass-like source

--scale 1 is the benchmark size; the differential tests use a small scale. --only writes just
the named files.
"""
import bisect
import json
import os
import random
import sys

REGIONS = ["north", "south", "east", "west", "central", "north-east", "north-west",
           "south-east", "south-west", "islands", "highlands", "coast"]


def words(rng, n):
    syll = ["ka", "lo", "mi", "re", "su", "ta", "ve", "no", "pi", "da", "go", "be", "zu", "ri", "an", "el"]
    out = set()
    while len(out) < n:
        out.add("".join(rng.choice(syll) for _ in range(rng.randint(1, 4))))
    return sorted(out)


def sales(path, rows, rng):
    products = words(rng, 400)
    with open(path, "w") as f:
        f.write("id,region,product,qty,price\n")
        for i in range(rows):
            if i % 10007 == 5:
                f.write(f"{i},broken row\n")
                continue
            region = REGIONS[min(int(rng.expovariate(0.35)), len(REGIONS) - 1)]
            product = products[min(int(rng.paretovariate(1.2)) - 1, len(products) - 1)]
            qty = rng.randint(1, 50)
            price = rng.randint(50, 99999) / 100
            f.write(f"{i},{region},{product},{qty},{price:.2f}\n")


def text(path, lines, rng):
    vocab = words(rng, 20000)
    # Zipf-like: a few very common words, a long tail.
    weights = [1.0 / (k + 1) for k in range(len(vocab))]
    cum = []
    total = 0.0
    for w in weights:
        total += w
        cum.append(total)
    import bisect
    with open(path, "w") as f:
        for _ in range(lines):
            n = rng.randint(4, 16)
            ws = []
            for _ in range(n):
                w = vocab[bisect.bisect_left(cum, rng.random() * total)]
                if rng.random() < 0.1:
                    w = w.capitalize()
                ws.append(w)
            f.write(" ".join(ws) + "\n")


# The Benchmarks Game fasta program (its own LCG, so the output is the same everywhere).
ALU = ("GGCCGGGCGCGGTGGCTCACGCCTGTAATCCCAGCACTTTGG"
       "GAGGCCGAGGCGGGCGGATCACCTGAGGTCAGGAGTTCGAGA"
       "CCAGCCTGGCCAACATGGTGAAACCCCGTCTCTACTAAAAAT"
       "ACAAAAATTAGCCGGGCGTGGTGGCGCGCGCCTGTAATCCCA"
       "GCTACTCGGGAGGCTGAGGCAGGAGAATCGCTTGAACCCGGG"
       "AGGCGGAGGTTGCAGTGAGCCGAGATCGCGCCACTGCACTCC"
       "AGCCTGGGCGACAGAGCGAGACTCCGTCTCAAAAA")
IUB = [("a", 0.27), ("c", 0.12), ("g", 0.12), ("t", 0.27), ("B", 0.02), ("D", 0.02), ("H", 0.02),
       ("K", 0.02), ("M", 0.02), ("N", 0.02), ("R", 0.02), ("S", 0.02), ("V", 0.02), ("W", 0.02),
       ("Y", 0.02)]
HOMO_SAPIENS = [("a", 0.3029549426680), ("c", 0.1979883004921), ("g", 0.1975473066391),
                ("t", 0.3015094502008)]
IM, IA, IC = 139968, 3877, 29573


def fasta(path, n):
    """fasta N: ONE (2N bases of ALU), TWO (3N random IUB) and THREE (5N random homo sapiens),
    60 bases a line. k-nucleotide reads THREE."""
    last = 42

    def lines(f, seq):
        for i in range(0, len(seq), 60):
            f.write(seq[i:i + 60] + "\n")

    def random_part(f, table, count):
        nonlocal last
        # The symbol for every LCG state: the first whose cumulative probability exceeds it.
        cum, total = [], 0.0
        for _, p in table:
            total += p
            cum.append(total)
        lut = [table[min(bisect.bisect_right(cum, s / IM), len(table) - 1)][0] for s in range(IM)]
        out = []
        for _ in range(count):
            last = (last * IA + IC) % IM
            out.append(lut[last])
        lines(f, "".join(out))

    with open(path, "w") as f:
        f.write(">ONE Homo sapiens alu\n")
        reps = 2 * n // len(ALU) + 1
        lines(f, (ALU * reps)[:2 * n])
        f.write(">TWO IUB ambiguity codes\n")
        random_part(f, IUB, 3 * n)
        f.write(">THREE Homo sapiens frequency\n")
        random_part(f, HOMO_SAPIENS, 5 * n)


FIRST_NAMES = ["Ada", "Zoë", "José", "Mia", "Lars", "Chloé", "Björn", "Amara", "Kenji", "Søren",
               "Ana", "Liam", "Noah", "Élodie", "Mateo", "Yuki", "Priya", "Omar", "Ingrid", "Tomás"]
LAST_NAMES = ["Müller", "Smith", "García", "O'Brien", "Nakamura", "Novák", "Johansson", "Rossi",
              "Dubois", "Kowalski", "Silva", "Øster", "Nguyen", "Brown", "Fernández", "Ivanova"]
COUNTRIES = ["US", "DE", "GB", "FR", "JP", "BR", "IN", "NL", "SE", "ES", "IT", "CA"]
STATUSES = ["pending", "paid", "shipped", "delivered", "cancelled", "refunded"]
TAGS = ["gift", "express", "fragile", "b2b", "promo", "subscription"]
NOTES = ["Leave at the door", 'Call "before" delivery', "Back entrance\nring twice",
         "Fragile: glass \\ ceramics", "Gift wrap ✓", "Deliver after 18:00, s'il vous plaît"]
PRODUCTS = ["desk lamp", "chair", "notebook", "mug", "headphones", "backpack", "kettle",
            "monitor stand", "cable", "plant pot", "umbrella", "water bottle"]


def orders(path, n, rng):
    """A JSON array of n orders, one per line. Half the lines escape non-ASCII as \\uXXXX, the
    other half write it as UTF-8; `coupon` is present on about 10% of the orders, `note` is
    null on 80%, and items and customers carry fields the benchmark ignores."""
    customers = []
    for i in range(50_000):
        customers.append({
            "id": i + 1,
            "name": f"{rng.choice(FIRST_NAMES)} {rng.choice(LAST_NAMES)}",
            "email": f"user{i + 1}@example.com",
            "country": COUNTRIES[min(int(rng.expovariate(0.3)), len(COUNTRIES) - 1)],
            "vip": rng.random() < 0.05,
        })
    with open(path, "w") as f:
        f.write("[\n")
        for i in range(n):
            items = []
            for _ in range(rng.randint(1, 6)):
                items.append({
                    "sku": f"SKU-{rng.randint(1, 20000):05d}",
                    "name": rng.choice(PRODUCTS),
                    "qty": rng.randint(1, 5),
                    "unit_price": rng.randint(50, 50000) / 100,
                })
            order = {
                "id": 1_000_000 + i,
                "created_at": f"2026-{rng.randint(1, 12):02d}-{rng.randint(1, 28):02d}T"
                              f"{rng.randint(0, 23):02d}:{rng.randint(0, 59):02d}:{rng.randint(0, 59):02d}Z",
                "status": STATUSES[min(int(rng.expovariate(0.6)), len(STATUSES) - 1)],
                "customer": customers[min(int(rng.paretovariate(1.1)) - 1, len(customers) - 1)
                                      if rng.random() < 0.3 else rng.randrange(len(customers))],
                "items": items,
                "tags": rng.sample(TAGS, rng.randint(0, 3)),
                "note": rng.choice(NOTES) if rng.random() < 0.2 else None,
            }
            if rng.random() < 0.1:
                order["coupon"] = f"SAVE{rng.choice([5, 10, 15, 20])}"
            line = json.dumps(order, ensure_ascii=(i % 2 == 0), separators=(",", ":"))
            f.write(line + (",\n" if i + 1 < n else "\n"))
        f.write("]\n")


SERVICES = ["auth", "billing", "search", "cart", "orders", "users", "gateway", "inventory",
            "shipping", "reports"]
RESOURCES = ["users", "orders", "items", "carts", "invoices", "sessions", "products", "reviews"]
STATUS_CODES = [200] * 60 + [201] * 8 + [204] * 4 + [304] * 4 + [400] * 3 + [401] * 2 + \
    [403] * 1 + [404] * 6 + [409] * 1 + [429] * 2 + [500] * 4 + [502] * 2 + [503] * 2 + [504] * 1


def log(path, lines, rng):
    """An application log: mostly request lines, plus other messages and stack-trace lines."""
    levels = ["DEBUG"] * 15 + ["INFO"] * 60 + ["WARN"] * 15 + ["ERROR"] * 10
    methods = ["GET"] * 12 + ["POST"] * 5 + ["PUT"] * 2 + ["DELETE"]
    ms = 1_796_000_000_000
    with open(path, "w") as f:
        for _ in range(lines):
            ms += rng.randint(0, 40)
            s, frac = divmod(ms, 1000)
            m, sec = divmod(s, 60)
            h, mi = divmod(m, 60)
            ts = f"2026-11-30T{h % 24:02d}:{mi:02d}:{sec:02d}.{frac:03d}Z"
            level = rng.choice(levels)
            svc = rng.choice(SERVICES)
            r = rng.random()
            if r < 0.86:
                status = rng.choice(STATUS_CODES)
                f.write(f"{ts} {level} [{svc}] {rng.choice(methods)} /api/v{rng.randint(1, 3)}/"
                        f"{rng.choice(RESOURCES)}/{rng.randint(1, 999999)} status={status} "
                        f"dur={rng.randint(1, 3000)}ms user=u{rng.randint(1, 99999)}\n")
            elif r < 0.90:
                # Not an API path, so the pattern doesn't match even when the status is 5xx.
                f.write(f"{ts} {level} [{svc}] GET /health status={rng.choice([200, 503])} dur=1ms user=-\n")
            elif r < 0.95:
                f.write(f"{ts} {level} [{svc}] retrying upstream {rng.choice(SERVICES)} "
                        f"(attempt {rng.randint(1, 5)}) after status=5{rng.randint(0, 4):02d}\n")
            else:
                cls = rng.choice(["OrderService", "Cache", "HttpClient", "Db"])
                f.write(f"    at com.example.{cls}.call({cls}.java:{rng.randint(10, 900)})\n")


KEYWORDS = ["fn", "let", "var", "if", "else", "for", "in", "while", "return", "match", "struct",
            "true", "false"]
STRINGS = ["hello", "naïve café", "日本語のテキスト", "emoji 🎉 ok", 'say \\"hi\\"', "tab\\tand\\\\slash",
           "", "path/to/file.txt", "x = 1"]
COMMENTS = ["TODO: handle the empty case", "Ünïcödé in a comment — fine", "keep this in sync with fmt",
            "fast path: skip the copy", "see issue 42 for why"]


def source(path, size, rng):
    """Glass-like source text for the tokenizer: functions with lets, loops, ifs, calls,
    strings with escapes and non-ASCII, comments and multi-character operators."""
    vocab = words(rng, 3000)
    idents = vocab + [a + "_" + b for a, b in zip(vocab[:1500], vocab[1500:])] + ["_tmp", "x1", "y2"]
    types = ["Int", "Float", "String", "List[Int]", "Map[String, Int]", "Bool"]
    ops = ["+", "-", "*", "/", "%", "==", "!=", "<", "<=", ">", ">=", "&&", "||"]

    def ident():
        return rng.choice(idents)

    def atom():
        r = rng.random()
        if r < 0.40:
            return ident()
        if r < 0.60:
            return str(rng.randint(0, 99999))
        if r < 0.68:
            return f"{rng.randint(0, 999)}.{rng.randint(0, 99)}"
        if r < 0.78:
            return '"' + rng.choice(STRINGS) + '"'
        if r < 0.88:
            return f"{ident()}({', '.join(expr(1) for _ in range(rng.randint(0, 3)))})"
        if r < 0.94:
            return f"{ident()}.{ident()}"
        return f"{ident()}[{atom()}]"

    def expr(depth=0):
        e = atom()
        for _ in range(rng.randint(0, 3 - depth) if depth < 3 else 0):
            e = f"{e} {rng.choice(ops)} {atom()}"
        if depth == 0 and rng.random() < 0.1:
            e = f"({e})"
        return e

    def block(f, indent, depth):
        for _ in range(rng.randint(1, 6)):
            pad = "    " * indent
            r = rng.random()
            if r < 0.25:
                f.write(f"{pad}let {ident()} = {expr()}\n")
            elif r < 0.35:
                f.write(f"{pad}var {ident()}: {rng.choice(types)} = {expr()}\n")
            elif r < 0.45:
                f.write(f"{pad}{ident()} {rng.choice(['+=', '-=', '='])} {expr()}\n")
            elif r < 0.55:
                f.write(f"{pad}// {rng.choice(COMMENTS)}\n")
            elif r < 0.65:
                f.write(f"{pad}print(\"{rng.choice(STRINGS)}\", {expr()})\n")
            elif r < 0.75 and depth < 3:
                f.write(f"{pad}if {expr()} {{\n")
                block(f, indent + 1, depth + 1)
                if rng.random() < 0.4:
                    f.write(f"{pad}}} else {{\n")
                    block(f, indent + 1, depth + 1)
                f.write(f"{pad}}}\n")
            elif r < 0.83 and depth < 3:
                f.write(f"{pad}for {ident()} in 0..{rng.randint(1, 1000)} {{\n")
                block(f, indent + 1, depth + 1)
                f.write(f"{pad}}}\n")
            elif r < 0.88 and depth < 3:
                f.write(f"{pad}while {expr()} {{\n")
                block(f, indent + 1, depth + 1)
                f.write(f"{pad}}}\n")
            elif r < 0.93:
                f.write(f"{pad}match {ident()} {{\n{pad}    {rng.randint(0, 9)} => {expr()},\n"
                        f"{pad}    _ => {expr()},\n{pad}}}\n")
            else:
                f.write(f"{pad}return {expr()}\n")

    with open(path, "w") as f:
        while f.tell() < size:
            params = ", ".join(f"{ident()}: {rng.choice(types)}" for _ in range(rng.randint(0, 3)))
            f.write(f"fn {ident()}({params}) -> {rng.choice(types)} {{\n")
            block(f, 1, 0)
            f.write("}\n\n")


FILES = {
    "sales.csv": lambda p, s: sales(p, int(2_000_000 * s), random.Random(42)),
    "words.txt": lambda p, s: text(p, int(500_000 * s), random.Random(7)),
    "fasta.txt": lambda p, s: fasta(p, int(2_500_000 * s)),
    "orders.json": lambda p, s: orders(p, int(220_000 * s), random.Random(11)),
    "app.log": lambda p, s: log(p, int(1_000_000 * s), random.Random(23)),
    "source.txt": lambda p, s: source(p, int(30_000_000 * s), random.Random(5)),
}


def main():
    out = sys.argv[1]
    scale = 1.0
    if "--scale" in sys.argv:
        scale = float(sys.argv[sys.argv.index("--scale") + 1])
    only = list(FILES)
    if "--only" in sys.argv:
        only = sys.argv[sys.argv.index("--only") + 1].split(",")
    os.makedirs(out, exist_ok=True)
    for name in only:
        FILES[name](os.path.join(out, name), scale)


if __name__ == "__main__":
    main()
