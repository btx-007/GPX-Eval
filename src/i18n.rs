//! Translations. The English text itself is the key, so a missing entry
//! falls back to English. `ui/lang/*.json` serves this module and the page.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    #[default]
    En,
    /// Español
    Es,
    /// Deutsch
    De,
    /// Français
    Fr,
    /// Polski
    Pl,
    /// Norsk bokmål
    #[value(alias = "no")]
    Nb,
}

type Table = HashMap<String, String>;

impl Lang {
    /// The raw table as JSON, for the page.
    pub fn json(self) -> &'static str {
        match self {
            Lang::En => "{}",
            Lang::Es => include_str!("../ui/lang/es.json"),
            Lang::De => include_str!("../ui/lang/de.json"),
            Lang::Fr => include_str!("../ui/lang/fr.json"),
            Lang::Pl => include_str!("../ui/lang/pl.json"),
            Lang::Nb => include_str!("../ui/lang/nb.json"),
        }
    }

    fn table(self) -> &'static Table {
        static TABLES: [OnceLock<Table>; 6] = [const { OnceLock::new() }; 6];
        TABLES[self as usize].get_or_init(|| serde_json::from_str(self.json()).unwrap_or_default())
    }

    /// Translates `text` and replaces `{0}`, `{1}` and so on.
    pub fn t(self, text: &str, values: &[&str]) -> String {
        let mut rest = self.table().get(text).map_or(text, String::as_str);
        let mut out = String::with_capacity(rest.len() + 16);
        // One pass from left to right, so that braces inside a value stay.
        while let Some(i) = rest.find('{') {
            out.push_str(&rest[..i]);
            let end = rest[i..].find('}').map_or(rest.len(), |e| i + e + 1);
            let slot = rest[i..end].trim_matches(['{', '}']).parse::<usize>().ok().and_then(|k| values.get(k));
            out.push_str(slot.copied().unwrap_or(&rest[i..end]));
            rest = &rest[end..];
        }
        out + rest
    }

    /// A number with the decimal sign of the language.
    pub fn num(self, v: f64, digits: usize) -> String {
        let s = format!("{v:.digits$}");
        if self == Lang::En { s } else { s.replace('.', ",") }
    }

    fn from_code(code: &str) -> Option<Lang> {
        Some(match code.get(..2)?.to_ascii_lowercase().as_str() {
            "en" => Lang::En,
            "es" => Lang::Es,
            "de" => Lang::De,
            "fr" => Lang::Fr,
            "pl" => Lang::Pl,
            "nb" | "nn" | "no" => Lang::Nb,
            _ => return None,
        })
    }

    /// The language the operating system uses, or English.
    pub fn system() -> Lang {
        crate::desktop::language().and_then(|c| Lang::from_code(&c)).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn slots(s: &str) -> BTreeSet<&str> {
        s.split('{').skip(1).filter_map(|p| p.split('}').next()).collect()
    }

    #[test]
    fn languages_are_complete() {
        let langs = [Lang::Es, Lang::De, Lang::Fr, Lang::Pl, Lang::Nb];
        let all: BTreeSet<&String> = langs.iter().flat_map(|l| l.table().keys()).collect();
        assert!(all.len() > 100);
        for l in langs {
            for k in &all {
                let v = l.table().get(*k).unwrap_or_else(|| panic!("{l:?} lacks “{k}”"));
                assert!(!v.trim().is_empty(), "{l:?}: “{k}” is empty");
                assert_eq!(slots(k), slots(v), "{l:?}: “{k}”");
            }
        }
    }

    #[test]
    fn fills_slots() {
        assert_eq!(Lang::En.t("{1} of {0}, {2}", &["a", "{0}"]), "{0} of a, {2}");
        assert_eq!(Lang::De.num(1.25, 1), "1,2");
        assert_eq!(Lang::from_code("nb_NO.UTF-8"), Some(Lang::Nb));
    }
}
