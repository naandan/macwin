//! Islamic prayer times from the global location, computed locally (no network).
//! Angles follow the Indonesian Ministry of Religious Affairs: Fajr 20°, Isha 18°, Asr with
//! shadow factor 1, and 2 minutes of safety margin (ihtiyath).

pub const NAMES: [&str; 5] = ["Fajr", "Dhuhr", "Asr", "Maghrib", "Isha"];

fn day_number(y: i32, m: i32, d: i32) -> f64 {
    let (y, m) = if m <= 2 { (y - 1, m + 12) } else { (y, m) };
    let a = (y as f64 / 100.0).floor();
    let b = 2.0 - a + (a / 4.0).floor();
    (365.25 * (y as f64 + 4716.0)).floor() + (30.6001 * (m as f64 + 1.0)).floor() + d as f64 + b - 1524.5 - 2451545.0
}

/// (declination in radians, equation of time in hours)
fn sun(days: f64) -> (f64, f64) {
    let g = (357.529 + 0.98560028 * days).to_radians();
    let q = 280.459 + 0.98564736 * days;
    let l = (q + 1.915 * g.sin() + 0.020 * (2.0 * g).sin()).to_radians();
    let e = (23.439 - 0.00000036 * days).to_radians();
    let ra = (e.cos() * l.sin()).atan2(l.cos()).to_degrees() / 15.0;
    let eqt = q / 15.0 - ra;
    ((e.sin() * l.sin()).asin(), eqt - 24.0 * (eqt / 24.0).round())
}

/// Minutes after local midnight for Fajr, Dhuhr, Asr, Maghrib and Isha.
/// `tz` = UTC offset in hours. None where the sun never reaches the needed angle.
pub fn times(y: i32, m: i32, d: i32, lat: f64, lon: f64, tz: f64) -> [Option<u16>; 5] {
    let (decl, eqt) = sun(day_number(y, m, d) + 0.5 - tz / 24.0);
    let noon = 12.0 + tz - lon / 15.0 - eqt;
    let phi = lat.to_radians();
    // Hours between noon and the sun standing at altitude `alt` (radians).
    let hours = |alt: f64| {
        let c = (alt.sin() - phi.sin() * decl.sin()) / (phi.cos() * decl.cos());
        (c.abs() <= 1.0).then(|| c.acos().to_degrees() / 15.0)
    };
    let asr_alt = (1.0 / (1.0 + (phi - decl).abs().tan())).atan();
    let out = |h: Option<f64>| h.map(|h| ((h * 60.0).ceil() as i32 + 2).rem_euclid(1440) as u16);
    [
        out(hours((-20f64).to_radians()).map(|h| noon - h)),
        out(Some(noon)),
        out(hours(asr_alt).map(|h| noon + h)),
        out(hours((-0.833f64).to_radians()).map(|h| noon + h)),
        out(hours((-18f64).to_radians()).map(|h| noon + h)),
    ]
}

/// Today's times at the global location, the minute of the day there, and the next prayer.
pub fn today(env: &crate::Env) -> ([Option<u16>; 5], u16, usize) {
    let c = &env.clock;
    let l = &env.cfg.location;
    // The weather service knows the location's time zone; until it answers use
    // the PC's, or the one implied by the longitude if the PC is clearly somewhere else.
    let here = crate::util::utc_offset();
    let solar = (l.longitude / 15.0).round();
    let guess = if (here - solar).abs() <= 3.0 { here } else { solar };
    let tz = env.sys.weather.as_ref().map_or(guess, |w| w.utc_offset);
    let t = times(c.year as i32, c.month as i32, c.day as i32, l.latitude, l.longitude, tz);
    let now = ((c.h * 60 + c.m) as i32 + ((tz - here) * 60.0).round() as i32).rem_euclid(1440) as u16;
    (t, now, next(&t, now))
}

/// "18:02" or "6:02 PM".
pub fn clock_text(m: u16, h24: bool) -> String {
    if h24 {
        return format!("{:02}:{:02}", m / 60, m % 60);
    }
    format!("{}:{:02} {}", if m / 60 % 12 == 0 { 12 } else { m / 60 % 12 }, m % 60, if m < 720 { "AM" } else { "PM" })
}

/// Minutes until `t`, today or tomorrow.
pub fn until(t: u16, now: u16) -> u16 {
    (t + 1440 - now) % 1440
}

pub fn left_text(min: u16) -> String {
    match (min / 60, min % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// Index of the next prayer after `now` (minutes); wraps to Fajr.
pub fn next(t: &[Option<u16>; 5], now: u16) -> usize {
    t.iter().position(|x| x.is_some_and(|x| x > now)).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equinox_on_the_equator_is_symmetric() {
        // Sun overhead: noon near 12:00 + eqt (~7 min in March), sunset ~6 h later.
        let t = times(2026, 3, 20, 0.0, 0.0, 0.0).map(|x| x.unwrap() as i32);
        assert!((t[1] - 729).abs() <= 2, "dhuhr {}", t[1]);
        assert!((t[3] - t[1] - 363).abs() <= 2, "maghrib {}", t[3]);
        // Asr when the shadow equals the height: sun at 45°, 3 h after noon.
        assert!((t[2] - t[1] - 180).abs() <= 2, "asr {}", t[2]);
    }

    #[test]
    fn jakarta_order_and_range() {
        for m in 1..=12 {
            let t = times(2026, m, 15, -6.2088, 106.8456, 7.0).map(|x| x.unwrap());
            assert!(t.windows(2).all(|w| w[0] < w[1]), "{t:?}");
            assert!((240..=290).contains(&t[0]) && (690..=730).contains(&t[1]) && (1055..=1105).contains(&t[3]), "{t:?}");
        }
    }

    #[test]
    fn polar_summer_has_no_fajr() {
        assert_eq!(times(2026, 6, 21, 70.0, 20.0, 2.0)[0], None);
    }

    #[test]
    fn next_wraps() {
        let t = [Some(270), Some(710), Some(910), Some(1080), Some(1155)];
        assert_eq!(next(&t, 0), 0);
        assert_eq!(next(&t, 710), 2);
        assert_eq!(next(&t, 1200), 0);
    }
}
