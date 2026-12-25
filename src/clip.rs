//! Clipboard history: the last texts you copied, in memory only. Search finds them.

use windows::core::*;
use windows::Win32::System::DataExchange::*;

const KEEP: usize = 40;
const LONGEST: usize = 20_000;

/// Password managers mark what they copy; that never gets in here.
fn private() -> bool {
    unsafe {
        let has = |name: PCWSTR| IsClipboardFormatAvailable(RegisterClipboardFormatW(name)).is_ok();
        // The last one says 0 or 1; hardly anyone sets it to 1, so take it as a no.
        has(w!("ExcludeClipboardContentFromMonitorProcessing")) || has(w!("Clipboard Viewer Ignore")) || has(w!("CanIncludeInClipboardHistory"))
    }
}

/// Take in what has just been copied. False: the clipboard was busy, try again.
pub fn add(list: &mut Vec<String>) -> bool {
    if private() || unsafe { IsClipboardFormatAvailable(13) }.is_err() {
        return true;
    }
    match crate::util::clipboard_text() {
        Some(t) => {
            push(list, t);
            true
        }
        None => false,
    }
}

fn push(list: &mut Vec<String>, t: String) {
    if t.trim().is_empty() || t.len() > LONGEST {
        return;
    }
    list.retain(|x| *x != t);
    list.insert(0, t);
    list.truncate(KEEP);
}

/// "clip" and "clipboard" list everything; words after it narrow the list down.
pub fn query(q: &str) -> Option<&str> {
    let (first, rest) = q.split_once(' ').unwrap_or((q, ""));
    ["clip", "clipboard", "salinan"].iter().any(|w| first.eq_ignore_ascii_case(w)).then(|| rest.trim())
}

/// One line of it for the list.
pub fn line(t: &str) -> String {
    t.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(160).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_first_without_repeats() {
        let mut l = Vec::new();
        ["a", "b", "a", "  "].iter().for_each(|t| push(&mut l, t.to_string()));
        assert_eq!(l, ["a", "b"]);
        (0..100).for_each(|i| push(&mut l, i.to_string()));
        assert_eq!((l.len(), l[0].as_str()), (KEEP, "99"));
        assert_eq!((query("clip"), query("Clipboard foo bar"), query("clipchamp"), query("")), (Some(""), Some("foo bar"), None, None));
        assert_eq!(line("  a\r\n\tb "), "a b");
    }
}
