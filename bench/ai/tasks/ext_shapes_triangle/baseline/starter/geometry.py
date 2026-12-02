import math

from shapes import Circle, Rect, Shape


def area(shape: Shape) -> float:
    """The area of a shape."""
    match shape:
        case Circle(radius=r):
            return math.pi * r * r
        case Rect(width=w, height=h):
            return w * h
    raise TypeError(f"not a shape: {shape!r}")


def perimeter(shape: Shape) -> float:
    """The distance around a shape."""
    match shape:
        case Circle(radius=r):
            return 2.0 * math.pi * r
        case Rect(width=w, height=h):
            return 2.0 * (w + h)
    raise TypeError(f"not a shape: {shape!r}")


def scale(shape: Shape, factor: float) -> Shape:
    """The same shape with every length multiplied by `factor`."""
    match shape:
        case Circle(radius=r):
            return Circle(radius=r * factor)
        case Rect(width=w, height=h):
            return Rect(width=w * factor, height=h * factor)
    raise TypeError(f"not a shape: {shape!r}")
