//! UI translations. English strings are the keys; `tr` returns the Turkish text
//! when Turkish is active. The wording follows the Mac app's Localizable.xcstrings.
//!
//! Add a string: wrap it in `tr("…")` (or `trf("… {} …", &[..])` for values) and
//! add a line to `TURKISH` in `i18n_tr.rs`. A missing entry falls back to English.

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::OnceLock;

thread_local! {
    static TURKISH: Cell<bool> = const { Cell::new(false) };
}

/// Language setting values.
pub const SYSTEM: &str = "";
pub const ENGLISH: &str = "en";
pub const TURKISH_CODE: &str = "tr";

/// Applies the language setting ("" follows the system).
pub fn set_language(setting: &str) {
    let turkish = match setting {
        ENGLISH => false,
        TURKISH_CODE => true,
        _ => system_is_turkish(),
    };
    TURKISH.with(|t| t.set(turkish));
}

pub fn is_turkish() -> bool {
    TURKISH.with(Cell::get)
}

fn system_is_turkish() -> bool {
    for name in glib::language_names() {
        let name = name.as_str();
        if name.starts_with("tr") {
            return true;
        }
        if name.starts_with("en") || name == "C" {
            return false;
        }
    }
    false
}

fn table() -> &'static HashMap<&'static str, &'static str> {
    static TABLE: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    TABLE.get_or_init(|| crate::i18n_tr::TURKISH.iter().copied().collect())
}

/// The active language's text for an English string.
pub fn tr(s: &'static str) -> &'static str {
    if is_turkish() {
        table().get(s).copied().unwrap_or(s)
    } else {
        s
    }
}

/// `tr` with `{}` placeholders filled in order.
pub fn trf(s: &'static str, args: &[&str]) -> String {
    let mut out = String::new();
    let mut rest = tr(s);
    for a in args {
        match rest.split_once("{}") {
            Some((before, after)) => {
                out.push_str(before);
                out.push_str(a);
                rest = after;
            }
            None => break,
        }
    }
    out.push_str(rest);
    out
}

/// "1 topic" / "3 topics" style counts.
pub fn count(n: usize, one: &'static str, many: &'static str) -> String {
    if n == 1 {
        trf(one, &[&n.to_string()])
    } else {
        trf(many, &[&n.to_string()])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders_and_fallback() {
        set_language(ENGLISH);
        assert_eq!(trf("Published to {}", &["alerts"]), "Published to alerts");
        set_language(TURKISH_CODE);
        assert_eq!(tr("Cancel"), "Vazgeç");
        assert_eq!(tr("no such string"), "no such string");
        set_language(ENGLISH);
    }

    /// Every `tr("…")`, `trf("…")` and `count(n, "…", "…")` string in the source
    /// has a Turkish entry.
    #[test]
    fn every_string_is_translated() {
        let table = table();
        let mut missing = Vec::new();
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
        let mut files = vec![std::path::PathBuf::from(dir)];
        while let Some(path) = files.pop() {
            if path.is_dir() {
                files.extend(std::fs::read_dir(&path).unwrap().map(|e| e.unwrap().path()));
                continue;
            }
            if path.extension().is_none_or(|e| e != "rs") || path.ends_with("i18n.rs") {
                continue;
            }
            let src = std::fs::read_to_string(&path).unwrap();
            for key in string_args(&src) {
                if !table.contains_key(key.as_str()) {
                    missing.push(format!("{}: {key}", path.display()));
                }
            }
        }
        assert!(missing.is_empty(), "untranslated:\n{}", missing.join("\n"));
    }

    /// String literals passed to tr / trf / count, unescaped.
    fn string_args(src: &str) -> Vec<String> {
        let mut out = Vec::new();
        for marker in ["tr(", "trf(", "count("] {
            let mut rest = src;
            while let Some(i) = rest.find(marker) {
                let before = rest[..i].chars().last();
                rest = &rest[i + marker.len()..];
                if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                    continue;
                }
                let limit = if marker == "count(" { 2 } else { 1 };
                let mut scan = rest;
                for _ in 0..limit {
                    let Some(q) = scan.find('"') else { break };
                    // Only literals directly in the call (allow `n, ` before count's strings).
                    if scan[..q].contains(['(', ')', ';', '{']) {
                        break;
                    }
                    let mut lit = String::new();
                    let mut chars = scan[q + 1..].char_indices();
                    let mut end = 0;
                    while let Some((j, c)) = chars.next() {
                        match c {
                            '\\' => {
                                if let Some((_, n)) = chars.next() {
                                    lit.push(match n {
                                        'n' => '\n',
                                        other => other,
                                    });
                                }
                            }
                            '"' => {
                                end = j;
                                break;
                            }
                            _ => lit.push(c),
                        }
                    }
                    out.push(lit);
                    scan = &scan[q + 1 + end + 1..];
                }
            }
        }
        out
    }

    #[test]
    fn placeholders_match() {
        for (en, tr) in crate::i18n_tr::TURKISH {
            assert_eq!(en.matches("{}").count(), tr.matches("{}").count(), "{en}");
        }
    }
}
