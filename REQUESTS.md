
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
