//! Finding the part of a text the user means ("the last sentence", "line 3",
//! "from X to Y") and computing an edit. Pure: offsets are in characters of
//! the text with every line ending as '\n'.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pos {
    First,
    Last,
    Nth(u32),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Span {
    /// What is selected right now.
    Current,
    All,
    Sentence(Pos),
    Paragraph(Pos),
    Line(Pos),
    Word(Pos),
    Phrase(String),
    /// From the first phrase to the end of the second one after it.
    Between(String, String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EditOp {
    Replace(String),
    Delete,
    Upper,
    Lower,
    InsertBefore(String),
    InsertAfter(String),
}

impl Span {
    pub fn label(&self) -> String {
        let pos = |p: &Pos, what: &str| match p {
            Pos::First => format!("the first {what}"),
            Pos::Last => format!("the last {what}"),
            Pos::Nth(n) => format!("{what} {n}"),
        };
        match self {
            Span::Current => "the selection".into(),
            Span::All => "all the text".into(),
            Span::Sentence(p) => pos(p, "sentence"),
            Span::Paragraph(p) => pos(p, "paragraph"),
            Span::Line(p) => pos(p, "line"),
            Span::Word(p) => pos(p, "word"),
            Span::Phrase(s) => format!("\"{s}\""),
            Span::Between(a, b) => format!("from \"{a}\" to \"{b}\""),
        }
    }
}

pub fn normalize(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\r', "\n")
}

/// Character ranges of the units, without surrounding whitespace.
fn units(t: &[char], ends: impl Fn(usize) -> bool) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = 0;
    let push = |a: usize, b: usize, out: &mut Vec<(usize, usize)>| {
        let (mut a, mut b) = (a, b);
        while a < b && t[a].is_whitespace() {
            a += 1;
        }
        while b > a && t[b - 1].is_whitespace() {
            b -= 1;
        }
        if b > a {
            out.push((a, b));
        }
    };
    for i in 0..t.len() {
        if ends(i) {
            push(start, i + 1, &mut out);
            start = i + 1;
        }
    }
    push(start, t.len(), &mut out);
    out
}

fn pick(u: &[(usize, usize)], p: Pos, what: &str) -> Result<(usize, usize), String> {
    let r = match p {
        Pos::First => u.first(),
        Pos::Last => u.last(),
        Pos::Nth(n) => (n as usize).checked_sub(1).and_then(|i| u.get(i)),
    };
    r.copied().ok_or_else(|| format!("there {} only {} {what}{} here", if u.len() == 1 { "is" } else { "are" }, u.len(), if u.len() == 1 { "" } else { "s" }))
}

fn occurrences(t: &[char], needle: &str, fold: bool) -> Vec<(usize, usize)> {
    let f = |c: char| if fold { c.to_lowercase().next().unwrap_or(c) } else { c };
    let n: Vec<char> = needle.chars().map(f).collect();
    if n.is_empty() || n.len() > t.len() {
        return vec![];
    }
    let mut out = Vec::new();
    let mut i = 0;
    while i + n.len() <= t.len() {
        if (0..n.len()).all(|k| f(t[i + k]) == n[k]) {
            out.push((i, i + n.len()));
            i += n.len();
        } else {
            i += 1;
        }
    }
    out
}

/// Exact spelling first, then ignoring case (speech has no capitals).
fn find(t: &[char], needle: &str) -> Vec<(usize, usize)> {
    let e = occurrences(t, needle, false);
    if e.is_empty() { occurrences(t, needle, true) } else { e }
}

/// Where `span` is in `text`. `selection` is the current selection.
pub fn locate(text: &str, selection: Option<(usize, usize)>, span: &Span) -> Result<(usize, usize), String> {
    let t: Vec<char> = text.chars().collect();
    if t.iter().all(|c| c.is_whitespace()) {
        return Err("there's no text there".into());
    }
    let newline = |i: usize| t[i] == '\n';
    match span {
        Span::Current => selection.filter(|(a, b)| b > a && *b <= t.len()).ok_or_else(|| "nothing is selected".into()),
        Span::All => Ok((0, t.len())),
        Span::Line(p) => pick(&units(&t, newline), *p, "line"),
        // A blank line separates paragraphs; without any, each line is one.
        Span::Paragraph(p) => {
            let blank = text.contains("\n\n");
            pick(&units(&t, |i| t[i] == '\n' && (!blank || i > 0 && t[i - 1] == '\n')), *p, "paragraph")
        }
        Span::Sentence(p) => pick(
            &units(&t, |i| {
                let end = matches!(t[i], '.' | '!' | '?' | '।');
                let next = t.get(i + 1);
                t[i] == '\n' || end && next.is_none_or(|c| c.is_whitespace())
            }),
            *p,
            "sentence",
        ),
        Span::Word(p) => {
            let w: Vec<(usize, usize)> = units(&t, |i| t[i].is_whitespace());
            let (mut a, mut b) = pick(&w, *p, "word")?;
            // "the last word" is the word, not its full stop.
            while b > a + 1 && t[b - 1].is_ascii_punctuation() {
                b -= 1;
            }
            while a + 1 < b && t[a].is_ascii_punctuation() {
                a += 1;
            }
            Ok((a, b))
        }
        Span::Phrase(s) => match find(&t, s).as_slice() {
            [one] => Ok(*one),
            [] => Err(format!("I can't find \"{s}\" in the text")),
            many => Err(format!("\"{s}\" is there {} times; say more of the words around the one you mean", many.len())),
        },
        Span::Between(a, b) => {
            let s = match find(&t, a).as_slice() {
                [one] => *one,
                [] => return Err(format!("I can't find \"{a}\" in the text")),
                many => return Err(format!("\"{a}\" is there {} times; say more of the words around it", many.len())),
            };
            let e = find(&t[s.0..], b).into_iter().map(|(x, y)| (x + s.0, y + s.0)).find(|(x, _)| *x >= s.0).ok_or_else(|| format!("I can't find \"{b}\" after \"{a}\""))?;
            Ok((s.0, e.1.max(s.1)))
        }
    }
}

/// The range to select and what goes in its place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    pub start: usize,
    pub end: usize,
    pub old: String,
    pub new: String,
    pub after: String,
}

pub fn plan(text: &str, at: (usize, usize), op: &EditOp) -> Edit {
    let t: Vec<char> = text.chars().collect();
    let (mut start, mut end) = at;
    let s = |a: usize, b: usize| t[a..b].iter().collect::<String>();
    let picked = s(start, end);
    let new = match op {
        EditOp::Replace(w) => {
            // "Replace the last sentence with …" keeps its full stop unless
            // the new text brings its own.
            let stop = picked.chars().last().filter(|c| matches!(c, '.' | '!' | '?'));
            match stop {
                Some(c) if picked.contains(' ') && !w.ends_with(['.', '!', '?']) => format!("{w}{c}"),
                _ => w.clone(),
            }
        }
        EditOp::Delete => {
            // Take one separating space along, so no double space is left.
            if start > 0 && t[start - 1] == ' ' && t.get(end).is_none_or(|c| c.is_whitespace() || c.is_ascii_punctuation()) {
                start -= 1;
            } else if start == 0 && t.get(end) == Some(&' ') {
                end += 1;
            }
            String::new()
        }
        EditOp::Upper => picked.to_uppercase(),
        EditOp::Lower => picked.to_lowercase(),
        EditOp::InsertBefore(w) => format!("{w} {picked}"),
        EditOp::InsertAfter(w) => format!("{picked} {w}"),
    };
    Edit { start, end, old: s(start, end), after: format!("{}{new}{}", s(0, start), s(end, t.len())), new }
}

/// The edit with a little of the text around it, for the review.
pub fn preview(text: &str, e: &Edit) -> Vec<String> {
    let t: Vec<char> = text.chars().collect();
    let before: String = t[e.start.saturating_sub(40)..e.start].iter().collect();
    let after: String = t[e.end..(e.end + 40).min(t.len())].iter().collect();
    let show = |s: &str| {
        let s = s.replace('\n', " ⏎ ");
        if s.chars().count() > 400 { format!("{}… ({} characters)", s.chars().take(400).collect::<String>(), s.chars().count()) } else { s }
    };
    vec![
        format!("- {}", show(&e.old)),
        format!("+ {}", if e.new.is_empty() { "(nothing: it is deleted)".to_string() } else { show(&e.new) }),
        format!("Around it: …{}[here]{}…", show(&before), show(&after)),
        format!("Everything else ({} characters) stays as it is.", t.len() - (e.end - e.start)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: &str = "Hello team. The meeting is at four. Bring the slides!\nSecond line here.\n\nNew paragraph, two words.";

    fn sel(sp: Span) -> String {
        let (a, b) = locate(T, None, &sp).unwrap();
        T.chars().skip(a).take(b - a).collect()
    }

    #[test]
    fn spans() {
        assert_eq!(sel(Span::Sentence(Pos::Last)), "New paragraph, two words.");
        assert_eq!(sel(Span::Sentence(Pos::Nth(2))), "The meeting is at four.");
        assert_eq!(sel(Span::Line(Pos::Nth(2))), "Second line here.");
        assert_eq!(sel(Span::Paragraph(Pos::Last)), "New paragraph, two words.");
        assert_eq!(sel(Span::Paragraph(Pos::First)), "Hello team. The meeting is at four. Bring the slides!\nSecond line here.");
        assert_eq!(sel(Span::Word(Pos::Last)), "words");
        assert_eq!(sel(Span::Phrase("BRING THE slides".into())), "Bring the slides");
        assert_eq!(sel(Span::Between("the meeting".into(), "slides".into())), "The meeting is at four. Bring the slides");
        assert_eq!(sel(Span::Phrase("the".into())), "the", "exact spelling wins over \"The\"");
        assert!(locate(T, None, &Span::Phrase("here".into())).is_ok());
        assert!(locate(T, None, &Span::Phrase("two".into())).is_ok());
        assert!(locate("a b a", None, &Span::Phrase("a".into())).unwrap_err().contains("2 times"));
        assert!(locate(T, None, &Span::Current).is_err());
        assert!(locate(T, None, &Span::Line(Pos::Nth(9))).unwrap_err().contains("only 3 lines"));
        assert!(locate("  \n", None, &Span::All).is_err());
        assert_eq!(locate("காலை வணக்கம். நன்றி.", None, &Span::Sentence(Pos::Last)).unwrap(), (14, 20));
    }

    #[test]
    fn edits_change_only_the_span() {
        let at = locate(T, None, &Span::Sentence(Pos::Nth(2))).unwrap();
        let e = plan(T, at, &EditOp::Replace("The meeting moved to five".into()));
        assert_eq!(e.after, T.replace("The meeting is at four.", "The meeting moved to five."));
        let e = plan(T, at, &EditOp::Delete);
        assert_eq!(e.after, T.replace(" The meeting is at four.", ""));
        assert!(plan(T, locate(T, None, &Span::Sentence(Pos::First)).unwrap(), &EditOp::Delete).after.starts_with("The meeting"));
        let e = plan(T, locate(T, None, &Span::Word(Pos::First)).unwrap(), &EditOp::Upper);
        assert!(e.after.starts_with("HELLO team."));
        let e = plan(T, locate(T, None, &Span::Phrase("team".into())).unwrap(), &EditOp::InsertAfter("members".into()));
        assert!(e.after.starts_with("Hello team members."));
        let p = preview(T, &e);
        assert_eq!((p[0].as_str(), p[1].as_str()), ("- team", "+ team members"));
    }
}
