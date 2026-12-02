# Add triangles to the shape reporter

The package below reads shapes from standard input, one per line, and prints a report. It is split across four modules: `shapes.py` (the shape classes and the parser), `geometry.py` (area, perimeter, scaling), `render.py` (labels and the report) and `main.py` (the entry point).

Add a third kind of shape, a triangle given by the lengths of its three sides.

## What to change

1. Add a frozen dataclass `Triangle` with float fields `a`, `b`, `c` to `shapes.py`, and add it to the `Shape` union.
2. `kind` returns `"triangle"` for it.
3. `parse_shape` accepts lines like `triangle 3.0 4.0 5.0` and returns `Triangle(a=3.0, b=4.0, c=5.0)`, keeping the sides in the order given. It raises `ValueError` with exactly these messages, checked in this order:
   - `"triangle takes 3 numbers, got N"` when there aren't exactly 3 numbers (N is how many there were). A word that isn't a number is still reported by the existing `not a number` error first.
   - `"triangle sides must be positive"` when any side is `<= 0.0`.
   - `"not a triangle"` when the sides break the strict triangle inequality: each side must be less than the sum of the other two (so `1.0 2.0 3.0` is not a triangle).
4. In `geometry.py`: `area` uses Heron's formula (with `s = (a + b + c) / 2`, the area is the square root of `s(s-a)(s-b)(s-c)`), `perimeter` is `a + b + c`, and `scale` multiplies all three sides by `factor`.
5. In `render.py`: `label` returns `"triangle A/B/C"` with each side formatted with two decimals (`f"{a:.2f}"`), for example `"triangle 3.00/4.00/5.00"`. `report` needs no other change.

Keep every existing behavior and signature as it is. The hidden tests call `kind`, `parse_shape`, `area`, `perimeter`, `scale`, `label` and `report`, and import `Circle`, `Rect` and `Triangle` from `shapes`.

Reply with every file you change, in full.
