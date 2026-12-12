//! A dialog that rises into place as it opens (handoff v8 §6 "Motion": it rises 10 px and scales from 96 % in
//! 300 ms). The content keeps its layout and its input; only its drawing is moved and scaled about its centre, by the
//! renderer's transformation (iced has no transform widget). Drive `progress` from 0 to 1 with [`crate::motion::Tween`]
//! (it eases) and keep redrawing while it runs; with reduced motion pass 1 (then this draws the content as is).
use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer;
use iced::advanced::widget::{Operation, Tree};
use iced::advanced::{overlay, Clipboard, Renderer as _, Shell, Widget};
use iced::mouse::{self, Cursor};
use iced::{Element, Event, Length, Rectangle, Size, Transformation, Vector};

/// The design's numbers: how far below and how small the dialog starts, and for how long it rises.
pub const RISE_PX: f32 = 10.0;
pub const RISE_FROM: f32 = 0.96;
pub const RISE_MS: u64 = 300;

pub struct Rise<'a, M> {
    content: Element<'a, M>,
    progress: f32,
}

/// `content` drawn `progress` (0..1, eased) of the way from 96 % and 10 px low to where it is.
pub fn rise<'a, M>(content: impl Into<Element<'a, M>>, progress: f32) -> Rise<'a, M> {
    Rise { content: content.into(), progress: progress.clamp(0.0, 1.0) }
}

/// The transformation for `progress` of a box `b`: scale about its centre, then down by what is left of the rise.
/// `None` once it is in place.
pub fn transformation(b: Rectangle, progress: f32) -> Option<Transformation> {
    if progress >= 1.0 {
        return None;
    }
    let s = RISE_FROM + (1.0 - RISE_FROM) * progress;
    let (cx, cy) = (b.x + b.width / 2.0, b.y + b.height / 2.0);
    let dy = RISE_PX * (1.0 - progress);
    Some(Transformation::translate(cx, cy + dy) * Transformation::scale(s) * Transformation::translate(-cx, -cy))
}

impl<'a, M> Widget<M, iced::Theme, iced::Renderer> for Rise<'a, M> {
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }
    fn layout(&mut self, tree: &mut Tree, r: &iced::Renderer, limits: &layout::Limits) -> layout::Node {
        let child = self.content.as_widget_mut().layout(&mut tree.children[0], r, limits);
        layout::Node::with_children(child.size(), vec![child])
    }
    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, r: &iced::Renderer, op: &mut dyn Operation) {
        self.content.as_widget_mut().operate(&mut tree.children[0], layout.children().next().unwrap(), r, op);
    }
    fn update(&mut self, tree: &mut Tree, event: &Event, layout: Layout<'_>, cursor: Cursor, r: &iced::Renderer, clipboard: &mut dyn Clipboard, shell: &mut Shell<'_, M>, v: &Rectangle) {
        self.content.as_widget_mut().update(&mut tree.children[0], event, layout.children().next().unwrap(), cursor, r, clipboard, shell, v);
    }
    fn draw(&self, tree: &Tree, r: &mut iced::Renderer, t: &iced::Theme, s: &renderer::Style, layout: Layout<'_>, cursor: Cursor, v: &Rectangle) {
        let child = layout.children().next().unwrap();
        match transformation(layout.bounds(), self.progress) {
            None => self.content.as_widget().draw(&tree.children[0], r, t, s, child, cursor, v),
            // the whole window is the viewport while it rises: what is drawn is never outside the box
            Some(tf) => r.with_layer(layout.bounds(), |r| r.with_transformation(tf, |r| self.content.as_widget().draw(&tree.children[0], r, t, s, child, cursor, v))),
        }
    }
    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: Cursor, v: &Rectangle, r: &iced::Renderer) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(&tree.children[0], layout.children().next().unwrap(), cursor, v, r)
    }
    fn overlay<'b>(&'b mut self, tree: &'b mut Tree, layout: Layout<'b>, r: &iced::Renderer, v: &Rectangle, tr: Vector) -> Option<overlay::Element<'b, M, iced::Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(&mut tree.children[0], layout.children().next().unwrap(), r, v, tr)
    }
}

impl<'a, M: 'a> From<Rise<'a, M>> for Element<'a, M> {
    fn from(w: Rise<'a, M>) -> Self {
        Element::new(w)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::Point;

    fn close(a: Point, b: Point) -> bool {
        (a.x - b.x).abs() < 1e-3 && (a.y - b.y).abs() < 1e-3
    }

    #[test]
    fn starts_small_and_low_and_ends_in_place() {
        let b = Rectangle { x: 0.0, y: 0.0, width: 940.0, height: 600.0 };
        let start = transformation(b, 0.0).unwrap();
        // the centre is 10 px low; the corners are 4 % in
        assert!(close(Point::new(470.0, 300.0) * start, Point::new(470.0, 310.0)));
        assert!(close(Point::new(0.0, 0.0) * start, Point::new(470.0 * 0.04, 300.0 * 0.04 + 10.0)));
        assert!(close(Point::new(940.0, 600.0) * start, Point::new(940.0 - 470.0 * 0.04, 600.0 - 300.0 * 0.04 + 10.0)));
        let half = transformation(b, 0.5).unwrap();
        assert!(close(Point::new(470.0, 300.0) * half, Point::new(470.0, 305.0)));
        assert_eq!(transformation(b, 1.0), None);
        assert_eq!(transformation(b, 1.5), None);
    }
}
