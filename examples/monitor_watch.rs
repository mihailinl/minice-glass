//! Prints the size of the monitor the window is on, whenever it changes (`monitor WxH` or `monitor none`), asking
//! four times a second. It is the app side of `tools/output-churn.sh`: winit answers `window::monitor_size` from the
//! outputs its surface entered, and a monitor unplugged while the app is busy leaves a dead or stale output there
//! (vendor/README.md, winit). `cargo run --example monitor_watch` in a test session.
use iced::widget::{container, text};
use iced::{window, Element, Size, Task};

#[derive(Default)]
struct Watch {
    id: Option<window::Id>,
    monitor: Option<Option<Size>>,
}

#[derive(Debug, Clone)]
enum Msg {
    Id(Option<window::Id>),
    Tick,
    Monitor(Option<Size>),
}

impl Watch {
    fn update(&mut self, m: Msg) -> Task<Msg> {
        match m {
            Msg::Id(id) => self.id = id,
            Msg::Tick => {
                if let Some(id) = self.id {
                    return window::monitor_size(id).map(Msg::Monitor);
                }
            }
            Msg::Monitor(size) => {
                if self.monitor != Some(size) {
                    self.monitor = Some(size);
                    match size {
                        Some(s) => println!("monitor {}x{}", s.width, s.height),
                        None => println!("monitor none"),
                    }
                }
            }
        }
        Task::none()
    }

    fn view(&self) -> Element<'_, Msg> {
        let line = match self.monitor {
            Some(Some(s)) => format!("on a {}x{} monitor", s.width, s.height),
            _ => "on no monitor".into(),
        };
        container(text(line)).center(iced::Length::Fill).into()
    }
}

fn main() -> iced::Result {
    iced::application(|| (Watch::default(), window::oldest().map(Msg::Id)), Watch::update, Watch::view)
        .title(|_: &Watch| "monitor watch".to_string())
        .subscription(|_| minice_glass::frame_tick(250).map(|_| Msg::Tick))
        .window(window::Settings {
            size: Size::new(640.0, 360.0),
            platform_specific: window::settings::PlatformSpecific {
                application_id: "minice-glass-monitor-watch".into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .run()
}
