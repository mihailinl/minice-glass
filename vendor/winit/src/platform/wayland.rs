//! # Wayland
//!
//! **Note:** Windows don't appear on Wayland until you draw/present to them.
//!
//! By default, Winit loads system libraries using `dlopen`. This can be
//! disabled by disabling the `"wayland-dlopen"` cargo feature.
//!
//! ## Client-side decorations
//!
//! Winit provides client-side decorations by default, but the behaviour can
//! be controlled with the following feature flags:
//!
//! * `wayland-csd-adwaita` (default).
//! * `wayland-csd-adwaita-crossfont`.
//! * `wayland-csd-adwaita-notitle`.

use std::ffi::c_void;
use std::ptr::NonNull;

use crate::event_loop::{ActiveEventLoop, EventLoop, EventLoopBuilder};
use crate::monitor::MonitorHandle;
use crate::window::{Window, WindowAttributes};

pub use crate::window::Theme;

/// Additional methods on [`ActiveEventLoop`] that are specific to Wayland.
pub trait ActiveEventLoopExtWayland {
    /// True if the [`ActiveEventLoop`] uses Wayland.
    fn is_wayland(&self) -> bool;
}

impl ActiveEventLoopExtWayland for ActiveEventLoop {
    #[inline]
    fn is_wayland(&self) -> bool {
        self.p.is_wayland()
    }
}

/// Additional methods on [`EventLoop`] that are specific to Wayland.
pub trait EventLoopExtWayland {
    /// True if the [`EventLoop`] uses Wayland.
    fn is_wayland(&self) -> bool;
}

impl<T: 'static> EventLoopExtWayland for EventLoop<T> {
    #[inline]
    fn is_wayland(&self) -> bool {
        self.event_loop.is_wayland()
    }
}

/// Additional methods on [`EventLoopBuilder`] that are specific to Wayland.
pub trait EventLoopBuilderExtWayland {
    /// Force using Wayland.
    fn with_wayland(&mut self) -> &mut Self;

    /// Whether to allow the event loop to be created off of the main thread.
    ///
    /// By default, the window is only allowed to be created on the main
    /// thread, to make platform compatibility easier.
    fn with_any_thread(&mut self, any_thread: bool) -> &mut Self;
}

impl<T> EventLoopBuilderExtWayland for EventLoopBuilder<T> {
    #[inline]
    fn with_wayland(&mut self) -> &mut Self {
        self.platform_specific.forced_backend = Some(crate::platform_impl::Backend::Wayland);
        self
    }

    #[inline]
    fn with_any_thread(&mut self, any_thread: bool) -> &mut Self {
        self.platform_specific.any_thread = any_thread;
        self
    }
}

/// Additional methods on [`Window`] that are specific to Wayland.
///
/// [`Window`]: crate::window::Window
pub trait WindowExtWayland {
    /// Returns `xdg_toplevel` of the window or [`None`] if the window is X11 window.
    fn xdg_toplevel(&self) -> Option<NonNull<c_void>>;
}

impl WindowExtWayland for Window {
    #[inline]
    fn xdg_toplevel(&self) -> Option<NonNull<c_void>> {
        #[allow(clippy::single_match)]
        match &self.window {
            #[cfg(x11_platform)]
            crate::platform_impl::Window::X(_) => None,
            #[cfg(wayland_platform)]
            crate::platform_impl::Window::Wayland(window) => window.xdg_toplevel(),
        }
    }
}

/// Additional methods on [`WindowAttributes`] that are specific to Wayland.
pub trait WindowAttributesExtWayland {
    /// Build window with the given name.
    ///
    /// The `general` name sets an application ID, which should match the `.desktop`
    /// file distributed with your program. The `instance` is a `no-op`.
    ///
    /// For details about application ID conventions, see the
    /// [Desktop Entry Spec](https://specifications.freedesktop.org/desktop-entry-spec/desktop-entry-spec-latest.html#desktop-file-id)
    fn with_name(self, general: impl Into<String>, instance: impl Into<String>) -> Self;

    /// MiniceOS patch: build the window over another client's window. See [`ForeignParent`].
    fn with_foreign_parent(self, parent: ForeignParent) -> Self;
}

impl WindowAttributesExtWayland for WindowAttributes {
    #[inline]
    fn with_name(mut self, general: impl Into<String>, instance: impl Into<String>) -> Self {
        self.platform_specific.name =
            Some(crate::platform_impl::ApplicationName::new(general.into(), instance.into()));
        self
    }

    #[inline]
    fn with_foreign_parent(mut self, parent: ForeignParent) -> Self {
        self.platform_specific.foreign_parent = Some(parent);
        self
    }
}

/// MiniceOS patch: another client's window that a new window belongs to, as a portal dialog belongs to the app that
/// asked for it.
///
/// `handle` is an xdg-foreign v2 handle the other client exported (`zxdg_exporter_v2`); a portal passes it as
/// `parent_window = "wayland:HANDLE"`. Before the window's initial commit, winit imports it
/// (`zxdg_importer_v2.import_toplevel`) and calls `zxdg_imported_v2.set_parent_of` on the window's surface, so the
/// compositor keeps the window above its parent. It also makes the window a dialog of it (xdg-dialog-v1
/// `get_xdg_dialog`), which is what makes KWin centre it on the parent, and with `modal` a modal one (`set_modal`):
/// KWin then dims the parent (its "Dialog Parent" effect). The link lasts
/// as long as the window. A compositor without xdg-foreign ignores it (and then the modal hint too); a stale handle
/// leaves the window on its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForeignParent {
    pub handle: String,
    pub modal: bool,
}

static NEXT_FOREIGN_PARENT: std::sync::Mutex<Option<ForeignParent>> = std::sync::Mutex::new(None);

/// MiniceOS patch: the foreign parent of the next window created without
/// [`WindowAttributesExtWayland::with_foreign_parent`], for toolkits that build the `WindowAttributes` themselves
/// (iced). The next Wayland window takes it; later windows have none again. `None` clears it.
pub fn set_foreign_parent_of_next_window(parent: Option<ForeignParent>) {
    *NEXT_FOREIGN_PARENT.lock().unwrap_or_else(|e| e.into_inner()) = parent;
}

/// The foreign parent a new window gets: its own attribute, else the one set for the next window.
pub(crate) fn take_foreign_parent(own: Option<ForeignParent>) -> Option<ForeignParent> {
    own.or_else(|| NEXT_FOREIGN_PARENT.lock().unwrap_or_else(|e| e.into_inner()).take())
}

/// Additional methods on `MonitorHandle` that are specific to Wayland.
pub trait MonitorHandleExtWayland {
    /// Returns the inner identifier of the monitor.
    fn native_id(&self) -> u32;
}

impl MonitorHandleExtWayland for MonitorHandle {
    #[inline]
    fn native_id(&self) -> u32 {
        self.inner.native_identifier()
    }
}
