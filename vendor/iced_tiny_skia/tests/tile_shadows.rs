//! Tile shadows come from a cache keyed by shape and sub-pixel phase (MiniceOS patch in `engine::draw_quad`): a frame
//! drawn with a warm cache, and a damage pass that cuts through cached shadows, equal a cold full repaint.
use iced_tiny_skia::core::renderer::{Quad, Renderer as _};
use iced_tiny_skia::core::{Background, Border, Color, Font, Pixels, Rectangle, Shadow, Size, Vector};
use iced_tiny_skia::graphics::Viewport;
use iced_tiny_skia::Renderer;

const SCALE: f32 = 1.25;
const W: u32 = 1200;
const H: u32 = 800;

fn tile(i: u32, shift: f32) -> Rectangle {
    Rectangle { x: 14.0 + (i % 10) as f32 * 93.7, y: 14.0 + shift + (i / 10) as f32 * 100.0, width: 64.0, height: 64.0 }
}

/// A grid of 64 px tiles with the glass tile's shadow, at fractional positions (`shift` moves them all), or one of them.
fn grid(r: &mut Renderer, shift: f32, only: Option<u32>) {
    let all = Rectangle::with_size(Size::new(W as f32 / SCALE, H as f32 / SCALE));
    r.reset(all);
    r.start_layer(all);
    for i in (0..60u32).filter(|i| only.is_none_or(|o| o == *i)) {
        let b = tile(i, shift);
        r.fill_quad(
            Quad {
                bounds: b,
                border: Border { radius: 18.0.into(), ..Border::default() },
                shadow: Shadow { color: Color::from_rgba(0.016, 0.02, 0.03, 0.3), offset: Vector::new(0.0, 2.0), blur_radius: 6.0 },
                snap: false,
            },
            Background::Color(Color::from_rgba(0.5, 0.4, 0.9, 0.8)),
        );
    }
    r.end_layer();
}

fn paint(r: &mut Renderer, buffer: &mut [u8], damage: &[Rectangle]) {
    let mut mask = tiny_skia::Mask::new(W, H).expect("mask");
    let mut pixels = tiny_skia::PixmapMut::from_bytes(buffer, W, H).expect("pixmap");
    r.draw(&mut pixels, &mut mask, &Viewport::with_physical_size(Size::new(W, H), SCALE), damage, Color::TRANSPARENT);
}

fn full() -> Vec<Rectangle> {
    vec![Rectangle::with_size(Size::new(W as f32 / SCALE, H as f32 / SCALE))]
}

#[test]
fn a_warm_cache_paints_what_a_cold_one_paints() {
    // the reference: each tile by a renderer of its own (a cache holding that tile's shadow only)
    let mut cold = vec![0u8; (W * H * 4) as usize];
    for i in 0..60 {
        let mut r = Renderer::new(Font::DEFAULT, Pixels(16.0));
        grid(&mut r, 0.3, Some(i));
        let t = tile(i, 0.3);
        paint(&mut r, &mut cold, &[Rectangle { x: t.x - 10.0, y: t.y - 10.0, width: t.width + 20.0, height: t.height + 20.0 }]);
    }
    let mut r = Renderer::new(Font::DEFAULT, Pixels(16.0));
    // the same renderer after other frames (other phases cached), back at the first phase
    let mut warm = vec![0u8; (W * H * 4) as usize];
    for shift in [0.3, 0.7, 1.1, 0.3] {
        grid(&mut r, shift, None);
        warm.fill(0);
        paint(&mut r, &mut warm, &full());
    }
    assert!(cold == warm, "a warm frame differs from the cold one");
    assert!(cold.chunks(4).any(|p| p[3] > 0 && p[3] < 40), "no shadow pixels drawn");
}

#[test]
fn a_damage_pass_through_cached_shadows_equals_the_full_repaint() {
    let mut r = Renderer::new(Font::DEFAULT, Pixels(16.0));
    grid(&mut r, 0.3, None);
    let mut reference = vec![0u8; (W * H * 4) as usize];
    paint(&mut r, &mut reference, &full());
    // the cache is warm now; repaint rectangles that cut shadows at their edges and corners
    let mut buffer = reference.clone();
    let cuts = [
        Rectangle { x: 60.0, y: 70.0, width: 31.0, height: 17.0 },
        Rectangle { x: 100.5, y: 0.0, width: 7.3, height: 640.0 },
        Rectangle { x: 0.0, y: 79.0, width: 960.0, height: 5.5 },
    ];
    paint(&mut r, &mut buffer, &cuts);
    let differ = buffer.chunks(4).zip(reference.chunks(4)).filter(|(a, b)| a != b).count();
    assert_eq!(differ, 0);
}
