//! The colour tokens both apps draw with (design handoff `apps/README.md` §1), and the pure mapping from what the
//! desktop says ([`Inputs`]) to them. Reading the desktop lives in [`crate::system`].
//!
//! Order of sources: the Minice palette when the Minice theme engine is in charge (its `theme.json`, and kdeglobals
//! names a `Minice*` colour scheme or there is no kdeglobals); else the KDE colour scheme plus the portal's accent;
//! else the dark fallback. `win` is translucent only while the compositor blurs and transparency is on.
use crate::color::{alpha, hex, luminance, over, rgb, rgba};
use iced::Color;

/// The five Minice palettes (+ Pearl, the light one): `bg`, `clay`, `accent`, `ink`.
pub const PALETTES: &[(&str, &str, &str, &str, &str)] = &[
    ("aurora", "#0b0b16", "#211f31", "#b3a1f5", "#f0eefc"),
    ("ember", "#0c0a0a", "#231d1c", "#f08a60", "#f4eeec"),
    ("obsidian", "#0a0a0c", "#1f1f23", "#a1a1a8", "#ececef"),
    ("titanium", "#12100d", "#28231e", "#d9c29b", "#f1ebe1"),
    ("steel", "#0b1012", "#1f282c", "#9fc3c8", "#eef3f4"),
    ("pearl", "#ecebe7", "#ffffff", "#a1a1a8", "#232327"),
];

/// Named accents a Minice user can pick over the palette's own.
pub const ACCENTS: &[(&str, &str)] = &[
    ("silver", "#a1a1a8"),
    ("lavender", "#c381ff"),
    ("sky", "#4ba3ff"),
    ("mint", "#5edfd6"),
    ("peach", "#ffa23d"),
    ("honey", "#ffd43b"),
];

/// Colours a tile or glyph can be tinted with (the mockups' `HUE`): main and the lighter ink.
pub const HUES: &[(&str, &str, &str)] = &[
    ("sky", "#4ba3ff", "#81bfff"),
    ("lavender", "#c381ff", "#d5a7ff"),
    ("mint", "#5edfd6", "#8ee9e2"),
    ("peach", "#ffa23d", "#ffbe77"),
    ("honey", "#ffd43b", "#ffe176"),
    ("strawberry", "#ff5c7a", "#ff8da2"),
    ("matcha", "#34d266", "#71e094"),
    ("cocoa", "#b8956c", "#cdb598"),
    ("silver", "#a1a1a8", "#bdbdc2"),
];

/// A hue's (main, ink) colours; silver for an unknown name.
pub fn hue(name: &str) -> (Color, Color) {
    let (_, m, i) = HUES.iter().find(|h| h.0 == name).unwrap_or(&HUES[HUES.len() - 1]);
    (hex(m).unwrap_or(Color::WHITE), hex(i).unwrap_or(Color::WHITE))
}

pub const BREEZE_ACCENT: Color = rgb(0x3d, 0xae, 0xe9);

/// Light or dark as the desktop asks (portal `color-scheme`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scheme {
    #[default]
    NoPreference,
    Dark,
    Light,
}

/// The KDE colour scheme as kdeglobals holds it (only what the tokens use).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KdeColors {
    pub scheme_name: Option<String>,
    pub window_bg: Option<Color>,
    pub window_fg: Option<Color>,
    pub window_fg_inactive: Option<Color>,
    pub window_fg_negative: Option<Color>,
    pub view_bg: Option<Color>,
    pub button_bg: Option<Color>,
    pub accent: Option<Color>,
}

/// The Minice theme engine's choice (`~/.config/minice-desktop/theme.json`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MiniceChoice {
    pub palette: String,
    pub accent: String,
}

/// Everything the token mapping depends on. Plain data so it can be tested.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Inputs {
    pub scheme: Scheme,
    /// portal `accent-color`
    pub accent: Option<Color>,
    pub kde: Option<KdeColors>,
    pub minice: Option<MiniceChoice>,
    /// the compositor blurs behind us and the user did not turn transparency off
    pub glass: bool,
}

/// Where the tokens came from, for logs and the README's screenshots.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Minice(String),
    Kde,
    Fallback,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tokens {
    pub source: Source,
    pub dark: bool,
    /// translucent body, the compositor blurs behind it
    pub glass: bool,
    pub bg: Color,
    pub clay: Color,
    /// window body
    pub win: Color,
    /// content panes
    pub view: Color,
    /// Monitor cards; `card_ring` is their 1 px ring (fallback) or top highlight (glass)
    pub card: Color,
    pub card_ring: Color,
    /// inputs, capsules
    pub field: Color,
    /// empty bars
    pub track: Color,
    pub ink: Color,
    pub muted: Color,
    pub accent: Color,
    pub accent_soft: Color,
    /// text on an accent fill
    pub on_accent: Color,
    /// menus, dialogs, toasts (opaque)
    pub menu: Color,
    pub danger: Color,
    pub danger_text: Color,
    /// the neutral overlay colour: white on dark, near-black ink on light ("white at N %" in the handoff)
    pub tint: Color,
}

impl Tokens {
    /// "white at `a`" in the handoff's words (on a light palette: dark ink at `a`).
    pub fn white(&self, a: f32) -> Color {
        alpha(self.tint, a * self.tint.a)
    }

    /// accent at opacity `a` (accentSoft is 0.22, Monitor's second series 0.40, a chart wash 0.14)
    pub fn accent_at(&self, a: f32) -> Color {
        alpha(self.accent, a * self.accent.a)
    }

    /// The window edge: the glass highlight (top, bottom) or the flat 1 px ring.
    pub fn edge(&self) -> Edge {
        if self.glass {
            Edge::Glass { top: self.white(0.3), bottom: self.white(0.14) }
        } else {
            Edge::Ring(self.white(0.08))
        }
    }

    /// Every colour at `a` times its opacity: an element fading in or out (menus, panels, toasts).
    pub fn faded(&self, a: f32) -> Tokens {
        let f = |c: Color| Color { a: c.a * a, ..c };
        Tokens {
            source: self.source.clone(),
            dark: self.dark,
            glass: self.glass,
            bg: f(self.bg),
            clay: f(self.clay),
            win: f(self.win),
            view: f(self.view),
            card: f(self.card),
            card_ring: f(self.card_ring),
            field: f(self.field),
            track: f(self.track),
            ink: f(self.ink),
            muted: f(self.muted),
            accent: f(self.accent),
            accent_soft: f(self.accent_soft),
            on_accent: f(self.on_accent),
            menu: f(self.menu),
            danger: f(self.danger),
            danger_text: f(self.danger_text),
            tint: f(self.tint),
        }
    }

    /// The dark fallback, as a desktop without any theme gets it.
    pub fn fallback() -> Tokens {
        resolve(&Inputs::default())
    }
}

/// How the window edge is drawn (handoff §2).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Edge {
    /// `inset 0 1px 0 top, inset 0 -1px 0 bottom`
    Glass { top: Color, bottom: Color },
    /// `inset 0 0 0 1px`
    Ring(Color),
}

fn named(table: &[(&str, &str)], name: &str) -> Option<Color> {
    table.iter().find(|(n, _)| *n == name).and_then(|(_, h)| hex(h))
}

/// The palette the Minice theme engine picked, if it is in charge of the colours: its choice exists and the KDE colour
/// scheme is one of its own (`Minice*`), or there is no KDE scheme to contradict it.
fn minice_palette(i: &Inputs) -> Option<(&'static str, Color, Color, Color, Color)> {
    let m = i.minice.as_ref()?;
    if let Some(name) = i.kde.as_ref().and_then(|k| k.scheme_name.as_deref()) {
        if !name.to_ascii_lowercase().starts_with("minice") {
            return None;
        }
    }
    let p = PALETTES.iter().find(|p| p.0 == m.palette).or_else(|| PALETTES.first())?;
    Some((p.0, hex(p.1)?, hex(p.2)?, hex(p.3)?, hex(p.4)?))
}

pub fn resolve(i: &Inputs) -> Tokens {
    if let Some((name, bg, clay, pal_accent, ink)) = minice_palette(i) {
        let accent = i.minice.as_ref().and_then(|m| named(ACCENTS, &m.accent)).unwrap_or(pal_accent);
        let dark = luminance(bg) < 0.4;
        let tint = if dark { Color::WHITE } else { rgb(40, 40, 52) };
        let w = |a: f32| alpha(tint, a);
        let menu = over(w(0.05), clay);
        return Tokens {
            source: Source::Minice(name.to_string()),
            dark,
            glass: i.glass,
            bg,
            clay,
            win: if i.glass { alpha(bg, 0.72) } else { bg },
            view: alpha(bg, 0.42),
            card: if dark { w(0.06) } else { alpha(Color::WHITE, 0.5) },
            card_ring: w(0.08),
            field: w(if dark { 0.07 } else { 0.06 }),
            track: w(0.09),
            ink,
            muted: alpha(ink, if dark { 0.66 } else { 0.7 }),
            accent,
            accent_soft: alpha(accent, 0.22),
            on_accent: if dark { bg } else { rgb(0x1d, 0x1b, 0x26) },
            menu,
            danger: rgb(0xff, 0x5c, 0x7a),
            danger_text: if dark { rgb(0xff, 0x8d, 0xa2) } else { rgb(0xd0, 0x30, 0x50) },
            tint,
        };
    }
    // KDE scheme or nothing: the fallback column
    let k = i.kde.clone().unwrap_or_default();
    let light_wanted = match i.scheme {
        Scheme::Light => true,
        Scheme::Dark => false,
        Scheme::NoPreference => k.window_bg.map(|c| luminance(c) > 0.4).unwrap_or(false),
    };
    let dark = !light_wanted;
    let (d_bg, d_clay, d_view, d_ink) = if dark {
        (rgb(0x20, 0x23, 0x26), rgb(0x2a, 0x2e, 0x32), rgb(0x14, 0x16, 0x18), rgb(0xfc, 0xfc, 0xfc))
    } else {
        (rgb(0xef, 0xf0, 0xf1), rgb(0xfc, 0xfc, 0xfc), rgb(0xff, 0xff, 0xff), rgb(0x23, 0x26, 0x29))
    };
    // A KDE scheme of the other brightness than the portal asks for would mix up; use it only when it agrees.
    let k_ok = k.window_bg.map(|c| (luminance(c) <= 0.4) == dark).unwrap_or(false);
    let pick = |c: Option<Color>, d: Color| if k_ok { c.unwrap_or(d) } else { d };
    let bg = pick(k.window_bg, d_bg);
    let clay = pick(k.button_bg, d_clay);
    let ink = pick(k.window_fg, d_ink);
    let tint = if dark { Color::WHITE } else { rgb(40, 40, 52) };
    let w = |a: f32| alpha(tint, a);
    let accent = i.accent.or(k.accent).unwrap_or(BREEZE_ACCENT);
    let muted = if k_ok { k.window_fg_inactive.unwrap_or(alpha(ink, 0.62)) } else { alpha(ink, 0.62) };
    let card = if dark { over(w(0.05), clay) } else { rgb(0xff, 0xff, 0xff) };
    Tokens {
        source: if k_ok { Source::Kde } else { Source::Fallback },
        dark,
        glass: i.glass,
        bg,
        clay,
        win: if i.glass { alpha(bg, 0.72) } else { bg },
        view: if i.glass { alpha(bg, 0.42) } else { pick(k.view_bg, d_view) },
        card: if i.glass { w(0.06) } else { card },
        card_ring: w(if i.glass { 0.08 } else { 0.05 }),
        field: w(0.06),
        track: w(0.10),
        ink,
        muted,
        accent,
        accent_soft: alpha(accent, 0.22),
        on_accent: if luminance(accent) > 0.35 { rgb(0x1d, 0x1b, 0x26) } else { Color::WHITE },
        menu: if dark { if k_ok { over(w(0.05), clay) } else { rgb(0x29, 0x2c, 0x30) } } else { rgb(0xfc, 0xfc, 0xfc) },
        danger: rgb(0xff, 0x5c, 0x7a),
        danger_text: if k_ok { k.window_fg_negative.unwrap_or(rgb(0xda, 0x44, 0x53)) } else if dark { rgb(0xff, 0x8d, 0xa2) } else { rgb(0xda, 0x44, 0x53) },
        tint,
    }
}

/// A colour for every `rgba(...)` constant the handoff uses outside the token table.
pub mod fixed {
    use super::*;
    pub const CLOSE_HOVER: Color = rgb(0xff, 0x5c, 0x7a);
    pub const CIRCLE_CLOSE: Color = rgb(0xff, 0x5f, 0x57);
    pub const CIRCLE_MIN: Color = rgb(0xfe, 0xbc, 0x2e);
    pub const CIRCLE_MAX: Color = rgb(0x28, 0xc8, 0x40);
    pub const CIRCLE_GLYPH: Color = rgba(40, 14, 10, 0.72);
    pub const CIRCLE_RING: Color = rgba(0, 0, 0, 0.28);
    pub const SHADOW: Color = rgba(4, 5, 8, 1.0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::to_hex;

    fn minice(p: &str, a: &str) -> Inputs {
        Inputs { minice: Some(MiniceChoice { palette: p.into(), accent: a.into() }), glass: true, ..Default::default() }
    }

    #[test]
    fn minice_palette_with_its_own_accent_and_glass() {
        let t = resolve(&minice("aurora", "auto"));
        assert_eq!(t.source, Source::Minice("aurora".into()));
        assert_eq!(to_hex(t.bg), "#0b0b16");
        assert_eq!(to_hex(t.accent), "#b3a1f5");
        assert!((t.win.a - 0.72).abs() < 1e-6 && (t.view.a - 0.42).abs() < 1e-6);
        assert!((t.field.a - 0.07).abs() < 1e-6 && (t.track.a - 0.09).abs() < 1e-6);
        assert!((t.accent_soft.a - 0.22).abs() < 1e-6);
        assert_eq!(t.menu.a, 1.0, "menus are opaque");
        assert!(matches!(t.edge(), Edge::Glass { .. }));
    }

    #[test]
    fn a_chosen_accent_wins_over_the_palette() {
        assert_eq!(to_hex(resolve(&minice("ember", "mint")).accent), "#5edfd6");
        assert_eq!(to_hex(resolve(&minice("ember", "nonsense")).accent), "#f08a60");
    }

    #[test]
    fn no_blur_means_an_opaque_body() {
        let mut i = minice("steel", "auto");
        i.glass = false;
        let t = resolve(&i);
        assert_eq!(t.win, t.bg);
        assert_eq!(t.win.a, 1.0);
        assert!(matches!(t.edge(), Edge::Ring(_)));
    }

    #[test]
    fn a_non_minice_kde_scheme_overrides_a_stale_theme_json() {
        let mut i = minice("aurora", "auto");
        i.kde = Some(KdeColors { scheme_name: Some("BreezeDark".into()), window_bg: hex("#202326"), ..Default::default() });
        let t = resolve(&i);
        assert_eq!(t.source, Source::Kde);
        assert_eq!(to_hex(t.accent), "#3daee9");
    }

    #[test]
    fn fallback_is_the_breeze_column() {
        let t = Tokens::fallback();
        assert_eq!(t.source, Source::Fallback);
        assert_eq!((to_hex(t.bg), to_hex(t.clay), to_hex(t.view), to_hex(t.ink)), ("#202326".into(), "#2a2e32".into(), "#141618".into(), "#fcfcfc".into()));
        assert_eq!(to_hex(t.accent), "#3daee9");
        assert_eq!(to_hex(t.menu), "#292c30");
        assert_eq!(t.win.a, 1.0);
        assert!((t.muted.a - 0.62).abs() < 1e-6);
    }

    #[test]
    fn kde_colors_and_portal_accent() {
        let kde = KdeColors {
            scheme_name: Some("BreezeDark".into()),
            window_bg: hex("#31363b"),
            window_fg: hex("#eff0f1"),
            view_bg: hex("#1b1e20"),
            button_bg: hex("#31363b"),
            accent: hex("#3daee9"),
            ..Default::default()
        };
        let t = resolve(&Inputs { kde: Some(kde.clone()), accent: hex("#e93d58"), ..Default::default() });
        assert_eq!((to_hex(t.bg), to_hex(t.view), to_hex(t.ink)), ("#31363b".into(), "#1b1e20".into(), "#eff0f1".into()));
        assert_eq!(to_hex(t.accent), "#e93d58", "the portal's accent first");
        let t = resolve(&Inputs { kde: Some(kde), ..Default::default() });
        assert_eq!(to_hex(t.accent), "#3daee9", "then kdeglobals");
    }

    #[test]
    fn light_request_with_a_dark_kde_scheme_uses_light_defaults() {
        let kde = KdeColors { window_bg: hex("#202326"), ..Default::default() };
        let t = resolve(&Inputs { kde: Some(kde), scheme: Scheme::Light, ..Default::default() });
        assert!(!t.dark);
        assert!(luminance(t.bg) > 0.4 && luminance(t.ink) < 0.1);
    }

    #[test]
    fn faded_scales_every_alpha() {
        let t = Tokens::fallback();
        let h = t.faded(0.5);
        assert_eq!((h.ink.a, h.menu.a, h.field.a), (0.5, 0.5, t.field.a * 0.5));
        assert_eq!(h.white(0.1).a, 0.05, "white() follows the faded tint");
        assert_eq!(to_hex(h.accent), to_hex(t.accent));
    }

    #[test]
    fn pearl_is_light() {
        let t = resolve(&minice("pearl", "auto"));
        assert!(!t.dark);
        assert!(luminance(t.ink) < 0.1);
    }
}
