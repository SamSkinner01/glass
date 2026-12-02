import random

from geometry import area, perimeter, scale
from render import label, report
from shapes import Circle, Rect, Triangle, kind, parse_shape


def close(got, want):
    return abs(got - want) <= 0.000001 * max(abs(want), 1.0)


def error_of(line):
    try:
        value = parse_shape(line)
    except ValueError as e:
        return str(e)
    raise AssertionError(f"parse_shape({line!r}) returned {value!r} instead of raising")


def test_existing_shapes_still_work():
    assert parse_shape("circle 2.0") == Circle(radius=2.0)
    assert parse_shape("rect 3.0 4.5") == Rect(width=3.0, height=4.5)
    assert error_of("hexagon 1.0") == "unknown shape `hexagon`"
    assert kind(Rect(width=1.0, height=2.0)) == "rect"
    assert label(Circle(radius=2.0)) == "circle r=2.00"
    assert close(area(Rect(width=3.0, height=4.5)), 13.5)


def test_parses_a_triangle():
    assert parse_shape("triangle 3.0 4.0 5.0") == Triangle(a=3.0, b=4.0, c=5.0)
    assert parse_shape("  triangle   5.0 3.0   4.0 ") == Triangle(a=5.0, b=3.0, c=4.0)


def test_triangle_errors_in_order():
    assert error_of("triangle 1.0 2.0") == "triangle takes 3 numbers, got 2"
    assert error_of("triangle 1.0 2.0 3.0 4.0") == "triangle takes 3 numbers, got 4"
    assert error_of("triangle") == "triangle takes 3 numbers, got 0"
    assert error_of("triangle 1.0 x 1.0") == "not a number: `x`"
    assert error_of("triangle 1.0 -2.0 2.0") == "triangle sides must be positive"
    assert error_of("triangle 0.0 1.0 1.0") == "triangle sides must be positive"
    assert error_of("triangle 1.0 2.0 3.0") == "not a triangle"
    assert error_of("triangle 10.0 2.0 3.0") == "not a triangle"


def test_kind_and_label():
    t = Triangle(a=3.0, b=4.0, c=5.0)
    assert kind(t) == "triangle"
    assert label(t) == "triangle 3.00/4.00/5.00"
    assert label(Triangle(a=1.5, b=2.25, c=3.0)) == "triangle 1.50/2.25/3.00"


def test_area_and_perimeter():
    right = Triangle(a=3.0, b=4.0, c=5.0)
    assert close(area(right), 6.0)
    assert close(perimeter(right), 12.0)
    equilateral = Triangle(a=2.0, b=2.0, c=2.0)
    assert close(area(equilateral), 1.7320508075688772)
    assert close(perimeter(equilateral), 6.0)


def test_scaling_a_triangle():
    assert scale(Triangle(a=3.0, b=4.0, c=5.0), factor=2.0) == Triangle(a=6.0, b=8.0, c=10.0)


def test_the_report_includes_triangles():
    shapes = [Triangle(a=3.0, b=4.0, c=5.0), Rect(width=1.0, height=2.0)]
    expected = [
        "triangle 3.00/4.00/5.00 area=6.00 perimeter=12.00",
        "rect 1.00x2.00       area=2.00 perimeter=6.00",
        "total area=8.00",
    ]
    assert report(shapes) == "\n".join(expected)


def test_scaling_multiplies_the_area_by_the_square_of_the_factor():
    rng = random.Random(3)
    done = 0
    while done < 100:
        a, b, c = (rng.uniform(1.0, 10.0) for _ in range(3))
        k = rng.uniform(0.5, 3.0)
        if not (a + b > c + 0.5 and a + c > b + 0.5 and b + c > a + 0.5):
            continue
        done += 1
        t = Triangle(a=a, b=b, c=c)
        assert close(area(scale(t, factor=k)), area(t) * k * k)
        assert close(perimeter(scale(t, factor=k)), (a + b + c) * k)
