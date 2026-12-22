//! Personalised vocabulary: speech recognition often misspells proper names
//! ("Stayzy" -> "Stazy", "Stacy"). Names the user registered (project
//! aliases, vocabulary preference) and app names are matched with a small
//! edit distance plus a sound-alike key. Used only to resolve command slots
//! (which project, which app); literal text is never changed.

/// Levenshtein distance over Unicode scalar values.
pub fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.is_empty() {
        return b.len();
    }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0; b.len() + 1];
    for i in 1..=a.len() {
        cur[0] = i;
        for j in 1..=b.len() {
            let sub = prev[j - 1] + usize::from(a[i - 1] != b[j - 1]);
            cur[j] = sub.min(prev[j] + 1).min(cur[j - 1] + 1);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

/// Rough English sound-alike key: lower case letters, vowels and y/h/w
/// dropped after the first letter, doubled letters collapsed, common
/// spelling pairs merged (ph/f, ck/k, z/s, c/k).
pub fn sound_key(s: &str) -> String {
    let lower: String = s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
    // Tamil script does not separate voiced and unvoiced stops (ட = t/d,
    // ப = p/b, க = k/g), so names heard in Tamil compare on unvoiced forms.
    let lower = lower.replace("ph", "f").replace("ck", "k").replace('z', "s").replace('c', "k").replace('q', "k").replace('d', "t").replace('b', "p").replace('g', "k");
    let mut out = String::new();
    let mut last = '\0';
    for (i, ch) in lower.chars().enumerate() {
        let keep = i == 0 || !matches!(ch, 'a' | 'e' | 'i' | 'o' | 'u' | 'y' | 'h' | 'w');
        if keep && ch != last {
            out.push(ch);
        }
        last = ch;
    }
    out
}

/// Best registered name for a heard word or phrase, if close enough.
pub fn best_match<'a>(heard: &str, names: &'a [String]) -> Option<&'a String> {
    let h = heard.trim().to_lowercase();
    if h.is_empty() {
        return None;
    }
    if let Some(n) = names.iter().find(|n| n.to_lowercase() == h) {
        return Some(n);
    }
    let hk = sound_key(&h);
    let mut best: Option<(usize, &String)> = None;
    for n in names {
        let nl = n.to_lowercase();
        let d = distance(&h, &nl);
        let len = nl.chars().count();
        let limit = match len {
            0..=4 => 0,
            5..=7 => 1,
            _ => 2,
        };
        let sound = !hk.is_empty() && sound_key(&nl) == hk && len >= 5;
        if d <= limit || sound {
            let score = if sound { d.min(1) } else { d };
            if best.map(|(b, _)| score < b).unwrap_or(true) {
                best = Some((score, n));
            }
        }
    }
    best.map(|(_, n)| n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distances() {
        assert_eq!(distance("stayzy", "stazy"), 1);
        assert_eq!(distance("", "abc"), 3);
        assert_eq!(distance("kitten", "sitting"), 3);
    }

    #[test]
    fn project_names_from_mishearings() {
        let names = vec!["Stayzy".to_string(), "Billing".to_string(), "ZENO".to_string()];
        assert_eq!(best_match("Stazy", &names).map(|s| s.as_str()), Some("Stayzy"));
        assert_eq!(best_match("stasy", &names).map(|s| s.as_str()), Some("Stayzy"));
        assert_eq!(best_match("billing", &names).map(|s| s.as_str()), Some("Billing"));
        assert_eq!(best_match("Xeno", &names), None, "short names need an exact match");
        assert_eq!(best_match("weather", &names), None);
    }
}
