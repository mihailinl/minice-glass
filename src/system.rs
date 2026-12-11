//! Reading the desktop's look and watching it live (handoff §1 and §3):
//! - the XDG Settings portal (`org.freedesktop.appearance`: `color-scheme`, `accent-color`, `contrast`,
//!   `reduced-motion`; on GNOME also `org.gnome.desktop.wm.preferences button-layout` and
//!   `org.gnome.desktop.interface`), with its `SettingChanged` signal;
//! - `~/.config/kdeglobals` (`[Colors:Window|View|Button]`, `[General] AccentColor / ColorScheme`,
//!   `[KDE] AnimationDurationFactor`) and `~/.config/kwinrc` (`[org.kde.kdecoration2]`), watched with inotify;
//! - the Minice theme engine's `~/.config/minice-desktop/theme.json`;
//! - our own settings `~/.config/minice/apps.json` (`windowButtons`: auto / minice / circles, `transparency`).
//!
//! [`System::read`] is one synchronous snapshot (for the first frame); [`subscription`] yields a new snapshot whenever
//! any of it changes. Environment overrides for tests: `MINICE_GLASS=0` (transparency off), `MINICE_BUTTONS=
//! auto|minice|circles`, `MINICE_REDUCED_MOTION=1`.
use crate::buttons::{resolve_style, ButtonLayout, ButtonStyle, StyleSetting};
use crate::ini::Ini;
use crate::tokens::{self, Inputs, KdeColors, MiniceChoice, Scheme, Tokens};
use iced::Color;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;
use zbus::zvariant::{OwnedValue, Value};

/// The user's own settings for both apps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub window_buttons: StyleSetting,
    pub transparency: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { window_buttons: StyleSetting::Auto, transparency: true }
    }
}

/// What the portal said (only the keys we use).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Portal {
    pub scheme: Scheme,
    pub accent: Option<Color>,
    pub high_contrast: bool,
    pub reduced_motion: bool,
    pub gnome_button_layout: Option<String>,
    pub gnome_animations: Option<bool>,
    pub gtk_theme: Option<String>,
}

/// One snapshot of everything the look depends on.
#[derive(Clone, Debug, PartialEq)]
pub struct System {
    pub portal: Portal,
    pub kde: Option<KdeColors>,
    pub kde_animation_factor: Option<f32>,
    pub minice: Option<MiniceChoice>,
    pub buttons: ButtonLayout,
    /// the window decoration's theme name (KWin), or the GTK theme on other desktops
    pub decoration: Option<String>,
    pub settings: Settings,
    pub env_reduced_motion: bool,
}

impl System {
    /// Read everything now (a portal round trip and a few small files: a couple of ms).
    pub fn read() -> System {
        let portal = read_portal();
        read_with(&Paths::from_env(), portal, is_kde_desktop(), std::env::var("MINICE_BUTTONS").ok(), std::env::var("MINICE_GLASS").ok(), std::env::var_os("MINICE_REDUCED_MOTION").is_some())
    }

    /// The tokens, given whether the compositor can blur behind our window.
    pub fn tokens(&self, can_blur: bool) -> Tokens {
        tokens::resolve(&self.inputs(can_blur))
    }

    pub fn inputs(&self, can_blur: bool) -> Inputs {
        Inputs {
            scheme: self.portal.scheme,
            accent: self.portal.accent,
            kde: self.kde.clone(),
            minice: self.minice.clone(),
            glass: can_blur && self.transparency(),
        }
    }

    /// Transparency is on unless the user turned it off (our setting) or asked for high contrast.
    pub fn transparency(&self) -> bool {
        self.settings.transparency && !self.portal.high_contrast
    }

    pub fn button_style(&self) -> ButtonStyle {
        resolve_style(self.settings.window_buttons, self.decoration.as_deref())
    }

    /// Animations off: the portal, GNOME, KDE (animation speed "instant") or the environment asks for it.
    pub fn reduced_motion(&self) -> bool {
        self.env_reduced_motion || self.portal.reduced_motion || self.portal.gnome_animations == Some(false) || self.kde_animation_factor == Some(0.0)
    }
}

/// Where the files live (tests point this at a temp dir).
#[derive(Clone, Debug)]
pub struct Paths {
    pub config: PathBuf,
}

impl Paths {
    pub fn from_env() -> Paths {
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"));
        Paths { config }
    }
    pub fn kdeglobals(&self) -> PathBuf {
        self.config.join("kdeglobals")
    }
    pub fn kwinrc(&self) -> PathBuf {
        self.config.join("kwinrc")
    }
    pub fn theme_json(&self) -> PathBuf {
        self.config.join("minice-desktop").join("theme.json")
    }
    pub fn settings(&self) -> PathBuf {
        self.config.join("minice").join("apps.json")
    }
    /// The directories to watch and the file names in them that matter.
    fn watched(&self) -> Vec<(PathBuf, &'static [&'static str])> {
        vec![
            (self.config.clone(), &["kdeglobals", "kwinrc", "minice-desktop", "minice"]),
            (self.config.join("minice-desktop"), &["theme.json"]),
            (self.config.join("minice"), &["apps.json"]),
        ]
    }
}

pub fn is_kde_desktop() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP").map(|d| d.split(':').any(|p| p.eq_ignore_ascii_case("KDE"))).unwrap_or(false)
}

fn read_kde(ini: &Ini) -> KdeColors {
    KdeColors {
        scheme_name: ini.get("General", "ColorScheme").map(str::to_string),
        window_bg: ini.color("Colors:Window", "BackgroundNormal"),
        window_fg: ini.color("Colors:Window", "ForegroundNormal"),
        window_fg_inactive: ini.color("Colors:Window", "ForegroundInactive"),
        window_fg_negative: ini.color("Colors:Window", "ForegroundNegative"),
        view_bg: ini.color("Colors:View", "BackgroundNormal"),
        button_bg: ini.color("Colors:Button", "BackgroundNormal"),
        accent: ini.color("General", "AccentColor"),
    }
}

fn read_settings(path: &Path) -> Settings {
    let mut s = Settings::default();
    if let Some(v) = std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) {
        if let Some(b) = v.get("windowButtons").and_then(|b| b.as_str()) {
            s.window_buttons = StyleSetting::parse(b);
        }
        if let Some(t) = v.get("transparency").and_then(|t| t.as_bool()) {
            s.transparency = t;
        }
    }
    s
}

fn read_minice(path: &Path) -> Option<MiniceChoice> {
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    let palette = v.get("palette")?.as_str()?.to_string();
    let accent = v.get("accent").and_then(|a| a.as_str()).unwrap_or("auto").to_string();
    Some(MiniceChoice { palette, accent })
}

/// The snapshot from files plus an already-read portal state (pure apart from file reads; tested).
pub fn read_with(p: &Paths, portal: Portal, kde_desktop: bool, env_buttons: Option<String>, env_glass: Option<String>, env_reduced: bool) -> System {
    let kdeglobals = Ini::read(&p.kdeglobals());
    let kwinrc = Ini::read(&p.kwinrc());
    let kde = kdeglobals.as_ref().map(read_kde);
    let kde_animation_factor = kdeglobals.as_ref().and_then(|i| i.get("KDE", "AnimationDurationFactor")).and_then(|v| v.parse().ok());
    const DECO: &str = "org.kde.kdecoration2";
    let kwin_has_layout = kwinrc.as_ref().map(|k| k.get(DECO, "ButtonsOnLeft").is_some() || k.get(DECO, "ButtonsOnRight").is_some()).unwrap_or(false);
    let (buttons, decoration) = if kde_desktop || (kwin_has_layout && portal.gnome_button_layout.is_none()) {
        let k = kwinrc.clone().unwrap_or_default();
        let deco = k.get(DECO, "theme").or(k.get(DECO, "library")).map(str::to_string);
        (ButtonLayout::kde(k.get(DECO, "ButtonsOnLeft"), k.get(DECO, "ButtonsOnRight")), deco)
    } else if let Some(g) = portal.gnome_button_layout.clone().or_else(gsettings_button_layout) {
        (ButtonLayout::gnome(&g), portal.gtk_theme.clone())
    } else {
        (ButtonLayout::default(), portal.gtk_theme.clone())
    };
    let mut settings = read_settings(&p.settings());
    if let Some(b) = env_buttons {
        settings.window_buttons = StyleSetting::parse(&b);
    }
    if let Some(g) = env_glass {
        settings.transparency = g != "0";
    }
    System { portal, kde, kde_animation_factor, minice: read_minice(&p.theme_json()), buttons, decoration, settings, env_reduced_motion: env_reduced }
}

/// GNOME without a portal that exposes its settings: ask gsettings once (not on KDE).
fn gsettings_button_layout() -> Option<String> {
    static ONCE: OnceLock<Option<String>> = OnceLock::new();
    ONCE.get_or_init(|| {
        let out = std::process::Command::new("gsettings").args(["get", "org.gnome.desktop.wm.preferences", "button-layout"]).stderr(std::process::Stdio::null()).output().ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string()).filter(|s| !s.is_empty())
    })
    .clone()
}

// ---- the portal ---------------------------------------------------------------------------------------------------

const PORTAL_DEST: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const PORTAL_IFACE: &str = "org.freedesktop.portal.Settings";
const NAMESPACES: &[&str] = &["org.freedesktop.appearance", "org.gnome.desktop.wm.preferences", "org.gnome.desktop.interface"];

pub(crate) fn bus() -> Option<&'static zbus::blocking::Connection> {
    static BUS: OnceLock<Option<zbus::blocking::Connection>> = OnceLock::new();
    BUS.get_or_init(|| zbus::blocking::Connection::session().ok()).as_ref()
}

fn portal_proxy() -> Option<zbus::blocking::Proxy<'static>> {
    zbus::blocking::Proxy::new(bus()?, PORTAL_DEST, PORTAL_PATH, PORTAL_IFACE).ok()
}

fn unwrap_value<'a>(v: &'a Value<'a>) -> &'a Value<'a> {
    match v {
        Value::Value(inner) => unwrap_value(inner),
        v => v,
    }
}

fn v_u32(v: &Value) -> Option<u32> {
    match unwrap_value(v) {
        Value::U32(x) => Some(*x),
        Value::I32(x) => u32::try_from(*x).ok(),
        Value::U8(x) => Some(*x as u32),
        _ => None,
    }
}

fn v_bool(v: &Value) -> Option<bool> {
    match unwrap_value(v) {
        Value::Bool(b) => Some(*b),
        _ => None,
    }
}

fn v_str(v: &Value) -> Option<String> {
    match unwrap_value(v) {
        Value::Str(s) => Some(s.to_string()),
        _ => None,
    }
}

/// `accent-color` is `(ddd)` in 0..1; values outside that range mean "unset".
fn v_rgb(v: &Value) -> Option<Color> {
    let Value::Structure(s) = unwrap_value(v) else { return None };
    let f: Vec<f64> = s.fields().iter().filter_map(|x| if let Value::F64(d) = unwrap_value(x) { Some(*d) } else { None }).collect();
    match f[..] {
        [r, g, b] if [r, g, b].iter().all(|c| (0.0..=1.0).contains(c)) => Some(Color::from_rgb(r as f32, g as f32, b as f32)),
        _ => None,
    }
}

/// Apply one portal setting to the state; false when the key is not one we use.
pub fn apply_setting(p: &mut Portal, namespace: &str, key: &str, v: &Value) -> bool {
    match (namespace, key) {
        ("org.freedesktop.appearance", "color-scheme") => {
            p.scheme = match v_u32(v) {
                Some(1) => Scheme::Dark,
                Some(2) => Scheme::Light,
                _ => Scheme::NoPreference,
            }
        }
        ("org.freedesktop.appearance", "accent-color") => p.accent = v_rgb(v),
        ("org.freedesktop.appearance", "contrast") => p.high_contrast = v_u32(v) == Some(1),
        ("org.freedesktop.appearance", "reduced-motion") => p.reduced_motion = v_u32(v) == Some(1),
        ("org.gnome.desktop.wm.preferences", "button-layout") => p.gnome_button_layout = v_str(v),
        ("org.gnome.desktop.interface", "enable-animations") => p.gnome_animations = v_bool(v),
        ("org.gnome.desktop.interface", "gtk-theme") => p.gtk_theme = v_str(v),
        _ => return false,
    }
    true
}

pub fn read_portal() -> Portal {
    let mut p = Portal::default();
    let Some(proxy) = portal_proxy() else { return p };
    let all: Result<HashMap<String, HashMap<String, OwnedValue>>, _> = proxy.call("ReadAll", &(NAMESPACES.to_vec(),));
    match all {
        Ok(all) => {
            for (ns, keys) in &all {
                for (k, v) in keys {
                    apply_setting(&mut p, ns, k, v);
                }
            }
        }
        Err(_) => {
            // portals older than ReadAll (v2): Read one key at a time
            for (ns, k) in [("org.freedesktop.appearance", "color-scheme"), ("org.freedesktop.appearance", "accent-color")] {
                if let Ok(v) = proxy.call::<_, _, OwnedValue>("Read", &(ns, k)) {
                    apply_setting(&mut p, ns, k, &v);
                }
            }
        }
    }
    p
}

// ---- watching -----------------------------------------------------------------------------------------------------

/// Call `send` with a new snapshot whenever the look changes (the first call carries the current one). Runs on its
/// own threads for the life of the process; `send` returning false stops it.
pub fn watch(send: impl Fn(System) -> bool + Send + 'static) {
    let (poke, rx) = std::sync::mpsc::channel::<()>();
    // portal signal
    {
        let poke = poke.clone();
        let _ = std::thread::Builder::new().name("glass-portal".into()).spawn(move || {
            let Some(proxy) = portal_proxy() else { return };
            let Ok(it) = proxy.receive_signal("SettingChanged") else { return };
            for msg in it {
                let relevant = msg.body().deserialize::<(String, String, OwnedValue)>().map(|(ns, _, _)| NAMESPACES.contains(&ns.as_str())).unwrap_or(true);
                if relevant && poke.send(()).is_err() {
                    return;
                }
            }
        });
    }
    let _ = std::thread::Builder::new().name("glass-watch".into()).spawn(move || {
        use notify::Watcher;
        let paths = Paths::from_env();
        let watched = paths.watched();
        let names: Vec<&'static str> = watched.iter().flat_map(|(_, n)| n.iter().copied()).collect();
        let fpoke = poke.clone();
        let mut watcher = notify::recommended_watcher(move |ev: notify::Result<notify::Event>| {
            if ev.is_ok_and(|ev| changes_a_watched_file(&ev, &names)) {
                let _ = fpoke.send(());
            }
        })
        .ok();
        let mut added: Vec<PathBuf> = Vec::new();
        let mut add_watches = |w: &mut Option<notify::RecommendedWatcher>| {
            if let Some(w) = w.as_mut() {
                for (dir, _) in &watched {
                    if !added.contains(dir) && dir.is_dir() && w.watch(dir, notify::RecursiveMode::NonRecursive).is_ok() {
                        added.push(dir.clone());
                    }
                }
            }
        };
        add_watches(&mut watcher);
        let mut last = System::read();
        if !send(last.clone()) {
            return;
        }
        while rx.recv().is_ok() {
            // coalesce a burst (KDE writes kdeglobals several times when a scheme is applied)
            std::thread::sleep(Duration::from_millis(80));
            while rx.try_recv().is_ok() {}
            add_watches(&mut watcher); // a directory that appeared since
            let now = System::read();
            if now != last {
                last = now.clone();
                if !send(now) {
                    return;
                }
            }
        }
    });
}

/// Whether an inotify event changes one of the files the look comes from. Opening and reading a file are not changes:
/// notify reports them too (`IN_OPEN`), and `System::read` itself opens every watched file, so counting them made the
/// watcher wake itself again and again (a re-read of the whole look about ten times a second, forever).
fn changes_a_watched_file(ev: &notify::Event, names: &[&str]) -> bool {
    use notify::event::{AccessKind, AccessMode, EventKind};
    let change = match ev.kind {
        EventKind::Access(AccessKind::Close(AccessMode::Write)) => true,
        EventKind::Access(_) => false,
        _ => true,
    };
    change && ev.paths.iter().any(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| names.contains(&n)))
}

/// The look as an iced subscription: the current snapshot first, then one per change.
pub fn subscription() -> iced::Subscription<System> {
    iced::Subscription::run(|| {
        iced::stream::channel(4, async |mut out: iced::futures::channel::mpsc::Sender<System>| {
            use iced::futures::{SinkExt, StreamExt};
            let (tx, mut rx) = iced::futures::channel::mpsc::unbounded::<System>();
            watch(move |s| tx.unbounded_send(s).is_ok());
            while let Some(s) = rx.next().await {
                if out.send(s).await.is_err() {
                    break;
                }
            }
        })
    })
}

#[cfg(test)]
mod tests {

    #[test]
    fn reading_a_watched_file_is_not_a_change() {
        use notify::event::{AccessKind, AccessMode, CreateKind, EventKind, ModifyKind, RenameMode};
        let names = ["kdeglobals", "kwinrc", "theme.json"];
        let ev = |kind, name: &str| notify::Event::new(kind).add_path(PathBuf::from("/home/u/.config").join(name));
        // what System::read itself causes
        assert!(!changes_a_watched_file(&ev(EventKind::Access(AccessKind::Open(AccessMode::Any)), "kdeglobals"), &names));
        assert!(!changes_a_watched_file(&ev(EventKind::Access(AccessKind::Close(AccessMode::Read)), "kwinrc"), &names));
        // real changes: written in place, replaced by a rename (KConfig), created
        assert!(changes_a_watched_file(&ev(EventKind::Access(AccessKind::Close(AccessMode::Write)), "kdeglobals"), &names));
        assert!(changes_a_watched_file(&ev(EventKind::Modify(ModifyKind::Name(RenameMode::To)), "kwinrc"), &names));
        assert!(changes_a_watched_file(&ev(EventKind::Create(CreateKind::File), "theme.json"), &names));
        // other files in ~/.config
        assert!(!changes_a_watched_file(&ev(EventKind::Modify(ModifyKind::Any), "plasmashellrc"), &names));
    }

    use super::*;
    use crate::buttons::Slot;
    use crate::color::to_hex;

    fn tmp(name: &str) -> PathBuf {
        let base = std::env::var_os("TMPDIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        let d = base.join(format!("minice-glass-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("minice-desktop")).unwrap();
        std::fs::create_dir_all(d.join("minice")).unwrap();
        d
    }

    #[test]
    fn files_to_snapshot() {
        let d = tmp("snap");
        std::fs::write(d.join("kdeglobals"), "[General]\nColorScheme=MiniceTitanium\n[KDE]\nAnimationDurationFactor=0\n[Colors:Window]\nBackgroundNormal=18,16,13\n").unwrap();
        std::fs::write(d.join("kwinrc"), "[org.kde.kdecoration2]\nButtonsOnLeft=XIA\nButtonsOnRight=M\ntheme=__aurorae__svg__Minice\n").unwrap();
        std::fs::write(d.join("minice-desktop/theme.json"), r#"{"palette": "titanium", "accent": "auto"}"#).unwrap();
        std::fs::write(d.join("minice/apps.json"), r#"{"windowButtons": "circles", "transparency": false}"#).unwrap();
        let s = read_with(&Paths { config: d.clone() }, Portal::default(), true, None, None, false);
        assert_eq!(s.buttons.left, vec![Slot::Close, Slot::Minimize, Slot::Maximize]);
        assert_eq!(s.decoration.as_deref(), Some("__aurorae__svg__Minice"));
        assert_eq!(s.button_style(), ButtonStyle::Circles);
        assert!(!s.transparency());
        assert!(s.reduced_motion());
        let t = s.tokens(true);
        assert!(!t.glass, "transparency off wins over an available blur");
        assert_eq!(to_hex(t.bg), "#12100d");
        // env overrides
        let s = read_with(&Paths { config: d.clone() }, Portal::default(), true, Some("auto".into()), Some("1".into()), false);
        assert_eq!(s.button_style(), ButtonStyle::Minice);
        assert!(s.tokens(true).glass);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn gnome_layout_from_the_portal_when_not_on_kde() {
        let d = tmp("gnome");
        let portal = Portal { gnome_button_layout: Some("close,minimize,maximize:appmenu".into()), gtk_theme: Some("WhiteSur-Dark".into()), ..Default::default() };
        let s = read_with(&Paths { config: d.clone() }, portal, false, None, None, false);
        assert_eq!(s.buttons.right, vec![Slot::AppIcon]);
        assert_eq!(s.button_style(), ButtonStyle::Circles);
        assert_eq!(s.tokens(false).source, crate::tokens::Source::Fallback);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn portal_values() {
        let mut p = Portal::default();
        assert!(apply_setting(&mut p, "org.freedesktop.appearance", "color-scheme", &Value::U32(2)));
        assert_eq!(p.scheme, Scheme::Light);
        let rgb = Value::from((0.85098f64, 0.760784f64, 0.607843f64));
        apply_setting(&mut p, "org.freedesktop.appearance", "accent-color", &Value::Value(Box::new(rgb)));
        assert_eq!(p.accent.map(to_hex).as_deref(), Some("#d9c29b"));
        let out_of_range = Value::from((-1.0f64, 0.0f64, 0.0f64));
        apply_setting(&mut p, "org.freedesktop.appearance", "accent-color", &out_of_range);
        assert_eq!(p.accent, None);
        apply_setting(&mut p, "org.gnome.desktop.interface", "enable-animations", &Value::Bool(false));
        assert_eq!(p.gnome_animations, Some(false));
        assert!(!apply_setting(&mut p, "org.kde.kdeglobals.General", "x", &Value::U32(1)));
    }
}
