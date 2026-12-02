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
    """Parses one line such as "circle 2.0" or "rect 3.0 4.5"; raises ValueError."""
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
            a, b, c = nums
            if a <= 0.0 or b <= 0.0 or c <= 0.0:
                raise ValueError("triangle sides must be positive")
            if a + b <= c or a + c <= b or b + c <= a:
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
