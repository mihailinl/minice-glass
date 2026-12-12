# vendor/

`softbuffer/` is softbuffer 0.4.8 (MIT OR Apache-2.0) with ONE change: the Wayland backend creates its
`wl_shm` buffers as `Argb8888` instead of `Xrgb8888` (src/backends/wayland/buffer.rs, two places).
iced's software renderer (tiny-skia) draws premultiplied RGBA, so with this the panel and dock keep
their alpha, which the compositor's blur mask needs (contract section 2). Without it a tiny-skia
layer surface is opaque. The software renderer costs about 12 MiB PSS per bar, wgpu about 30.

Drop this patch when upstream softbuffer gains an alpha mode.

`iced_tiny_skia/` is iced_tiny_skia 0.14.1 (MIT) with MiniceOS fixes, so the software renderer draws what wgpu draws and
a damage-tracked frame equals a full repaint (every change is marked `MiniceOS patch` or documented where it lives):
- a text's own clip and an image's own clip are part of its clip (containers that clip, cropped thumbnails);
- text damage and culling use what is painted (laid-out runs, alignment), not `min_bounds` / the unaligned layout box;
- quads always draw through the clip mask (a masked and an unmasked anti-aliased edge differ by one level), the shadow
  is part of the quad's damage and clip, strokes' rims are part of a primitive's damage;
- more than 4 damage rectangles are drawn as their bounding box;
- a small damage costs a small repaint: a clip inside a quad's plain interior (clear of its corners and border) is
  filled as a rectangle instead of rasterising the whole quad, and a shadow is evaluated only inside the clip (a
  1475x925 window with four small chart damages: 47.6 -> 2.1 ms per frame, `tests/window_damage.rs`);
- an image's `border_radius` rounds it (a thumbnail filling a rounded tile; upstream blitted a rectangle);
- `window::compositor::frame_damage` is the damage of a frame, shared by `present` and the tests;
- a primitive group sets the clip mask to its bounds only when one of its primitives crosses them (`engine::
  group_needs_clip_mask`): upstream reset the window-sized mask twice per group, and with one cached glass edge per
  tile that was 300 mask passes a frame (`tests/primitive_groups.rs`: 300 groups cost 10x one group before, 1x now);
- a small shadow (tiles, up to 192x192 px) is computed once per shape and sub-pixel phase and kept (`ShadowSpec`,
  `ShadowCache`, 4 MiB budget): a grid of tiles computes one shadow per column phase instead of an SDF per pixel per
  tile per frame, 27 % of a scroll frame (`tests/tile_shadows.rs`, unit tests in engine.rs).
- a shadow is drawn only where its quad does not cover the pixel (`ShadowSpec::pixels`), as iced_wgpu's quad shader
  does: a translucent quad showed its own shadow through itself (Monitor's selected tab: 94 grey on tiny-skia, 64 on
  wgpu), and a shadow without blur is its box's coverage (upstream's smoothstep(-0, 0, d) was NaN: the whole rectangle
  at full alpha) (`tests/shadow_under_quad.rs`).
Tests: `cd vendor/iced_tiny_skia && cargo test --features image,geometry` (each guards one fix; it is not a workspace member, so `-p` from the root does not reach it) and `shell/tools/render-diff` (pixel diff against wgpu).

`iced_wgpu/` is iced_wgpu 0.14.0 (MIT) with one MiniceOS fix in `src/window/compositor.rs` (`surface_format`,
`alpha_mode`, tested there): the surface of a translucent window gets a format with an 8-bit alpha. Upstream took the
first format of the wanted colour space, and Mesa (RADV) lists `A2B10G10R10` first on Wayland: a 2-bit alpha, so the
72 % glass body came out at 67 % and every translucent layer above it vanished into the same 67 % (the "washed-out"
wgpu glass). It also prefers `PreMultiplied` over `PostMultiplied` (iced's shaders write premultiplied colour).
minice-glass turns on iced's `web-colors` for the same reason: wgpu then blends in sRGB on a non-sRGB surface, as
tiny-skia and the compositor do (linear blending on an sRGB surface brightens dark translucent colours).
A second fix (`src/triangle.rs`, `src/triangle/msaa.rs`, `src/shader/blit.wgsl`, the mesh step of `render` in
`src/lib.rs`): antialiased meshes (canvas: charts, fan pictures, glass edges) cost a fraction of what they did.
Upstream drew each layer's meshes into a window-sized multisampled texture, resolved all of it and blitted all of it
back, three render passes per layer: Monitor's Overview (nine layers with meshes) took ~1.0 ms of GPU and ~0.5 ms
of CPU a frame for it at 1475x925. Now consecutive layers that hold only meshes share one multisampled pass, and
the blit shader resolves (averages the samples) only the rectangles where meshes are (`Region::disjoint`: joined
where they overlap, so each pixel is blended once): 0.31 ms of GPU, 1.0 ms of CPU a frame (glass
tools/frame-cost.sh). Pixels match: the same box filter as a hardware resolve; joined layers composite "over" in
the texture first, which is the same result.
Tests: `cd vendor/iced_wgpu && cargo test --lib` (window::compositor, triangle::msaa). Drop the first when upstream
prefers 8-bit alpha, the second when upstream resolves per region.

`winit/` is winit 0.30.13 and `smithay-clipboard/` is smithay-clipboard 0.7.3 (both MIT OR Apache-2.0 / MIT), with
MiniceOS fixes for events about objects the app has already released. wayland-client builds an event's proxies (its
target and its object arguments) when the event is dispatched, so events that were queued for a device or an output
the app has released since come with a dead proxy whose data is gone. That happens when the seat loses a device and
gets one back while the app is busy (a mouse, keyboard or touch screen unplugged and plugged in, two input devices
swapping) or when a monitor is unplugged. Upstream unwrapped that data; every place now drops such events instead:
- pointer: winit `seat/pointer/mod.rs` `pointer_frame` (upstream panicked "failed to get pointer data": the app died),
  smithay-clipboard `state.rs` `pointer_frame` (its unwrap killed the clipboard thread);
- keyboard: winit `seat/keyboard/mod.rs` (the `Dispatch` drops them; a key press there started a repeat timer that
  unwrapped the dead keyboard's data when it fired, and that timer now stops instead), smithay-clipboard `state.rs`
  (`Dispatch<WlKeyboard>`: they set the seat's focus and serial on behalf of the keyboard that replaced it);
- touch: winit `seat/touch/mod.rs` `TouchDataExt::seat` is an `Option` (upstream panicked "failed to get touch data");
- output: winit `output.rs` `MonitorHandle` answers for a dead `wl_output` as for an output that is gone (no name,
  id 0, size 0, scale 1, no modes) instead of unwrapping `OutputData` in every method, and `Window::current_monitor`
  (iced's `window::monitor_size`, fullscreen, a new window's position) is the first of the surface's outputs that the
  compositor still lists (`first_listed_output`): a `wl_surface.leave` dispatched after the output's release names a
  dead object and removes nothing, so upstream kept answering with the unplugged monitor.
Proof: `tools/pointer-churn.sh SESSION` in minice-files stops the app under a pointer, swaps the device and resumes it
(crashed in round 1 before, 5 rounds clean after). `tools/output-churn.sh SESSION` here (a session with two outputs)
stops `examples/monitor_watch`, disables and enables each output with kscreen-doctor and checks that the app lives and
names its window's monitor; KWin sends `leave` before the client handles `global_remove`, so upstream passes it too
there. The dead-object paths KWin does not produce are unit tests in the vendored winit (`src/platform_impl/linux/
wayland/test_client.rs`: a client on a socketpair binds an output, a seat and a touch device and releases them,
without a compositor): `cd vendor/winit && cargo test --lib -- wayland` (3 tests; it resolves wasm/android
dev-dependencies, so the first run needs the network).
winit also has one MiniceOS addition (not a fix): a window over another client's window, for a portal's dialog. The
portal passes the asking app's window as an xdg-foreign v2 handle; KWin places a window when it first maps, so the
parent must be set before winit's initial commit, and only winit has the `xdg_toplevel` by then.
- API (`src/platform/wayland.rs`): `ForeignParent { handle, modal }`, `WindowAttributesExtWayland::with_foreign_parent`,
  and `set_foreign_parent_of_next_window(Option<ForeignParent>)`, a process-wide slot the next window takes (iced
  builds the `WindowAttributes` itself, so an app cannot reach the attribute; glass wraps it as
  `dialog_parent::set_for_next_window`).
- `Window::new` (`wayland/window/mod.rs`), before the initial commit: `zxdg_importer_v2.import_toplevel(handle)` +
  `zxdg_imported_v2.set_parent_of(surface)`, `xdg_wm_dialog_v1.get_xdg_dialog(toplevel)` (KWin centres a window on
  its parent only when it is a dialog: with the parent alone it stays above it but opens centred on the screen) and
  with `modal` `set_modal` (`wayland/types/foreign_parent.rs`; the globals are bound in `state.rs`, both optional; wayland-protocols
  gains its `unstable` feature for xdg-foreign). The objects live as long as the window. KWin then centres the window
  on its parent, keeps it above, and its "Dialog Parent" effect dims the parent of a modal dialog.
- Tests: `types/foreign_parent.rs` reads the requests off the socketpair client's wire (order, arguments, no modal
  without xdg-foreign, the next-window slot taken once). Live proof: minice-files `tools/chooser-parent-test.sh`.
Keep it when upgrading winit until upstream has a way to parent a window to a foreign one before it maps.

Not vendored and left as is: sctk 0.19 itself checks its dispatched outputs (`filter_map` over `OutputData`) and keeps
its own `Dispatch` data; its `unwrap`s are on objects the app holds.
Drop them when upstream checks the data (winit 0.30.13 and smithay-clipboard 0.7.3 do not).

## iced_wgpu: Mailbox for a plain vsync request (2026-12-12)
`window/compositor.rs` `pick_present_mode`: AutoVsync becomes Mailbox when the surface offers it. FIFO waits on `wp_fifo_v1` barriers that KWin 6.8 cleared only every ~38 ms on a 260 Hz output (apps at ~26 fps); frame callbacks pace Mailbox. An explicit mode (`ICED_PRESENT_MODE=fifo`) is kept. Tests: `present_mode_tests`.
