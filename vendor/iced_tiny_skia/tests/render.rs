//! Regression tests for the MiniceOS fixes of the vendored renderer: clips, damage extents and damage tracking vs a full
//! repaint. Each test names the fix it guards; the mutation that makes it fail is in its doc comment.
use iced_tiny_skia::core::renderer::{Quad, Renderer as _};
use iced_tiny_skia::core::text::{Alignment, LineHeight, Renderer as _, Shaping, Wrapping};
use iced_tiny_skia::core::{
    alignment, Background, Border, Color, Font, Pixels, Point, Rectangle, Shadow, Size, Text, Transformation, Vector,
};
use iced_tiny_skia::graphics::Viewport;
use iced_tiny_skia::window::compositor::frame_damage;
use iced_tiny_skia::{Layer, Renderer};

const W: u32 = 240;
const H: u32 = 160;
const BG: Color = Color::from_rgb(0.1, 0.1, 0.12);

fn viewport() -> Viewport {
    Viewport::with_physical_size(Size::new(W, H), 1.0)
}

fn renderer() -> Renderer {
    Renderer::new(Font::DEFAULT, Pixels(16.0))
}

fn draw(renderer: &mut Renderer, buffer: &mut [u8], damage: &[Rectangle]) {
    let mut mask = tiny_skia::Mask::new(W, H).expect("mask");
    let mut pixels = tiny_skia::PixmapMut::from_bytes(buffer, W, H).expect("pixmap");
    renderer.draw(&mut pixels, &mut mask, &viewport(), damage, BG);
}

fn blank() -> Vec<u8> {
    vec![0; (W * H * 4) as usize]
}

fn full() -> Vec<Rectangle> {
    vec![Rectangle::with_size(Size::new(W as f32, H as f32))]
}

fn px(buffer: &[u8], x: u32, y: u32) -> [u8; 4] {
    let i = ((y * W + x) * 4) as usize;
    [buffer[i], buffer[i + 1], buffer[i + 2], buffer[i + 3]]
}

/// Pixels that differ from the background colour (the renderer writes BGRA).
fn inked(buffer: &[u8], area: Rectangle) -> usize {
    let bg = [(BG.b * 255.0).round() as u8, (BG.g * 255.0).round() as u8, (BG.r * 255.0).round() as u8, 255];
    let mut n = 0;
    for y in 0..H {
        for x in 0..W {
            if area.contains(Point::new(x as f32 + 0.5, y as f32 + 0.5)) {
                let p = px(buffer, x, y);
                if p.iter().zip(bg).any(|(a, b)| a.abs_diff(b) > 24) {
                    n += 1;
                }
            }
        }
    }
    n
}

fn label(content: &str, bounds: Size) -> Text {
    Text {
        content: content.to_owned(),
        bounds,
        size: Pixels(18.0),
        line_height: LineHeight::default(),
        font: Font::DEFAULT,
        align_x: Alignment::Left,
        align_y: alignment::Vertical::Top,
        shaping: Shaping::Basic,
        wrapping: Wrapping::default(),
    }
}

/// A scrolled container's text is clipped to the container: a clip rectangle given in the scrolled (translated) space
/// must clip where the text appears on screen. Fails when the text's own clip is ignored (the text paints outside it)
/// or applied untranslated (it clips at the wrong place and nothing, or the wrong part, is visible).
#[test]
fn text_is_clipped_to_its_clip_after_a_scroll_translation() {
    let mut r = renderer();
    r.reset(Rectangle::with_size(Size::new(W as f32, H as f32)));
    // content scrolled up by 40: a label laid out at y = 60 shows at y = 20; its container (content space) is 50..80
    r.start_transformation(Transformation::translate(0.0, -40.0));
    r.fill_text(label("WWWWWWWWWWWW", Size::new(200.0, 40.0)), Point::new(10.0, 50.0), Color::WHITE, Rectangle { x: 10.0, y: 60.0, width: 200.0, height: 14.0 });
    r.end_transformation();

    let mut buffer = blank();
    draw(&mut r, &mut buffer, &full());

    // on screen the clip is y = 20..34
    let clip = Rectangle { x: 0.0, y: 20.0, width: W as f32, height: 14.0 };
    let outside_above = Rectangle { x: 0.0, y: 0.0, width: W as f32, height: 20.0 };
    let outside_below = Rectangle { x: 0.0, y: 34.0, width: W as f32, height: H as f32 - 34.0 };
    assert!(inked(&buffer, clip) > 20, "the text must show inside its clip");
    assert_eq!(inked(&buffer, outside_above), 0, "ink above the clip");
    assert_eq!(inked(&buffer, outside_below), 0, "ink below the clip: the text escaped its container");
}

/// A paragraph laid out with less height than its wrapped lines need still draws those lines. The damage of the
/// paragraph must cover them (upstream used `min_bounds`, so changing such a label left the extra line half erased).
#[test]
fn text_damage_covers_the_lines_past_the_layout_box() {
    use iced_tiny_skia::core::text::Paragraph as _;
    let paragraph = iced_tiny_skia::graphics::text::Paragraph::with_text(core_text("one two three four five six seven", Size::new(60.0, 20.0)));
    let clip = Rectangle { x: 0.0, y: 0.0, width: 200.0, height: 200.0 };
    let make = |with: bool| {
        let mut l = Layer { bounds: Rectangle::with_size(Size::new(W as f32, H as f32)), ..Layer::default() };
        if with {
            l.draw_paragraph(&paragraph, Point::new(10.0, 10.0), Color::WHITE, clip, Transformation::IDENTITY);
        }
        l
    };
    let damage = Layer::damage(&make(false), &make(true));
    let drawn: Vec<Rectangle> = {
        // what really gets painted: render and take the ink rows
        let mut r = renderer();
        r.reset(Rectangle::with_size(Size::new(W as f32, H as f32)));
        r.fill_paragraph(&paragraph, Point::new(10.0, 10.0), Color::WHITE, clip);
        let mut buffer = blank();
        draw(&mut r, &mut buffer, &full());
        let last_row = (0..H).filter(|&y| inked(&buffer, Rectangle { x: 0.0, y: y as f32, width: W as f32, height: 1.0 }) > 0).max().unwrap();
        vec![Rectangle { x: 10.0, y: last_row as f32, width: 1.0, height: 1.0 }]
    };
    let covered = |p: Point| damage.iter().any(|d| d.contains(p));
    assert!(
        covered(Point::new(drawn[0].x + 0.5, drawn[0].y + 0.5)),
        "the last painted row y={} is outside the damage {damage:?}",
        drawn[0].y
    );
}

fn core_text(content: &str, bounds: Size) -> iced_tiny_skia::core::text::Text<&str, Font> {
    iced_tiny_skia::core::text::Text {
        content,
        bounds,
        size: Pixels(16.0),
        line_height: LineHeight::default(),
        font: Font::DEFAULT,
        align_x: Alignment::Left,
        align_y: alignment::Vertical::Top,
        shaping: Shaping::Basic,
        wrapping: Wrapping::default(),
    }
}

/// A frame drawn with damage tracking (the previous frame's pixels kept, only the damage repainted) equals a full
/// repaint, with a translucent rounded shadowed popover above content that changes underneath and around it. Fails
/// when upper layers are not repainted inside lower-layer damage (holes in the popover), when a damage rectangle blends an
/// anti-aliased edge a second time, or when a quad skips the clip mask and so rounds differently inside a damage edge.
fn scene(step: u32) -> Renderer {
    let mut r = renderer();
    r.reset(Rectangle::with_size(Size::new(W as f32, H as f32)));
    // base layer: one tile at a time changes colour, the ones under the popover's edge among them, so the damage
    // rectangle cuts through the popover's rounded corners and its shadow
    for i in 0..6u32 {
        let on = step % 6 == i;
        r.fill_quad(
            Quad { bounds: Rectangle { x: 10.0 + i as f32 * 36.0, y: 30.0, width: 30.0, height: 70.0 }, border: Border { radius: 6.0.into(), ..Border::default() }, shadow: Shadow::default(), snap: false },
            Background::Color(if on { Color::from_rgb(0.9, 0.3, 0.2) } else { Color::from_rgb(0.2, 0.5, 0.9) }),
        );
    }
    r.fill_text(label(&format!("{} items", step * 13), Size::new(120.0, 24.0)), Point::new(8.0, 4.0), Color::WHITE, Rectangle::with_size(Size::new(W as f32, 30.0)));
    // the popover is its own layer above
    r.start_layer(Rectangle::with_size(Size::new(W as f32, H as f32)));
    r.fill_quad(
        Quad {
            bounds: Rectangle { x: 52.5, y: 52.25, width: 120.5, height: 60.0 },
            border: Border { radius: 12.0.into(), width: 1.0, color: Color::from_rgba(1.0, 1.0, 1.0, 0.3) },
            shadow: Shadow { color: Color::from_rgba(0.0, 0.0, 0.0, 0.5), offset: Vector::new(0.0, 6.0), blur_radius: 12.0 },
            snap: false,
        },
        Background::Color(Color::from_rgba(0.15, 0.15, 0.2, 0.8)),
    );
    r.fill_text(label("Copying", Size::new(100.0, 24.0)), Point::new(64.0, 60.0), Color::WHITE, Rectangle { x: 52.0, y: 52.0, width: 122.0, height: 60.0 });
    r.end_layer();
    r
}

fn tracked_equals_full(frames: u32) {
    let mut a = blank();
    let mut b = blank();
    let mut previous: Option<Vec<Layer>> = None;
    for step in 0..frames {
        let mut tracked = scene(step);
        let layers = tracked.layers().to_vec();
        let damage = match &previous {
            Some(p) => frame_damage(p, &layers, &viewport()),
            None => full(),
        };
        if !damage.is_empty() {
            draw(&mut tracked, &mut a, &damage);
        }
        previous = Some(layers);

        let mut reference = scene(step);
        draw(&mut reference, &mut b, &full());
        let differing = a.chunks_exact(4).zip(b.chunks_exact(4)).filter(|(p, q)| p != q).count();
        assert_eq!(differing, 0, "frame {step}: a damage-tracked frame differs from a full repaint in {differing} px (damage {damage:?})");
    }
}

#[test]
fn damage_tracked_frames_equal_full_repaints_with_a_popover_above_changing_content() {
    tracked_equals_full(9);
}

/// Repainting ANY rectangle of an already painted frame reproduces the frame exactly: the clear, the layers above the
/// damage (the popover over the changed tile), the anti-aliased rims of rounded quads and the shadow all land on the
/// same pixels as in the full paint. Fails when a quad skips the clip mask because it lies inside the clip (its rim then
/// blends one level differently from the masked repaint), when a layer above is not repainted in the damage, or when a
/// damage rectangle blends a shadow or rim a second time.
#[test]
fn repainting_any_rectangle_reproduces_the_frame() {
    let mut reference = blank();
    draw(&mut scene(0), &mut reference, &full());
    let mut seed = 0x9E37_79B9u32;
    let mut next = |n: u32| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) % n
    };
    for round in 0..60 {
        let (x, y) = (next(W - 20) as f32, next(H - 20) as f32);
        let rect = Rectangle { x: x + 0.25 * next(4) as f32, y: y + 0.25 * next(4) as f32, width: 10.0 + next(W - x as u32 - 10) as f32, height: 10.0 + next(H - y as u32 - 10) as f32 };
        let mut buffer = reference.clone();
        draw(&mut scene(0), &mut buffer, &[rect]);
        let differing = buffer.chunks_exact(4).zip(reference.chunks_exact(4)).filter(|(p, q)| p != q).count();
        assert_eq!(differing, 0, "round {round}: repainting {rect:?} changed {differing} px of the painted frame");
    }
}

/// Fix: an image's `border_radius` rounds it (a thumbnail fills a rounded tile). Upstream blitted a rectangle, so the
/// tile's corners showed the picture's square corners. Mutation: pass `None` for `rounded` in `engine.rs` draw_image.
#[cfg(feature = "image")]
#[test]
fn a_rounded_image_keeps_its_corners() {
    use iced_tiny_skia::core::image::{FilterMethod, Handle, Image, Renderer as _};
    use iced_tiny_skia::core::Radians;
    let red: Vec<u8> = [255u8, 0, 0, 255].repeat(16);
    let handle = Handle::from_rgba(4, 4, red);
    let paint = |radius: f32| {
        let mut r = renderer();
        let bounds = Rectangle { x: 20.0, y: 20.0, width: 80.0, height: 80.0 };
        let img = Image { handle: handle.clone(), filter_method: FilterMethod::Linear, rotation: Radians(0.0), border_radius: radius.into(), opacity: 1.0, snap: true };
        r.draw_image(img, bounds, bounds);
        let mut buf = blank();
        draw(&mut r, &mut buf, &full());
        buf
    };
    let is_red = |p: [u8; 4]| p[2] > 200 && p[1] < 40 && p[0] < 40; // BGRA
    let round = paint(24.0);
    assert!(!is_red(px(&round, 21, 21)), "the corner stays background: {:?}", px(&round, 21, 21));
    assert!(!is_red(px(&round, 98, 98)));
    assert!(is_red(px(&round, 60, 60)) && is_red(px(&round, 60, 21)) && is_red(px(&round, 21, 60)), "edges and middle are the picture");
    let square = paint(0.0);
    assert!(is_red(px(&square, 21, 21)) && is_red(px(&square, 98, 98)), "no radius: square as before");
}
