//! Clipboard reading policy (SOP p. 6: "Read the text I just copied." Read
//! once on request after checking sensitivity; do not retain the clipboard).
//!
//! The text is read once, turned into one reply and dropped. It never enters
//! step evidence, task history or logs. Content that looks secret is not
//! read aloud or shown; ZENO says what kind of content it is and its length.

/// What the adapter found on the clipboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Clip {
    /// No text format (empty, image, files).
    NoText,
    /// The copying app asked clipboard monitors to ignore it (password
    /// managers set `ExcludeClipboardContentFromMonitorProcessing` or
    /// `CanIncludeInClipboardHistory` = 0). Its text is never read.
    MarkedPrivate,
    Text(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Secret {
    PrivateKey,
    OneTimeCode,
    CardNumber,
    AccessKey,
    PasswordLike,
}

impl Secret {
    fn what(&self) -> &'static str {
        match self {
            Secret::PrivateKey => "a private key",
            Secret::OneTimeCode => "a one-time code",
            Secret::CardNumber => "a card number",
            Secret::AccessKey => "an access key or token",
            Secret::PasswordLike => "a password",
        }
    }
}

fn luhn(digits: &[u32]) -> bool {
    let mut sum = 0;
    for (i, d) in digits.iter().rev().enumerate() {
        let mut v = *d;
        if i % 2 == 1 {
            v *= 2;
            if v > 9 {
                v -= 9;
            }
        }
        sum += v;
    }
    sum % 10 == 0
}

/// Heuristic, deliberately cautious: a false "secret" only means ZENO
/// doesn't read it aloud.
pub fn looks_secret(text: &str) -> Option<Secret> {
    let t = text.trim();
    if t.contains("-----BEGIN") && t.contains("PRIVATE KEY") {
        return Some(Secret::PrivateKey);
    }
    if (4..=8).contains(&t.len()) && t.chars().all(|c| c.is_ascii_digit()) {
        return Some(Secret::OneTimeCode);
    }
    let digits: Vec<u32> = t.chars().filter_map(|c| c.to_digit(10)).collect();
    let card_chars = t.chars().all(|c| c.is_ascii_digit() || c == ' ' || c == '-');
    if card_chars && (13..=19).contains(&digits.len()) && luhn(&digits) {
        return Some(Secret::CardNumber);
    }
    if t.split_whitespace().count() == 1 {
        let lower = ["sk-", "sk_live", "sk_test", "ghp_", "gho_", "github_pat_", "xoxb-", "xoxp-", "akia", "aiza", "eyj"];
        let l = t.to_lowercase();
        if lower.iter().any(|p| l.starts_with(p)) && t.len() >= 16 {
            return Some(Secret::AccessKey);
        }
        if t.len() >= 24 && t.chars().all(|c| c.is_ascii_alphanumeric() || "-_+/=.".contains(c)) && t.chars().any(|c| c.is_ascii_digit()) {
            return Some(Secret::AccessKey);
        }
        let classes = [
            t.chars().any(|c| c.is_ascii_lowercase()),
            t.chars().any(|c| c.is_ascii_uppercase()),
            t.chars().any(|c| c.is_ascii_digit()),
            // Separators common in names ("invoice-2026-03.pdf") don't count.
            t.chars().any(|c| !c.is_alphanumeric() && !"-_.".contains(c)),
        ]
        .iter()
        .filter(|x| **x)
        .count();
        let urlish = l.starts_with("http") || l.contains("://") || l.contains('@') && l.contains('.');
        let filename = l.rsplit_once('.').is_some_and(|(stem, ext)| !stem.is_empty() && (2..=4).contains(&ext.len()) && ext.chars().all(|c| c.is_ascii_alphanumeric()));
        let urlish = urlish || filename;
        if (8..=64).contains(&t.len()) && classes >= 3 && !urlish {
            return Some(Secret::PasswordLike);
        }
    }
    None
}

/// Longest text read out in full; longer text is cut at a word boundary.
pub const READ_MAX: usize = 400;

/// The one reply for a clipboard read. Returns (reply, characters read).
pub fn reply(c: &Clip) -> (String, usize) {
    match c {
        Clip::NoText => ("The clipboard has no text.".into(), 0),
        Clip::MarkedPrivate => (
            "The app that copied this marked it private (for example a password manager), so I won't read it.".into(),
            0,
        ),
        Clip::Text(t) => {
            let n = t.chars().count();
            let trimmed = t.trim();
            if trimmed.is_empty() {
                return ("The clipboard text is blank.".into(), n);
            }
            if let Some(s) = looks_secret(trimmed) {
                return (format!("The clipboard holds what looks like {} ({n} characters). I won't read it aloud or show it.", s.what()), n);
            }
            let flat = trimmed.split_whitespace().collect::<Vec<_>>().join(" ");
            if flat.chars().count() <= READ_MAX {
                return (format!("Your clipboard says: \u{201C}{flat}\u{201D}"), n);
            }
            let mut cut: String = flat.chars().take(300).collect();
            if let Some(i) = cut.rfind(' ') {
                cut.truncate(i);
            }
            let rest = flat.chars().count() - cut.chars().count();
            (format!("Your clipboard starts: \u{201C}{cut}\u{2026}\u{201D} and {rest} more characters."), n)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_are_not_read() {
        assert_eq!(looks_secret("482913"), Some(Secret::OneTimeCode));
        assert_eq!(looks_secret("4111 1111 1111 1111"), Some(Secret::CardNumber));
        assert_eq!(looks_secret("sk-proj-abc123def456ghi789"), Some(Secret::AccessKey));
        assert_eq!(looks_secret("ghp_0123456789abcdefABCDEF"), Some(Secret::AccessKey));
        assert_eq!(looks_secret("Tr0ub4dor&3"), Some(Secret::PasswordLike));
        assert_eq!(looks_secret("P@ssw0rd!"), Some(Secret::PasswordLike));
        assert_eq!(looks_secret("-----BEGIN OPENSSH PRIVATE KEY-----\nabc\n-----END"), Some(Secret::PrivateKey));
        for s in ["482913", "Tr0ub4dor&3", "4111-1111-1111-1111"] {
            let (r, _) = reply(&Clip::Text(s.into()));
            assert!(!r.contains(s), "secret leaked in reply: {r}");
        }
    }

    #[test]
    fn ordinary_text_is_read() {
        for s in ["check the booking screen", "Meeting at 5:30 PM", "https://github.com/zeno/app", "1234 5678", "hello", "invoice-2026-03.pdf"] {
            assert_eq!(looks_secret(s), None, "{s}");
        }
        let (r, n) = reply(&Clip::Text("  check the booking   screen \n".into()));
        assert_eq!(r, "Your clipboard says: \u{201C}check the booking screen\u{201D}");
        assert_eq!(n, 30);
    }

    #[test]
    fn long_text_is_cut_and_private_marks_respected() {
        let long = "word ".repeat(200);
        let (r, _) = reply(&Clip::Text(long));
        assert!(r.starts_with("Your clipboard starts:") && r.contains("more characters"));
        assert!(r.chars().count() < 400);
        assert!(reply(&Clip::MarkedPrivate).0.contains("won't read it"));
        assert_eq!(reply(&Clip::NoText).0, "The clipboard has no text.");
    }
}
