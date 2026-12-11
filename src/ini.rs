//! A KConfig-style INI reader (kdeglobals, kwinrc): `[Group]` or nested `[A][B]` headers, `key=value`
//! lines, `key[$i]` / `key[de]` suffixes dropped (the plain key wins), `#` comments. Read-only.
use iced::Color;
use std::collections::HashMap;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ini {
    groups: HashMap<String, HashMap<String, String>>,
}

impl Ini {
    pub fn parse(text: &str) -> Ini {
        let mut groups: HashMap<String, HashMap<String, String>> = HashMap::new();
        let mut cur = String::new();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            if line.starts_with('[') {
                // "[A][B]" is group "A][B" in KConfig terms; we keep the inner names joined by "/"
                let inner: Vec<&str> = line.split(']').filter_map(|p| p.trim().strip_prefix('[')).collect();
                if !inner.is_empty() {
                    cur = inner.join("/");
                }
                continue;
            }
            let Some((k, v)) = line.split_once('=') else { continue };
            let k = k.trim();
            // localised or flagged variants ("Name[de]", "key[$e]"): keep only the plain key
            if k.contains('[') {
                continue;
            }
            groups.entry(cur.clone()).or_default().insert(k.to_string(), v.trim().to_string());
        }
        Ini { groups }
    }

    pub fn read(path: &std::path::Path) -> Option<Ini> {
        std::fs::read_to_string(path).ok().map(|t| Ini::parse(&t))
    }

    pub fn get(&self, group: &str, key: &str) -> Option<&str> {
        self.groups.get(group)?.get(key).map(String::as_str)
    }

    pub fn has_group(&self, group: &str) -> bool {
        self.groups.contains_key(group)
    }

    /// A KDE colour value: `r,g,b` or `r,g,b,a` (0-255), or `#rrggbb`.
    pub fn color(&self, group: &str, key: &str) -> Option<Color> {
        parse_kde_color(self.get(group, key)?)
    }
}

pub fn parse_kde_color(v: &str) -> Option<Color> {
    let v = v.trim();
    if v.starts_with('#') {
        return crate::color::hex(v);
    }
    let n: Vec<u8> = v.split(',').map(|p| p.trim().parse::<u8>()).collect::<Result<_, _>>().ok()?;
    match n[..] {
        [r, g, b] => Some(Color::from_rgb8(r, g, b)),
        [r, g, b, a] => Some(Color::from_rgba8(r, g, b, a as f32 / 255.0)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_kde_groups_colors_and_skips_variants() {
        let ini = Ini::parse(
            "# c\n[General]\nColorScheme=Minice\nAccentColor=61,174,233\n\n[Colors:Window]\nBackgroundNormal=32,35,38\nForegroundNormal = 252,252,252\nName[de]=Fenster\n[Containments][1][General]\nk=v\n",
        );
        assert_eq!(ini.get("General", "ColorScheme"), Some("Minice"));
        assert_eq!(crate::color::to_hex(ini.color("Colors:Window", "BackgroundNormal").unwrap()), "#202326");
        assert_eq!(crate::color::to_hex(ini.color("Colors:Window", "ForegroundNormal").unwrap()), "#fcfcfc");
        assert_eq!(ini.get("Colors:Window", "Name"), None);
        assert_eq!(ini.get("Containments/1/General", "k"), Some("v"));
        assert!(parse_kde_color("1,2").is_none());
        assert_eq!(parse_kde_color("#3daee9").map(crate::color::to_hex).as_deref(), Some("#3daee9"));
    }
}
