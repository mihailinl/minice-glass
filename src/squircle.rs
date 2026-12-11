//! Continuous-curvature ("squircle") rounded rectangles.
//!
//! A circular corner jumps from zero curvature (the straight edge) to 1/r at the tangent point, which the eye
//! reads as a slight pinch. A superellipse corner `|x|^n + |y|^n = 1` (n = 4 here, the same as the dock icons)
//! ramps the curvature up and down. To keep the same visual size as a circular corner of radius `r`, the
//! superellipse spans about 1.28 r along each edge (`EXTENT`).
//!
//! Concentric rule (contract section 1): a shape inset by `p` inside a container of radius `R` uses radius
//! `R - p`; a capsule uses half its height.
use iced::advanced::graphics::geometry::Frame;
use iced::widget::canvas::{path::Builder, Path};
use iced::{Color, Point, Rectangle, Size, Vector};

/// Exponent of the corner superellipse.
pub const N: f32 = 4.0;
/// Corner extent per unit of nominal radius, so a squircle of radius r looks as round as a circle of r.
pub const EXTENT: f32 = 1.28;
const STEPS: usize = 8;

/// Per-corner radii: top-left, top-right, bottom-right, bottom-left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Radii(pub [f32; 4]);

impl From<f32> for Radii {
    fn from(r: f32) -> Self {
        Radii([r; 4])
    }
}

/// Inner radius for a shape inset by `padding` inside a container with radius `outer` (never below 0).
pub fn concentric(outer: f32, padding: f32) -> f32 {
    (outer - padding).max(0.0)
}

/// The outline as points (clockwise from the top-left corner's end). Pure, for tests and other renderers.
pub fn outline(b: Rectangle, radii: impl Into<Radii>) -> Vec<Point> {
    let Radii(r) = radii.into();
    let lim = (b.width.min(b.height) / 2.0).max(0.0);
    let e: [f32; 4] = r.map(|x| (x * EXTENT).clamp(0.0, lim));
    let mut pts = Vec::with_capacity(4 * (STEPS + 1));
    // corner centres and the quadrant each corner sweeps (angle from, in quarter turns)
    let corners = [
        (Point::new(b.x + e[0], b.y + e[0]), e[0], 2.0),
        (Point::new(b.x + b.width - e[1], b.y + e[1]), e[1], 3.0),
        (Point::new(b.x + b.width - e[2], b.y + b.height - e[2]), e[2], 0.0),
        (Point::new(b.x + e[3], b.y + b.height - e[3]), e[3], 1.0),
    ];
    for (c, rad, q) in corners {
        if rad <= 0.01 {
            pts.push(c);
            continue;
        }
        for i in 0..=STEPS {
            let t = (q + i as f32 / STEPS as f32) * std::f32::consts::FRAC_PI_2;
            let (s, co) = t.sin_cos();
            let x = co.signum() * co.abs().powf(2.0 / N);
            let y = s.signum() * s.abs().powf(2.0 / N);
            pts.push(Point::new(c.x + rad * x, c.y + rad * y));
        }
    }
    pts
}

/// A squircle path for canvas frames.
pub fn path(b: Rectangle, radii: impl Into<Radii>) -> Path {
    let pts = outline(b, radii);
    let mut bld = Builder::new();
    if let Some(first) = pts.first() {
        bld.move_to(*first);
        for p in &pts[1..] {
            bld.line_to(*p);
        }
        bld.close();
    }
    bld.build()
}

/// Fill squircles directly from a custom widget's `draw` (one geometry for all of them).
/// Note: in iced a layer draws quads, then geometry, then images, then text; so squircles sit above quads of
/// the same layer and below its images and text (what selection backings want).
pub fn fill_many(renderer: &mut iced::Renderer, shapes: &[(Rectangle, Radii, Color)]) {
    use iced::advanced::graphics::geometry::Renderer as _;
    use iced::advanced::Renderer as _;
    if shapes.is_empty() {
        return;
    }
    let mut min = Point::new(f32::MAX, f32::MAX);
    let mut max = Point::new(f32::MIN, f32::MIN);
    for (b, _, _) in shapes {
        min.x = min.x.min(b.x);
        min.y = min.y.min(b.y);
        max.x = max.x.max(b.x + b.width);
        max.y = max.y.max(b.y + b.height);
    }
    let size = Size::new((max.x - min.x).max(1.0), (max.y - min.y).max(1.0));
    let mut frame: Frame<iced::Renderer> = Frame::new(renderer, size);
    for (b, r, c) in shapes {
        let local = Rectangle { x: b.x - min.x, y: b.y - min.y, ..*b };
        frame.fill(&path(local, *r), *c);
    }
    let geom = frame.into_geometry();
    renderer.with_translation(Vector::new(min.x, min.y), |r| r.draw_geometry(geom));
}

pub fn fill(renderer: &mut iced::Renderer, b: Rectangle, radii: impl Into<Radii>, color: Color) {
    fill_many(renderer, &[(b, radii.into(), color)]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outline_stays_inside_and_touches_edges() {
        let b = Rectangle { x: 10.0, y: 20.0, width: 100.0, height: 40.0 };
        let pts = outline(b, 8.0);
        for p in &pts {
            assert!(p.x >= b.x - 0.01 && p.x <= b.x + b.width + 0.01 && p.y >= b.y - 0.01 && p.y <= b.y + b.height + 0.01, "{p:?}");
        }
        assert!(pts.iter().any(|p| (p.y - b.y).abs() < 0.01));
        assert!(pts.iter().any(|p| (p.x - (b.x + b.width)).abs() < 0.01));
    }

    #[test]
    fn squircle_corner_is_fuller_than_circle() {
        // at 45 degrees the superellipse corner reaches further into the corner than a circle of the same extent
        let b = Rectangle { x: 0.0, y: 0.0, width: 100.0, height: 100.0 };
        let r = 20.0;
        let e = r * EXTENT;
        let pts = outline(b, r);
        let mid = pts[STEPS / 2];
        let d_sq = ((mid.x - e).powi(2) + (mid.y - e).powi(2)).sqrt();
        assert!(d_sq > e * 0.99, "superellipse reaches the circle of its extent: {d_sq} vs {e}");
    }

    #[test]
    fn capsule_clamps_and_concentric() {
        let b = Rectangle { x: 0.0, y: 0.0, width: 80.0, height: 20.0 };
        let pts = outline(b, 100.0);
        assert!(pts.iter().all(|p| p.y >= -0.01 && p.y <= 20.01));
        assert_eq!(concentric(16.0, 6.0), 10.0);
        assert_eq!(concentric(4.0, 6.0), 0.0);
    }
}
