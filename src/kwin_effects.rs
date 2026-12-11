//! KWin effects that redraw a window's own frame.
//!
//! "KDE Rounded Corners" (`kwin4_effect_shapecorners`, a popular third-party effect) re-rounds every normal window and,
//! by default, strokes a 1 px OPAQUE BLACK outline on its outermost pixels (`OutlineColor=black`, alpha 255,
//! `OutlineThickness=1`). A glass window draws its own corners (radius 20) and rim (§2), so with that effect loaded it
//! gets a black line on every edge and, when the effect's radius is smaller than ours, the outline cuts through the
//! transparent corners. The effect has no per-window opt-out a client can set, only `[Round-Corners] Exclusions` in
//! kwinrc (substrings of the window class or caption). [`keep_own_frame`] adds the app id there, once, and only while
//! the effect is loaded, then asks KWin to reload the effect's settings. Nothing else in kwinrc is touched.
use std::process::Command;

/// The effect's KWin plugin id.
pub const SHAPE_CORNERS: &str = "kwin4_effect_shapecorners";
const GROUP: &str = "Round-Corners";
const KEY: &str = "Exclusions";

/// Keep the effect off this app's windows (see the module docs). Runs in the background; does nothing outside KWin,
/// without the effect, or when an exclusion already covers `app_id`. `MINICE_GLASS_KEEP_EFFECTS=1` skips it.
pub fn keep_own_frame(app_id: &str) {
    if std::env::var_os("MINICE_GLASS_KEEP_EFFECTS").is_some() || app_id.is_empty() {
        return;
    }
    let app_id = app_id.to_owned();
    std::thread::spawn(move || {
        if let Err(e) = exclude(&app_id) {
            log::info!("minice-glass: {SHAPE_CORNERS} exclusion not set: {e}");
        }
    });
}

fn exclude(app_id: &str) -> Result<(), String> {
    let bus = crate::system::bus().ok_or("no session bus")?;
    let effects = zbus::blocking::Proxy::new(bus, "org.kde.KWin", "/Effects", "org.kde.kwin.Effects").map_err(|e| e.to_string())?;
    let loaded: bool = effects.call("isEffectLoaded", &(SHAPE_CORNERS,)).map_err(|e| e.to_string())?;
    if !loaded {
        return Ok(());
    }
    let out = Command::new("kreadconfig6").args(["--file", "kwinrc", "--group", GROUP, "--key", KEY]).output().map_err(|e| e.to_string())?;
    let current = String::from_utf8_lossy(&out.stdout);
    let Some(list) = with_exclusion(current.trim_end_matches('\n'), app_id) else { return Ok(()) };
    let ok = Command::new("kwriteconfig6").args(["--file", "kwinrc", "--group", GROUP, "--key", KEY, &list]).status().map_err(|e| e.to_string())?.success();
    if !ok {
        return Err("kwriteconfig6 failed".into());
    }
    effects.call::<_, _, ()>("reconfigureEffect", &(SHAPE_CORNERS,)).map_err(|e| e.to_string())?;
    log::info!("minice-glass: added {app_id} to kwinrc [{GROUP}] {KEY} ({SHAPE_CORNERS} draws its own outline over the glass frame)");
    Ok(())
}

/// The new `Exclusions` value (a KConfig string list: comma-separated, `\,` is a literal comma) with `app_id` added,
/// or `None` when an entry already matches it the way the effect matches (the window class contains the entry,
/// ignoring case; empty entries match nothing here).
pub fn with_exclusion(current: &str, app_id: &str) -> Option<String> {
    let id = app_id.to_lowercase();
    let entries = split_list(current);
    if entries.iter().any(|e| !e.is_empty() && id.contains(&e.to_lowercase())) {
        return None;
    }
    let mut out = current.to_owned();
    if !out.is_empty() {
        out.push(',');
    }
    out.push_str(&app_id.replace('\\', "\\\\").replace(',', "\\,"));
    Some(out)
}

fn split_list(s: &str) -> Vec<String> {
    let (mut out, mut cur, mut esc) = (Vec::new(), String::new(), false);
    for ch in s.chars() {
        match (esc, ch) {
            (true, c) => {
                cur.push(c);
                esc = false;
            }
            (false, '\\') => esc = true,
            (false, ',') => out.push(std::mem::take(&mut cur)),
            (false, c) => cur.push(c),
        }
    }
    if !s.is_empty() {
        out.push(cur);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_the_app_id_once() {
        assert_eq!(with_exclusion("", "minice-files").as_deref(), Some("minice-files"));
        assert_eq!(with_exclusion("steam,firefox", "minice-files").as_deref(), Some("steam,firefox,minice-files"));
        assert_eq!(with_exclusion("steam,minice-files", "minice-files"), None);
    }

    #[test]
    fn an_entry_the_effect_would_match_is_enough() {
        // the effect excludes a window whose class CONTAINS an entry, ignoring case
        assert_eq!(with_exclusion("Minice", "minice-files"), None);
        assert_eq!(with_exclusion("org.minice", "org.minice.Monitor"), None);
        // an empty entry is not taken as covering us
        assert_eq!(with_exclusion("steam,", "minice-files").as_deref(), Some("steam,,minice-files"));
    }

    #[test]
    fn escaped_commas_are_one_entry() {
        assert_eq!(split_list(r"a\,b,c"), vec!["a,b".to_string(), "c".to_string()]);
        assert_eq!(with_exclusion(r"x\,minice-files", "minice-files").as_deref(), Some(r"x\,minice-files,minice-files"));
    }
}
