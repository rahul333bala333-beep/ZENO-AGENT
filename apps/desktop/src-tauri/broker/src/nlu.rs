//! Conversational normalisation for the deterministic parser (parser 1.1).
//!
//! People say the same thing many ways ("open Calculator", "could you open
//! the calculator for me", "Calculator-a konjam open pannunga", and, after
//! Whisper, "கால்குலேட்டர் ஓபன் பண்ணுங்க"). The parser's patterns stay strict;
//! this module offers a few *rewrites* of an utterance that the parser tries,
//! in order, only when the original did not parse.
//!
//! Safety rules (tests in `parser.rs` and `tests/utterance_sets.rs`):
//! * Nothing here executes anything; every rewrite goes through the same
//!   parser, grants, policy and reviews as typed text.
//! * A negated utterance ("don't open Notepad", "open venaam") is never
//!   rewritten: it stays "unknown".
//! * A rewrite that removes or replaces words after the start (`lossy`) may
//!   never produce an action that carries user text (type, search, rename,
//!   folder names, click names). Only start-of-utterance rewrites may, because
//!   the literal part is left byte-for-byte unchanged.
//! * Loose matching (Tamil-script phonetics) is used only for read-only
//!   status questions.

use regex::Regex;
use std::sync::LazyLock;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rewrite {
    pub text: String,
    /// Words were removed or replaced after the start of the utterance.
    pub lossy: bool,
    /// The rewrite came from Tamil script.
    pub from_tamil: bool,
}

pub fn has_tamil(s: &str) -> bool {
    s.chars().any(|c| ('\u{0B80}'..='\u{0BFF}').contains(&c))
}

static NEGATION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:don'?t|do\s+not|never|not|no\s+need|stop\s+(?:opening|typing)|venaam|vendaam|vendam|venam|koodathu|kudathu|pannadhe|pannathe|pannaadhe|pannaadheenga|seyyadhe|thorakkadhe|thirakkadhe)\b|வேண்டாம்|வேணாம்|கூடாது").unwrap()
});

/// "Hey Zeno"-style prefixes and politeness/filler that only *precede* a
/// command. Removing them never touches the text after the command verb.
static LEAD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?ix)^(?:
            (?:hey|hi|hello|ok(?:ay)?|so|well|alright|all\s+right|um+|uh+|hmm+|yeah|yes)\s*,?\s+
          | (?:can|could|would|will)\s+you\s+(?:please\s+|kindly\s+|just\s+)?
          | (?:please|kindly|just|quickly|now)\s*,?\s+
          | i\s+(?:want|need|would\s+like|'d\s+like|wanna)\s+(?:you\s+)?to\s+
          | (?:go\s+ahead\s+and|let'?s|let\s+us|try\s+to|help\s+me)\s+
          | (?:konjam|please|seekiram|zeno)\s*,?\s+
        )",
    )
    .unwrap()
});

/// Trailing politeness, softeners and Tanglish particles.
static TAIL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?ix)(?:\s*,?\s+(?:
            please|for\s+me|right\s+now|now|quickly|thanks|thank\s+you|real\s+quick
          | a\s+(?:little|bit|little\s+bit)(?:\s+more)?|slightly|a\s+tad
          | da|pa|ma|di|nga|ji|bro|sir|zeno
          | of\s+the\s+screen|on\s+the\s+screen
        ))+\s*[.!?]*$",
    )
    .unwrap()
});

/// Whole-utterance paraphrases (lowercase, after LEAD/TAIL), first match wins.
/// Replacements are canonical phrasings the parser already knows.
static PARAPHRASES: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
    let r = |p: &str| Regex::new(p).unwrap();
    vec![
        // New note == a new, empty Notepad document.
        (r(r"^(?:open|create|start|make|take|begin)\s+(?:a\s+|one\s+)?(?:new\s+|blank\s+|empty\s+)+(?:notepad\s+)?(?:note|notes|document|text\s+file)(?:\s+in\s+notepad)?$"), "open notepad"),
        (r(r"^(?:a\s+)?new\s+(?:note|notepad\s+note)$"), "open notepad"),
        // Volume.
        (r(r"^(?:make\s+it|make\s+the\s+(?:sound|volume)|it\s+should\s+be)\s+(?:louder|higher)$|^(?:it'?s|it\s+is)\s+too\s+(?:quiet|low|soft)$|^(?:i\s+)?can'?t\s+hear(?:\s+(?:it|anything))?$|^(?:increase|raise|boost)\s+(?:the\s+)?(?:volume|sound|audio)(?:\s+level)?$|^(?:volume|sound)\s+(?:higher|more)$"), "volume up"),
        (r(r"^(?:make\s+it|make\s+the\s+(?:sound|volume))\s+(?:quieter|lower|softer)$|^(?:it'?s|it\s+is)\s+too\s+loud$|^(?:decrease|lower|reduce|drop)\s+(?:the\s+)?(?:volume|sound|audio)(?:\s+level)?$|^(?:volume|sound)\s+(?:lower|less)$|^turn\s+(?:the\s+)?(?:volume|sound|audio)\s+lower$"), "volume down"),
        (r(r"^(?:tell\s+me|check)\s+(?:the\s+|my\s+)?volume$|^what(?:'s|\s+is)\s+the\s+(?:current\s+)?volume(?:\s+level)?$|^what\s+volume\s+(?:is\s+it|am\s+i)\s+(?:at|on)$|^how\s+loud\s+is\s+(?:it|my\s+pc|the\s+sound)$|^volume\s+(?:level\s+)?(?:evvalavu|enna)$"), "what's my volume"),
        // System.
        (r(r"^(?:why\s+is|why'?s)\s+(?:my\s+|the\s+|this\s+)?(?:pc|computer|laptop|system|machine)\s+(?:so\s+|very\s+|running\s+)?slow(?:\s+(?:today|now))?$|^(?:my\s+|the\s+)?(?:pc|computer|laptop|system)\s+is\s+(?:so\s+|very\s+|really\s+)?slow$|^is\s+my\s+(?:pc|computer|laptop)\s+slow$"), "why is my pc slow"),
        (r(r"^(?:en\s+|my\s+)?(?:pc|computer|laptop|system)\s+slow(?:-?a|-?aa)?\s*(?:irukku|irukkudhu|aagudhu|aaguthu|odudhu)?$"), "why is my pc slow"),
        (r(r"^how(?:'s|\s+is)\s+my\s+(?:pc|computer|laptop|system)(?:\s+doing)?$|^check\s+(?:the\s+)?system(?:\s+status)?$"), "system status"),
        // Window placement: "move this window to the left side" etc.
        (r(r"^(?:move|snap|put|push)\s+(?P<t>this|it|that)(?:\s+window|\s+app)?\s+(?:over\s+)?(?:to\s+|on\s+|onto\s+)?(?:the\s+)?(?P<d>left|right)(?:\s+side|\s+half)?$"), "snap $t $d"),
    ]
});

/// App requests phrased as wants: "I need the calculator", "get me Edge".
static WANT_APP: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:i\s+(?:need|want)|get\s+me|give\s+me|fire\s+up|pull\s+up|boot\s+up|load\s+up|open\s+up)\s+(?:the\s+|my\s+|a\s+)?(?P<app>[\p{L} .]{2,40}?)(?:\s+app)?$").unwrap()
});

/// Tanglish verb forms collapse to the forms the parser knows.
static TANGLISH_VERBS: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
    let r = |p: &str| Regex::new(p).unwrap();
    vec![
        (r(r"\b(?:pannunga|pannungo|pannungal|pannungalen|pannidu|pannidunga|panniru|panniduga|pannuga|pannikko|pannu\s+please|panreengala|panna\s+mudiyuma|panna\s+mudiyum|pannalaam|pannalama|pannuvia|panni\s+vidu|panni\s+kudu|panni\s+kodu|pannu)\b"), "pannu"),
        (r(r"\b(?:thorakkanum|thorandhu|thoranga|thorangal|thoru|thora|thirakkanum|thirandhu|thiranga|thirangal|thiravu)\b"), "thira"),
        (r(r"\b(?:korainga|koraiyunga|koraichidu|koraichu\s+vidu|kuraichidu|kurainga|korachidu)\b"), "kammi pannu"),
        (r(r"\b(?:koottunga|kootunga|koottidu|athigam\s+pannu|jaasthi\s+pannu|jasti\s+pannu|increase\s+pannu)\b"), "koottu"),
        (r(r"\b(?:ponga|pongal|poyidu|po\s+da|pogavum)\b"), "po"),
        (r(r"\b(?:vainga|vaiyunga|vachidu|vaiyi)\b"), "vai"),
        (r(r"\b(?:podunga|podungo|pottudu|pottu\s+vidu)\b"), "podu"),
        (r(r"\b(?:puthu|pudhu|puthiya|pudhiya)\b"), "new"),
    ]
});

/// Tamil-script word -> Tanglish/English token (Whisper writes spoken English
/// loanwords phonetically in Tamil script when it detects Tamil).
const TA_LEXICON: &[(&str, &str)] = &[
    ("ஓபன்", "open"), ("ஓப்பன்", "open"), ("ஓபென்", "open"),
    ("பண்ணு", "pannu"), ("பண்ணுங்க", "pannu"), ("பண்ணுங்கள்", "pannu"), ("பண்ணிடு", "pannu"), ("பன்னு", "pannu"), ("பண்ணி", "panni"),
    ("பண்ண", "panna"), ("முடியுமா", "mudiyuma"),
    ("க்ளோஸ்", "close"), ("குளோஸ்", "close"),
    ("நோட்பேட்", "notepad"), ("நோட்பாட்", "notepad"), ("நோட்பேடை", "notepad"), ("நோட்பேட்ட", "notepad"),
    ("கால்குலேட்டர்", "calculator"), ("கால்குலேட்டரை", "calculator"), ("கால்குலேட்டர", "calculator"), ("கால்குலேட்டரு", "calculator"),
    ("எக்ஸ்ப்ளோரர்", "explorer"), ("எக்ஸ்ப்ளோரரை", "explorer"), ("ஃபைல்", "file"), ("பைல்", "file"),
    ("க்ரோம்", "chrome"), ("குரோம்", "chrome"), ("எட்ஜ்", "edge"),
    ("வால்யூம்", "volume"), ("வாலியூம்", "volume"), ("வால்யும்", "volume"), ("வால்யூமை", "volume"), ("சவுண்ட்", "sound"), ("சவுண்டு", "sound"), ("சவுண்ட", "sound"), ("சத்தம்", "sound"), ("சத்தத்தை", "sound"),
    ("கம்மி", "kammi"), ("குறை", "korai"), ("குறைங்க", "kammi pannu"), ("குறைச்சிடு", "kammi pannu"), ("கூட்டு", "koottu"), ("கூட்டுங்க", "koottu"), ("அதிகம்", "athigam"),
    ("ஸ்கிரீன்", "screen"), ("ஸ்க்ரீன்", "screen"), ("ஸ்கிரீன்ல", "screen-la"), ("ஸ்க்ரீன்ல", "screen-la"), ("திரையில்", "screen-la"),
    ("பிரைட்னஸ்", "brightness"), ("ப்ரைட்னஸ்", "brightness"),
    ("டாஸ்க்", "task"), ("தாஸ்க்", "task"), ("டாஸ்க்கு", "task"), ("தாஸ்க்கு", "task"), ("டாஸ்க்", "task"),
    ("ரன்னிங்", "running"), ("ரண்ணிங்", "running"), ("ரனிங்", "running"), ("ரன்னிங்ல", "running"),
    ("ஸ்டேட்டஸ்", "status"), ("ஸ்டாப்", "stop"), ("நிறுத்து", "nirutthu"), ("நிறுத்துங்க", "nirutthu"),
    ("மியூசிக்", "music"), ("பாட்டு", "paatu"), ("பாட்டை", "paatu"), ("ப்ளே", "play"), ("பிளே", "play"), ("போடு", "podu"),
    ("லெஃப்ட்", "left"), ("லெப்ட்", "left"), ("இடது", "left"), ("ரைட்", "right"), ("வலது", "right"), ("சைடு", "side"), ("சைட்", "side"), ("சைடுல", "side-la"), ("பக்கம்", "side"),
    ("வை", "vai"), ("வைங்க", "vai"),
    ("இதை", "idhai"), ("இத", "idha"), ("இது", "idhu"), ("அதை", "adhai"), ("அது", "adhu"),
    ("இப்போ", "ippo"), ("இப்ப", "ippo"), ("இப்பொழுது", "ippo"), ("இப்போது", "ippo"),
    ("என்ன", "enna"), ("எந்த", "endha"), ("இருக்கு", "irukku"), ("இருக்கிறது", "irukku"), ("இருக்குது", "irukku"), ("இருக்கா", "irukka"),
    ("போ", "po"), ("போங்க", "po"), ("ஸ்விட்ச்", "switch"), ("மாறு", "maaru"),
    ("திற", "thira"), ("திறக்கவும்", "thira"), ("திறங்க", "thira"), ("திறந்து", "thira"),
    ("மினிமைஸ்", "minimize"), ("மேக்ஸிமைஸ்", "maximize"), ("மியூட்", "mute"), ("அன்மியூட்", "unmute"),
    ("பிசி", "pc"), ("கம்ப்யூட்டர்", "computer"), ("ஸ்லோ", "slow"), ("ஸ்லோவா", "slow-a"), ("ஏன்", "en"),
    ("பர்சென்ட்", "percent"), ("சதவீதம்", "percent"), ("கொஞ்சம்", "konjam"), ("ப்ளீஸ்", "please"), ("பிளீஸ்", "please"),
    ("வேலை", "velai"), ("நடக்குது", "nadakkudhu"), ("நடக்கிறது", "nadakkudhu"), ("ஓடுது", "odudhu"), ("பண்ற", "panra"), ("பண்றீங்க", "panra"),
];

/// Generic Tamil-script -> Latin transliteration (phonetic, lossy). Used for
/// words outside the lexicon so loose read-only checks can still see them.
pub fn transliterate(word: &str) -> String {
    let cons = |c: char| -> Option<&'static str> {
        Some(match c {
            'க' => "k", 'ங' => "ng", 'ச' => "s", 'ஞ' => "nj", 'ட' => "d", 'ண' => "n", 'த' => "th", 'ந' => "n", 'ப' => "p",
            'ம' => "m", 'ய' => "y", 'ர' => "r", 'ல' => "l", 'வ' => "v", 'ழ' => "zh", 'ள' => "l", 'ற' => "r", 'ன' => "n",
            'ஜ' => "j", 'ஷ' => "sh", 'ஸ' => "s", 'ஹ' => "h",
            _ => return None,
        })
    };
    let vowel = |c: char| -> Option<&'static str> {
        Some(match c {
            'அ' => "a", 'ஆ' => "aa", 'இ' => "i", 'ஈ' => "ii", 'உ' => "u", 'ஊ' => "uu", 'எ' => "e", 'ஏ' => "ee", 'ஐ' => "ai",
            'ஒ' => "o", 'ஓ' => "oo", 'ஔ' => "au",
            _ => return None,
        })
    };
    let sign = |c: char| -> Option<&'static str> {
        Some(match c {
            'ா' => "aa", 'ி' => "i", 'ீ' => "ii", 'ு' => "u", 'ூ' => "uu", 'ெ' => "e", 'ே' => "ee", 'ை' => "ai", 'ொ' => "o",
            'ோ' => "oo", 'ௌ' => "au", '்' => "",
            _ => return None,
        })
    };
    let chars: Vec<char> = word.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == 'ஃ' {
            out.push('f');
            i += 1;
            // "ஃப" is "f", not "fp".
            if chars.get(i) == Some(&'ப') {
                i += 1;
                match chars.get(i).and_then(|n| sign(*n)) {
                    Some(s) => {
                        out.push_str(s);
                        i += 1;
                    }
                    None => out.push('a'),
                }
            }
            continue;
        }
        if let Some(k) = cons(c) {
            out.push_str(k);
            match chars.get(i + 1).and_then(|n| sign(*n)) {
                Some(s) => {
                    out.push_str(s);
                    i += 2;
                }
                None => {
                    out.push('a');
                    i += 1;
                }
            }
            continue;
        }
        if let Some(v) = vowel(c) {
            out.push_str(v);
        } else if !('\u{0B80}'..='\u{0BFF}').contains(&c) {
            out.push(c);
        }
        i += 1;
    }
    out
}

/// Tamil-script words -> Tanglish tokens. Lexicon first (also with one common
/// case suffix removed), otherwise generic transliteration.
pub fn tamil_to_tanglish(s: &str) -> String {
    let suffixes = ["ை", "க்கு", "கு", "ல்", "ில்", "ல", "ஆ", "ா", "ும்", "ுங்க"];
    s.split_whitespace()
        .map(|w| {
            let core = w.trim_matches(|c: char| c.is_ascii_punctuation() || c == '?' || c == '.' || c == ',');
            if !has_tamil(core) {
                return core.to_string();
            }
            if let Some((_, t)) = TA_LEXICON.iter().find(|(k, _)| *k == core) {
                return t.to_string();
            }
            for suf in suffixes {
                if let Some(stem) = core.strip_suffix(suf) {
                    if let Some((_, t)) = TA_LEXICON.iter().find(|(k, _)| *k == stem) {
                        let tail = match suf {
                            "க்கு" | "கு" => "-ku",
                            "ல்" | "ில்" | "ல" => "-la",
                            "ை" | "ஆ" | "ா" => "-a",
                            _ => "",
                        };
                        return format!("{t}{tail}");
                    }
                }
            }
            transliterate(core)
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn collapse(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn lower_norm(s: &str) -> String {
    collapse(&s.to_lowercase()).trim_end_matches(['.', '!', '?', ',']).trim().to_string()
}

/// Strip leading filler repeatedly; returns the remainder in the original
/// casing (the literal tail is untouched).
pub fn strip_lead(raw: &str) -> String {
    let mut t = raw.trim().to_string();
    for _ in 0..4 {
        let next = LEAD.replace(&t, "").to_string();
        if next == t {
            break;
        }
        t = next.trim_start_matches([',', ' ']).to_string();
    }
    t
}

pub fn strip_tail(s: &str) -> String {
    TAIL.replace(s, "").trim().to_string()
}

/// Candidate rewrites, most faithful first. Empty for negated utterances.
pub fn rewrites(raw: &str) -> Vec<Rewrite> {
    let raw = raw.trim();
    if raw.is_empty() || NEGATION.is_match(raw) {
        return vec![];
    }
    let mut out: Vec<Rewrite> = Vec::new();
    let push = |text: String, lossy: bool, from_tamil: bool, out: &mut Vec<Rewrite>| {
        let text = collapse(&text);
        if !text.is_empty() && text != raw && !out.iter().any(|r| r.text == text) {
            out.push(Rewrite { text, lossy, from_tamil });
        }
    };
    let from_tamil = has_tamil(raw);
    let base = if from_tamil { tamil_to_tanglish(raw) } else { raw.to_string() };
    if from_tamil {
        push(base.clone(), true, true, &mut out);
    }
    // 1. Start-of-utterance filler only (literal tail untouched).
    let lead = strip_lead(&base);
    push(lead.clone(), from_tamil, from_tamil, &mut out);
    // "open a new note and type X": rewrite only the opening phrase.
    static NEW_NOTE_PREFIX: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(?:open|create|start|make|take)\s+(?:a\s+)?(?:new\s+|blank\s+|empty\s+)+(?:notepad\s+)?(?:note|document)(?:\s+in\s+notepad)?(?P<rest>\s*,?\s+(?:and\s+then|and|then)\s+(?:type|write|enter|put)\s+)").unwrap()
    });
    if let Some(c) = NEW_NOTE_PREFIX.captures(&lead) {
        let m = c.get(0).unwrap();
        push(format!("open notepad{}{}", &c["rest"], &lead[m.end()..]), from_tamil, from_tamil, &mut out);
    }
    // 2. Lossy: trailing filler, Tanglish verb forms, paraphrases.
    let mut l = strip_tail(&lower_norm(&lead));
    // Softeners and particles: "konjam" (a little), "romba" (very), and the
    // object marker "ah"/"aa" spoken as its own word ("sound ah korainga").
    static SOFT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(?:konjam|romba|rombo|ah|aa)\b").unwrap());
    l = SOFT.replace_all(&l, " ").to_string();
    for (re, to) in TANGLISH_VERBS.iter() {
        l = re.replace_all(&l, *to).to_string();
    }
    let l = collapse(&l);
    push(l.clone(), true, from_tamil, &mut out);
    for (re, to) in PARAPHRASES.iter() {
        if re.is_match(&l) {
            push(re.replace(&l, *to).to_string(), true, from_tamil, &mut out);
            break;
        }
    }
    if let Some(cmd) = slot_command(&l) {
        push(cmd, true, from_tamil, &mut out);
    }
    // "Calculator, please": a bare app name is a request only with "please"
    // (a bare "Notepad" is what Whisper invents from noise; it stays unknown).
    if raw.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| w == "please") {
        let bare = l.trim_matches(|c: char| !c.is_alphanumeric()).to_string();
        if crate::adapters::desktop::catalog().iter().any(|a| a.aliases.contains(&bare.as_str())) {
            push(format!("open {bare}"), true, from_tamil, &mut out);
        }
    }
    if let Some(c) = WANT_APP.captures(&l) {
        if crate::adapters::desktop::resolve_app(c["app"].trim()).is_some() {
            push(format!("open {}", c["app"].trim()), true, from_tamil, &mut out);
        }
    }
    out
}

/// Slot-based recognition for a few common, low-risk intentions, whatever the
/// sentence structure: an action cue plus an object found anywhere in the
/// (already lower-cased, filler-free) utterance. Returns a canonical command
/// the strict parser knows. Only reversible or read-only intentions qualify:
/// open/new note (a window; app grants still apply), volume +/-10 (undo),
/// volume level (read), snap (undo), slow-PC check (read).
///
/// Guards: questions about state ("is the calculator open?") and English
/// sentences whose open-verb comes after the app ("the notepad is open")
/// never become commands; negations never reach this function.
pub fn slot_command(l: &str) -> Option<String> {
    // One short instruction only: several sentences, quotes (ZENO's own help
    // text) or literal-text verbs go to the strict parser or a clarification.
    if l.contains('"') || l.contains('\u{201C}') || l.contains(':') || l.contains(". ") || l.contains("? ") || l.contains("! ") {
        return None;
    }
    let words: Vec<&str> = l.split(|c: char| !(c.is_alphanumeric() || c == '\'')).filter(|w| !w.is_empty()).collect();
    // "Get the calculator and a notepad onto my screen so I can …".
    static ON_SCREEN: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"^(?:please\s+)?(?:get|bring|pull|put|have)\s+(?:me\s+)?(?:up\s+)?(?P<apps>[\p{L}\p{N} ,]{3,60}?)\s+(?:up\s+)?(?:on|onto|to)\s+(?:my|the)\s+screen(?:\s+(?:so|for|because|to)\b.*)?$").unwrap());
    if let Some(c) = ON_SCREEN.captures(l) {
        let apps: Vec<String> = c["apps"].replace(" and ", ",").split(',').map(|a| ["the ", "a ", "an ", "my "].iter().fold(a.trim().to_string(), |x, p| x.strip_prefix(p).map(str::to_string).unwrap_or(x))).filter(|a| !a.is_empty()).collect();
        if !apps.is_empty() && apps.len() <= 4 && apps.iter().all(|a| crate::adapters::desktop::resolve_app(a).is_some()) {
            return Some(apps.iter().map(|a| format!("open {a}")).collect::<Vec<_>>().join(" and "));
        }
    }
    if words.is_empty() || words.len() > 14 {
        return None;
    }
    let has = |ws: &[&str]| words.iter().any(|w| ws.contains(w));
    if has(&["type", "write", "enter", "dictate", "search", "find", "rename", "delete", "remove", "move_files"]) {
        return None;
    }
    let pos = |ws: &[&str]| words.iter().position(|w| ws.contains(w));
    let yes_no_question = matches!(words[0], "is" | "are" | "was" | "were" | "did" | "does" | "do" | "has" | "have" | "had" | "can't" | "isn't");
    let tanglish_question = words.last().is_some_and(|w| w.ends_with("aa") && w.len() > 4 && *w != "irukkaa") || has(&["irukka", "irukkaa"]);

    // --- volume
    let sound_obj = has(&["volume", "sound", "audio", "loud", "louder", "quiet", "quieter", "loudness", "saththam", "satham"]);
    let up = has(&["up", "louder", "increase", "raise", "higher", "boost", "more", "koottu", "athigam"]);
    let down = has(&["down", "lower", "quieter", "decrease", "reduce", "less", "softer", "kammi", "korai", "kurai", "drop", "dim"]);
    let state_loud = l.contains("too loud") || l.contains("jaasthi irukku") || l.contains("jaasthi ah irukku");
    let state_quiet = l.contains("too quiet") || l.contains("too low") || l.contains("can't hear") || l.contains("cannot hear");
    let asks = has(&["what", "what's", "how", "enna", "evvalavu", "level", "current", "tell", "check"]);
    // Sound back after a mute.
    let l_short = l.trim_end_matches(" please").trim_end_matches(" again").trim_end_matches(" now");
    if matches!(l_short, "make it audible" | "make the sound audible" | "bring the sound back" | "bring back the sound" | "sound back on" | "turn the sound back on" | "put the sound back on" | "i want sound" | "sound on" | "sound vara vai" | "saththam vara vai") {
        return Some("unmute".into());
    }
    // "… bring it down to twenty": the level they named, not a step.
    let level = words.iter().rposition(|w| matches!(*w, "to" | "at")).and_then(|i| {
        let rest: Vec<&str> = words[i + 1..].iter().copied().filter(|w| *w != "percent").collect();
        crate::actions::number(&rest.join(" ")).filter(|n| *n <= 100)
    });
    if sound_obj && !l.contains("brightness") {
        if yes_no_question {
            // "Is it too loud?" asks; it does not instruct.
            return Some("what's my volume".into());
        }
        if let Some(n) = level {
            return Some(format!("set the volume to {n}"));
        }
        if down && !up {
            return Some("volume down".into());
        }
        if up && !down && !yes_no_question {
            return Some("volume up".into());
        }
        if up && down {
            // "sound is too high, turn it down": the instruction wins over the description.
            let last_up = words.iter().rposition(|w| ["up", "louder", "increase", "raise", "higher", "boost", "koottu"].contains(w));
            let last_down = words.iter().rposition(|w| ["down", "lower", "quieter", "decrease", "reduce", "kammi", "korai", "kurai"].contains(w));
            return match (last_up, last_down) {
                (Some(u), Some(d)) if d > u => Some("volume down".into()),
                (Some(_), Some(_)) => Some("volume up".into()),
                _ => None,
            };
        }
        if state_loud {
            return Some("volume down".into());
        }
        if state_quiet {
            return Some("volume up".into());
        }
        if asks && has(&["volume", "loud", "sound"]) && words.len() >= 3 {
            return Some("what's my volume".into());
        }
    }

    // --- brightness by how it feels
    if !yes_no_question && !asks {
        if ["easier on my eyes", "easy on my eyes", "hurts my eyes", "hurting my eyes", "screen is too bright", "display is too bright"].iter().any(|p| l.contains(p)) {
            return Some("lower the brightness".into());
        }
        if ["screen is too dim", "screen is too dark", "display is too dim", "display is too dark", "can't see the screen"].iter().any(|p| l.contains(p)) {
            return Some("increase the brightness".into());
        }
    }

    // --- slow PC (read-only); "which should I upgrade?" asks for advice
    if !has(&["should", "upgrade", "buy", "which"]) && has(&["slow", "sluggish", "laggy", "lagging", "hanging"]) && has(&["pc", "computer", "laptop", "system", "machine"]) {
        return Some("why is my pc slow".into());
    }

    if yes_no_question || tanglish_question {
        return None;
    }
    // Conditional, hedged or narrated sentences are not instructions.
    if has(&["if", "when", "later", "tomorrow", "yesterday", "after", "before", "maybe", "should", "was", "were", "already", "but"]) {
        return None;
    }

    // --- snap this/it left/right
    let dir = if has(&["left"]) && !has(&["right"]) {
        Some("left")
    } else if has(&["right"]) && !has(&["left"]) {
        Some("right")
    } else {
        None
    };
    if let Some(d) = dir {
        let verb = has(&["snap", "move", "put", "push", "dock", "vai", "podu", "maathu", "nagarthu"]);
        let this = has(&["this", "idha", "idhai", "idhu", "ithu", "ithai", "window"]);
        let it_ = has(&["it", "that", "adha", "adhai", "adhu"]);
        if verb && (this || it_) {
            return Some(format!("snap {} {d}", if this { "this" } else { "it" }));
        }
    }

    // --- new note
    let open_verb_en = ["open", "launch", "start", "get", "need", "want", "use", "give", "create", "make", "take", "begin", "fire", "pull", "load"];
    let open_verb_ta = ["pannu", "thira", "panni"];
    // English: the verb comes before the note ("the note is open" is a
    // description, e.g. ZENO's own reply); Tanglish: "... open pannu".
    if let Some(obj) = pos(&["note", "notes", "notepad"]) {
        if has(&["new", "blank", "empty", "fresh"]) {
            let en = words[..obj].iter().any(|w| open_verb_en.contains(w));
            let ta = words[obj..].iter().any(|w| open_verb_ta.contains(w));
            if en || ta {
                return Some("open notepad".into());
            }
        }
    }

    // --- open an app: English verb before the app; Tanglish app before "open pannu"/"thira".
    let cat = crate::adapters::desktop::catalog();
    let mut found: Option<(usize, &'static str)> = None;
    'scan: for n in (1..=3).rev() {
        for i in 0..words.len().saturating_sub(n - 1) {
            let phrase = words[i..i + n].join(" ");
            if let Some(a) = cat.iter().find(|a| a.aliases.contains(&phrase.as_str()) || a.id == phrase) {
                found = Some((i, a.id));
                break 'scan;
            }
        }
    }
    let (app_at, app) = found?;
    let en_verb_before = words[..app_at].iter().any(|w| open_verb_en.contains(w));
    let ta_verb_after = words[app_at..].iter().any(|w| open_verb_ta.contains(w)) && words[app_at..].iter().any(|w| *w == "open" || *w == "thira");
    let ta_thira = words[app_at..].contains(&"thira");
    if en_verb_before || ta_verb_after || ta_thira {
        return Some(format!("open {}", if app == "notepad" { "notepad" } else { app }));
    }
    None
}

/// Read-only "what is running / what are you doing" questions in English,
/// Tanglish and (loosely, phonetically) Tamil script.
pub fn is_status_question(raw: &str) -> bool {
    static EN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?ix)^(?:
                (?:what|which)(?:'s|\s+is|\s+are)?\s+(?:the\s+)?(?:current\s+)?(?:task|tasks|thing)?\s*(?:is\s+|are\s+)?(?:still\s+|currently\s+)?(?:running|going\s+on|happening|in\s+progress)(?:\s+(?:now|right\s+now))?
              | what\s+(?:task|are\s+you)\s+(?:is\s+)?(?:doing|working\s+on|running)(?:\s+(?:now|right\s+now))?
              | what(?:'re|\s+are)\s+you\s+(?:doing|working\s+on|up\s+to)(?:\s+(?:now|right\s+now))?
              | (?:is\s+)?(?:any|anything|any\s+task)\s+(?:still\s+)?running
              | is\s+(?:there\s+)?(?:a\s+|any\s+)?task\s+running
              | are\s+you\s+(?:busy|working|done)
              | what\s+are\s+you\s+busy\s+with
              | tell\s+me\s+what(?:'s|\s+is)\s+(?:still\s+)?running
              | is\s+(?:a|any|the)\s+task\s+(?:still\s+)?(?:in\s+progress|running)
              | (?:current|running)\s+task(?:s)?
              | (?:task\s+)?status
              | what'?s\s+(?:the\s+)?status
            )$",
        )
        .unwrap()
    });
    let n = lower_norm(&strip_lead(raw));
    let n = strip_tail(&n);
    if n.contains("job") || n.contains("background") || n.contains("playing") || n.contains("song") {
        return false; // "what jobs are running" lists background jobs; media has its own
    }
    if EN.is_match(&n) {
        return true;
    }
    // Tanglish and Tamil script (transliterated): "ippo enna task running-la
    // irukku", "enna velai nadakkudhu", "nee enna panra".
    let t = if has_tamil(raw) { tamil_to_tanglish(raw) } else { raw.to_string() };
    let t = t.to_lowercase();
    let words: Vec<&str> = t.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let asks = words.iter().any(|w| matches!(*w, "enna" | "endha" | "edhu" | "ethu" | "yenna"));
    let task_word = words.iter().any(|w| w.starts_with("task") || w.starts_with("thaas") || w.starts_with("taas") || w.starts_with("daas") || w.starts_with("velai"));
    let running_word = words.iter().any(|w| {
        w.starts_with("run") || w.starts_with("ran") || w.starts_with("nadak") || w.starts_with("odu") || w.starts_with("pannitu")
    });
    let doing = t.contains("enna panra") || t.contains("enna pannitu") || t.contains("enna pannureenga") || t.contains("enna panreenga");
    asks && (task_word || doing || (running_word && words.len() <= 6))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_levels_feelings_and_advice() {
        assert_eq!(slot_command("it's too loud in here, bring the sound down to twenty").as_deref(), Some("set the volume to 20"));
        assert_eq!(slot_command("the volume is too loud, take it down").as_deref(), Some("volume down"));
        assert_eq!(slot_command("could you make the screen a bit easier on my eyes").as_deref(), Some("lower the brightness"));
        assert_eq!(slot_command("which one should i upgrade if my laptop is slow with many browser tabs"), None);
        assert_eq!(slot_command("my laptop is slow today").as_deref(), Some("why is my pc slow"));
        assert_eq!(slot_command("make it audible again").as_deref(), Some("unmute"));
        assert_eq!(slot_command("get the calculator and a notepad onto my screen so i can work out my expenses").as_deref(), Some("open calculator and open notepad"));
        assert_eq!(slot_command("put this on the screen"), None);
    }

    #[test]
    fn transliteration_basics() {
        assert_eq!(transliterate("நோட்பேட்"), "noodpeed");
        assert_eq!(transliterate("தாஸ்க்கு"), "thaaskku");
        assert_eq!(transliterate("ரண்டில்"), "randil");
        assert_eq!(transliterate("ஃபைல்"), "fail");
    }

    #[test]
    fn tamil_lexicon_and_suffixes() {
        assert_eq!(tamil_to_tanglish("கால்குலேட்டர் ஓபன் பண்ணுங்க"), "calculator open pannu");
        assert_eq!(tamil_to_tanglish("நோட்பேட்க்கு போ"), "notepad-ku po");
        assert_eq!(tamil_to_tanglish("இப்போ என்ன தாஸ்க்கு ரண்டில் இருக்கிறது?"), "ippo enna task randil irukku");
    }

    #[test]
    fn negation_is_never_rewritten() {
        assert!(rewrites("don't open notepad").is_empty());
        assert!(rewrites("please do not open the calculator").is_empty());
        assert!(rewrites("calculator open panna venaam").is_empty());
        assert!(rewrites("நோட்பேட் ஓபன் பண்ண வேண்டாம்").is_empty());
    }

    #[test]
    fn lead_strip_keeps_literal_tail_exact() {
        let r = rewrites("Can you please open Notepad and type See You Now please");
        assert_eq!(r[0], Rewrite { text: "open Notepad and type See You Now please".into(), lossy: false, from_tamil: false });
    }

    #[test]
    fn status_questions() {
        for s in [
            "What task is running now?",
            "what's running",
            "what are you doing right now",
            "is anything running",
            "are you busy",
            "current task",
            "இப்போ என்ன தாஸ்க்கு ரண்டில் இருக்கிறது?",
            "இப்போ என்ன தாஸ்பியிரண்ணில் இருக்கிறது.",
            "ippo enna task running-la irukku",
            "enna velai nadakkudhu",
            "nee enna panra",
        ] {
            assert!(is_status_question(s), "{s}");
        }
        for s in ["what jobs are running", "what's playing", "open notepad", "enna paatu", "what is the volume", "running shoes"] {
            assert!(!is_status_question(s), "{s}");
        }
    }
}
