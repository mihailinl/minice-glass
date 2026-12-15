# minice-glass

What the Minice desktop apps (Minice Files, Minice Monitor) share: the system's colours read live, the glass window,
the client-side title bar that follows the desktop's button layout, and a small motion/drawing toolkit. Rust, iced
0.14. MIT. Design source: the Astra/Minice handoff `apps/README.md` §1-3 (tokens, window, title-bar buttons).

`cargo run --example demo` opens the smallest app in this style; `cargo run --example probe [-- --watch]` prints what
it reads from your desktop (read-only).
`examples/monitor_watch.rs` prints the monitor its window is on; `tools/output-churn.sh SESSION` drives it through
monitors unplugged and plugged back in a test session with two outputs (vendor/README.md, winit).
`tools/frame-pace.sh SESSION HZ -- CMD` measures how evenly an app's frames reach the compositor in a test session
(commit intervals in display periods, frame callback to commit), `tools/frame-cost.sh SESSION -- CMD` what it costs
(CPU, the GPU time of its own DRM clients, RSS/PSS, VRAM, the session KWin's CPU); `tools/fold-top.py` reads the
`profile` feature's folded stacks. vplasma outputs take any refresh rate: `kscreen-doctor
output.Virtual-0.addCustomMode.2560.1440.260000.full` then `output.Virtual-0.mode.N` (the owner's DP-1 is 260 Hz).

## Use it

```toml
[dependencies]
minice-glass = { path = "../minice-glass" }

# needed in the APP's Cargo.toml (patches apply only from the root being built), see vendor/README.md
[patch.crates-io]
softbuffer = { path = "../minice-glass/vendor/softbuffer" }
iced_tiny_skia = { path = "../minice-glass/vendor/iced_tiny_skia" }
iced_wgpu = { path = "../minice-glass/vendor/iced_wgpu" }
winit = { path = "../minice-glass/vendor/winit" }
smithay-clipboard = { path = "../minice-glass/vendor/smithay-clipboard" }
```

Window settings: `decorations: false, transparent: true`, `fonts::load(app)`. Either renderer keeps the window's alpha
(the patched softbuffer for tiny-skia, the patched iced_wgpu for wgpu; an app with iced's `wgpu` feature gets wgpu and
falls back to tiny-skia without a GPU; `ICED_BACKEND` overrides). `examples/demo.rs` shows the whole wiring in ~120 lines:
`Glass::new()` at boot → `attach(id, Msg::Fx)` once the window id is known → `system::subscription()` →
`glass.set_system(s)`; `Resized` → `glass.resized(size)` (also before the window id is known, and ask
`window::size(id)` after `attach`: without a size there is no blur region) and `window::is_maximized` → `glass.set_maximized(m)`;
`Focused/Unfocused` → `glass.active`.

## API

| Item | What |
|---|---|
| `Glass` | Window-level state: `system`, `tokens`, `plan` (header layout), `style` (button look), `active`, `maximized`; `new()`, `set_system(s) -> changed`, `attach(fx)`, `resized(size)`, `set_maximized(m)`, `frame_look()`, `can_blur()` |
| `attach(id, to_msg) -> Task` | Binds blur + KWin shadow to the window (`window_fx::WindowFx`) |
| `window_action(id, WinAction) -> Task` | Close / minimise / toggle maximise |
| `frames() -> Subscription<Instant>` | One message per display frame while subscribed: the clock of every animation (follows the screen's refresh rate; move by elapsed time) |
| `timer(ms) -> Subscription<Instant>` | A plain timer while subscribed, for ticks and polls, never for motion (it judders on a 260 Hz screen) |
| `system::System` | One snapshot: portal (scheme, accent, contrast, reduced motion, GNOME layout), kdeglobals colours, kwinrc layout + decoration, Minice `theme.json`, own settings `~/.config/minice/apps.json` (`windowButtons`: auto/minice/circles, `transparency`) |
| `system::subscription()` | `Subscription<System>`: the current snapshot, then one per change (portal `SettingChanged`, inotify on the files) |
| `System::tokens(can_blur)`, `button_style()`, `reduced_motion()`, `transparency()` | Derived values |
| `tokens::Tokens` | `bg clay win view card card_ring field track ink muted accent accent_soft on_accent menu danger danger_text`, `glass`, `dark`, `source`; `white(a)` ("white at a %", dark ink on light palettes), `accent_at(a)`, `edge()` |
| `tokens::resolve(&Inputs)` | The pure §1 mapping (tested); `PALETTES`, `ACCENTS`, `HUES`, `hue(name) -> (main, ink)` |
| `buttons::ButtonLayout` | `kde(left, right)` from `XIA`-style letters, `gnome("close,minimize:appmenu")` |
| `buttons::HeaderPlan::new(&layout)` | Buttons per side, `tile: TileAt` (LeftOuter/LeftInner/RightInner/RightOuter/None), `pad_left/right` (14 at a tile edge, else 12): the mockup's `WIN_LAYOUT` |
| `buttons::resolve_style(setting, decoration)` | Auto → Circles for a known macOS-style decoration, else Minice |
| `titlebar::window_buttons(slots, style, tokens, active, on_press)` | The button group (capsule 26 high, 28×22 buttons; or 14 px circles), hover fades, inactive state |
| `titlebar::app_tile(tokens, hue, glyph)` | The 28 px app tile (radius 9, glyph 16) |
| `titlebar::arrange(plan, tile, left, right, controls) -> Row` | The 54 px header row, gap 8, groups and tile placed by the plan |
| `titlebar::draw_tile(renderer, rect, radius, base, shadow, glyph)`, `tile_base(tokens, hue)` | Glass tiles from a custom widget (file tiles, previews) |
| `titlebar::tile(..).icon(TileIcon, size)`, `TileIcon::from_path(p)` (`Svg` / `Image`) | A tile showing an app's own icon instead of a glyph; an empty glyph (`""`) draws nothing |
| `frame::glass_frame(content, look, on_resize)` | Window body (`win`, radius 20, glass edge or 1 px ring) + resize edges |
| `frame::drag_region(content, on_drag, on_double, on_menu)` | Header area that moves / maximises / opens the window menu |
| `window_fx::WindowFx` | `set_blur(rects)`, `set_shadow(radius)`, `clear_shadow()`, `can_blur()`; `ext-background-effect-v1`, else `org_kde_kwin_blur`; `org_kde_kwin_shadow` with the §2 two-layer shadow |
| `kwin_effects::keep_own_frame(app_id)` | Call once at start: KDE Rounded Corners (`kwin4_effect_shapecorners`) strokes a 1 px opaque black outline over every window edge by default; this adds the app id to its kwinrc `[Round-Corners] Exclusions` (only while it is loaded) and reloads it; the read-modify-write runs under a lock file beside kwinrc (`.kwinrc.minice-glass.lock`), so apps starting together keep every entry (`add_exclusion(config, id, read, write)` is that step); `keep_own_frame_renamed(app_id, old_ids)` also drops the entries of an app's former ids (`with_exclusion_replacing` is the pure step). `MINICE_GLASS_KEEP_EFFECTS=1` skips it |
| `shape::rounded_rects(w, h, r)`, `draw_glass_edge(..)` | Blur region of a rounded window; the inset edge highlights |
| `motion` | `ease` (cubic-bezier(.2,.8,.2,1)), `progress`, `Tween`, `stagger`, `set_reduced/reduced`, `HOVER` (160 ms); `MINICE_SLOW_MOTION=N` slows every animation N times (for looking at one). Every animation is a function of time, driven by `frames()` (app state) or by a widget's own `request_redraw()` on `RedrawRequested` (titlebar hovers): never a step per frame, never a timer |
| `profile` (feature) | `profile::from_env(VAR)`: a sampling profile of the process (pprof, 1 kHz) to `VAR=OUT` as folded stacks; `tools/fold-top.py OUT` |
| `rise::rise(content, progress)` | A dialog rising into place as it opens (10 px, from 96 %, `RISE_MS` 300): drawn through the renderer's transformation, layout and input unchanged; pass 1 with reduced motion |
| `dialog_parent::set_for_next_window(handle, modal)` | The next window belongs to another app's window (an xdg-foreign v2 handle, a portal's `parent_window` without `wayland:`): the vendored winit sets the parent and an xdg-dialog (modal on request) before its first commit, so KWin centres it on that window, keeps it above and, when modal, dims it |
| `reveal::reveal(content, full, shown)` | A side panel that slides by its width: laid out `full` wide, only `shown` px take room and are drawn (the neighbour widens with it); animate `shown` both ways |
| `spring`, `scroll_physics`, `squircle`, `text_fit` | From MiniceOS minice-ui, unchanged |
| `icons` | The desktop's icon theme (kdeglobals `[Icons] Theme`, `index.theme` `Inherits`, hicolor, pixmaps): `find_icon(name, theme, size, dirs)` (SVG anywhere, else the PNG closest above `size`), `current_theme()`, `data_dirs()`. Reads files: off the UI thread |
| `desktop_entry` | A `.desktop` file's text: `name(text, locale)` (the spec's `Name[lang_COUNTRY@MOD]` … `Name` order), `icon(text)`, `messages_locale()` (`i18n::locale_name`: `MINICE_LANG`, `LANGUAGE`'s first entry, `LC_ALL`, `LC_MESSAGES`, `LANG`) |
| `i18n` | The language both apps speak: `lang()` (English or Russian; `detect(var)` is the pure rule: `MINICE_LANG`, the first entry of `LANGUAGE`, `LC_ALL`, `LC_MESSAGES`, `LANG`; `ru…` → Russian), `scoped(lang, f)` for tests, `Lang::pick(en, table)`, `plural(lang, n, "one\|few\|many")` (Russian 1 файл / 2 файла / 5 файлов), `decimal`, `group_thousands`, `bytes_unit` (КБ/МБ/ГБ), `month_short`, `day_month`, `date`. Each app keeps its own English→Russian table; `i18n::audit::Check` is its tests (missing keys, unused entries, slots and plural forms, English literals left outside the lookups) |
| `glyph` | The mockups' line glyphs (`FOLDER`, `HOME`, `TRASH`, `CLOSE`, `LOCK`, `EJECT`, `EYE`, …) as cached SVG handles: `icon(d, size, stroke, color)`, `draw(renderer, d, stroke, rect, size, color)` |
| `fonts` | Bundled Geist + JetBrains Mono (OFL): `SANS`, `MEDIUM`, `SEMIBOLD`, `MONO`, `load(app)` |
| `color` | `hex`, `rgba`, `alpha`, `over`, `luminance`, `to_hex`, `brightness` |

## Where the colours come from

1. The Minice palette, when the Minice theme engine is in charge: `~/.config/minice-desktop/theme.json`
   (`palette`, `accent`) exists and kdeglobals names a `Minice*` colour scheme (or there is no kdeglobals).
2. Otherwise the KDE colour scheme (`kdeglobals [Colors:Window|View|Button]`) with the portal's accent
   (`org.freedesktop.appearance accent-color`), then `[General] AccentColor`, then `#3daee9`.
3. Nothing: the dark fallback (Breeze Dark values). A light request (portal `color-scheme` 2) gives light defaults
   (Pearl for Minice). The light look was not designed (handoff §6): it works, but has not been tuned.

The body is translucent (`bg` at 72 %) only while the compositor offers blur and transparency is on
(`apps.json` `"transparency": false`, the portal's high contrast, or `MINICE_GLASS=0` turn it off); otherwise it is
opaque `bg` with the flat 1 px ring.

Environment overrides for tests: `MINICE_GLASS=0`, `MINICE_BUTTONS=auto|minice|circles`, `MINICE_REDUCED_MOTION=1`.

## Not covered

- GNOME has no client shadow protocol: windows there have no shadow. Blur needs a compositor with
  `ext-background-effect-v1` (GNOME 51+) or KWin; elsewhere the window is opaque.
- The button style cannot be read from the decoration itself (nothing standard describes it): Auto guesses from the
  decoration's name; `apps.json` sets it.

## Requests

Apps that need more from this crate write to `REQUESTS.md`; the owner of this crate serves them.
