//! Many small primitive groups (one per tile: minice-glass's cached glass edges) cost what their pixels cost (MiniceOS
//! patch in `Renderer::draw`): the clip mask is set to a group's bounds only when one of its primitives crosses them.
//! Upstream reset the window-sized mask twice per group, 300 passes a frame for a grid of tiles.
#![cfg(feature = "geometry")]
use iced_tiny_skia::core::renderer::Renderer as _;
use iced_tiny_skia::core::{Color, Font, Pixels, Rectangle, Size, Vector};
use iced_tiny_skia::graphics::Viewport;
use iced_tiny_skia::{Geometry, Primitive, Renderer};
use iced_tiny_skia::graphics::geometry::Renderer as _;

const W: u32 = 2400;
const H: u32 = 1300;

fn shape(w: f32, h: f32) -> Primitive {
    let path = tiny_skia::PathBuilder::from_circle(w / 2.0, h / 2.0, w.min(h) / 2.0).unwrap();
    let mut paint = tiny_skia::Paint::default();
    paint.set_color_rgba8(255, 255, 255, 90);
    Primitive::Fill { path, paint, rule: tiny_skia::FillRule::Winding }
}

/// Tiles at fractional positions, the last column crossing the layer's right edge (x = 1000).
fn tiles() -> Vec<Rectangle> {
    (0..300).map(|i| Rectangle { x: 10.5 + (i % 20) as f32 * 52.3, y: 8.25 + (i / 20) as f32 * 70.0, width: 40.0, height: 40.0 }).collect()
}

fn render(grouped: bool) -> (Vec<u8>, std::time::Duration) {
    let mut r = Renderer::new(Font::DEFAULT, Pixels(16.0));
    let all = Rectangle::with_size(Size::new(W as f32, H as f32));
    r.reset(all);
    r.start_layer(Rectangle { x: 0.0, y: 0.0, width: 1000.0, height: H as f32 });
    if grouped {
        // one group per tile, clipped to the tile, moved into place
        for t in tiles() {
            let g = Geometry::Live { text: vec![], images: vec![], primitives: vec![shape(t.width, t.height)], clip_bounds: Rectangle::with_size(t.size()) };
            r.with_translation(Vector::new(t.x, t.y), |r| r.draw_geometry(g));
        }
    } else {
        // the same shapes as one group (clipped by the layer)
        let prims = tiles().into_iter().map(|t| {
            let Primitive::Fill { path, paint, rule } = shape(t.width, t.height) else { unreachable!() };
            let path = path.transform(tiny_skia::Transform::from_translate(t.x, t.y)).unwrap();
            Primitive::Fill { path, paint, rule }
        });
        r.draw_geometry(Geometry::Live { text: vec![], images: vec![], primitives: prims.collect(), clip_bounds: all });
    }
    r.end_layer();
    let mut buffer = vec![0u8; (W * H * 4) as usize];
    let mut mask = tiny_skia::Mask::new(W, H).expect("mask");
    let mut pixels = tiny_skia::PixmapMut::from_bytes(&mut buffer, W, H).expect("pixmap");
    let t0 = std::time::Instant::now();
    r.draw(&mut pixels, &mut mask, &Viewport::with_physical_size(Size::new(W, H), 1.0), &[all], Color::TRANSPARENT);
    (buffer, t0.elapsed())
}

#[test]
fn a_group_per_tile_paints_what_one_group_paints() {
    let (a, _) = render(true);
    let (b, _) = render(false);
    let differ = a.chunks(4).zip(b.chunks(4)).filter(|(p, q)| p != q).count();
    assert_eq!(differ, 0);
    // the column crossing x = 1000 is cut there
    let at = |x: u32, y: u32| a[((y * W + x) * 4 + 3) as usize];
    assert!(at(990, 28) > 0 && at(1001, 28) == 0);
}

#[test]
fn a_group_per_tile_costs_about_what_one_group_costs() {
    // warm both, then compare the best of three
    let best = |grouped| (0..3).map(|_| render(grouped).1).min().unwrap();
    let (per_tile, one) = (best(true), best(false));
    eprintln!("300 groups {per_tile:?}, one group {one:?}");
    assert!(per_tile < one * 3, "300 groups {per_tile:?} against one group {one:?}");
}
