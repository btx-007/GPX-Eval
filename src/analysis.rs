//! All statistics, computed from the prepared distance grid.

use crate::classify::{detect, features, Activity, Detection, Features};
use crate::geo::{haversine, interp};
use crate::gpx::{Track, Waypoint};
use crate::i18n::Lang;
use crate::surface::{self, Surface};
use crate::track::{prepare, Grid, Prepared, Quality, Smoothing, Stop};
use chrono::{Datelike, Local, Offset, TimeZone, Utc};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    /// `None` means detect automatically.
    pub activity: Option<Activity>,
    /// Body weight in kg.
    pub weight: f64,
    /// Bike weight in kg.
    pub bike_weight: f64,
    /// Backpack weight in kg.
    pub pack_weight: f64,
    pub max_hr: Option<f64>,
    pub smoothing: Smoothing,
    /// Overrides the climb threshold that belongs to `smoothing`.
    pub ele_threshold: Option<f64>,
    /// Split length in metres.
    pub split: f64,
    /// Write notes in miles and feet. Values are always metric.
    #[serde(skip)]
    pub imperial: bool,
    #[serde(skip)]
    pub lang: Lang,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            activity: None,
            weight: 75.0,
            bike_weight: 13.0,
            pack_weight: 5.0,
            max_hr: None,
            smoothing: Smoothing::Normal,
            ele_threshold: None,
            split: 1000.0,
            imperial: false,
            lang: Lang::En,
        }
    }
}

impl Options {
    /// Keeps nonsense from the outside from producing nonsense inside.
    pub fn sane(mut self) -> Self {
        let fix = |v: f64, lo: f64, hi: f64, d: f64| if v.is_finite() { v.clamp(lo, hi) } else { d };
        self.weight = fix(self.weight, 20.0, 300.0, 75.0);
        self.bike_weight = fix(self.bike_weight, 0.0, 60.0, 13.0);
        self.pack_weight = fix(self.pack_weight, 0.0, 60.0, 5.0);
        self.split = fix(self.split, 100.0, 100_000.0, 1000.0);
        self.max_hr = self.max_hr.filter(|h| (90.0..=250.0).contains(h));
        self.ele_threshold = self.ele_threshold.filter(|h| (0.0..=50.0).contains(h));
        self
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Summary {
    pub distance: f64,
    pub elapsed: Option<f64>,
    pub moving: Option<f64>,
    pub avg_speed: Option<f64>,
    pub avg_speed_elapsed: Option<f64>,
    pub max_speed: Option<f64>,
    pub ascent: Option<f64>,
    pub descent: Option<f64>,
    pub min_ele: Option<f64>,
    pub max_ele: Option<f64>,
    pub start_ele: Option<f64>,
    pub end_ele: Option<f64>,
    /// Steepest 100 m up and down, as fractions.
    pub max_grade: Option<f64>,
    pub min_grade: Option<f64>,
    /// Straight line from start to finish.
    pub start_end: f64,
    pub is_loop: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Split {
    pub from: f64,
    pub to: f64,
    pub elapsed: Option<f64>,
    pub moving: Option<f64>,
    pub ascent: Option<f64>,
    pub descent: Option<f64>,
    pub hr: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Climb {
    pub from: f64,
    pub to: f64,
    /// Elevation difference, positive for descents too.
    pub height: f64,
    /// Average gradient, always positive.
    pub grade: f64,
    /// Steepest 100 m.
    pub max_grade: f64,
    pub moving: Option<f64>,
    /// Vertical metres per hour of moving time.
    pub vam: Option<f64>,
    pub category: Option<&'static str>,
    pub hr: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct GradeBin {
    pub label: String,
    /// A gradient inside the bin, for its colour.
    pub grade: f64,
    pub distance: f64,
    pub moving: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Effort {
    pub distance: f64,
    pub time: f64,
    pub from: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Zone {
    pub label: String,
    pub seconds: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Sensor {
    pub avg: f64,
    pub min: f64,
    pub max: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Heart {
    pub stats: Sensor,
    pub max_hr: f64,
    /// True if `max_hr` is just the highest value in this file.
    pub max_guessed: bool,
    pub zones: Vec<Zone>,
}

/// A sport-specific number. `unit` tells the front ends how to print it.
#[derive(Clone, Debug, Serialize)]
pub struct Fact {
    pub label: String,
    pub value: f64,
    pub unit: &'static str,
    pub note: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Difficulty {
    /// 1 (easy) to 5 (very hard).
    pub level: u8,
    pub label: String,
    pub score: f64,
    pub method: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Sun {
    pub sunrise: f64,
    pub sunset: f64,
    /// Share of the elapsed time between sunrise and sunset.
    pub daylight_pct: f64,
    /// Seconds from the finish until sunset, negative after dark.
    pub margin: f64,
}

/// Thinned-out series for charts and the map.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Series {
    pub x: Vec<f64>,
    pub lat: Vec<f64>,
    pub lon: Vec<f64>,
    pub ele: Vec<f64>,
    pub grade: Vec<f64>,
    pub t: Vec<f64>,
    pub mt: Vec<f64>,
    pub speed: Vec<f64>,
    pub hr: Vec<f64>,
    pub cad: Vec<f64>,
    pub power: Vec<f64>,
    pub temp: Vec<f64>,
    pub surface: Vec<u8>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Analysis {
    pub file: String,
    pub name: String,
    pub creator: Option<String>,
    pub activity: Activity,
    pub activity_label: String,
    pub detection: Detection,
    pub start: Option<f64>,
    pub end: Option<f64>,
    /// Offset of this computer's time zone at the start of the track.
    pub utc_offset: i32,
    pub summary: Summary,
    pub facts: Vec<Fact>,
    pub difficulty: Option<Difficulty>,
    pub kcal: Option<f64>,
    pub avg_power: Option<f64>,
    pub power_measured: bool,
    pub splits: Vec<Split>,
    pub climbs: Vec<Climb>,
    pub descents: Vec<Climb>,
    pub grades: Vec<GradeBin>,
    pub efforts: Vec<Effort>,
    pub stops: Vec<Stop>,
    pub heart: Option<Heart>,
    pub cadence: Option<Sensor>,
    pub temperature: Option<Sensor>,
    pub sun: Option<Sun>,
    pub surface: Option<Surface>,
    pub quality: Quality,
    pub waypoints: Vec<Waypoint>,
    pub series: Series,
}

/// Elevation gain and loss with a dead band: a change counts only after it
/// exceeds `thr`, which keeps measurement noise from adding up.
fn gain_loss(ele: &[f64], thr: f64) -> (f64, f64) {
    let v = steps(ele, thr);
    (v.iter().map(|d| d.max(0.0)).sum(), v.iter().map(|d| (-d).max(0.0)).sum())
}

/// The same dead band, but with the counted change at every node, so that
/// splits add up to the total.
fn steps(ele: &[f64], thr: f64) -> Vec<f64> {
    let n = ele.len();
    let mut out = vec![0.0; n];
    if n < 2 {
        return out;
    }
    // Turning points of all swings larger than `thr`.
    let mut turn = vec![0usize];
    let (mut lo, mut hi, mut dir) = (0usize, 0usize, 0i8);
    for i in 1..n {
        if ele[i] > ele[hi] {
            hi = i;
        }
        if ele[i] < ele[lo] {
            lo = i;
        }
        if dir >= 0 && ele[hi] - ele[i] > thr {
            turn.push(hi);
            dir = -1;
            lo = i;
            hi = i;
        } else if dir <= 0 && ele[i] - ele[lo] > thr {
            turn.push(lo);
            dir = 1;
            lo = i;
            hi = i;
        }
    }
    match dir {
        1 => turn.push(hi),
        -1 => turn.push(lo),
        _ => {} // never left the dead band
    }
    for w in turn.windows(2) {
        let (a, b) = (w[0], w[1]);
        if b <= a {
            continue;
        }
        let total = ele[b] - ele[a];
        // Spread monotonically over the leg.
        let mut top = ele[a];
        let mut acc = 0.0;
        for i in a + 1..=b {
            let next = if total > 0.0 { top.max(ele[i]) } else { top.min(ele[i]) };
            out[i] = next - top;
            acc += out[i];
            top = next;
        }
        debug_assert!((acc - total).abs() < 1e-6);
    }
    out
}

fn steepest(g: &Grid, a: usize, b: usize, sign: f64) -> f64 {
    let w = ((100.0 / g.step).round() as usize).max(1).min(b - a);
    (a..=b - w).map(|i| sign * (g.ele[i + w] - g.ele[i]) / (g.x[i + w] - g.x[i])).fold(f64::MIN, f64::max)
}

fn mean(v: &[f64]) -> Option<f64> {
    (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
}

/// Finds sustained climbs; pass `sign = -1` for descents.
fn climbs(g: &Grid, sign: f64, act: Activity) -> Vec<Climb> {
    let n = g.ele.len();
    if n < 3 {
        return Vec::new();
    }
    let e: Vec<f64> = g.ele.iter().map(|v| sign * v).collect();
    let (min_height, min_grade) = if act.wheels() { (25.0, 0.025) } else { (30.0, 0.04) };

    // Legs between turning points of at least 15 m.
    let mut legs: Vec<(usize, usize)> = Vec::new();
    let (mut lo, mut hi) = (0usize, 0usize);
    for i in 1..n {
        if e[i] > e[hi] {
            hi = i;
        }
        if e[hi] - e[i] > 15.0 {
            if hi > lo {
                legs.push((lo, hi));
            }
            lo = i;
            hi = i;
        } else if e[i] < e[lo] {
            // New low point: a leg that rose at all so far was too small.
            if e[hi] - e[lo] > 15.0 && hi > lo {
                legs.push((lo, hi));
            }
            lo = i;
            hi = i;
        }
    }
    if hi > lo {
        legs.push((lo, hi));
    }
    // Trim flat run-ins and run-outs: keep the stretch that rises most above
    // the minimum gradient.
    let mut found: Vec<(usize, usize)> = Vec::new();
    for (a, b) in legs {
        let (mut best, mut cur, mut s) = ((0.0, a, a), 0.0, a);
        for i in a + 1..=b {
            cur += e[i] - e[i - 1] - 0.5 * min_grade * g.step;
            if cur < 0.0 {
                cur = 0.0;
                s = i;
            } else if cur > best.0 {
                best = (cur, s, i);
            }
        }
        if best.2 > best.1 {
            found.push((best.1, best.2));
        }
    }
    // Join climbs that only a small dip separates.
    let mut joined: Vec<(usize, usize)> = Vec::new();
    for c in found {
        if let Some(l) = joined.last_mut() {
            let (h1, h2, dip) = (e[l.1] - e[l.0], e[c.1] - e[c.0], e[l.1] - e[c.0]);
            let (gap, len) = (c.0 - l.1, c.1 - l.0);
            if h1.min(h2) > 15.0 && dip < 0.12 * (h1 + h2) && e[c.1] > e[l.1] && gap * 6 < len {
                l.1 = c.1;
                continue;
            }
        }
        joined.push(c);
    }
    joined
        .into_iter()
        .filter_map(|(a, b)| {
            let (height, len) = (e[b] - e[a], g.x[b] - g.x[a]);
            let grade = height / len;
            if height < min_height || grade < min_grade {
                return None;
            }
            let moving = (!g.mt.is_empty()).then(|| g.mt[b] - g.mt[a]);
            // The usual length times gradient score.
            let score = len * grade * 100.0;
            let category = (sign > 0.0 && act.wheels()).then_some(match score {
                s if s >= 80_000.0 => "HC",
                s if s >= 64_000.0 => "1",
                s if s >= 32_000.0 => "2",
                s if s >= 16_000.0 => "3",
                s if s >= 8_000.0 => "4",
                _ => "",
            });
            Some(Climb {
                from: g.x[a],
                to: g.x[b],
                height,
                grade,
                max_grade: steepest(g, a, b, sign),
                moving,
                vam: moving.filter(|m| *m > 0.0).map(|m| height / m * 3600.0),
                category: category.filter(|c| !c.is_empty()),
                hr: if g.hr.is_empty() { None } else { mean(&g.hr[a..=b]) },
            })
        })
        .collect()
}

const EDGES: [f64; 10] = [-0.20, -0.15, -0.10, -0.06, -0.03, 0.03, 0.06, 0.10, 0.15, 0.20];

fn grade_bins(g: &Grid, lang: Lang) -> Vec<GradeBin> {
    let timed = !g.mt.is_empty();
    let pct = |e: f64, unit: &str| format!("{:.0}{unit}", e * 100.0).replace('-', "−");
    let mut v: Vec<GradeBin> = (0..=EDGES.len())
        .map(|i| {
            let (label, grade) = match i {
                0 => (lang.t("below {0}", &[&pct(EDGES[0], " %")]), EDGES[0] - 0.05),
                n if n == EDGES.len() => (lang.t("above {0}", &[&pct(EDGES[n - 1], " %")]), EDGES[n - 1] + 0.05),
                _ => (
                    lang.t("{0} to {1}", &[&pct(EDGES[i - 1], ""), &pct(EDGES[i], " %")]),
                    0.5 * (EDGES[i - 1] + EDGES[i]),
                ),
            };
            GradeBin { label, grade, distance: 0.0, moving: timed.then_some(0.0) }
        })
        .collect();
    for i in 0..g.x.len() - 1 {
        let s = (g.ele[i + 1] - g.ele[i]) / g.step;
        // Average with the smoother node gradient to avoid flicker at edges.
        let s = 0.5 * s + 0.25 * (g.grade[i] + g.grade[i + 1]);
        let b = &mut v[EDGES.iter().position(|e| s < *e).unwrap_or(EDGES.len())];
        b.distance += g.step;
        if let Some(m) = &mut b.moving {
            *m += g.mt[i + 1] - g.mt[i];
        }
    }
    v
}

fn splits(g: &Grid, st: &[f64], len: f64) -> Vec<Split> {
    let total = *g.x.last().unwrap();
    let timed = !g.mt.is_empty();
    // Cumulative counted gain and loss, so that cuts between nodes work too.
    let acc = |s: f64| -> Vec<f64> {
        let mut c = 0.0;
        st.iter().map(|d| { c += (s * d).max(0.0); c }).collect()
    };
    let (up, down) = (acc(1.0), acc(-1.0));
    let at = |ys: &[f64], x: f64| interp(&g.x, ys, x, &mut 0);
    let mut out: Vec<Split> = Vec::new();
    let mut from = 0.0;
    while from < total - 1.0 {
        let mut to: f64 = from + len;
        if to > total - 0.02 * len {
            to = total;
        }
        let d = |ys: &[f64]| at(ys, to) - at(ys, from);
        let (i, j) = ((from / g.step) as usize, ((to / g.step) as usize).min(g.x.len() - 1));
        out.push(Split {
            from,
            to,
            elapsed: timed.then(|| d(&g.t)),
            moving: timed.then(|| d(&g.mt)),
            ascent: (!st.is_empty()).then(|| d(&up)),
            descent: (!st.is_empty()).then(|| d(&down)),
            hr: if g.hr.is_empty() { None } else { mean(&g.hr[i..=j]) },
        });
        from = to;
    }
    out
}

/// Fastest stretch for a few common distances, stops included.
fn efforts(g: &Grid, act: Activity) -> Vec<Effort> {
    if g.t.is_empty() {
        return Vec::new();
    }
    let list: &[f64] = match act {
        Activity::Hiking | Activity::Running => &[1000.0, 3000.0, 5000.0, 10_000.0, 21_097.5, 42_195.0],
        _ => &[1000.0, 5000.0, 10_000.0, 20_000.0, 40_000.0, 50_000.0, 100_000.0],
    };
    let total = *g.x.last().unwrap();
    list.iter()
        .filter(|d| **d <= total)
        .filter_map(|&d| {
            let mut h = 0;
            (0..g.x.len())
                .take_while(|i| g.x[*i] + d <= total + 1e-6)
                .map(|i| (interp(&g.x, &g.t, g.x[i] + d, &mut h) - g.t[i], i))
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(time, i)| Effort { distance: d, time, from: g.x[i] })
        })
        .collect()
}

fn sensor(v: &[f64]) -> Option<Sensor> {
    mean(v).map(|avg| Sensor {
        avg,
        min: v.iter().cloned().fold(f64::MAX, f64::min),
        max: v.iter().cloned().fold(f64::MIN, f64::max),
    })
}

fn weighted_mean(v: &[f64], mt: &[f64]) -> Option<f64> {
    if v.is_empty() || mt.is_empty() {
        return mean(v);
    }
    let w = mt[mt.len() - 1] - mt[0];
    (w > 0.0).then(|| (0..v.len() - 1).map(|i| 0.5 * (v[i] + v[i + 1]) * (mt[i + 1] - mt[i])).sum::<f64>() / w)
}

fn heart(g: &Grid, opt: &Options) -> Option<Heart> {
    let mut stats = sensor(&g.hr)?;
    stats.avg = weighted_mean(&g.hr, &g.mt)?;
    let max_hr = opt.max_hr.unwrap_or(stats.max);
    let names = ["Z1 easy", "Z2 endurance", "Z3 tempo", "Z4 threshold", "Z5 maximum"];
    let mut zones: Vec<Zone> = names.iter().map(|n| Zone { label: opt.lang.t(n, &[]), seconds: 0.0 }).collect();
    if !g.mt.is_empty() {
        for i in 0..g.hr.len() - 1 {
            let z = ((g.hr[i] / max_hr - 0.5) * 10.0).floor().clamp(0.0, 4.0) as usize;
            zones[z].seconds += g.mt[i + 1] - g.mt[i];
        }
    }
    Some(Heart { stats, max_hr, max_guessed: opt.max_hr.is_none(), zones })
}

/// Sunrise and sunset (UTC seconds) by the NOAA approximation.
pub fn sun_times(lat: f64, lon: f64, t: f64) -> Option<(f64, f64)> {
    // Local solar day the timestamp falls into.
    let day = ((t + lon * 240.0) / 86_400.0).floor() * 86_400.0;
    let date = Utc.timestamp_opt(day as i64, 0).single()?;
    let g = std::f64::consts::TAU / 365.0 * (date.ordinal0() as f64);
    let eq = 229.18
        * (0.000075 + 0.001868 * g.cos() - 0.032077 * g.sin() - 0.014615 * (2.0 * g).cos() - 0.040849 * (2.0 * g).sin());
    let decl = 0.006918 - 0.399912 * g.cos() + 0.070257 * g.sin() - 0.006758 * (2.0 * g).cos()
        + 0.000907 * (2.0 * g).sin()
        - 0.002697 * (3.0 * g).cos()
        + 0.00148 * (3.0 * g).sin();
    let la = lat.to_radians();
    let c = 90.833f64.to_radians().cos() / (la.cos() * decl.cos()) - la.tan() * decl.tan();
    if !(-1.0..=1.0).contains(&c) {
        return None; // midnight sun or polar night
    }
    let ha = c.acos().to_degrees();
    let at = |h: f64| day + (720.0 - 4.0 * (lon + h) - eq) * 60.0;
    Some((at(ha), at(-ha)))
}

/// Energy cost of walking (J per kg and m) on a gradient, Minetti et al. 2002.
fn walk_cost(i: f64) -> f64 {
    let i = i.clamp(-0.45, 0.45);
    280.5 * i.powi(5) - 58.7 * i.powi(4) - 76.8 * i.powi(3) + 51.9 * i.powi(2) + 19.6 * i + 2.5
}
/// The same for running.
fn run_cost(i: f64) -> f64 {
    let i = i.clamp(-0.45, 0.45);
    155.4 * i.powi(5) - 30.4 * i.powi(4) - 43.3 * i.powi(3) + 46.3 * i.powi(2) + 19.5 * i + 3.6
}

/// Returns (kcal, average moving power in W). Power only for bikes.
fn energy(g: &Grid, act: Activity, o: &Options, moving: f64) -> (Option<f64>, Option<f64>) {
    if g.grade.is_empty() {
        return (None, None);
    }
    let n = g.x.len();
    if !act.wheels() {
        let kg = o.weight + if act == Activity::Hiking { o.pack_weight } else { 0.0 };
        // Uneven trails cost about 15 % more than the treadmill in the study.
        let cost = |i: f64| if act == Activity::Hiking { 1.15 * walk_cost(i) } else { run_cost(i) };
        let j: f64 = (0..n - 1).map(|i| cost(g.grade[i]) * g.step * kg).sum();
        // Plus about 1 kcal per kg and hour for simply being alive.
        return (Some(j / 4184.0 + o.weight * moving / 3600.0), None);
    }
    if g.speed.is_empty() {
        return (None, None);
    }
    if let Some(p) = weighted_mean(&g.power, &g.mt) {
        return (Some(p * moving / 1000.0 / 4.184 / 0.24), Some(p));
    }
    let (crr, cda) = if act == Activity::Mtb { (0.014, 0.42) } else { (0.006, 0.36) };
    let kg = o.weight + o.bike_weight + 2.0;
    let mut work = 0.0;
    for i in 0..n - 1 {
        let dt = g.mt[i + 1] - g.mt[i];
        if dt <= 0.0 {
            continue;
        }
        let (v, w, s) = (g.speed[i], g.speed[i + 1], g.grade[i]);
        let force = kg * 9.81 * (s + crr) + 0.5 * 1.18 * cda * v * v;
        // Work against gravity and drag plus the change of kinetic energy.
        // Braking does not give anything back.
        let j = force * g.step + 0.5 * kg * (w * w - v * v);
        work += j.max(0.0);
    }
    work /= 0.97; // drivetrain
    let p = work / moving.max(1.0);
    (Some(work / 1000.0 / 4.184 / 0.24), Some(p))
}

pub const LEVELS: [&str; 5] = ["Easy", "Moderate", "Demanding", "Hard", "Very hard"];

fn difficulty(act: Activity, km: f64, up: f64, us: bool, lang: Lang) -> Difficulty {
    let (score, limits, method) = match act {
        Activity::Hiking | Activity::Running => (
            // sqrt(2 * gain in feet * distance in miles)
            (up * 3.28084 * 2.0 * km * 0.621371).sqrt(),
            [50.0, 100.0, 150.0, 200.0],
            "Shenandoah hiking scale from distance and ascent",
        ),
        Activity::Cycling => (
            km + up / 100.0 * 5.0,
            [40.0, 80.0, 130.0, 200.0],
            if us { "Distance in km plus 5 km (3.1 mi) for every 328 ft of ascent" } else { "Kilometres plus 5 km for every 100 m of ascent" },
        ),
        Activity::Mtb => (
            km + up / 100.0 * 4.0,
            [25.0, 50.0, 80.0, 120.0],
            if us { "Distance in km plus 4 km (2.5 mi) for every 328 ft of ascent" } else { "Kilometres plus 4 km for every 100 m of ascent" },
        ),
    };
    let level = 1 + limits.iter().filter(|l| score >= **l).count() as u8;
    Difficulty { level, label: lang.t(LEVELS[level as usize - 1], &[]), score, method: lang.t(method, &[]) }
}

/// (distance, moving time, height) of everything steeper than 3 % up or down.
fn phase(g: &Grid, sign: f64) -> (f64, f64, f64) {
    let mut r = (0.0, 0.0, 0.0);
    for i in 0..g.x.len() - 1 {
        if sign * g.grade[i] > 0.03 {
            r.0 += g.step;
            r.1 += g.mt.get(i + 1).map_or(0.0, |m| m - g.mt[i]);
            r.2 += sign * (g.ele[i + 1] - g.ele[i]);
        }
    }
    r
}

fn facts(p: &Prepared, act: Activity, s: &Summary, f: &Features, descents: &[Climb], us: bool, lang: Lang) -> Vec<Fact> {
    let g = &p.grid;
    let mut v: Vec<Fact> = Vec::new();
    let mut add = |label: &str, value: f64, unit, note: String| {
        if value.is_finite() {
            v.push(Fact { label: lang.t(label, &[]), value, unit, note: lang.t(&note, &[]) })
        }
    };
    let km = s.distance / 1000.0;
    let (up, down) = (s.ascent.unwrap_or(0.0), s.descent.unwrap_or(0.0));
    let timed = !g.mt.is_empty();
    let has_ele = !g.grade.is_empty();
    let (pu, pd) = if has_ele { (phase(g, 1.0), phase(g, -1.0)) } else { ((0., 0., 0.), (0., 0., 0.)) };

    match act {
        Activity::Hiking => {
            if has_ele {
                // DIN 33466: 4 km/h, 300 m/h up, 500 m/h down; the smaller
                // of the two times counts half.
                let (h, z) = (km / 4.0, up / 300.0 + down / 500.0);
                let plan = (h.max(z) + h.min(z) / 2.0) * 3600.0;
                let note = if timed && p.moving > 0.0 {
                    let r = p.moving / plan;
                    let pct = lang.num((r - 1.0).abs() * 100.0, 0);
                    let compared = if r < 1.0 { "You needed {0} % less." } else { "You needed {0} % more." };
                    format!("{} {}", lang.t("Signpost time by DIN 33466, without breaks.", &[]), lang.t(compared, &[&pct]))
                } else {
                    "Signpost time by DIN 33466, without breaks.".into()
                };
                add("Standard walking time", plan, "duration", note);
                add("Effort distance", s.distance + up * 10.0, "distance", if us { "Distance plus 1.9 mi for every 1000 ft climbed." } else { "Distance plus 1 km for every 100 m climbed." }.into());
            }
        }
        Activity::Running => {
            if timed && has_ele {
                let eq: f64 = (0..g.x.len() - 1).map(|i| run_cost(g.grade[i]) / run_cost(0.0) * g.step).sum();
                add("Pace adjusted for hills", eq / p.moving.max(1.0), "pace", "The pace the same effort would give on the flat.".into());
            }
        }
        Activity::Cycling | Activity::Mtb => {
            if let Some(v) = f.v_flat {
                add("Speed on the flat", v / 3.6, "speed", "Median where the gradient is below 2 %.".into());
            }
        }
    }
    if has_ele && timed {
        if pu.1 > 120.0 {
            add("Climbing rate", pu.2 / pu.1 * 3600.0, "vam", "Height gained per hour where it climbs more than 3 %.".into());
            add("Time spent climbing", pu.1 / p.moving * 100.0, "percent", "Share of the moving time.".into());
        }
        if pd.1 > 120.0 {
            if act.wheels() {
                add("Descending speed", pd.0 / pd.1, "speed", "Average where it drops more than 3 %.".into());
            } else {
                add("Descending rate", pd.2 / pd.1 * 3600.0, "vam", "Height lost per hour where it drops more than 3 %.".into());
            }
        }
    }
    if has_ele {
        if act == Activity::Mtb {
            add("Downhill distance", pd.0, "distance", "Everything that drops more than 3 %.".into());
            if let Some(d) = descents.iter().max_by(|a, b| a.height.total_cmp(&b.height)) {
                add("Longest descent", d.height, "elevation", {
                    let (k, unit) = if us { (1609.344, "mi") } else { (1000.0, "km") };
                    let length = format!("{} {unit}", lang.num((d.to - d.from) / k, 1));
                    lang.t("Over {0} at {1} % on average.", &[&length, &lang.num(d.grade * 100.0, 0)])
                });
            }
        }
        if act.wheels() {
            add("Hilliness", up / km, "rise", if us { "Ascent for the distance. Below 50 ft/mi is flat, above 100 ft/mi is mountainous." } else { "Ascent for the distance. Below 10 m/km is flat, above 20 m/km is mountainous." }.into());
        }
        add("Steep share", f.steep * 100.0, "percent", "Distance with more than 8 % gradient, up or down.".into());
    }
    if act != Activity::Cycling {
        add("Twistiness", f.twist, "deg_km", if us { "Turning per mile. Winding trails exceed 1100." } else { "Turning per kilometre. Winding trails exceed 700." }.into());
    }
    v
}

fn series(g: &Grid, surf: Option<&Surface>) -> Series {
    let k = (g.x.len() / 5000 + 1).max(1);
    let n = g.x.len();
    let round = |v: f64, d: i32| {
        let f = 10f64.powi(d);
        (v * f).round() / f
    };
    let mut idx: Vec<usize> = (0..n).step_by(k).collect();
    if *idx.last().unwrap() != n - 1 {
        idx.push(n - 1);
    }
    let pick = |v: &[f64], d: i32| -> Vec<f64> { if v.is_empty() { vec![] } else { idx.iter().map(|i| round(v[*i], d)).collect() } };
    Series {
        x: pick(&g.x, 1),
        lat: pick(&g.lat, 6),
        lon: pick(&g.lon, 6),
        ele: pick(&g.ele, 1),
        grade: pick(&g.grade, 4),
        t: pick(&g.t, 0),
        mt: pick(&g.mt, 1),
        speed: pick(&g.speed, 3),
        hr: pick(&g.hr, 0),
        cad: pick(&g.cad, 0),
        power: pick(&g.power, 0),
        temp: pick(&g.temp, 1),
        surface: surf.map_or(vec![], |s| idx.iter().map(|i| s.classes[*i]).collect()),
    }
}

/// Runs everything. `osm` is a stored Overpass answer, if there is one.
pub fn analyse(track: &Track, file: &str, opt: &Options, osm: Option<&str>) -> Result<Analysis, String> {
    let p = prepare(track, opt.smoothing)?;
    let g = &p.grid;
    let timed = p.start.is_some();
    let has_ele = !g.ele.is_empty();
    let thr = opt.ele_threshold.unwrap_or(opt.smoothing.threshold());
    let (up, down) = gain_loss(&g.ele, thr);
    let st = if has_ele { steps(&g.ele, thr) } else { vec![] };
    let surf = osm.and_then(|j| surface::analyse(g, j, opt.lang).ok());

    let feat = features(&p);
    let detection = detect(track, &p, &feat, surf.as_ref(), opt.imperial, opt.lang);
    let act = opt.activity.unwrap_or(detection.activity);

    let n = g.x.len();
    let last = n - 1;
    let elapsed = p.start.zip(p.end).map(|(a, b)| b - a);
    let start_end = haversine((g.lat[0], g.lon[0]), (g.lat[last], g.lon[last]));
    let per = |t: Option<f64>| t.filter(|t| *t > 0.0).map(|t| p.distance / t);
    let ele = |f: fn(f64, f64) -> f64, s: f64| has_ele.then(|| g.ele.iter().cloned().fold(s, f));
    let summary = Summary {
        distance: p.distance,
        elapsed,
        moving: timed.then_some(p.moving),
        avg_speed: per(timed.then_some(p.moving)),
        avg_speed_elapsed: per(elapsed),
        max_speed: timed.then(|| g.speed.iter().cloned().fold(0.0, f64::max)),
        ascent: has_ele.then_some(up),
        descent: has_ele.then_some(down),
        min_ele: ele(f64::min, f64::MAX),
        max_ele: ele(f64::max, f64::MIN),
        start_ele: g.ele.first().copied(),
        end_ele: g.ele.last().copied(),
        max_grade: has_ele.then(|| steepest(g, 0, last, 1.0).max(0.0)),
        min_grade: has_ele.then(|| -steepest(g, 0, last, -1.0).max(0.0)),
        start_end,
        is_loop: start_end < (0.05 * p.distance).clamp(100.0, 1000.0),
    };
    let descents = if has_ele { climbs(g, -1.0, act) } else { vec![] };
    // No point in estimating leg power for a car.
    let vehicle = act.wheels() && feat.v50 > 45.0;
    let (kcal, avg_power) = if vehicle { (None, None) } else { energy(g, act, opt, p.moving) };
    let sun = p.start.zip(p.end).and_then(|(a, b)| {
        let (rise, set) = sun_times(g.lat[0], g.lon[0], a)?;
        let light = (b.min(set) - a.max(rise)).max(0.0);
        Some(Sun { sunrise: rise, sunset: set, daylight_pct: 100.0 * light / (b - a).max(1.0), margin: set - b })
    });
    let utc_offset = p
        .start
        .and_then(|t| Local.timestamp_opt(t as i64, 0).single())
        .map_or(0, |d| d.offset().fix().local_minus_utc());

    Ok(Analysis {
        file: file.to_string(),
        name: track.name.clone(),
        creator: track.creator.clone(),
        activity: act,
        activity_label: opt.lang.t(act.label(), &[]),
        facts: facts(&p, act, &summary, &feat, &descents, opt.imperial, opt.lang),
        difficulty: has_ele.then(|| difficulty(act, p.distance / 1000.0, up, opt.imperial, opt.lang)),
        start: p.start,
        end: p.end,
        utc_offset,
        kcal,
        avg_power,
        power_measured: !g.power.is_empty(),
        splits: splits(g, &st, opt.split),
        climbs: if has_ele { climbs(g, 1.0, act) } else { vec![] },
        descents,
        grades: if has_ele { grade_bins(g, opt.lang) } else { vec![] },
        efforts: efforts(g, act),
        heart: heart(g, opt),
        cadence: sensor(&g.cad),
        temperature: sensor(&g.temp),
        sun,
        series: series(g, surf.as_ref()),
        surface: surf,
        quality: p.quality.clone(),
        stops: p.stops.clone(),
        waypoints: track.waypoints.clone(),
        detection,
        summary,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_bumps_do_not_count() {
        let e: Vec<f64> = (0..1000).map(|i| 100.0 + if i % 2 == 0 { 1.0 } else { -1.0 }).collect();
        assert_eq!(gain_loss(&e, 3.0), (0.0, 0.0));
    }

    #[test]
    fn hills_add_up() {
        // 0 -> 100 -> 40 -> 90
        let mut e: Vec<f64> = (0..=100).map(f64::from).collect();
        e.extend((40..100).rev().map(f64::from));
        e.extend((41..=90).map(f64::from));
        let (u, d) = gain_loss(&e, 3.0);
        assert!((u - 150.0).abs() < 1e-9 && (d - 60.0).abs() < 1e-9, "{u} {d}");
    }

    #[test]
    fn gain_minus_loss_is_net_height() {
        let e: Vec<f64> = (0..5000).map(|i| { let x = i as f64; 300.0 + 80.0 * (x / 300.0).sin() + 4.0 * (x / 9.0).sin() + x / 50.0 }).collect();
        for thr in [0.0, 1.0, 3.0, 10.0] {
            let (u, d) = gain_loss(&e, thr);
            assert!((u - d - (e[e.len() - 1] - e[0])).abs() <= thr + 1e-6, "{thr}: {u} {d}");
        }
    }

    #[test]
    fn sunset_in_madrid() {
        // 21 June 2024: sunrise 04:44 UTC, sunset 19:48 UTC.
        let (r, s) = sun_times(40.4168, -3.7038, 1_718_971_200.0).unwrap();
        let day = 1_718_928_000.0;
        assert!((r - day - 17_040.0).abs() < 180.0, "{}", r - day);
        assert!((s - day - 71_280.0).abs() < 180.0, "{}", s - day);
    }
}
