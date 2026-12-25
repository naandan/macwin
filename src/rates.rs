//! "100 usd to idr" in Search. Rates come from open.er-api.com, once every 12 hours at most and
//! only after a currency was typed. The amount stays here.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
struct State {
    /// For one US dollar.
    rates: HashMap<String, f64>,
    asked: Option<Instant>,
}

#[derive(Clone, Default)]
pub struct Rates(Arc<Mutex<State>>);

const CODES: &str = "AED ARS AUD BDT BGN BHD BND BRL CAD CHF CLP CNY COP CZK DKK EGP EUR GBP HKD HUF IDR ILS INR ISK JOD JPY KES KHR KRW KWD KZT LAK LKR MAD MMK MOP MXN MYR NGN NOK NPR NZD OMR PEN PHP PKR PLN QAR RON RSD RUB SAR SEK SGD THB TRY TWD UAH USD VND ZAR";
const WORDS: [(&str, &str); 21] = [
    ("$", "USD"), ("€", "EUR"), ("£", "GBP"), ("¥", "JPY"), ("₩", "KRW"), ("₹", "INR"), ("rp", "IDR"), ("rm", "MYR"),
    ("dollar", "USD"), ("dollars", "USD"), ("dolar", "USD"), ("rupiah", "IDR"), ("euro", "EUR"), ("euros", "EUR"), ("yen", "JPY"),
    ("ringgit", "MYR"), ("riyal", "SAR"), ("pound", "GBP"), ("pounds", "GBP"), ("won", "KRW"), ("baht", "THB"),
];

/// "1.500.000", "1,500.50", "0,5" ...
fn amount(t: &str) -> Option<f64> {
    let seps: Vec<(usize, char)> = t.char_indices().filter(|c| !c.1.is_ascii_digit()).collect();
    let plain = |t: &str| t.replace([',', '.'], "");
    let v = match seps.last() {
        None => t.to_string(),
        Some(&(i, c)) => {
            let after = t.len() - i - 1;
            let same = seps.iter().filter(|s| s.1 == c).count();
            // Three digits after it: thousands, unless the other sign already was.
            let thousands = same > 1 || (after == 3 && seps.len() == same && !t.starts_with('0'));
            if thousands { plain(t) } else { format!("{}.{}", plain(&t[..i]), &t[i + 1..]) }
        }
    };
    v.parse().ok()
}

/// Amount, currency, and the currency wanted if one is named.
fn parse(q: &str) -> Option<(f64, String, Option<String>)> {
    let q = q.trim().trim_end_matches('=').to_lowercase();
    let kind = |c: char| if c.is_ascii_digit() || c == ',' || c == '.' { 0 } else if c.is_alphabetic() { 1 } else if c.is_whitespace() { 2 } else { 3 };
    let mut words: Vec<(u8, String)> = Vec::new();
    let mut last = 9;
    for c in q.chars() {
        let k = kind(c);
        if k == last && k < 2 {
            words.last_mut()?.1.push(c);
        } else if k != 2 {
            words.push((k, c.to_string()));
        }
        last = k;
    }
    let (mut n, mut cur) = (None, Vec::new());
    for (k, w) in words {
        if k == 0 {
            // "Rp." and a lone dot are not amounts.
            if w.chars().any(|c| c.is_ascii_digit()) && n.replace(amount(&w)?).is_some() {
                return None;
            }
            continue;
        }
        let times = match w.as_str() {
            "rb" | "ribu" | "k" => 1e3,
            "jt" | "juta" => 1e6,
            _ => 0.0,
        };
        let code = WORDS.iter().find(|x| x.0 == w).map(|x| x.1.to_string()).or_else(|| CODES.split(' ').find(|c| c.eq_ignore_ascii_case(&w)).map(|c| c.into()));
        match code {
            Some(c) => cur.push(c),
            None if times > 0.0 => n = Some(n? * times),
            None if matches!(w.as_str(), "to" | "in" | "ke" | "=") => {}
            None => return None,
        }
    }
    let mut cur = cur.into_iter();
    let r = (n?, cur.next()?, cur.next());
    cur.next().is_none().then_some(r)
}

/// "1,635,000" or "12.35".
fn pretty(v: f64) -> String {
    let s = if v.abs() >= 1000.0 { format!("{v:.0}") } else if v.abs() >= 0.1 { format!("{v:.2}") } else { format!("{v:.6}") };
    let (int, frac) = s.split_once('.').map_or((s.as_str(), ""), |x| x);
    let mut o = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            o.push(',');
        }
        o.push(c);
    }
    if frac.is_empty() { o } else { format!("{o}.{frac}") }
}

pub struct Answer {
    pub text: String,
    pub copy: String,
    pub note: String,
}

impl Rates {
    /// Changes when the rates arrive.
    pub fn ready(&self) -> bool {
        !self.0.lock().unwrap().rates.is_empty()
    }

    /// `home`: the currency of this PC, used when no target is named.
    pub fn answer(&self, q: &str, home: &str) -> Option<Answer> {
        let (n, from, to) = parse(q)?;
        let to = to.unwrap_or_else(|| if from == home { if home == "USD" { "EUR" } else { "USD" }.into() } else { home.to_string() });
        self.fetch();
        let s = self.0.lock().unwrap();
        let k = s.rates.get(&to)? / s.rates.get(&from)?;
        let v = n * k;
        Some(Answer { text: format!("{} {to}", pretty(v)), copy: if v >= 0.1 { format!("{v:.2}") } else { format!("{v:.6}") }, note: format!("1 {from} = {} {to}", pretty(k)) })
    }

    fn fetch(&self) {
        let mut s = self.0.lock().unwrap();
        let wait = Duration::from_secs(if s.rates.is_empty() { 20 } else { 12 * 3600 });
        if s.asked.is_some_and(|t| t.elapsed() < wait) {
            return;
        }
        s.asked = Some(Instant::now());
        let me = self.0.clone();
        std::thread::spawn(move || {
            let r = crate::http::get("open.er-api.com", "/v6/latest/USD").ok().and_then(|t| read(&t));
            if let Some(r) = r {
                me.lock().unwrap().rates = r;
            }
        });
    }

    #[cfg(any(test, debug_assertions))]
    pub fn sample() -> Rates {
        let rates = [("USD", 1.0), ("IDR", 16_350.0), ("EUR", 0.85)].map(|(c, v)| (c.to_string(), v)).into_iter().collect();
        Rates(Arc::new(Mutex::new(State { rates, asked: Some(Instant::now()) })))
    }
}

fn read(t: &str) -> Option<HashMap<String, f64>> {
    let v: serde_json::Value = serde_json::from_str(t).ok()?;
    let r: HashMap<String, f64> = v["rates"].as_object()?.iter().filter_map(|(k, v)| Some((k.clone(), v.as_f64().filter(|v| *v > 0.0)?))).collect();
    (!r.is_empty()).then_some(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_and_currencies() {
        let p = |q: &str| parse(q).map(|(n, a, b)| format!("{n} {a} {}", b.unwrap_or_default()));
        for (q, r) in [
            ("100 usd to idr", "100 USD IDR"),
            ("$20", "20 USD "),
            ("Rp 1.500.000 ke usd", "1500000 IDR USD"),
            ("rp. 50.000", "50000 IDR "),
            ("1,5 jt rupiah", "1500000 IDR "),
            ("2k eur in usd", "2000 EUR USD"),
            ("1,234.50 usd", "1234.5 USD "),
            ("0.125 usd", "0.125 USD "),
        ] {
            assert_eq!(p(q).as_deref(), Some(r), "{q}");
        }
        for q in ["usd", "100", "100 apples", "usd to idr", "10 usd 20 idr", "2+3", "win 11", "k 5"] {
            assert_eq!(p(q), None, "{q}");
        }
        let a = Rates::sample().answer("100 usd", "IDR").unwrap();
        assert_eq!((a.text.as_str(), a.copy.as_str(), a.note.as_str()), ("1,635,000 IDR", "1635000.00", "1 USD = 16,350 IDR"));
        assert_eq!(Rates::sample().answer("16350 idr", "IDR").unwrap().text, "1.00 USD");
        assert_eq!(read(r#"{"rates":{"USD":1,"IDR":16350.5}}"#).unwrap()["IDR"], 16350.5);
    }
}
