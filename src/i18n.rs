//! The language the apps speak: English or Russian, following the system (owner, 2026-12-14: "if the system language
//! is Russian, Russian; if English, English").
//!
//! - [`detect`] is the pure rule: `MINICE_LANG` (an override for testing), then the first entry of `LANGUAGE` (a colon
//!   list; KDE writes it from System Settings), then `LC_ALL`, `LC_MESSAGES`, `LANG`; `ru…` means Russian, anything
//!   else English. [`lang`] applies it to the process environment once.
//! - [`plural`] picks the word form for a count: English `"one|other"`, Russian `"one|few|many"` (1 файл, 2 файла,
//!   5 файлов, 21 файл).
//! - [`fill`] puts values into a template's `{name}` slots (Russian word order differs, so templates, not concat);
//! - [`decimal`], [`bytes_unit`], [`date`] / [`day_month`], [`group_thousands`] spell numbers, sizes and dates.
//!
//! - [`audit`] is the source scan behind each app's "every key has a Russian entry" and "no English literal left" tests.
//!
//! The apps keep their own tables (an English key, a Russian value) and look strings up through [`Lang::pick`].
pub mod audit;

use std::cell::Cell;
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Lang {
    #[default]
    En,
    Ru,
}

impl Lang {
    /// `en` in English, `ru(en)` in Russian (falling back to `en` when the table has no entry).
    pub fn pick(self, en: &'static str, ru: impl FnOnce(&str) -> Option<&'static str>) -> &'static str {
        match self {
            Lang::En => en,
            Lang::Ru => ru(en).unwrap_or(en),
        }
    }

    /// The language a locale name (`ru_RU.UTF-8`, `ru`, `en_US`, `C`) asks for.
    pub fn from_locale(name: &str) -> Lang {
        let code = name.split(['_', '.', '@', '-']).next().unwrap_or("");
        if code.eq_ignore_ascii_case("ru") {
            Lang::Ru
        } else {
            Lang::En
        }
    }
}

/// The language the environment `var` asks for (pure: `var` reads one variable). See the module doc for the order.
pub fn detect(var: impl Fn(&str) -> Option<String>) -> Lang {
    locale_name(var).map(|v| Lang::from_locale(&v)).unwrap_or_default()
}

/// The locale name messages follow, before it is reduced to a [`Lang`]: `MINICE_LANG`, the first entry of
/// `LANGUAGE`, `LC_ALL`, `LC_MESSAGES`, `LANG` (`ru`, `ru_RU.UTF-8`, `C`). `.desktop` names use it too.
pub fn locale_name(var: impl Fn(&str) -> Option<String>) -> Option<String> {
    let set = |k: &str| var(k).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
    if let Some(v) = set("MINICE_LANG") {
        return Some(v);
    }
    if let Some(first) = set("LANGUAGE").and_then(|v| v.split(':').map(str::trim).find(|s| !s.is_empty()).map(str::to_owned)) {
        return Some(first);
    }
    ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|k| set(k))
}

thread_local! {
    static OVERRIDE: Cell<Option<Lang>> = const { Cell::new(None) };
}

/// The process's language: [`detect`] over the environment, read once; a [`scoped`] override on this thread wins.
pub fn lang() -> Lang {
    static ENV: OnceLock<Lang> = OnceLock::new();
    overridden().unwrap_or_else(|| *ENV.get_or_init(|| detect(|k| std::env::var(k).ok())))
}

/// The [`scoped`] override on this thread, if any (an app's test build defaults to English with it).
pub fn overridden() -> Option<Lang> {
    OVERRIDE.with(|o| o.get())
}

/// Run `f` with this thread speaking `lang` (tests, a preview).
pub fn scoped<R>(lang: Lang, f: impl FnOnce() -> R) -> R {
    struct Restore(Option<Lang>);
    impl Drop for Restore {
        fn drop(&mut self) {
            OVERRIDE.with(|o| o.set(self.0));
        }
    }
    let _restore = Restore(OVERRIDE.with(|o| o.replace(Some(lang))));
    f()
}

/// Russian plural class of a count: `One` (1, 21, 101), `Few` (2-4, 22-24), `Many` (0, 5-20, 25-30, 111).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuForm {
    One,
    Few,
    Many,
}

pub fn ru_form(n: u64) -> RuForm {
    let (d, h) = (n % 10, n % 100);
    if d == 1 && h != 11 {
        RuForm::One
    } else if (2..=4).contains(&d) && !(12..=14).contains(&h) {
        RuForm::Few
    } else {
        RuForm::Many
    }
}

/// The form of `forms` for `n`: English `"one|other"`, Russian `"one|few|many"`, separated by `|`. A missing form
/// falls back to the last one given.
pub fn plural(lang: Lang, n: u64, forms: &str) -> &str {
    let i = match lang {
        Lang::En => usize::from(n != 1),
        Lang::Ru => match ru_form(n) {
            RuForm::One => 0,
            RuForm::Few => 1,
            RuForm::Many => 2,
        },
    };
    let mut parts = forms.split('|');
    let last = forms.rsplit('|').next().unwrap_or(forms);
    parts.nth(i).unwrap_or(last)
}

/// `template` with each `{name}` replaced: `fill("Delete {name}?", &[("name", "a.txt")])`.
pub fn fill(template: &str, args: &[(&str, &str)]) -> String {
    let mut out = template.to_owned();
    for (k, v) in args {
        out = out.replace(&format!("{{{k}}}"), v);
    }
    out
}

/// A formatted number with the language's decimal separator: `"1.5"` stays in English, reads `"1,5"` in Russian.
pub fn decimal(lang: Lang, formatted: String) -> String {
    match lang {
        Lang::En => formatted,
        Lang::Ru => formatted.replace('.', ","),
    }
}

/// Digits grouped by thousands: `"5,184"` in English, `"5 184"` (a no-break space) in Russian.
pub fn group_thousands(lang: Lang, n: u64) -> String {
    let sep = match lang {
        Lang::En => ',',
        Lang::Ru => '\u{a0}',
    };
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3 * 2);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(sep);
        }
        out.push(c);
    }
    out
}

/// A size unit by power of 1024 (0 = bytes): KB/MB/GB/TB/PB, or КБ/МБ/ГБ/ТБ/ПБ in Russian. `0` is `"B"` / `"Б"`.
pub fn bytes_unit(lang: Lang, power: usize) -> &'static str {
    const EN: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    const RU: [&str; 6] = ["Б", "КБ", "МБ", "ГБ", "ТБ", "ПБ"];
    let p = power.min(5);
    match lang {
        Lang::En => EN[p],
        Lang::Ru => RU[p],
    }
}

/// The short month name, `month0` 0-11: "Jan" … "Dec"; in Russian the genitive used in dates, "янв" … "дек".
pub fn month_short(lang: Lang, month0: usize) -> &'static str {
    const EN: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    const RU: [&str; 12] = ["янв", "фев", "мар", "апр", "мая", "июн", "июл", "авг", "сен", "окт", "ноя", "дек"];
    let m = month0.min(11);
    match lang {
        Lang::En => EN[m],
        Lang::Ru => RU[m],
    }
}

/// "Dec 9" / "9 дек".
pub fn day_month(lang: Lang, day: u32, month0: usize) -> String {
    let m = month_short(lang, month0);
    match lang {
        Lang::En => format!("{m} {day}"),
        Lang::Ru => format!("{day} {m}"),
    }
}

/// "Dec 9, 2025" / "9 дек 2025".
pub fn date(lang: Lang, day: u32, month0: usize, year: i32) -> String {
    match lang {
        Lang::En => format!("{}, {year}", day_month(lang, day, month0)),
        Lang::Ru => format!("{} {year}", day_month(lang, day, month0)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |k| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| v.to_string())
    }

    #[test]
    fn the_language_follows_the_first_variable_that_is_set() {
        assert_eq!(detect(env(&[])), Lang::En, "nothing set: English");
        assert_eq!(detect(env(&[("LANG", "ru_RU.UTF-8")])), Lang::Ru);
        assert_eq!(detect(env(&[("LANG", "en_US.UTF-8")])), Lang::En);
        assert_eq!(detect(env(&[("LANG", "de_DE.UTF-8")])), Lang::En, "not Russian: English");
        // KDE's System Settings language goes to LANGUAGE, before the locale variables
        assert_eq!(detect(env(&[("LANGUAGE", "ru"), ("LANG", "en_US.UTF-8")])), Lang::Ru);
        assert_eq!(detect(env(&[("LANGUAGE", "en_US:ru"), ("LANG", "ru_RU.UTF-8")])), Lang::En, "the first entry of the list");
        assert_eq!(detect(env(&[("LANGUAGE", ":ru_RU:en")])), Lang::Ru, "empty entries are skipped");
        assert_eq!(detect(env(&[("LANGUAGE", ""), ("LANG", "ru_RU.UTF-8")])), Lang::Ru, "an empty LANGUAGE is not set");
        assert_eq!(detect(env(&[("LC_ALL", "C"), ("LANG", "ru_RU.UTF-8")])), Lang::En, "LC_ALL wins over LANG");
        assert_eq!(detect(env(&[("LC_MESSAGES", "ru_RU.UTF-8"), ("LANG", "en_US.UTF-8")])), Lang::Ru);
        assert_eq!(detect(env(&[("MINICE_LANG", "en"), ("LANGUAGE", "ru")])), Lang::En, "the override wins");
        assert_eq!(detect(env(&[("MINICE_LANG", "ru")])), Lang::Ru);
        assert_eq!(detect(env(&[("LANG", "rue_SK.UTF-8")])), Lang::En, "Rusyn is not Russian");
        assert_eq!(detect(env(&[("LANG", "RU_RU")])), Lang::Ru);
        assert_eq!(detect(env(&[("LANG", "ru-RU")])), Lang::Ru);
        assert_eq!(locale_name(env(&[("LANGUAGE", "ru_RU:en"), ("LANG", "en_US.UTF-8")])).as_deref(), Some("ru_RU"), ".desktop names follow it");
    }

    #[test]
    fn a_scoped_language_holds_only_inside() {
        let outer = lang();
        assert_eq!(scoped(Lang::Ru, lang), Lang::Ru);
        assert_eq!(scoped(Lang::Ru, || scoped(Lang::En, lang)), Lang::En);
        assert_eq!(lang(), outer);
        assert_eq!(overridden(), None);
    }

    #[test]
    fn russian_plurals() {
        let f = "{n} файл|{n} файла|{n} файлов";
        let got: Vec<&str> = [0, 1, 2, 5, 11, 21, 22, 25, 111, 12, 14, 104, 1001].iter().map(|&n| plural(Lang::Ru, n, f)).collect();
        let (one, few, many) = ("{n} файл", "{n} файла", "{n} файлов");
        assert_eq!(got, [many, one, few, many, many, one, few, many, many, many, many, few, one]);
    }

    #[test]
    fn english_plurals() {
        let f = "{n} file|{n} files";
        assert_eq!(plural(Lang::En, 1, f), "{n} file");
        for n in [0, 2, 5, 11, 21, 22, 25, 111] {
            assert_eq!(plural(Lang::En, n, f), "{n} files", "{n}");
        }
        assert_eq!(plural(Lang::Ru, 5, "a|b"), "b", "a missing form falls back to the last");
        assert_eq!(plural(Lang::En, 5, "same"), "same");
    }

    #[test]
    fn numbers_sizes_and_dates() {
        assert_eq!(decimal(Lang::En, format!("{:.1}", 1.5)), "1.5");
        assert_eq!(decimal(Lang::Ru, format!("{:.1} {}", 1.5, bytes_unit(Lang::Ru, 3))), "1,5 ГБ");
        assert_eq!(bytes_unit(Lang::En, 2), "MB");
        assert_eq!(bytes_unit(Lang::Ru, 9), "ПБ");
        assert_eq!(group_thousands(Lang::En, 1234567), "1,234,567");
        assert_eq!(group_thousands(Lang::Ru, 5184), "5\u{a0}184");
        assert_eq!(group_thousands(Lang::Ru, 412), "412");
        assert_eq!(day_month(Lang::En, 9, 11), "Dec 9");
        assert_eq!(day_month(Lang::Ru, 9, 11), "9 дек");
        assert_eq!(date(Lang::En, 9, 11, 2025), "Dec 9, 2025");
        assert_eq!(date(Lang::Ru, 1, 4, 2026), "1 мая 2026");
    }

    #[test]
    fn fill_replaces_named_slots() {
        assert_eq!(fill("Delete {name}? {n} left", &[("name", "a.txt"), ("n", "3")]), "Delete a.txt? 3 left");
        assert_eq!(fill("{x}", &[]), "{x}");
    }

    #[test]
    fn pick_falls_back_to_the_key() {
        let table = |k: &str| (k == "Open").then_some("Открыть");
        assert_eq!(Lang::Ru.pick("Open", table), "Открыть");
        assert_eq!(Lang::En.pick("Open", table), "Open");
        assert_eq!(Lang::Ru.pick("Missing", table), "Missing");
    }
}
