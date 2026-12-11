//! A small damage in a big window costs a small repaint (MiniceOS patch in `engine::draw_quad`): a damage pass inside
//! the window body and inside cards fills only the damaged pixels of those quads, and their shadows only where the
//! damage is, and the result is still exactly the full repaint.
use iced_tiny_skia::core::renderer::{Quad, Renderer as _};
use iced_tiny_skia::core::{Background, Border, Color, Degrees, Font, Gradient, Pixels, Rectangle, Shadow, Size, Vector};
use iced_tiny_skia::graphics::Viewport;
use iced_tiny_skia::Renderer;

// the Minice window at 125 %: 1180 x 740 logical
const SCALE: f32 = 1.25;
const W: u32 = 1475;
const H: u32 = 925;

fn viewport() -> Viewport {
    Viewport::with_physical_size(Size::new(W, H), SCALE)
}

/// The window body (translucent, radius 20, 1 px ring), a header sheen gradient, and a grid of cards with shadows,
/// one of them lit at `step`.
fn window(step: u32) -> Renderer {
    let mut r = Renderer::new(Font::DEFAULT, Pixels(16.0));
    let all = Rectangle::with_size(Size::new(W as f32 / SCALE, H as f32 / SCALE));
    r.reset(all);
    let body = Rectangle { x: 0.0, y: 0.0, width: 1180.0, height: 740.0 };
    r.fill_quad(
        Quad { bounds: body, border: Border { radius: 20.0.into(), width: 1.0, color: Color::from_rgba(1.0, 1.0, 1.0, 0.08) }, shadow: Shadow::default(), snap: false },
        Background::Color(Color::from_rgba(0.07, 0.06, 0.12, 0.72)),
    );
    let sheen = Gradient::Linear(iced_tiny_skia::core::gradient::Linear::new(Degrees(160.0)).add_stop(0.0, Color::from_rgba(1.0, 1.0, 1.0, 0.16)).add_stop(0.6, Color::TRANSPARENT));
    r.fill_quad(Quad { bounds: Rectangle { x: 230.0, y: 60.0, width: 930.0, height: 660.0 }, border: Border { radius: 16.0.into(), ..Border::default() }, shadow: Shadow::default(), snap: false }, Background::Gradient(sheen));
    r.start_layer(all);
    for i in 0..8u32 {
        let lit = step % 8 == i;
        let b = Rectangle { x: 250.0 + (i % 4) as f32 * 225.0, y: 90.0 + (i / 4) as f32 * 300.0, width: 205.0, height: 270.0 };
        r.fill_quad(
            Quad {
                bounds: b,
                border: Border { radius: 16.0.into(), width: 1.0, color: Color::from_rgba(1.0, 1.0, 1.0, 0.05) },
                shadow: Shadow { color: Color::from_rgba(0.0, 0.0, 0.0, 0.3), offset: Vector::new(0.0, 2.0), blur_radius: 6.0 },
                snap: false,
            },
            Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.04)),
        );
        // the chart inside the card: what changes from frame to frame
        r.fill_quad(
            Quad { bounds: Rectangle { x: b.x + 20.0, y: b.y + 120.0, width: 165.0, height: 60.0 }, border: Border { radius: 3.0.into(), ..Border::default() }, shadow: Shadow::default(), snap: false },
            Background::Color(if lit { Color::from_rgb(0.37, 0.87, 0.84) } else { Color::from_rgba(1.0, 1.0, 1.0, 0.14) }),
        );
    }
    r.end_layer();
    r
}

fn paint(r: &mut Renderer, buffer: &mut [u8], damage: &[Rectangle]) {
    let mut mask = tiny_skia::Mask::new(W, H).expect("mask");
    let mut pixels = tiny_skia::PixmapMut::from_bytes(buffer, W, H).expect("pixmap");
    r.draw(&mut pixels, &mut mask, &viewport(), damage, Color::TRANSPARENT);
}

fn charts(step: u32) -> Vec<Rectangle> {
    // four charts change per frame (logical px, like iced's damage)
    (0..4u32).map(|k| {
        let i = (step + k) % 8;
        Rectangle { x: 270.0 + (i % 4) as f32 * 225.0, y: 210.0 + (i / 4) as f32 * 300.0, width: 165.0, height: 60.0 }
    }).collect()
}

/// Fails when the interior shortcut covers pixels the full path does not (a damage rectangle near a corner, the ring or
/// a card's edge), or when the shadow's restricted rectangle is offset from the full one.
#[test]
fn small_damage_in_a_big_window_reproduces_the_full_repaint() {
    let full = [Rectangle::with_size(Size::new(W as f32 / SCALE, H as f32 / SCALE))];
    let mut reference = vec![0u8; (W * H * 4) as usize];
    paint(&mut window(0), &mut reference, &full);
    let mut seed = 0x2545_F491u32;
    let mut next = |n: u32| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) % n
    };
    let mut rects = charts(0);
    for _ in 0..40 {
        // anywhere, corners and rims included, at quarter-pixel offsets
        let (x, y) = (next(1150) as f32 + 0.25 * next(4) as f32, next(710) as f32 + 0.25 * next(4) as f32);
        rects.push(Rectangle { x, y, width: 2.0 + next(200) as f32, height: 2.0 + next(120) as f32 });
    }
    rects.push(Rectangle { x: 0.0, y: 0.0, width: 30.0, height: 30.0 });
    // inside the quads but in their rounded corners: the body's, a card's (the rounded part is not interior)
    rects.push(Rectangle { x: 3.0, y: 3.0, width: 8.0, height: 8.0 });
    rects.push(Rectangle { x: 253.0, y: 93.0, width: 6.0, height: 6.0 });
    rects.push(Rectangle { x: 445.5, y: 351.25, width: 6.0, height: 6.0 });
    rects.push(Rectangle { x: 1150.0, y: 700.0, width: 30.0, height: 40.0 });
    for rect in rects {
        let mut buffer = reference.clone();
        paint(&mut window(0), &mut buffer, &[rect]);
        let differing = buffer.chunks_exact(4).zip(reference.chunks_exact(4)).filter(|(p, q)| p != q).count();
        assert_eq!(differing, 0, "repainting {rect:?} changed {differing} px of the painted frame");
    }
}

/// Prints what a frame with four small chart damages costs (`cargo test --release -- --nocapture window_frame_cost`).
#[test]
fn window_frame_cost() {
    let mut buffer = vec![0u8; (W * H * 4) as usize];
    paint(&mut window(0), &mut buffer, &[Rectangle::with_size(Size::new(W as f32 / SCALE, H as f32 / SCALE))]);
    let frames = 30;
    let t = std::time::Instant::now();
    for step in 1..=frames {
        paint(&mut window(step), &mut buffer, &charts(step));
    }
    eprintln!("window_frame_cost: {:.2} ms per frame (4 chart damages, {W}x{H})", t.elapsed().as_secs_f64() * 1000.0 / frames as f64);
}
