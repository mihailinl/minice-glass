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
Tests: `cd vendor/iced_tiny_skia && cargo test --features image,geometry` (each guards one fix; it is not a workspace member, so `-p` from the root does not reach it) and `shell/tools/render-diff` (pixel diff against wgpu).

`iced_wgpu/` is iced_wgpu 0.14.0 (MIT) with one MiniceOS fix in `src/window/compositor.rs` (`surface_format`,
`alpha_mode`, tested there): the surface of a translucent window gets a format with an 8-bit alpha. Upstream took the
first format of the wanted colour space, and Mesa (RADV) lists `A2B10G10R10` first on Wayland: a 2-bit alpha, so the
72 % glass body came out at 67 % and every translucent layer above it vanished into the same 67 % (the "washed-out"
wgpu glass). It also prefers `PreMultiplied` over `PostMultiplied` (iced's shaders write premultiplied colour).
minice-glass turns on iced's `web-colors` for the same reason: wgpu then blends in sRGB on a non-sRGB surface, as
tiny-skia and the compositor do (linear blending on an sRGB surface brightens dark translucent colours).
Tests: `cd vendor/iced_wgpu && cargo test --lib window::compositor`. Drop it when upstream prefers 8-bit alpha.

`winit/` is winit 0.30.13 and `smithay-clipboard/` is smithay-clipboard 0.7.3 (both MIT OR Apache-2.0 / MIT), each with
one MiniceOS fix in its pointer frame handler (`winit/src/platform_impl/linux/wayland/seat/pointer/mod.rs`
`pointer_frame`, `smithay-clipboard/src/state.rs` `pointer_frame`). wayland-client builds an event's proxy when the
event is dispatched, so events that were queued for a pointer the app has released since (the seat lost its pointer and
got one back while the app was busy: a mouse unplugged and plugged in, two input devices swapping) come with a dead
proxy whose data is gone. Upstream unwrapped that data: winit panicked "failed to get pointer data" (the app died) and
the clipboard thread died. Both now drop such events. Proof: `tools/pointer-churn.sh SESSION` in minice-files stops
the app under a pointer, swaps the device and resumes it (crashed in round 1 before, 5 rounds clean after).
Drop them when upstream checks the data (winit 0.30.13 and smithay-clipboard 0.7.3 do not).
