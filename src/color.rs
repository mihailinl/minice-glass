//! Small colour helpers: CSS-style hex parsing, alpha, compositing.
use iced::Color;

/// `#rrggbb` or `#rrggbbaa` (the `#` is optional). None for anything else.
pub fn hex(s: &str) -> Option<Color> {
    let s = s.trim().trim_start_matches('#');
    let byte = |i: usize| u8::from_str_radix(s.get(i..i + 2)?, 16).ok();
    match s.len() {
        6 => Some(Color::from_rgb8(byte(0)?, byte(2)?, byte(4)?)),
        8 => Some(Color::from_rgba8(byte(0)?, byte(2)?, byte(4)?, byte(6)? as f32 / 255.0)),
        _ => None,
    }
}

/// A compile-time colour from 8-bit channels.
pub const fn rgba(r: u8, g: u8, b: u8, a: f32) -> Color {
    Color { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a }
}

pub const fn rgb(r: u8, g: u8, b: u8) -> Color {
    rgba(r, g, b, 1.0)
}

/// The same colour at opacity `a` (replaces the alpha).
pub fn alpha(c: Color, a: f32) -> Color {
    Color { a, ..c }
}

/// `top` painted over `bottom` (source-over); the result is as opaque as both together.
pub fn over(top: Color, bottom: Color) -> Color {
    let a = top.a + bottom.a * (1.0 - top.a);
    if a <= 0.0 {
        return Color::TRANSPARENT;
    }
    let mix = |t: f32, b: f32| (t * top.a + b * bottom.a * (1.0 - top.a)) / a;
    Color { r: mix(top.r, bottom.r), g: mix(top.g, bottom.g), b: mix(top.b, bottom.b), a }
}

/// Relative luminance (sRGB, WCAG), 0 black .. 1 white.
pub fn luminance(c: Color) -> f32 {
    let lin = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
}

/// The colour as `#rrggbb` (alpha dropped), for logs and tests.
pub fn to_hex(c: Color) -> String {
    let [r, g, b, _] = c.into_rgba8();
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// Multiply the colour channels (a pressed circle is "brightness 85 %").
pub fn brightness(c: Color, k: f32) -> Color {
    Color { r: (c.r * k).min(1.0), g: (c.g * k).min(1.0), b: (c.b * k).min(1.0), a: c.a }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex() {
        assert_eq!(to_hex(hex("#b3a1f5").unwrap()), "#b3a1f5");
        assert_eq!(to_hex(hex("0b0b16").unwrap()), "#0b0b16");
        assert!((hex("#ffffff80").unwrap().a - 128.0 / 255.0).abs() < 1e-6);
        assert!(hex("#fff").is_none() && hex("zzzzzz").is_none());
    }

    #[test]
    fn white_five_percent_over_clay() {
        // menu = clay + white 5 % (README §1): opaque, a touch lighter
        let clay = hex("#211f31").unwrap();
        let m = over(alpha(Color::WHITE, 0.05), clay);
        assert_eq!(m.a, 1.0);
        assert_eq!(to_hex(m), "#2c2a3b");
        assert!(luminance(m) > luminance(clay));
    }
}
