//! Icon files from the desktop's icon theme (the freedesktop icon theme spec, simplified): the theme KDE names in
//! `kdeglobals [Icons] Theme`, the themes it inherits (`index.theme` `Inherits`), then `hicolor` and `pixmaps`.
//! Used for app icons: a `.desktop` file's `Icon=` in Files. All of it reads files: call it off the UI thread.
use std::path::{Path, PathBuf};

/// `$XDG_DATA_HOME`, then `$XDG_DATA_DIRS` (default `/usr/local/share:/usr/share`), plus Flatpak's exports.
pub fn data_dirs() -> Vec<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let mut v = vec![
        std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home.join(".local/share")),
        home.join(".local/share/flatpak/exports/share"),
    ];
    let sys = std::env::var("XDG_DATA_DIRS").unwrap_or_default();
    let sys = if sys.is_empty() { "/usr/local/share:/usr/share".to_string() } else { sys };
    v.extend(sys.split(':').filter(|s| !s.is_empty()).map(PathBuf::from));
    v.push("/var/lib/flatpak/exports/share".into());
    let mut out: Vec<PathBuf> = Vec::new();
    for d in v {
        if !out.contains(&d) {
            out.push(d);
        }
    }
    out
}

/// The icon theme from `kdeglobals` text (`[Icons] Theme=`).
pub fn kde_icon_theme(kdeglobals: &str) -> Option<String> {
    crate::ini::Ini::parse(kdeglobals).get("Icons", "Theme").map(str::to_owned).filter(|t| !t.is_empty())
}

/// The desktop's icon theme now (kdeglobals in `$XDG_CONFIG_HOME`), if one is named.
pub fn current_theme() -> Option<String> {
    let text = std::fs::read_to_string(crate::system::Paths::from_env().kdeglobals()).ok()?;
    kde_icon_theme(&text)
}

/// `Icon=` of a `.desktop` file's `[Desktop Entry]` group.
pub fn desktop_entry_icon(text: &str) -> Option<String> {
    crate::ini::Ini::parse(text).get("Desktop Entry", "Icon").map(|v| v.trim().to_owned()).filter(|v| !v.is_empty())
}

/// The themes to search, in order: `theme`, what it inherits (depth first), then `breeze`/`Adwaita` (a name the theme
/// lacks is usually there) and `hicolor`.
pub fn theme_chain(theme: Option<&str>, dirs: &[PathBuf]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut stack: Vec<String> = theme.map(|t| vec![t.to_owned()]).unwrap_or_default();
    while let Some(t) = stack.pop() {
        if out.contains(&t) || out.len() > 16 {
            continue;
        }
        let inherits = dirs.iter().find_map(|d| std::fs::read_to_string(d.join("icons").join(&t).join("index.theme")).ok()).and_then(|s| crate::ini::Ini::parse(&s).get("Icon Theme", "Inherits").map(str::to_owned));
        out.push(t);
        if let Some(i) = inherits {
            stack.extend(i.split(',').map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).rev());
        }
    }
    for t in ["breeze", "Adwaita", "hicolor"] {
        if !out.iter().any(|o| o == t) {
            out.push(t.to_owned());
        }
    }
    out
}

/// An icon file for `name`: an absolute path as is; else the first theme in [`theme_chain`] that has it, as SVG (any
/// directory), or the PNG closest to `size` px (the smallest one at least that big, else the biggest); then `pixmaps`.
pub fn find_icon(name: &str, theme: Option<&str>, size: u32, dirs: &[PathBuf]) -> Option<PathBuf> {
    if name.is_empty() || name.contains("..") {
        return None;
    }
    if name.starts_with('/') {
        return Path::new(name).is_file().then(|| name.into());
    }
    for t in theme_chain(theme, dirs) {
        let mut best: Option<(u32, PathBuf)> = None;
        for d in dirs {
            let base = d.join("icons").join(&t);
            let Ok(sizes) = std::fs::read_dir(&base) else { continue };
            for s in sizes.flatten() {
                let sname = s.file_name().to_string_lossy().into_owned();
                let px = icon_dir_size(&sname);
                // `<size>/<context>/name` (hicolor, Adwaita) and `<context>/<size>/name` (breeze)
                let candidates: Vec<(u32, PathBuf)> = match px {
                    Some(px) => ["apps", "categories", "devices", "places", "mimetypes"].iter().map(|c| (px, s.path().join(c))).collect(),
                    None => std::fs::read_dir(s.path()).map(|rd| rd.flatten().filter_map(|e| icon_dir_size(&e.file_name().to_string_lossy()).map(|px| (px, e.path()))).collect()).unwrap_or_default(),
                };
                for (px, dir) in candidates {
                    {
                        // an SVG scales: in `scalable` or in a sized dir (breeze keeps SVGs in `apps/48`)
                        for ext in ["svg", "svgz"] {
                            let p = dir.join(format!("{name}.{ext}"));
                            if p.is_file() {
                                return Some(p);
                            }
                        }
                    }
                    let p = dir.join(format!("{name}.png"));
                    if p.is_file() && best.as_ref().is_none_or(|(b, _)| better(px, *b, size)) {
                        best = Some((px, p));
                    }
                }
            }
        }
        if let Some((_, p)) = best {
            return Some(p);
        }
    }
    for d in dirs {
        for ext in ["svg", "png"] {
            let p = d.join("pixmaps").join(format!("{name}.{ext}"));
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

const SCALABLE: u32 = u32::MAX;

/// The pixel size a theme directory name stands for: `48x48`, `48`, `scalable`; `@2x` doubles it.
fn icon_dir_size(name: &str) -> Option<u32> {
    if name == "scalable" || name == "symbolic" {
        return (name == "scalable").then_some(SCALABLE);
    }
    let (base, k) = match name.split_once('@') {
        Some((b, m)) => (b, m.trim_end_matches('x').parse::<u32>().ok()?),
        None => (name, 1),
    };
    let n = base.split_once('x').map(|(a, _)| a).unwrap_or(base);
    n.parse::<u32>().ok().map(|n| n * k)
}

/// Whether a PNG of `a` px is a better pick than one of `b` px for `want`: at least `want` and smaller beats bigger;
/// below `want`, bigger wins.
fn better(a: u32, b: u32, want: u32) -> bool {
    match (a >= want, b >= want) {
        (true, true) => a < b,
        (true, false) => true,
        (false, true) => false,
        (false, false) => a > b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(tag: &str, files: &[(&str, &str)]) -> PathBuf {
        let base = std::env::var_os("TMPDIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join(format!("glass-icons-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        for (p, body) in files {
            let f = base.join(p);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, body).unwrap();
        }
        base
    }

    #[test]
    fn theme_then_inherited_then_hicolor() {
        let t = tree(
            "chain",
            &[
                ("share/icons/Mine/index.theme", "[Icon Theme]\nName=Mine\nInherits=Parent,hicolor\n"),
                ("share/icons/Parent/index.theme", "[Icon Theme]\nName=Parent\n"),
                ("share/icons/Parent/apps/48/term.svg", "<svg/>"),
                ("share/icons/hicolor/48x48/apps/term.png", ""),
                ("share/icons/hicolor/32x32/apps/only-png.png", ""),
                ("share/icons/hicolor/256x256/apps/only-png.png", ""),
                ("share/icons/hicolor/128x128/apps/only-png.png", ""),
                ("share/pixmaps/old.png", ""),
            ],
        );
        let dirs = vec![t.join("share")];
        assert_eq!(theme_chain(Some("Mine"), &dirs), ["Mine", "Parent", "hicolor", "breeze", "Adwaita"]);
        // the inherited theme's icon wins over hicolor's
        assert_eq!(find_icon("term", Some("Mine"), 64, &dirs), Some(t.join("share/icons/Parent/apps/48/term.svg")));
        // PNG: the smallest at least the size asked
        assert_eq!(find_icon("only-png", Some("Mine"), 100, &dirs), Some(t.join("share/icons/hicolor/128x128/apps/only-png.png")));
        assert_eq!(find_icon("only-png", Some("Mine"), 512, &dirs), Some(t.join("share/icons/hicolor/256x256/apps/only-png.png")));
        assert_eq!(find_icon("old", None, 64, &dirs), Some(t.join("share/pixmaps/old.png")));
        assert_eq!(find_icon("missing", Some("Mine"), 64, &dirs), None);
        assert_eq!(find_icon("../../etc/passwd", None, 64, &dirs), None);
        std::fs::remove_dir_all(t).unwrap();
    }

    #[test]
    fn reads_the_entry_and_the_theme() {
        assert_eq!(desktop_entry_icon("[Desktop Entry]\nName=K\nIcon=utilities-terminal\n[Desktop Action new]\nIcon=other\n").as_deref(), Some("utilities-terminal"));
        assert_eq!(desktop_entry_icon("[Desktop Entry]\nName=K\n"), None);
        assert_eq!(kde_icon_theme("[General]\nX=1\n[Icons]\nTheme=Papirus-Dark\n").as_deref(), Some("Papirus-Dark"));
        assert_eq!(icon_dir_size("48x48"), Some(48));
        assert_eq!(icon_dir_size("32@2x"), Some(64));
        assert_eq!(icon_dir_size("scalable"), Some(SCALABLE));
        assert_eq!(icon_dir_size("apps"), None);
    }
}
