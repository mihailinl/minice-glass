//! KWin effects that redraw a window's own frame.
//!
//! "KDE Rounded Corners" (`kwin4_effect_shapecorners`, a popular third-party effect) re-rounds every normal window and,
//! by default, strokes a 1 px OPAQUE BLACK outline on its outermost pixels (`OutlineColor=black`, alpha 255,
//! `OutlineThickness=1`). A glass window draws its own corners (radius 20) and rim (§2), so with that effect loaded it
//! gets a black line on every edge and, when the effect's radius is smaller than ours, the outline cuts through the
//! transparent corners. The effect has no per-window opt-out a client can set, only `[Round-Corners] Exclusions` in
//! kwinrc (substrings of the window class or caption). [`keep_own_frame`] adds the app id there, once, and only while
//! the effect is loaded, then asks KWin to reload the effect's settings. Nothing else in kwinrc is touched.
//!
//! The list is read, extended and written back as one step under an exclusive lock (`.kwinrc.minice-glass.lock` next
//! to kwinrc): two apps starting together each read the old list and the second write dropped the first app's entry.
use std::fs::File;
use std::os::fd::AsRawFd;
use std::path::Path;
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
    let kwinrc = crate::system::Paths::from_env().kwinrc();
    let added = add_exclusion(&kwinrc, app_id, || read_list(&kwinrc), |list| write_list(&kwinrc, list))?;
    if !added {
        return Ok(());
    }
    effects.call::<_, _, ()>("reconfigureEffect", &(SHAPE_CORNERS,)).map_err(|e| e.to_string())?;
    log::info!("minice-glass: added {app_id} to kwinrc [{GROUP}] {KEY} ({SHAPE_CORNERS} draws its own outline over the glass frame)");
    Ok(())
}

/// Add `app_id` to the list in `config` (kwinrc), read with `read` and written with `write` while holding the lock
/// file next to it, so another app doing the same at the same moment cannot lose this entry or lose its own. Returns
/// whether it wrote.
pub fn add_exclusion(
    config: &Path,
    app_id: &str,
    read: impl FnOnce() -> Result<String, String>,
    write: impl FnOnce(&str) -> Result<(), String>,
) -> Result<bool, String> {
    let _lock = lock_beside(config)?;
    let Some(list) = with_exclusion(&read()?, app_id) else { return Ok(false) };
    write(&list)?;
    Ok(true)
}

/// An exclusive `flock` on `.<name>.minice-glass.lock` beside `config`, held until the file is dropped. (Not KConfig's
/// own `<name>.lock`: that is a QLockFile, which kwriteconfig6 takes and releases by itself inside the write.)
fn lock_beside(config: &Path) -> Result<File, String> {
    let name = config.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let path = config.with_file_name(format!(".{name}.minice-glass.lock"));
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let f = File::options().create(true).truncate(false).write(true).open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    loop {
        // SAFETY: flock on a descriptor this function owns; it is released when `f` is closed.
        if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX) } == 0 {
            return Ok(f);
        }
        let err = std::io::Error::last_os_error();
        if err.kind() != std::io::ErrorKind::Interrupted {
            return Err(format!("lock {}: {err}", path.display()));
        }
    }
}

fn read_list(kwinrc: &Path) -> Result<String, String> {
    let out = Command::new("kreadconfig6").arg("--file").arg(kwinrc).args(["--group", GROUP, "--key", KEY]).output().map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&out.stdout).trim_end_matches('\n').to_owned())
}

fn write_list(kwinrc: &Path, list: &str) -> Result<(), String> {
    let ok = Command::new("kwriteconfig6").arg("--file").arg(kwinrc).args(["--group", GROUP, "--key", KEY, list]).status().map_err(|e| e.to_string())?.success();
    if ok { Ok(()) } else { Err("kwriteconfig6 failed".into()) }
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

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let base = std::env::var_os("TMPDIR").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir);
        let d = base.join(format!("glass-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// The race from 2026-12-11: Files and Monitor started within a second and kwinrc kept only Monitor's entry. Here
    /// eight writers read a plain file, wait (so all of them have read before any writes, were they not serialised),
    /// and write back; every entry must survive.
    #[test]
    fn concurrent_writers_keep_every_entry() {
        let d = temp_dir("kwinrc-race");
        let config = d.join("kwinrc");
        let list = d.join("list");
        std::fs::write(&list, "steam").unwrap();
        let ids: Vec<String> = (0..8).map(|i| format!("org.minice.App{i}")).collect();
        let handles: Vec<_> = ids
            .iter()
            .cloned()
            .map(|id| {
                let (config, list) = (config.clone(), list.clone());
                std::thread::spawn(move || {
                    add_exclusion(
                        &config,
                        &id,
                        || {
                            let s = std::fs::read_to_string(&list).map_err(|e| e.to_string());
                            std::thread::sleep(std::time::Duration::from_millis(40));
                            s
                        },
                        |v| std::fs::write(&list, v).map_err(|e| e.to_string()),
                    )
                    .unwrap()
                })
            })
            .collect();
        assert!(handles.into_iter().all(|h| h.join().unwrap()), "each one wrote");
        let got = std::fs::read_to_string(&list).unwrap();
        let entries = split_list(&got);
        assert_eq!(entries[0], "steam");
        for id in &ids {
            assert!(entries.contains(id), "{id} lost: {got}");
        }
        // a second run finds itself and writes nothing
        assert!(!add_exclusion(&config, &ids[0], || Ok(got.clone()), |_| panic!("no write")).unwrap());
        std::fs::remove_dir_all(d).unwrap();
    }

    /// The same with the real KConfig tools on a temporary kwinrc (skipped where they are not installed).
    #[test]
    fn concurrent_kconfig_writers_keep_both_entries() {
        if Command::new("kreadconfig6").arg("--help").output().is_err() || Command::new("kwriteconfig6").arg("--help").output().is_err() {
            return;
        }
        let d = temp_dir("kwinrc-kconfig");
        let kwinrc = d.join("kwinrc");
        std::fs::write(&kwinrc, "[Round-Corners]\nExclusions=steam\n\n[Other]\nKeep=1\n").unwrap();
        let handles: Vec<_> = ["org.minice.Files", "org.minice.Monitor", "org.minice.Third"]
            .into_iter()
            .map(|id| {
                let kwinrc = kwinrc.clone();
                std::thread::spawn(move || {
                    let slow_read = || {
                        let v = read_list(&kwinrc);
                        std::thread::sleep(std::time::Duration::from_millis(60));
                        v
                    };
                    add_exclusion(&kwinrc, id, slow_read, |v| write_list(&kwinrc, v)).unwrap()
                })
            })
            .collect();
        for h in handles {
            assert!(h.join().unwrap());
        }
        let got = read_list(&kwinrc).unwrap();
        for id in ["steam", "org.minice.Files", "org.minice.Monitor", "org.minice.Third"] {
            assert!(split_list(&got).iter().any(|e| e == id), "{id} lost: {got}");
        }
        let text = std::fs::read_to_string(&kwinrc).unwrap();
        assert!(text.contains("org.minice.Monitor") && text.contains("Keep=1"), "written to the temp file, the rest kept: {text}");
        std::fs::remove_dir_all(d).unwrap();
    }
}
