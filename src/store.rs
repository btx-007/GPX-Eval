//! Settings and downloaded map data that survive between runs.

use crate::analysis::Options;
use crate::classify::Activity;
use crate::i18n::Lang;
use crate::output::Units;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub units: Units,
    /// `None` follows the system.
    pub lang: Option<Lang>,
    pub options: Options,
    /// Activities set by hand, by content hash of the file.
    pub overrides: BTreeMap<String, Activity>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { units: Units::Metric, lang: None, options: Options::default(), overrides: BTreeMap::new() }
    }
}

impl Settings {
    /// The language to use now.
    pub fn lang(&self) -> Lang {
        self.lang.unwrap_or_else(Lang::system)
    }
}

fn dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("GPX_EVAL_DATA") {
        return Some(d.into());
    }
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
    };
    base.map(|b| b.join("gpx-eval"))
}

/// Writes to a temporary name first so that a crash cannot leave half a file.
fn write(name: &str, text: &str) -> std::io::Result<()> {
    let Some(d) = dir() else { return Ok(()) };
    std::fs::create_dir_all(&d)?;
    let tmp = d.join(format!("{name}.tmp"));
    std::fs::write(&tmp, text)?;
    std::fs::rename(tmp, d.join(name))
}

pub fn load() -> Settings {
    dir()
        .and_then(|d| std::fs::read_to_string(d.join("settings.json")).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn save(s: &Settings) {
    let text = serde_json::to_string_pretty(s).unwrap_or_default();
    if let Err(e) = write("settings.json", &text) {
        eprintln!("Could not save the settings: {e}");
    }
}

/// Name of the stored OpenStreetMap answer for a track. `hash` is always
/// hexadecimal, so it is safe as a file name.
pub fn load_osm(hash: &str) -> Option<String> {
    dir().and_then(|d| std::fs::read_to_string(d.join(format!("osm-{hash}.json"))).ok())
}

pub fn save_osm(hash: &str, json: &str) {
    if let Err(e) = write(&format!("osm-{hash}.json"), json) {
        eprintln!("Could not store the map data: {e}");
    }
}

/// FNV-1a, enough to recognise a file again.
pub fn hash(data: &[u8]) -> String {
    let h = data.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x0100_0000_01b3));
    format!("{h:016x}")
}
