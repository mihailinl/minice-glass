//! The glass window (handoff §2): body `win` with radius 20, the glass edge (or the flat ring without blur), and a
//! resize frame that turns presses near the edge into `xdg_toplevel.resize`. Maximised: square corners, no edge, no
//! resizing. The shadow and the blur behind are the compositor's ([`crate::window_fx`]).
use crate::tokens::{Edge, Tokens};
use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer::{self, Quad};
use iced::advanced::widget::{Operation, Tree};
use iced::advanced::{overlay, Clipboard, Shell, Widget};
use iced::mouse::{self, Cursor};
use iced::window::Direction;
use iced::{Border, Color, Element, Event, Length, Point, Rectangle, Size, Vector};

/// Corner radius of the window.
pub const RADIUS: f32 = 20.0;

/// How the frame looks right now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub body: Color,
    pub edge: Edge,
    pub radius: f32,
    pub resizable: bool,
}

impl Look {
    pub fn new(t: &Tokens, maximized: bool) -> Look {
        Look { body: t.win, edge: if maximized { Edge::Ring(Color::TRANSPARENT) } else { t.edge() }, radius: if maximized { 0.0 } else { RADIUS }, resizable: !maximized }
    }
}

pub struct GlassFrame<'a, M> {
    content: Element<'a, M>,
    look: Look,
    border: f32,
    on_resize: Box<dyn Fn(Direction) -> M + 'a>,
}

/// Wrap the whole window content.
pub fn glass_frame<'a, M>(content: impl Into<Element<'a, M>>, look: Look, on_resize: impl Fn(Direction) -> M + 'a) -> GlassFrame<'a, M> {
    GlassFrame { content: content.into(), look, border: 6.0, on_resize: Box::new(on_resize) }
}

/// The resize direction for a point near the edges of `b` (corners get a bigger 16 px zone, matching the radius).
pub fn edge(b: Rectangle, p: Point, border: f32) -> Option<Direction> {
    if !b.contains(p) {
        return None;
    }
    let corner = border.max(16.0);
    let (l, r, t, bt) = (p.x - b.x, b.x + b.width - p.x, p.y - b.y, b.y + b.height - p.y);
    let near = |d: f32| d < border;
    let near_c = |d: f32| d < corner;
    Some(match () {
        _ if (near(t) && near_c(l)) || (near(l) && near_c(t)) => Direction::NorthWest,
        _ if (near(t) && near_c(r)) || (near(r) && near_c(t)) => Direction::NorthEast,
        _ if (near(bt) && near_c(l)) || (near(l) && near_c(bt)) => Direction::SouthWest,
        _ if (near(bt) && near_c(r)) || (near(r) && near_c(bt)) => Direction::SouthEast,
        _ if near(t) => Direction::North,
        _ if near(bt) => Direction::South,
        _ if near(l) => Direction::West,
        _ if near(r) => Direction::East,
        _ => return None,
    })
}

impl<'a, M> Widget<M, iced::Theme, iced::Renderer> for GlassFrame<'a, M> {
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }
    fn layout(&mut self, tree: &mut Tree, r: &iced::Renderer, limits: &layout::Limits) -> layout::Node {
        let child = self.content.as_widget_mut().layout(&mut tree.children[0], r, limits);
        layout::Node::with_children(limits.max(), vec![child])
    }
    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, r: &iced::Renderer, op: &mut dyn Operation) {
        self.content.as_widget_mut().operate(&mut tree.children[0], layout.children().next().unwrap(), r, op);
    }
    fn update(&mut self, tree: &mut Tree, event: &Event, layout: Layout<'_>, cursor: Cursor, r: &iced::Renderer, c: &mut dyn Clipboard, shell: &mut Shell<'_, M>, v: &Rectangle) {
        if self.look.resizable {
            if let Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) = event {
                if let Some(d) = cursor.position().and_then(|p| edge(layout.bounds(), p, self.border)) {
                    shell.publish((self.on_resize)(d));
                    shell.capture_event();
                    return;
                }
            }
        }
        self.content.as_widget_mut().update(&mut tree.children[0], event, layout.children().next().unwrap(), cursor, r, c, shell, v);
    }
    fn draw(&self, tree: &Tree, r: &mut iced::Renderer, t: &iced::Theme, s: &renderer::Style, layout: Layout<'_>, cursor: Cursor, v: &Rectangle) {
        use iced::advanced::Renderer as _;
        let b = layout.bounds();
        let lk = self.look;
        match lk.edge {
            Edge::Ring(c) => r.fill_quad(Quad { bounds: b, border: Border { radius: lk.radius.into(), width: if c.a > 0.0 { 1.0 } else { 0.0 }, color: c }, ..Default::default() }, lk.body),
            Edge::Glass { .. } => r.fill_quad(Quad { bounds: b, border: Border { radius: lk.radius.into(), ..Default::default() }, ..Default::default() }, lk.body),
        }
        self.content.as_widget().draw(&tree.children[0], r, t, s, layout.children().next().unwrap(), cursor, v);
        // the edge goes over the content (it is the window's rim), in its own layer so it is never under a pane
        if let Edge::Glass { top, bottom } = lk.edge {
            r.with_layer(b, |r| crate::shape::draw_glass_edge(r, b, lk.radius, top, bottom));
        }
    }
    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: Cursor, v: &Rectangle, r: &iced::Renderer) -> mouse::Interaction {
        if self.look.resizable {
            if let Some(d) = cursor.position().and_then(|p| edge(layout.bounds(), p, self.border)) {
                return match d {
                    Direction::North | Direction::South => mouse::Interaction::ResizingVertically,
                    Direction::East | Direction::West => mouse::Interaction::ResizingHorizontally,
                    Direction::NorthWest | Direction::SouthEast => mouse::Interaction::ResizingDiagonallyDown,
                    Direction::NorthEast | Direction::SouthWest => mouse::Interaction::ResizingDiagonallyUp,
                };
            }
        }
        self.content.as_widget().mouse_interaction(&tree.children[0], layout.children().next().unwrap(), cursor, v, r)
    }
    fn overlay<'b>(&'b mut self, tree: &'b mut Tree, layout: Layout<'b>, r: &iced::Renderer, v: &Rectangle, tr: Vector) -> Option<overlay::Element<'b, M, iced::Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(&mut tree.children[0], layout.children().next().unwrap(), r, v, tr)
    }
}

impl<'a, M: 'a> From<GlassFrame<'a, M>> for Element<'a, M> {
    fn from(w: GlassFrame<'a, M>) -> Self {
        Element::new(w)
    }
}

/// A region that moves the window: a press on it (that no child took) starts `xdg_toplevel.move`, a double click
/// maximises, a right click opens the compositor's window menu. Wrap the header with it.
pub struct DragRegion<'a, M> {
    content: Element<'a, M>,
    on_drag: M,
    on_double: M,
    on_menu: Option<M>,
}

pub fn drag_region<'a, M: Clone>(content: impl Into<Element<'a, M>>, on_drag: M, on_double: M, on_menu: Option<M>) -> DragRegion<'a, M> {
    DragRegion { content: content.into(), on_drag, on_double, on_menu }
}

#[derive(Default)]
struct DragState {
    last_press: Option<(std::time::Instant, Point)>,
}

impl<'a, M: Clone> Widget<M, iced::Theme, iced::Renderer> for DragRegion<'a, M> {
    fn tag(&self) -> iced::advanced::widget::tree::Tag {
        iced::advanced::widget::tree::Tag::of::<DragState>()
    }
    fn state(&self) -> iced::advanced::widget::tree::State {
        iced::advanced::widget::tree::State::new(DragState::default())
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }
    fn layout(&mut self, tree: &mut Tree, r: &iced::Renderer, limits: &layout::Limits) -> layout::Node {
        let child = self.content.as_widget_mut().layout(&mut tree.children[0], r, limits);
        layout::Node::with_children(child.size(), vec![child])
    }
    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, r: &iced::Renderer, op: &mut dyn Operation) {
        self.content.as_widget_mut().operate(&mut tree.children[0], layout.children().next().unwrap(), r, op);
    }
    fn update(&mut self, tree: &mut Tree, event: &Event, layout: Layout<'_>, cursor: Cursor, r: &iced::Renderer, c: &mut dyn Clipboard, shell: &mut Shell<'_, M>, v: &Rectangle) {
        self.content.as_widget_mut().update(&mut tree.children[0], event, layout.children().next().unwrap(), cursor, r, c, shell, v);
        if shell.is_event_captured() {
            return;
        }
        let Some(p) = cursor.position_over(layout.bounds()) else { return };
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let st = tree.state.downcast_mut::<DragState>();
                let now = std::time::Instant::now();
                let double = st.last_press.map(|(t, q)| now.duration_since(t).as_millis() < 400 && q.distance(p) < 6.0).unwrap_or(false);
                st.last_press = if double { None } else { Some((now, p)) };
                shell.publish(if double { self.on_double.clone() } else { self.on_drag.clone() });
                shell.capture_event();
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) => {
                if let Some(m) = &self.on_menu {
                    shell.publish(m.clone());
                    shell.capture_event();
                }
            }
            _ => {}
        }
    }
    fn draw(&self, tree: &Tree, r: &mut iced::Renderer, t: &iced::Theme, s: &renderer::Style, layout: Layout<'_>, cursor: Cursor, v: &Rectangle) {
        self.content.as_widget().draw(&tree.children[0], r, t, s, layout.children().next().unwrap(), cursor, v);
    }
    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: Cursor, v: &Rectangle, r: &iced::Renderer) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(&tree.children[0], layout.children().next().unwrap(), cursor, v, r)
    }
    fn overlay<'b>(&'b mut self, tree: &'b mut Tree, layout: Layout<'b>, r: &iced::Renderer, v: &Rectangle, tr: Vector) -> Option<overlay::Element<'b, M, iced::Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(&mut tree.children[0], layout.children().next().unwrap(), r, v, tr)
    }
}

impl<'a, M: Clone + 'a> From<DragRegion<'a, M>> for Element<'a, M> {
    fn from(w: DragRegion<'a, M>) -> Self {
        Element::new(w)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges() {
        let b = Rectangle { x: 0.0, y: 0.0, width: 800.0, height: 600.0 };
        let d = |x, y| format!("{:?}", edge(b, Point::new(x, y), 6.0));
        assert_eq!(d(2.0, 300.0), "Some(West)");
        assert_eq!(d(798.0, 598.0), "Some(SouthEast)");
        assert_eq!(d(10.0, 2.0), "Some(NorthWest)");
        assert_eq!(d(400.0, 300.0), "None");
        assert_eq!(d(400.0, 599.0), "Some(South)");
    }

    #[test]
    fn maximised_is_square_and_fixed() {
        let t = crate::tokens::Tokens::fallback();
        let l = Look::new(&t, true);
        assert_eq!((l.radius, l.resizable), (0.0, false));
        let l = Look::new(&t, false);
        assert_eq!((l.radius, l.resizable), (RADIUS, true));
    }
}
