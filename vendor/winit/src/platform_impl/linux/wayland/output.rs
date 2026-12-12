use sctk::reexports::client::protocol::wl_output::WlOutput;
use sctk::reexports::client::Proxy;

use sctk::output::{OutputData, OutputInfo};

use crate::dpi::{LogicalPosition, PhysicalPosition, PhysicalSize};
use crate::platform_impl::platform::VideoModeHandle as PlatformVideoModeHandle;

use super::event_loop::ActiveEventLoop;

impl ActiveEventLoop {
    #[inline]
    pub fn available_monitors(&self) -> impl Iterator<Item = MonitorHandle> {
        self.state.borrow().output_state.outputs().map(MonitorHandle::new)
    }

    #[inline]
    pub fn primary_monitor(&self) -> Option<MonitorHandle> {
        // There's no primary monitor on Wayland.
        None
    }
}

#[derive(Clone, Debug)]
pub struct MonitorHandle {
    pub(crate) proxy: WlOutput,
}

impl MonitorHandle {
    #[inline]
    pub(crate) fn new(proxy: WlOutput) -> Self {
        Self { proxy }
    }

    /// MiniceOS patch: the output's info, or `None` for a handle whose `wl_output` the app had already released when
    /// the handle was made. wayland-client builds an event's object arguments when the event is dispatched, so a
    /// `wl_surface.enter`/`leave` that was queued for an output unplugged since (the app was busy while a monitor went
    /// away) carries a dead proxy without `OutputData`. Upstream unwrapped that data in every method below and the app
    /// panicked; such a handle now reads as an output that is gone (no name, id 0, size 0, scale 1, no modes).
    fn info<T>(&self, read: impl FnOnce(&OutputInfo) -> T) -> Option<T> {
        self.proxy.data::<OutputData>().map(|data| data.with_output_info(read))
    }

    #[inline]
    pub fn name(&self) -> Option<String> {
        self.info(|info| info.name.clone()).flatten()
    }

    #[inline]
    pub fn native_identifier(&self) -> u32 {
        self.info(|info| info.id).unwrap_or(0)
    }

    #[inline]
    pub fn size(&self) -> PhysicalSize<u32> {
        let dimensions = self
            .info(|info| info.modes.iter().find_map(|mode| mode.current.then_some(mode.dimensions)))
            .flatten();

        match dimensions {
            Some((width, height)) => (width as u32, height as u32),
            _ => (0, 0),
        }
        .into()
    }

    #[inline]
    pub fn position(&self) -> PhysicalPosition<i32> {
        self.info(|info| {
            info.logical_position.map_or_else(
                || {
                    LogicalPosition::<i32>::from(info.location)
                        .to_physical(info.scale_factor as f64)
                },
                |logical_position| {
                    LogicalPosition::<i32>::from(logical_position)
                        .to_physical(info.scale_factor as f64)
                },
            )
        })
        .unwrap_or_default()
    }

    #[inline]
    pub fn refresh_rate_millihertz(&self) -> Option<u32> {
        self.info(|info| {
            info.modes.iter().find_map(|mode| mode.current.then_some(mode.refresh_rate as u32))
        })
        .flatten()
    }

    #[inline]
    pub fn scale_factor(&self) -> i32 {
        self.proxy.data::<OutputData>().map_or(1, |data| data.scale_factor())
    }

    #[inline]
    pub fn video_modes(&self) -> impl Iterator<Item = PlatformVideoModeHandle> {
        let modes = self.info(|info| info.modes.clone()).unwrap_or_default();

        let monitor = self.clone();

        modes.into_iter().map(move |mode| {
            PlatformVideoModeHandle::Wayland(VideoModeHandle {
                size: (mode.dimensions.0 as u32, mode.dimensions.1 as u32).into(),
                refresh_rate_millihertz: mode.refresh_rate as u32,
                bit_depth: 32,
                monitor: monitor.clone(),
            })
        })
    }
}

/// MiniceOS patch: the monitor a surface is on, for `Window::current_monitor`. A surface's output list (sctk's
/// `SurfaceData::outputs`) keeps an output whose `wl_surface.leave` arrived after the app had released it (the leave
/// then names a dead object and removes nothing), and can hold a dead proxy from an `enter` queued the same way. Only an
/// output that is still listed (`listed`: the outputs the compositor still has, kept by `OutputHandler`) counts; a
/// surface whose outputs are all gone has no current monitor, as before it entered one.
pub(crate) fn first_listed_output(
    surface_outputs: impl IntoIterator<Item = WlOutput>,
    listed: &[MonitorHandle],
) -> Option<MonitorHandle> {
    surface_outputs
        .into_iter()
        .find(|output| listed.iter().any(|monitor| &monitor.proxy == output))
        .map(MonitorHandle::new)
}

impl PartialEq for MonitorHandle {
    fn eq(&self, other: &Self) -> bool {
        self.native_identifier() == other.native_identifier()
    }
}

impl Eq for MonitorHandle {}

impl PartialOrd for MonitorHandle {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for MonitorHandle {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.native_identifier().cmp(&other.native_identifier())
    }
}

impl std::hash::Hash for MonitorHandle {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.native_identifier().hash(state);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct VideoModeHandle {
    pub(crate) size: PhysicalSize<u32>,
    pub(crate) bit_depth: u16,
    pub(crate) refresh_rate_millihertz: u32,
    pub(crate) monitor: MonitorHandle,
}

impl VideoModeHandle {
    #[inline]
    pub fn size(&self) -> PhysicalSize<u32> {
        self.size
    }

    #[inline]
    pub fn bit_depth(&self) -> u16 {
        self.bit_depth
    }

    #[inline]
    pub fn refresh_rate_millihertz(&self) -> u32 {
        self.refresh_rate_millihertz
    }

    pub fn monitor(&self) -> MonitorHandle {
        self.monitor.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::{first_listed_output, MonitorHandle};
    use crate::dpi::{PhysicalPosition, PhysicalSize};
    use crate::platform_impl::wayland::test_client::TestClient;

    #[test]
    fn a_handle_for_a_released_output_reads_as_gone() {
        let client = TestClient::new();
        let output = client.output(7);
        assert_eq!(MonitorHandle::new(output.clone()).native_identifier(), 7);

        // The monitor was unplugged: sctk released its wl_output, then a queued `wl_surface.enter` named it.
        output.release();
        let dead = MonitorHandle::new(client.as_dispatched(&output));
        assert_eq!(dead.name(), None);
        assert_eq!(dead.native_identifier(), 0);
        assert_eq!(dead.size(), PhysicalSize::new(0, 0));
        assert_eq!(dead.position(), PhysicalPosition::new(0, 0));
        assert_eq!(dead.refresh_rate_millihertz(), None);
        assert_eq!(dead.scale_factor(), 1);
        assert_eq!(dead.video_modes().count(), 0);
        assert!(dead == dead.clone(), "Eq and Hash read the id too");

        // A handle made while the output was alive keeps its data: it still answers.
        assert_eq!(MonitorHandle::new(output).native_identifier(), 7);
    }

    #[test]
    fn the_current_monitor_is_one_the_compositor_still_has() {
        let client = TestClient::new();
        let (gone, kept) = (client.output(1), client.output(2));
        let listed = [MonitorHandle::new(kept.clone())];
        gone.release();

        // The surface's list: the unplugged output (its leave named a dead object and removed nothing), a dead proxy
        // from a queued enter, then the output it is really on.
        let surface_outputs = [gone.clone(), client.as_dispatched(&gone), kept.clone()];
        let current = first_listed_output(surface_outputs.clone(), &listed);
        assert_eq!(current.map(|monitor| monitor.native_identifier()), Some(2));

        assert!(first_listed_output(surface_outputs, &[]).is_none(), "all its outputs are gone");
        let both = [MonitorHandle::new(client.output(3)), MonitorHandle::new(kept.clone())];
        let first = first_listed_output([both[0].proxy.clone(), kept], &both);
        assert_eq!(first.map(|monitor| monitor.native_identifier()), Some(3), "the first listed one, as upstream");
    }
}
