//! `Int` and `Float` operators and methods (PROMPT.md §4.5, STDLIB.md "impl Int/Float").
//!
//! The VM can inline the hot paths (`checked_add` and a branch), but these functions define
//! the semantics and the panic messages, so the VM and native code agree.

/// `Int` operators and methods. Overflow panics (R0002), except in `wrapping_*`.
pub mod int {
    use crate::panic::{Panic, RtResult};

    pub const MIN: i64 = i64::MIN;
    pub const MAX: i64 = i64::MAX;

    fn overflow(expr: String) -> Panic {
        Panic::overflow(format!("integer overflow: {expr}"))
    }

    /// `a + b`.
    pub fn add(a: i64, b: i64) -> RtResult<i64> {
        a.checked_add(b).ok_or_else(|| overflow(format!("{a} + {b}")))
    }

    /// `a - b`.
    pub fn sub(a: i64, b: i64) -> RtResult<i64> {
        a.checked_sub(b).ok_or_else(|| overflow(format!("{a} - {b}")))
    }

    /// `a * b`.
    pub fn mul(a: i64, b: i64) -> RtResult<i64> {
        a.checked_mul(b).ok_or_else(|| overflow(format!("{a} * {b}")))
    }

    /// `-a`. Overflows only on `Int.MIN`.
    pub fn neg(a: i64) -> RtResult<i64> {
        a.checked_neg().ok_or_else(|| overflow(format!("-({a})")))
    }

    /// `a / b`: truncates toward zero. Panics on division by zero (R0005) and on
    /// `Int.MIN / -1` (R0002).
    pub fn div(a: i64, b: i64) -> RtResult<i64> {
        if b == 0 {
            return Err(Panic::div_zero(format!("division by zero: {a} / 0")));
        }
        a.checked_div(b).ok_or_else(|| overflow(format!("{a} / {b}")))
    }

    /// `a % b`: the sign of the dividend, as in Rust, Go, C and JS. Panics on zero (R0005).
    /// `Int.MIN % -1` is 0 (the result is representable, unlike `Int.MIN / -1`).
    pub fn rem(a: i64, b: i64) -> RtResult<i64> {
        if b == 0 {
            return Err(Panic::div_zero(format!("remainder by zero: {a} % 0")));
        }
        Ok(a.wrapping_rem(b))
    }

    fn shift_amount(n: i64, op: &str) -> RtResult<u32> {
        if (0..=63).contains(&n) {
            Ok(n as u32)
        } else {
            Err(Panic::shift(format!("shift amount {n} in `{op} {n}` is outside 0..=63")))
        }
    }

    /// `a << n`. Panics (R0010) unless `0 <= n <= 63`. Bits shifted out are lost; this
    /// doesn't count as overflow (Rust, Go, Java).
    pub fn shl(a: i64, n: i64) -> RtResult<i64> {
        Ok(a << shift_amount(n, "<<")?)
    }

    /// `a >> n`: arithmetic (keeps the sign). Panics (R0010) unless `0 <= n <= 63`.
    pub fn shr(a: i64, n: i64) -> RtResult<i64> {
        Ok(a >> shift_amount(n, ">>")?)
    }

    /// `a & b`.
    pub fn bit_and(a: i64, b: i64) -> i64 {
        a & b
    }

    /// `a | b`.
    pub fn bit_or(a: i64, b: i64) -> i64 {
        a | b
    }

    /// `a ^ b`.
    pub fn bit_xor(a: i64, b: i64) -> i64 {
        a ^ b
    }

    /// `!a` on an `Int`: flips every bit.
    pub fn bit_not(a: i64) -> i64 {
        !a
    }

    /// `a.abs()`. Panics (R0002) on `Int.MIN`.
    pub fn abs(a: i64) -> RtResult<i64> {
        a.checked_abs().ok_or_else(|| overflow(format!("({a}).abs()")))
    }

    /// `a.min(b)`.
    pub fn min(a: i64, b: i64) -> i64 {
        a.min(b)
    }

    /// `a.max(b)`.
    pub fn max(a: i64, b: i64) -> i64 {
        a.max(b)
    }

    /// `a.clamp(low:, high:)`. Panics (R0013) when `low > high`.
    pub fn clamp(a: i64, low: i64, high: i64) -> RtResult<i64> {
        if low > high {
            return Err(Panic::invalid_arg(format!("clamp(low: {low}, high: {high}): low is greater than high")));
        }
        Ok(a.clamp(low, high))
    }

    /// `a.pow(exp)`. Panics on a negative exponent (R0013) and on overflow (R0002).
    /// `0.pow(0)` is 1.
    pub fn pow(a: i64, exp: i64) -> RtResult<i64> {
        if exp < 0 {
            return Err(Panic::invalid_arg(format!("pow(exp: {exp}): exp must not be negative")));
        }
        let fail = || overflow(format!("{a}.pow({exp})"));
        match u32::try_from(exp) {
            Ok(e) => a.checked_pow(e).ok_or_else(fail),
            Err(_) => match a {
                0 | 1 => Ok(a),
                -1 => Ok(if exp % 2 == 0 { 1 } else { -1 }),
                _ => Err(fail()),
            },
        }
    }

    /// `a.to_float()`: the nearest `Float` (exact up to 2^53).
    pub fn to_float(a: i64) -> f64 {
        a as f64
    }

    /// `a.wrapping_add(b)`.
    pub fn wrapping_add(a: i64, b: i64) -> i64 {
        a.wrapping_add(b)
    }

    /// `a.wrapping_sub(b)`.
    pub fn wrapping_sub(a: i64, b: i64) -> i64 {
        a.wrapping_sub(b)
    }

    /// `a.wrapping_mul(b)`.
    pub fn wrapping_mul(a: i64, b: i64) -> i64 {
        a.wrapping_mul(b)
    }
}

/// `Float` methods. Arithmetic (`+ - * /`) is plain IEEE 754 and never panics:
/// `1.0 / 0.0` is `inf`.
pub mod float {
    use crate::panic::{Panic, RtResult};
    use std::cmp::Ordering;

    pub const INFINITY: f64 = f64::INFINITY;
    pub const NAN: f64 = f64::NAN;
    /// `std.math.PI`.
    pub const PI: f64 = std::f64::consts::PI;
    /// `std.math.E`.
    pub const E: f64 = std::f64::consts::E;

    /// The order `sorted`, `min` and `max` use: IEEE 754 total order (`-0.0 < 0.0`), except
    /// that every NaN, whatever its sign bit, sorts last and equals every other NaN.
    pub fn total_cmp(a: f64, b: f64) -> Ordering {
        match (a.is_nan(), b.is_nan()) {
            (true, true) => Ordering::Equal,
            (true, false) => Ordering::Greater,
            (false, true) => Ordering::Less,
            (false, false) => a.total_cmp(&b),
        }
    }

    /// `a % b`: the remainder with the sign of `a` (C's `fmod`). `x % 0.0` is NaN.
    pub fn rem(a: f64, b: f64) -> f64 {
        a % b
    }

    pub fn abs(a: f64) -> f64 {
        a.abs()
    }

    /// `a.sqrt()`: NaN for negatives.
    pub fn sqrt(a: f64) -> f64 {
        a.sqrt()
    }

    pub fn floor(a: f64) -> f64 {
        a.floor()
    }

    pub fn ceil(a: f64) -> f64 {
        a.ceil()
    }

    /// `a.round()`: half away from zero (`2.5` → `3.0`, `-2.5` → `-3.0`).
    pub fn round(a: f64) -> f64 {
        a.round()
    }

    /// `a.pow(exp)`: IEEE `pow`.
    pub fn pow(a: f64, exp: f64) -> f64 {
        a.powf(exp)
    }

    /// `a.min(b)` in [`total_cmp`] order: `-0.0` is less than `0.0`, and NaN loses
    /// (`1.0.min(NaN)` is `1.0`).
    pub fn min(a: f64, b: f64) -> f64 {
        if total_cmp(b, a) == Ordering::Less {
            b
        } else {
            a
        }
    }

    /// `a.max(b)` in [`total_cmp`] order: NaN wins (`1.0.max(NaN)` is NaN).
    pub fn max(a: f64, b: f64) -> f64 {
        if total_cmp(b, a) == Ordering::Greater {
            b
        } else {
            a
        }
    }

    /// `a.clamp(low:, high:)`. NaN stays NaN. Panics (R0013) when a bound is NaN or
    /// `low > high`.
    pub fn clamp(a: f64, low: f64, high: f64) -> RtResult<f64> {
        if low.is_nan() || high.is_nan() || total_cmp(low, high) == Ordering::Greater {
            return Err(Panic::invalid_arg(format!(
                "clamp(low: {}, high: {}): low must not be greater than high, and neither may be NaN",
                crate::show::float(low),
                crate::show::float(high)
            )));
        }
        if a.is_nan() {
            return Ok(a);
        }
        Ok(max(low, min(a, high)))
    }

    pub fn sin(a: f64) -> f64 {
        a.sin()
    }
    pub fn cos(a: f64) -> f64 {
        a.cos()
    }
    pub fn tan(a: f64) -> f64 {
        a.tan()
    }
    pub fn exp(a: f64) -> f64 {
        a.exp()
    }
    /// Natural logarithm.
    pub fn ln(a: f64) -> f64 {
        a.ln()
    }
    pub fn log10(a: f64) -> f64 {
        a.log10()
    }
    /// `y.atan2(x)`: the angle of the point `(x, y)`.
    pub fn atan2(y: f64, x: f64) -> f64 {
        y.atan2(x)
    }

    /// `a.to_int()`: truncates toward zero. Panics on NaN (R0013) and when the truncated
    /// value is outside the `Int` range (R0002).
    pub fn to_int(a: f64) -> RtResult<i64> {
        if a.is_nan() {
            return Err(Panic::invalid_arg("to_int: NaN has no Int value"));
        }
        // 2^63 is exact in f64; the valid range is [-2^63, 2^63).
        const LIMIT: f64 = 9_223_372_036_854_775_808.0;
        if !(-LIMIT..LIMIT).contains(&a) {
            return Err(Panic::overflow(format!(
                "integer overflow: {}.to_int() is outside the Int range",
                crate::show::float(a)
            )));
        }
        Ok(a.trunc() as i64)
    }

    /// `a.to_fixed(digits)`; see [`crate::show::to_fixed`].
    pub fn to_fixed(a: f64, digits: i64) -> RtResult<String> {
        crate::show::to_fixed(a, digits)
    }

    pub fn is_nan(a: f64) -> bool {
        a.is_nan()
    }

    /// False for NaN and infinities.
    pub fn is_finite(a: f64) -> bool {
        a.is_finite()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn int_overflow_panics() {
        assert_eq!(int::add(i64::MAX, 1).unwrap_err().code, "R0002");
        assert_eq!(int::sub(i64::MIN, 1).unwrap_err().code, "R0002");
        assert_eq!(int::mul(i64::MAX, 2).unwrap_err().code, "R0002");
        assert_eq!(int::neg(i64::MIN).unwrap_err().code, "R0002");
        assert_eq!(int::abs(i64::MIN).unwrap_err().code, "R0002");
        assert_eq!(int::add(2, 3).unwrap(), 5);
        assert_eq!(int::neg(i64::MAX).unwrap(), -i64::MAX);
        let e = int::add(i64::MAX, 1).unwrap_err();
        assert_eq!(e.message, "integer overflow: 9223372036854775807 + 1");
    }

    #[test]
    fn division_truncates_and_checks_zero() {
        assert_eq!(int::div(7, 2).unwrap(), 3);
        assert_eq!(int::div(-7, 2).unwrap(), -3);
        assert_eq!(int::rem(-7, 2).unwrap(), -1);
        assert_eq!(int::rem(7, -2).unwrap(), 1);
        assert_eq!(int::div(1, 0).unwrap_err().code, "R0005");
        assert_eq!(int::rem(1, 0).unwrap_err().code, "R0005");
        assert_eq!(int::div(i64::MIN, -1).unwrap_err().code, "R0002");
        assert_eq!(int::rem(i64::MIN, -1).unwrap(), 0);
    }

    #[test]
    fn shifts() {
        assert_eq!(int::shl(1, 63).unwrap(), i64::MIN);
        assert_eq!(int::shl(3, 0).unwrap(), 3);
        assert_eq!(int::shr(-8, 1).unwrap(), -4);
        assert_eq!(int::shr(-1, 63).unwrap(), -1);
        for bad in [-1, 64, i64::MAX] {
            assert_eq!(int::shl(1, bad).unwrap_err().code, "R0010");
            assert_eq!(int::shr(1, bad).unwrap_err().code, "R0010");
        }
        assert_eq!(int::bit_not(0), -1);
        assert_eq!(int::bit_and(6, 3), 2);
        assert_eq!(int::bit_or(6, 3), 7);
        assert_eq!(int::bit_xor(6, 3), 5);
    }

    #[test]
    fn pow_and_friends() {
        assert_eq!(int::pow(2, 10).unwrap(), 1024);
        assert_eq!(int::pow(0, 0).unwrap(), 1);
        assert_eq!(int::pow(-2, 3).unwrap(), -8);
        assert_eq!(int::pow(2, 63).unwrap_err().code, "R0002");
        assert_eq!(int::pow(2, -1).unwrap_err().code, "R0013");
        assert_eq!(int::pow(1, i64::MAX).unwrap(), 1);
        assert_eq!(int::pow(-1, 5_000_000_001).unwrap(), -1);
        assert_eq!(int::pow(0, 5_000_000_000).unwrap(), 0);
        assert_eq!(int::pow(2, 5_000_000_000).unwrap_err().code, "R0002");
        assert_eq!(int::clamp(5, 0, 3).unwrap(), 3);
        assert_eq!(int::clamp(-5, 0, 3).unwrap(), 0);
        assert_eq!(int::clamp(1, 3, 0).unwrap_err().code, "R0013");
        assert_eq!(int::min(3, -1), -1);
        assert_eq!(int::max(3, -1), 3);
        assert_eq!(int::wrapping_add(i64::MAX, 1), i64::MIN);
        assert_eq!(int::wrapping_sub(i64::MIN, 1), i64::MAX);
        assert_eq!(int::wrapping_mul(i64::MAX, 2), -2);
        assert_eq!(int::to_float(1 << 53), 9007199254740992.0);
    }

    #[test]
    fn float_methods() {
        assert_eq!(float::round(2.5), 3.0);
        assert_eq!(float::round(-2.5), -3.0);
        assert_eq!(float::round(0.49999999999999994), 0.0);
        assert!(float::sqrt(-1.0).is_nan());
        assert_eq!(float::min(1.0, f64::NAN), 1.0);
        assert!(float::max(1.0, f64::NAN).is_nan());
        assert!(float::min(0.0, -0.0).is_sign_negative());
        assert!(float::max(-0.0, 0.0).is_sign_positive());
        assert_eq!(float::clamp(5.0, 0.0, 1.0).unwrap(), 1.0);
        assert!(float::clamp(f64::NAN, 0.0, 1.0).unwrap().is_nan());
        assert_eq!(float::clamp(0.5, 1.0, 0.0).unwrap_err().code, "R0013");
        assert_eq!(float::clamp(0.5, f64::NAN, 1.0).unwrap_err().code, "R0013");
        assert_eq!(float::rem(-7.5, 2.0), -1.5);
        assert!((float::atan2(1.0, 1.0) - std::f64::consts::FRAC_PI_4).abs() < 1e-15);
        assert!(float::is_finite(1.0) && !float::is_finite(f64::INFINITY) && !float::is_finite(f64::NAN));
    }

    #[test]
    fn total_order_puts_nan_last() {
        let mut v = [3.0, f64::NAN, -0.0, 0.0, -f64::NAN, f64::NEG_INFINITY, 1.0];
        v.sort_by(|a, b| float::total_cmp(*a, *b));
        assert_eq!(v[0], f64::NEG_INFINITY);
        assert!(v[1].is_sign_negative() && v[1] == 0.0);
        assert!(v[2].is_sign_positive() && v[2] == 0.0);
        assert_eq!(&v[3..5], &[1.0, 3.0]);
        assert!(v[5].is_nan() && v[6].is_nan());
    }

    #[test]
    fn to_int_truncates_and_checks() {
        assert_eq!(float::to_int(2.9).unwrap(), 2);
        assert_eq!(float::to_int(-2.9).unwrap(), -2);
        assert_eq!(float::to_int(-9_223_372_036_854_775_808.0).unwrap(), i64::MIN);
        assert_eq!(float::to_int(9_223_372_036_854_775_808.0).unwrap_err().code, "R0002");
        assert_eq!(float::to_int(f64::INFINITY).unwrap_err().code, "R0002");
        assert_eq!(float::to_int(f64::NAN).unwrap_err().code, "R0013");
        assert_eq!(float::to_int(9_223_372_036_854_774_784.0).unwrap(), 9_223_372_036_854_774_784);
    }
}
