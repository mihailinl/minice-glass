use crate::Primitive;
use crate::core::renderer::Quad;
use crate::core::{
    Background, Color, Gradient, Rectangle, Size, Transformation, Vector,
};
use crate::graphics::{Image, Text};
use crate::text;

#[derive(Debug)]
pub struct Engine {
    text_pipeline: text::Pipeline,
    shadows: ShadowCache,

    #[cfg(feature = "image")]
    pub(crate) raster_pipeline: crate::raster::Pipeline,
    #[cfg(feature = "svg")]
    pub(crate) vector_pipeline: crate::vector::Pipeline,
}

/// Everything a quad paints: its bounds, plus its shadow when it has one (the rectangle `draw_quad` fills below).
pub(crate) fn shadow_extent(quad: &Quad) -> Rectangle {
    let bounds = quad.bounds;
    let s = quad.shadow;
    if s.color.a <= 0.0 {
        return bounds;
    }
    let shadow = Rectangle {
        x: bounds.x + s.offset.x - s.blur_radius,
        y: bounds.y + s.offset.y - s.blur_radius,
        width: bounds.width + s.blur_radius * 2.0,
        height: bounds.height + s.blur_radius * 2.0,
    };
    bounds.union(&shadow)
}

/// MiniceOS patch: the clip rounded out to whole pixels and grown by one more (physical `l, t, r, b`), when that lies
/// inside the quad's plain interior: the bounds less the largest corner radius and the border, less one pixel. Every
/// pixel the clip mask lets through is then fully inside the quad.
pub(crate) fn interior_rect(bounds: Rectangle, radii: &[f32; 4], border_width: f32, scale: f32, clip: Rectangle) -> Option<(f32, f32, f32, f32)> {
    let inset = (radii.iter().fold(0.0f32, |a, &r| a.max(r)) + border_width) * scale + 1.0;
    let (l, t) = (clip.x.floor() - 1.0, clip.y.floor() - 1.0);
    let (r, b) = ((clip.x + clip.width).ceil() + 1.0, (clip.y + clip.height).ceil() + 1.0);
    let inside = l >= bounds.x + inset && t >= bounds.y + inset && r <= bounds.x + bounds.width - inset && b <= bounds.y + bounds.height - inset;
    inside.then_some((l, t, r, b))
}

impl Engine {
    pub fn new() -> Self {
        Self {
            text_pipeline: text::Pipeline::new(),
            shadows: ShadowCache::default(),
            #[cfg(feature = "image")]
            raster_pipeline: crate::raster::Pipeline::new(),
            #[cfg(feature = "svg")]
            vector_pipeline: crate::vector::Pipeline::new(),
        }
    }

    pub fn draw_quad(
        &mut self,
        quad: &Quad,
        background: &Background,
        transformation: Transformation,
        pixels: &mut tiny_skia::PixmapMut<'_>,
        clip_mask: &mut tiny_skia::Mask,
        clip_bounds: Rectangle,
    ) {
        let physical_bounds = quad.bounds * transformation;
        // MiniceOS patch: what the quad paints includes its shadow. Upstream culled and decided on clipping by the
        // bounds alone, and blended the shadow without the clip mask: a damage rectangle that cut through a shadow
        // cleared only part of it, yet the whole shadow was blended again (a dark tick that grew with every repaint),
        // and a rectangle that touched only the shadow's fringe skipped the quad and left a hole.
        let physical_extent = shadow_extent(quad) * transformation;

        if !clip_bounds.intersects(&physical_extent) {
            return;
        }

        // MiniceOS patch: always through the clip mask, even when the quad lies inside the clip. The anti-aliased
        // edge of a quad blends to a value that differs by one level with and without a mask; the mask is needed
        // exactly when a damage rectangle cuts through the quad, so skipping it for whole quads made a damage-tracked
        // frame differ from a full repaint on every rounded corner (and the difference compounds on repaints).
        let clip_mask = Some(clip_mask as &_);

        let transform = into_transform(transformation);

        // Make sure the border radius is not larger than the bounds
        let border_width = quad
            .border
            .width
            .min(quad.bounds.width / 2.0)
            .min(quad.bounds.height / 2.0);

        let mut fill_border_radius = <[f32; 4]>::from(quad.border.radius);

        for radius in &mut fill_border_radius {
            *radius = (*radius)
                .min(quad.bounds.width / 2.0)
                .min(quad.bounds.height / 2.0);
        }

        let path = rounded_rectangle(quad.bounds, fill_border_radius);

        let shadow = quad.shadow;

        if shadow.color.a > 0.0 {
            let (spec, sx, sy) = ShadowSpec::of(quad, fill_border_radius, transformation);
            let (sw, sh) = (spec.w, spec.h);
            // the part of the shadow inside the clip
            let (x, y, width, height) = {
                let x0 = sx.max(clip_bounds.x.floor().max(0.0) as u32);
                let y0 = sy.max(clip_bounds.y.floor().max(0.0) as u32);
                let x1 = (sx + sw).min((clip_bounds.x + clip_bounds.width).ceil().max(0.0) as u32);
                let y1 = (sy + sh).min((clip_bounds.y + clip_bounds.height).ceil().max(0.0) as u32);
                (x0, y0, x1.saturating_sub(x0), y1.saturating_sub(y0))
            };
            // MiniceOS patch: the same shape at the same sub-pixel phase is the same pixmap (`ShadowSpec`): a grid of
            // tiles computes one per column phase instead of an SDF per pixel per tile per frame (27 % of a scroll
            // frame). A big shadow is never cached and is computed only inside the clip (upstream evaluated it whole
            // on every damage pass that touched it).
            let part = if width == 0 || height == 0 {
                None
            } else if let Some(whole) = self.shadows.get(&spec) {
                if (x, y, width, height) == (sx, sy, sw, sh) {
                    Some(std::borrow::Cow::Borrowed(whole))
                } else {
                    tiny_skia::IntRect::from_xywh((x - sx) as i32, (y - sy) as i32, width, height)
                        .and_then(|r| whole.clone_rect(r))
                        .map(std::borrow::Cow::Owned)
                }
            } else {
                spec.pixels(x - sx, y - sy, width, height).map(std::borrow::Cow::Owned)
            };

            if let Some(pixmap) = part {
                pixels.draw_pixmap(
                    x as i32,
                    y as i32,
                    tiny_skia::Pixmap::as_ref(&pixmap),
                    &tiny_skia::PixmapPaint::default(),
                    tiny_skia::Transform::default(),
                    clip_mask,
                );
            }
        }

        // MiniceOS patch: a clip that lies in the quad's plain interior (clear of the rounded corners and the border)
        // is filled as a rectangle: every pixel the mask lets through is fully covered by the quad either way, so the
        // result is the same, but a small damage inside a window-sized quad no longer rasterises the whole quad.
        let interior = interior_rect(physical_bounds, &fill_border_radius, border_width, transformation.scale_factor(), clip_bounds);
        let paint = tiny_skia::Paint {
                shader: match background {
                    Background::Color(color) => {
                        tiny_skia::Shader::SolidColor(into_color(*color))
                    }
                    Background::Gradient(Gradient::Linear(linear)) => {
                        let (start, end) =
                            linear.angle.to_distance(&quad.bounds);

                        let stops: Vec<tiny_skia::GradientStop> = linear
                            .stops
                            .into_iter()
                            .flatten()
                            .map(|stop| {
                                tiny_skia::GradientStop::new(
                                    stop.offset,
                                    tiny_skia::Color::from_rgba(
                                        stop.color.b,
                                        stop.color.g,
                                        stop.color.r,
                                        stop.color.a,
                                    )
                                    .expect("Create color"),
                                )
                            })
                            .collect();

                        tiny_skia::LinearGradient::new(
                            tiny_skia::Point {
                                x: start.x,
                                y: start.y,
                            },
                            tiny_skia::Point { x: end.x, y: end.y },
                            if stops.is_empty() {
                                vec![tiny_skia::GradientStop::new(
                                    0.0,
                                    tiny_skia::Color::BLACK,
                                )]
                            } else {
                                stops
                            },
                            tiny_skia::SpreadMode::Pad,
                            tiny_skia::Transform::identity(),
                        )
                        .expect("Create linear gradient")
                    }
                },
                anti_alias: true,
                ..tiny_skia::Paint::default()
            };
        if let Some(rect) = interior {
            let scale = transformation.scale_factor();
            if let Some(r) = tiny_skia::Rect::from_ltrb(rect.0 / scale, rect.1 / scale, rect.2 / scale, rect.3 / scale) {
                pixels.fill_rect(r, &paint, transform, clip_mask);
            }
            // the border lies outside the interior
            return;
        }
        pixels.fill_path(
            &path,
            &paint,
            tiny_skia::FillRule::EvenOdd,
            transform,
            clip_mask,
        );

        if border_width > 0.0 {
            // Border path is offset by half the border width
            let border_bounds = Rectangle {
                x: quad.bounds.x + border_width / 2.0,
                y: quad.bounds.y + border_width / 2.0,
                width: quad.bounds.width - border_width,
                height: quad.bounds.height - border_width,
            };

            // Make sure the border radius is correct
            let mut border_radius = <[f32; 4]>::from(quad.border.radius);
            let mut is_simple_border = true;

            for radius in &mut border_radius {
                *radius = if *radius == 0.0 {
                    // Path should handle this fine
                    0.0
                } else if *radius > border_width / 2.0 {
                    *radius - border_width / 2.0
                } else {
                    is_simple_border = false;
                    0.0
                }
                .min(border_bounds.width / 2.0)
                .min(border_bounds.height / 2.0);
            }

            // Stroking a path works well in this case
            if is_simple_border {
                let border_path =
                    rounded_rectangle(border_bounds, border_radius);

                pixels.stroke_path(
                    &border_path,
                    &tiny_skia::Paint {
                        shader: tiny_skia::Shader::SolidColor(into_color(
                            quad.border.color,
                        )),
                        anti_alias: true,
                        ..tiny_skia::Paint::default()
                    },
                    &tiny_skia::Stroke {
                        width: border_width,
                        ..tiny_skia::Stroke::default()
                    },
                    transform,
                    clip_mask,
                );
            } else {
                // Draw corners that have too small border radii as having no border radius,
                // but mask them with the rounded rectangle with the correct border radius.
                let mut temp_pixmap = tiny_skia::Pixmap::new(
                    quad.bounds.width as u32,
                    quad.bounds.height as u32,
                )
                .unwrap();

                let mut quad_mask = tiny_skia::Mask::new(
                    quad.bounds.width as u32,
                    quad.bounds.height as u32,
                )
                .unwrap();

                let zero_bounds = Rectangle {
                    x: 0.0,
                    y: 0.0,
                    width: quad.bounds.width,
                    height: quad.bounds.height,
                };
                let path = rounded_rectangle(zero_bounds, fill_border_radius);

                quad_mask.fill_path(
                    &path,
                    tiny_skia::FillRule::EvenOdd,
                    true,
                    transform,
                );
                let path_bounds = Rectangle {
                    x: border_width / 2.0,
                    y: border_width / 2.0,
                    width: quad.bounds.width - border_width,
                    height: quad.bounds.height - border_width,
                };

                let border_radius_path =
                    rounded_rectangle(path_bounds, border_radius);

                temp_pixmap.stroke_path(
                    &border_radius_path,
                    &tiny_skia::Paint {
                        shader: tiny_skia::Shader::SolidColor(into_color(
                            quad.border.color,
                        )),
                        anti_alias: true,
                        ..tiny_skia::Paint::default()
                    },
                    &tiny_skia::Stroke {
                        width: border_width,
                        ..tiny_skia::Stroke::default()
                    },
                    transform,
                    Some(&quad_mask),
                );

                pixels.draw_pixmap(
                    quad.bounds.x as i32,
                    quad.bounds.y as i32,
                    temp_pixmap.as_ref(),
                    &tiny_skia::PixmapPaint::default(),
                    transform,
                    clip_mask,
                );
            }
        }
    }

    pub fn draw_text(
        &mut self,
        text: &Text,
        transformation: Transformation,
        pixels: &mut tiny_skia::PixmapMut<'_>,
        clip_mask: &mut tiny_skia::Mask,
        clip_bounds: Rectangle,
    ) {
        match text {
            Text::Paragraph {
                paragraph,
                position,
                color,
                clip_bounds: local_clip_bounds,
                transformation: local_transformation,
            } => {
                let transformation = transformation * *local_transformation;
                let Some(clip_bounds) = clip_bounds
                    .intersection(&(*local_clip_bounds * transformation))
                else {
                    return;
                };

                let physical_bounds =
                    Rectangle::new(*position, crate::text::paragraph_extent(paragraph))
                        * transformation;

                if !clip_bounds.intersects(&physical_bounds) {
                    return;
                }

                let clip_mask = match physical_bounds.is_within(&clip_bounds) {
                    true => None,
                    false => {
                        adjust_clip_mask(clip_mask, clip_bounds);
                        Some(clip_mask as &_)
                    }
                };

                self.text_pipeline.draw_paragraph(
                    paragraph,
                    *position,
                    *color,
                    pixels,
                    clip_mask,
                    transformation,
                );
            }
            Text::Editor {
                editor,
                position,
                color,
                clip_bounds: local_clip_bounds,
                transformation: local_transformation,
            } => {
                let transformation = transformation * *local_transformation;
                let Some(clip_bounds) = clip_bounds
                    .intersection(&(*local_clip_bounds * transformation))
                else {
                    return;
                };

                let physical_bounds =
                    Rectangle::new(*position, crate::text::editor_extent(editor))
                        * transformation;

                if !clip_bounds.intersects(&physical_bounds) {
                    return;
                }

                let clip_mask = match physical_bounds.is_within(&clip_bounds) {
                    true => None,
                    false => {
                        adjust_clip_mask(clip_mask, clip_bounds);
                        Some(clip_mask as &_)
                    }
                };

                self.text_pipeline.draw_editor(
                    editor,
                    *position,
                    *color,
                    pixels,
                    clip_mask,
                    transformation,
                );
            }
            Text::Cached {
                content,
                bounds,
                color,
                size,
                line_height,
                font,
                align_x,
                align_y,
                shaping,
                clip_bounds: local_clip_bounds,
            } => {
                // MiniceOS patch: the text's own clip (a clipping container, a scrollable's viewport) is part of the
                // clip. Upstream only used it to cull and masked with the layer/damage rectangle alone, so text
                // overflowed its container.
                let Some(clip_bounds) = clip_bounds
                    .intersection(&(*local_clip_bounds * transformation))
                else {
                    return;
                };

                // The layout box is not what is painted (alignment, a wrapped line past the box).
                let painted = crate::text::cached_extent(
                    *bounds,
                    *align_x,
                    *align_y,
                    f32::from(*line_height),
                ) * transformation;
                let clip_mask = mask_for(clip_mask, clip_bounds, painted);

                self.text_pipeline.draw_cached(
                    content,
                    *bounds,
                    *color,
                    *size,
                    *line_height,
                    *font,
                    *align_x,
                    *align_y,
                    *shaping,
                    pixels,
                    clip_mask,
                    transformation,
                );
            }
            Text::Raw {
                raw,
                transformation: local_transformation,
            } => {
                let Some(buffer) = raw.buffer.upgrade() else {
                    return;
                };

                let transformation = transformation * *local_transformation;
                let (width, height) = buffer.size();

                let physical_bounds = Rectangle::new(
                    raw.position,
                    Size::new(
                        width.unwrap_or(clip_bounds.width),
                        height.unwrap_or(clip_bounds.height),
                    ),
                ) * transformation;

                if !clip_bounds.intersects(&physical_bounds) {
                    return;
                }

                let clip_mask = mask_for(clip_mask, clip_bounds, physical_bounds);

                self.text_pipeline.draw_raw(
                    &buffer,
                    raw.position,
                    raw.color,
                    pixels,
                    clip_mask,
                    transformation,
                );
            }
        }
    }

    pub fn draw_primitive(
        &mut self,
        primitive: &Primitive,
        transformation: Transformation,
        pixels: &mut tiny_skia::PixmapMut<'_>,
        clip_mask: &mut tiny_skia::Mask,
        clip_bounds: Rectangle,
    ) {
        match primitive {
            Primitive::Fill { path, paint, rule } => {
                let physical_bounds = painted_bounds(primitive, transformation);

                if !clip_bounds.intersects(&physical_bounds) {
                    return;
                }

                let clip_mask = (!physical_bounds.is_within(&clip_bounds))
                    .then_some(clip_mask as &_);

                pixels.fill_path(
                    path,
                    paint,
                    *rule,
                    into_transform(transformation),
                    clip_mask,
                );
            }
            Primitive::Stroke {
                path,
                paint,
                stroke,
            } => {
                let physical_bounds = painted_bounds(primitive, transformation);

                if !clip_bounds.intersects(&physical_bounds) {
                    return;
                }

                let clip_mask = (!physical_bounds.is_within(&clip_bounds))
                    .then_some(clip_mask as &_);

                pixels.stroke_path(
                    path,
                    paint,
                    stroke,
                    into_transform(transformation),
                    clip_mask,
                );
            }
        }
    }

    pub fn draw_image(
        &mut self,
        image: &Image,
        _transformation: Transformation,
        _pixels: &mut tiny_skia::PixmapMut<'_>,
        _clip_mask: &mut tiny_skia::Mask,
        _clip_bounds: Rectangle,
    ) {
        match image {
            #[cfg(feature = "image")]
            Image::Raster {
                image,
                bounds,
                clip_bounds: local_clip_bounds,
            } => {
                let physical_bounds = *bounds * _transformation;

                // MiniceOS patch: the image's own clip (a widget that crops its content) is part of the clip.
                let Some(clip) = _clip_bounds
                    .intersection(&(*local_clip_bounds * _transformation))
                else {
                    return;
                };

                if !clip.intersects(&physical_bounds) {
                    return;
                }

                let clip_mask = mask_for(_clip_mask, clip, physical_bounds);

                let center = physical_bounds.center();
                let radians = f32::from(image.rotation);

                let transform = into_transform(_transformation).post_rotate_at(
                    radians.to_degrees(),
                    center.x,
                    center.y,
                );

                // MiniceOS patch: a rounded image (a thumbnail filling a rounded tile) keeps its corners.
                let mut radii = <[f32; 4]>::from(image.border_radius);
                for r in &mut radii {
                    *r = r.max(0.0).min(bounds.width / 2.0).min(bounds.height / 2.0);
                }
                let rounded = radii.iter().any(|r| *r > 0.0).then(|| rounded_rectangle(*bounds, radii));

                self.raster_pipeline.draw(
                    &image.handle,
                    image.filter_method,
                    *bounds,
                    image.opacity,
                    rounded.as_ref(),
                    _pixels,
                    transform,
                    clip_mask,
                );
            }
            #[cfg(feature = "svg")]
            Image::Vector {
                svg,
                bounds,
                clip_bounds: local_clip_bounds,
            } => {
                let physical_bounds = *bounds * _transformation;

                // MiniceOS patch: the image's own clip (a widget that crops its content) is part of the clip.
                let Some(clip) = _clip_bounds
                    .intersection(&(*local_clip_bounds * _transformation))
                else {
                    return;
                };

                if !clip.intersects(&physical_bounds) {
                    return;
                }

                let clip_mask = mask_for(_clip_mask, clip, physical_bounds);

                let center = physical_bounds.center();
                let radians = f32::from(svg.rotation);

                let transform = into_transform(_transformation).post_rotate_at(
                    radians.to_degrees(),
                    center.x,
                    center.y,
                );

                self.vector_pipeline.draw(
                    &svg.handle,
                    svg.color,
                    *bounds,
                    svg.opacity,
                    _pixels,
                    transform,
                    clip_mask,
                );
            }
            #[cfg(not(feature = "image"))]
            Image::Raster { .. } => {
                log::warn!(
                    "Unsupported primitive in `iced_tiny_skia`: {image:?}",
                );
            }
            #[cfg(not(feature = "svg"))]
            Image::Vector { .. } => {
                log::warn!(
                    "Unsupported primitive in `iced_tiny_skia`: {image:?}",
                );
            }
        }
    }

    pub fn trim(&mut self) {
        self.text_pipeline.trim_cache();

        #[cfg(feature = "image")]
        self.raster_pipeline.trim_cache();

        #[cfg(feature = "svg")]
        self.vector_pipeline.trim_cache();
    }
}

pub fn into_color(color: Color) -> tiny_skia::Color {
    tiny_skia::Color::from_rgba(color.b, color.g, color.r, color.a)
        .expect("Convert color from iced to tiny_skia")
}

fn into_transform(transformation: Transformation) -> tiny_skia::Transform {
    let translation = transformation.translation();

    tiny_skia::Transform {
        sx: transformation.scale_factor(),
        kx: 0.0,
        ky: 0.0,
        sy: transformation.scale_factor(),
        tx: translation.x,
        ty: translation.y,
    }
}

fn rounded_rectangle(
    bounds: Rectangle,
    border_radius: [f32; 4],
) -> tiny_skia::Path {
    let [top_left, top_right, bottom_right, bottom_left] = border_radius;

    if top_left == 0.0
        && top_right == 0.0
        && bottom_right == 0.0
        && bottom_left == 0.0
    {
        return tiny_skia::PathBuilder::from_rect(
            tiny_skia::Rect::from_xywh(
                bounds.x,
                bounds.y,
                bounds.width,
                bounds.height,
            )
            .expect("Build quad rectangle"),
        );
    }

    if top_left == top_right
        && top_left == bottom_right
        && top_left == bottom_left
        && top_left == bounds.width / 2.0
        && top_left == bounds.height / 2.0
    {
        return tiny_skia::PathBuilder::from_circle(
            bounds.x + bounds.width / 2.0,
            bounds.y + bounds.height / 2.0,
            top_left,
        )
        .expect("Build circle path");
    }

    let mut builder = tiny_skia::PathBuilder::new();

    builder.move_to(bounds.x + top_left, bounds.y);
    builder.line_to(bounds.x + bounds.width - top_right, bounds.y);

    if top_right > 0.0 {
        arc_to(
            &mut builder,
            bounds.x + bounds.width - top_right,
            bounds.y,
            bounds.x + bounds.width,
            bounds.y + top_right,
            top_right,
        );
    }

    maybe_line_to(
        &mut builder,
        bounds.x + bounds.width,
        bounds.y + bounds.height - bottom_right,
    );

    if bottom_right > 0.0 {
        arc_to(
            &mut builder,
            bounds.x + bounds.width,
            bounds.y + bounds.height - bottom_right,
            bounds.x + bounds.width - bottom_right,
            bounds.y + bounds.height,
            bottom_right,
        );
    }

    maybe_line_to(
        &mut builder,
        bounds.x + bottom_left,
        bounds.y + bounds.height,
    );

    if bottom_left > 0.0 {
        arc_to(
            &mut builder,
            bounds.x + bottom_left,
            bounds.y + bounds.height,
            bounds.x,
            bounds.y + bounds.height - bottom_left,
            bottom_left,
        );
    }

    maybe_line_to(&mut builder, bounds.x, bounds.y + top_left);

    if top_left > 0.0 {
        arc_to(
            &mut builder,
            bounds.x,
            bounds.y + top_left,
            bounds.x + top_left,
            bounds.y,
            top_left,
        );
    }

    builder.finish().expect("Build rounded rectangle path")
}

fn maybe_line_to(path: &mut tiny_skia::PathBuilder, x: f32, y: f32) {
    if path.last_point() != Some(tiny_skia::Point { x, y }) {
        path.line_to(x, y);
    }
}

fn arc_to(
    path: &mut tiny_skia::PathBuilder,
    x_from: f32,
    y_from: f32,
    x_to: f32,
    y_to: f32,
    radius: f32,
) {
    let svg_arc = kurbo::SvgArc {
        from: kurbo::Point::new(f64::from(x_from), f64::from(y_from)),
        to: kurbo::Point::new(f64::from(x_to), f64::from(y_to)),
        radii: kurbo::Vec2::new(f64::from(radius), f64::from(radius)),
        x_rotation: 0.0,
        large_arc: false,
        sweep: true,
    };

    match kurbo::Arc::from_svg_arc(&svg_arc) {
        Some(arc) => {
            arc.to_cubic_beziers(0.1, |p1, p2, p| {
                path.cubic_to(
                    p1.x as f32,
                    p1.y as f32,
                    p2.x as f32,
                    p2.y as f32,
                    p.x as f32,
                    p.y as f32,
                );
            });
        }
        None => {
            path.line_to(x_to, y_to);
        }
    }
}

/// MiniceOS patch: everything a shadow's pixels depend on, in its own pixel rectangle (see `Engine::draw_quad`).
#[derive(Debug, Clone, Copy)]
pub(crate) struct ShadowSpec {
    pub w: u32,
    pub h: u32,
    /// The quad's centre (with the shadow offset) from the rectangle's top-left pixel.
    pub centre: (f32, f32),
    pub half: (f32, f32),
    pub radii: [f32; 4],
    pub blur: f32,
    pub color: tiny_skia::Color,
    /// The shadow's offset in pixels: the quad itself sits at `centre - offset`, and the shadow is not drawn where the
    /// quad covers it (see `pixels`).
    pub offset: (f32, f32),
}

impl ShadowSpec {
    /// The shadow of a quad (radii already fitted to its bounds), and its rectangle's top-left pixel. A pixel of the
    /// shadow depends only on where it sits relative to the shadow's centre, so it is computed in the rectangle's own
    /// coordinates: `centre` is the centre seen from the top-left pixel.
    pub fn of(quad: &Quad, radii: [f32; 4], transformation: Transformation) -> (Self, u32, u32) {
        let shadow = quad.shadow;
        let scale = transformation.scale_factor();
        let physical_bounds = quad.bounds * transformation;
        let shadow_bounds = Rectangle {
            x: quad.bounds.x + shadow.offset.x - shadow.blur_radius,
            y: quad.bounds.y + shadow.offset.y - shadow.blur_radius,
            width: quad.bounds.width + shadow.blur_radius * 2.0,
            height: quad.bounds.height + shadow.blur_radius * 2.0,
        } * transformation;
        let (sx, sy) = (shadow_bounds.x as u32, shadow_bounds.y as u32);
        let spec = ShadowSpec {
            w: shadow_bounds.width as u32,
            h: shadow_bounds.height as u32,
            centre: (
                physical_bounds.x + shadow.offset.x * scale + physical_bounds.width / 2.0 - sx as f32,
                physical_bounds.y + shadow.offset.y * scale + physical_bounds.height / 2.0 - sy as f32,
            ),
            half: (physical_bounds.width / 2.0, physical_bounds.height / 2.0),
            radii: radii.map(|r| r * scale),
            blur: shadow.blur_radius * scale,
            color: into_color(shadow.color),
            offset: (shadow.offset.x * scale, shadow.offset.y * scale),
        };
        (spec, sx, sy)
    }

    fn key(&self) -> [u32; 17] {
        let c = self.color;
        [
            self.offset.0.to_bits(),
            self.offset.1.to_bits(),
            self.w,
            self.h,
            self.centre.0.to_bits(),
            self.centre.1.to_bits(),
            self.half.0.to_bits(),
            self.half.1.to_bits(),
            self.radii[0].to_bits(),
            self.radii[1].to_bits(),
            self.radii[2].to_bits(),
            self.radii[3].to_bits(),
            self.blur.to_bits(),
            c.red().to_bits(),
            c.green().to_bits(),
            c.blue().to_bits(),
            c.alpha().to_bits(),
        ]
    }

    /// The shadow's pixels in the part `(x, y, w, h)` of its rectangle.
    ///
    /// MiniceOS patch: a shadow is drawn only where its quad does not cover the pixel, as iced_wgpu's quad shader
    /// does (`mix(quad, shadow, (1 - quad_alpha) * shadow_alpha)`) and a CSS box-shadow does. Upstream filled the whole
    /// shadow under the quad, so a translucent quad showed it through: Monitor's selected tab (white 14 % with a white
    /// 15 % 0.5 px shadow) came out 94 grey on tiny-skia against 64 on wgpu.
    pub fn pixels(&self, x: u32, y: u32, w: u32, h: u32) -> Option<tiny_skia::Pixmap> {
        let size = tiny_skia::Size::from_wh(self.half.0, self.half.1)?;
        let quad = (self.centre.0 - self.offset.0, self.centre.1 - self.offset.1);
        let colors: Vec<tiny_skia::PremultipliedColorU8> = (y..y + h)
            .flat_map(|j| (x..x + w).map(move |i| (i as f32, j as f32)))
            .map(|(i, j)| {
                let distance = rounded_box_sdf(Vector::new(i - self.centre.0, j - self.centre.1), size, &self.radii);
                // MiniceOS patch: a shadow without blur is the shadow box's own coverage. smoothstep(-0, 0, d) is 0/0:
                // upstream got NaN for every pixel and painted the whole rectangle at full alpha.
                let shadow_alpha = if self.blur > 0.0 {
                    1.0 - smoothstep(-self.blur, self.blur, distance.max(0.0))
                } else {
                    (0.5 - distance).clamp(0.0, 1.0)
                };
                // at the pixel's centre, like the quad's own anti-aliased edge
                let quad_distance = rounded_box_sdf(Vector::new(i + 0.5 - quad.0, j + 0.5 - quad.1), size, &self.radii);
                let quad_coverage = (0.5 - quad_distance).clamp(0.0, 1.0);
                let alpha = shadow_alpha * (1.0 - quad_coverage);
                let mut color = self.color;
                color.apply_opacity(alpha);
                color.to_color_u8().premultiply()
            })
            .collect();
        tiny_skia::Pixmap::from_vec(bytemuck::cast_vec(colors), tiny_skia::IntSize::from_wh(w, h)?)
    }
}

/// Shadows small enough to keep (tiles, chips; not cards or windows), up to a byte budget; past it the cache starts
/// over (scrolling at a new sub-pixel phase every frame would otherwise grow it without bound).
#[derive(Debug, Default)]
pub(crate) struct ShadowCache {
    map: std::collections::HashMap<[u32; 17], tiny_skia::Pixmap>,
    bytes: usize,
}

impl ShadowCache {
    const MAX_PIXELS: u32 = 192 * 192;
    const BUDGET: usize = 4 << 20;

    /// The whole shadow, computed on first use; None for a shadow too big to keep.
    pub fn get(&mut self, spec: &ShadowSpec) -> Option<&tiny_skia::Pixmap> {
        if spec.w.saturating_mul(spec.h) > Self::MAX_PIXELS {
            return None;
        }
        let key = spec.key();
        if !self.map.contains_key(&key) {
            let pixmap = spec.pixels(0, 0, spec.w, spec.h)?;
            if self.bytes + pixmap.data().len() > Self::BUDGET {
                self.map.clear();
                self.bytes = 0;
            }
            self.bytes += pixmap.data().len();
            let _ = self.map.insert(key, pixmap);
        }
        self.map.get(&key)
    }
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let x = ((x - a) / (b - a)).clamp(0.0, 1.0);

    x * x * (3.0 - 2.0 * x)
}

fn rounded_box_sdf(
    to_center: Vector,
    size: tiny_skia::Size,
    radii: &[f32],
) -> f32 {
    let radius = match (to_center.x > 0.0, to_center.y > 0.0) {
        (true, true) => radii[2],
        (true, false) => radii[1],
        (false, true) => radii[3],
        (false, false) => radii[0],
    };

    let x = (to_center.x.abs() - size.width() + radius).max(0.0);
    let y = (to_center.y.abs() - size.height() + radius).max(0.0);

    (x.powf(2.0) + y.powf(2.0)).sqrt() - radius
}

/// The bounds `draw_primitive` culls and clips a primitive by (physical pixels).
pub fn painted_bounds(primitive: &Primitive, transformation: Transformation) -> Rectangle {
    let (bounds, pad) = match primitive {
        Primitive::Fill { path, .. } => (path.bounds(), 0.0),
        Primitive::Stroke { path, stroke, .. } => (path.bounds(), stroke.width / 2.0),
    };

    Rectangle {
        x: bounds.x() - pad,
        y: bounds.y() - pad,
        width: bounds.width() + 2.0 * pad,
        height: bounds.height() + 2.0 * pad,
    } * transformation
}

/// MiniceOS patch: whether drawing these primitives within `clip_bounds` reads the clip mask at all.
/// `draw_primitive` consults the mask only for a primitive that crosses the clip's edge, and setting the mask to a
/// group's bounds and back costs two passes over the whole window-sized mask; with one group per tile (cached glass
/// edges) that was 300 passes a frame.
pub fn group_needs_clip_mask(
    primitives: &[Primitive],
    transformation: Transformation,
    clip_bounds: Rectangle,
) -> bool {
    primitives.iter().any(|primitive| {
        let bounds = painted_bounds(primitive, transformation);

        clip_bounds.intersects(&bounds) && !bounds.is_within(&clip_bounds)
    })
}

pub fn adjust_clip_mask(clip_mask: &mut tiny_skia::Mask, bounds: Rectangle) {
    clip_mask.clear();

    let path = {
        let mut builder = tiny_skia::PathBuilder::new();
        builder.push_rect(
            tiny_skia::Rect::from_xywh(
                bounds.x,
                bounds.y,
                bounds.width,
                bounds.height,
            )
            .unwrap(),
        );

        builder.finish().unwrap()
    };

    clip_mask.fill_path(
        &path,
        tiny_skia::FillRule::EvenOdd,
        false,
        tiny_skia::Transform::default(),
    );
}

/// The clip mask for something drawn inside `bounds` (physical, may overhang) that must stay inside `clip`: `None` when
/// it is entirely inside (no masking needed), otherwise the shared mask set to `clip`. Every drawing that masks goes
/// through here, so none relies on whatever region a previous item left in the mask.
fn mask_for<'a>(
    clip_mask: &'a mut tiny_skia::Mask,
    clip: Rectangle,
    bounds: Rectangle,
) -> Option<&'a tiny_skia::Mask> {
    if bounds.is_within(&clip) {
        None
    } else {
        adjust_clip_mask(clip_mask, clip);
        Some(clip_mask as &_)
    }
}

#[cfg(test)]
mod shadow_tests {
    use super::{ShadowCache, ShadowSpec};
    use crate::core::renderer::Quad;
    use crate::core::{Border, Color, Rectangle, Shadow, Transformation, Vector};

    fn tile(x: f32, y: f32) -> Quad {
        Quad {
            bounds: Rectangle { x, y, width: 64.0, height: 64.0 },
            border: Border { radius: 18.0.into(), ..Border::default() },
            shadow: Shadow { color: Color::from_rgba(0.0, 0.0, 0.0, 0.3), offset: Vector::new(0.0, 2.0), blur_radius: 6.0 },
            snap: false,
        }
    }

    #[test]
    fn tiles_at_the_same_sub_pixel_phase_share_one_shadow() {
        let t = Transformation::IDENTITY;
        let (a, ax, _) = ShadowSpec::of(&tile(100.25, 40.0), [18.0; 4], t);
        let (b, bx, _) = ShadowSpec::of(&tile(700.25, 940.0), [18.0; 4], t);
        assert_eq!(a.key(), b.key());
        assert_eq!(bx - ax, 600);
        let (c, _, _) = ShadowSpec::of(&tile(100.5, 40.0), [18.0; 4], t);
        assert_ne!(a.key(), c.key());
    }

    #[test]
    fn a_part_is_the_same_as_the_whole_there() {
        let (spec, _, _) = ShadowSpec::of(&tile(10.3, 20.7), [18.0; 4], Transformation::scale(1.25));
        let whole = spec.pixels(0, 0, spec.w, spec.h).unwrap();
        let part = spec.pixels(7, 30, 40, 11).unwrap();
        assert_eq!(whole.clone_rect(tiny_skia::IntRect::from_xywh(7, 30, 40, 11).unwrap()).unwrap().data(), part.data());
    }

    #[test]
    fn the_cache_keeps_small_shadows_within_its_budget() {
        let mut cache = ShadowCache::default();
        let (small, _, _) = ShadowSpec::of(&tile(0.0, 0.0), [18.0; 4], Transformation::IDENTITY);
        assert!(cache.get(&small).is_some());
        let mut big = small;
        big.w = 400;
        big.h = 400;
        assert!(cache.get(&big).is_none());
        for k in 0..2000 {
            let mut s = small;
            s.centre.0 += k as f32 / 4096.0;
            let _ = cache.get(&s);
            assert!(cache.bytes <= ShadowCache::BUDGET);
        }
    }
}
