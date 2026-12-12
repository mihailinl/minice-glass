//! MiniceOS patch, tests only: a Wayland client whose objects can be created and released without a compositor, to
//! check what winit does with the proxies wayland-client hands to an event that was queued before the app released
//! its object (a monitor, a pointer, a touch screen or a keyboard that went away while the app was busy).
//!
//! The other end of the socket is never read: requests only fill the buffer, and creating, binding and releasing an
//! object is decided on the client side, which is all these tests need.

use std::io::Read;
use std::os::unix::net::UnixStream;
use std::sync::Mutex;

use sctk::output::OutputData;
use sctk::reexports::client::protocol::wl_output::WlOutput;
use sctk::reexports::client::protocol::wl_registry::WlRegistry;
use sctk::reexports::client::protocol::wl_seat::WlSeat;
use sctk::reexports::client::protocol::wl_touch::WlTouch;
use sctk::reexports::client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle};
use sctk::reexports::client::protocol::wl_compositor::WlCompositor;
use sctk::reexports::client::protocol::wl_surface::WlSurface;
use sctk::reexports::protocols::xdg::shell::client::xdg_surface::XdgSurface;
use sctk::reexports::protocols::xdg::shell::client::xdg_toplevel::XdgToplevel;
use sctk::reexports::protocols::xdg::shell::client::xdg_wm_base::XdgWmBase;
use sctk::seat::touch::TouchData;
use wayland_protocols::xdg::dialog::v1::client::xdg_dialog_v1::XdgDialogV1;
use wayland_protocols::xdg::dialog::v1::client::xdg_wm_dialog_v1::XdgWmDialogV1;
use wayland_protocols::xdg::foreign::zv2::client::zxdg_imported_v2::ZxdgImportedV2;
use wayland_protocols::xdg::foreign::zv2::client::zxdg_importer_v2::ZxdgImporterV2;

pub(crate) struct Client;

macro_rules! ignore_events {
    ($($interface:ty => $data:ty),* $(,)?) => {$(
        impl Dispatch<$interface, $data> for Client {
            fn event(
                _: &mut Self,
                _: &$interface,
                _: <$interface as Proxy>::Event,
                _: &$data,
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
            }
        }
    )*};
}

ignore_events!(
    WlRegistry => (), WlOutput => OutputData, WlSeat => (), WlTouch => TouchData,
    WlCompositor => (), WlSurface => (), XdgWmBase => (), XdgSurface => (), XdgToplevel => (),
    ZxdgImporterV2 => (), ZxdgImportedV2 => (), XdgWmDialogV1 => (), XdgDialogV1 => (),
);

pub(crate) struct TestClient {
    pub conn: Connection,
    pub qh: QueueHandle<Client>,
    registry: WlRegistry,
    _queue: EventQueue<Client>,
    compositor_end: Mutex<UnixStream>,
    /// The arguments of each request the last [`Self::sent_requests`] read.
    args: Mutex<Vec<Vec<u8>>>,
}

impl TestClient {
    pub fn new() -> Self {
        let (client_end, compositor_end) = UnixStream::pair().expect("socketpair");
        let conn = Connection::from_socket(client_end).expect("wayland connection on a socketpair");
        let queue = conn.new_event_queue();
        let qh = queue.handle();
        let registry = conn.display().get_registry(&qh, ());
        compositor_end.set_nonblocking(true).expect("nonblocking");
        Self {
            conn,
            qh,
            registry,
            _queue: queue,
            compositor_end: Mutex::new(compositor_end),
            args: Mutex::new(Vec::new()),
        }
    }

    /// A `wl_output` bound the way sctk binds it (`OutputData::new(name)`, so its info's `id` is `name`).
    pub fn output(&self, name: u32) -> WlOutput {
        self.registry.bind::<WlOutput, _, _>(name, 4, &self.qh, OutputData::new(name))
    }

    pub fn seat(&self, name: u32) -> WlSeat {
        self.registry.bind::<WlSeat, _, _>(name, 7, &self.qh, ())
    }

    /// The proxy an event dispatched now gets for `object`: wayland-client builds it from the object's id at dispatch
    /// time, so once the app has released the object it has no user data.
    pub fn as_dispatched<I: Proxy>(&self, object: &I) -> I {
        I::from_id(&self.conn, object.id()).expect("an id of the right interface")
    }

    /// A surface with an xdg_toplevel role, not committed.
    pub fn toplevel(&self) -> (WlSurface, XdgToplevel) {
        let compositor = self.registry.bind::<WlCompositor, _, _>(1, 6, &self.qh, ());
        let wm_base = self.registry.bind::<XdgWmBase, _, _>(2, 6, &self.qh, ());
        let surface = compositor.create_surface(&self.qh, ());
        let xdg_surface = wm_base.get_xdg_surface(&surface, &self.qh, ());
        let toplevel = xdg_surface.get_toplevel(&self.qh, ());
        (surface, toplevel)
    }

    pub fn importer(&self) -> ZxdgImporterV2 {
        self.registry.bind::<ZxdgImporterV2, _, _>(3, 1, &self.qh, ())
    }

    pub fn wm_dialog(&self) -> XdgWmDialogV1 {
        self.registry.bind::<XdgWmDialogV1, _, _>(4, 1, &self.qh, ())
    }

    /// The requests written to the compositor since the last call, as (object id, opcode), in order.
    pub fn sent_requests(&self) -> Vec<(u32, u16)> {
        self.conn.flush().expect("flush");
        let mut bytes = Vec::new();
        let mut buf = [0u8; 4096];
        let mut end = self.compositor_end.lock().unwrap();
        while let Ok(n @ 1..) = end.read(&mut buf) {
            bytes.extend_from_slice(&buf[..n]);
        }
        let mut out = Vec::new();
        let mut args = self.args.lock().unwrap();
        args.clear();
        let mut at = 0;
        while at + 8 <= bytes.len() {
            let word = |i: usize| u32::from_ne_bytes(bytes[i..i + 4].try_into().unwrap());
            let (object, size_opcode) = (word(at), word(at + 4));
            let size = (size_opcode >> 16) as usize;
            out.push((object, (size_opcode & 0xffff) as u16));
            args.push(bytes[at + 8..at + size].to_vec());
            at += size;
        }
        out
    }

    /// Whether request `index` of the last [`Self::sent_requests`] had `object` as its last argument.
    pub fn request_names(&self, index: usize, object: u32) -> bool {
        self.args.lock().unwrap()[index].ends_with(&object.to_ne_bytes())
    }
}

