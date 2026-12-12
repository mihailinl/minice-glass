//! MiniceOS patch, tests only: a Wayland client whose objects can be created and released without a compositor, to
//! check what winit does with the proxies wayland-client hands to an event that was queued before the app released
//! its object (a monitor, a pointer, a touch screen or a keyboard that went away while the app was busy).
//!
//! The other end of the socket is never read: requests only fill the buffer, and creating, binding and releasing an
//! object is decided on the client side, which is all these tests need.

use std::os::unix::net::UnixStream;

use sctk::output::OutputData;
use sctk::reexports::client::protocol::wl_output::WlOutput;
use sctk::reexports::client::protocol::wl_registry::WlRegistry;
use sctk::reexports::client::protocol::wl_seat::WlSeat;
use sctk::reexports::client::protocol::wl_touch::WlTouch;
use sctk::reexports::client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle};
use sctk::seat::touch::TouchData;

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

ignore_events!(WlRegistry => (), WlOutput => OutputData, WlSeat => (), WlTouch => TouchData);

pub(crate) struct TestClient {
    pub conn: Connection,
    pub qh: QueueHandle<Client>,
    registry: WlRegistry,
    _queue: EventQueue<Client>,
    _compositor_end: UnixStream,
}

impl TestClient {
    pub fn new() -> Self {
        let (client_end, compositor_end) = UnixStream::pair().expect("socketpair");
        let conn = Connection::from_socket(client_end).expect("wayland connection on a socketpair");
        let queue = conn.new_event_queue();
        let qh = queue.handle();
        let registry = conn.display().get_registry(&qh, ());
        Self { conn, qh, registry, _queue: queue, _compositor_end: compositor_end }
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
}
