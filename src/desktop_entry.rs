//! Reading a `.desktop` file's `[Desktop Entry]` group (freedesktop Desktop Entry spec): the `Name` to show, in the
//! user's language, and the `Icon`. Pure functions over the file's text; reading the file is the caller's (off the UI
//! thread).

/// `Icon=` of the `[Desktop Entry]` group.
pub fn icon(text: &str) -> Option<String> {
    entry_value(text, "Icon", None)
}

/// `Name=` of the `[Desktop Entry]` group in `locale` (`lang_COUNTRY.ENCODING@MODIFIER`, as in `LANG`): the spec's
/// order `Name[lang_COUNTRY@MODIFIER]`, `Name[lang_COUNTRY]`, `Name[lang@MODIFIER]`, `Name[lang]`, then `Name`.
pub fn name(text: &str, locale: Option<&str>) -> Option<String> {
    entry_value(text, "Name", locale)
}

/// The locale messages are shown in: [`crate::i18n::locale_name`] (`MINICE_LANG`, the first entry of `LANGUAGE`,
/// `LC_ALL`, `LC_MESSAGES`, `LANG`), so an app's names follow the language its own text does; `C`/`POSIX` count as none.
pub fn messages_locale() -> Option<String> {
    crate::i18n::locale_name(|k| std::env::var(k).ok()).filter(|v| v != "C" && v != "POSIX" && !v.starts_with("C."))
}

/// The localised keys to try for `locale`, most specific first.
fn locale_keys(locale: &str) -> Vec<String> {
    let (rest, modifier) = match locale.split_once('@') {
        Some((r, m)) => (r, Some(m)),
        None => (locale, None),
    };
    let rest = rest.split('.').next().unwrap_or(rest);
    let (lang, country) = match rest.split_once('_') {
        Some((l, c)) => (l, Some(c)),
        None => (rest, None),
    };
    let mut keys = Vec::new();
    if let (Some(c), Some(m)) = (country, modifier) {
        keys.push(format!("{lang}_{c}@{m}"));
    }
    if let Some(c) = country {
        keys.push(format!("{lang}_{c}"));
    }
    if let Some(m) = modifier {
        keys.push(format!("{lang}@{m}"));
    }
    if !lang.is_empty() {
        keys.push(lang.to_owned());
    }
    keys
}

fn entry_value(text: &str, key: &str, locale: Option<&str>) -> Option<String> {
    let wanted = locale.map(locale_keys).unwrap_or_default();
    // (rank in `wanted`, value); the plain key ranks last
    let mut best: Option<(usize, &str)> = None;
    let mut in_entry = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry || line.starts_with('#') {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else { continue };
        let k = k.trim();
        let rank = if k == key {
            wanted.len()
        } else if let Some(loc) = k.strip_prefix(key).and_then(|r| r.strip_prefix('[')).and_then(|r| r.strip_suffix(']')) {
            match wanted.iter().position(|w| w == loc) {
                Some(i) => i,
                None => continue,
            }
        } else {
            continue;
        };
        let v = v.trim();
        if !v.is_empty() && best.is_none_or(|(r, _)| rank < r) {
            best = Some((rank, v));
        }
    }
    best.map(|(_, v)| unescape(v))
}

/// The spec's escapes in string values: `\s`, `\n`, `\t`, `\r`, `\\`.
fn unescape(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    let mut it = v.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('\\') => out.push('\\'),
            Some(o) => {
                out.push('\\');
                out.push(o);
            }
            None => out.push('\\'),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEAM: &str = "[Desktop Entry]\nName=Steam\nName[ru]=Стим\nName[pt_BR]=Steam BR\nName[sr@latin]=Stim\n\
Comment=Application for managing and playing games\nIcon=steam\nType=Application\n\n[Desktop Action Store]\nName=Store\n";

    #[test]
    fn the_name_follows_the_language_like_the_spec_says() {
        assert_eq!(name(STEAM, None).as_deref(), Some("Steam"));
        assert_eq!(name(STEAM, Some("en_US.UTF-8")).as_deref(), Some("Steam"));
        assert_eq!(name(STEAM, Some("ru_RU.UTF-8")).as_deref(), Some("Стим"));
        assert_eq!(name(STEAM, Some("pt_BR.UTF-8")).as_deref(), Some("Steam BR"));
        assert_eq!(name(STEAM, Some("pt_PT.UTF-8")).as_deref(), Some("Steam"));
        assert_eq!(name(STEAM, Some("sr_RS@latin")).as_deref(), Some("Stim"));
    }

    #[test]
    fn only_the_desktop_entry_group_counts() {
        assert_eq!(name("[Desktop Action Store]\nName=Store\n", None), None);
        assert_eq!(name("[Desktop Entry]\nType=Link\nName=  \n", None), None);
        assert_eq!(icon(STEAM).as_deref(), Some("steam"));
        assert_eq!(icon("[Desktop Entry]\nName=K\nIcon=utilities-terminal\n[Desktop Action new]\nIcon=other\n").as_deref(), Some("utilities-terminal"));
        assert_eq!(icon("[Desktop Entry]\nName=K\n"), None);
    }

    #[test]
    fn escapes_are_read() {
        assert_eq!(name("[Desktop Entry]\nName=Two\\sWords\\\\x\n", None).as_deref(), Some("Two Words\\x"));
    }

    #[test]
    fn locale_keys_go_from_specific_to_plain() {
        assert_eq!(locale_keys("sr_RS.UTF-8@latin"), ["sr_RS@latin", "sr_RS", "sr@latin", "sr"]);
        assert_eq!(locale_keys("de"), ["de"]);
    }
}
