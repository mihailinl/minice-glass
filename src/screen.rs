//! The screen's logical size, read before the app's first window exists, so the window can open at a size relative to
//! the screen. (Resizing it after it opened does not work: winit applies a Wayland resize at once and sends no Resized
//! event, so iced keeps drawing and hit-testing at the old size while the compositor scales the picture down.)
//!
//! A short-lived Wayland connection of its own: binds every wl_output and xdg-output, one roundtrip each way, then closes.
//! `primary()` also gives the current mode, so the fractional scale is known before the first surface exists.
use wayland_client::{
    globals::{registry_queue_init, GlobalListContents},
    protocol::{wl_output, wl_registry},
    Connection, Dispatch, QueueHandle,
};
use wayland_protocols::xdg::xdg_output::zv1::client::{zxdg_output_manager_v1, zxdg_output_v1};

/// What one registry round trip tells about the outputs, in global order.
#[derive(Default)]
struct State {
    /// logical sizes (xdg-output)
    sizes: Vec<(i32, i32)>,
    /// current modes (wl_output)
    modes: Vec<(i32, i32)>,
}

/// The first screen: its logical size (xdg-output) and its current mode in physical px (wl_output), so a shell app can
/// tell the real fractional scale (`physical / logical`) before its surface exists.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub logical: (u32, u32),
    pub physical: Option<(u32, u32)>,
}

impl Screen {
    /// physical / logical width when both are known and sane.
    pub fn scale(&self) -> Option<f32> {
        let (pw, ph) = self.physical?;
        let (lw, lh) = self.logical;
        if lw == 0 || lh == 0 {
            return None;
        }
        // a rotated mode reports the other side first
        let s = if (pw > ph) == (lw > lh) { pw as f32 / lw as f32 } else { ph as f32 / lw as f32 };
        // xdg-output rounds the logical size to whole px; fractional-scale-v1 works in 1/120 steps
        let s = (s * 120.0).round() / 120.0;
        (0.5..=8.0).contains(&s).then_some(s)
    }
}

/// The first screen's sizes, or None without Wayland or xdg-output.
pub fn primary() -> Option<Screen> {
    let st = query()?;
    let l = *st.sizes.first()?;
    Some(Screen { logical: (l.0 as u32, l.1 as u32), physical: st.modes.first().map(|&(w, h)| (w as u32, h as u32)) })
}

/// The smallest screen's logical size (a new window on any screen then fits), or None without Wayland or xdg-output.
pub fn smallest_logical_size() -> Option<(u32, u32)> {
    query()?.sizes.iter().filter(|(w, h)| *w > 0 && *h > 0).min_by_key(|(w, h)| w * h).map(|&(w, h)| (w as u32, h as u32))
}

/// Every output's logical size and current mode.
fn query() -> Option<State> {
    let conn = Connection::connect_to_env().ok()?;
    let (globals, mut queue) = registry_queue_init::<State>(&conn).ok()?;
    let qh = queue.handle();
    let mgr: zxdg_output_manager_v1::ZxdgOutputManagerV1 = globals.bind(&qh, 1..=3, ()).ok()?;
    let outputs: Vec<wl_output::WlOutput> = globals
        .contents()
        .clone_list()
        .iter()
        .filter(|g| g.interface == "wl_output")
        .map(|g| globals.registry().bind::<wl_output::WlOutput, _, _>(g.name, g.version.min(4), &qh, ()))
        .collect();
    let xdg: Vec<_> = outputs.iter().map(|o| mgr.get_xdg_output(o, &qh, ())).collect();
    let mut st = State::default();
    queue.roundtrip(&mut st).ok()?;
    for x in xdg {
        x.destroy();
    }
    mgr.destroy();
    Some(st)
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(_: &mut Self, _: &wl_registry::WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<wl_output::WlOutput, ()> for State {
    fn event(st: &mut Self, _: &wl_output::WlOutput, ev: wl_output::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_output::Event::Mode { flags: wayland_client::WEnum::Value(f), width, height, .. } = ev {
            if f.contains(wl_output::Mode::Current) {
                st.modes.push((width, height));
            }
        }
    }
}
impl Dispatch<zxdg_output_manager_v1::ZxdgOutputManagerV1, ()> for State {
    fn event(_: &mut Self, _: &zxdg_output_manager_v1::ZxdgOutputManagerV1, _: zxdg_output_manager_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<zxdg_output_v1::ZxdgOutputV1, ()> for State {
    fn event(st: &mut Self, _: &zxdg_output_v1::ZxdgOutputV1, ev: zxdg_output_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let zxdg_output_v1::Event::LogicalSize { width, height } = ev {
            st.sizes.push((width, height));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Screen;
    #[test]
    fn scale_from_mode_and_logical_size() {
        assert_eq!(Screen { logical: (411, 891), physical: Some((1080, 2340)) }.scale().map(|s| (s * 1000.0).round()), Some(2625.0));
        assert_eq!(Screen { logical: (411, 891), physical: Some((2340, 1080)) }.scale().map(|s| (s * 1000.0).round()), Some(2625.0));
        assert_eq!(Screen { logical: (411, 891), physical: None }.scale(), None);
        assert_eq!(Screen { logical: (0, 891), physical: Some((1, 1)) }.scale(), None);
    }
}
