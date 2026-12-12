//! A stand-in for an app that opens a portal dialog: a plain window in one saturated colour that exports itself with
//! xdg-foreign v2 and prints `wayland:HANDLE` (the portal's `parent_window`) on stdout. It is the parent side of
//! `dialog_parent` tests (minice-files `tools/chooser-parent-test.sh`): the dialog must open centred on it, and its
//! colour shows KWin's dimming of a modal dialog's parent. `cargo run --example foreign_parent -- [W H]` in a test
//! session; it lives until killed.
use iced::widget::{container, text};
use iced::{window, Color, Element, Length, Size, Task};
use raw_window_handle::{RawDisplayHandle, RawWindowHandle};
use wayland_client::globals::{registry_queue_init, GlobalListContents};
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols::xdg::foreign::zv2::client::zxdg_exported_v2::{self, ZxdgExportedV2};
use wayland_protocols::xdg::foreign::zv2::client::zxdg_exporter_v2::ZxdgExporterV2;

/// The parent's colour: saturated, so the compositor's desaturation shows as well as its darkening.
pub const COLOUR: Color = Color::from_rgb8(0x3c, 0x8c, 0xf0);

#[derive(Default)]
struct Export {
    handle: Option<String>,
}

impl Dispatch<WlRegistry, GlobalListContents> for Export {
    fn event(_: &mut Self, _: &WlRegistry, _: wayland_client::protocol::wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<ZxdgExporterV2, ()> for Export {
    fn event(_: &mut Self, _: &ZxdgExporterV2, _: <ZxdgExporterV2 as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<ZxdgExportedV2, ()> for Export {
    fn event(state: &mut Self, _: &ZxdgExportedV2, event: zxdg_exported_v2::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let zxdg_exported_v2::Event::Handle { handle } = event {
            state.handle = Some(handle);
        }
    }
}

/// Export `w`'s toplevel; the exported object is leaked, so the handle stays valid while the window lives.
fn export(w: &dyn iced::window::Window) -> Option<String> {
    let Some(RawDisplayHandle::Wayland(d)) = w.display_handle().ok().map(|h| h.as_raw()) else { return None };
    let Some(RawWindowHandle::Wayland(h)) = w.window_handle().ok().map(|h| h.as_raw()) else { return None };
    // SAFETY: winit's display and surface outlive this process's use of them (the window lives until exit).
    let backend = unsafe { wayland_backend::client::Backend::from_foreign_display(d.display.as_ptr().cast()) };
    let conn = Connection::from_backend(backend);
    let (globals, mut queue) = registry_queue_init::<Export>(&conn).ok()?;
    let qh = queue.handle();
    let sid = unsafe { wayland_backend::client::ObjectId::from_ptr(WlSurface::interface(), h.surface.as_ptr().cast()) }.ok()?;
    let surface = WlSurface::from_id(&conn, sid).ok()?;
    let exporter: ZxdgExporterV2 = globals.bind(&qh, 1..=1, ()).ok()?;
    let exported = exporter.export_toplevel(&surface, &qh, ());
    let mut state = Export::default();
    while state.handle.is_none() {
        queue.blocking_dispatch(&mut state).ok()?;
    }
    std::mem::forget((exported, exporter, queue));
    state.handle
}

#[derive(Debug, Clone)]
enum Msg {
    Exported(Option<String>),
}

fn boot() -> ((), Task<Msg>) {
    let task = window::oldest()
        .then(|id| match id {
            Some(id) => window::run(id, export),
            None => Task::done(None),
        })
        .map(Msg::Exported);
    ((), task)
}

fn update(_: &mut (), Msg::Exported(handle): Msg) -> Task<Msg> {
    match handle {
        Some(h) => println!("wayland:{h}"),
        None => println!("none"),
    }
    Task::none()
}

fn view(_: &()) -> Element<'_, Msg> {
    container(text("foreign parent").color(Color::WHITE)).center(Length::Fill).style(|_| container::background(COLOUR)).into()
}

fn main() -> iced::Result {
    let mut args = std::env::args().skip(1).filter_map(|a| a.parse::<f32>().ok());
    let size = Size::new(args.next().unwrap_or(640.0), args.next().unwrap_or(400.0));
    iced::application(boot, update, view)
        .title(|_: &()| "Foreign parent".to_string())
        .window(window::Settings {
            size,
            platform_specific: window::settings::PlatformSpecific { application_id: "org.minice.ForeignParent".into(), ..Default::default() },
            ..Default::default()
        })
        .run()
}
