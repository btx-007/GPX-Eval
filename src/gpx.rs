//! GPX reading: tracks, routes, waypoints and the common sensor extensions.

use chrono::{DateTime, NaiveDateTime};
use roxmltree::{Document, Node};
use serde::Serialize;

#[derive(Clone, Debug, Default)]
pub struct Point {
    pub lat: f64,
    pub lon: f64,
    pub ele: Option<f64>,
    /// Seconds since 1970, UTC.
    pub time: Option<f64>,
    pub hr: Option<f64>,
    pub cad: Option<f64>,
    pub temp: Option<f64>,
    pub power: Option<f64>,
    /// Index of the track segment the point belongs to.
    pub seg: u32,
}

#[derive(Clone, Debug, Serialize)]
pub struct Waypoint {
    pub lat: f64,
    pub lon: f64,
    pub ele: Option<f64>,
    pub name: String,
}

#[derive(Clone, Debug, Default)]
pub struct Track {
    pub name: String,
    /// `<type>` element, if the recording device wrote one.
    pub kind: Option<String>,
    pub creator: Option<String>,
    pub points: Vec<Point>,
    pub waypoints: Vec<Waypoint>,
    /// Number of points dropped because their coordinates were unusable.
    pub invalid: usize,
}

fn child_text(n: Node, name: &str) -> Option<String> {
    n.children()
        .find(|c| c.is_element() && c.tag_name().name() == name)
        .and_then(|c| c.text())
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
}

fn parse_time(s: &str) -> Option<f64> {
    if let Ok(t) = DateTime::parse_from_rfc3339(s) {
        return Some(t.timestamp_millis() as f64 / 1000.0);
    }
    // Some exporters leave out the time zone. GPX says UTC, so assume that.
    ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%d %H:%M:%S%.f"]
        .iter()
        .find_map(|f| NaiveDateTime::parse_from_str(s, f).ok())
        .map(|t| t.and_utc().timestamp_millis() as f64 / 1000.0)
}

fn num(s: Option<&str>) -> Option<f64> {
    s.and_then(|t| t.trim().parse::<f64>().ok()).filter(|v| v.is_finite())
}

fn parse_point(n: Node, seg: u32) -> Option<Point> {
    let lat = num(n.attribute("lat"))?;
    let lon = num(n.attribute("lon"))?;
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) || (lat == 0.0 && lon == 0.0) {
        return None;
    }
    let mut p = Point { lat, lon, seg, ..Default::default() };
    for c in n.children().filter(|c| c.is_element()) {
        match c.tag_name().name() {
            "ele" => p.ele = num(c.text()).filter(|e| (-500.0..=9000.0).contains(e)),
            "time" => p.time = c.text().and_then(|t| parse_time(t.trim())),
            "extensions" => {
                // Garmin, Strava, Wahoo and friends nest these differently but
                // agree on the local element names.
                for e in c.descendants().filter(|e| e.is_element()) {
                    let v = num(e.text());
                    match e.tag_name().name().to_ascii_lowercase().as_str() {
                        "hr" | "heartrate" => p.hr = v.filter(|x| (25.0..=250.0).contains(x)),
                        "cad" | "cadence" | "runcadence" => p.cad = v.filter(|x| (0.0..=250.0).contains(x)),
                        "atemp" | "temp" | "temperature" => p.temp = v.filter(|x| (-50.0..=70.0).contains(x)),
                        "power" | "watts" | "powerinwatts" => p.power = v.filter(|x| (0.0..=3000.0).contains(x)),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    Some(p)
}

/// Parses one GPX file. All `<trk>` elements are joined into one activity;
/// `<rte>` is used only when the file holds no track.
pub fn parse(xml: &str, fallback_name: &str) -> Result<Track, String> {
    let xml = xml.trim_start_matches('\u{feff}').trim_start();
    let doc = Document::parse(xml).map_err(|e| format!("not a readable GPX file: {e}"))?;
    let root = doc.root_element();
    if !root.tag_name().name().eq_ignore_ascii_case("gpx") {
        return Err(format!("not a GPX file (root element is <{}>)", root.tag_name().name()));
    }
    let mut t = Track { creator: root.attribute("creator").map(str::to_string), ..Default::default() };
    let elems = |name: &'static str| root.children().filter(move |c| c.is_element() && c.tag_name().name() == name);
    let mut name = None;
    let mut seg = 0u32;
    for trk in elems("trk") {
        name = name.or_else(|| child_text(trk, "name"));
        t.kind = t.kind.take().or_else(|| child_text(trk, "type"));
        for s in trk.children().filter(|c| c.tag_name().name() == "trkseg") {
            for p in s.children().filter(|c| c.tag_name().name() == "trkpt") {
                match parse_point(p, seg) {
                    Some(p) => t.points.push(p),
                    None => t.invalid += 1,
                }
            }
            seg += 1;
        }
    }
    if t.points.is_empty() {
        for rte in elems("rte") {
            name = name.or_else(|| child_text(rte, "name"));
            t.kind = t.kind.take().or_else(|| child_text(rte, "type"));
            for p in rte.children().filter(|c| c.tag_name().name() == "rtept") {
                match parse_point(p, seg) {
                    Some(p) => t.points.push(p),
                    None => t.invalid += 1,
                }
            }
            seg += 1;
        }
    }
    for w in elems("wpt") {
        if let Some(p) = parse_point(w, 0) {
            t.waypoints.push(Waypoint {
                lat: p.lat,
                lon: p.lon,
                ele: p.ele,
                name: child_text(w, "name").unwrap_or_else(|| "Waypoint".into()),
            });
        }
    }
    if t.points.len() < 2 {
        return Err("the file holds no track or route with at least two points".into());
    }
    t.name = name
        .or_else(|| elems("metadata").next().and_then(|m| child_text(m, "name")))
        .unwrap_or_else(|| fallback_name.to_string());
    Ok(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_sensors_and_skips_bad_points() {
        let t = parse(
            r#"<?xml version="1.0"?><gpx xmlns="http://www.topografix.com/GPX/1/1" xmlns:x="urn:x" creator="c">
            <trk><name>A &amp; B</name><type>hiking</type><trkseg>
            <trkpt lat="47" lon="11"><ele>600</ele><time>2026-07-04T08:00:00+02:00</time>
              <extensions><x:TrackPointExtension><x:hr>120</x:hr><x:cad>80</x:cad></x:TrackPointExtension></extensions></trkpt>
            <trkpt lat="147" lon="11"/><trkpt lat="47.1" lon="11"><time>2026-07-04T06:00:10Z</time></trkpt>
            </trkseg></trk></gpx>"#,
            "file",
        )
        .unwrap();
        assert_eq!((t.name.as_str(), t.points.len(), t.invalid), ("A & B", 2, 1));
        assert_eq!((t.points[0].hr, t.points[0].cad), (Some(120.0), Some(80.0)));
        assert_eq!(t.points[1].time.unwrap() - t.points[0].time.unwrap(), 10.0);
    }

    #[test]
    fn refuses_other_files() {
        assert!(parse("<kml/>", "x").is_err());
        assert!(parse("hello", "x").is_err());
        assert!(parse("<gpx/>", "x").is_err());
    }
}
