//! Matches the track to OpenStreetMap ways to find out what it ran on.
//! The input is the JSON answer of an Overpass API query (`out tags geom`).

use crate::geo::{angle_diff, Plane};
use crate::i18n::Lang;
use crate::track::Grid;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const PAVED: u8 = 0;
pub const GRAVEL: u8 = 1;
pub const NATURAL: u8 = 2;
pub const UNKNOWN: u8 = 3;
const SURFACE_NAMES: [&str; 4] = ["Paved", "Gravel", "Natural ground", "Not mapped"];

#[derive(Clone, Debug, Serialize)]
pub struct Share {
    pub label: String,
    pub distance: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Surface {
    /// Metres per surface class, in the order paved, gravel, natural, unknown.
    pub surfaces: Vec<Share>,
    pub ways: Vec<Share>,
    /// Hiking difficulty (T1 to T6) where mapped.
    pub sac: Vec<Share>,
    /// Singletrack difficulty (S0 to S6) where mapped.
    pub mtb: Vec<Share>,
    /// Surface class of each node of the distance grid.
    #[serde(skip)]
    pub classes: Vec<u8>,
}

impl Surface {
    fn total(&self) -> f64 {
        self.surfaces.iter().map(|s| s.distance).sum::<f64>().max(1.0)
    }
    pub fn known_pct(&self) -> f64 {
        100.0 * (1.0 - self.surfaces[UNKNOWN as usize].distance / self.total())
    }
    /// Unpaved share of the mapped part.
    pub fn unpaved_pct(&self) -> f64 {
        let d = |c: u8| self.surfaces[c as usize].distance;
        let known = d(PAVED) + d(GRAVEL) + d(NATURAL);
        if known < 1.0 { 0.0 } else { 100.0 * (d(GRAVEL) + d(NATURAL)) / known }
    }
}

#[derive(Deserialize)]
struct Answer {
    elements: Vec<Element>,
}
#[derive(Deserialize)]
struct Element {
    id: u64,
    #[serde(default)]
    tags: HashMap<String, String>,
    #[serde(default)]
    geometry: Vec<Option<Node>>,
}
#[derive(Deserialize)]
struct Node {
    lat: f64,
    lon: f64,
}

struct Way {
    id: u64,
    surface: u8,
    kind: &'static str,
    sac: Option<&'static str>,
    mtb: Option<String>,
}

fn classify(tags: &HashMap<String, String>) -> (u8, &'static str) {
    let get = |k: &str| tags.get(k).map(String::as_str).unwrap_or("");
    let hw = get("highway");
    let kind = match hw {
        "track" => "Farm and forest track",
        "path" | "bridleway" => "Path",
        "footway" | "pedestrian" | "steps" | "corridor" => "Footway",
        "cycleway" => "Cycleway",
        "residential" | "living_street" | "service" | "unclassified" => "Street or minor road",
        _ => "Main road",
    };
    let s = get("surface").split([':', ';']).next().unwrap_or("").trim();
    let class = match s {
        "asphalt" | "paved" | "concrete" | "paving_stones" | "sett" | "cobblestone" | "unhewn_cobblestone" | "metal"
        | "wood" | "chipseal" | "bricks" | "brick" | "tartan" | "rubber" => PAVED,
        "gravel" | "fine_gravel" | "compacted" | "pebblestone" | "unpaved" | "shells" => GRAVEL,
        "ground" | "dirt" | "earth" | "grass" | "mud" | "sand" | "rock" | "stone" | "clay" | "woodchips" | "snow"
        | "ice" | "scree" | "stones" | "grass_paver" => NATURAL,
        _ => match (hw, get("tracktype")) {
            ("track", "grade1") => PAVED,
            ("track", "grade2") => GRAVEL,
            ("track", "") => GRAVEL,
            ("track", _) | ("path", _) | ("bridleway", _) => NATURAL,
            _ => PAVED,
        },
    };
    (class, kind)
}

fn sac(v: &str) -> Option<&'static str> {
    Some(match v {
        "strolling" => "T0 Strolling",
        "hiking" => "T1 Hiking",
        "mountain_hiking" => "T2 Mountain hiking",
        "demanding_mountain_hiking" => "T3 Demanding mountain hiking",
        "alpine_hiking" => "T4 Alpine hiking",
        "demanding_alpine_hiking" => "T5 Demanding alpine hiking",
        "difficult_alpine_hiking" => "T6 Difficult alpine hiking",
        _ => return None,
    })
}

struct Seg {
    way: usize,
    a: (f64, f64),
    b: (f64, f64),
}

const CELL: f64 = 60.0;
const MAX_OFF: f64 = 25.0;

pub fn analyse(g: &Grid, json: &str, lang: Lang) -> Result<Surface, String> {
    let ans: Answer = serde_json::from_str(json).map_err(|e| format!("unexpected answer from OpenStreetMap: {e}"))?;
    let plane = Plane::new(g.lat[0], g.lon[0]);
    let mut ways = Vec::new();
    let mut segs: Vec<Seg> = Vec::new();
    let mut cells: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
    let cell = |v: f64| (v / CELL).floor() as i32;
    for e in ans.elements {
        if !e.tags.contains_key("highway") {
            continue;
        }
        let (surface, kind) = classify(&e.tags);
        let mtb = e.tags.get("mtb:scale").and_then(|v| v.chars().next()).filter(char::is_ascii_digit);
        let way = ways.len();
        ways.push(Way {
            id: e.id,
            surface,
            kind,
            sac: e.tags.get("sac_scale").and_then(|v| sac(v)),
            mtb: mtb.map(|c| format!("S{c}")),
        });
        for w in e.geometry.windows(2) {
            let (Some(a), Some(b)) = (&w[0], &w[1]) else { continue };
            let (a, b) = (plane.xy(a.lat, a.lon), plane.xy(b.lat, b.lon));
            if a.0.hypot(a.1).max(b.0.hypot(b.1)) > 2_000_000.0 || (a.0 - b.0).hypot(a.1 - b.1) > 20_000.0 {
                continue;
            }
            let i = segs.len();
            segs.push(Seg { way, a, b });
            for cx in cell(a.0.min(b.0) - MAX_OFF)..=cell(a.0.max(b.0) + MAX_OFF) {
                for cy in cell(a.1.min(b.1) - MAX_OFF)..=cell(a.1.max(b.1) + MAX_OFF) {
                    cells.entry((cx, cy)).or_default().push(i);
                }
            }
        }
    }
    if segs.is_empty() {
        return Err("OpenStreetMap has no roads or paths near this track".into());
    }

    let n = g.x.len();
    let pos: Vec<(f64, f64)> = (0..n).map(|i| plane.xy(g.lat[i], g.lon[i])).collect();
    let mut found: Vec<Option<usize>> = Vec::with_capacity(n);
    let mut prev: Option<u64> = None;
    for i in 0..n {
        let p = pos[i];
        let (a, b) = (pos[i.saturating_sub(1)], pos[(i + 1).min(n - 1)]);
        let heading = (b.0 - a.0).atan2(b.1 - a.1).to_degrees();
        let mut best: Option<(f64, usize)> = None;
        for &si in cells.get(&(cell(p.0), cell(p.1))).map(Vec::as_slice).unwrap_or(&[]) {
            let s = &segs[si];
            let (dx, dy) = (s.b.0 - s.a.0, s.b.1 - s.a.1);
            let len2 = dx * dx + dy * dy;
            let t = if len2 > 0.0 { (((p.0 - s.a.0) * dx + (p.1 - s.a.1) * dy) / len2).clamp(0.0, 1.0) } else { 0.0 };
            let d = (p.0 - s.a.0 - t * dx).hypot(p.1 - s.a.1 - t * dy);
            if d > MAX_OFF {
                continue;
            }
            // Ways have no direction here, so fold the angle to 0..90.
            let ang = angle_diff(heading, dx.atan2(dy).to_degrees());
            let ang = ang.min(180.0 - ang);
            // Prefer near and parallel, and stay on a way unless another
            // one is clearly better.
            let cost = d + 0.25 * ang + if prev == Some(ways[s.way].id) { 0.0 } else { 5.0 };
            if best.is_none_or(|(c, _)| cost < c) {
                best = Some((cost, s.way));
            }
        }
        prev = best.map(|(_, w)| ways[w].id);
        found.push(best.map(|(_, w)| w));
    }

    let mut surfaces = [0.0; 4];
    let (mut kinds, mut sacs, mut mtbs) = (HashMap::new(), HashMap::new(), HashMap::new());
    let mut classes = Vec::with_capacity(n);
    for f in &found {
        let w = f.map(|w| &ways[w]);
        let c = w.map_or(UNKNOWN, |w| w.surface);
        classes.push(c);
        surfaces[c as usize] += g.step;
        *kinds.entry(w.map_or("Not mapped", |w| w.kind).to_string()).or_insert(0.0) += g.step;
        if let Some(w) = w {
            if let Some(s) = w.sac {
                *sacs.entry(s.to_string()).or_insert(0.0) += g.step;
            }
            if let Some(s) = &w.mtb {
                *mtbs.entry(s.clone()).or_insert(0.0) += g.step;
            }
        }
    }
    let list = |m: HashMap<String, f64>, by_size: bool| {
        let mut v: Vec<Share> = m.into_iter().map(|(label, distance)| Share { label: lang.t(&label, &[]), distance }).collect();
        if by_size {
            v.sort_by(|a, b| b.distance.total_cmp(&a.distance));
        } else {
            v.sort_by(|a, b| a.label.cmp(&b.label));
        }
        v
    };
    Ok(Surface {
        surfaces: SURFACE_NAMES.iter().zip(surfaces).map(|(l, distance)| Share { label: lang.t(l, &[]), distance }).collect(),
        ways: list(kinds, true),
        sac: list(sacs, false),
        mtb: list(mtbs, false),
        classes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_the_parallel_way() {
        // 1 km due north on a path, crossed by a road halfway.
        let g = Grid {
            step: 10.0,
            x: (0..=100).map(|i| i as f64 * 10.0).collect(),
            lat: (0..=100).map(|i| 47.0 + i as f64 * 10.0 / 111_195.0).collect(),
            lon: vec![11.0; 101],
            ..Default::default()
        };
        let osm = r#"{"elements":[
            {"type":"way","id":1,"tags":{"highway":"path","sac_scale":"mountain_hiking"},"geometry":[{"lat":46.999,"lon":11.00003},{"lat":47.01,"lon":11.00003}]},
            {"type":"way","id":2,"tags":{"highway":"secondary"},"geometry":[{"lat":47.0045,"lon":10.99},{"lat":47.0045,"lon":11.01}]}]}"#;
        let s = analyse(&g, osm, Lang::En).unwrap();
        assert_eq!(s.unpaved_pct(), 100.0);
        assert_eq!(s.sac[0].label, "T2 Mountain hiking");
        assert!(analyse(&g, "<html>busy</html>", Lang::En).is_err());
    }
}
