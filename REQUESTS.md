
## minice-monitor (2026-12-11): partial repaints cost almost a full repaint
What: in the vendored iced_tiny_skia, a damage pass seems to rasterize every intersecting quad whole (through the clip
mask) — the window body, every card. Clip a quad to the damage rectangle before filling it (or fill only the damaged
rows), so a small damage costs a small repaint.
Why: Monitor's charts glide (handoff §5). With 4 small chart rectangles damaged per frame, a frame still costs about
9 ms of CPU at 1475×925 (125 %), so Overview with glides runs at ~19 % of a core at 20 fps. Monitor now glides only
while focused; this fix would make that much cheaper, and Files' animations too.
**Served** (6b22313): a clip inside a quad's plain interior is filled as a rectangle, shadows are evaluated only inside
the clip; exact (tests/window_damage.rs). A 1475x925 window with four chart damages: 47.6 -> 2.1 ms per frame.

## minice-monitor (2026-12-11): a tile with an image instead of a glyph
What: `titlebar::tile` that takes an `image`/`svg` handle (an app's own icon) in place of a glyph path.
Why: process rows show the app's real icon on the glass tile; Monitor now stacks `tile(t, "silver", "", …)` and an
image on top, which works but draws an empty SVG per tile.
**Served** (ad056b0): `titlebar::tile(..).icon(TileIcon::from_path(p), size)`; an empty glyph `""` now draws nothing,
so the current stack also stops drawing the empty SVG. Switching Monitor's `parts::app_tile` is up to Monitor.

## minice-monitor (2026-12-11): glass-watch wakes often in a test session
What: in the `monitor` vplasma session the `glass-watch` thread used 6 CPU ticks per 30 s (0.2 % of a core) with no
theme change: something in a watched directory is rewritten often and `System::read()` runs each time. Maybe compare
the watched files' mtimes/size before a full read, or debounce longer.
Why: Monitor's own budget in the background is ~1 % of a core; this is a fifth of it.
**Served** (32d083b): the watcher woke itself: notify reports IN_OPEN, and `System::read` opens every watched file.
Opens and reads no longer count (idle probe: 51 -> 2 opens of kdeglobals in 4 s). Every app had it, on any desktop.

## minice-monitor (2026-12-11): no blur until the first resize (demo pattern)
What: the first `Resized` arrives before `window::oldest()` returns the id; `examples/demo.rs` drops events until the
id is known, so `glass.resized()` never runs and `apply_fx` sets no blur region (window glass but unblurred) until the
user resizes. Smallest fix: handle `Resized` before the id too (Monitor does), or start `Glass` with the window's
initial size.
Why: Monitor showed a crisp, unblurred desktop through the window in the test session until this was handled.
**Served** (c03e699): the demo handles `Resized` before the id and asks `window::size(id)` after `attach`; README says so.

## From minice-glass (2026-12-11): call `kwin_effects::keep_own_frame(APP_ID)` at start
The 1 px opaque black line on every window edge is KDE Rounded Corners (`kwin4_effect_shapecorners`), loaded in the
test sessions and on the owner's desktop. `minice_glass::kwin_effects::keep_own_frame("org.minice.Monitor")` once in
`main` adds the app id to its kwinrc Exclusions while it is loaded (Files and the demo do it).

## minice-monitor (2026-12-11, round 2): uncached geometry is damage on every frame
What: in vendor/iced_tiny_skia `layer.rs` `Layer::damage`, two `Item::Live` / `Item::Group` primitives always compare
unequal (`_ => false`; only `Item::Cached` compares, by `Arc::ptr_eq`). So every geometry built without a canvas
`Cache` — `shape::draw_glass_edge` (window rim, every tile, Monitor's cards), any canvas — is repainted on every frame,
and with more than 4 rectangles the whole window is. Smallest fix (tried in a local copy, not committed anywhere):
```
(Item::Live(a), Item::Live(b)) => a == b,
(Item::Group(pa, ba, ta), Item::Group(pb, bb, tb)) => ba == bb && ta == tb && pa.as_slice() == pb.as_slice(),
```
(`Primitive` already derives `PartialEq`). Caching `draw_glass_edge`'s geometry per (size, radius, colours) would also help.
Why: measured in Monitor's Overview while charts glide (4 small charts change): 202 damage rectangles per frame →
one full-window repaint, 9.0 ms per frame. With the change: 32 rectangles, 6.0 ms; with Monitor caching its own static
geometry on top, the damage should be the 4 charts only.

**Served 2026-12-11 (coordinator):** the two-line comparison is in `vendor/iced_tiny_skia/src/layer.rs` (`Layer::damage`), test `vendor/iced_tiny_skia/tests/live_geometry_damage.rs` (without the change: FAIL). Caching `draw_glass_edge` not done.

## minice-files (2026-12-12): the file chooser dialog — modal parent dimming, two glyphs
What (1): the file chooser (Files `src/portal/`, handoff v8 §6) imports the asking window through xdg-foreign and calls
`set_parent_of`, so KWin keeps the dialog over it. §6 also dims that window by black 42 %. A client cannot draw on
another app's window; the standard way is KWin's own "Dialog Parent" effect, which dims the parent of a MODAL dialog.
Modal on Wayland is `xdg_wm_dialog_v1.get_xdg_dialog(xdg_toplevel)` + `set_modal` (KWin 6.1+), and that needs the
`xdg_toplevel` proxy, which winit owns and does not expose. Smallest fix: in the vendored winit, a Wayland
`WindowAttributesExtWayland::with_modal_dialog(bool)` (or an accessor for the `xdg_toplevel` ObjectId, like the
`wl_surface` in the raw window handle), and glass passing it through. Files then asks for modal when the request says
`modal` (the default) and a parent was imported.
What (2): glyphs `NEW_FOLDER` ("M3 8.5C3 6.6 4.6 5 6.5 5h2.3c.9 0 1.7.4 2.2 1.1l.9 1.1c.5.5 1.2.8 1.9.8h3.7c1.9 0 3.5
1.6 3.5 3.5v5c0 1.9-1.6 3.5-3.5 3.5h-11C4.6 20 3 18.4 3 16.5zM12 11v6M9 14h6") and `WARNING` ("M10.3 4.6L2.9 17.5A2 2 0
0 0 4.6 20.5h14.8a2 2 0 0 0 1.7-3L13.7 4.6a2 2 0 0 0-3.4 0zM12 9.5v4.5M12 17h.01") from the §6 static HTML.
What (3), same root: placing. KWin centres a dialog on its parent only when the parent is known when the window first
maps. Files gets the window from iced after the first frame, so `set_parent_of` comes too late: in the test session
(Brave, Ctrl+O) the dialog stays above Brave but opens centred on the screen. Smallest fix: a winit Wayland window
attribute `with_foreign_parent(handle: String)` that imports the handle and calls `set_parent_of` before the initial
commit (or the `xdg_toplevel` accessor above plus a hook before the first commit).
Meanwhile: Files keeps both glyphs as local constants (`src/portal/dialog/view.rs`), skips the dim, and sets the
parent as early as iced allows (stacking is right, placement is not).
Done (2026-12-12) for (1) and (3): vendored winit `ForeignParent` + `set_foreign_parent_of_next_window`, glass
`dialog_parent::set_for_next_window(handle, modal)` (vendor/README.md). (2): `glyph::NEW_FOLDER`, `glyph::WARNING` (and `glyph::CLOCK`, the Recent place).
