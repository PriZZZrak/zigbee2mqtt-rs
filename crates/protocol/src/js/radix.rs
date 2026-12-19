//! Numbers in a radix other than 10: `Number.prototype.toString(radix)` and
//! `Number.parseInt(string, radix)`.

const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";

/// The next larger double of a non-negative finite `v` (V8's `Double::NextDouble`).
fn next_double(v: f64) -> f64 {
    f64::from_bits(v.to_bits() + 1)
}

/// `v.toString(radix)` for a radix of 2..=36 other than 10: V8's `DoubleToRadixCString`, the
/// shortest fraction that reads back as `v` (`(0.5).toString(16)` is "0.8", `(-25).toString(16)`
/// "-19").
///
/// # Panics
///
/// On a radix outside 2..=36 (a `RangeError` in JavaScript).
pub fn to_string_radix(v: f64, radix: u32) -> String {
    assert!((2..=36).contains(&radix), "radix must be between 2 and 36");
    if v.is_nan() {
        return "NaN".into();
    }
    if v.is_infinite() {
        return if v > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    let r = f64::from(radix);
    let negative = v < 0.0;
    let value = v.abs();
    let mut integer = value.floor();
    let mut fraction = value - integer;
    let mut delta = (0.5 * (next_double(value) - value)).max(next_double(0.0));
    let mut fraction_digits: Vec<u8> = vec![];
    if fraction >= delta {
        loop {
            fraction *= r;
            delta *= r;
            let digit = digit_of(fraction);
            fraction_digits.push(DIGITS[digit]);
            fraction -= digit as f64;
            if (fraction > 0.5 || (fraction == 0.5 && digit & 1 == 1)) && fraction + delta > 1.0 {
                round_up(&mut fraction_digits, &mut integer, radix);
                break;
            }
            if fraction < delta {
                break;
            }
        }
    }
    let mut integer_digits = integer_digits(integer, r);
    if negative {
        integer_digits.push(b'-');
    }
    integer_digits.reverse();
    let mut out = integer_digits;
    if !fraction_digits.is_empty() {
        out.push(b'.');
        out.extend(fraction_digits);
    }
    String::from_utf8(out).expect("radix digits are ASCII")
}

/// The digit `static_cast<int>(fraction)` of a value below the radix.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a digit below the radix (36)"
)]
fn digit_of(v: f64) -> usize {
    v as usize
}

/// Adds one in the last fraction digit, carrying into the integer part; digits that become 0
/// are dropped.
fn round_up(digits: &mut Vec<u8>, integer: &mut f64, radix: u32) {
    while let Some(c) = digits.pop() {
        let digit = char::from(c)
            .to_digit(radix)
            .expect("a digit written above");
        if digit + 1 < radix {
            digits.push(DIGITS[digit as usize + 1]);
            return;
        }
    }
    *integer += 1.0;
}

/// The digits of a non-negative integer, least significant first; below the precision of a
/// double (from 2^53 on) they are 0.
fn integer_digits(mut integer: f64, r: f64) -> Vec<u8> {
    let mut digits = vec![];
    while integer / r >= 2f64.powi(53) {
        integer /= r;
        digits.push(b'0');
    }
    loop {
        let remainder = integer % r;
        digits.push(DIGITS[digit_of(remainder)]);
        integer = (integer - remainder) / r;
        if integer <= 0.0 {
            return digits;
        }
    }
}

/// `Number.parseInt(s, radix)` of a string: the integer at its start (after whitespace, with an
/// optional sign, and `0x` for radix 16), NaN when there is none (`parseInt("0-", 16)` is 0,
/// `parseInt(".8", 16)` NaN).
pub fn parse_int_radix(s: &str, radix: u32) -> f64 {
    let s = s.trim_start();
    let (negative, s) = match s.as_bytes().first() {
        Some(b'-') => (true, &s[1..]),
        Some(b'+') => (false, &s[1..]),
        _ => (false, s),
    };
    let s = match s.get(..2) {
        Some("0x" | "0X") if radix == 16 => &s[2..],
        _ => s,
    };
    let digits: Vec<u32> = s.chars().map_while(|c| c.to_digit(radix)).collect();
    if digits.is_empty() {
        return f64::NAN;
    }
    let value = (digits.iter()).fold(0.0, |acc, d| acc * f64::from(radix) + f64::from(*d));
    if negative { -value } else { value }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Values from Node 22.
    #[test]
    fn to_string_radix_like_node() {
        for (v, radix, text) in [
            (0.0, 16, "0"),
            (255.0, 16, "ff"),
            (-25.0, 16, "-19"),
            (2.5, 16, "2.8"),
            (0.1, 16, "0.1999999999999a"),
            (-0.5, 2, "-0.1"),
            (1e21, 16, "3635c9adc5dea00000"),
            (4_294_967_295.0, 16, "ffffffff"),
            (255.999_999_999_999_97, 16, "ff.fffffffffff8"),
            (1.0 / 3.0, 16, "0.55555555555554"),
            (123.456, 16, "7b.74bc6a7ef9dc"),
            (1e-7, 16, "0.000001ad7f29abcaf48"),
            (
                0.3,
                2,
                "0.010011001100110011001100110011001100110011001100110011",
            ),
            (f64::NAN, 16, "NaN"),
            (f64::NEG_INFINITY, 16, "-Infinity"),
        ] {
            assert_eq!(to_string_radix(v, radix), text, "{v}");
        }
    }

    #[test]
    fn parse_int_radix_like_node() {
        assert_eq!(parse_int_radix("19", 16), 25.0);
        assert_eq!(parse_int_radix("0-", 16), 0.0);
        assert_eq!(parse_int_radix("-1", 16), -1.0);
        assert_eq!(parse_int_radix("aN", 16), 10.0);
        assert_eq!(parse_int_radix(" 0xff", 16), 255.0);
        assert!(parse_int_radix(".8", 16).is_nan());
        assert!(parse_int_radix("", 16).is_nan());
    }
}
