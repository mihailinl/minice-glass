//! Window effects a client-side-decorated app asks the compositor for:
//! - background blur behind a region: `ext_background_effect_manager_v1` (staging; KWin 6.5+, the only one KWin 6.8
//!   still offers) or `org_kde_kwin_blur_manager` (older KWin). [`WindowFx::can_blur`] says whether either exists;
//!   without one the app should paint opaque instead of translucent (sharp wallpaper behind glass looks broken);
//! - a drop shadow drawn by KWin around the window (`org_kde_kwin_shadow`, 8 tiles, offsets outside the surface).
//!   The window geometry stays the surface, so snapping, tiling and screen edges behave as for any window.
//!
//! It binds its own objects on the app's Wayland connection (winit exposes none of these). Copied from MiniceOS's
//! minice-ui `window_fx`; the shadow is now the handoff's two-layer CSS shadow.
#![allow(clippy::too_many_arguments)]

use raw_window_handle::{RawDisplayHandle, RawWindowHandle};
use std::os::fd::{AsFd, FromRawFd, OwnedFd};
use std::sync::Mutex;
use wayland_client::globals::{registry_queue_init, GlobalListContents};
use wayland_client::protocol::wl_buffer::{self, WlBuffer};
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_region::WlRegion;
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::protocol::wl_shm::{self, WlShm};
use wayland_client::protocol::wl_shm_pool::WlShmPool;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum};
use wayland_protocols::ext::background_effect::v1::client::ext_background_effect_manager_v1::{self, ExtBackgroundEffectManagerV1};
use wayland_protocols::ext::background_effect::v1::client::ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1;
use wayland_protocols_plasma::blur::client::org_kde_kwin_blur::OrgKdeKwinBlur;
use wayland_protocols_plasma::blur::client::org_kde_kwin_blur_manager::OrgKdeKwinBlurManager;
use wayland_protocols_plasma::shadow::client::org_kde_kwin_shadow::OrgKdeKwinShadow;
use wayland_protocols_plasma::shadow::client::org_kde_kwin_shadow_manager::OrgKdeKwinShadowManager;

#[derive(Default)]
struct State {
    /// ext_background_effect capabilities (bit 1 = blur)
    caps: u32,
}

enum Blur {
    Ext(ExtBackgroundEffectSurfaceV1),
    Kde(OrgKdeKwinBlur),
}

struct Shadow {
    _obj: OrgKdeKwinShadow,
    _buffers: Vec<WlBuffer>,
    _pool: WlShmPool,
    _fd: OwnedFd,
}

pub struct WindowFx {
    conn: Connection,
    qh: QueueHandle<State>,
    queue: Mutex<(EventQueue<State>, State)>,
    surface: WlSurface,
    compositor: Option<WlCompositor>,
    blur: Option<Blur>,
    shm: Option<WlShm>,
    shadow_mgr: Option<OrgKdeKwinShadowManager>,
    shadow: Mutex<Option<Shadow>>,
}

impl std::fmt::Debug for WindowFx {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "WindowFx {{ blur: {}, shadow: {} }}", self.can_blur(), self.shadow_mgr.is_some())
    }
}

impl WindowFx {
    /// Attach to a window's Wayland surface. None on X11.
    pub fn attach(w: &dyn iced::window::Window) -> Option<WindowFx> {
        let RawDisplayHandle::Wayland(d) = w.display_handle().ok()?.as_raw() else { return None };
        let RawWindowHandle::Wayland(h) = w.window_handle().ok()?.as_raw() else { return None };
        // SAFETY: winit's display pointer outlives the window and this object (dropped with the window); a foreign
        // backend never closes it.
        let backend = unsafe { wayland_backend::client::Backend::from_foreign_display(d.display.as_ptr().cast()) };
        let conn = Connection::from_backend(backend);
        let (globals, mut queue) = registry_queue_init::<State>(&conn).ok()?;
        let qh = queue.handle();
        // SAFETY: winit's wl_surface pointer, valid while the window lives.
        let sid = unsafe { wayland_backend::client::ObjectId::from_ptr(WlSurface::interface(), h.surface.as_ptr().cast()) }.ok()?;
        let surface = WlSurface::from_id(&conn, sid).ok()?;
        let compositor: Option<WlCompositor> = globals.bind(&qh, 1..=4, ()).ok();
        let shm: Option<WlShm> = globals.bind(&qh, 1..=1, ()).ok();
        let shadow_mgr: Option<OrgKdeKwinShadowManager> = globals.bind(&qh, 1..=2, ()).ok();
        let mut state = State::default();
        let ext: Option<ExtBackgroundEffectManagerV1> = globals.bind(&qh, 1..=1, ()).ok();
        if ext.is_some() {
            // the capabilities event follows the bind
            queue.roundtrip(&mut state).ok()?;
        }
        let blur = match ext {
            Some(m) if state.caps & 1 != 0 => Some(Blur::Ext(m.get_background_effect(&surface, &qh, ()))),
            _ => globals.bind::<OrgKdeKwinBlurManager, _, _>(&qh, 1..=1, ()).ok().map(|m| Blur::Kde(m.create(&surface, &qh, ()))),
        };
        Some(WindowFx { conn, qh, queue: Mutex::new((queue, state)), surface, compositor, blur, shm, shadow_mgr, shadow: Mutex::new(None) })
    }

    /// The compositor blurs behind a region we name.
    pub fn can_blur(&self) -> bool {
        self.blur.is_some()
    }

    /// The compositor draws a shadow we hand it.
    pub fn can_shadow(&self) -> bool {
        self.shadow_mgr.is_some() && self.shm.is_some()
    }

    /// Blur behind these surface-local rectangles (x, y, w, h); empty = no blur. Applies on the next frame.
    pub fn set_blur(&self, rects: &[(i32, i32, i32, i32)]) {
        let (Some(blur), Some(c)) = (&self.blur, &self.compositor) else { return };
        let region = (!rects.is_empty()).then(|| {
            let r = c.create_region(&self.qh, ());
            for &(x, y, w, h) in rects {
                r.add(x, y, w, h);
            }
            r
        });
        match blur {
            Blur::Ext(e) => e.set_blur_region(region.as_ref()),
            Blur::Kde(k) => {
                k.set_region(region.as_ref());
                k.commit();
            }
        }
        if let Some(r) = region {
            r.destroy();
        }
        self.flush();
    }

    /// Hand the compositor the window's drop shadow (handoff §2: `0 2px 6px rgba(4,5,8,.16), 0 30px 70px -22px
    /// rgba(4,5,8,.7)`) around a window with corner radius `radius` (logical px).
    pub fn set_shadow(&self, radius: f32) -> bool {
        let (Some(mgr), Some(shm)) = (&self.shadow_mgr, &self.shm) else { return false };
        let t = ShadowTiles::new(radius, &WINDOW_SHADOW);
        let bytes: usize = t.tiles.iter().map(|(w, h, _)| (w * h * 4) as usize).sum();
        // SAFETY: plain syscall; the name is a NUL-terminated literal.
        let raw = unsafe { libc::memfd_create(c"minice-shadow".as_ptr(), libc::MFD_CLOEXEC) };
        if raw < 0 {
            return false;
        }
        // SAFETY: memfd_create returned a fresh descriptor we own.
        let fd = unsafe { OwnedFd::from_raw_fd(raw) };
        let Ok(dup) = fd.try_clone() else { return false };
        let mut file = std::fs::File::from(dup);
        {
            use std::io::Write;
            let mut all = Vec::with_capacity(bytes);
            for (_, _, px) in &t.tiles {
                all.extend_from_slice(px);
            }
            if file.write_all(&all).is_err() {
                return false;
            }
        }
        let pool = shm.create_pool(fd.as_fd(), bytes as i32, &self.qh, ());
        let mut off = 0i32;
        let mut buffers = Vec::new();
        for (w, h, _) in &t.tiles {
            buffers.push(pool.create_buffer(off, *w as i32, *h as i32, *w as i32 * 4, wl_shm::Format::Argb8888, &self.qh, ()));
            off += (w * h * 4) as i32;
        }
        let s = mgr.create(&self.surface, &self.qh, ());
        // tile order in ShadowTiles: tl, t, tr, r, br, b, bl, l
        s.attach_top_left(&buffers[0]);
        s.attach_top(&buffers[1]);
        s.attach_top_right(&buffers[2]);
        s.attach_right(&buffers[3]);
        s.attach_bottom_right(&buffers[4]);
        s.attach_bottom(&buffers[5]);
        s.attach_bottom_left(&buffers[6]);
        s.attach_left(&buffers[7]);
        let [l, tp, r, b] = t.margins;
        s.set_left_offset(l as f64);
        s.set_top_offset(tp as f64);
        s.set_right_offset(r as f64);
        s.set_bottom_offset(b as f64);
        s.commit();
        self.flush();
        if let Ok(mut g) = self.shadow.lock() {
            *g = Some(Shadow { _obj: s, _buffers: buffers, _pool: pool, _fd: fd });
        }
        true
    }

    /// Drop the shadow (a maximised or fullscreen window has none).
    pub fn clear_shadow(&self) {
        if let Ok(mut g) = self.shadow.lock() {
            if let Some(sh) = g.take() {
                if let Some(mgr) = &self.shadow_mgr {
                    mgr.unset(&self.surface);
                }
                drop(sh);
            }
        }
        self.flush();
    }

    fn flush(&self) {
        if let Ok(mut q) = self.queue.lock() {
            let (queue, state) = &mut *q;
            let _ = queue.dispatch_pending(state);
        }
        let _ = self.conn.flush();
    }
}

/// One CSS box-shadow layer: offset y, blur radius, spread, opacity of the shadow colour (`rgb(4, 5, 8)`).
#[derive(Clone, Copy, Debug)]
pub struct Layer {
    pub dy: f32,
    pub blur: f32,
    pub spread: f32,
    pub alpha: f32,
}

/// The window shadow of handoff §2.
pub const WINDOW_SHADOW: [Layer; 2] = [Layer { dy: 2.0, blur: 6.0, spread: 0.0, alpha: 0.16 }, Layer { dy: 30.0, blur: 70.0, spread: -22.0, alpha: 0.7 }];

/// The eight shadow tiles (premultiplied ARGB8888 little-endian) for KWin's shadow protocol, cut from one image of a
/// small template window: corners are anchored at the outer corners and edges (1 px) are stretched between them.
/// Under the window itself the shadow is cut out, so translucent parts of the window do not darken.
pub struct ShadowTiles {
    /// How far the shadow reaches outside the window: left, top, right, bottom.
    pub margins: [u32; 4],
    /// tl, t, tr, r, br, b, bl, l: (width, height, pixels)
    pub tiles: Vec<(u32, u32, Vec<u8>)>,
}

impl ShadowTiles {
    pub fn new(radius: f32, layers: &[Layer]) -> ShadowTiles {
        // how far each side reaches: the blur radius plus the spread, plus the offset on the bottom (minus on top)
        let side = layers.iter().map(|l| (l.blur + l.spread).max(0.0)).fold(0.0f32, f32::max).ceil() as u32;
        let top = layers.iter().map(|l| (l.blur + l.spread - l.dy).max(0.0)).fold(0.0f32, f32::max).ceil() as u32;
        let bottom = layers.iter().map(|l| (l.blur + l.spread + l.dy).max(0.0)).fold(0.0f32, f32::max).ceil() as u32;
        let max_dy = layers.iter().map(|l| l.dy.abs()).fold(0.0f32, f32::max);
        let k = (radius.ceil() as u32 + max_dy.ceil() as u32 + 8).max(16);
        let wt = 2 * k + 1;
        let (ml, mt, mr, mb) = (side, top, side, bottom);
        let (cw, ch) = (ml + wt + mr, mt + wt + mb);
        let a = |x: u32, y: u32| shadow_alpha(x as f32 + 0.5 - ml as f32, y as f32 + 0.5 - mt as f32, wt as f32, radius, layers);
        let cut = |x0: u32, x1: u32, y0: u32, y1: u32| {
            let mut px = Vec::with_capacity(((x1 - x0) * (y1 - y0) * 4) as usize);
            for y in y0..y1 {
                for x in x0..x1 {
                    let v = a(x, y);
                    let s = |c: u8| (c as f32 * v).round() as u8;
                    px.extend_from_slice(&[s(8), s(5), s(4), (v * 255.0).round() as u8]); // B G R A, premultiplied
                }
            }
            (x1 - x0, y1 - y0, px)
        };
        let (ex0, ex1) = (ml + k, ml + k + 1);
        let (ey0, ey1) = (mt + k, mt + k + 1);
        let tiles = vec![
            cut(0, ex0, 0, ey0),
            cut(ex0, ex1, 0, ey0),
            cut(ex1, cw, 0, ey0),
            cut(ex1, cw, ey0, ey1),
            cut(ex1, cw, ey1, ch),
            cut(ex0, ex1, ey1, ch),
            cut(0, ex0, ey1, ch),
            cut(0, ex0, ey0, ey1),
        ];
        ShadowTiles { margins: [ml, mt, mr, mb], tiles }
    }
}

/// Signed distance from (x, y) to the rectangle [x0, x0 + w] x [y0, y0 + h] with corner radius r (negative inside).
fn rounded_sdf(x: f32, y: f32, x0: f32, y0: f32, w: f32, h: f32, r: f32) -> f32 {
    let r = r.max(0.0).min(w / 2.0).min(h / 2.0);
    let (cx, cy) = (x0 + w / 2.0, y0 + h / 2.0);
    let (qx, qy) = ((x - cx).abs() - (w / 2.0 - r), (y - cy).abs() - (h / 2.0 - r));
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    outside + qx.max(qy).min(0.0) - r
}

/// erfc, Abramowitz-Stegun 7.1.26 (|error| < 1.5e-7).
fn erfc(x: f32) -> f32 {
    let z = x.abs() as f64;
    let t = 1.0 / (1.0 + 0.3275911 * z);
    let y = t * (0.254829592 + t * (-0.284496736 + t * (1.421413741 + t * (-1.453152027 + t * 1.061405429)))) * (-z * z).exp();
    (if x >= 0.0 { y } else { 2.0 - y }) as f32
}

/// Shadow opacity at (x, y) relative to the top-left of a `size` square window: every layer is the window shape moved
/// down by `dy`, grown by `spread` and blurred by a Gaussian of sigma = blur / 2 (as CSS does); layers stack like
/// paint. Zero under the window.
fn shadow_alpha(x: f32, y: f32, size: f32, r: f32, layers: &[Layer]) -> f32 {
    let inside = rounded_sdf(x, y, 0.0, 0.0, size, size, r);
    let hole = (inside + 0.5).clamp(0.0, 1.0);
    let mut keep = 1.0f32;
    for l in layers {
        let d = rounded_sdf(x, y - l.dy, -l.spread, -l.spread, size + 2.0 * l.spread, size + 2.0 * l.spread, r + l.spread);
        let sigma = (l.blur / 2.0).max(0.5);
        let cover = 0.5 * erfc(d / (sigma * std::f32::consts::SQRT_2));
        keep *= 1.0 - l.alpha * cover;
    }
    (1.0 - keep) * hole
}

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(_: &mut Self, _: &WlRegistry, _: <WlRegistry as Proxy>::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<ExtBackgroundEffectManagerV1, ()> for State {
    fn event(s: &mut Self, _: &ExtBackgroundEffectManagerV1, e: ext_background_effect_manager_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let ext_background_effect_manager_v1::Event::Capabilities { flags: WEnum::Value(f) } = e {
            s.caps = f.bits();
        }
    }
}

impl Dispatch<WlBuffer, ()> for State {
    fn event(_: &mut Self, _: &WlBuffer, _: wl_buffer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

macro_rules! no_events {
    ($($t:ty),*) => {$(
        impl Dispatch<$t, ()> for State {
            fn event(_: &mut Self, _: &$t, _: <$t as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
        }
    )*};
}
no_events!(WlCompositor, WlRegion, WlShm, WlShmPool, ExtBackgroundEffectSurfaceV1, OrgKdeKwinBlurManager, OrgKdeKwinBlur, OrgKdeKwinShadowManager, OrgKdeKwinShadow);

#[cfg(test)]
mod tests {
    use super::*;

    fn at(t: &ShadowTiles, i: usize, x: u32, y: u32) -> u8 {
        let (w, _, px) = &t.tiles[i];
        px[((y * w + x) * 4 + 3) as usize]
    }

    #[test]
    fn shadow_reaches_further_below_and_is_cut_out_under_the_window() {
        let t = ShadowTiles::new(20.0, &WINDOW_SHADOW);
        let [l, top, r, b] = t.margins;
        assert_eq!((l, top, r, b), (48, 18, 48, 78), "70 px blur, -22 spread, 30 px down");
        assert_eq!(t.tiles.len(), 8);
        assert_eq!((t.tiles[1].0, t.tiles[3].1, t.tiles[5].0, t.tiles[7].1), (1, 1, 1, 1));
        assert!(t.tiles.iter().all(|(w, h, px)| px.len() == (w * h * 4) as usize));
        // top edge column: transparent at the outer end, none under the window
        let top_h = t.tiles[1].1;
        assert!(at(&t, 1, 0, 0) <= 6, "the Gaussian's tail at 2 sigma is all but gone");
        assert_eq!(at(&t, 1, 0, top_h - 1), 0, "no shadow under the (translucent) window");
        // bottom edge: darkest some way below the window (the big layer is 30 px down)
        let k = top_h - top;
        let below = |d: u32| at(&t, 5, 0, k + d);
        assert!(below(20) > below(2) / 2 && below(20) > below(70), "{} {} {}", below(2), below(20), below(70));
        assert!(below(20) > at(&t, 1, 0, top - 4), "shadow falls downward");
        // inside the rounded corner: nothing
        assert_eq!(at(&t, 0, l + 14, top + 14), 0);
    }

    #[test]
    fn sdf_and_erfc() {
        assert!(rounded_sdf(10.0, 10.0, 0.0, 0.0, 20.0, 20.0, 4.0) < 0.0);
        assert!((rounded_sdf(-1.0, 10.0, 0.0, 0.0, 20.0, 20.0, 4.0) - 1.0).abs() < 1e-4);
        assert!(rounded_sdf(0.5, 0.5, 0.0, 0.0, 20.0, 20.0, 4.0) > 0.0, "the cut corner is outside");
        assert!((erfc(0.0) - 1.0).abs() < 1e-5 && erfc(3.0) < 1e-4 && (erfc(-3.0) - 2.0).abs() < 1e-4);
    }
}
