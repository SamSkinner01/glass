from geometry import area, perimeter
from shapes import Circle, Rect, Shape, Triangle


def label(shape: Shape) -> str:
    """A short label such as "circle r=2.00" or "rect 3.00x4.50" or "triangle 3.00/4.00/5.00"."""
    match shape:
        case Circle(radius=r):
            return f"circle r={r:.2f}"
        case Rect(width=w, height=h):
            return f"rect {w:.2f}x{h:.2f}"
        case Triangle(a=a, b=b, c=c):
            return f"triangle {a:.2f}/{b:.2f}/{c:.2f}"
    raise TypeError(f"not a shape: {shape!r}")


def report(shapes: list[Shape]) -> str:
    """One line per shape, then a line with the total area."""
    lines = []
    for s in shapes:
        lines.append(f"{label(s).ljust(20)} area={area(s):.2f} perimeter={perimeter(s):.2f}")
    total = sum(area(s) for s in shapes)
    lines.append(f"total area={total:.2f}")
    return "\n".join(lines)
