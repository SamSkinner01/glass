```glass path=src/shapes.gls
/// A shape read from the input.
pub enum Shape {
    Circle(radius: Float),
    Rect(width: Float, height: Float),
    Triangle(a: Float, b: Float, c: Float),
}

/// The shape's kind as written in the input: "circle", "rect" or "triangle".
pub fn kind(shape: Shape) -> String {
    match shape {
        Shape.Circle(..) => "circle",
        Shape.Rect(..) => "rect",
        Shape.Triangle(..) => "triangle",
    }
}

/// Parses one line such as "circle 2.0", "rect 3.0 4.5" or "triangle 3.0 4.0 5.0".
pub fn parse_shape(line: String) -> Result[Shape, String] {
    let words = line.split_whitespace()
    if words.is_empty() {
        return Err("empty line")
    }
    let nums = parse_numbers(words.skip(1))?
    match words[0] {
        "circle" => {
            if nums.len() != 1 {
                return Err("circle takes 1 number, got ${nums.len()}")
            }
            if nums[0] <= 0.0 {
                return Err("circle radius must be positive")
            }
            Ok(Shape.Circle(radius: nums[0]))
        },
        "rect" => {
            if nums.len() != 2 {
                return Err("rect takes 2 numbers, got ${nums.len()}")
            }
            if nums[0] <= 0.0 || nums[1] <= 0.0 {
                return Err("rect sides must be positive")
            }
            Ok(Shape.Rect(width: nums[0], height: nums[1]))
        },
        "triangle" => {
            if nums.len() != 3 {
                return Err("triangle takes 3 numbers, got ${nums.len()}")
            }
            if nums[0] <= 0.0 || nums[1] <= 0.0 || nums[2] <= 0.0 {
                return Err("triangle sides must be positive")
            }
            let a = nums[0]
            let b = nums[1]
            let c = nums[2]
            if a >= b + c || b >= a + c || c >= a + b {
                return Err("not a triangle")
            }
            Ok(Shape.Triangle(a: a, b: b, c: c))
        },
        other => Err("unknown shape `${other}`"),
    }
}

fn parse_numbers(words: List[String]) -> Result[List[Float], String] {
    var out: List[Float] = []
    for w in words {
        match w.parse_float() {
            Some(x) => out.push(x),
            None => return Err("not a number: `${w}`"),
        }
    }
    Ok(out)
}
```

```glass path=src/geometry.gls
use std.math
use shapes.{Shape}

/// The area of a shape.
pub fn area(shape: Shape) -> Float {
    match shape {
        Shape.Circle(radius) => math.PI * radius * radius,
        Shape.Rect(width, height) => width * height,
        Shape.Triangle(a, b, c) => {
            let s = (a + b + c) / 2.0
            (s * (s - a) * (s - b) * (s - c)).sqrt()
        },
    }
}

/// The distance around a shape.
pub fn perimeter(shape: Shape) -> Float {
    match shape {
        Shape.Circle(radius) => 2.0 * math.PI * radius,
        Shape.Rect(width, height) => 2.0 * (width + height),
        Shape.Triangle(a, b, c) => a + b + c,
    }
}

/// The same shape with every length multiplied by `factor`.
pub fn scale(shape: Shape, factor: Float) -> Shape {
    match shape {
        Shape.Circle(radius) => Shape.Circle(radius: radius * factor),
        Shape.Rect(width, height) => Shape.Rect(width: width * factor, height: height * factor),
        Shape.Triangle(a, b, c) => Shape.Triangle(a: a * factor, b: b * factor, c: c * factor),
    }
}
```

```glass path=src/render.gls
use geometry.{area, perimeter}
use shapes.{Shape}

/// A short label such as "circle r=2.00", "rect 3.00x4.50" or "triangle 3.00/4.00/5.00".
pub fn label(shape: Shape) -> String {
    match shape {
        Shape.Circle(radius) => "circle r=${radius.to_fixed(2)}",
        Shape.Rect(width, height) => "rect ${width.to_fixed(2)}x${height.to_fixed(2)}",
        Shape.Triangle(a, b, c) => "triangle ${a.to_fixed(2)}/${b.to_fixed(2)}/${c.to_fixed(2)}",
    }
}

/// One line per shape, then a line with the total area.
pub fn report(shapes: List[Shape]) -> String {
    var lines: List[String] = []
    for s in shapes {
        let a = area(s).to_fixed(2)
        let p = perimeter(s).to_fixed(2)
        lines.push("${label(s).pad_right(20)} area=${a} perimeter=${p}")
    }
    let total = shapes.map(fn(s) => area(s)).sum()
    lines.push("total area=${total.to_fixed(2)}")
    lines.join("\n")
}
```
