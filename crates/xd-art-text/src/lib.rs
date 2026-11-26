//! Interface text in English and Portuguese, for the desktop app and the command line
//! tool. No translation library: the English text is the key, and [`tr`] looks it up
//! in one sorted table per language.
//!
//! ```
//! use xd_art_text::{Lang, fill, set, tr};
//!
//! set(Lang::Pt);
//! assert_eq!(tr("undo"), "desfazer");
//! assert_eq!(fill(tr("{0} colors"), &[&16]), "16 cores");
//! set(Lang::En);
//! assert_eq!(tr("undo"), "undo");
//! ```
//!
//! Text that is not in the table comes back unchanged, so a missing translation shows
//! English instead of breaking. A test in this crate reads the sources of the app and
//! the command line tool and fails when a string passed to `tr` has no translation.
//! `CONTRIBUTING.md` explains how to add a language.
//!
//! Other languages come from plain text files that need no rebuilding ([`parse`]): a
//! header with the language's name and code, then one `English text = translation` per
//! line. [`set_file`] puts one in use; anything it does not translate shows in English.

use std::fmt::Display;
use std::sync::atomic::{AtomicU8, Ordering};

mod pt;

/// A language of the interface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    /// English, the language of the sources.
    En,
    /// Brazilian Portuguese.
    Pt,
}

impl Lang {
    /// Every language, in menu order.
    pub const ALL: [Lang; 2] = [Lang::En, Lang::Pt];

    /// The language's own name.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::Pt => "Português",
        }
    }

    /// Short code: `en` or `pt`.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Pt => "pt",
        }
    }

    /// The language for a code or locale name like `pt`, `pt_BR.UTF-8` or `pt-BR`.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Lang> {
        let lower = code.trim().to_ascii_lowercase();
        let base = lower.split(['_', '-', '.', '@']).next().unwrap_or("");
        match base {
            "en" | "c" | "posix" => Some(Lang::En),
            "pt" => Some(Lang::Pt),
            _ => None,
        }
    }

    fn table(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Lang::En => &[],
            Lang::Pt => pt::TABLE,
        }
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

/// A language read from a file.
#[derive(Clone, Copy, Debug)]
pub struct LangFile {
    /// The language's own name, from `name`.
    pub name: &'static str,
    /// Its code, from `code`.
    pub code: &'static str,
    /// English text and its translation, sorted by the English.
    pub table: &'static [(&'static str, &'static str)],
}

/// The language file in use, if one is.
static FILE: std::sync::RwLock<Option<LangFile>> = std::sync::RwLock::new(None);

/// The language in `text`: lines `name = ...` and `code = ...`, then one
/// `English text = translation` per line. Blank lines and lines starting with `#` are
/// skipped, an empty translation counts as none, and `\n` in either side stands for a
/// line break. The strings live as long as the program, so a file is best read once.
///
/// # Errors
///
/// A line without ` = `, or no `name` or `code`; the message says which line.
pub fn parse(text: &str) -> Result<LangFile, String> {
    let (mut name, mut code) = (None, None);
    let mut table: Vec<(&'static str, &'static str)> = Vec::new();
    let keep = |v: &str| -> &'static str { Box::leak(v.replace("\\n", "\n").into_boxed_str()) };
    for (n, line) in text.lines().enumerate() {
        let line = line.trim_end_matches('\r');
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let (k, v) = line.split_once(" = ").ok_or_else(|| {
            format!(
                "line {}: no \" = \" between the English and the translation",
                n + 1
            )
        })?;
        match k.trim() {
            "name" if name.is_none() => name = Some(keep(v.trim())),
            "code" if code.is_none() => code = Some(keep(v.trim())),
            _ if v.trim().is_empty() => {}
            _ => table.push((keep(k.trim()), keep(v.trim()))),
        }
    }
    table.sort_by(|a, b| a.0.cmp(b.0));
    table.dedup_by(|a, b| a.0 == b.0);
    Ok(LangFile {
        name: name.ok_or("the file has no name = line")?,
        code: code.ok_or("the file has no code = line")?,
        table: Box::leak(table.into_boxed_slice()),
    })
}

/// Puts `file` in use for every later [`tr`] call, or goes back to the built-in
/// language with `None`.
pub fn set_file(file: Option<LangFile>) {
    if let Ok(mut f) = FILE.write() {
        *f = file;
    }
}

/// The language file in use, if any.
#[must_use]
pub fn file() -> Option<LangFile> {
    FILE.read().ok().and_then(|f| *f)
}

/// Sets the language for every later [`tr`] call, leaving any language file.
pub fn set(lang: Lang) {
    set_file(None);
    CURRENT.store(lang as u8, Ordering::Relaxed);
}

/// The language in use.
#[must_use]
pub fn current() -> Lang {
    match CURRENT.load(Ordering::Relaxed) {
        1 => Lang::Pt,
        _ => Lang::En,
    }
}

/// `text` in the current language, or `text` itself when there is no translation.
#[must_use]
pub fn tr(text: &str) -> &str {
    let table = file().map_or_else(|| current().table(), |f| f.table);
    match table.binary_search_by(|(k, _)| (*k).cmp(text)) {
        Ok(i) => table[i].1,
        Err(_) => text,
    }
}

/// Marks text that is translated later, where it is shown: a label kept in a table,
/// for example. It returns `text` unchanged; the completeness test looks for it.
#[must_use]
pub const fn mark(text: &'static str) -> &'static str {
    text
}

/// Replaces `{0}`, `{1}`, ... in `template` with `args`. Translations can put the
/// values in another order than English does.
#[must_use]
pub fn fill(template: &str, args: &[&dyn Display]) -> String {
    let mut out = String::with_capacity(template.len() + 16);
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        match after
            .find('}')
            .and_then(|close| after[..close].parse::<usize>().ok().map(|i| (i, close)))
        {
            Some((i, close)) => {
                if let Some(a) = args.get(i) {
                    out.push_str(&a.to_string());
                }
                rest = &after[close + 1..];
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The language of the system: `XD_ART_LANG` first, then the usual locale variables,
/// then (on Windows) the user's locale setting. English when nothing matches.
#[must_use]
pub fn detect() -> Lang {
    for var in ["XD_ART_LANG", "LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Some(l) = std::env::var(var)
            .ok()
            .filter(|v| !v.is_empty())
            .and_then(|v| Lang::from_code(&v))
        {
            return l;
        }
    }
    system_locale()
        .and_then(|s| Lang::from_code(&s))
        .unwrap_or(Lang::En)
}

#[cfg(windows)]
fn system_locale() -> Option<String> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetUserDefaultLocaleName(name: *mut u16, len: i32) -> i32;
    }
    let mut buf = [0u16; 85];
    // SAFETY: the buffer is valid for writes of `buf.len()` UTF-16 units, which is the
    // length passed; the function writes at most that many and returns how many.
    let n = unsafe { GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32) };
    let n = usize::try_from(n).ok().filter(|&n| n > 1)?;
    String::from_utf16(&buf[..n - 1]).ok()
}

#[cfg(not(windows))]
fn system_locale() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_are_sorted_and_unique() {
        for lang in Lang::ALL {
            for w in lang.table().windows(2) {
                assert!(
                    w[0].0 < w[1].0,
                    "{:?}: {:?} before {:?}",
                    lang,
                    w[0].0,
                    w[1].0
                );
            }
        }
    }

    #[test]
    fn placeholders_match() {
        let count = |s: &str| (0..9).filter(|i| s.contains(&format!("{{{i}}}"))).count();
        for (k, v) in pt::TABLE {
            assert_eq!(count(k), count(v), "{k:?} -> {v:?}");
            assert!(!v.is_empty(), "{k:?}");
        }
    }

    #[test]
    fn fill_puts_values_in_place() {
        assert_eq!(fill("{1} of {0}", &[&"a", &2]), "2 of a");
        assert_eq!(fill("no braces", &[]), "no braces");
        assert_eq!(fill("{x} stays, {0}", &[&1]), "{x} stays, 1");
        assert_eq!(fill("{5} missing", &[&1]), " missing");
    }

    #[test]
    fn codes() {
        assert_eq!(Lang::from_code("pt_BR.UTF-8"), Some(Lang::Pt));
        assert_eq!(Lang::from_code("pt-PT"), Some(Lang::Pt));
        assert_eq!(Lang::from_code("en_US"), Some(Lang::En));
        assert_eq!(Lang::from_code("C"), Some(Lang::En));
        assert_eq!(Lang::from_code("de_DE"), None);
    }

    /// Every literal passed to `tr(` or `mark(` in the app and the command line tool
    /// has a Portuguese entry.
    #[test]
    fn a_language_file_translates_and_falls_back_to_english() {
        let f = parse(
            "# Spanish\nname = Español\ncode = es\nundo = deshacer\n{0} colors = {0} colores\nredo = \n",
        )
        .unwrap();
        assert_eq!((f.name, f.code), ("Español", "es"));
        assert_eq!(f.table.len(), 2, "an empty translation counts as none");
        set_file(Some(f));
        assert_eq!(tr("undo"), "deshacer");
        assert_eq!(fill(tr("{0} colors"), &[&3]), "3 colores");
        assert_eq!(tr("redo"), "redo", "English where there is none");
        set(Lang::En);
        assert_eq!(tr("undo"), "undo");
        assert!(file().is_none());
        assert!(
            parse("name = X\nundo deshacer")
                .unwrap_err()
                .contains("line 2")
        );
        assert!(parse("undo = deshacer").is_err(), "no name");
    }

    /// Every string the app and the command line tool pass to `tr` or `mark`, sorted,
    /// read from their sources.
    fn used_keys() -> Vec<String> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut keys = Vec::new();
        let mut files = Vec::new();
        let mut dirs: Vec<_> = ["xd-art-gui/src", "xd-art-ui/src", "xd-art-cli/src"]
            .iter()
            .map(|d| root.join(d))
            .collect();
        while let Some(dir) = dirs.pop() {
            for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                if e.path().is_dir() {
                    dirs.push(e.path());
                } else {
                    files.push(e.path());
                }
            }
        }
        for path in files {
            let text = std::fs::read_to_string(path).unwrap_or_default();
            for call in ["tr(\"", "mark(\""] {
                let mut rest = text.as_str();
                while let Some(i) = rest.find(call) {
                    // Skip names that only end the same way, like `attr(` or `.mark(`.
                    let before = rest[..i].chars().last();
                    rest = &rest[i + call.len()..];
                    if before.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.') {
                        continue;
                    }
                    let Some(end) = rest.find('"') else { break };
                    keys.push(rest[..end].to_string());
                    rest = &rest[end..];
                }
            }
        }
        keys.sort();
        keys.dedup();
        keys
    }

    #[test]
    fn every_used_string_is_translated() {
        let missing: Vec<String> = used_keys()
            .into_iter()
            .filter(|k| pt::TABLE.binary_search_by(|(e, _)| (*e).cmp(k)).is_err())
            .collect();
        assert!(missing.is_empty(), "no Portuguese for: {missing:#?}");
    }

    /// The language files shipped in `assets/languages`: each reads, translates only
    /// strings the program uses (so a typo in the English cannot hide), and keeps every
    /// placeholder of its English text.
    #[test]
    fn shipped_language_files_match_the_program() {
        let keys = used_keys();
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/languages");
        let mut seen = 0;
        for e in std::fs::read_dir(&dir).unwrap().flatten() {
            let text = std::fs::read_to_string(e.path()).unwrap();
            let f = parse(&text).unwrap();
            for (k, v) in f.table {
                assert!(
                    keys.binary_search(&(*k).to_string()).is_ok(),
                    "{}: {k} is not used",
                    f.code
                );
                for i in 0..4 {
                    let p = format!("{{{i}}}");
                    assert_eq!(k.contains(&p), v.contains(&p), "{}: {k}", f.code);
                }
            }
            seen += 1;
        }
        assert!(seen >= 1);
    }

    /// The report of `scripts/missing-translations.sh`: for Portuguese and for each
    /// language file named in `XD_ART_LANG_FILES` (separated by `;`), how many of the
    /// strings in use it translates and which it does not. With `XD_ART_LANG_TEMPLATE`
    /// set to a path, it also writes there a language file with every string and no
    /// translations, to start a new language from.
    #[test]
    #[ignore = "a report, not a check"]
    fn missing_translations_report() {
        let keys = used_keys();
        let report = |name: &str, has: &dyn Fn(&str) -> bool| {
            let missing: Vec<&String> = keys.iter().filter(|k| !has(k)).collect();
            println!(
                "{name}: {} of {} translated",
                keys.len() - missing.len(),
                keys.len()
            );
            for k in missing {
                println!("  {k}");
            }
        };
        report("pt (built in)", &|k| {
            pt::TABLE.binary_search_by(|(e, _)| (*e).cmp(k)).is_ok()
        });
        for path in std::env::var("XD_ART_LANG_FILES")
            .unwrap_or_default()
            .split(';')
            .filter(|p| !p.is_empty())
        {
            match std::fs::read_to_string(path)
                .map_err(|e| e.to_string())
                .and_then(|t| parse(&t))
            {
                Ok(f) => report(&format!("{} ({path})", f.code), &|k| {
                    f.table.binary_search_by(|(e, _)| (*e).cmp(k)).is_ok()
                }),
                Err(e) => println!("{path}: {e}"),
            }
        }
        if let Ok(path) = std::env::var("XD_ART_LANG_TEMPLATE") {
            let mut out = String::from(
                "# A new language for xd-art. Fill in after each \" = \".\nname = \ncode = \n",
            );
            for k in &keys {
                out.push_str(&k.replace('\n', "\\n"));
                out.push_str(" = \n");
            }
            std::fs::write(&path, out).unwrap();
            println!("wrote {path}");
        }
    }
}
