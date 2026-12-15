//! Source checks behind the apps' translation tests: which keys the code looks up (`t("…")`, `tn("…", n)`), and
//! which English-looking string literals sit outside those lookups. A small Rust lexer (comments, strings, raw
//! strings, char literals) over the app's own `src/`; test modules (`#[cfg(test)]` items) and log / panic lines are
//! skipped. Used from each app's `tr` tests, so it is plain code, not `cfg(test)`.
use std::path::Path;

/// One string literal in a source file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Literal {
    pub file: String,
    pub line: usize,
    /// The literal's value (escapes `\"`, `\\`, `\n`, `\t`, `\u{…}` resolved; raw strings as written).
    pub text: String,
    /// The identifier right before the `(` that opens the call this literal is the FIRST argument of, if any
    /// (`t` in `t("Open")`, `tn` in `tn("{n} file|{n} files", n)`).
    pub call: Option<String>,
}

/// Lines holding one of these are diagnostics, not UI: their literals are not checked.
pub const DIAGNOSTIC_MARKERS: &[&str] = &[
    "eprintln!",
    "println!",
    "log::",
    "panic!",
    "unreachable!",
    "assert",
    "debug!",
    "warn!",
    "info!",
    "error!",
    "trace!",
    ".expect(",
    "#[",
    "env::var",
    "var_os(",
];

/// Every `.rs` file under `dir`, as (path relative to `dir`'s parent, text), sorted.
pub fn rust_sources(dir: &Path) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let base = dir.parent().unwrap_or(dir);
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "rs") {
                if let Ok(text) = std::fs::read_to_string(&p) {
                    out.push((p.strip_prefix(base).unwrap_or(&p).display().to_string(), text));
                }
            }
        }
    }
    out.sort();
    out
}

/// The string literals of `src` outside `#[cfg(test)]` items and diagnostic lines ([`DIAGNOSTIC_MARKERS`]).
pub fn literals(file: &str, src: &str) -> Vec<Literal> {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let mut line = 1;
    // brace depth, and the depth at which a skipped #[cfg(test)] item ends (None: not skipping)
    let mut depth = 0usize;
    let mut skip_until: Option<usize> = None;
    let mut pending_test_attr = false;
    let lines: Vec<&str> = src.lines().collect();
    let diagnostic = |line: usize| lines.get(line - 1).is_some_and(|l| DIAGNOSTIC_MARKERS.iter().any(|m| l.contains(m)));
    while i < b.len() {
        let c = b[i];
        match c {
            b'\n' => {
                line += 1;
                i += 1;
            }
            b'/' if b.get(i + 1) == Some(&b'/') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                i += 2;
                while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                    if b[i] == b'\n' {
                        line += 1;
                    }
                    i += 1;
                }
                i += 2;
            }
            b'#' if src[i..].starts_with("#[cfg(test)]") => {
                pending_test_attr = skip_until.is_none();
                i += "#[cfg(test)]".len();
            }
            b'{' => {
                if pending_test_attr {
                    skip_until = Some(depth);
                    pending_test_attr = false;
                }
                depth += 1;
                i += 1;
            }
            b'}' => {
                depth = depth.saturating_sub(1);
                if skip_until == Some(depth) {
                    skip_until = None;
                }
                i += 1;
            }
            b';' => {
                // `#[cfg(test)] use …;` / `#[cfg(test)] const …;` end without a block
                pending_test_attr = false;
                i += 1;
            }
            b'\'' => {
                // a char literal ('"', '\'', '\u{..}') or a lifetime ('a)
                if b.get(i + 1) == Some(&b'\\') {
                    i += 2;
                    while i < b.len() && b[i] != b'\'' {
                        i += 1;
                    }
                    i += 1;
                } else if b.get(i + 2) == Some(&b'\'') || (i + 1 < b.len() && src[i + 1..].chars().nth(1) == Some('\'')) {
                    let ch = src[i + 1..].chars().next().map(char::len_utf8).unwrap_or(1);
                    i += 1 + ch + 1;
                } else {
                    i += 1;
                }
            }
            b'r' | b'b' if is_raw_start(b, i) => {
                let start_line = line;
                let mut j = i + 1;
                if b[i] == b'b' {
                    j += 1;
                }
                let mut hashes = 0;
                while b.get(j) == Some(&b'#') {
                    hashes += 1;
                    j += 1;
                }
                j += 1; // the opening quote
                let body_start = j;
                let close: String = std::iter::once('"').chain(std::iter::repeat_n('#', hashes)).collect();
                let end = src[j..].find(&close).map(|k| j + k).unwrap_or(b.len());
                let text = src[body_start..end].to_owned();
                line += text.matches('\n').count();
                if skip_until.is_none() && !diagnostic(start_line) {
                    out.push(Literal { file: file.into(), line: start_line, text, call: call_before(src, i) });
                }
                i = (end + close.len()).min(b.len());
            }
            b'"' => {
                let start_line = line;
                let mut j = i + 1;
                let mut text = String::new();
                while j < b.len() && b[j] != b'"' {
                    if b[j] == b'\\' {
                        let (ch, len) = unescape(&src[j..]);
                        if let Some(ch) = ch {
                            text.push(ch);
                        }
                        line += src[j..j + len].matches('\n').count();
                        j += len;
                    } else {
                        let ch = src[j..].chars().next().unwrap_or('?');
                        if ch == '\n' {
                            line += 1;
                        }
                        text.push(ch);
                        j += ch.len_utf8();
                    }
                }
                if skip_until.is_none() && !diagnostic(start_line) {
                    out.push(Literal { file: file.into(), line: start_line, text, call: call_before(src, i) });
                }
                i = j + 1;
            }
            _ if c.is_ascii_alphanumeric() || c == b'_' => {
                // skip a whole identifier, so `r` / `b` inside one never starts a raw string
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                    i += 1;
                }
            }
            _ => i += 1,
        }
    }
    out
}

fn is_raw_start(b: &[u8], i: usize) -> bool {
    let mut j = i + 1;
    if b[i] == b'b' {
        if b.get(j) == Some(&b'"') {
            return false; // a byte string: lexed as a plain string next
        }
        if b.get(j) != Some(&b'r') {
            return false;
        }
        j += 1;
    }
    while b.get(j) == Some(&b'#') {
        j += 1;
    }
    b.get(j) == Some(&b'"')
}

/// One escape at the start of `s` (`\n`, `\"`, `\u{..}`, a line continuation): the char and the bytes it took.
fn unescape(s: &str) -> (Option<char>, usize) {
    let b = s.as_bytes();
    match b.get(1) {
        Some(b'n') => (Some('\n'), 2),
        Some(b't') => (Some('\t'), 2),
        Some(b'r') => (Some('\r'), 2),
        Some(b'0') => (Some('\0'), 2),
        Some(b'\\') => (Some('\\'), 2),
        Some(b'"') => (Some('"'), 2),
        Some(b'\'') => (Some('\''), 2),
        Some(b'u') => {
            let end = s.find('}').unwrap_or(s.len() - 1);
            let ch = u32::from_str_radix(&s[3..end], 16).ok().and_then(char::from_u32);
            (ch, end + 1)
        }
        Some(b'x') => (u8::from_str_radix(s.get(2..4).unwrap_or(""), 16).ok().map(char::from), 4),
        Some(b'\n') => {
            // a line continuation: the newline and the next line's leading whitespace vanish
            let rest = &s[2..];
            let ws = rest.len() - rest.trim_start().len();
            (None, 2 + ws)
        }
        _ => (None, 1),
    }
}

/// The identifier before the `(` right in front of the literal at `at` (spaces allowed): `t` for `t("x")`.
fn call_before(src: &str, at: usize) -> Option<String> {
    let before = src[..at].trim_end();
    let before = before.strip_suffix('(')?.trim_end();
    let ident: String = before.chars().rev().take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '!').collect();
    (!ident.is_empty()).then(|| ident.chars().rev().collect())
}

/// The keys `src` looks up through the functions `fns` (their first argument, a literal).
pub fn keys(literals: &[Literal], fns: &[&str]) -> Vec<Literal> {
    literals.iter().filter(|l| l.call.as_deref().is_some_and(|c| fns.contains(&c))).cloned().collect()
}

/// Whether a literal reads as English words a person would see: a capitalised word (`"Open"`, `"Copy to…"`), or a
/// phrase with a lowercase word of three or more letters (`"{n} items"`, `"no such file"`). Identifiers, paths, MIME
/// types, D-Bus names, env var names and format-only strings are not.
pub fn looks_english(s: &str) -> bool {
    let mut plain = String::with_capacity(s.len());
    let mut in_brace = false;
    for c in s.chars() {
        match c {
            '{' => in_brace = true,
            '}' => in_brace = false,
            _ if !in_brace => plain.push(c),
            _ => {}
        }
    }
    let t = plain.trim();
    if t.is_empty() || t.contains("::") || t.starts_with('/') || t.starts_with('.') || t.starts_with('-') {
        return false;
    }
    let codey = |w: &str| w.contains(['/', '_', '=', '.', ':', '\\', '$', '%', '<', '>', '@']) && !w.ends_with(['.', ':']);
    let words: Vec<&str> = t.split_whitespace().collect();
    if words.len() == 1 {
        let w = words[0].trim_end_matches(['…', '.', ':', '!', '?']);
        let mut cs = w.chars();
        let wordy = !codey(w) && w.chars().all(|c| c.is_ascii_alphabetic() || c == '\'' || c == '-');
        let capitalised = cs.next().is_some_and(|c| c.is_ascii_uppercase()) && cs.next().is_some_and(|c| c.is_ascii_lowercase());
        // "{n} items": a lowercase word next to a placeholder is a phrase too
        let counted = plain.len() < s.len() && w.len() >= 3 && w.chars().all(|c| c.is_ascii_lowercase());
        return wordy && (capitalised || counted);
    }
    if words.iter().any(|w| codey(w)) && words.iter().filter(|w| codey(w)).count() * 2 >= words.len() {
        return false;
    }
    words.iter().any(|w| {
        let w = w.trim_matches(|c: char| !c.is_ascii_alphabetic());
        w.len() >= 3 && w.chars().all(|c| c.is_ascii_alphabetic()) && w.chars().skip(1).all(|c| c.is_ascii_lowercase())
    })
}

/// The checks behind an app's translation tests, each a list of problems (empty: pass). `sources` are the app's
/// `src/` files ([`rust_sources`]); `fns` the lookup calls (`["tr", "trf", "trn", "trk!"]`); `table` the English →
/// Russian entries; `allowed` (file, literal) pairs that read as English but are not UI; `skipped` whole files.
pub struct Check<'a> {
    pub sources: Vec<(String, String)>,
    pub fns: &'a [&'a str],
    pub table: &'a [(&'a str, &'a str)],
    pub allowed: &'a [(&'a str, &'a str)],
    pub skipped: &'a [&'a str],
}

impl Check<'_> {
    fn used(&self) -> Vec<Literal> {
        self.sources.iter().flat_map(|(f, s)| keys(&literals(f, s), self.fns)).collect()
    }

    /// Keys the code looks up that the table lacks.
    pub fn missing_keys(&self) -> Vec<String> {
        let have: std::collections::HashSet<&str> = self.table.iter().map(|(en, _)| *en).collect();
        self.used().into_iter().filter(|k| !have.contains(k.text.as_str())).map(|k| format!("{}:{} {:?}", k.file, k.line, k.text)).collect()
    }

    /// Table entries no code uses, and keys listed twice.
    pub fn unused_entries(&self) -> Vec<String> {
        let used: std::collections::HashSet<String> = self.used().into_iter().map(|k| k.text).collect();
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        for (en, _) in self.table {
            if !seen.insert(*en) {
                out.push(format!("{en:?} twice in the table"));
            }
            if !used.contains(*en) {
                out.push(format!("{en:?} is in the table but no code uses it"));
            }
        }
        out
    }

    /// Entries that are empty, lose or gain a `{slot}`, or have the wrong number of plural forms (English
    /// `one|other`, Russian `one|few|many`).
    pub fn bad_entries(&self) -> Vec<String> {
        fn slots(s: &str) -> Vec<&str> {
            let mut v: Vec<&str> = s.split('{').skip(1).filter_map(|p| p.split_once('}')).map(|(n, _)| n).collect();
            v.sort();
            v.dedup();
            v
        }
        let mut out = Vec::new();
        for (en, ru) in self.table {
            if ru.trim().is_empty() {
                out.push(format!("{en:?}: empty"));
            }
            if slots(en) != slots(ru) {
                out.push(format!("{en:?} → {ru:?}: the slots differ"));
            }
            let (e, r) = (en.split('|').count(), ru.split('|').count());
            if (e, r) != (1, 1) && (e, r) != (2, 3) {
                out.push(format!("{en:?} → {ru:?}: {e} English and {r} Russian forms (plain 1 and 1, plural 2 and 3)"));
            }
        }
        out
    }

    /// English-looking literals outside the lookups ([`looks_english`]), and allow-list entries no literal needs.
    pub fn stray_literals(&self) -> Vec<String> {
        let mut used_allowed = std::collections::HashSet::new();
        let mut out = Vec::new();
        for (f, s) in &self.sources {
            if self.skipped.contains(&f.as_str()) {
                continue;
            }
            for l in literals(f, s) {
                if l.call.as_deref().is_some_and(|c| self.fns.contains(&c)) {
                    continue;
                }
                if let Some(a) = self.allowed.iter().find(|(af, al)| af == f && *al == l.text) {
                    used_allowed.insert(*a);
                    continue;
                }
                if looks_english(&l.text) {
                    out.push(format!("{}:{} {:?}", l.file, l.line, l.text));
                }
            }
        }
        out.extend(self.allowed.iter().filter(|a| !used_allowed.contains(*a)).map(|a| format!("allow-list entry no literal needs: {a:?}")));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literals_and_the_call_they_open() {
        let src = r##"
fn view() {
    let a = t("Open");
    let b = tn( "{n} file|{n} files", n);
    let c = format!("{} — {}", x, "Rename…");
    let q = '"'; let l: &'static str = "after \"quotes\"";
    eprintln!("Not checked: a log line");
    let r = r#"raw "text""#;
    // "a comment"
    /* "a block comment" */
}
#[cfg(test)]
mod tests {
    fn x() { let y = "Inside tests"; { "nested" }; }
}
fn after() { "After the tests" }
"##;
        let l = literals("f.rs", src);
        let texts: Vec<&str> = l.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(texts, ["Open", "{n} file|{n} files", "{} — {}", "Rename…", "after \"quotes\"", "raw \"text\"", "After the tests"]);
        assert_eq!(l[0].call.as_deref(), Some("t"));
        assert_eq!(l[1].call.as_deref(), Some("tn"));
        assert_eq!(l[2].call.as_deref(), Some("format!"));
        assert_eq!(l[3].call, None);
        assert_eq!(l[0].line, 3);
        assert_eq!(l.last().unwrap().line, 16);
        assert_eq!(keys(&l, &["t", "tn"]).len(), 2);
    }

    #[test]
    fn continuation_lines_and_unicode_escapes() {
        let l = literals("f.rs", "let s = \"one \\\n    two \\u{2026}\";");
        assert_eq!(l[0].text, "one two …");
    }

    #[test]
    fn the_checks_find_each_problem() {
        let src = "fn v() { tr(\"Open\"); tr(\"Gone\"); trn(\"{n} file|{n} files\", 2); label(\"Left over\"); x(\"Exec\"); }";
        let table = [("Open", "Открыть"), ("Unused", "Лишнее"), ("{n} file|{n} files", "{n} файл|{n} файла"), ("Open", "Открыть")];
        let c = Check {
            sources: vec![("src/a.rs".into(), src.into()), ("src/skip.rs".into(), "fn s() { \"Never checked\" }".into())],
            fns: &["tr", "trn"],
            table: &table,
            allowed: &[("src/a.rs", "Exec"), ("src/a.rs", "Stale")],
            skipped: &["src/skip.rs"],
        };
        assert_eq!(c.missing_keys(), ["src/a.rs:1 \"Gone\""]);
        assert_eq!(c.unused_entries(), ["\"Unused\" is in the table but no code uses it", "\"Open\" twice in the table"]);
        let bad = c.bad_entries();
        assert_eq!(bad.len(), 1, "{bad:?}");
        assert!(bad[0].contains("2 English and 2 Russian forms"), "{bad:?}");
        assert_eq!(c.stray_literals(), ["src/a.rs:1 \"Left over\"", "allow-list entry no literal needs: (\"src/a.rs\", \"Stale\")"]);
    }

    #[test]
    fn what_reads_as_english() {
        for s in ["Open", "Copy to…", "{n} items", "no such file", "Rename", "Free space", "Can't open"] {
            assert!(looks_english(s), "{s}");
        }
        for s in [
            "", "{}", "{n}", "org.freedesktop.UDisks2", "MINICE_LANG", "/usr/share", "inode/directory", "x-scheme-handler/http",
            "OK", "a", "{}: {}", "%d", "--help", "text/plain;charset=utf-8", "ru_RU.UTF-8", "ID_FS_TYPE", "{:.1}",
        ] {
            assert!(!looks_english(s), "{s}");
        }
    }
}
