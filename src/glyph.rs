//! Line glyphs as the mockups draw them: 24-unit SVG paths, round caps and joins, stroked in one colour. A glyph is
//! an `svg::Handle` (cached per path and stroke) tinted at draw time, so the same handle serves every colour.
use iced::advanced::svg as asvg;
use iced::widget::svg;
use iced::{Color, Element, Length, Rectangle};
use std::cell::RefCell;
use std::collections::HashMap;

// Paths copied from the handoff (Files.dc.html / Monitor.dc.html `G`, static HTML).
pub const FOLDER: &str = "M3 8.5C3 6.6 4.6 5 6.5 5h2.3c.9 0 1.7.4 2.2 1.1l.9 1.1c.5.5 1.2.8 1.9.8h3.7c1.9 0 3.5 1.6 3.5 3.5v5c0 1.9-1.6 3.5-3.5 3.5h-11C4.6 20 3 18.4 3 16.5z";
pub const CODE: &str = "M8 7l-5 5 5 5M16 7l5 5-5 5M13.5 4.5l-3 15";
pub const DOC: &str = "M14 3H7.5A2.5 2.5 0 0 0 5 5.5v13A2.5 2.5 0 0 0 7.5 21h9a2.5 2.5 0 0 0 2.5-2.5V8zM14 3v5h5M9 13h6M9 17h4";
pub const ZIP: &str = "M4 8.5h16V17a3 3 0 0 1-3 3H7a3 3 0 0 1-3-3zM3 5.5c0-.8.7-1.5 1.5-1.5h15c.8 0 1.5.7 1.5 1.5v3H3zM10 12h4";
pub const IMAGE: &str = "M7 4h10a4 4 0 0 1 4 4v8a4 4 0 0 1-4 4H7a4 4 0 0 1-4-4V8a4 4 0 0 1 4-4zM9 8a1.5 1.5 0 1 0 .01 0zM3.5 17l4.5-4.5c.6-.6 1.5-.6 2.1 0L14 16.5l1.9-1.9c.6-.6 1.5-.6 2.1 0l2.5 2.5";
pub const CUBE: &str = "M12 3l8 4.5v9L12 21l-8-4.5v-9zM4 7.5l8 4.5 8-4.5M12 12v9";
pub const DISC: &str = "M12 3a9 9 0 1 0 .01 0zM12 9.5a2.5 2.5 0 1 0 .01 0z";
pub const HOME: &str = "M4 10.5L12 4l8 6.5V19a1 1 0 0 1-1 1h-4.5v-5.5h-5V20H5a1 1 0 0 1-1-1z";
pub const DESKTOP: &str = "M4 5h16a1 1 0 0 1 1 1v9a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V6a1 1 0 0 1 1-1zM9 20h6M12 16v4";
pub const DOWNLOAD: &str = "M12 4v11M7.5 10.5L12 15l4.5-4.5M5 19.5h14";
pub const MUSIC: &str = "M9 18.5V6l11-2v12.5M9 18.5a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0zM20 16.5a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0z";
pub const VIDEO: &str = "M4.5 6h11a1.5 1.5 0 0 1 1.5 1.5v9a1.5 1.5 0 0 1-1.5 1.5h-11A1.5 1.5 0 0 1 3 16.5v-9A1.5 1.5 0 0 1 4.5 6zM17 10l4-2.5v9L17 14";
pub const DRIVE: &str = "M4 13.5l2.4-7.2A2.5 2.5 0 0 1 8.8 4.5h6.4a2.5 2.5 0 0 1 2.4 1.8l2.4 7.2v4a2.5 2.5 0 0 1-2.5 2.5h-11A2.5 2.5 0 0 1 4 17.5zM4 13.5h16M16.5 17h.01";
pub const USB: &str = "M8.5 2.5h7v5h-7zM7 7.5h10v10.5a3.5 3.5 0 0 1-3.5 3.5h-3A3.5 3.5 0 0 1 7 18V7.5zM10.5 5h.01M13.5 5h.01";
pub const SERVER: &str = "M5 4.5h14a1.5 1.5 0 0 1 1.5 1.5v3A1.5 1.5 0 0 1 19 10.5H5A1.5 1.5 0 0 1 3.5 9V6A1.5 1.5 0 0 1 5 4.5zM5 13.5h14a1.5 1.5 0 0 1 1.5 1.5v3a1.5 1.5 0 0 1-1.5 1.5H5A1.5 1.5 0 0 1 3.5 18v-3A1.5 1.5 0 0 1 5 13.5zM7 7.5h.01M7 16.5h.01";
pub const TRASH: &str = "M4 7h16M9.5 7V5.5c0-.8.7-1.5 1.5-1.5h2c.8 0 1.5.7 1.5 1.5V7M6.5 7l.8 11.2c.1 1.6 1.4 2.8 3 2.8h3.4c1.6 0 2.9-1.2 3-2.8L17.5 7M10 11v6M14 11v6";
pub const TERMINAL: &str = "M7 4h10a4 4 0 0 1 4 4v8a4 4 0 0 1-4 4H7a4 4 0 0 1-4-4V8a4 4 0 0 1 4-4zM7.5 9.5l2.5 2.5-2.5 2.5M12.5 15h4";
pub const COPY: &str = "M9.5 9h9A1.5 1.5 0 0 1 20 10.5v9a1.5 1.5 0 0 1-1.5 1.5h-9A1.5 1.5 0 0 1 8 19.5v-9A1.5 1.5 0 0 1 9.5 9zM16 9V5.5A1.5 1.5 0 0 0 14.5 4h-9A1.5 1.5 0 0 0 4 5.5v9A1.5 1.5 0 0 0 5.5 16H8";
pub const CUT: &str = "M6.5 9a2.5 2.5 0 1 0 0-5 2.5 2.5 0 0 0 0 5zM6.5 20a2.5 2.5 0 1 0 0-5 2.5 2.5 0 0 0 0 5zM8.6 7.6L20 18M8.6 16.4L20 6";
pub const RENAME: &str = "M4 20h4L19 9a2.1 2.1 0 0 0-3-3L5 17zM14 7l3 3";
pub const NEW_TAB: &str = "M3.5 7.5A2.5 2.5 0 0 1 6 5h4l2 2.5h6a2.5 2.5 0 0 1 2.5 2.5v7.5A2.5 2.5 0 0 1 18 20H6a2.5 2.5 0 0 1-2.5-2.5zM12 11v6M9 14h6";
pub const LINK: &str = "M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1";
pub const INFO: &str = "M12 3a9 9 0 1 0 .01 0zM12 11v5.5M12 7.5h.01";
pub const OPEN_WITH: &str = "M14 4h6v6M20 4l-8.5 8.5M18 14v3.5A2.5 2.5 0 0 1 15.5 20h-9A2.5 2.5 0 0 1 4 17.5v-9A2.5 2.5 0 0 1 6.5 6H10";
pub const BACK: &str = "M14.5 5.5L8 12l6.5 6.5";
pub const FORWARD: &str = "M9.5 5.5L16 12l-6.5 6.5";
pub const CRUMB: &str = "M9.5 6l6 6-6 6";
pub const SEARCH: &str = "M11 4a7 7 0 1 1 0 14a7 7 0 1 1 0-14zM20.5 20.5L16 16";
pub const GRID: &str = "M6 4h2.5a2 2 0 0 1 2 2v2.5a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2zM15.5 4H18a2 2 0 0 1 2 2v2.5a2 2 0 0 1-2 2h-2.5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2zM6 13.5h2.5a2 2 0 0 1 2 2V18a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2v-2.5a2 2 0 0 1 2-2zM15.5 13.5H18a2 2 0 0 1 2 2V18a2 2 0 0 1-2 2h-2.5a2 2 0 0 1-2-2v-2.5a2 2 0 0 1 2-2z";
pub const LIST: &str = "M9 6.5h11M9 12h11M9 17.5h11M4.5 6.5h.01M4.5 12h.01M4.5 17.5h.01";
pub const PANEL: &str = "M6.5 5h11a3 3 0 0 1 3 3v8a3 3 0 0 1-3 3h-11a3 3 0 0 1-3-3V8a3 3 0 0 1 3-3zM14.5 5v14";
pub const PLUS: &str = "M12 5.5v13M5.5 12h13";
pub const CLOSE: &str = "M7 7l10 10M17 7L7 17";
pub const MINIMIZE: &str = "M7 12h10";
pub const MAXIMIZE: &str = "M9 7h6a2 2 0 0 1 2 2v6a2 2 0 0 1-2 2H9a2 2 0 0 1-2-2V9a2 2 0 0 1 2-2z";
pub const CIRCLE_CLOSE: &str = "M8 8l8 8M16 8l-8 8";
pub const CIRCLE_PLUS: &str = "M12 7v10M7 12h10";
pub const ZOOM_SMALL: &str = "M8 5h8a3 3 0 0 1 3 3v8a3 3 0 0 1-3 3H8a3 3 0 0 1-3-3V8a3 3 0 0 1 3-3z";
pub const PAUSE: &str = "M9 6v12M15 6v12";
pub const PLAY: &str = "M8 5.5v13l10.5-6.5z";
pub const SORT_DOWN: &str = "M6 9.5l6 6 6-6";
pub const SORT_UP: &str = "M6 14.5l6-6 6 6";
pub const CHIP: &str = "M8 5h8a3 3 0 0 1 3 3v8a3 3 0 0 1-3 3H8a3 3 0 0 1-3-3V8a3 3 0 0 1 3-3zM9.5 9.5h5v5h-5zM9 2.5V5M15 2.5V5M9 19v2.5M15 19v2.5M2.5 9H5M2.5 15H5M19 9h2.5M19 15h2.5";
pub const STAR: &str = "M12 3.5l2.6 5.3 5.9.9-4.3 4.1 1 5.8L12 16.9l-5.2 2.7 1-5.8L3.5 9.7l5.9-.9z";
pub const CHECK: &str = "M5 12.5l4.5 4.5L19 7.5";
pub const ARCHIVE: &str = ZIP;
/// A padlock (a locked encrypted disk).
pub const LOCK: &str = "M7.5 11V8a4.5 4.5 0 0 1 9 0v3M7 11h10a2 2 0 0 1 2 2v5.5a2.5 2.5 0 0 1-2.5 2.5h-9A2.5 2.5 0 0 1 5 18.5V13a2 2 0 0 1 2-2zM12 15v2.5";
/// An open padlock (unlocked).
pub const UNLOCK: &str = "M7.5 11V8a4.5 4.5 0 0 1 8.7-1.6M7 11h10a2 2 0 0 1 2 2v5.5a2.5 2.5 0 0 1-2.5 2.5h-9A2.5 2.5 0 0 1 5 18.5V13a2 2 0 0 1 2-2zM12 15v2.5";
/// Eject: a triangle over a bar.
pub const EJECT: &str = "M12 5l7 8H5zM5.5 18.5h13";
/// An eye (show a password) and the eye struck through (hide it).
pub const EYE: &str = "M2.5 12S6 5.5 12 5.5 21.5 12 21.5 12 18 18.5 12 18.5 2.5 12 2.5 12zM12 9.5a2.5 2.5 0 1 0 .01 0z";
pub const EYE_OFF: &str = "M2.5 12S6 5.5 12 5.5 21.5 12 21.5 12 18 18.5 12 18.5 2.5 12 2.5 12zM12 9.5a2.5 2.5 0 1 0 .01 0zM4 4l16 16";
// The file chooser's (handoff v8 §6 static HTML): its Recent place, New folder and the Replace sheet's tile.
pub const CLOCK: &str = "M12 3a9 9 0 1 0 .01 0zM12 7.5V12l3 2";
pub const NEW_FOLDER: &str = "M3 8.5C3 6.6 4.6 5 6.5 5h2.3c.9 0 1.7.4 2.2 1.1l.9 1.1c.5.5 1.2.8 1.9.8h3.7c1.9 0 3.5 1.6 3.5 3.5v5c0 1.9-1.6 3.5-3.5 3.5h-11C4.6 20 3 18.4 3 16.5zM12 11v6M9 14h6";
pub const WARNING: &str = "M10.3 4.6L2.9 17.5A2 2 0 0 0 4.6 20.5h14.8a2 2 0 0 0 1.7-3L13.7 4.6a2 2 0 0 0-3.4 0zM12 9.5v4.5M12 17h.01";

thread_local! {
    static CACHE: RefCell<HashMap<(usize, u32), svg::Handle>> = RefCell::new(HashMap::new());
}

/// The handle for a path at a stroke width (24-unit viewBox), drawn white; tint it with [`svg_style`] or
/// `Svg::color`.
pub fn handle(d: &'static str, stroke: f32) -> svg::Handle {
    let key = (d.as_ptr() as usize, stroke.to_bits());
    CACHE.with(|c| {
        c.borrow_mut()
            .entry(key)
            .or_insert_with(|| {
                let s = format!(
                    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="{stroke}" stroke-linecap="round" stroke-linejoin="round"><path d="{d}"/></svg>"##
                );
                svg::Handle::from_memory(s.into_bytes())
            })
            .clone()
    })
}

/// A glyph element `size` px square in `color`.
pub fn icon<'a, M: 'a>(d: &'static str, size: f32, stroke: f32, color: Color) -> Element<'a, M> {
    svg(handle(d, stroke)).width(Length::Fixed(size)).height(Length::Fixed(size)).style(move |_, _| svg::Style { color: Some(color) }).into()
}

/// Draw a glyph from a custom widget, centred in `b` at `size`.
pub fn draw(renderer: &mut iced::Renderer, d: &'static str, stroke: f32, b: Rectangle, size: f32, color: Color) {
    use iced::advanced::svg::Renderer as _;
    let r = Rectangle { x: (b.x + (b.width - size) / 2.0).round(), y: (b.y + (b.height - size) / 2.0).round(), width: size, height: size };
    renderer.draw_svg(asvg::Svg { handle: handle(d, stroke), color: Some(color), rotation: iced::Radians(0.0), opacity: 1.0 }, r, r);
}
