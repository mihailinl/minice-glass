//! minice-glass: what the Minice desktop apps (Files, Monitor) share. See README.md for the API table.
//!
//! - [`system`] reads the desktop's look (portal, kdeglobals, kwinrc, Minice theme.json) and watches it live;
//! - [`tokens`] maps it to the colour tokens; [`buttons`] parses the title-bar layout and picks the button style;
//! - [`frame`], [`titlebar`], [`window_fx`] draw the glass window, its title bar parts, blur and shadow;
//!   [`kwin_effects`] keeps third-party KWin effects from redrawing that frame;
//! - [`motion`], [`spring`], [`scroll_physics`], [`squircle`], [`text_fit`], [`glyph`], [`fonts`] are the toolkit.
//!
//! [`Glass`] ties the window-level state together for an app.
#[cfg(feature = "profile")]
pub mod profile;
pub mod buttons;
pub mod color;
pub mod desktop_entry;
pub mod dialog_parent;
pub mod fonts;
pub mod frame;
pub mod glyph;
pub mod icons;
pub mod ini;
pub mod kwin_effects;
pub mod motion;
pub mod reveal;
pub mod rise;
pub mod screen;
pub mod scroll_physics;
pub mod shape;
pub mod spring;
pub mod squircle;
pub mod system;
pub mod text_fit;
pub mod titlebar;
pub mod tokens;
pub mod window_fx;

pub use buttons::{ButtonLayout, ButtonStyle, HeaderPlan, Slot, StyleSetting, TileAt, WinAction};
pub use system::System;
pub use tokens::Tokens;

use iced::{window, Size, Subscription, Task};
use std::sync::Arc;
use std::time::Duration;

/// Window-level look of one app window: the system snapshot, whether the compositor blurs, the tokens and header plan
/// derived from both, and the window's focus / maximised state.
#[derive(Debug)]
pub struct Glass {
    pub system: System,
    pub fx: Option<Arc<window_fx::WindowFx>>,
    pub tokens: Tokens,
    pub plan: HeaderPlan,
    pub style: ButtonStyle,
    pub active: bool,
    pub maximized: bool,
    size: Size,
}

impl Glass {
    /// Read the desktop now (for the first frame). Until [`Glass::attach`] the tokens assume no blur.
    pub fn new() -> Glass {
        Glass::with_system(System::read())
    }

    pub fn with_system(system: System) -> Glass {
        motion::set_reduced(system.reduced_motion());
        let tokens = system.tokens(false);
        let plan = HeaderPlan::new(&system.buttons);
        let style = system.button_style();
        Glass { system, fx: None, tokens, plan, style, active: true, maximized: false, size: Size::ZERO }
    }

    pub fn can_blur(&self) -> bool {
        self.fx.as_ref().map(|f| f.can_blur()).unwrap_or(false)
    }

    fn recompute(&mut self) {
        motion::set_reduced(self.system.reduced_motion());
        self.tokens = self.system.tokens(self.can_blur());
        self.plan = HeaderPlan::new(&self.system.buttons);
        self.style = self.system.button_style();
        self.apply_fx();
    }

    /// A new snapshot from [`system::subscription`]; true when anything changed.
    pub fn set_system(&mut self, s: System) -> bool {
        if s == self.system {
            return false;
        }
        self.system = s;
        self.recompute();
        true
    }

    /// The window's Wayland effects are ready (from [`attach`]).
    pub fn attach(&mut self, fx: Option<Arc<window_fx::WindowFx>>) {
        self.fx = fx;
        if let Some(f) = &self.fx {
            if !self.maximized && std::env::var_os("MINICE_GLASS_NO_SHADOW").is_none() {
                f.set_shadow(frame::RADIUS);
            }
        }
        self.recompute();
    }

    /// The window's size changed (logical px).
    pub fn resized(&mut self, size: Size) {
        self.size = size;
        self.apply_fx();
    }

    pub fn set_maximized(&mut self, m: bool) {
        if m == self.maximized {
            return;
        }
        self.maximized = m;
        if let Some(f) = &self.fx {
            if m {
                f.clear_shadow();
            } else {
                f.set_shadow(frame::RADIUS);
            }
        }
        self.apply_fx();
    }

    /// Blur behind the whole (rounded) window while the tokens are glass; none otherwise.
    fn apply_fx(&self) {
        let Some(f) = &self.fx else { return };
        if self.tokens.glass && self.size.width > 0.0 {
            f.set_blur(&shape::rounded_rects(self.size.width, self.size.height, self.radius()));
        } else {
            f.set_blur(&[]);
        }
    }

    pub fn radius(&self) -> f32 {
        if self.maximized {
            0.0
        } else {
            frame::RADIUS
        }
    }

    pub fn frame_look(&self) -> frame::Look {
        frame::Look::new(&self.tokens, self.maximized)
    }
}

impl Default for Glass {
    fn default() -> Self {
        Glass::new()
    }
}

/// Attach the blur / shadow helpers to a window (run once its id is known).
pub fn attach<M: Send + 'static>(id: window::Id, to: fn(Option<Arc<window_fx::WindowFx>>) -> M) -> Task<M> {
    window::run(id, |w| window_fx::WindowFx::attach(w).map(Arc::new)).map(to)
}

/// What a window button press does.
pub fn window_action<M>(id: window::Id, a: WinAction) -> Task<M> {
    match a {
        WinAction::Close => window::close(id),
        WinAction::Minimize => window::minimize(id, true),
        WinAction::Maximize => window::toggle_maximize(id),
    }
}

/// One message per display frame, only while subscribed: the clock for every animation. It follows the frame
/// callbacks of the screen the window is on (260 frames a second on a 260 Hz screen, 60 on a 60 Hz one, and the new
/// rate at once when the window moves to another screen): each `RedrawRequested` sends its `Instant`, the app's update
/// that follows asks for the next frame, and the compositor paces it. Subscribe only while something moves (an idle
/// app then has no frames at all), and move things by the time that passed, never by a step per frame.
pub fn frames() -> Subscription<std::time::Instant> {
    window::frames()
}

/// A plain timer every `interval_ms`, only while subscribed: for things that tick (a job's numbers, a poll), NOT for
/// motion. A timer is not in step with the screen: at 25 or 60 a second on a 260 Hz screen its frames land 4 or 5
/// refreshes apart, which reads as judder; animations use [`frames`]. (iced's `time::every` needs the tokio or smol
/// feature; this is one short-lived thread.)
pub fn timer(interval_ms: u64) -> Subscription<std::time::Instant> {
    Subscription::run_with(interval_ms, |ms| {
        let ms = *ms;
        iced::stream::channel(1, async move |mut out: iced::futures::channel::mpsc::Sender<std::time::Instant>| {
            use iced::futures::{SinkExt, StreamExt};
            let (tx, mut rx) = iced::futures::channel::mpsc::unbounded::<std::time::Instant>();
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_millis(ms));
                if tx.unbounded_send(std::time::Instant::now()).is_err() {
                    return;
                }
            });
            while let Some(t) = rx.next().await {
                if out.send(t).await.is_err() {
                    break;
                }
            }
        })
    })
}

/// The old name of [`timer`].
#[deprecated(note = "a timer judders on a high-refresh screen: animations use `frames()`, ticks use `timer(ms)`")]
pub fn frame_tick(interval_ms: u64) -> Subscription<std::time::Instant> {
    timer(interval_ms)
}
