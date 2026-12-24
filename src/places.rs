//! Places for the global location: every kecamatan and kota/kabupaten of Indonesia plus some
//! world cities. Bundled, so searching works offline and nothing typed leaves the PC.
//!
//! assets/data/kecamatan.txt: "=Province", "+City;lat;lon", "District;lat;lon". The points are
//! the median of the villages in the `geografis` data set (MIT, https://github.com/drizki/geografis).

use std::sync::OnceLock;

use crate::config::{LocationCfg, CITIES};

pub struct Place {
    pub name: &'static str,
    pub region: String,
    pub lat: f64,
    pub lon: f64,
    pub district: bool,
    /// Lower-case name and region to search in.
    name_lc: String,
    all_lc: String,
}

impl Place {
    fn new(name: &'static str, region: String, lat: f64, lon: f64, district: bool) -> Place {
        let name_lc = name.to_lowercase();
        let all_lc = format!("{name_lc} {}", region.to_lowercase().replace(',', ""));
        Place { name, region, lat, lon, district, name_lc, all_lc }
    }

    pub fn location(&self) -> LocationCfg {
        LocationCfg { city: self.name.into(), region: self.region.clone(), latitude: self.lat, longitude: self.lon }
    }
}

pub fn all() -> &'static [Place] {
    static ALL: OnceLock<Vec<Place>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut v = Vec::with_capacity(8000);
        let (mut province, mut city) = ("", "");
        for l in include_str!("../assets/data/kecamatan.txt").lines() {
            if let Some(p) = l.strip_prefix('=') {
                province = p;
                continue;
            }
            let mut f = l.split(';');
            let (Some(n), Some(Ok(la)), Some(Ok(lo))) = (f.next(), f.next().map(str::parse), f.next().map(str::parse)) else { continue };
            match n.strip_prefix('+') {
                Some(c) => {
                    city = c;
                    v.push(Place::new(c, province.into(), la, lo, false));
                }
                None => v.push(Place::new(n, format!("{city}, {province}"), la, lo, true)),
            }
        }
        // Indonesian cities are covered above.
        v.extend(CITIES[16..].iter().map(|c| Place::new(c.0, "World city".into(), c.1, c.2, false)));
        v
    })
}

/// Every word must occur; names that start with the query come first, cities before districts.
pub fn search(query: &str, limit: usize) -> Vec<&'static Place> {
    let q = query.trim().to_lowercase();
    let words: Vec<&str> = q.split([' ', ',']).filter(|w| !w.is_empty() && *w != "kecamatan" && *w != "kec.").collect();
    if words.is_empty() {
        return vec![];
    }
    let first = words[0];
    let mut hits: Vec<(u32, &Place)> = all()
        .iter()
        .filter(|p| words.iter().all(|w| p.all_lc.contains(w)))
        .map(|p| {
            let bare = p.name_lc.trim_start_matches("kota ").trim_start_matches("kab. ");
            let rank = if p.name_lc == q || bare == q {
                0
            } else if p.name_lc.starts_with(&q) || bare.starts_with(&q) {
                2
            } else if p.name_lc.starts_with(first) || bare.starts_with(first) {
                4
            } else if p.name_lc.split(' ').any(|w| w.starts_with(first)) {
                6
            } else {
                8
            };
            (rank + p.district as u32, p)
        })
        .collect();
    hits.sort_by(|a, b| (a.0, a.1.name).cmp(&(b.0, b.1.name)));
    hits.into_iter().take(limit).map(|h| h.1).collect()
}

pub fn distance_km(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dy, dx) = (a.0 - b.0, (a.1 - b.1) * a.0.to_radians().cos());
    dy.hypot(dx) * 111.2
}

/// The kecamatan (or city) a position belongs to.
pub fn nearest(lat: f64, lon: f64) -> Option<&'static Place> {
    all()
        .iter()
        .filter(|p| p.district || p.region == "World city")
        .map(|p| (distance_km((lat, lon), (p.lat, p.lon)), p))
        .filter(|(d, _)| *d < 60.0)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, p)| p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_is_complete() {
        let n = all().iter().filter(|p| p.district).count();
        assert!(n > 7000, "{n}");
        assert!(all().iter().filter(|p| p.district).all(|p| (-11.5..6.5).contains(&p.lat) && (94.5..141.5).contains(&p.lon)));
    }

    #[test]
    fn finds_districts_and_cities() {
        let r = search("coblong", 5);
        assert_eq!((r[0].name, r[0].region.as_str()), ("Coblong", "Kota Bandung, Jawa Barat"));
        assert_eq!(search("bandung", 5)[0].region, "Jawa Barat");
        assert!(search("kecamatan tebet jakarta", 5)[0].name == "Tebet");
        assert_eq!(search("tokyo", 5)[0].name, "Tokyo");
        assert!(search("  ", 5).is_empty());
    }

    #[test]
    fn nearest_district() {
        // Gedung Sate, Bandung
        assert_eq!(nearest(-6.9025, 107.6188).unwrap().region, "Kota Bandung, Jawa Barat");
        assert!(nearest(0.0, 0.0).is_none());
    }
}
