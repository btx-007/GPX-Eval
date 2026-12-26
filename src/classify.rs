//! Works out from the data what kind of activity a track is.
//!
//! Every feature adds to or subtracts from a score, and the reasons are kept
//! so that the user can see why the program decided the way it did.

use crate::geo::{angle_diff, wquantile, Plane};
use crate::gpx::Track;
use crate::i18n::Lang;
use crate::surface::Surface;
use crate::track::Prepared;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Activity {
    #[value(alias = "hike")]
    Hiking,
    #[value(alias = "run")]
    Running,
    #[value(alias = "bike", alias = "road")]
    Cycling,
    Mtb,
}

impl Activity {
    pub fn label(self) -> &'static str {
        match self {
            Activity::Hiking => "Hiking",
            Activity::Running => "Running",
            Activity::Cycling => "Cycling",
            Activity::Mtb => "Mountain biking",
        }
    }
    pub fn wheels(self) -> bool {
        matches!(self, Activity::Cycling | Activity::Mtb)
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Evidence {
    pub text: String,
    pub toward: Activity,
    /// 0..1, how much this piece of evidence weighs.
    pub weight: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Detection {
    pub activity: Activity,
    /// 0.5 (coin toss) to 1.0.
    pub confidence: f64,
    pub evidence: Vec<Evidence>,
    pub warning: Option<String>,
}

/// Movement features, all speeds in km/h.
#[derive(Clone, Debug, Default)]
pub struct Features {
    pub v50: f64,
    pub v90: f64,
    pub v95: f64,
    pub v_flat: Option<f64>,
    pub v_down: Option<f64>,
    /// Share of the distance steeper than 8 %.
    pub steep: f64,
    /// Heading change in degrees per km, measured on 40 m chords.
    pub twist: f64,
}

pub fn features(p: &Prepared) -> Features {
    let g = &p.grid;
    let n = g.x.len();
    let mut f = Features::default();
    if !g.grade.is_empty() {
        f.steep = g.grade.iter().filter(|x| x.abs() > 0.08).count() as f64 / n as f64;
    }
    if !g.speed.is_empty() {
        let weighted = |keep: &dyn Fn(usize) -> bool| -> Vec<(f64, f64)> {
            (0..n - 1).filter(|i| keep(*i)).map(|i| (g.speed[i] * 3.6, g.mt[i + 1] - g.mt[i])).collect()
        };
        let mut all = weighted(&|_| true);
        f.v50 = wquantile(&mut all, 0.5);
        f.v90 = wquantile(&mut all, 0.9);
        f.v95 = wquantile(&mut all, 0.95);
        if !g.grade.is_empty() {
            let min = (300.0 / g.step) as usize;
            let mut flat = weighted(&|i| g.grade[i].abs() < 0.02);
            let mut down = weighted(&|i| (-0.20..-0.05).contains(&g.grade[i]));
            f.v_flat = (flat.len() > min).then(|| wquantile(&mut flat, 0.5));
            f.v_down = (down.len() > min).then(|| wquantile(&mut down, 0.5));
        }
    }
    let plane = Plane::new(g.lat[0], g.lon[0]);
    let k = ((40.0 / g.step).round() as usize).max(1);
    let pos: Vec<(f64, f64)> = (0..n).step_by(k).map(|i| plane.xy(g.lat[i], g.lon[i])).collect();
    let head: Vec<f64> = pos.windows(2).map(|w| (w[1].0 - w[0].0).atan2(w[1].1 - w[0].1).to_degrees()).collect();
    f.twist = head.windows(2).map(|w| angle_diff(w[0], w[1])).sum::<f64>() / (p.distance / 1000.0);
    f
}

/// Reads the `<type>` element, which may be a word or a Strava number, or
/// looks for tell-tale words in the title.
fn from_metadata(t: &Track, lang: Lang) -> Option<(Activity, bool, String)> {
    fn word(s: &str) -> Option<Activity> {
        let s = s.to_lowercase().replace(['_', '-'], " ");
        let has = |w: &[&str]| w.iter().any(|w| s.contains(w));
        if has(&["mountain bik", "mountainbik", "mtb", "btt", "enduro", "downhill", "singletrack", "single track"]) {
            Some(Activity::Mtb)
        } else if has(&["trail run", "running", "jogging", "laufen", "joggen", "correr", "carrera"]) {
            Some(Activity::Running)
        } else if has(&["cycling", "biking", "bike", "gravel", "rennrad", "radtour", "radfahr", "fahrrad", "ciclismo", "bicicleta", "bici "]) {
            Some(Activity::Cycling)
        } else if has(&["hiking", "hike", "walking", "trekking", "wander", "senderismo", "caminata", "randonn", "mountaineering", "bergtour"]) {
            Some(Activity::Hiking)
        } else {
            None
        }
    }
    if let Some(k) = &t.kind {
        let a = match k.as_str() {
            "1" => Some(Activity::Cycling),
            "9" => Some(Activity::Running),
            "4" | "10" => Some(Activity::Hiking),
            other => word(other),
        };
        if let Some(a) = a {
            return Some((a, true, lang.t("the file is tagged “{0}”", &[k])));
        }
    }
    word(&t.name).map(|a| (a, false, lang.t("the title says “{0}”", &[&t.name])))
}

fn sigmoid(x: f64) -> f64 {
    1.0 / (1.0 + (-x).exp())
}

pub fn detect(t: &Track, p: &Prepared, f: &Features, surface: Option<&Surface>, us: bool, lang: Lang) -> Detection {
    use Activity::*;
    let speed = |kmh: f64, digits: usize| {
        let (v, unit) = if us { (kmh / 1.609344, "mph") } else { (kmh, "km/h") };
        format!("{} {}", lang.num(v, digits), lang.t(unit, &[]))
    };
    let mut ev: Vec<(f64, Activity, String)> = Vec::new(); // log-odds, always positive
    let meta = from_metadata(t, lang);
    let timed = !p.grid.speed.is_empty();

    let mut warning = None;
    let activity;
    let mut score; // log-odds in favour of `activity`

    if !timed {
        warning = Some(lang.t("The file has no usable timestamps, so there are no speeds to judge by.", &[]));
        if let Some((a, _, why)) = &meta {
            activity = *a;
            score = 2.5;
            ev.push((2.5, *a, why.clone()));
        } else {
            let km = p.distance / 1000.0;
            let bike = (km - 35.0) / 15.0;
            activity = if bike > 0.0 { Cycling } else { Hiking };
            score = bike.abs().min(1.5);
            ev.push((score, activity, lang.t("a length of {0}", &[&if us { format!("{:.0} mi", km / 1.609344) } else { format!("{km:.0} km") }])));
        }
        return finish(activity, score, ev, warning);
    }

    // --- on foot or on wheels -------------------------------------------
    // The fast end tells them apart: every bike rolls faster than 16 km/h
    // somewhere, a walker never does.
    let mut wheels = (f.v95 - 15.0) * 0.6;
    let spread = f.v95 / f.v50.max(0.5);
    if (9.0..22.0).contains(&f.v95) {
        // Runners hold an even speed, riders do not.
        wheels += (spread - 1.8) * 3.0;
    }
    wheels = wheels.clamp(-6.0, 6.0);
    let speed_note = lang.t("moving at {0} half the time and rarely above {1}", &[&speed(f.v50, 1), &speed(f.v95, 0)]);

    if wheels < 0.0 {
        let run = ((f.v50 - 7.0) * 1.5).clamp(-5.0, 5.0);
        activity = if run > 0.0 { Running } else { Hiking };
        score = run.abs().min(wheels.abs());
        ev.push((score, activity, speed_note));
    } else {
        ev.push((wheels, Cycling, lang.t("up to {0}, too fast for being on foot", &[&speed(f.v95, 0)])));
        // --- road or mountain bike ----------------------------------------
        // A plain "cycling" tag says little, but it is not nothing.
        let mut mtb = if matches!(&meta, Some((Cycling, true, _))) { -0.5 } else { 0.0 };
        let mut add = |x: f64, text: String| {
            mtb += x;
            if x.abs() > 0.15 {
                ev.push((x.abs(), if x > 0.0 { Mtb } else { Cycling }, text));
            }
        };
        if let Some(v) = f.v_flat {
            add(((20.5 - v) * 0.22).clamp(-2.0, 1.2), lang.t("{0} on the flat", &[&speed(v, 0)]));
        }
        if let Some(v) = f.v_down {
            add(((33.0 - v) * 0.1).clamp(-2.0, 1.5), lang.t("{0} on descents steeper than 5 %", &[&speed(v, 0)]));
            if let Some(flat) = f.v_flat.filter(|x| *x > 5.0) {
                // On tarmac gravity makes a descent much faster than the
                // flat. On rough ground the brakes take that away again.
                let r = v / flat;
                add(((1.65 - r) * 2.0).clamp(-1.0, 1.5), lang.t("descents are {0} times as fast as the flat", &[&lang.num(r, 1)]));
            }
        }
        add(((f.steep - 0.13) * 8.0).clamp(-1.0, 2.0), lang.t("{0} % of the way is steeper than 8 %", &[&lang.num(f.steep * 100.0, 0)]));
        add(((f.twist - 330.0) * 0.003).clamp(-0.6, 1.5), if us { lang.t("{0}° of turning per mile", &[&lang.num(f.twist * 1.609344, 0)]) } else { lang.t("{0}° of turning per km", &[&lang.num(f.twist, 0)]) });
        if let Some(s) = surface.filter(|s| s.known_pct() > 50.0) {
            let off = s.unpaved_pct();
            add(((off - 40.0) * 0.08).clamp(-4.0, 4.0), lang.t("{0} % unpaved according to OpenStreetMap", &[&lang.num(off, 0)]));
        }
        activity = if mtb > 0.0 { Mtb } else { Cycling };
        score = mtb.abs().min(wheels.max(0.2));
        if f.v50 > 45.0 {
            warning = Some(lang.t("These speeds look like a car, train or lift rather than a bike.", &[]));
            score = score.min(0.3);
        }
    }

    // --- what the file says about itself ---------------------------------
    if let Some((a, tagged, why)) = meta {
        let w = if tagged { 8.0 } else { 2.0 };
        // Recorders often file every ride under plain "cycling".
        let vague = a == Cycling && activity == Mtb;
        // A tag that contradicts foot against wheels is probably a mistake.
        let impossible = a.wheels() != activity.wheels() && wheels.abs() > 3.0;
        if a == activity {
            score += w;
            ev.push((w, a, why));
        } else if !vague && !impossible {
            if w > score {
                ev.push((w, a, why));
                return finish(a, w - score, ev, warning);
            }
            score -= w;
            ev.push((w, a, why));
        }
    }
    finish(activity, score, ev, warning)
}

fn finish(activity: Activity, score: f64, mut ev: Vec<(f64, Activity, String)>, warning: Option<String>) -> Detection {
    ev.sort_by(|a, b| b.0.total_cmp(&a.0));
    Detection {
        activity,
        confidence: sigmoid(score.max(0.0)).min(0.99),
        evidence: ev.into_iter().map(|(w, toward, text)| Evidence { text, toward, weight: (w / 4.0).min(1.0) }).collect(),
        warning,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpx::Point;
    use crate::track::prepare;

    /// A winding track over rolling hills with a speed (km/h) that depends
    /// on the gradient.
    fn track(steep: f64, turn: f64, speed: impl Fn(f64) -> f64) -> Track {
        let (mut lat, mut lon, mut ele, mut x) = (47.0f64, 11.0f64, 600.0, 0.0f64);
        let mut t = Track::default();
        for i in 0..2500 {
            let g = steep * (x / 1500.0).sin();
            let d = speed(g) / 3.6 * 3.0;
            x += d;
            ele += g * d;
            let dir: f64 = turn * (x / 60.0).sin();
            lat += d * dir.cos() / 111_195.0;
            lon += d * dir.sin() / 111_195.0 / lat.to_radians().cos();
            t.points.push(Point { lat, lon, ele: Some(ele), time: Some(1.7e9 + 3.0 * i as f64), ..Default::default() });
        }
        t
    }

    fn kind(t: &Track) -> Activity {
        let p = prepare(t, Default::default()).unwrap();
        detect(t, &p, &features(&p), None, false, Lang::En).activity
    }

    #[test]
    fn tells_activities_apart() {
        let hike = track(0.15, 0.6, |g| 4.8 - 12.0 * g.abs());
        let run = track(0.05, 0.4, |g| 11.0 - 30.0 * g);
        let road = track(0.07, 0.2, |g| if g > 0.0 { 28.0 - 220.0 * g } else { 28.0 - 320.0 * g });
        let mtb = track(0.13, 0.7, |g| if g > 0.0 { 17.0 - 85.0 * g } else { 17.0 - 40.0 * g });
        assert_eq!(kind(&hike), Activity::Hiking);
        assert_eq!(kind(&run), Activity::Running);
        assert_eq!(kind(&road), Activity::Cycling);
        assert_eq!(kind(&mtb), Activity::Mtb);
    }

    #[test]
    fn believes_a_tag_unless_it_is_impossible() {
        let mut road = track(0.07, 0.2, |g| 28.0 - 250.0 * g);
        road.kind = Some("mountain_biking".into());
        assert_eq!(kind(&road), Activity::Mtb);
        road.kind = Some("hiking".into());
        assert_eq!(kind(&road), Activity::Cycling);
    }
}
