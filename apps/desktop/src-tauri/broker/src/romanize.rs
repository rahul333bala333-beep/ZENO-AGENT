//! Tamil script → Tanglish, the way people type it ("நான் நல்லா இருக்கேன்" →
//! "naan nalla irukken"). Small local models write good Tamil but poor
//! Tanglish, so ZENO asks them for Tamil and writes the letters itself.

const PULLI: char = '\u{0BCD}';

fn vowel(c: char) -> Option<&'static str> {
    Some(match c {
        'அ' => "a", 'ஆ' | '\u{0BBE}' => "aa", 'இ' | '\u{0BBF}' => "i", 'ஈ' | '\u{0BC0}' => "ee", 'உ' | '\u{0BC1}' => "u", 'ஊ' | '\u{0BC2}' => "oo",
        'எ' | '\u{0BC6}' | 'ஏ' | '\u{0BC7}' => "e", 'ஐ' | '\u{0BC8}' => "ai", 'ஒ' | '\u{0BCA}' | 'ஓ' | '\u{0BCB}' => "o", 'ஔ' | '\u{0BCC}' => "au",
        _ => return None,
    })
}

fn is_consonant(c: char) -> bool {
    ('\u{0B95}'..='\u{0BB9}').contains(&c)
}

fn is_tamil(c: char) -> bool {
    ('\u{0B80}'..='\u{0BFF}').contains(&c)
}

/// One word, or any text without spaces.
fn word(w: &str) -> String {
    // Two-part vowel signs as one.
    let w = w.replace("\u{0BC6}\u{0BBE}", "\u{0BCA}").replace("\u{0BC7}\u{0BBE}", "\u{0BCB}").replace("\u{0BC6}\u{0BD7}", "\u{0BCC}");
    let c: Vec<char> = w.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        // ஃப = f
        if ch == 'ஃ' {
            if c.get(i + 1) == Some(&'ப') {
                out.push('f');
                i += 2;
                i += sign(&c, i, &mut out);
            } else {
                out.push('h');
                i += 1;
            }
            continue;
        }
        if !is_consonant(ch) {
            match vowel(ch) {
                Some(v) => out.push_str(v),
                None if is_tamil(ch) => {}
                None => out.push(ch),
            }
            i += 1;
            continue;
        }
        let before = |n: usize| i.checked_sub(n).map(|k| c[k]);
        let start = before(1).is_none_or(|p| !is_tamil(p));
        let after_pulli = before(1) == Some(PULLI);
        let prev = if after_pulli { before(2) } else { None };
        let doubled = prev == Some(ch);
        let mute = c.get(i + 1) == Some(&PULLI);
        let next = if mute { c.get(i + 2).copied() } else { None };
        let soft = !start && !doubled && !mute;
        out.push_str(match ch {
            'க' if next == Some('ஷ') => "k",
            'க' => if prev == Some('ங') || soft && !after_pulli { "g" } else { "k" },
            'ங' => "n",
            'ச' => match () {
                _ if mute && next == Some('ச') => "",
                _ if doubled => "ch",
                _ if prev == Some('ஞ') => "j",
                _ if prev == Some('ட') || prev == Some('ற') => "ch",
                _ => "s",
            },
            'ஞ' => if mute { "n" } else { "ny" },
            'ட' => if prev == Some('ண') || soft && !after_pulli { "d" } else { "t" },
            'ண' | 'ந' | 'ன' => "n",
            'த' => match () {
                _ if mute && next == Some('த') => "t",
                _ if prev == Some('ந') || soft && !after_pulli => "dh",
                _ => "th",
            },
            'ப' => if prev == Some('ம') || soft && !after_pulli { "b" } else { "p" },
            'ம' => "m", 'ய' => "y", 'ர' => "r", 'ல' | 'ள' => "l", 'வ' => "v", 'ழ' => "zh",
            'ற' => match () {
                _ if mute && next == Some('ற') => "t",
                _ if prev == Some('ன') => "dr",
                _ => "r",
            },
            'ஜ' => "j", 'ஷ' => "sh", 'ஸ' => "s", 'ஹ' => "h", 'ஶ' => "sh",
            _ => "",
        });
        i += 1;
        i += sign(&c, i, &mut out);
    }
    // People write "nalla", "irukka", not "nallaa": a long final a is short.
    if out.len() > 4 && out.ends_with("aa") && c.last().is_some_and(|l| is_tamil(*l)) {
        out.pop();
    }
    out
}

/// The vowel after a consonant; returns how many characters it took.
fn sign(c: &[char], i: usize, out: &mut String) -> usize {
    match c.get(i) {
        Some(&PULLI) => 1,
        Some(&s) if !('அ'..='ஔ').contains(&s) => match vowel(s) {
            Some(v) => {
                out.push_str(v);
                1
            }
            None => {
                out.push('a');
                0
            }
        },
        _ => {
            out.push('a');
            0
        }
    }
}

pub fn tanglish(s: &str) -> String {
    if !s.chars().any(is_tamil) {
        return s.to_string();
    }
    let mut out = String::new();
    let mut run = String::new();
    let mut cap = true;
    let flush = |run: &mut String, out: &mut String, cap: bool| {
        if !run.is_empty() {
            let w = word(run);
            let mut ch = w.chars();
            match ch.next() {
                Some(f) if cap => {
                    out.extend(f.to_uppercase());
                    out.push_str(ch.as_str());
                }
                _ => out.push_str(&w),
            }
            run.clear();
        }
    };
    for ch in s.chars() {
        if is_tamil(ch) {
            run.push(ch);
            continue;
        }
        let had = !run.is_empty();
        flush(&mut run, &mut out, cap);
        if had || ch.is_alphanumeric() {
            cap = false;
        }
        out.push(ch);
        if matches!(ch, '.' | '!' | '?' | '\n') {
            cap = true;
        }
    }
    flush(&mut run, &mut out, cap);
    out
}

/// Small models slip letters of other scripts into Tamil ("ச 송த்தும"): such
/// words can't be read or spoken, so they are left out.
pub fn without_foreign_words(s: &str) -> String {
    let foreign = |c: char| matches!(c as u32, 0x0400..=0x052F | 0x0590..=0x0B7F | 0x0C00..=0x0DFF | 0x0E00..=0x0EFF | 0x1100..=0x11FF | 0x3040..=0x9FFF | 0xAC00..=0xD7AF);
    if !s.chars().any(foreign) {
        return s.to_string();
    }
    s.split_inclusive(char::is_whitespace).filter(|w| !w.chars().any(foreign)).collect()
}

/// The same for a stream: complete words come out as they are finished.
#[derive(Default)]
pub struct Stream {
    /// Keep Tamil script; only drop unreadable words.
    keep_script: bool,
    held: String,
    mid_sentence: bool,
}

impl Stream {
    pub fn new(keep_script: bool) -> Self {
        Stream { keep_script, ..Default::default() }
    }
    pub fn push(&mut self, piece: &str) -> String {
        self.held.push_str(piece);
        let Some(i) = self.held.rfind(char::is_whitespace) else { return String::new() };
        let end = i + self.held[i..].chars().next().map_or(0, char::len_utf8);
        let rest = self.held.split_off(end);
        let ready = std::mem::replace(&mut self.held, rest);
        self.write(&ready)
    }
    pub fn finish(&mut self) -> String {
        let r = std::mem::take(&mut self.held);
        self.write(&r)
    }
    fn write(&mut self, s: &str) -> String {
        let s = &without_foreign_words(s);
        if self.keep_script {
            return s.clone();
        }
        // A neutral letter in front tells `tanglish` it is mid-sentence.
        let out = if self.mid_sentence { tanglish(&format!("x{s}"))[1..].to_string() } else { tanglish(s) };
        if let Some(l) = s.trim_end().chars().last() {
            self.mid_sentence = !matches!(l, '.' | '!' | '?');
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_like_people_type_it() {
        for (ta, tl) in [
            ("நான் நல்லா இருக்கேன்", "Naan nalla irukken"),
            ("நீங்க எப்படி இருக்கீங்க?", "Neenga eppadi irukkeenga?"),
            ("கொஞ்சம் ஓய்வு எடுங்க, தண்ணி குடிங்க.", "Konjam oyvu edunga, thanni kudinga."),
            ("சரி, சொல்லுங்க", "Sari, sollunga"),
            ("RAM வேகமான memory.", "RAM vegamaana memory."),
            ("என்ன வேணும்? நாளைக்கு பாக்கலாம்!", "Enna venum? Naalaikku paakkalaam!"),
            ("தமிழ் பேசுறேன்", "Thamizh pesuren"),
            ("காற்று வந்தது", "Kaatru vandhadhu"),
            ("ஃபோன் சார்ஜ்", "Fon saarj"),
        ] {
            assert_eq!(tanglish(ta), tl, "{ta}");
        }
        assert_eq!(tanglish("Plain English stays."), "Plain English stays.");
        assert_eq!(without_foreign_words("ச 송த்தும திருக்குறளை எழுதியவர் திருவள்ளுவர்."), "ச திருக்குறளை எழுதியவர் திருவள்ளுவர்.");
        assert_eq!(without_foreign_words("மழை RAM ok"), "மழை RAM ok");
    }

    #[test]
    fn a_stream_gives_the_same_text() {
        let ta = "அய்யோ, ரொம்ப கஷ்டமா இருக்குமே! கொஞ்சம் rest எடுங்க. நாளைக்கு பாக்கலாம்.";
        for n in [1, 2, 5, 9] {
            let mut s = Stream::default();
            let ch: Vec<char> = ta.chars().collect();
            let out: String = ch.chunks(n).map(|c| s.push(&c.iter().collect::<String>())).collect::<String>() + &s.finish();
            assert_eq!(out, tanglish(ta), "pieces of {n}");
        }
    }
}
