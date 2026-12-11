//! Title-bar button layout and style (handoff §3), as pure data.
//!
//! The layout comes from the desktop: KDE `kwinrc [org.kde.kdecoration2] ButtonsOnLeft / ButtonsOnRight` (one letter
//! per button: `X` close, `I` minimise, `A` maximise, `M` window menu = the app tile), or GNOME's
//! `org.gnome.desktop.wm.preferences button-layout` (`close,minimize,maximize:appmenu`). [`HeaderPlan`] places the
//! buttons and the app tile like the mockup's `WIN_LAYOUT` (Files.dc.html `renderVals()`).

/// One title-bar slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Slot {
    Close,
    Minimize,
    Maximize,
    /// the window menu, drawn as the app tile
    AppIcon,
}

impl Slot {
    pub fn is_button(self) -> bool {
        self != Slot::AppIcon
    }
}

/// What the window buttons do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WinAction {
    Close,
    Minimize,
    Maximize,
}

impl Slot {
    pub fn action(self) -> Option<WinAction> {
        match self {
            Slot::Close => Some(WinAction::Close),
            Slot::Minimize => Some(WinAction::Minimize),
            Slot::Maximize => Some(WinAction::Maximize),
            Slot::AppIcon => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ButtonLayout {
    pub left: Vec<Slot>,
    pub right: Vec<Slot>,
}

impl Default for ButtonLayout {
    /// KDE's default: the menu (app tile) left, minimise / maximise / close right.
    fn default() -> Self {
        ButtonLayout::kde(Some("M"), Some("IAX"))
    }
}

fn dedup(v: Vec<Slot>, seen: &mut Vec<Slot>) -> Vec<Slot> {
    v.into_iter()
        .filter(|s| {
            let new = !seen.contains(s);
            seen.push(*s);
            new
        })
        .collect()
}

impl ButtonLayout {
    /// KDE letters; unknown letters (S on all desktops, H help, F keep above, B keep below, N shade, L shade) are
    /// skipped. A missing key takes KDE's default for that side.
    pub fn kde(left: Option<&str>, right: Option<&str>) -> ButtonLayout {
        let side = |s: &str| {
            s.chars()
                .filter_map(|c| match c {
                    'X' => Some(Slot::Close),
                    'I' => Some(Slot::Minimize),
                    'A' => Some(Slot::Maximize),
                    'M' => Some(Slot::AppIcon),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let mut seen = Vec::new();
        let left = dedup(side(left.unwrap_or("M")), &mut seen);
        let right = dedup(side(right.unwrap_or("IAX")), &mut seen);
        ButtonLayout { left, right }
    }

    /// GNOME `button-layout`: `left:right`, comma-separated names. `appmenu`, `icon` and `menu` place the tile.
    pub fn gnome(s: &str) -> ButtonLayout {
        let s = s.trim().trim_matches('\'');
        let (l, r) = s.split_once(':').unwrap_or(("", s));
        let side = |p: &str| {
            p.split(',')
                .filter_map(|n| match n.trim() {
                    "close" => Some(Slot::Close),
                    "minimize" => Some(Slot::Minimize),
                    "maximize" => Some(Slot::Maximize),
                    "appmenu" | "icon" | "menu" => Some(Slot::AppIcon),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let mut seen = Vec::new();
        let left = dedup(side(l), &mut seen);
        let right = dedup(side(r), &mut seen);
        ButtonLayout { left, right }
    }

    pub fn buttons(&self, left: bool) -> Vec<Slot> {
        (if left { &self.left } else { &self.right }).iter().copied().filter(|s| s.is_button()).collect()
    }
}

/// Where the app tile sits in the header: the mockup's flex orders -3, -1, 1, 3 (the buttons group is -2 / 2, the
/// app's own controls 0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TileAt {
    None,
    /// at the left edge, before the left buttons
    LeftOuter,
    /// after the left buttons
    LeftInner,
    /// before the right buttons (4 px extra gap before it)
    RightInner,
    /// at the right edge, after the right buttons
    RightOuter,
}

/// The header's layout from a [`ButtonLayout`]: buttons per side, the tile's place and the edge paddings (14 at an
/// edge that ends in the tile, 12 at one that ends in buttons or controls).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeaderPlan {
    pub left: Vec<Slot>,
    pub right: Vec<Slot>,
    pub tile: TileAt,
    pub pad_left: u8,
    pub pad_right: u8,
}

impl HeaderPlan {
    pub fn new(l: &ButtonLayout) -> HeaderPlan {
        let left = l.buttons(true);
        let right = l.buttons(false);
        let first_button = |v: &[Slot]| v.iter().position(|s| s.is_button());
        let ml = l.left.iter().position(|s| *s == Slot::AppIcon);
        let mr = l.right.iter().position(|s| *s == Slot::AppIcon);
        let tile = if let Some(m) = ml {
            match first_button(&l.left) {
                Some(b) if m > b => TileAt::LeftInner,
                _ => TileAt::LeftOuter,
            }
        } else if let Some(m) = mr {
            match first_button(&l.right) {
                Some(b) if m > b => TileAt::RightOuter,
                _ => TileAt::RightInner,
            }
        } else {
            TileAt::None
        };
        let left_edge_tile = tile == TileAt::LeftOuter || (tile == TileAt::LeftInner && left.is_empty());
        let right_edge_tile = tile == TileAt::RightOuter || (tile == TileAt::RightInner && right.is_empty());
        HeaderPlan { left, right, tile, pad_left: if left_edge_tile { 14 } else { 12 }, pad_right: if right_edge_tile { 14 } else { 12 } }
    }
}

/// The user's choice ("Window buttons: Auto / Minice / Circles").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StyleSetting {
    #[default]
    Auto,
    Minice,
    Circles,
}

impl StyleSetting {
    pub fn parse(s: &str) -> StyleSetting {
        match s.trim().to_ascii_lowercase().as_str() {
            "minice" | "capsule" => StyleSetting::Minice,
            "circles" | "macos" => StyleSetting::Circles,
            _ => StyleSetting::Auto,
        }
    }
}

/// How the buttons look.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonStyle {
    /// one capsule on `field`, 28 × 22 buttons
    #[default]
    Minice,
    /// macOS-style coloured circles, 14 px
    Circles,
}

/// Auto picks Circles when the window decoration (kwinrc `[org.kde.kdecoration2] theme` / `library`, or the GTK
/// theme name on GNOME) is a known macOS-style theme; Minice otherwise.
pub fn resolve_style(setting: StyleSetting, decoration: Option<&str>) -> ButtonStyle {
    match setting {
        StyleSetting::Minice => ButtonStyle::Minice,
        StyleSetting::Circles => ButtonStyle::Circles,
        StyleSetting::Auto => {
            if decoration.map(is_macos_like).unwrap_or(false) {
                ButtonStyle::Circles
            } else {
                ButtonStyle::Minice
            }
        }
    }
}

/// Names of decoration themes that draw macOS-style traffic lights.
pub fn is_macos_like(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    // aurorae themes arrive as "__aurorae__svg__<Name>"
    let n = n.rsplit("__").next().unwrap_or(&n);
    const KNOWN: &[&str] = &["whitesur", "mcmojave", "mojave", "macsonoma", "sonoma", "ventura", "monterey", "bigsur", "big-sur", "macos", "mac-os", "macintosh", "sierra", "catalina", "lightlyshaders-mac", "klassy-mac", "cupertino"];
    KNOWN.iter().any(|k| n.contains(k))
}

#[cfg(test)]
mod tests {
    use super::*;
    use Slot::*;

    #[test]
    fn kde_letters() {
        let l = ButtonLayout::kde(Some("XIA"), Some("M"));
        assert_eq!(l.left, vec![Close, Minimize, Maximize]);
        assert_eq!(l.right, vec![AppIcon]);
        let l = ButtonLayout::kde(Some("MS"), Some("HIAX"));
        assert_eq!((l.left, l.right), (vec![AppIcon], vec![Minimize, Maximize, Close]));
        assert_eq!(ButtonLayout::kde(None, None), ButtonLayout::default());
        // a button listed twice appears once (the first place wins)
        let l = ButtonLayout::kde(Some("X"), Some("XIA"));
        assert_eq!((l.left, l.right), (vec![Close], vec![Minimize, Maximize]));
    }

    #[test]
    fn gnome_layout() {
        let l = ButtonLayout::gnome("'close,minimize,maximize:appmenu'");
        assert_eq!((l.left.clone(), l.right.clone()), (vec![Close, Minimize, Maximize], vec![AppIcon]));
        assert_eq!(ButtonLayout::gnome("appmenu:close"), ButtonLayout { left: vec![AppIcon], right: vec![Close] });
        assert_eq!(ButtonLayout::gnome("close"), ButtonLayout { left: vec![], right: vec![Close] });
        assert_eq!(ButtonLayout::gnome(":minimize,spacer,maximize,close").right, vec![Minimize, Maximize, Close]);
    }

    #[test]
    fn plan_matches_the_mockup() {
        // default KDE: tile at the left edge, buttons right
        let p = HeaderPlan::new(&ButtonLayout::default());
        assert_eq!((p.tile, p.pad_left, p.pad_right), (TileAt::LeftOuter, 14, 12));
        assert_eq!(p.right, vec![Minimize, Maximize, Close]);
        // the owner's: buttons left, tile alone on the right edge
        let p = HeaderPlan::new(&ButtonLayout::kde(Some("XIA"), Some("M")));
        assert_eq!((p.tile, p.pad_left, p.pad_right), (TileAt::RightInner, 12, 14));
        // tile after the left buttons
        let p = HeaderPlan::new(&ButtonLayout::kde(Some("XM"), Some("")));
        assert_eq!((p.tile, p.pad_left, p.pad_right), (TileAt::LeftInner, 12, 12));
        // tile before right buttons, and after them
        assert_eq!(HeaderPlan::new(&ButtonLayout::kde(Some(""), Some("MX"))).tile, TileAt::RightInner);
        let p = HeaderPlan::new(&ButtonLayout::kde(Some(""), Some("XM")));
        assert_eq!((p.tile, p.pad_right), (TileAt::RightOuter, 14));
        // no M: no tile
        let p = HeaderPlan::new(&ButtonLayout::kde(Some(""), Some("IAX")));
        assert_eq!((p.tile, p.pad_left, p.pad_right), (TileAt::None, 12, 12));
    }

    #[test]
    fn auto_style_follows_the_decoration() {
        assert_eq!(resolve_style(StyleSetting::Auto, Some("__aurorae__svg__Minice")), ButtonStyle::Minice);
        assert_eq!(resolve_style(StyleSetting::Auto, Some("__aurorae__svg__WhiteSur-dark")), ButtonStyle::Circles);
        assert_eq!(resolve_style(StyleSetting::Auto, Some("Breeze")), ButtonStyle::Minice);
        assert_eq!(resolve_style(StyleSetting::Auto, None), ButtonStyle::Minice);
        assert_eq!(resolve_style(StyleSetting::Circles, Some("Breeze")), ButtonStyle::Circles);
        assert_eq!(resolve_style(StyleSetting::Minice, Some("McMojave")), ButtonStyle::Minice);
        assert_eq!(StyleSetting::parse(" Circles "), StyleSetting::Circles);
    }
}
