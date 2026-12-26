//! Terminal report, CSV and the standalone HTML page.

use crate::analysis::{Analysis, Fact};
use crate::analysis::LEVELS;
use crate::i18n::Lang;
use std::fmt::Write;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Units {
    /// Kilometres, metres, kilograms
    Metric,
    /// Miles, feet, pounds
    #[value(name = "us", alias = "imperial")]
    Imperial,
}

impl Units {
    pub fn split_len(self) -> f64 {
        if self == Units::Metric { 1000.0 } else { 1609.344 }
    }
}

/// Prints values in the chosen units and language.
#[derive(Clone, Copy)]
struct Fmt {
    units: Units,
    lang: Lang,
}

impl Fmt {
    fn dist(self, m: f64) -> String {
        match self.units {
            Units::Metric if m < 1000.0 => format!("{m:.0} m"),
            Units::Metric => format!("{} km", self.lang.num(m / 1000.0, 2)),
            Units::Imperial => format!("{} mi", self.lang.num(m / 1609.344, 2)),
        }
    }
    fn ele(self, m: f64) -> String {
        match self.units {
            Units::Metric => format!("{m:.0} m"),
            Units::Imperial => format!("{:.0} ft", m * 3.28084),
        }
    }
    fn speed(self, v: f64) -> String {
        match self.units {
            Units::Metric => format!("{} {}", self.lang.num(v * 3.6, 1), self.lang.t("km/h", &[])),
            Units::Imperial => format!("{} mph", self.lang.num(v * 2.236936, 1)),
        }
    }
    fn pace(self, v: f64) -> String {
        if v < 0.05 {
            return "–".into();
        }
        let s = (self.units.split_len() / v).round() as i64;
        format!("{}:{:02} min/{}", s / 60, s % 60, if self.units == Units::Metric { "km" } else { "mi" })
    }
    fn vam(self, v: f64) -> String {
        match self.units {
            Units::Metric => format!("{v:.0} {}", self.lang.t("m/h", &[])),
            Units::Imperial => format!("{:.0} {}", v * 3.28084, self.lang.t("ft/h", &[])),
        }
    }
}

pub fn duration(s: f64) -> String {
    let s = s.round() as i64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

fn clock(t: f64, offset: i32, fmt: &str) -> String {
    chrono::DateTime::from_timestamp(t as i64 + offset as i64, 0).map_or("–".into(), |d| d.format(fmt).to_string())
}

fn fact(f: &Fact, u: Fmt) -> String {
    match f.unit {
        "duration" => duration(f.value),
        "distance" => u.dist(f.value),
        "elevation" => u.ele(f.value),
        "speed" => u.speed(f.value),
        "pace" => u.pace(f.value),
        "vam" => u.vam(f.value),
        "rise" if u.units == Units::Metric => format!("{:.0} m/km", f.value),
        "rise" => format!("{:.0} ft/mi", f.value * 5.28),
        "percent" => format!("{:.0} %", f.value),
        "deg_km" if u.units == Units::Imperial => format!("{:.0}°/mi", f.value * 1.609344),
        "deg_km" => format!("{:.0}°/km", f.value),
        _ => format!("{:.1}", f.value),
    }
}

/// The report for the terminal.
pub fn text(a: &Analysis, units: Units, lang: Lang) -> String {
    let u = Fmt { units, lang };
    let t = |k: &str| lang.t(k, &[]);
    let mut o = String::new();
    let s = &a.summary;
    let off = a.utc_offset;
    let on_foot = !a.activity.wheels();
    let _ = writeln!(o, "\n{}", a.name);
    let _ = writeln!(o, "{}", "=".repeat(a.name.chars().count()));
    let mut row = |k: &str, v: String| {
        let _ = writeln!(o, "  {:<28} {v}", t(k));
    };
    let auto = if a.activity == a.detection.activity {
        lang.t("{0} (detected, {1} % sure)", &[&a.activity_label, &lang.num(a.detection.confidence * 100.0, 0)])
    } else {
        lang.t("{0} (set by you, detected: {1})", &[&a.activity_label, &t(a.detection.activity.label())])
    };
    row("Activity", auto);
    for e in a.detection.evidence.iter().take(4) {
        row("", format!("{}: {}", t(e.toward.label()), e.text));
    }
    if let Some(w) = &a.detection.warning {
        row("Note", w.clone());
    }
    if let (Some(b), Some(e)) = (a.start, a.end) {
        row("Date", lang.t("{0} to {1}", &[&clock(b, off, "%Y-%m-%d %H:%M"), &clock(e, off, "%H:%M")]));
    }
    row("Distance", if s.is_loop { format!("{} ({})", u.dist(s.distance), t("Round trip")) } else { u.dist(s.distance) });
    if let (Some(e), Some(m)) = (s.elapsed, s.moving) {
        row("Moving time", duration(m));
        row("Total time", duration(e));
    }
    if let (Some(v), Some(e)) = (s.avg_speed, s.avg_speed_elapsed) {
        if on_foot {
            row("Pace", u.pace(v));
        }
        row("Average speed", u.speed(v));
        row("Average with stops", u.speed(e));
    }
    if let Some(v) = s.max_speed {
        row("Top speed", u.speed(v));
    }
    if let (Some(up), Some(dn), Some(lo), Some(hi)) = (s.ascent, s.descent, s.min_ele, s.max_ele) {
        row("Ascent", u.ele(up));
        row("Descent", u.ele(dn));
        row("Lowest and highest point", format!("{}, {}", u.ele(lo), u.ele(hi)));
    }
    if let (Some(x), Some(n)) = (s.max_grade, s.min_grade) {
        row(if units == Units::Metric { "Steepest 100 m" } else { "Steepest 330 ft" }, lang.t("{0} up, {1} down", &[&format!("{:.0} %", x * 100.0), &format!("{:.0} %", -n * 100.0)]));
    }
    if let Some(d) = &a.difficulty {
        row("Difficulty", d.label.clone());
    }
    if let Some(k) = a.kcal {
        row("Energy", format!("{k:.0} kcal"));
    }
    if let Some(p) = a.avg_power {
        row("Average power", format!("{p:.0} W"));
    }
    for f in &a.facts {
        row(&f.label, fact(f, u));
    }
    if let Some(h) = &a.heart {
        row("Heart rate", format!("{:.0} {}", h.stats.avg, t("bpm")));
    }
    if let Some(x) = &a.sun {
        row("Sunrise and sunset", format!("{}, {}", clock(x.sunrise, off, "%H:%M"), clock(x.sunset, off, "%H:%M")));
    }
    if let Some(x) = &a.surface {
        for s in x.surfaces.iter().filter(|s| s.distance > 0.0) {
            row(&s.label, format!("{} ({:.0} %)", u.dist(s.distance), 100.0 * s.distance / a.summary.distance));
        }
    }
    for (title, list) in [("Climbs", &a.climbs), ("Descents", &a.descents)] {
        if list.is_empty() {
            continue;
        }
        let _ = writeln!(o, "\n  {}\n  {:>10} {:>10} {:>8} {:>8} {:>8} {:>9} {:>4}", t(title), t("Start"), t("Length"), t(if title == "Climbs" { "Up" } else { "Down" }), t("Avg"), t("Max"), t("Time"), "");
        for c in list {
            let _ = writeln!(
                o,
                "  {:>10} {:>10} {:>8} {:>6} % {:>6} % {:>9} {:>4}",
                u.dist(c.from),
                u.dist(c.to - c.from),
                u.ele(c.height),
                lang.num(c.grade * 100.0, 1),
                lang.num(c.max_grade * 100.0, 1),
                c.moving.map_or("–".into(), duration),
                c.category.unwrap_or("")
            );
        }
    }
    if !a.stops.is_empty() {
        let _ = writeln!(o, "\n  {}", t("Stops"));
        for s in &a.stops {
            let _ = writeln!(o, "  {:>10} {} {:>9}", u.dist(s.at), clock(s.start, off, "%H:%M"), duration(s.duration));
        }
    }
    let _ = writeln!(o, "\n  {}\n  {:>10} {:>9} {:>13} {:>8} {:>8}", t("Splits"), "", t("Time"), t(if on_foot { "Pace" } else { "Speed" }), t("Up"), t("Down"));
    for s in &a.splits {
        let v = s.moving.filter(|m| *m > 0.0).map(|m| (s.to - s.from) / m);
        let v = v.map_or("–".into(), |v| if on_foot { u.pace(v) } else { u.speed(v) });
        let e = |x: Option<f64>| x.map_or("–".into(), |x| u.ele(x));
        let _ = writeln!(o, "  {:>10} {:>9} {:>13} {:>8} {:>8}", u.dist(s.to), s.moving.map_or("–".into(), duration), v, e(s.ascent), e(s.descent));
    }
    o
}

fn csv_field(s: &str) -> String {
    // A leading = + - @ would run as a formula in a spreadsheet.
    let s = if s.starts_with(['=', '+', '-', '@']) { format!("'{s}") } else { s.to_string() };
    if s.contains([',', '"', '\n', '\r', ';']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s }
}

/// One line per activity.
pub fn csv(list: &[Analysis]) -> String {
    let mut o = String::from(
        "file,name,activity,confidence,start_utc,distance_km,moving_h,elapsed_h,avg_kmh,max_kmh,ascent_m,descent_m,min_m,max_m,kcal,difficulty\n",
    );
    for a in list {
        let s = &a.summary;
        let n = |v: Option<f64>, k: f64, d: usize| v.map_or(String::new(), |v| format!("{:.d$}", v * k));
        let _ = writeln!(
            o,
            "{},{},{},{:.2},{},{:.3},{},{},{},{},{},{},{},{},{},{}",
            csv_field(&a.file),
            csv_field(&a.name),
            a.activity.label(),
            a.detection.confidence,
            a.start.map_or(String::new(), |t| clock(t, 0, "%Y-%m-%dT%H:%M:%SZ")),
            s.distance / 1000.0,
            n(s.moving, 1.0 / 3600.0, 3),
            n(s.elapsed, 1.0 / 3600.0, 3),
            n(s.avg_speed, 3.6, 2),
            n(s.max_speed, 3.6, 1),
            n(s.ascent, 1.0, 0),
            n(s.descent, 1.0, 0),
            n(s.min_ele, 1.0, 0),
            n(s.max_ele, 1.0, 0),
            n(a.kcal, 1.0, 0),
            a.difficulty.as_ref().map_or("", |d| LEVELS[d.level as usize - 1]),
        );
    }
    o
}

const INDEX: &str = include_str!("../ui/index.html");
pub const STYLE: &str = include_str!("../ui/style.css");
pub const SCRIPT: &str = include_str!("../ui/app.js");
pub const MAP_JS: &str = include_str!("../ui/vendor/maplibre-gl.js");
pub const MAP_CSS: &str = include_str!("../ui/vendor/maplibre-gl.css");
pub const CONTOUR_JS: &str = include_str!("../ui/vendor/maplibre-contour.min.js");

/// Letters such as ł and ś, which the main font file lacks.
pub const FONT_EXT: &[u8] = include_bytes!("../ui/vendor/overpass-ext.woff2");
pub const FONT: &[u8] = include_bytes!("../ui/vendor/overpass.woff2");

fn base64(data: &[u8]) -> String {
    const SET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            out.push(if i <= c.len() { SET[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
        }
    }
    out
}

pub fn index() -> &'static str {
    INDEX
}

/// One HTML file with program, styles and data inside. Only the map tiles
/// still come from the internet.
pub fn html(list: &[Analysis], units: Units, lang: Lang) -> Result<String, String> {
    let strings: serde_json::Value = serde_json::from_str(lang.json()).unwrap_or_default();
    let data = serde_json::json!({ "tracks": list, "units": units, "lang": lang, "strings": strings });
    // "<" may not appear literally: "</script>" would end the block early.
    let data = serde_json::to_string(&data).map_err(|e| e.to_string())?.replace('<', "\\u003c");
    let script = |s: &str| format!("<script>{}</script>", s.replace("</script", "<\\/script"));
    let embed = |f| format!("url(data:font/woff2;base64,{})", base64(f));
    let style = STYLE.replace("url(\"overpass.woff2\")", &embed(FONT)).replace("url(\"overpass-ext.woff2\")", &embed(FONT_EXT));
    let mut page = INDEX.to_string();
    for (from, to) in [
        ("<link rel=\"stylesheet\" href=\"maplibre-gl.css\">", format!("<style>{MAP_CSS}</style>")),
        ("<link rel=\"stylesheet\" href=\"style.css\">", format!("<style>{style}</style>")),
        ("<script src=\"maplibre-gl.js\"></script>", script(MAP_JS)),
        ("<script src=\"maplibre-contour.min.js\"></script>", script(CONTOUR_JS)),
        ("<script src=\"app.js\"></script>", format!("<script>window.GPX_DATA={data}</script>{}", script(SCRIPT))),
    ] {
        if !page.contains(from) {
            return Err(format!("page template lost its marker {from}"));
        }
        page = page.replacen(from, &to, 1);
    }
    Ok(page)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_padding() {
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"M"), "TQ==");
    }

    #[test]
    fn csv_is_safe_for_spreadsheets() {
        assert_eq!(csv_field("=1+1"), "'=1+1");
        assert_eq!(csv_field("a,\"b\""), "\"a,\"\"b\"\"\"");
    }
}
