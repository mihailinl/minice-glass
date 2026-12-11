//! The client-side title bar's own parts (handoff §2-3): the window buttons in the Minice capsule or as circles,
//! the app tile, and [`arrange`], which puts both around the app's header controls as [`HeaderPlan`] says.
use crate::buttons::{ButtonStyle, HeaderPlan, Slot, TileAt, WinAction};
use crate::color::{alpha, brightness, over};
use crate::glyph;
use crate::tokens::{fixed, Tokens};
use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer::{self, Quad};
use iced::advanced::widget::{tree, Tree};
use iced::advanced::{Clipboard, Shell, Widget};
use iced::mouse::{self, Cursor};
use iced::widget::{row, Space};
use iced::{Border, Color, Element, Event, Length, Rectangle, Shadow, Size, Vector};
use std::time::{Duration, Instant};

/// Height of the button group (both styles).
pub const GROUP_H: f32 = 26.0;

/// Geometry of a style: (button width, button height, gap, side padding).
fn metrics(style: ButtonStyle) -> (f32, f32, f32, f32) {
    match style {
        ButtonStyle::Minice => (28.0, 22.0, 2.0, 2.0),
        ButtonStyle::Circles => (14.0, 14.0, 8.0, 6.0),
    }
}

/// Width of a group of `n` buttons.
pub fn group_width(style: ButtonStyle, n: usize) -> f32 {
    if n == 0 {
        return 0.0;
    }
    let (w, _, gap, pad) = metrics(style);
    2.0 * pad + n as f32 * w + (n - 1) as f32 * gap
}

pub struct WindowButtons<'a, M> {
    slots: Vec<Slot>,
    style: ButtonStyle,
    active: bool,
    plate: Color,
    muted: Color,
    hover: Color,
    on_press: Box<dyn Fn(WinAction) -> M + 'a>,
}

/// One side's window buttons. `active` is the window's focus (inactive: dimmer glyphs, grey circles).
pub fn window_buttons<'a, M>(slots: &[Slot], style: ButtonStyle, t: &Tokens, active: bool, on_press: impl Fn(WinAction) -> M + 'a) -> WindowButtons<'a, M> {
    WindowButtons { slots: slots.iter().copied().filter(|s| s.is_button()).collect(), style, active, plate: t.field, muted: t.muted, hover: t.white(0.10), on_press: Box::new(on_press) }
}

struct BtnState {
    /// pointer over the group since / left the group at (for the circles' glyph fade)
    over_group: bool,
    group_t: Instant,
    hovered: Option<usize>,
    hover_t: Instant,
    prev_hovered: Option<usize>,
    pressed: Option<usize>,
}

impl Default for BtnState {
    fn default() -> Self {
        let long_ago = Instant::now() - Duration::from_secs(10);
        BtnState { over_group: false, group_t: long_ago, hovered: None, hover_t: long_ago, prev_hovered: None, pressed: None }
    }
}

impl<M> WindowButtons<'_, M> {
    fn rect(&self, b: Rectangle, i: usize) -> Rectangle {
        let (w, h, gap, pad) = metrics(self.style);
        Rectangle { x: b.x + pad + i as f32 * (w + gap), y: b.y + (b.height - h) / 2.0, width: w, height: h }
    }
    fn hit(&self, b: Rectangle, p: iced::Point) -> Option<usize> {
        let (_, _, gap, _) = metrics(self.style);
        (0..self.slots.len()).find(|&i| {
            let r = self.rect(b, i);
            let grow = gap / 2.0 + if self.style == ButtonStyle::Circles { 2.0 } else { 0.0 };
            Rectangle { x: r.x - grow, y: b.y, width: r.width + 2.0 * grow, height: b.height }.contains(p)
        })
    }
}

fn fade(since: Instant, now: Instant) -> f32 {
    crate::motion::progress(since, crate::motion::HOVER, now)
}

impl<'a, M> Widget<M, iced::Theme, iced::Renderer> for WindowButtons<'a, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<BtnState>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(BtnState::default())
    }
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(group_width(self.style, self.slots.len())), Length::Fixed(GROUP_H))
    }
    fn layout(&mut self, _t: &mut Tree, _r: &iced::Renderer, _l: &layout::Limits) -> layout::Node {
        layout::Node::new(Size::new(group_width(self.style, self.slots.len()), GROUP_H))
    }
    fn update(&mut self, tree: &mut Tree, event: &Event, layout: Layout<'_>, cursor: Cursor, _r: &iced::Renderer, _c: &mut dyn Clipboard, shell: &mut Shell<'_, M>, _v: &Rectangle) {
        let st = tree.state.downcast_mut::<BtnState>();
        let b = layout.bounds();
        let now = Instant::now();
        match event {
            Event::Mouse(mouse::Event::CursorMoved { .. }) | Event::Mouse(mouse::Event::CursorLeft) => {
                let p = cursor.position();
                let over = p.map(|p| b.contains(p)).unwrap_or(false);
                if over != st.over_group {
                    st.over_group = over;
                    st.group_t = now;
                    shell.request_redraw();
                }
                let h = p.and_then(|p| self.hit(b, p));
                if h != st.hovered {
                    st.prev_hovered = st.hovered;
                    st.hovered = h;
                    st.hover_t = now;
                    shell.request_redraw();
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if let Some(i) = cursor.position().and_then(|p| self.hit(b, p)) {
                    st.pressed = Some(i);
                    shell.capture_event();
                    shell.request_redraw();
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if let Some(i) = st.pressed.take() {
                    if cursor.position().and_then(|p| self.hit(b, p)) == Some(i) {
                        if let Some(a) = self.slots[i].action() {
                            shell.publish((self.on_press)(a));
                        }
                    }
                    shell.capture_event();
                    shell.request_redraw();
                }
            }
            Event::Window(iced::window::Event::RedrawRequested(now)) => {
                let animating = now.saturating_duration_since(st.group_t) < crate::motion::HOVER || now.saturating_duration_since(st.hover_t) < crate::motion::HOVER;
                if animating && !crate::motion::reduced() {
                    shell.request_redraw();
                }
            }
            _ => {}
        }
    }
    fn draw(&self, tree: &Tree, r: &mut iced::Renderer, _t: &iced::Theme, _s: &renderer::Style, layout: Layout<'_>, _c: Cursor, _v: &Rectangle) {
        use iced::advanced::Renderer as _;
        let st = tree.state.downcast_ref::<BtnState>();
        let b = layout.bounds();
        let now = Instant::now();
        // how hovered button i is, 0..1, with the 160 ms fade in and out
        let hov = |i: usize| {
            let f = fade(st.hover_t, now);
            if st.hovered == Some(i) {
                f
            } else if st.prev_hovered == Some(i) {
                1.0 - f
            } else {
                0.0
            }
        };
        match self.style {
            ButtonStyle::Minice => {
                r.fill_quad(Quad { bounds: b, border: Border { radius: (GROUP_H / 2.0).into(), ..Default::default() }, ..Default::default() }, self.plate);
                let ink = if self.active { self.muted } else { alpha(Color::WHITE, 0.4) };
                for (i, s) in self.slots.iter().enumerate() {
                    let rect = self.rect(b, i);
                    let h = hov(i);
                    let close = *s == Slot::Close;
                    if h > 0.0 {
                        let fill = if close { alpha(fixed::CLOSE_HOVER, h) } else { alpha(self.hover, self.hover.a * h) };
                        let fill = if st.pressed == Some(i) { brightness(fill, 0.85) } else { fill };
                        r.fill_quad(Quad { bounds: rect, border: Border { radius: (rect.height / 2.0).into(), ..Default::default() }, ..Default::default() }, fill);
                    }
                    let g = mix(ink, Color::WHITE, h);
                    glyph::draw(r, glyph_of(*s, false), 1.5, rect, 14.0, g);
                }
            }
            ButtonStyle::Circles => {
                let group = fade(st.group_t, now);
                let shown = if st.over_group { group } else { 1.0 - group };
                for (i, s) in self.slots.iter().enumerate() {
                    let rect = self.rect(b, i);
                    let lit = self.active || st.over_group;
                    let (mut fill, ring) = if lit {
                        (circle_color(*s), fixed::CIRCLE_RING)
                    } else {
                        (alpha(Color::WHITE, 0.16), alpha(Color::WHITE, 0.12))
                    };
                    if st.pressed == Some(i) {
                        fill = brightness(fill, 0.85);
                    }
                    r.fill_quad(Quad { bounds: rect, border: Border { radius: 7.0.into(), width: 0.5, color: ring }, shadow: Shadow::default(), ..Default::default() }, fill);
                    if shown > 0.0 && lit {
                        glyph::draw(r, glyph_of(*s, true), 2.6, rect, 10.0, alpha(fixed::CIRCLE_GLYPH, fixed::CIRCLE_GLYPH.a * shown));
                    }
                }
            }
        }
    }
    fn mouse_interaction(&self, _t: &Tree, layout: Layout<'_>, cursor: Cursor, _v: &Rectangle, _r: &iced::Renderer) -> mouse::Interaction {
        if cursor.position().and_then(|p| self.hit(layout.bounds(), p)).is_some() {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::None
        }
    }
}

impl<'a, M: 'a> From<WindowButtons<'a, M>> for Element<'a, M> {
    fn from(w: WindowButtons<'a, M>) -> Self {
        Element::new(w)
    }
}

fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    Color { r: a.r + (b.r - a.r) * t, g: a.g + (b.g - a.g) * t, b: a.b + (b.b - a.b) * t, a: a.a + (b.a - a.a) * t }
}

fn circle_color(s: Slot) -> Color {
    match s {
        Slot::Close => fixed::CIRCLE_CLOSE,
        Slot::Minimize => fixed::CIRCLE_MIN,
        _ => fixed::CIRCLE_MAX,
    }
}

fn glyph_of(s: Slot, circles: bool) -> &'static str {
    match (s, circles) {
        (Slot::Close, false) => glyph::CLOSE,
        (Slot::Close, true) => glyph::CIRCLE_CLOSE,
        (Slot::Minimize, _) => glyph::MINIMIZE,
        (Slot::Maximize, false) => glyph::MAXIMIZE,
        (Slot::Maximize, true) => glyph::CIRCLE_PLUS,
        (Slot::AppIcon, _) => glyph::FOLDER,
    }
}

// ---- tiles --------------------------------------------------------------------------------------------------------

/// The colour of a tile: its hue at 26 % over `clay` (opaque).
pub fn tile_base(t: &Tokens, hue: Color) -> Color {
    over(alpha(hue, 0.26), t.clay)
}

/// The tile's quads only (shadow, base, sheen), at opacity `alpha`: for grids that draw all edges in one batch
/// ([`crate::shape::draw_glass_edges`]) and their glyphs after.
pub fn tile_quads(r: &mut iced::Renderer, b: Rectangle, radius: f32, base: Color, shadow: bool, alpha: f32) {
    use iced::advanced::Renderer as _;
    use iced::gradient::Linear;
    let a = |c: Color| Color { a: c.a * alpha, ..c };
    let sh = if shadow { Shadow { color: a(alpha_c(fixed::SHADOW, 0.3)), offset: Vector::new(0.0, 2.0), blur_radius: 6.0 } } else { Shadow::default() };
    r.fill_quad(Quad { bounds: b, border: Border { radius: radius.into(), ..Default::default() }, shadow: sh, ..Default::default() }, a(base));
    let sheen = Linear::new(iced::Degrees(160.0)).add_stop(0.0, a(alpha_c(Color::WHITE, 0.16))).add_stop(0.58, a(alpha_c(Color::WHITE, 0.0))).add_stop(1.0, a(alpha_c(Color::WHITE, 0.0)));
    r.fill_quad(Quad { bounds: b, border: Border { radius: radius.into(), ..Default::default() }, ..Default::default() }, iced::Background::Gradient(sheen.into()));
}

fn alpha_c(c: Color, a: f32) -> Color {
    alpha(c, a)
}

/// Draw a glass tile (app tile, file tiles, the info panel's big tile): base colour, the 160° sheen (white 16 % to
/// nothing at 58 %), the glass edge, an optional drop shadow (`0 2px 6px rgba(4,5,8,.3)`) and a centred glyph.
pub fn draw_tile(r: &mut iced::Renderer, b: Rectangle, radius: f32, base: Color, shadow: bool, glyph: Option<(&'static str, f32, f32, Color)>) {
    use iced::advanced::Renderer as _;
    tile_quads(r, b, radius, base, shadow, 1.0);
    r.with_layer(b, |r| crate::shape::draw_glass_edge(r, b, radius, alpha(Color::WHITE, 0.3), alpha(Color::WHITE, 0.14)));
    if let Some((d, size, stroke, c)) = glyph.filter(|g| !g.0.is_empty()) {
        glyph::draw(r, d, stroke, b, size, c);
    }
}

/// An app's own icon to show on a tile instead of a line glyph.
#[derive(Clone, Debug)]
pub enum TileIcon {
    Svg(iced::advanced::svg::Handle),
    Image(iced::advanced::image::Handle),
}

impl TileIcon {
    /// An icon file: SVG by its extension, anything else as a raster image.
    pub fn from_path(p: impl Into<std::path::PathBuf>) -> TileIcon {
        let p = p.into();
        if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg") || e.eq_ignore_ascii_case("svgz")) {
            TileIcon::Svg(iced::advanced::svg::Handle::from_path(p))
        } else {
            TileIcon::Image(iced::advanced::image::Handle::from_path(p))
        }
    }

    /// Draw it centred in `b`, `size` square (rounded to whole pixels like the glyphs).
    pub fn draw(&self, r: &mut iced::Renderer, b: Rectangle, size: f32) {
        let at = Rectangle { x: (b.x + (b.width - size) / 2.0).round(), y: (b.y + (b.height - size) / 2.0).round(), width: size, height: size };
        match self {
            TileIcon::Svg(h) => {
                use iced::advanced::svg::Renderer as _;
                r.draw_svg(iced::advanced::svg::Svg::new(h.clone()), at, at);
            }
            TileIcon::Image(h) => {
                use iced::advanced::image::Renderer as _;
                r.draw_image(iced::advanced::image::Image::new(h.clone()), at, at);
            }
        }
    }
}

/// A tile as an element (the app tile: 28, radius 9, glyph 16).
pub struct Tile {
    size: f32,
    radius: f32,
    base: Color,
    glyph: &'static str,
    glyph_size: f32,
    ink: Color,
    shadow: bool,
    icon: Option<TileIcon>,
}

impl Tile {
    /// Show `icon` (`size` square, centred) instead of the glyph.
    pub fn icon(mut self, icon: TileIcon, size: f32) -> Tile {
        self.icon = Some(icon);
        self.glyph_size = size;
        self
    }
}

/// A glass tile of any size: `hue` tints it over `clay`, the glyph is drawn in the hue's ink.
pub fn tile(t: &Tokens, hue: &str, glyph: &'static str, size: f32, radius: f32, glyph_size: f32, shadow: bool) -> Tile {
    let (main, ink) = crate::tokens::hue(hue);
    Tile { size, radius, base: tile_base(t, main), glyph, glyph_size, ink, shadow, icon: None }
}

/// The app tile of handoff §2: `hue` names the tile colour (Files "honey", Monitor "silver").
pub fn app_tile(t: &Tokens, hue: &str, glyph: &'static str) -> Tile {
    tile(t, hue, glyph, 28.0, 9.0, 16.0, false)
}

impl<M> Widget<M, iced::Theme, iced::Renderer> for Tile {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(self.size), Length::Fixed(self.size))
    }
    fn layout(&mut self, _t: &mut Tree, _r: &iced::Renderer, _l: &layout::Limits) -> layout::Node {
        layout::Node::new(Size::new(self.size, self.size))
    }
    fn draw(&self, _tree: &Tree, r: &mut iced::Renderer, _t: &iced::Theme, _s: &renderer::Style, layout: Layout<'_>, _c: Cursor, _v: &Rectangle) {
        let b = layout.bounds();
        match &self.icon {
            Some(icon) => {
                draw_tile(r, b, self.radius, self.base, self.shadow, None);
                icon.draw(r, b, self.glyph_size);
            }
            None => draw_tile(r, b, self.radius, self.base, self.shadow, Some((self.glyph, self.glyph_size, 1.7, self.ink))),
        }
    }
}

impl<'a, M: 'a> From<Tile> for Element<'a, M> {
    fn from(w: Tile) -> Self {
        Element::new(w)
    }
}

// ---- the header ---------------------------------------------------------------------------------------------------

/// Lay out a header row (54 high, gap 8): the app tile and the two button groups where `plan` puts them, the app's
/// controls in between. The groups sit 4 px further from the controls (the mockup's margins).
pub fn arrange<'a, M: 'a>(plan: &HeaderPlan, tile: Element<'a, M>, left: Element<'a, M>, right: Element<'a, M>, controls: Vec<Element<'a, M>>) -> iced::widget::Row<'a, M> {
    let mut items: Vec<Element<'a, M>> = Vec::new();
    let mut tile = Some(tile);
    let has_left = !plan.left.is_empty();
    let has_right = !plan.right.is_empty();
    if plan.tile == TileAt::LeftOuter {
        items.push(tile.take().unwrap());
    }
    if has_left {
        items.push(row![left, Space::new().width(4)].into());
    }
    if plan.tile == TileAt::LeftInner {
        items.push(tile.take().unwrap());
    }
    items.extend(controls);
    if plan.tile == TileAt::RightInner {
        items.push(row![Space::new().width(4), tile.take().unwrap()].into());
    }
    if has_right {
        items.push(row![Space::new().width(4), right].into());
    }
    if plan.tile == TileAt::RightOuter {
        items.push(tile.take().unwrap());
    }
    iced::widget::Row::with_children(items)
        .spacing(8)
        .padding(iced::Padding { top: 0.0, bottom: 0.0, left: plan.pad_left as f32, right: plan.pad_right as f32 })
        .height(54)
        .align_y(iced::alignment::Vertical::Center)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tile_icons_by_extension() {
        assert!(matches!(TileIcon::from_path("/usr/share/icons/hicolor/scalable/apps/firefox.svg"), TileIcon::Svg(_)));
        assert!(matches!(TileIcon::from_path("/x/a.SVGZ"), TileIcon::Svg(_)));
        assert!(matches!(TileIcon::from_path("/usr/share/pixmaps/steam.png"), TileIcon::Image(_)));
        let t = tile(&Tokens::fallback(), "silver", "", 32.0, 8.0, 0.0, false).icon(TileIcon::from_path("/x/a.png"), 21.0);
        assert_eq!((t.icon.is_some(), t.glyph_size), (true, 21.0));
    }

    #[test]
    fn group_widths() {
        assert_eq!(group_width(ButtonStyle::Minice, 3), 2.0 * 2.0 + 3.0 * 28.0 + 2.0 * 2.0);
        assert_eq!(group_width(ButtonStyle::Circles, 3), 12.0 + 42.0 + 16.0);
        assert_eq!(group_width(ButtonStyle::Circles, 0), 0.0);
    }

    #[test]
    fn tile_base_is_opaque_and_tinted() {
        let t = Tokens::fallback();
        let b = tile_base(&t, crate::tokens::hue("honey").0);
        assert_eq!(b.a, 1.0);
        assert!(b.r > t.clay.r && b.g > t.clay.g);
    }
}
