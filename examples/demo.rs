//! The smallest app in the Minice glass style: glass window, client-side title bar following the desktop's layout,
//! live theme. `cargo run --example demo`. Copy its shape into an app.
use iced::widget::{column, container, text};
use iced::{window, Color, Element, Event, Length, Subscription, Task};
use minice_glass::{frame, glyph, system, titlebar, Glass, WinAction};
use std::sync::Arc;

struct Demo {
    glass: Glass,
    id: Option<window::Id>,
}

#[derive(Debug, Clone)]
enum Msg {
    Id(Option<window::Id>),
    Fx(Option<Arc<minice_glass::window_fx::WindowFx>>),
    System(Box<minice_glass::System>),
    Win(WinAction),
    Drag,
    ToggleMax,
    Menu,
    Resize(window::Direction),
    Maximized(bool),
    Event(Event),
}

impl Demo {
    fn boot() -> (Demo, Task<Msg>) {
        (Demo { glass: Glass::new(), id: None }, window::oldest().map(Msg::Id))
    }

    fn update(&mut self, m: Msg) -> Task<Msg> {
        let Some(id) = self.id else {
            match m {
                Msg::Id(Some(id)) => {
                    self.id = Some(id);
                    return minice_glass::attach(id, Msg::Fx);
                }
                // the first size can come before the id: the blur region needs it
                Msg::Event(Event::Window(window::Event::Resized(s))) => self.glass.resized(s),
                _ => {}
            }
            return Task::none();
        };
        match m {
            Msg::Id(_) => Task::none(),
            Msg::Fx(fx) => {
                self.glass.attach(fx);
                // the size now, in case no Resized arrives (the blur region is set from it)
                window::size(id).map(|s| Msg::Event(Event::Window(window::Event::Resized(s))))
            }
            Msg::System(s) => {
                self.glass.set_system(*s);
                Task::none()
            }
            Msg::Win(a) => minice_glass::window_action(id, a),
            Msg::Drag => window::drag(id),
            Msg::ToggleMax => window::toggle_maximize(id),
            Msg::Menu => window::show_system_menu(id),
            Msg::Resize(d) => window::drag_resize(id, d),
            Msg::Maximized(m) => {
                self.glass.set_maximized(m);
                Task::none()
            }
            Msg::Event(e) => {
                match e {
                    Event::Window(window::Event::Resized(s)) => {
                        self.glass.resized(s);
                        return window::is_maximized(id).map(Msg::Maximized);
                    }
                    Event::Window(window::Event::Focused) => self.glass.active = true,
                    Event::Window(window::Event::Unfocused) => self.glass.active = false,
                    _ => {}
                }
                Task::none()
            }
        }
    }

    fn view(&self) -> Element<'_, Msg> {
        let t = &self.glass.tokens;
        let g = &self.glass;
        let tile = titlebar::app_tile(t, "silver", glyph::CHIP).into();
        let left = titlebar::window_buttons(&g.plan.left, g.style, t, g.active, Msg::Win).into();
        let right = titlebar::window_buttons(&g.plan.right, g.style, t, g.active, Msg::Win).into();
        let field = t.field;
        let title = container(text("Minice glass").size(14).font(minice_glass::fonts::MEDIUM).color(t.ink))
            .padding([0, 14])
            .height(34)
            .center_y(34)
            .width(Length::Fill)
            .style(move |_| container::Style { background: Some(field.into()), border: iced::Border { radius: 17.0.into(), ..Default::default() }, ..Default::default() });
        let header = titlebar::arrange(&g.plan, tile, left, right, vec![title.into()]);
        let view = t.view;
        let ring = t.white(0.05);
        let info = format!("{:?} · {} · buttons {:?} {:?}", t.source, if t.glass { "glass" } else { "opaque" }, g.style, g.system.buttons);
        let pane = container(text(info).size(13).color(t.muted)).padding(16).width(Length::Fill).height(Length::Fill).style(move |_| container::Style {
            background: Some(view.into()),
            border: iced::Border { radius: 16.0.into(), width: 1.0, color: ring },
            ..Default::default()
        });
        let body = column![frame::drag_region(header, Msg::Drag, Msg::ToggleMax, Some(Msg::Menu)), container(pane).padding(iced::Padding { top: 0.0, right: 14.0, bottom: 14.0, left: 14.0 })];
        frame::glass_frame(body, g.frame_look(), Msg::Resize).into()
    }

    fn subscription(&self) -> Subscription<Msg> {
        Subscription::batch([system::subscription().map(|s| Msg::System(Box::new(s))), iced::event::listen().map(Msg::Event)])
    }
}

const APP_ID: &str = "minice-glass-demo";

fn main() -> iced::Result {
    minice_glass::kwin_effects::keep_own_frame(APP_ID);
    if std::env::var_os("ICED_BACKEND").is_none() {
        // SAFETY: first thing in main, no other threads yet.
        unsafe { std::env::set_var("ICED_BACKEND", "tiny-skia") };
    }
    let app = iced::application(Demo::boot, Demo::update, Demo::view)
        .title(|_: &Demo| "Minice glass demo".to_string())
        .subscription(Demo::subscription)
        .style(|d: &Demo, _| iced::theme::Style { background_color: Color::TRANSPARENT, text_color: d.glass.tokens.ink })
        .default_font(minice_glass::fonts::SANS)
        .window(window::Settings {
            size: iced::Size::new(720.0, 460.0),
            decorations: false,
            transparent: true,
            platform_specific: window::settings::PlatformSpecific { application_id: APP_ID.into(), ..Default::default() },
            ..Default::default()
        });
    minice_glass::fonts::load(app).run()
}
