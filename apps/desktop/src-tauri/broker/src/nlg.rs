//! Replies composed from facts (live state, measurements, task records) in
//! English, Tamil or Tanglish. Nothing here is a canned answer to a question:
//! every sentence states something ZENO measured or knows about its own
//! work, worded for the language the user is speaking. Wording varies so
//! ZENO doesn't sound like a recording.
//!
//! A conversation model (Ollama or a cloud provider the user chose) answers
//! open questions; these functions cover what ZENO itself knows, and work
//! offline.

use crate::adapters::desktop::SystemSnapshot;
use crate::concepts::SpokenLang;
use serde::Serialize;

/// Pick a wording variant (stable for a given seed, varied across replies).
fn pick<'a>(seed: u64, v: &[&'a str]) -> &'a str {
    v[(seed as usize) % v.len()]
}

pub fn seed() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos() as u64 / 1000).unwrap_or(0)
}

fn gb(mb: u64) -> f64 {
    mb as f64 / 1024.0
}

fn app_label(exe: &str) -> String {
    let n = exe.trim_end_matches(".exe").trim_end_matches(".EXE");
    match n.to_lowercase().as_str() {
        "msedge" => "Edge".into(),
        "chrome" => "Chrome".into(),
        "code" => "VS Code".into(),
        "explorer" => "File Explorer".into(),
        "msmpeng" => "Windows Defender".into(),
        "searchindexer" | "searchhost" => "Windows Search".into(),
        "dwm" => "the Windows desktop".into(),
        "memcompression" | "memory compression" => "memory compression".into(),
        _ => n.to_string(),
    }
}

/// What ZENO is doing right now (for "what are you doing?" / "enna panra?").
#[derive(Debug, Clone, Default)]
pub struct Activity {
    pub running: Vec<String>,
    pub last_task: Option<(String, String)>,
    pub pending_reminders: usize,
    pub next_reminder: Option<(String, String)>,
}

pub fn activity(a: &Activity, lang: SpokenLang, seed: u64) -> String {
    let mut out = String::new();
    match lang {
        SpokenLang::English => {
            if a.running.is_empty() {
                out.push_str(pick(seed, &["Nothing running right now, I'm ready.", "I'm free at the moment.", "All quiet here, ready when you are."]));
            } else {
                out.push_str(&format!("I'm working on {}: {}.", if a.running.len() == 1 { "one thing" } else { "a few things" }, a.running.join("; ")));
            }
            if let Some((t, s)) = &a.last_task {
                if a.running.is_empty() {
                    out.push_str(&format!(" Last I did: {t} ({s})."));
                }
            }
            if let Some((when, what)) = &a.next_reminder {
                out.push_str(&format!(" Next reminder at {when}: {what}."));
            }
        }
        SpokenLang::Tanglish => {
            if a.running.is_empty() {
                out.push_str(pick(seed, &["Ippo edhuvum odala, naan ready-a irukken.", "Free-a dhaan irukken, sollunga.", "Ippo summa dhaan irukken, enna pannanum?"]));
            } else {
                out.push_str(&format!("Ippo {} vela odudhu: {}.", a.running.len(), a.running.join("; ")));
            }
            if let (Some((t, s)), true) = (&a.last_task, a.running.is_empty()) {
                out.push_str(&format!(" Kadaisiya pannadhu: {t} ({s})."));
            }
            if let Some((when, what)) = &a.next_reminder {
                out.push_str(&format!(" Adutha reminder {when}-ku: {what}."));
            }
        }
        SpokenLang::Tamil => {
            if a.running.is_empty() {
                out.push_str(pick(seed, &["இப்போது எந்த வேலையும் நடக்கவில்லை, நான் தயாராக இருக்கிறேன்.", "இப்போது நான் சும்மாதான் இருக்கிறேன், என்ன செய்யட்டும்?"]));
            } else {
                out.push_str(&format!("இப்போது {} வேலை நடக்கிறது: {}.", a.running.len(), a.running.join("; ")));
            }
            if let (Some((t, s)), true) = (&a.last_task, a.running.is_empty()) {
                out.push_str(&format!(" கடைசியாகச் செய்தது: {t} ({s})."));
            }
            if let Some((when, what)) = &a.next_reminder {
                out.push_str(&format!(" அடுத்த நினைவூட்டல் {when}: {what}."));
            }
        }
    }
    out
}

/// Causes found in a measurement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Cause {
    MemoryFull,
    CpuBusy,
    DiskFull,
    GpuBusy,
    LowBattery,
}

pub fn causes(s: &SystemSnapshot) -> Vec<Cause> {
    let mem_pct = 100.0 * s.memory_used_mb as f64 / s.memory_total_mb.max(1) as f64;
    let mut c = Vec::new();
    if mem_pct > 85.0 {
        c.push(Cause::MemoryFull);
    }
    if s.cpu > 70.0 {
        c.push(Cause::CpuBusy);
    }
    if s.disks.iter().any(|d| d.total_gb > 0.0 && d.free_gb / d.total_gb < 0.1) {
        c.push(Cause::DiskFull);
    }
    if s.gpu.as_ref().map(|g| g.utilization >= 90).unwrap_or(false) {
        c.push(Cause::GpuBusy);
    }
    if s.on_battery == Some(true) && s.battery_percent.map(|b| b <= 20).unwrap_or(false) {
        c.push(Cause::LowBattery);
    }
    c
}

fn cause_text(c: Cause, lang: SpokenLang) -> &'static str {
    match (c, lang) {
        (Cause::MemoryFull, SpokenLang::English) => "memory is nearly full",
        (Cause::CpuBusy, SpokenLang::English) => "the CPU is very busy",
        (Cause::DiskFull, SpokenLang::English) => "a drive is almost full",
        (Cause::GpuBusy, SpokenLang::English) => "the GPU is fully loaded",
        (Cause::LowBattery, SpokenLang::English) => "the battery is low (Windows slows down to save power)",
        (Cause::MemoryFull, SpokenLang::Tanglish) => "RAM almost full-a irukku",
        (Cause::CpuBusy, SpokenLang::Tanglish) => "CPU romba busy-a irukku",
        (Cause::DiskFull, SpokenLang::Tanglish) => "oru drive kitta thatta full aagiduchu",
        (Cause::GpuBusy, SpokenLang::Tanglish) => "GPU full load-la odudhu",
        (Cause::LowBattery, SpokenLang::Tanglish) => "battery kammiya irukku (power save-ku Windows slow pannudhu)",
        (Cause::MemoryFull, SpokenLang::Tamil) => "நினைவகம் (RAM) கிட்டத்தட்ட நிரம்பிவிட்டது",
        (Cause::CpuBusy, SpokenLang::Tamil) => "CPU மிகவும் பிஸியாக உள்ளது",
        (Cause::DiskFull, SpokenLang::Tamil) => "ஒரு டிரைவ் கிட்டத்தட்ட நிரம்பிவிட்டது",
        (Cause::GpuBusy, SpokenLang::Tamil) => "GPU முழு சுமையில் இயங்குகிறது",
        (Cause::LowBattery, SpokenLang::Tamil) => "பேட்டரி குறைவாக உள்ளது (மின்சாரம் சேமிக்க Windows வேகத்தைக் குறைக்கிறது)",
    }
}

fn join(items: &[String], lang: SpokenLang) -> String {
    let and = match lang {
        SpokenLang::English => " and ",
        SpokenLang::Tanglish => ", adhoda ",
        SpokenLang::Tamil => ", மேலும் ",
    };
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [init @ .., last] => format!("{}{and}{last}", init.join(", ")),
    }
}

/// A measurement in words. `deep` = the "why is my PC slow" verdict first.
pub fn snapshot(s: &SystemSnapshot, deep: bool, lang: SpokenLang, seed: u64) -> String {
    let mem_pct = 100.0 * s.memory_used_mb as f64 / s.memory_total_mb.max(1) as f64;
    let secs = s.sample_ms as f64 / 1000.0;
    let busy: Vec<String> = s.top_cpu.iter().filter(|p| p.cpu >= 1.0).take(3).map(|p| format!("{} {:.0}%", app_label(&p.name), p.cpu)).collect();
    let topm = s.top_memory.first().map(|m| (app_label(&m.name), gb(m.memory_mb)));
    let low: Vec<String> = s.disks.iter().filter(|d| d.total_gb > 0.0 && d.free_gb / d.total_gb < 0.1).map(|d| format!("{} ({:.0} GB)", d.drive, d.free_gb)).collect();
    let cs = causes(s);
    let mut t = String::new();
    match lang {
        SpokenLang::English => {
            if deep {
                if cs.is_empty() {
                    t.push_str(pick(seed, &[&format!("Nothing stood out in {secs:.0} seconds. ")[..], &format!("Over {secs:.0} seconds nothing looked wrong. ")[..]]));
                } else {
                    t.push_str(&format!("Likely cause: {}. ", join(&cs.iter().map(|c| cause_text(*c, lang).to_string()).collect::<Vec<_>>(), lang)));
                }
            }
            t.push_str(&format!("CPU {:.0}% over {secs:.0} s, memory {:.1} of {:.1} GB ({mem_pct:.0}%).", s.cpu, gb(s.memory_used_mb), gb(s.memory_total_mb)));
            if !busy.is_empty() {
                t.push_str(&format!(" Busiest: {}.", busy.join(", ")));
            }
            if let Some((n, g)) = &topm {
                t.push_str(&format!(" Most memory: {n} ({g:.1} GB)."));
            }
            if !low.is_empty() {
                t.push_str(&format!(" Low on space: {}.", low.join(", ")));
            }
            match &s.gpu {
                Some(g) => t.push_str(&format!(" GPU {}: {}% busy, {} of {} MB.", g.name.replace("NVIDIA GeForce ", ""), g.utilization, g.memory_used_mb, g.memory_total_mb)),
                None => t.push_str(" No GPU telemetry on this PC."),
            }
            if let (Some(b), Some(on)) = (s.battery_percent, s.on_battery) {
                t.push_str(&format!(" Battery {b}%{}.", if on { ", on battery" } else { ", plugged in" }));
            }
        }
        SpokenLang::Tanglish => {
            if deep {
                if cs.is_empty() {
                    t.push_str(&format!("{secs:.0} second check pannen, periya problem edhuvum theriyala. "));
                } else {
                    t.push_str(&format!("Slow-ku kaaranam: {}. ", join(&cs.iter().map(|c| cause_text(*c, lang).to_string()).collect::<Vec<_>>(), lang)));
                }
            }
            t.push_str(&format!("CPU {:.0}%, RAM {:.1} GB / {:.1} GB use aagudhu ({mem_pct:.0}%).", s.cpu, gb(s.memory_used_mb), gb(s.memory_total_mb)));
            if !busy.is_empty() {
                t.push_str(&format!(" Adhigama CPU edukkaradhu: {}.", busy.join(", ")));
            }
            if let Some((n, g)) = &topm {
                t.push_str(&format!(" Adhigama RAM: {n} ({g:.1} GB)."));
            }
            if !low.is_empty() {
                t.push_str(&format!(" Space kammi: {}.", low.join(", ")));
            }
            if let Some(g) = &s.gpu {
                t.push_str(&format!(" GPU {}% busy.", g.utilization));
            }
            if let (Some(b), Some(on)) = (s.battery_percent, s.on_battery) {
                t.push_str(&format!(" Battery {b}%{}.", if on { ", charger-la illa" } else { ", charge aagudhu" }));
            }
        }
        SpokenLang::Tamil => {
            if deep {
                if cs.is_empty() {
                    t.push_str(&format!("{secs:.0} வினாடிகள் சோதித்தேன்; குறிப்பிடத்தக்க பிரச்சனை எதுவும் தெரியவில்லை. "));
                } else {
                    t.push_str(&format!("மெதுவாக இருப்பதற்கான காரணம்: {}. ", join(&cs.iter().map(|c| cause_text(*c, lang).to_string()).collect::<Vec<_>>(), lang)));
                }
            }
            t.push_str(&format!("CPU பயன்பாடு {:.0}%, நினைவகம் {:.1} GB / {:.1} GB ({mem_pct:.0}%).", s.cpu, gb(s.memory_used_mb), gb(s.memory_total_mb)));
            if !busy.is_empty() {
                t.push_str(&format!(" அதிக CPU எடுப்பவை: {}.", busy.join(", ")));
            }
            if let Some((n, g)) = &topm {
                t.push_str(&format!(" அதிக நினைவகம்: {n} ({g:.1} GB)."));
            }
            if !low.is_empty() {
                t.push_str(&format!(" இடம் குறைவு: {}.", low.join(", ")));
            }
            if let Some(g) = &s.gpu {
                t.push_str(&format!(" GPU {}% பயன்பாட்டில் உள்ளது.", g.utilization));
            }
            if let (Some(b), Some(on)) = (s.battery_percent, s.on_battery) {
                t.push_str(&format!(" பேட்டரி {b}%{}.", if on { ", சார்ஜரில் இல்லை" } else { ", சார்ஜ் ஆகிறது" }));
            }
        }
    }
    t
}

/// The biggest app the owner could close. Never a part of Windows, a security
/// service, a browser engine inside other apps, or ZENO's own processes.
fn worth_closing(s: &SystemSnapshot) -> Option<&crate::adapters::desktop::ProcUse> {
    const NOT_APPS: &[&str] = &[
        "msedgewebview2", "msmpeng", "mssense", "dwm", "explorer", "svchost", "system", "registry", "memcompression", "memory compression", "csrss", "wininit", "winlogon", "services", "lsass", "searchindexer", "searchhost",
        "startmenuexperiencehost", "shellexperiencehost", "textinputhost", "ctfmon", "sihost", "taskhostw", "runtimebroker", "applicationframehost", "audiodg", "conhost", "fontdrvhost", "wmiprvse", "ollama", "ollama_llama_server", "llama-server", "zeno-desktop", "zeno-cli", "python",
    ];
    s.top_memory.iter().find(|m| !NOT_APPS.contains(&m.name.to_lowercase().trim_end_matches(".exe")))
}

/// Proactive suggestions from a measurement: things the user may ask ZENO
/// to do next. Suggestions only; ZENO never acts on them by itself.
pub fn suggestions(s: &SystemSnapshot, lang: SpokenLang) -> Vec<String> {
    let mut out = Vec::new();
    for c in causes(s) {
        let line = match (c, lang) {
            (Cause::MemoryFull, SpokenLang::English) => worth_closing(s).map(|m| format!("Closing {} would free about {:.1} GB (say \"close {}\").", app_label(&m.name), gb(m.memory_mb), app_label(&m.name).to_lowercase())),
            (Cause::MemoryFull, SpokenLang::Tanglish) => worth_closing(s).map(|m| format!("{} close pannina {:.1} GB free aagum (\"close {}\" nu sollunga).", app_label(&m.name), gb(m.memory_mb), app_label(&m.name).to_lowercase())),
            (Cause::MemoryFull, SpokenLang::Tamil) => worth_closing(s).map(|m| format!("{}-ஐ மூடினால் சுமார் {:.1} GB விடுபடும்.", app_label(&m.name), gb(m.memory_mb))),
            (Cause::DiskFull, SpokenLang::English) => Some("Say \"what's taking space in Downloads\" and I'll show the biggest items.".into()),
            (Cause::DiskFull, SpokenLang::Tanglish) => Some("\"Downloads-la enna space edukkudhu\" nu kelunga, periya files kaattuven.".into()),
            (Cause::DiskFull, SpokenLang::Tamil) => Some("“Downloads-இல் எது இடத்தை எடுக்கிறது” என்று கேளுங்கள்; பெரிய கோப்புகளைக் காட்டுவேன்.".into()),
            (Cause::LowBattery, SpokenLang::English) => Some("Plug in the charger, or say \"switch to the power saver plan\".".into()),
            (Cause::LowBattery, SpokenLang::Tanglish) => Some("Charger podunga, illana \"power saver plan-ku maathu\" nu sollunga.".into()),
            (Cause::LowBattery, SpokenLang::Tamil) => Some("சார்ஜரை இணையுங்கள், அல்லது “power saver plan-க்கு மாற்று” என்று சொல்லுங்கள்.".into()),
            _ => None,
        };
        if let Some(l) = line {
            out.push(l);
        }
    }
    out
}

/// "I'm measuring for 30 seconds" in the user's language.
pub fn measuring(lang: SpokenLang, secs: u64) -> String {
    match lang {
        SpokenLang::English => format!("I'm measuring CPU, memory, disk and GPU for {secs} seconds. I'll tell you what I find; you can keep working."),
        SpokenLang::Tanglish => format!("Seri, {secs} second CPU, RAM, disk, GPU ellam check panren. Result vandha sollren; neenga unga vela continue pannunga."),
        SpokenLang::Tamil => format!("சரி, {secs} வினாடிகள் CPU, நினைவகம், டிஸ்க், GPU-ஐச் சோதிக்கிறேன். முடிவு வந்ததும் சொல்கிறேன்; நீங்கள் வேலையைத் தொடரலாம்."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::desktop::{DiskUse, ProcUse};

    fn snap() -> SystemSnapshot {
        SystemSnapshot {
            sample_ms: 30_000,
            cpu: 82.0,
            logical_cpus: 16,
            memory_used_mb: 7000,
            memory_total_mb: 7900,
            top_cpu: vec![ProcUse { name: "chrome.exe".into(), pid: 1, cpu: 41.0, memory_mb: 2150 }],
            top_memory: vec![ProcUse { name: "chrome.exe".into(), pid: 1, cpu: 41.0, memory_mb: 2150 }],
            disks: vec![DiskUse { drive: "C:".into(), free_gb: 12.0, total_gb: 237.0 }],
            gpu: None,
            battery_percent: Some(64),
            on_battery: Some(false),
            uptime_h: 3.0,
        }
    }

    #[test]
    fn the_same_measurement_in_three_languages() {
        let s = snap();
        let en = snapshot(&s, true, SpokenLang::English, 0);
        assert!(en.starts_with("Likely cause: memory is nearly full, the CPU is very busy and a drive is almost full."), "{en}");
        assert!(en.contains("Chrome 41%") && en.contains("6.8 of 7.7 GB"), "{en}");
        let ta = snapshot(&s, true, SpokenLang::Tamil, 0);
        assert!(ta.contains("நினைவகம்") && ta.contains("Chrome 41%") && ta.contains("82%"), "{ta}");
        let tg = snapshot(&s, true, SpokenLang::Tanglish, 0);
        assert!(tg.contains("RAM almost full-a irukku") && tg.contains("Chrome"), "{tg}");
        // Every number comes from the measurement.
        for t in [&en, &ta, &tg] {
            assert!(t.contains("82"), "{t}");
        }
    }

    #[test]
    fn suggestions_follow_the_causes_and_never_act() {
        let s = snap();
        let sg = suggestions(&s, SpokenLang::English);
        assert!(sg.iter().any(|x| x.contains("Closing Chrome would free about 2.1 GB")), "{sg:?}");
        assert!(sg.iter().any(|x| x.contains("what's taking space")), "{sg:?}");
        // Parts of Windows, security and ZENO's own engine are never offered.
        let mut own = snap();
        let app = own.top_memory[0].clone();
        own.top_memory = ["msedgewebview2.exe", "MsMpEng.exe", "explorer.exe", "ollama.exe"].iter().map(|n| crate::adapters::desktop::ProcUse { name: n.to_string(), ..app.clone() }).chain([app.clone()]).collect();
        let sg = suggestions(&own, SpokenLang::English);
        assert!(sg.iter().any(|x| x.contains("Closing Chrome")) && !sg.iter().any(|x| x.contains("webview") || x.contains("Defender") || x.contains("Explorer")), "{sg:?}");
        let calm = SystemSnapshot { cpu: 5.0, memory_used_mb: 2000, disks: vec![], ..snap() };
        assert!(suggestions(&calm, SpokenLang::English).is_empty());
        assert!(snapshot(&calm, true, SpokenLang::English, 0).starts_with("Nothing stood out") || snapshot(&calm, true, SpokenLang::English, 0).starts_with("Over 30 seconds"));
    }

    #[test]
    fn activity_reports_real_state_in_the_users_language() {
        let idle = Activity::default();
        assert!(!activity(&idle, SpokenLang::Tanglish, 1).is_empty());
        let busy = Activity { running: vec!["PC check (30 s)".into()], ..Default::default() };
        assert!(activity(&busy, SpokenLang::Tanglish, 0).contains("PC check (30 s)"));
        assert!(activity(&busy, SpokenLang::Tamil, 0).contains("வேலை நடக்கிறது"));
        // Wording varies between replies.
        let a: std::collections::HashSet<String> = (0..6).map(|i| activity(&idle, SpokenLang::English, i)).collect();
        assert!(a.len() > 1);
    }
}
