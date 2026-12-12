//! A quad's shadow is drawn only outside the quad (MiniceOS patch in `engine::ShadowSpec::pixels`), as iced_wgpu's
//! quad shader and a CSS box-shadow draw it: a translucent quad must not show its own shadow through itself.
use iced_tiny_skia::core::renderer::{Quad, Renderer as _};
use iced_tiny_skia::core::{Background, Border, Color, Font, Pixels, Rectangle, Shadow, Size, Vector};
use iced_tiny_skia::graphics::Viewport;
use iced_tiny_skia::Renderer;

const SCALE: f32 = 1.25;
const W: u32 = 200;
const H: u32 = 120;

/// Monitor's selected tab: white 14 % with a white 15 % shadow, here moved 4 px down so it has a visible strip.
fn paint(shadow: Shadow) -> Vec<u8> {
    let all = Rectangle::with_size(Size::new(W as f32 / SCALE, H as f32 / SCALE));
    let mut r = Renderer::new(Font::DEFAULT, Pixels(16.0));
    r.reset(all);
    r.start_layer(all);
    r.fill_quad(
        Quad {
            bounds: Rectangle { x: 20.0, y: 20.0, width: 100.0, height: 40.0 },
            border: Border { radius: 20.0.into(), ..Border::default() },
            shadow,
            snap: false,
        },
        Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.14)),
    );
    r.end_layer();
    let mut buffer = vec![0u8; (W * H * 4) as usize];
    let mut mask = tiny_skia::Mask::new(W, H).expect("mask");
    let mut pixels = tiny_skia::PixmapMut::from_bytes(&mut buffer, W, H).expect("pixmap");
    let full = [all];
    r.draw(&mut pixels, &mut mask, &Viewport::with_physical_size(Size::new(W, H), SCALE), &full, Color::TRANSPARENT);
    buffer
}

fn alpha(buffer: &[u8], x: u32, y: u32) -> u8 {
    buffer[((y * W + x) * 4 + 3) as usize]
}

#[test]
fn a_translucent_quad_does_not_show_its_own_shadow() {
    let shadow = Shadow { color: Color::from_rgba(1.0, 1.0, 1.0, 0.15), offset: Vector::new(0.0, 4.0), blur_radius: 0.0 };
    let with = paint(shadow);
    let without = paint(Shadow::default());
    // the quad's interior (physical 25..150 x 25..75): the same pixels with or without a shadow
    for (x, y) in [(90, 50), (40, 50), (125, 60), (90, 73)] {
        assert!(alpha(&without, x, y) > 0, "{x},{y} is not inside the quad");
        assert_eq!(alpha(&with, x, y), alpha(&without, x, y), "the shadow shows through the quad at {x},{y}");
    }
    // below the quad (its bottom edge is at physical 75, the shadow's at 80): the shadow's strip
    assert!(alpha(&with, 90, 77) > 0 && alpha(&without, 90, 77) == 0, "no shadow below the quad");
}
