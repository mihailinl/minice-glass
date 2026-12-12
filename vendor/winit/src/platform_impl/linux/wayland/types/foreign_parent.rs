//! MiniceOS patch: a window over another client's window (xdg-foreign v2) and a modal dialog (xdg-dialog-v1).
//!
//! A portal's dialog runs in its own process and gets the asking app's window as an exported xdg-foreign handle. Both
//! requests are made before the window's initial commit: the compositor places a window when it first maps, so a
//! parent that arrives later stacks the dialog over the app but leaves it centred on the screen.

use sctk::globals::GlobalData;
use sctk::reexports::client::globals::GlobalList;
use sctk::reexports::client::protocol::wl_surface::WlSurface;
use sctk::reexports::client::{delegate_dispatch, Connection, Dispatch, Proxy, QueueHandle};
use sctk::reexports::protocols::xdg::shell::client::xdg_toplevel::XdgToplevel;
use tracing::warn;
use wayland_protocols::xdg::dialog::v1::client::xdg_dialog_v1::XdgDialogV1;
use wayland_protocols::xdg::dialog::v1::client::xdg_wm_dialog_v1::XdgWmDialogV1;
use wayland_protocols::xdg::foreign::zv2::client::zxdg_imported_v2::{self, ZxdgImportedV2};
use wayland_protocols::xdg::foreign::zv2::client::zxdg_importer_v2::ZxdgImporterV2;

use crate::platform::wayland::ForeignParent;
use crate::platform_impl::wayland::state::WinitState;

/// The globals, each optional: a compositor without xdg-dialog still places the window over its parent.
#[derive(Debug, Default)]
pub struct ForeignParentState {
    importer: Option<ZxdgImporterV2>,
    wm_dialog: Option<XdgWmDialogV1>,
}

/// What a window holds while it lives: dropping it unparents the window and drops the modal hint.
#[derive(Debug)]
pub struct ForeignParentLink {
    imported: Option<ZxdgImportedV2>,
    dialog: Option<XdgDialogV1>,
}

impl Drop for ForeignParentLink {
    fn drop(&mut self) {
        if let Some(dialog) = self.dialog.take() {
            dialog.destroy();
        }
        if let Some(imported) = self.imported.take() {
            imported.destroy();
        }
    }
}

impl ForeignParentState {
    pub fn new(globals: &GlobalList, queue_handle: &QueueHandle<WinitState>) -> Self {
        Self {
            importer: globals.bind(queue_handle, 1..=1, GlobalData).ok(),
            wm_dialog: globals.bind(queue_handle, 1..=1, GlobalData).ok(),
        }
    }

    /// Make `surface` (the window's, before its initial commit) a child of `parent` and a dialog of it, modal when
    /// asked.
    /// `None` when the compositor has no xdg-foreign: then the window is not a dialog of anything (a modal hint
    /// without a parent would dim nothing and could block the app's own windows).
    pub fn attach<D>(
        &self,
        parent: &ForeignParent,
        surface: &WlSurface,
        toplevel: &XdgToplevel,
        queue_handle: &QueueHandle<D>,
    ) -> Option<ForeignParentLink>
    where
        D: Dispatch<ZxdgImportedV2, ()> + Dispatch<XdgDialogV1, ()> + 'static,
    {
        let Some(importer) = self.importer.as_ref() else {
            warn!("no zxdg_importer_v2: the window is not placed over its parent");
            return None;
        };
        let imported = importer.import_toplevel(parent.handle.clone(), queue_handle, ());
        imported.set_parent_of(surface);
        // A dialog of that window, modal or not: KWin centres a window on its parent only when it is a dialog (a
        // foreign parent alone keeps it above the parent but places it like any window).
        let dialog = self.wm_dialog.as_ref().map(|wm_dialog| {
            let dialog = wm_dialog.get_xdg_dialog(toplevel, queue_handle, ());
            if parent.modal {
                dialog.set_modal();
            }
            dialog
        });
        if dialog.is_none() {
            warn!("no xdg_wm_dialog_v1: the window is not a dialog of its parent");
        }
        Some(ForeignParentLink { imported: Some(imported), dialog })
    }
}

impl Dispatch<ZxdgImporterV2, GlobalData, WinitState> for ForeignParentState {
    fn event(
        _: &mut WinitState,
        _: &ZxdgImporterV2,
        _: <ZxdgImporterV2 as Proxy>::Event,
        _: &GlobalData,
        _: &Connection,
        _: &QueueHandle<WinitState>,
    ) {
    }
}

impl Dispatch<ZxdgImportedV2, (), WinitState> for ForeignParentState {
    fn event(
        _: &mut WinitState,
        _: &ZxdgImportedV2,
        event: zxdg_imported_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<WinitState>,
    ) {
        // A stale handle (the app's window is gone) or the parent closing: the window stays, on its own.
        if let zxdg_imported_v2::Event::Destroyed = event {
            warn!("the foreign parent window is gone");
        }
    }
}

impl Dispatch<XdgWmDialogV1, GlobalData, WinitState> for ForeignParentState {
    fn event(
        _: &mut WinitState,
        _: &XdgWmDialogV1,
        _: <XdgWmDialogV1 as Proxy>::Event,
        _: &GlobalData,
        _: &Connection,
        _: &QueueHandle<WinitState>,
    ) {
    }
}

impl Dispatch<XdgDialogV1, (), WinitState> for ForeignParentState {
    fn event(
        _: &mut WinitState,
        _: &XdgDialogV1,
        _: <XdgDialogV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<WinitState>,
    ) {
    }
}

delegate_dispatch!(WinitState: [ZxdgImporterV2: GlobalData] => ForeignParentState);
delegate_dispatch!(WinitState: [ZxdgImportedV2: ()] => ForeignParentState);
delegate_dispatch!(WinitState: [XdgWmDialogV1: GlobalData] => ForeignParentState);
delegate_dispatch!(WinitState: [XdgDialogV1: ()] => ForeignParentState);

#[cfg(test)]
mod tests {
    use super::ForeignParentState;
    use crate::platform::wayland::{
        set_foreign_parent_of_next_window, take_foreign_parent, ForeignParent,
    };
    use crate::platform_impl::wayland::test_client::TestClient;
    use sctk::reexports::client::Proxy;

    // Request opcodes (protocol order).
    const IMPORT_TOPLEVEL: u16 = 1; // zxdg_importer_v2
    const SET_PARENT_OF: u16 = 1; // zxdg_imported_v2
    const GET_XDG_DIALOG: u16 = 1; // xdg_wm_dialog_v1
    const SET_MODAL: u16 = 1; // xdg_dialog_v1
    const DESTROY: u16 = 0; // all four

    fn parent(modal: bool) -> ForeignParent {
        ForeignParent { handle: "abc-123".into(), modal }
    }

    #[test]
    fn a_modal_dialog_imports_its_parent_and_says_modal() {
        let client = TestClient::new();
        let (surface, toplevel) = client.toplevel();
        let state = ForeignParentState {
            importer: Some(client.importer()),
            wm_dialog: Some(client.wm_dialog()),
        };
        client.sent_requests(); // the setup
        let link = state.attach(&parent(true), &surface, &toplevel, &client.qh).expect("linked");
        let imported = link.imported.as_ref().unwrap().id().protocol_id();
        let dialog = link.dialog.as_ref().unwrap().id().protocol_id();
        let importer = state.importer.as_ref().unwrap().id().protocol_id();
        let wm_dialog = state.wm_dialog.as_ref().unwrap().id().protocol_id();
        assert_eq!(
            client.sent_requests(),
            [
                (importer, IMPORT_TOPLEVEL),
                (imported, SET_PARENT_OF),
                (wm_dialog, GET_XDG_DIALOG),
                (dialog, SET_MODAL),
            ]
        );
        assert!(client.request_names(1, surface.id().protocol_id()), "set_parent_of names this window");
        assert!(client.request_names(2, toplevel.id().protocol_id()), "the dialog is this toplevel");

        drop(link);
        assert_eq!(client.sent_requests(), [(dialog, DESTROY), (imported, DESTROY)]);
    }

    #[test]
    fn a_dialog_that_is_not_modal_is_still_a_dialog_of_its_parent() {
        let client = TestClient::new();
        let (surface, toplevel) = client.toplevel();
        let state = ForeignParentState {
            importer: Some(client.importer()),
            wm_dialog: Some(client.wm_dialog()),
        };
        client.sent_requests();
        let link = state.attach(&parent(false), &surface, &toplevel, &client.qh).expect("linked");
        assert!(link.dialog.is_some());
        let ops: Vec<u16> = client.sent_requests().into_iter().map(|(_, op)| op).collect();
        assert_eq!(ops, [IMPORT_TOPLEVEL, SET_PARENT_OF, GET_XDG_DIALOG], "no set_modal");
    }

    #[test]
    fn without_xdg_dialog_the_window_still_gets_its_parent() {
        let client = TestClient::new();
        let (surface, toplevel) = client.toplevel();
        let state = ForeignParentState { importer: Some(client.importer()), wm_dialog: None };
        client.sent_requests();
        let link = state.attach(&parent(true), &surface, &toplevel, &client.qh).expect("linked");
        assert!(link.dialog.is_none());
        let ops: Vec<u16> = client.sent_requests().into_iter().map(|(_, op)| op).collect();
        assert_eq!(ops, [IMPORT_TOPLEVEL, SET_PARENT_OF]);
    }

    #[test]
    fn without_xdg_foreign_there_is_no_parent_and_no_modal_hint() {
        let client = TestClient::new();
        let (surface, toplevel) = client.toplevel();
        let state = ForeignParentState { importer: None, wm_dialog: Some(client.wm_dialog()) };
        client.sent_requests();
        assert!(state.attach(&parent(true), &surface, &toplevel, &client.qh).is_none());
        assert_eq!(client.sent_requests(), []);
    }

    #[test]
    fn the_next_window_takes_the_parent_once_and_its_own_attribute_wins() {
        set_foreign_parent_of_next_window(Some(parent(true)));
        let own = ForeignParent { handle: "own".into(), modal: false };
        assert_eq!(take_foreign_parent(Some(own.clone())), Some(own));
        assert_eq!(take_foreign_parent(None), Some(parent(true)));
        assert_eq!(take_foreign_parent(None), None);
        set_foreign_parent_of_next_window(Some(parent(false)));
        set_foreign_parent_of_next_window(None);
        assert_eq!(take_foreign_parent(None), None);
    }
}
