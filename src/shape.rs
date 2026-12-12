//! Shapes the glass look is drawn from: rounded rectangles' outlines, the 1 px "inset" highlights of a glass edge
//! (CSS `inset 0 1px 0` / `inset 0 -1px 0`), and the blur region of a rounded window.
use iced::advanced::graphics::geometry::Frame;
use iced::widget::canvas::{path::Builder, Path};
use iced::{Color, Point, Rectangle, Size, Vector};

const ARC_STEPS: usize = 10;

/// Points of the top (or bottom) outline of a rounded rectangle, left to right: the corner arcs sampled, the straight
/// part between them implied.
fn edge_points(b: Rectangle, r: f32, top: bool) -> Vec<Point> {
    let r = r.max(0.0).min(b.width / 2.0).min(b.height / 2.0);
    let mut pts = Vec::with_capacity(2 * ARC_STEPS + 2);
    let y_at = |dy: f32| if top { b.y + r - dy } else { b.y + b.height - r + dy };
    for i in 0..=ARC_STEPS {
        // from the side (angle 180°) to the top (90°)
        let a = std::f32::consts::PI * (1.0 - 0.5 * i as f32 / ARC_STEPS as f32);
        pts.push(Point::new(b.x + r + r * a.cos(), y_at(r * a.sin())));
    }
    for i in 0..=ARC_STEPS {
        let a = std::f32::consts::FRAC_PI_2 * (1.0 - i as f32 / ARC_STEPS as f32);
        pts.push(Point::new(b.x + b.width - r + r * a.cos(), y_at(r * a.sin())));
    }
    pts
}

/// The 1 px highlight just inside the top (or bottom) edge: the outline and the same outline moved 1 px inwards,
/// filled between them. Like CSS's inset shadow it is 1 px tall everywhere, so it thins out around the corners.
pub fn inset_highlight(b: Rectangle, r: f32, top: bool, thickness: f32) -> Path {
    let outer = edge_points(b, r, top);
    let dy = if top { thickness } else { -thickness };
    let mut p = Builder::new();
    p.move_to(outer[0]);
    for q in &outer[1..] {
        p.line_to(*q);
    }
    for q in outer.iter().rev() {
        p.line_to(Point::new(q.x, q.y + dy));
    }
    p.close();
    p.build()
}

/// Fill the glass edge highlights of a rounded rectangle from a custom widget's `draw`.
pub fn draw_glass_edge(renderer: &mut iced::Renderer, b: Rectangle, r: f32, top: Color, bottom: Color) {
    draw_cached_edge(renderer, b, r, top, bottom);
}

/// The glass edges of many rounded rectangles (a grid of tiles): `(rect, radius, alpha)`, the alpha multiplying both
/// highlights. Geometry draws above the layer's quads and below its images and text.
pub fn draw_glass_edges(renderer: &mut iced::Renderer, shapes: &[(Rectangle, f32, f32)], top: Color, bottom: Color) {
    for (b, r, a) in shapes {
        if *a > 0.0 {
            draw_cached_edge(renderer, *b, *r, Color { a: top.a * a, ..top }, Color { a: bottom.a * a, ..bottom });
        }
    }
}

/// One rectangle's highlights, tessellated once per size, radius and colours and then only moved: re-tessellating the
/// edges of every visible tile on every frame was a third of a wgpu scroll frame (lyon), and a window-sized edge was
/// rebuilt on every frame of any animation.
fn draw_cached_edge(renderer: &mut iced::Renderer, b: Rectangle, r: f32, top: Color, bottom: Color) {
    use iced::advanced::graphics::geometry::Renderer as _;
    use iced::advanced::Renderer as _;
    if b.width < 1.0 || b.height < 1.0 || (top.a <= 0.0 && bottom.a <= 0.0) {
        return;
    }
    let key = EdgeKey::new(b.size(), r, top, bottom);
    let geom = EDGES.with(|cell| {
        let mut edges = cell.borrow_mut();
        if edges.len() >= EDGE_CACHE_MAX && !edges.contains_key(&key) {
            // entrances and fades go through many alphas; start over rather than track recency
            edges.clear();
        }
        edges.entry(key).or_default().draw(renderer, b.size(), |frame: &mut Frame<iced::Renderer>| {
            let local = Rectangle { x: 0.0, y: 0.0, ..b };
            if top.a > 0.0 {
                frame.fill(&inset_highlight(local, r, true, 1.0), top);
            }
            if bottom.a > 0.0 {
                frame.fill(&inset_highlight(local, r, false, 1.0), bottom);
            }
        })
    });
    renderer.with_translation(Vector::new(b.x, b.y), |r| r.draw_geometry(geom));
}

const EDGE_CACHE_MAX: usize = 512;

thread_local! {
    static EDGES: std::cell::RefCell<std::collections::HashMap<EdgeKey, iced::widget::canvas::Cache<iced::Renderer>>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

/// What an edge's geometry depends on: the exact size and radius, and the colours as drawn (8 bits a channel).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct EdgeKey {
    w: u32,
    h: u32,
    r: u32,
    top: [u8; 4],
    bottom: [u8; 4],
}

impl EdgeKey {
    fn new(size: Size, r: f32, top: Color, bottom: Color) -> Self {
        let rgba = |c: Color| if c.a > 0.0 { c.into_rgba8() } else { [0; 4] };
        EdgeKey { w: size.width.to_bits(), h: size.height.to_bits(), r: r.to_bits(), top: rgba(top), bottom: rgba(bottom) }
    }
}

/// A rounded window as rectangles for a blur region (x, y, w, h in surface pixels): full rows in the middle, one
/// row per pixel inset by the corner at the top and bottom, so no blurred square shows outside the corners.
pub fn rounded_rects(w: f32, h: f32, r: f32) -> Vec<(i32, i32, i32, i32)> {
    let (h, w, ri) = (h.round() as i32, w.round() as i32, r.round() as i32);
    if ri <= 0 || h <= 2 * ri || w <= 2 * ri {
        return vec![(0, 0, w.max(0), h.max(0))];
    }
    let inset = |row: i32| {
        let dy = r - (row as f32 + 0.5);
        (r - (r * r - dy * dy).max(0.0).sqrt()).floor() as i32
    };
    let mut v = Vec::with_capacity(2 * ri as usize + 1);
    for y in 0..ri {
        let x = inset(y);
        v.push((x, y, w - 2 * x, 1));
        v.push((x, h - 1 - y, w - 2 * x, 1));
    }
    v.push((0, ri, w, h - 2 * ri));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blur_region_follows_the_corners() {
        let v = rounded_rects(400.0, 300.0, 20.0);
        assert_eq!(v.len(), 41);
        // the first row is inset most, the middle covers the full width, everything stays inside
        let first = v[0];
        assert!(first.0 >= 12 && first.2 == 400 - 2 * first.0, "{first:?}");
        assert!(v.contains(&(0, 20, 400, 260)));
        assert!(v.iter().all(|&(x, y, w, h)| x >= 0 && y >= 0 && x + w <= 400 && y + h <= 300));
        // last corner row nearly full width
        let row19 = v.iter().find(|r| r.1 == 19).unwrap();
        assert!(row19.0 <= 1);
        assert_eq!(rounded_rects(30.0, 30.0, 20.0), vec![(0, 0, 30, 30)]);
    }

    #[test]
    fn edges_share_geometry_by_size_radius_and_colour() {
        let w = Color::WHITE;
        let k = |x: f32, a: f32| EdgeKey::new(Size::new(x, 64.0), 18.0, Color { a: 0.3 * a, ..w }, Color { a: 0.14 * a, ..w });
        assert_eq!(k(64.0, 1.0), k(64.0, 1.0));
        assert_ne!(k(64.0, 1.0), k(64.5, 1.0));
        assert_ne!(k(64.0, 1.0), k(64.0, 0.55));
        // invisible colours are one key whatever their rgb
        assert_eq!(EdgeKey::new(Size::new(9.0, 9.0), 2.0, Color::TRANSPARENT, w), EdgeKey::new(Size::new(9.0, 9.0), 2.0, Color { a: 0.0, ..w }, w));
    }

    #[test]
    fn highlight_points_run_along_the_top() {
        let b = Rectangle { x: 0.0, y: 0.0, width: 100.0, height: 50.0 };
        let p = edge_points(b, 20.0, true);
        assert!(p[0].x.abs() < 1e-4 && (p[0].y - 20.0).abs() < 1e-4);
        assert!((p[ARC_STEPS].y).abs() < 1e-4 && (p[ARC_STEPS].x - 20.0).abs() < 1e-4);
        assert!((p.last().unwrap().x - 100.0).abs() < 1e-4 && (p.last().unwrap().y - 20.0).abs() < 1e-4);
        let p = edge_points(b, 20.0, false);
        assert!((p[ARC_STEPS].y - 50.0).abs() < 1e-4);
    }
}
