//! A window that belongs to another app's window: a portal's dialog over the app that asked for it (the file chooser).
//!
//! The app exports its window with xdg-foreign v2 and the portal passes the handle (`parent_window =
//! "wayland:HANDLE"`). Call [`set_for_next_window`] before iced opens the window: the vendored winit then imports the
//! handle and makes the new window a child of it before the window's first commit, so KWin places the dialog centred
//! on that window and keeps it above it. `modal` also marks it as a modal dialog (xdg-dialog-v1); KWin's "Dialog
//! Parent" effect (on by default) then dims the parent (brightness 60 %, saturation 40 %) until the dialog closes.
//!
//! iced builds winit's `WindowAttributes` itself, so this goes through a process-wide "next window" slot in the
//! vendored winit (`winit::platform::wayland::set_foreign_parent_of_next_window`, see vendor/README.md).

/// The next window the app opens belongs to the window exported as `handle` (an xdg-foreign v2 handle, without the
/// portal's `wayland:` prefix). Later windows are on their own again. On a compositor without xdg-foreign, or with a
/// stale handle, the window opens on its own.
pub fn set_for_next_window(handle: &str, modal: bool) {
    winit::platform::wayland::set_foreign_parent_of_next_window(Some(winit::platform::wayland::ForeignParent {
        handle: handle.to_string(),
        modal,
    }));
}
