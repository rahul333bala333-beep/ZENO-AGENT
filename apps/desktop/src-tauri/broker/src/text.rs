//! Exact text verification with documented newline normalisation only.
//!
//! Allowed normalisation (and nothing else):
//! 1. `\r\n` and lone `\r` are treated as `\n` (Win32/RichEdit store `\r`).
//! 2. A single trailing `\n` reported by the control is ignored when the
//!    expected text does not end in a newline (RichEdit document ranges end
//!    with an implicit paragraph mark).
//!
//! Case, inner whitespace, punctuation and Unicode are compared exactly.

use crate::contracts::TextDiff;

pub fn normalize_newlines(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\r', "\n")
}

pub fn compare_exact(expected: &str, actual: &str) -> Result<(), TextDiff> {
    let e = normalize_newlines(expected);
    let mut a = normalize_newlines(actual);
    if !e.ends_with('\n') && a.ends_with('\n') && a.len() == e.len() + 1 {
        a.pop();
    }
    if e == a {
        return Ok(());
    }
    let ec: Vec<char> = e.chars().collect();
    let ac: Vec<char> = a.chars().collect();
    let first = ec
        .iter()
        .zip(ac.iter())
        .position(|(x, y)| x != y)
        .unwrap_or(ec.len().min(ac.len()));
    Err(TextDiff {
        expected_len: ec.len(),
        actual_len: ac.len(),
        first_difference_at: first,
    })
}

/// True when the control holds no user text (allowing the implicit
/// trailing paragraph mark of a RichEdit document).
pub fn is_empty_document(actual: &str) -> bool {
    let a = normalize_newlines(actual);
    a.is_empty() || a == "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_match() {
        assert!(compare_exact("project review at four", "project review at four").is_ok());
    }

    #[test]
    fn newline_normalisation_only() {
        assert!(compare_exact("a\nb", "a\r\nb").is_ok());
        assert!(compare_exact("a\nb", "a\rb").is_ok());
        assert!(compare_exact("abc", "abc\r").is_ok());
        assert!(compare_exact("abc", "abc\r\r").is_err());
    }

    #[test]
    fn case_and_space_are_exact() {
        let d = compare_exact("Project review", "project review").unwrap_err();
        assert_eq!(d.first_difference_at, 0);
        let d = compare_exact("a b", "a  b").unwrap_err();
        assert_eq!(d.first_difference_at, 2);
        assert_eq!(d.expected_len, 3);
        assert_eq!(d.actual_len, 4);
    }

    #[test]
    fn duplicate_typing_detected() {
        let d = compare_exact("hi", "hihi").unwrap_err();
        assert_eq!(d.first_difference_at, 2);
    }

    #[test]
    fn empty_documents() {
        assert!(is_empty_document(""));
        assert!(is_empty_document("\r"));
        assert!(!is_empty_document(" "));
        assert!(!is_empty_document("x"));
    }
}
