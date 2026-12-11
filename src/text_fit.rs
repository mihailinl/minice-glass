//! Fitting text into a width without shaping it every frame: a per-(font, size) cache of glyph advances,
//! measured once per character through the renderer's paragraph, then middle/end ellipsis and two-line
//! wrapping (Finder's icon labels) by summing advances. Kerning is ignored, so callers keep a few px spare.
use iced::advanced::text;
use iced::{alignment, Font, Pixels, Size};
use std::collections::HashMap;

pub const ELLIPSIS: char = '\u{2026}';

#[derive(Default)]
pub struct Fitter {
    advances: HashMap<(char, u32, Font), f32>,
}

impl std::fmt::Debug for Fitter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Fitter({} glyphs)", self.advances.len())
    }
}

fn measure<P: text::Paragraph<Font = Font>>(s: &str, size: f32, font: Font) -> f32 {
    let p = P::with_text(text::Text {
        content: s,
        bounds: Size::new(f32::INFINITY, f32::INFINITY),
        size: Pixels(size),
        line_height: text::LineHeight::default(),
        font,
        align_x: text::Alignment::Left,
        align_y: alignment::Vertical::Top,
        shaping: text::Shaping::Advanced,
        wrapping: text::Wrapping::None,
    });
    p.min_width()
}

impl Fitter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Width of one char (cached). Spaces are measured between two letters (trailing space has no width).
    pub fn advance<P: text::Paragraph<Font = Font>>(&mut self, c: char, size: f32, font: Font) -> f32 {
        let key = (c, (size * 100.0) as u32, font);
        if let Some(w) = self.advances.get(&key) {
            return *w;
        }
        let w = if c.is_whitespace() {
            (measure::<P>("x x", size, font) - measure::<P>("xx", size, font)).max(size * 0.25)
        } else {
            let mut b = [0u8; 4];
            measure::<P>(c.encode_utf8(&mut b), size, font)
        };
        if self.advances.len() > 8192 {
            self.advances.clear();
        }
        self.advances.insert(key, w);
        w
    }

    pub fn width<P: text::Paragraph<Font = Font>>(&mut self, s: &str, size: f32, font: Font) -> f32 {
        s.chars().map(|c| self.advance::<P>(c, size, font)).sum()
    }

    /// `s` if it fits, else "start…end" keeping the end (extensions stay visible), Finder style.
    pub fn middle<P: text::Paragraph<Font = Font>>(&mut self, s: &str, max: f32, size: f32, font: Font) -> String {
        if self.width::<P>(s, size, font) <= max {
            return s.to_string();
        }
        let chars: Vec<char> = s.chars().collect();
        let ell = self.advance::<P>(ELLIPSIS, size, font);
        let budget = max - ell;
        if budget <= 0.0 {
            return ELLIPSIS.to_string();
        }
        let adv: Vec<f32> = chars.iter().map(|&c| self.advance::<P>(c, size, font)).collect();
        // take from both ends alternately, the front gets the bigger share
        let (mut i, mut j) = (0usize, chars.len());
        let (mut wl, mut wr) = (0.0f32, 0.0f32);
        loop {
            let take_left = wl <= wr * 1.4;
            if take_left && i < j && wl + wr + adv[i] <= budget {
                wl += adv[i];
                i += 1;
            } else if j > i && wl + wr + adv[j - 1] <= budget {
                j -= 1;
                wr += adv[j];
            } else if i < j && wl + wr + adv[i] <= budget {
                wl += adv[i];
                i += 1;
            } else {
                break;
            }
        }
        let mut out: String = chars[..i].iter().collect();
        out.push(ELLIPSIS);
        out.extend(&chars[j..]);
        out
    }

    /// `s` cut at the end with an ellipsis if it does not fit.
    pub fn end<P: text::Paragraph<Font = Font>>(&mut self, s: &str, max: f32, size: f32, font: Font) -> String {
        if self.width::<P>(s, size, font) <= max {
            return s.to_string();
        }
        let budget = max - self.advance::<P>(ELLIPSIS, size, font);
        let mut w = 0.0;
        let mut out = String::new();
        for c in s.chars() {
            let a = self.advance::<P>(c, size, font);
            if w + a > budget {
                break;
            }
            w += a;
            out.push(c);
        }
        out.push(ELLIPSIS);
        out
    }

    /// Up to two lines: words fill the first line (a word longer than the line breaks anywhere), the rest goes
    /// on the second line, middle-ellipsized. Returns the lines with their widths.
    pub fn two_lines<P: text::Paragraph<Font = Font>>(&mut self, s: &str, max: f32, size: f32, font: Font) -> Vec<(String, f32)> {
        let total = self.width::<P>(s, size, font);
        if total <= max {
            return vec![(s.to_string(), total)];
        }
        let chars: Vec<char> = s.chars().collect();
        let mut w = 0.0;
        let mut cut = 0;
        let mut last_break = None;
        for (k, &c) in chars.iter().enumerate() {
            let a = self.advance::<P>(c, size, font);
            if w + a > max {
                break;
            }
            w += a;
            cut = k + 1;
            if c == ' ' || c == '-' || c == '_' || c == '.' {
                last_break = Some(k + 1);
            }
        }
        if let Some(b) = last_break {
            if b > cut / 3 {
                cut = b;
            }
        }
        let first: String = chars[..cut].iter().collect::<String>().trim_end().to_string();
        let rest: String = chars[cut..].iter().collect::<String>().trim_start().to_string();
        let second = self.middle::<P>(&rest, max, size, font);
        let (w1, w2) = (self.width::<P>(&first, size, font), self.width::<P>(&second, size, font));
        vec![(first, w1), (second, w2)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fake paragraph: every char is 7 px, a space 3 px (trailing spaces trimmed like real text).
    #[derive(Default, Clone)]
    struct Fake(f32);
    impl text::Paragraph for Fake {
        type Font = Font;
        fn with_text(t: text::Text<&str, Font>) -> Self {
            let s = t.content.trim_end();
            Fake(s.chars().map(|c| if c == ' ' { 3.0 } else { 7.0 }).sum())
        }
        fn with_spans<L>(_: text::Text<&[text::Span<'_, L, Font>], Font>) -> Self {
            Fake(0.0)
        }
        fn resize(&mut self, _: Size) {}
        fn compare(&self, _: text::Text<(), Font>) -> text::Difference {
            text::Difference::None
        }
        fn size(&self) -> Pixels {
            Pixels(13.0)
        }
        fn font(&self) -> Font {
            Font::DEFAULT
        }
        fn line_height(&self) -> text::LineHeight {
            text::LineHeight::default()
        }
        fn align_x(&self) -> text::Alignment {
            text::Alignment::Left
        }
        fn align_y(&self) -> alignment::Vertical {
            alignment::Vertical::Top
        }
        fn wrapping(&self) -> text::Wrapping {
            text::Wrapping::None
        }
        fn shaping(&self) -> text::Shaping {
            text::Shaping::Advanced
        }
        fn bounds(&self) -> Size {
            Size::INFINITE
        }
        fn min_bounds(&self) -> Size {
            Size::new(self.0, 16.0)
        }
        fn hit_test(&self, _: iced::Point) -> Option<text::Hit> {
            None
        }
        fn hit_span(&self, _: iced::Point) -> Option<usize> {
            None
        }
        fn span_bounds(&self, _: usize) -> Vec<iced::Rectangle> {
            vec![]
        }
        fn grapheme_position(&self, _: usize, _: usize) -> Option<iced::Point> {
            None
        }
    }

    #[test]
    fn middle_keeps_both_ends() {
        let mut f = Fitter::new();
        let s = "a_very_long_file_name_2024.tar.gz";
        assert_eq!(f.middle::<Fake>("short", 100.0, 13.0, Font::DEFAULT), "short");
        let m = f.middle::<Fake>(s, 100.0, 13.0, Font::DEFAULT);
        assert!(m.contains(ELLIPSIS) && m.starts_with("a_v") && m.ends_with(".gz"), "{m}");
        assert!(f.width::<Fake>(&m, 13.0, Font::DEFAULT) <= 100.0);
    }

    #[test]
    fn two_lines_break_at_words() {
        let mut f = Fitter::new();
        let l = f.two_lines::<Fake>("Holiday photos from the summer of 2024 in the mountains", 120.0, 13.0, Font::DEFAULT);
        assert_eq!(l.len(), 2);
        assert!(!l[0].0.ends_with(' '));
        assert!(l.iter().all(|(_, w)| *w <= 120.0), "{l:?}");
        assert!(l[1].0.contains(ELLIPSIS));
        assert_eq!(f.two_lines::<Fake>("tiny", 120.0, 13.0, Font::DEFAULT).len(), 1);
        let e = f.end::<Fake>("abcdefghijklmnop", 50.0, 13.0, Font::DEFAULT);
        assert!(e.ends_with(ELLIPSIS) && f.width::<Fake>(&e, 13.0, Font::DEFAULT) <= 50.0);
    }
}
