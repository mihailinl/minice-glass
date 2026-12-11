use crate::core::Rectangle;

#[derive(Debug, Clone, PartialEq)]
pub enum Primitive {
    /// A path filled with some paint.
    Fill {
        /// The path to fill.
        path: tiny_skia::Path,
        /// The paint to use.
        paint: tiny_skia::Paint<'static>,
        /// The fill rule to follow.
        rule: tiny_skia::FillRule,
    },
    /// A path stroked with some paint.
    Stroke {
        /// The path to stroke.
        path: tiny_skia::Path,
        /// The paint to use.
        paint: tiny_skia::Paint<'static>,
        /// The stroke settings.
        stroke: tiny_skia::Stroke,
    },
}

impl Primitive {
    /// Returns the visible bounds of the [`Primitive`].
    pub fn visible_bounds(&self) -> Rectangle {
        // MiniceOS patch: include what the paint covers beyond the path's own bounds (stroke width, joins, and the
        // anti-aliased 1 px rim); upstream damage missed it and left trails of moving shapes.
        let (bounds, pad) = match self {
            Primitive::Fill { path, .. } => (path.bounds(), 1.0),
            Primitive::Stroke { path, stroke, .. } => (path.bounds(), stroke.width * stroke.miter_limit.max(1.0) / 2.0 + 1.0),
        };

        Rectangle {
            x: bounds.x() - pad,
            y: bounds.y() - pad,
            width: bounds.width() + 2.0 * pad,
            height: bounds.height() + 2.0 * pad,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visible_bounds_cover_the_stroke_and_the_antialiased_rim() {
        let path = tiny_skia::PathBuilder::from_rect(tiny_skia::Rect::from_xywh(10.0, 10.0, 20.0, 20.0).unwrap());
        let paint = tiny_skia::Paint::default();
        let fill = Primitive::Fill { path: path.clone(), paint: paint.clone(), rule: tiny_skia::FillRule::Winding };
        let b = fill.visible_bounds();
        assert!(b.x <= 9.0 && b.width >= 22.0);
        let stroke = Primitive::Stroke { path, paint, stroke: tiny_skia::Stroke { width: 6.0, ..Default::default() } };
        let b = stroke.visible_bounds();
        assert!(b.x <= 7.0 && b.y <= 7.0 && b.x + b.width >= 33.0, "{b:?}");
    }
}
