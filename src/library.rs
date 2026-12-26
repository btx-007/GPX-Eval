//! The set of loaded tracks with their analyses.

use crate::analysis::{analyse, Analysis, Options};
use crate::gpx::{self, Track};
use crate::store::{self, Settings};
use std::path::{Path, PathBuf};

pub struct Entry {
    pub id: usize,
    pub hash: String,
    pub file: String,
    pub track: Track,
    pub osm: Option<String>,
    pub analysis: Analysis,
}

#[derive(Default)]
pub struct Library {
    pub entries: Vec<Entry>,
    next: usize,
}

fn options(s: &Settings, hash: &str) -> Options {
    let mut o = s.options.clone().sane();
    o.activity = s.options.activity.or(s.overrides.get(hash).copied());
    o.split = s.units.split_len();
    o.imperial = s.units == crate::output::Units::Imperial;
    o.lang = s.lang();
    o
}

impl Library {
    /// Adds a file; returns its id, also when it was already there.
    pub fn add(&mut self, file: &str, data: &[u8], s: &Settings) -> Result<usize, String> {
        let hash = store::hash(data);
        if let Some(e) = self.entries.iter().find(|e| e.hash == hash) {
            return Ok(e.id);
        }
        let text = String::from_utf8_lossy(data);
        let stem = Path::new(file).file_stem().map_or(file.into(), |s| s.to_string_lossy().to_string());
        let track = gpx::parse(&text, &stem)?;
        let osm = store::load_osm(&hash);
        let analysis = analyse(&track, file, &options(s, &hash), osm.as_deref())?;
        self.next += 1;
        self.entries.push(Entry { id: self.next, hash, file: file.into(), track, osm, analysis });
        self.sort();
        Ok(self.next)
    }

    /// Newest first; tracks without a date at the end.
    fn sort(&mut self) {
        self.entries.sort_by(|a, b| {
            b.analysis.start.unwrap_or(f64::MIN).total_cmp(&a.analysis.start.unwrap_or(f64::MIN)).then(a.file.cmp(&b.file))
        });
    }

    pub fn get(&mut self, id: usize) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|e| e.id == id)
    }

    /// Computes everything again after the settings changed.
    pub fn refresh(&mut self, s: &Settings) {
        let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
        let size = self.entries.len().div_ceil(cores).max(1);
        std::thread::scope(|t| {
            for part in self.entries.chunks_mut(size) {
                t.spawn(move || part.iter_mut().for_each(|e| e.refresh(s)));
            }
        });
    }
}

impl Entry {
    pub fn refresh(&mut self, s: &Settings) {
        if let Ok(a) = analyse(&self.track, &self.file, &options(s, &self.hash), self.osm.as_deref()) {
            self.analysis = a;
        }
    }
}

/// Collects GPX files from files and folders, without following the tree
/// deeper than `depth` levels.
pub fn collect(paths: &[PathBuf], depth: usize) -> Vec<PathBuf> {
    fn is_gpx(p: &Path) -> bool {
        p.extension().is_some_and(|e| e.eq_ignore_ascii_case("gpx"))
    }
    fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        let mut items: Vec<_> = rd.flatten().collect();
        items.sort_by_key(|e| e.file_name());
        for e in items {
            let hidden = e.file_name().to_string_lossy().starts_with('.');
            let Ok(kind) = e.file_type() else { continue };
            if kind.is_dir() && depth > 0 && !hidden && e.file_name() != "target" {
                walk(&e.path(), depth - 1, out);
            } else if !kind.is_dir() && is_gpx(&e.path()) {
                out.push(e.path());
            }
        }
    }
    let mut out = Vec::new();
    for p in paths {
        if p.is_dir() {
            walk(p, depth, &mut out);
        } else {
            out.push(p.clone());
        }
    }
    out
}
