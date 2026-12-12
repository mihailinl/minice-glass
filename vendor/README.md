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
- `window::compositor::frame_damage` is the damage of a frame, shared by `present` and the tests.
Tests: `cd vendor/iced_tiny_skia && cargo test --features image` (each guards one fix; it is not a workspace member, so `-p` from the root does not reach it) and `shell/tools/render-diff` (pixel diff against wgpu).
