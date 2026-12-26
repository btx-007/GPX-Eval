//! Small geometry helpers.

pub const EARTH_R: f64 = 6_371_008.8;

/// Great-circle distance in metres.
pub fn haversine(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (la, lb) = (a.0.to_radians(), b.0.to_radians());
    let dlat = lb - la;
    let dlon = (b.1 - a.1).to_radians();
    let h = (dlat / 2.0).sin().powi(2) + la.cos() * lb.cos() * (dlon / 2.0).sin().powi(2);
    2.0 * EARTH_R * h.sqrt().min(1.0).asin()
}

/// Local flat projection (metres) around a reference point. Good to well
/// under 1 % for anything the size of a day trip.
#[derive(Clone, Copy)]
pub struct Plane {
    lat0: f64,
    lon0: f64,
    kx: f64,
    ky: f64,
}

impl Plane {
    pub fn new(lat0: f64, lon0: f64) -> Self {
        let ky = EARTH_R.to_radians();
        Plane { lat0, lon0, kx: ky * lat0.to_radians().cos(), ky }
    }
    pub fn xy(&self, lat: f64, lon: f64) -> (f64, f64) {
        ((lon - self.lon0) * self.kx, (lat - self.lat0) * self.ky)
    }
}

/// Smallest absolute difference between two headings in degrees (0..180).
pub fn angle_diff(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(360.0);
    if d > 180.0 { 360.0 - d } else { d }
}

/// Linear interpolation of `ys` over the non-decreasing `xs`.
/// `hint` lets a caller that walks forward avoid searching from the start.
pub fn interp(xs: &[f64], ys: &[f64], x: f64, hint: &mut usize) -> f64 {
    let n = xs.len();
    if n == 0 {
        return 0.0;
    }
    if x <= xs[0] {
        *hint = 0;
        return ys[0];
    }
    if x >= xs[n - 1] {
        return ys[n - 1];
    }
    let mut i = (*hint).min(n - 2);
    if xs[i] > x {
        i = xs.partition_point(|v| *v <= x).saturating_sub(1);
    }
    while i + 1 < n - 1 && xs[i + 1] < x {
        i += 1;
    }
    *hint = i;
    let w = xs[i + 1] - xs[i];
    if w <= 0.0 { ys[i + 1] } else { ys[i] + (ys[i + 1] - ys[i]) * (x - xs[i]) / w }
}

/// Weighted quantile; `v` holds (value, weight) pairs.
pub fn wquantile(v: &mut [(f64, f64)], q: f64) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    let total: f64 = v.iter().map(|x| x.1).sum();
    let mut c = 0.0;
    for (val, w) in v.iter() {
        c += w;
        if c >= q * total {
            return *val;
        }
    }
    v[v.len() - 1].0
}
