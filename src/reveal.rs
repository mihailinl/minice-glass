//! A side panel that slides in and out by its width: the panel keeps its full width and layout, only `shown` px of it
//! take room in the row (so the neighbour widens and narrows with it) and are drawn, the rest is cut off at the
//! window's edge. Animate `shown` from 0 to the full width (Files' information panel: 300 ms, `motion::ease`, and the
//! same reversed to close).
use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer;
use iced::advanced::widget::{Operation, Tree};
use iced::advanced::{overlay, Clipboard, Renderer as _, Shell, Widget};
use iced::mouse::{self, Cursor};
use iced::{Element, Event, Length, Rectangle, Size, Vector};

pub struct Reveal<'a, M> {
    content: Element<'a, M>,
    full: f32,
    shown: f32,
}

/// `content` laid out `full` wide, of which the left `shown` px are on screen (whole pixels, 0..=full).
pub fn reveal<'a, M>(content: impl Into<Element<'a, M>>, full: f32, shown: f32) -> Reveal<'a, M> {
    Reveal { content: content.into(), full, shown: visible_width(full, shown) }
}

/// The room the panel takes for a share `shown` of `full`: whole pixels, never more than the panel.
pub fn visible_width(full: f32, shown: f32) -> f32 {
    shown.clamp(0.0, full.max(0.0)).round()
}

impl<'a, M> Reveal<'a, M> {
    fn cursor(&self, layout: Layout<'_>, cursor: Cursor) -> Cursor {
        // the hidden part is not there for the pointer
        match cursor.position() {
            Some(p) if !layout.bounds().contains(p) => Cursor::Unavailable,
            _ => cursor,
        }
    }
}

impl<'a, M> Widget<M, iced::Theme, iced::Renderer> for Reveal<'a, M> {
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(self.shown), self.content.as_widget().size().height)
    }
    fn layout(&mut self, tree: &mut Tree, r: &iced::Renderer, limits: &layout::Limits) -> layout::Node {
        let h = limits.max().height;
        let child_limits = layout::Limits::new(Size::new(self.full, 0.0), Size::new(self.full, h));
        let child = self.content.as_widget_mut().layout(&mut tree.children[0], r, &child_limits);
        let size = limits.resolve(Length::Fixed(self.shown), self.content.as_widget().size().height, Size::new(self.shown, child.size().height));
        layout::Node::with_children(Size::new(self.shown, size.height), vec![child])
    }
    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, r: &iced::Renderer, op: &mut dyn Operation) {
        self.content.as_widget_mut().operate(&mut tree.children[0], layout.children().next().unwrap(), r, op);
    }
    fn update(&mut self, tree: &mut Tree, event: &Event, layout: Layout<'_>, cursor: Cursor, r: &iced::Renderer, c: &mut dyn Clipboard, shell: &mut Shell<'_, M>, v: &Rectangle) {
        if self.shown <= 0.0 {
            return;
        }
        let cursor = self.cursor(layout, cursor);
        self.content.as_widget_mut().update(&mut tree.children[0], event, layout.children().next().unwrap(), cursor, r, c, shell, v);
    }
    fn draw(&self, tree: &Tree, r: &mut iced::Renderer, t: &iced::Theme, s: &renderer::Style, layout: Layout<'_>, cursor: Cursor, v: &Rectangle) {
        let b = layout.bounds();
        if self.shown <= 0.0 {
            return;
        }
        let cursor = self.cursor(layout, cursor);
        let Some(clip) = b.intersection(v) else { return };
        r.with_layer(clip, |r| self.content.as_widget().draw(&tree.children[0], r, t, s, layout.children().next().unwrap(), cursor, &clip));
    }
    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: Cursor, v: &Rectangle, r: &iced::Renderer) -> mouse::Interaction {
        let cursor = self.cursor(layout, cursor);
        self.content.as_widget().mouse_interaction(&tree.children[0], layout.children().next().unwrap(), cursor, v, r)
    }
    fn overlay<'b>(&'b mut self, tree: &'b mut Tree, layout: Layout<'b>, r: &iced::Renderer, v: &Rectangle, tr: Vector) -> Option<overlay::Element<'b, M, iced::Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(&mut tree.children[0], layout.children().next().unwrap(), r, v, tr)
    }
}

impl<'a, M: 'a> From<Reveal<'a, M>> for Element<'a, M> {
    fn from(w: Reveal<'a, M>) -> Self {
        Element::new(w)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_pixels_within_the_panel() {
        assert_eq!(visible_width(270.0, 135.4), 135.0);
        assert_eq!(visible_width(270.0, -3.0), 0.0);
        assert_eq!(visible_width(270.0, 400.0), 270.0);
    }

    /// The point of it: the panel keeps its full width inside, the row sees only the shown part.
    #[test]
    fn lays_out_the_content_full_width_and_takes_only_the_shown_part() {
        let renderer = iced::Renderer::new(iced::Font::DEFAULT, iced::Pixels(14.0));
        let mut w: Reveal<'_, ()> = reveal(iced::widget::Space::new().width(Length::Fill).height(40.0), 270.0, 90.0);
        let mut tree = Tree::new(&w.content);
        tree = Tree { tag: tree.tag, state: iced::advanced::widget::tree::State::None, children: vec![tree] };
        let node = w.layout(&mut tree, &renderer, &layout::Limits::new(Size::ZERO, Size::new(1000.0, 500.0)));
        assert_eq!(node.size().width, 90.0, "room in the row");
        assert_eq!(node.children()[0].size().width, 270.0, "the panel's own layout");
    }
}
