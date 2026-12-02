```python path=shapes.py
from dataclasses import dataclass


@dataclass(frozen=True)
class Circle:
    radius: float


@dataclass(frozen=True)
class Rect:
    width: float
    height: float


@dataclass(frozen=True)
class Triangle:
    a: float
    b: float
    c: float


Shape = Circle | Rect | Triangle


def kind(shape: Shape) -> str:
    """The shape's kind as written in the input: "circle", "rect" or "triangle"."""
    match shape:
        case Circle():
            return "circle"
        case Rect():
            return "rect"
        case Triangle():
            return "triangle"
    raise TypeError(f"not a shape: {shape!r}")


def parse_shape(line: str) -> Shape:
    """Parses one line such as "circle 2.0", "rect 3.0 4.5" or "triangle 3.0 4.0 5.0"; raises ValueError."""
    words = line.split()
    if not words:
        raise ValueError("empty line")
    nums = _parse_numbers(words[1:])
    match words[0]:
        case "circle":
            if len(nums) != 1:
                raise ValueError(f"circle takes 1 number, got {len(nums)}")
            if nums[0] <= 0.0:
                raise ValueError("circle radius must be positive")
            return Circle(radius=nums[0])
        case "rect":
            if len(nums) != 2:
                raise ValueError(f"rect takes 2 numbers, got {len(nums)}")
            if nums[0] <= 0.0 or nums[1] <= 0.0:
                raise ValueError("rect sides must be positive")
            return Rect(width=nums[0], height=nums[1])
        case "triangle":
            if len(nums) != 3:
                raise ValueError(f"triangle takes 3 numbers, got {len(nums)}")
            if any(x <= 0.0 for x in nums):
                raise ValueError("triangle sides must be positive")
            a, b, c = nums
            if not (a < b + c and b < a + c and c < a + b):
                raise ValueError("not a triangle")
            return Triangle(a=a, b=b, c=c)
        case other:
            raise ValueError(f"unknown shape `{other}`")


def _parse_numbers(words: list[str]) -> list[float]:
    out = []
    for w in words:
        try:
            out.append(float(w))
        except ValueError:
            raise ValueError(f"not a number: `{w}`") from None
    return out
```


```python path=geometry.py
import math

from shapes import Circle, Rect, Shape, Triangle


def area(shape: Shape) -> float:
    """The area of a shape."""
    match shape:
        case Circle(radius=r):
            return math.pi * r * r
        case Rect(width=w, height=h):
            return w * h
        case Triangle(a=a, b=b, c=c):
            s = (a + b + c) / 2
            return math.sqrt(s * (s - a) * (s - b) * (s - c))
    raise TypeError(f"not a shape: {shape!r}")


def perimeter(shape: Shape) -> float:
    """The distance around a shape."""
    match shape:
        case Circle(radius=r):
            return 2.0 * math.pi * r
        case Rect(width=w, height=h):
            return 2.0 * (w + h)
        case Triangle(a=a, b=b, c=c):
            return a + b + c
    raise TypeError(f"not a shape: {shape!r}")


def scale(shape: Shape, factor: float) -> Shape:
    """The same shape with every length multiplied by `factor`."""
    match shape:
        case Circle(radius=r):
            return Circle(radius=r * factor)
        case Rect(width=w, height=h):
            return Rect(width=w * factor, height=h * factor)
        case Triangle(a=a, b=b, c=c):
            return Triangle(a=a * factor, b=b * factor, c=c * factor)
    raise TypeError(f"not a shape: {shape!r}")
```


```python path=render.py
from geometry import area, perimeter
from shapes import Circle, Rect, Shape, Triangle


def label(shape: Shape) -> str:
    """A short label such as "circle r=2.00", "rect 3.00x4.50" or "triangle 3.00/4.00/5.00"."""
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
```
