//! Multilingual concept extraction (parser 2.0).
//!
//! English, Tamil script and romanized Tamil (Tanglish) are mapped word by
//! word onto a small set of language-independent concepts ("open", "left",
//! "numbers", "it", a number, an app, a name …) by a general lexicon of
//! stems, suffixes and particles. Frames over those concepts then produce a
//! canonical command that the strict deterministic parser understands. No
//! sentence is matched as a whole; word order is free (Tamil is
//! verb-final), which is why concept frames are used.
//!
//! Safety (same rules as `nlu`):
//! * Only used when the strict parser did not understand the utterance.
//! * Negated requests ("don't open …", "… vendaam", "… திறக்காதே") never
//!   produce an action.
//! * Frames never carry free user text into typing or file names. The only
//!   names taken from the utterance are project and recipient names, which
//!   are resolved against saved aliases/contacts and always go through the
//!   normal grants and reviews.

use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum C {
    Open,
    Show,
    Stop,
    Pause,
    Move,
    Put,
    Choose,
    Zoom,
    Scroll,
    Find,
    Send,
    Tell,
    Speak,
    Continue,
    Preview,
    Arrange,
    Neg,
    Check,
    Slow,
    Explain,
    Example,
    Only,
    All,
    Work,
    Still,
    Running,
    Finish,
    Download,
    Today,
    Pdf,
    Files,
    Invoice,
    Month,
    Battery,
    HowMuch,
    Percent,
    What,
    Why,
    How,
    Numbers,
    Grid,
    Square,
    Window,
    Display,
    Left,
    Right,
    Up,
    Down,
    Page,
    Beside,
    It,
    This,
    Music,
    Project,
    Draft,
    Zeno,
    Correct,
    Language,
    Tamil,
    English,
    Tanglish,
    FromNow,
    Session,
    Short,
    Repeat,
    If,
    Would,
    Restart,
    Greeting,
    HowAreYou,
    Difference,
    Doing,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Concepts {
    pub set: BTreeSet<C>,
    /// Cardinal numbers in order of appearance.
    pub numbers: Vec<u32>,
    /// Ordinals ("second", "fourth", "இரண்டாவது").
    pub ordinals: Vec<u32>,
    /// Catalog app ids mentioned.
    pub apps: Vec<String>,
    /// Editor named ("vscode", "antigravity").
    pub editor: Option<String>,
    /// Words that were not understood (lower case, Latin; Tamil
    /// transliterated), kept for names (projects, recipients).
    pub unknown: Vec<String>,
    /// A name marked with a dative suffix ("Arun-ku", "அருணுக்கு").
    pub to_name: Option<String>,
    pub tamil_script: bool,
    pub tanglish: bool,
}

impl Concepts {
    pub fn has(&self, c: C) -> bool {
        self.set.contains(&c)
    }
    pub fn any(&self, cs: &[C]) -> bool {
        cs.iter().any(|c| self.has(*c))
    }
    pub fn all(&self, cs: &[C]) -> bool {
        cs.iter().all(|c| self.has(*c))
    }
}

/// Commands whose concept frame is more specific than what the strict
/// grammar would read ("open Notepad beside it", "Stayzy project in VS
/// Code", a month preview): the canonical form wins over the strict parse.
pub fn specific(raw: &str) -> Option<String> {
    let c = extract(raw);
    let cmd = canonical(raw)?;
    let beside = c.has(C::Beside) && c.has(C::Open) && cmd.contains(" beside ");
    let project = c.has(C::Project) && c.editor.is_some();
    let preview = cmd.starts_with("preview ");
    (beside || project || preview).then_some(cmd)
}

/// The language the user spoke (for replies).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpokenLang {
    English,
    Tamil,
    Tanglish,
}

impl SpokenLang {
    pub fn code(self) -> &'static str {
        match self {
            SpokenLang::English => "en",
            SpokenLang::Tamil => "ta",
            SpokenLang::Tanglish => "tanglish",
        }
    }
    pub fn from_code(s: &str) -> Option<Self> {
        match s {
            "en" | "english" => Some(SpokenLang::English),
            "ta" | "tamil" => Some(SpokenLang::Tamil),
            "tanglish" => Some(SpokenLang::Tanglish),
            _ => None,
        }
    }
}

/// Romanized Tamil particles and verbs that mark Tanglish speech.
const TANGLISH_MARKERS: &[&str] = &[
    "pannu", "pannunga", "panna", "pannuvanu", "pannuven", "irukku", "irukka", "irukkiya", "enna", "sollu", "sollunga", "adha", "adhu",
    "adhukku", "adhula", "idha", "idhu", "indha", "vendaam", "venaam", "konjam", "evlo", "eppadi", "mattum", "kaattu", "vai", "podu",
    "mudinjadhum", "aagum", "aagattum", "illa", "inimel", "pesu", "romba", "innum", "innikki", "vandha", "keezha", "mela", "rendu",
    "pakkathula", "ellathayum", "pesaradha", "panra", "vechu", "thira", "po", "vanakkam", "nalla", "seri", "ippo", "unakku", "enakku",
];

fn strip_suffix_latin(w: &str) -> &str {
    // "downloads-la", "arun-ku", "song-a", "ram-ukkum", "vs code-la"
    for s in ["-ukkum", "-kkum", "-ukku", "-kku", "-ku", "-la", "-le", "-ah", "-a", "-ai", "-oda", "-ode", "-ula"] {
        if let Some(x) = w.strip_suffix(s) {
            if !x.is_empty() {
                return x;
            }
        }
    }
    w
}

fn has_dative_latin(w: &str) -> bool {
    w.ends_with("-ku") || w.ends_with("-kku") || w.ends_with("-ukku")
}

/// Latin word (lower case, suffix stripped) -> concepts.
fn latin(w: &str) -> Vec<C> {
    use C::*;
    let v: &[C] = match w {
        "open" | "launch" | "start" | "thira" | "thirakka" | "bring" => &[Open],
        "show" | "display" | "kaattu" | "list" => &[Show],
        "stop" | "nirutthu" | "niruthu" | "cancel" | "halt" => &[Stop],
        "pause" => &[Pause],
        "move" | "send-to" => &[Move],
        "put" | "place" | "vai" | "vaiyi" | "podu" | "keep" => &[Put],
        "choose" | "select" | "pick" => &[Choose],
        "zoom" => &[Zoom],
        "scroll" => &[Scroll],
        "find" | "search" | "look" => &[Find],
        "send" => &[Send],
        "tell" | "sollu" | "sollunga" | "let" | "notify" => &[Tell],
        "speak" | "talk" | "talking" | "pesu" | "pesaradha" | "speaking" | "pesuradha" => &[Speak],
        "continue" | "keep-working" | "thodaru" => &[Continue],
        "working" => &[Work, Continue],
        "preview" => &[Preview],
        "arrange" | "group" | "organize" | "organise" => &[Arrange],
        "don't" | "dont" | "not" | "never" | "vendaam" | "venaam" | "vendam" | "koodathu" => &[Neg],
        "check" | "diagnose" => &[Check],
        "slow" | "sluggish" | "laggy" => &[Slow],
        "explain" | "describe" | "meaning" => &[Explain],
        "example" | "examples" => &[Example],
        "only" | "mattum" | "just" => &[Only],
        "all" | "everything" | "ellathayum" | "ellaam" | "ellathaiyum" => &[All],
        "work" | "job" | "jobs" | "task" | "tasks" | "velai" => &[Work],
        "still" | "innum" => &[Still],
        "running" | "running-la" => &[Running],
        "finish" | "finishes" | "finished" | "done" | "mudinjadhum" | "complete" | "completes" => &[Finish],
        "download" | "downloads" => &[Download],
        "today" | "today's" | "todays" | "innikki" | "inniki" => &[Today],
        "pdf" | "pdfs" => &[Pdf],
        "file" | "files" => &[Files],
        "invoice" | "invoices" => &[Invoice],
        "month" | "months" | "month-wise" | "monthly" => &[Month],
        "battery" | "charge" => &[Battery],
        "evlo" | "much" => &[HowMuch],
        "percent" | "percentage" => &[Percent],
        "what" | "enna" | "what's" | "whats" => &[What],
        "why" | "yen" | "yaen" => &[Why],
        "how" | "eppadi" => &[How],
        "numbers" | "number" => &[Numbers],
        "grid" => &[Grid],
        "square" | "box" | "cell" => &[Square],
        "window" => &[Window],
        "monitor" | "screen" => &[Display],
        "left" => &[Left],
        "right" => &[Right],
        "up" | "mela" | "mele" => &[Up],
        "down" | "keezha" | "keezhe" => &[Down],
        "page" | "pages" => &[Page],
        "beside" | "next" | "pakkathula" | "alongside" => &[Beside],
        "it" | "adha" | "adhu" | "adhukku" | "adhula" | "that" | "those" | "them" => &[It],
        "this" | "idha" | "idhu" | "indha" | "these" | "here" => &[This],
        "music" | "song" | "paatu" | "pattu" | "playback" => &[Music],
        "project" => &[Project],
        "draft" => &[Draft],
        "zeno" | "xeno" | "zino" => &[Zeno],
        "actually" | "instead" | "illa" | "no" => &[Correct],
        "language" => &[Language],
        "tamil" | "tamil-la" | "thamizh" => &[Tamil],
        "english" => &[English],
        "tanglish" => &[Tanglish],
        "inimel" | "onwards" => &[FromNow],
        "chat" | "conversation" | "session" => &[Session],
        "shorter" | "briefly" | "short" | "summary" | "summarize" | "chinnadha" => &[Short],
        "repeat" | "again" => &[Repeat],
        "if" | "panna" => &[If],
        "would" | "aagum" | "happen" | "happens" => &[Would],
        "restart" | "restarted" | "reboot" => &[Restart],
        "morning" | "hello" | "hi" | "hey" | "vanakkam" | "evening" | "afternoon" | "night" => &[Greeting],
        "irukka" | "irukkiya" => &[HowAreYou],
        "difference" | "differ" | "vs" | "versus" => &[Difference],
        "panra" | "doing" => &[Doing],
        _ => &[],
    };
    v.to_vec()
}

fn number_word(w: &str) -> Option<u32> {
    let n = match w {
        "one" | "onnu" | "oru" => 1,
        "two" | "rendu" | "irandu" => 2,
        "three" | "moonu" => 3,
        "four" | "naalu" => 4,
        "five" | "anju" => 5,
        "six" | "aaru" => 6,
        "seven" | "ezhu" => 7,
        "eight" | "ettu" => 8,
        "nine" | "onbadhu" => 9,
        "ten" | "pathu" => 10,
        "eleven" => 11,
        "twelve" | "pannendu" => 12,
        _ => return w.parse().ok().filter(|n| *n <= 999),
    };
    Some(n)
}

fn ordinal_word(w: &str) -> Option<u32> {
    Some(match w {
        "first" | "1st" | "modhal" => 1,
        "second" | "2nd" | "rendavathu" | "rendaavathu" => 2,
        "third" | "3rd" => 3,
        "fourth" | "4th" | "naalavathu" => 4,
        "fifth" | "5th" => 5,
        "sixth" | "6th" => 6,
        "seventh" | "7th" => 7,
        "eighth" | "8th" => 8,
        "ninth" | "9th" => 9,
        _ => return None,
    })
}

/// Tamil-script stems (prefix match on the word, longest first) -> concepts.
/// Words are matched after removing case and plural suffixes.
const TAMIL_STEMS: &[(&str, &[C])] = &[
    ("திறக்காதே", &[C::Open, C::Neg]),
    ("திறக்க", &[C::Open]),
    ("திறந்", &[C::Open]),
    ("திற", &[C::Open]),
    ("காட்டு", &[C::Show]),
    ("காண்பி", &[C::Show]),
    ("நிறுத்தி", &[C::Pause]),
    ("நிறுத்து", &[C::Stop]),
    ("நகர்த்தாதே", &[C::Move, C::Neg]),
    ("நகர்த்து", &[C::Move]),
    ("மாற்று", &[C::Move]),
    ("தேர்வு", &[C::Choose]),
    ("பெரிதாக்கு", &[C::Zoom]),
    ("கீழே", &[C::Down, C::Scroll]),
    ("மேலே", &[C::Up, C::Scroll]),
    ("இடது", &[C::Left]),
    ("வலது", &[C::Right]),
    ("பக்கங்க", &[C::Page]),
    ("பக்கத்தில்", &[C::Beside]),
    ("எண்", &[C::Numbers]),
    ("கட்டம்", &[C::Grid]),
    ("கட்டத்", &[C::Square]),
    ("சாளர", &[C::Window]),
    ("திரை", &[C::Display]),
    ("பாட்ட", &[C::Music]),
    ("பாட்டு", &[C::Music]),
    ("பேட்டரி", &[C::Battery]),
    ("சார்ஜ்", &[C::Battery]),
    ("பதிவிறக்க", &[C::Download]),
    ("இன்றைய", &[C::Today]),
    ("இன்னிக்கு", &[C::Today]),
    ("கோப்பு", &[C::Files]),
    ("கோப்பை", &[C::Files]),
    ("பி.டி.எஃப்", &[C::Pdf]),
    ("ரசீத", &[C::Invoice]),
    ("ரசீது", &[C::Invoice]),
    ("மட்டும்", &[C::Only]),
    ("ஜீனோ", &[C::Zeno]),
    ("எல்லா", &[C::All]),
    ("வேலை", &[C::Work]),
    ("பேசுவதை", &[C::Speak]),
    ("பேசு", &[C::Speak]),
    ("தொடரு", &[C::Continue]),
    ("அனுப்பு", &[C::Send]),
    ("வரைவ", &[C::Draft]),
    ("மாதப்படி", &[C::Month, C::Arrange]),
    ("மாத", &[C::Month]),
    ("பிரி", &[C::Arrange]),
    ("எப்படி", &[C::How]),
    ("என்ன", &[C::What]),
    ("ஏன்", &[C::Why]),
    ("எவ்வளவு", &[C::HowMuch]),
    ("எத்தனை", &[C::HowMuch]),
    ("சதவீத", &[C::Percent]),
    ("மெதுவாக", &[C::Slow]),
    ("மெதுவா", &[C::Slow]),
    ("கணினி", &[C::Window]),
    ("அதற்கு", &[C::It]),
    ("அதை", &[C::It]),
    ("அது", &[C::It]),
    ("அந்த", &[C::It]),
    ("அவற்றில்", &[C::It]),
    ("இவற்றை", &[C::This]),
    ("இந்தச்", &[C::This]),
    ("இந்த", &[C::This]),
    ("இதை", &[C::This]),
    ("வேண்டாம்", &[C::Correct, C::Neg]),
    ("திட்ட", &[C::Project]),
    ("தமிழ", &[C::Tamil]),
    ("ஆங்கில", &[C::English]),
    ("இனிமேல்", &[C::FromNow]),
    ("உரையாடல", &[C::Session]),
    ("விளக்கு", &[C::Explain]),
    ("உதாரண", &[C::Example]),
    ("வித்தியாச", &[C::Difference]),
    ("மறுதொடக்க", &[C::Restart]),
    ("நடக்கும்", &[C::Would]),
    ("செய்தால்", &[C::If]),
    ("வணக்கம்", &[C::Greeting]),
    ("இருக்கிறாய்", &[C::HowAreYou]),
    ("இருக்கீங்க", &[C::HowAreYou]),
    ("சுருக்கமா", &[C::Short]),
    ("சுருக்கமாக", &[C::Short]),
    ("சொல்", &[C::Tell]),
    ("முடிந்த", &[C::Finish]),
    ("இப்போ", &[C::Still]),
    ("இன்னும்", &[C::Still]),
    ("நடந்துகிட்டு", &[C::Running]),
    ("நடக்கிறது", &[C::Running]),
    ("வை", &[C::Put]),
    ("போ", &[C::Move]),
    ("போடு", &[C::Put]),
    ("செய்", &[]),
];

const TAMIL_ORDINALS: &[(&str, u32)] = &[("முதல்", 1), ("இரண்டாவது", 2), ("மூன்றாவது", 3), ("நான்காவது", 4), ("ஐந்தாவது", 5)];
const TAMIL_NUMBERS: &[(&str, u32)] = &[
    ("ஒன்று", 1),
    ("ஒரு", 1),
    ("இரண்டு", 2),
    ("மூன்று", 3),
    ("நான்கு", 4),
    ("ஐந்து", 5),
    ("ஆறு", 6),
    ("ஏழு", 7),
    ("எட்டு", 8),
    ("ஒன்பது", 9),
    ("பத்து", 10),
    ("பன்னிரண்டை", 12),
    ("பன்னிரண்டு", 12),
];

/// Dative and case suffixes on Tamil names (அருணுக்கு -> அருண்).
fn tamil_dative_name(w: &str) -> Option<String> {
    for s in ["ுக்கு", "க்கு"] {
        if let Some(stem) = w.strip_suffix(s) {
            if !stem.is_empty() {
                let stem = if s == "ுக்கு" { format!("{stem}்") } else { stem.to_string() };
                return Some(stem);
            }
        }
    }
    None
}

fn add_app(out: &mut Concepts, w: &str) -> bool {
    if w.len() < 3 {
        return false;
    }
    if let Some(a) = crate::adapters::desktop::resolve_app(w) {
        if !out.apps.contains(&a.id.to_string()) {
            out.apps.push(a.id.to_string());
        }
        return true;
    }
    false
}

/// Extract concepts from an utterance in any of the three languages.
pub fn extract(raw: &str) -> Concepts {
    let mut out = Concepts { tamil_script: crate::nlu::has_tamil(raw), ..Default::default() };
    let lower = raw.to_lowercase().replace(['’', '‘'], "'");
    // Multi-word editors first.
    for (needle, id) in [("vs code", "vscode"), ("vscode", "vscode"), ("visual studio code", "vscode"), ("வி.எஸ். கோட", "vscode"), ("antigravity", "antigravity")] {
        if lower.contains(needle) {
            out.editor = Some(id.into());
        }
    }
    let cleaned: String = lower.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '\'' || c == '.' || ('\u{0B80}'..='\u{0BFF}').contains(&c) { c } else { ' ' }).collect();
    let mut tanglish_hits = 0;
    for tok in cleaned.split_whitespace() {
        let tok = tok.trim_matches(|c: char| c == '.' || c == '-' || c == '\'');
        if tok.is_empty() {
            continue;
        }
        if crate::nlu::has_tamil(tok) {
            if let Some((_, n)) = TAMIL_ORDINALS.iter().find(|(w, _)| tok.starts_with(w)) {
                out.ordinals.push(*n);
                continue;
            }
            if let Some((_, n)) = TAMIL_NUMBERS.iter().find(|(w, _)| tok == *w || tok.starts_with(w) && w.chars().count() >= 4) {
                out.numbers.push(*n);
                continue;
            }
            let mut stems: Vec<&(&str, &[C])> = TAMIL_STEMS.iter().filter(|(s, _)| tok.starts_with(s)).collect();
            stems.sort_by_key(|(s, _)| std::cmp::Reverse(s.len()));
            if let Some((_, cs)) = stems.first() {
                out.set.extend(cs.iter().copied());
                continue;
            }
            // App names spoken in Tamil script, with case endings (நோட்பேடைத்).
            if let Some(app) = crate::adapters::desktop::catalog().into_iter().find(|a| {
                a.aliases.iter().any(|al| crate::nlu::has_tamil(al) && tok.starts_with(al.trim_end_matches('்')) && al.chars().count() >= 4)
            }) {
                if !out.apps.contains(&app.id.to_string()) {
                    out.apps.push(app.id.to_string());
                }
                continue;
            }
            // Loanwords spoken in Tamil script.
            let latin = crate::nlu::transliterate(tok);
            if add_app(&mut out, &latin) {
                continue;
            }
            if let Some(name) = tamil_dative_name(tok) {
                out.to_name = Some(crate::nlu::transliterate(&name));
                continue;
            }
            out.unknown.push(latin);
            continue;
        }
        if TANGLISH_MARKERS.contains(&tok) {
            tanglish_hits += 1;
        }
        if has_dative_latin(tok) {
            let n = strip_suffix_latin(tok);
            if latin(n).is_empty() && number_word(n).is_none() && crate::adapters::desktop::resolve_app(n).is_none() && n.len() >= 2 {
                out.to_name = Some(n.to_string());
            }
        }
        let w = strip_suffix_latin(tok);
        if let Some(n) = ordinal_word(w) {
            out.ordinals.push(n);
            continue;
        }
        if let Some(n) = number_word(w) {
            out.numbers.push(n);
            continue;
        }
        let cs = latin(w);
        if !cs.is_empty() {
            out.set.extend(cs);
            // "open" etc. may also be app names ("paint") — fall through only for nouns.
            continue;
        }
        if add_app(&mut out, w) {
            continue;
        }
        out.unknown.push(w.to_string());
    }
    // Two-word app names ("file explorer", "google chrome").
    for app in crate::adapters::desktop::catalog() {
        for al in app.aliases.iter().filter(|a| a.contains(' ')) {
            if lower.contains(al) && !out.apps.contains(&app.id.to_string()) {
                out.apps.push(app.id.to_string());
            }
        }
    }
    out.tanglish = !out.tamil_script && tanglish_hits > 0;
    out
}

/// Which language to answer in, from how the user spoke.
pub fn spoken_language(raw: &str) -> SpokenLang {
    let c = extract(raw);
    if c.tamil_script {
        SpokenLang::Tamil
    } else if c.tanglish {
        SpokenLang::Tanglish
    } else {
        SpokenLang::English
    }
}

fn side(c: &Concepts) -> Option<&'static str> {
    match (c.has(C::Left), c.has(C::Right)) {
        (true, false) => Some("left"),
        (false, true) => Some("right"),
        _ => None,
    }
}

fn num_word(n: u32) -> String {
    n.to_string()
}

/// A canonical English command for the strict parser, or None. Never used
/// for negated requests.
pub fn canonical(raw: &str) -> Option<String> {
    let c = extract(raw);
    // A preview never writes, so "show me how … don't move them yet" is fine.
    if c.has(C::Month) && c.any(&[C::Preview, C::Arrange]) {
        return Some("preview grouping by month".into());
    }
    if c.has(C::Neg) && !c.has(C::Correct) {
        return None;
    }
    // A correction ("actually / illa / வேண்டாம், … left") is handled by the
    // caller; here it maps to the same command without the marker.
    let first_num = c.numbers.first().copied();
    let first_ord = c.ordinals.first().copied();
    // Numbers / grid / zoom / choose.
    if c.has(C::Numbers) && c.has(C::Show) && first_num.is_none() {
        return Some("show numbers".into());
    }
    if c.has(C::Grid) && c.any(&[C::Show, C::Put]) {
        return Some("show grid".into());
    }
    if c.has(C::Zoom) {
        if let Some(n) = first_ord.or(first_num).filter(|n| (1..=9).contains(n)) {
            return Some(format!("zoom into {}", num_word(n)));
        }
    }
    if c.has(C::Choose) {
        if let Some(n) = first_num.or(first_ord) {
            return Some(format!("choose {}", num_word(n)));
        }
    }
    // Scrolling.
    if c.has(C::Scroll) || (c.has(C::Page) && c.any(&[C::Down, C::Up])) {
        let dir = if c.has(C::Up) && !c.has(C::Down) { "up" } else { "down" };
        let n = first_num.unwrap_or(1).clamp(1, 20);
        return Some(format!("scroll {dir} {n} page{}", if n == 1 { "" } else { "s" }));
    }
    // Media.
    if c.has(C::Music) && c.any(&[C::Pause, C::Stop]) {
        return Some("pause the music".into());
    }
    // Battery and diagnostics (read only).
    if c.has(C::Battery) && c.any(&[C::HowMuch, C::Percent, C::What, C::Show]) || c.has(C::Battery) && c.set.len() <= 3 {
        return Some("battery status".into());
    }
    // "Which should I upgrade if my laptop is slow?" asks for advice.
    let l = raw.to_lowercase();
    let advice = ["should i", "should we", "which one", "which is better", "worth it", "upgrade", "buy", "vaangalaama", "vaanganum", "வாங்க"].iter().any(|w| l.contains(w));
    if c.has(C::Slow) && !advice {
        return Some("why is my pc slow".into());
    }
    // Files.
    if c.has(C::Month) && (c.has(C::Preview) || c.any(&[C::Arrange, C::Show])) {
        return Some("preview grouping by month".into());
    }
    if c.any(&[C::Pdf, C::Files]) && c.any(&[C::Show, C::Find]) && !c.has(C::Only) {
        let mut q = String::from("find");
        if c.has(C::Today) {
            q.push_str(" today's");
        }
        q.push_str(if c.has(C::Pdf) { " pdfs" } else { " files" });
        if c.has(C::Download) {
            q.push_str(" in downloads");
        }
        return Some(q);
    }
    if c.has(C::Only) && c.any(&[C::Show, C::It]) {
        if c.has(C::Invoice) {
            return Some("only show invoice".into());
        }
        if let Some(w) = c.unknown.iter().find(|w| w.len() >= 3) {
            return Some(format!("only show {w}"));
        }
    }
    // Watchers and status.
    if c.has(C::Download) && c.has(C::Finish) && c.any(&[C::Tell, C::Show]) {
        return Some("tell me when this download finishes".into());
    }
    if c.has(C::Work) && c.any(&[C::Still, C::Running, C::What]) || c.all(&[C::Still, C::Running]) {
        return Some("what is still running".into());
    }
    // Projects.
    if c.has(C::Project) || (c.editor.is_some() && c.has(C::Open)) {
        if let Some(name) = c.unknown.iter().find(|w| w.len() >= 3 && *w != "code") {
            let ed = match c.editor.as_deref() {
                Some("antigravity") => " in antigravity",
                Some(_) => " in vs code",
                None => "",
            };
            return Some(if ed.is_empty() { format!("open project {name}") } else { format!("open {name}{ed}") });
        }
    }
    // Messages: never sent; the executor shows a review.
    if c.has(C::Send) && c.has(C::Draft) {
        if let Some(n) = &c.to_name {
            return Some(format!("send this draft to {n}"));
        }
    }
    // Windows.
    if c.has(C::Beside) && c.has(C::Open) {
        if let (Some(app), Some(s)) = (c.apps.first(), side(&c)) {
            return Some(format!("open {app} beside it on the {s}"));
        }
    }
    if let Some(n) = first_ord.or(first_num) {
        if c.has(C::Display) && c.any(&[C::Move, C::Put]) {
            let t = if c.has(C::This) { "this" } else { "it" };
            return Some(format!("move {t} to display {n}"));
        }
    }
    if let Some(s) = side(&c) {
        if c.any(&[C::Put, C::Move, C::Correct]) || c.has(C::It) {
            let t = match (c.apps.first(), c.has(C::This), c.has(C::It)) {
                (Some(a), _, false) => a.clone(),
                (_, true, false) => "this".into(),
                _ => "it".into(),
            };
            return Some(format!("snap {t} {s}"));
        }
    }
    if c.has(C::Open) && c.apps.len() == 1 && !c.has(C::Beside) {
        return Some(format!("open {}", c.apps[0]));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_is_detected_per_utterance() {
        assert_eq!(spoken_language("Good morning, how are you?"), SpokenLang::English);
        assert_eq!(spoken_language("காலை வணக்கம், எப்படி இருக்கிறாய்?"), SpokenLang::Tamil);
        assert_eq!(spoken_language("Good morning Zeno, eppadi irukka?"), SpokenLang::Tanglish);
        assert_eq!(spoken_language("Calculator open pannu"), SpokenLang::Tanglish);
    }

    #[test]
    fn free_word_order_maps_to_canonical_commands() {
        let c = |s: &str| canonical(s);
        assert_eq!(c("Numbers kaattu").as_deref(), Some("show numbers"));
        assert_eq!(c("எண்களைக் காட்டு").as_deref(), Some("show numbers"));
        assert_eq!(c("Indha window-la grid kaattu").as_deref(), Some("show grid"));
        assert_eq!(c("நான்காவது கட்டத்தைப் பெரிதாக்கு").as_deref(), Some("zoom into 4"));
        assert_eq!(c("Rendu pages keezha scroll pannu").as_deref(), Some("scroll down 2 pages"));
        assert_eq!(c("இரண்டு பக்கங்கள் கீழே போ").as_deref(), Some("scroll down 2 pages"));
        assert_eq!(c("Song-a konjam pause pannu").as_deref(), Some("pause the music"));
        assert_eq!(c("Battery evlo irukku?").as_deref(), Some("battery status"));
        assert_eq!(c("Adha second monitor-ku move pannu").as_deref(), Some("move it to display 2"));
        assert_eq!(c("Indha draft-a Arun-ku send pannu").as_deref(), Some("send this draft to arun"));
    }

    #[test]
    fn negations_never_become_commands() {
        assert_eq!(canonical("Browser open panna vendaam"), None);
        assert_eq!(canonical("உலாவியைத் திறக்காதே"), None);
        assert_eq!(canonical("don't open notepad"), None);
    }
}
