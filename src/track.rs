//! Turns raw GPS points into a clean, evenly spaced series.
//!
//! 1. Drop duplicates, time jumps and position spikes.
//! 2. Decide for every interval whether the person was moving.
//! 3. Resample to a fixed distance grid, smooth the elevation, derive the
//!    gradient, and attach time, speed and sensor values.

use crate::geo::{haversine, interp, wquantile, Plane};
use crate::gpx::{Point, Track};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, serde::Deserialize, clap::ValueEnum, Default)]
#[serde(rename_all = "lowercase")]
pub enum Smoothing {
    /// Keeps short bumps. For barometric altimeters.
    Low,
    #[default]
    Normal,
    /// For noisy GPS-only elevation.
    High,
}

impl Smoothing {
    fn sigma(self) -> f64 {
        match self {
            Smoothing::Low => 12.0,
            Smoothing::Normal => 25.0,
            Smoothing::High => 50.0,
        }
    }
    /// Smallest elevation swing (m) that counts as climbing or descending.
    pub fn threshold(self) -> f64 {
        match self {
            Smoothing::Low => 1.0,
            Smoothing::Normal => 3.0,
            Smoothing::High => 5.0,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Quality {
    pub points: usize,
    pub segments: usize,
    pub dropped: usize,
    pub spikes: usize,
    /// Median seconds between two points.
    pub interval_s: Option<f64>,
    /// Number of gaps longer than a minute, stops included.
    pub gaps: usize,
    /// Length of the track before stops and jitter were taken out.
    pub raw_distance: f64,
    /// Typical deviation of the recorded from the smoothed elevation.
    pub ele_noise: Option<f64>,
    pub ele_missing_pct: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Stop {
    pub lat: f64,
    pub lon: f64,
    pub start: f64,
    pub duration: f64,
    /// Distance along the track in metres.
    pub at: f64,
}

/// Evenly spaced series; every vector has the same length. Times are
/// empty if the file has no usable timestamps, `ele` if it has no elevation.
#[derive(Clone, Debug, Default)]
pub struct Grid {
    pub step: f64,
    pub x: Vec<f64>,
    pub lat: Vec<f64>,
    pub lon: Vec<f64>,
    pub ele: Vec<f64>,
    /// Gradient as a fraction (0.1 = 10 %).
    pub grade: Vec<f64>,
    /// Absolute time.
    pub t: Vec<f64>,
    /// Accumulated moving time.
    pub mt: Vec<f64>,
    /// m/s
    pub speed: Vec<f64>,
    pub hr: Vec<f64>,
    pub cad: Vec<f64>,
    pub power: Vec<f64>,
    pub temp: Vec<f64>,
}

pub struct Prepared {
    pub grid: Grid,
    pub stops: Vec<Stop>,
    pub quality: Quality,
    pub start: Option<f64>,
    pub end: Option<f64>,
    pub distance: f64,
    pub moving: f64,
}

const MAX_GRID: f64 = 40_000.0;

fn dist(a: &Point, b: &Point) -> f64 {
    haversine((a.lat, a.lon), (b.lat, b.lon))
}

/// Removes duplicates, points out of time order, and single-point spikes.
fn clean(track: &Track, q: &mut Quality) -> (Vec<Point>, bool) {
    let timed = track.points.iter().filter(|p| p.time.is_some()).count();
    let mut has_time = timed * 10 >= track.points.len() * 9;
    if has_time {
        let ts: Vec<f64> = track.points.iter().filter_map(|p| p.time).collect();
        // Route planners sometimes write one constant time for all points.
        has_time = ts.iter().cloned().fold(f64::MIN, f64::max) - ts.iter().cloned().fold(f64::MAX, f64::min) > 30.0;
    }
    let mut pts: Vec<Point> = Vec::with_capacity(track.points.len());
    for p in &track.points {
        if let Some(l) = pts.last() {
            let bad = if has_time {
                match (l.time, p.time) {
                    (Some(a), Some(b)) => b <= a,
                    _ => true,
                }
            } else {
                l.seg == p.seg && dist(l, p) < 0.01
            };
            if bad {
                q.dropped += 1;
                continue;
            }
        } else if has_time && p.time.is_none() {
            q.dropped += 1;
            continue;
        }
        pts.push(p.clone());
    }
    if has_time && pts.len() > 10 {
        let v = |a: &Point, b: &Point| dist(a, b) / (b.time.unwrap() - a.time.unwrap()).max(0.1);
        let mut vs: Vec<(f64, f64)> = pts.windows(2).map(|w| (v(&w[0], &w[1]), 1.0)).collect();
        let limit = (wquantile(&mut vs, 0.95) * 1.6).max(5.0);
        let mut out: Vec<Point> = Vec::with_capacity(pts.len());
        for i in 0..pts.len() {
            if i > 0 && i + 1 < pts.len() && !out.is_empty() {
                let (a, b, c) = (&out[out.len() - 1], &pts[i], &pts[i + 1]);
                let (ab, bc, ac) = (dist(a, b), dist(b, c), dist(a, c));
                // Far out and straight back again: nobody rides like that.
                if v(a, b) > limit && v(b, c) > limit && ac < 0.5 * (ab + bc) {
                    q.spikes += 1;
                    continue;
                }
            }
            out.push(pts[i].clone());
        }
        pts = out;
    }
    (pts, has_time)
}

/// Fills missing values by interpolating between neighbours.
/// Returns an empty vector when less than half of the points carry a value.
fn sensor(pts: &[Point], xs: &[f64], grid_x: &[f64], f: impl Fn(&Point) -> Option<f64>) -> Vec<f64> {
    let (mut kx, mut ky) = (Vec::new(), Vec::new());
    for (p, x) in pts.iter().zip(xs) {
        if let Some(v) = f(p) {
            kx.push(*x);
            ky.push(v);
        }
    }
    if kx.len() < 2 || kx.len() * 2 < pts.len() {
        return Vec::new();
    }
    let mut h = 0;
    grid_x.iter().map(|x| interp(&kx, &ky, *x, &mut h)).collect()
}

fn median5(v: &[f64]) -> Vec<f64> {
    let n = v.len();
    (0..n)
        .map(|i| {
            let r = 2.min(i).min(n - 1 - i);
            let mut w = v[i - r..=i + r].to_vec();
            w.sort_by(f64::total_cmp);
            w[r]
        })
        .collect()
}

fn gauss(v: &[f64], sigma: f64) -> Vec<f64> {
    let r = (3.0 * sigma).ceil() as usize;
    if r == 0 || v.len() < 3 {
        return v.to_vec();
    }
    let k: Vec<f64> = (0..=r).map(|i| (-0.5 * (i as f64 / sigma).powi(2)).exp()).collect();
    let n = v.len();
    (0..n)
        .map(|i| {
            // Shrink the window near the ends so that they are not pulled inwards.
            let m = r.min(i).min(n - 1 - i);
            let (mut s, mut w) = (v[i], 1.0);
            for j in 1..=m {
                s += k[j] * (v[i - j] + v[i + j]);
                w += 2.0 * k[j];
            }
            s / w
        })
        .collect()
}

pub fn prepare(track: &Track, smoothing: Smoothing) -> Result<Prepared, String> {
    let mut q = Quality { dropped: track.invalid, ..Default::default() };
    q.points = track.points.len();
    q.segments = track.points.last().map_or(0, |p| p.seg as usize + 1);
    let (pts, has_time) = clean(track, &mut q);
    if pts.len() < 2 {
        return Err("not enough usable points".into());
    }
    let n = pts.len();
    let ts: Vec<f64> = if has_time { pts.iter().map(|p| p.time.unwrap()).collect() } else { Vec::new() };
    let raw: Vec<f64> = pts.windows(2).map(|w| if w[0].seg == w[1].seg { dist(&w[0], &w[1]) } else { 0.0 }).collect();
    q.raw_distance = raw.iter().sum();
    if q.raw_distance < 20.0 {
        return Err("the track is shorter than 20 m".into());
    }

    // --- moving or not ---------------------------------------------------
    let mut cum = vec![0.0; n]; // distance at each point
    let mut mt = vec![0.0; n]; // moving time at each point
    if has_time {
        let mut iv: Vec<(f64, f64)> = ts.windows(2).map(|w| (w[1] - w[0], 1.0)).collect();
        q.interval_s = Some(wquantile(&mut iv, 0.5));
        q.gaps = ts.windows(2).filter(|w| w[1] - w[0] > 60.0).count();

        let plane = Plane::new(pts[0].lat, pts[0].lon);
        let (px, py): (Vec<f64>, Vec<f64>) = pts.iter().map(|p| plane.xy(p.lat, p.lon)).unzip();
        // Straight-line speed over a short window. Position jitter while
        // standing cancels out here, unlike in point-to-point speed.
        let net = |half: f64| -> Vec<f64> {
            let mut h = [0usize; 4];
            (0..n - 1)
                .map(|i| {
                    let m = 0.5 * (ts[i] + ts[i + 1]);
                    let w = half.max(0.5 * (ts[i + 1] - ts[i]));
                    let (a, b) = ((m - w).max(ts[0]), (m + w).min(ts[n - 1]));
                    let dx = interp(&ts, &px, b, &mut h[0]) - interp(&ts, &px, a, &mut h[1]);
                    let dy = interp(&ts, &py, b, &mut h[2]) - interp(&ts, &py, a, &mut h[3]);
                    dx.hypot(dy) / (b - a).max(0.1)
                })
                .collect()
        };
        let v = net(10.0);
        let mut mv: Vec<(f64, f64)> =
            v.iter().zip(ts.windows(2)).filter(|(v, _)| **v > 0.4).map(|(v, w)| (*v, w[1] - w[0])).collect();
        let on_wheels = wquantile(&mut mv, 0.9) > 9.0 / 3.6;
        let typical = wquantile(&mut mv, 0.5).max(0.4);
        let threshold = if on_wheels { 0.6 } else { 0.22 };
        for i in 0..n - 1 {
            let dt = ts[i + 1] - ts[i];
            let (d, m) = if pts[i].seg != pts[i + 1].seg {
                (0.0, 0.0)
            } else if dt > 20.0 && raw[i] / dt < 0.5 * typical {
                // The device saved few points here: assume normal pace for
                // the distance covered, and a stop for the rest of the time.
                (raw[i], (raw[i] / typical).min(dt))
            } else if v[i] < threshold {
                (0.0, 0.0)
            } else {
                (raw[i], dt)
            };
            cum[i + 1] = cum[i] + d;
            mt[i + 1] = mt[i] + m;
        }
        if cum[n - 1] < 20.0 {
            return Err("the track shows no movement".into());
        }
    } else {
        for i in 0..n - 1 {
            cum[i + 1] = cum[i] + raw[i];
        }
    }
    let distance = cum[n - 1];

    // --- stops -----------------------------------------------------------
    let mut stops: Vec<Stop> = Vec::new();
    if has_time {
        let mut i = 0;
        while i < n - 1 {
            let idle = |k: usize| (ts[k + 1] - ts[k]) - (mt[k + 1] - mt[k]);
            if idle(i) <= 0.0 {
                i += 1;
                continue;
            }
            let (s, mut total) = (i, 0.0);
            // Two halts less than 15 s of movement apart are one halt.
            let mut last = i;
            while i < n - 1 && mt[i] - mt[last] < 15.0 {
                if idle(i) > 0.0 {
                    total += idle(i);
                    last = i + 1;
                }
                i += 1;
            }
            i = last.max(s + 1);
            if total >= 60.0 {
                stops.push(Stop { lat: pts[s].lat, lon: pts[s].lon, start: ts[s], duration: total, at: cum[s] });
            }
        }
    }

    // --- grid ------------------------------------------------------------
    let step = if distance < 500.0 { distance / 50.0 } else { (distance / MAX_GRID).max(10.0) };
    let m = (distance / step).round().max(1.0) as usize;
    let step = distance / m as f64;
    let x: Vec<f64> = (0..=m).map(|i| i as f64 * step).collect();
    let on_grid = |ys: &[f64]| -> Vec<f64> {
        let mut h = 0;
        x.iter().map(|v| interp(&cum, ys, *v, &mut h)).collect()
    };
    let lat = on_grid(&pts.iter().map(|p| p.lat).collect::<Vec<_>>());
    let lon = on_grid(&pts.iter().map(|p| p.lon).collect::<Vec<_>>());

    let missing = pts.iter().filter(|p| p.ele.is_none()).count();
    q.ele_missing_pct = 100.0 * missing as f64 / n as f64;
    let raw_ele = sensor(&pts, &cum, &x, |p| p.ele);
    let flat_zero = raw_ele.iter().all(|e| e.abs() < 0.01);
    let (mut ele, mut grade) = (Vec::new(), Vec::new());
    if !raw_ele.is_empty() && !flat_zero {
        ele = gauss(&median5(&raw_ele), smoothing.sigma() / step);
        q.ele_noise = Some(
            (raw_ele.iter().zip(&ele).map(|(a, b)| (a - b).powi(2)).sum::<f64>() / raw_ele.len() as f64).sqrt(),
        );
        let w = ((20.0 / step).round() as usize).max(1);
        grade = (0..=m)
            .map(|i| {
                let (a, b) = (i.saturating_sub(w), (i + w).min(m));
                ((ele[b] - ele[a]) / (x[b] - x[a]).max(1.0)).clamp(-0.6, 0.6)
            })
            .collect();
    }

    let (mut gt, mut gmt, mut speed) = (Vec::new(), Vec::new(), Vec::new());
    if has_time {
        gt = on_grid(&ts);
        gmt = on_grid(&mt);
        // On ties `interp` stays at the first point of a stop; the last grid
        // node must still see the full time.
        gmt[m] = mt[n - 1];
        gt[m] = ts[n - 1];
        let total = mt[n - 1];
        let half = 5.0;
        let mut h = [0usize; 2];
        speed = gmt
            .iter()
            .map(|c| {
                let (a, b) = ((c - half).max(0.0), (c + half).min(total));
                (interp(&mt, &cum, b, &mut h[0]) - interp(&mt, &cum, a, &mut h[1])) / (b - a).max(1.0)
            })
            .collect();
    }

    let grid = Grid {
        hr: sensor(&pts, &cum, &x, |p| p.hr),
        cad: sensor(&pts, &cum, &x, |p| p.cad),
        power: sensor(&pts, &cum, &x, |p| p.power),
        temp: sensor(&pts, &cum, &x, |p| p.temp),
        step,
        x,
        lat,
        lon,
        ele,
        grade,
        t: gt,
        mt: gmt,
        speed,
    };
    Ok(Prepared {
        grid,
        stops,
        quality: q,
        start: ts.first().copied(),
        end: ts.last().copied(),
        distance,
        moving: mt[n - 1],
    })
}
