//! Uncached geometry that did not change is no damage (MiniceOS patch in `Layer::damage`). Upstream compared only
//! cached items, so a frame with any live geometry (a canvas without a Cache, the glass edges) repainted it, and past a
//! few rectangles the whole window: Minice Monitor's Overview cost 15 % of a core while focused.
use iced_tiny_skia::core::{Rectangle, Size, Transformation};
use iced_tiny_skia::{Layer, Primitive};

fn fill(x: f32) -> Primitive {
    let path = tiny_skia::PathBuilder::from_rect(tiny_skia::Rect::from_xywh(x, 10.0, 40.0, 20.0).unwrap());
    let mut paint = tiny_skia::Paint::default();
    paint.set_color_rgba8(255, 255, 255, 40);
    Primitive::Fill { path, paint, rule: tiny_skia::FillRule::Winding }
}

fn layer(xs: &[f32]) -> Layer {
    let mut l = Layer { bounds: Rectangle::with_size(Size::new(400.0, 300.0)), ..Layer::default() };
    l.draw_primitive_group(xs.iter().map(|&x| fill(x)).collect(), l.bounds, Transformation::IDENTITY);
    l
}

#[test]
fn an_unchanged_group_is_no_damage() {
    assert!(Layer::damage(&layer(&[10.0, 60.0]), &layer(&[10.0, 60.0])).is_empty());
}

#[test]
fn a_changed_group_is_damage() {
    assert!(!Layer::damage(&layer(&[10.0, 60.0]), &layer(&[10.0, 70.0])).is_empty());
}
