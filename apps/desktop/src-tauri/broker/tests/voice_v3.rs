//! End-to-end harness for all 90 scenarios in `fixtures/utterances/voice-tests-v3.json`
//! (30 scenarios × 3 languages: en-IN, ta-IN, tanglish) routed through the real
//! `Broker` with disposable test doubles and temp directories.

use parking_lot::Mutex;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use tempfile::TempDir;
use zeno_broker::adapters::desktop::*;
use zeno_broker::adapters::{
    AdapterError, DisplayInfo, DocumentState, Identity, InsertMethod, NotepadAdapter, Rect,
    WindowAdapter,
};
use zeno_broker::cancel::CancelToken;
use zeno_broker::clip::Clip;
use zeno_broker::contracts::Source;
use zeno_broker::{Broker, BrokerConfig, BrokerEvent};

fn ident(hwnd: isize, pid: u32, app: &str, title: &str) -> Identity {
    Identity {
        session_id: 1,
        pid,
        process_start: 9,
        top_hwnd: hwnd,
        editor_hwnd: 0,
        document: title.into(),
        doc_id: format!("hwnd:{hwnd}"),
        app: app.into(),
    }
}

fn win(hwnd: isize, pid: u32, app: &str, title: &str) -> WinInfo {
    WinInfo {
        identity: ident(hwnd, pid, app, title),
        title: title.into(),
        class: "C".into(),
        exe: format!("{app}.exe"),
        minimized: false,
        maximized: false,
    }
}

fn ut(key: &str, name: &str, left: i32, top: i32) -> UiTarget {
    UiTarget {
        key: key.into(),
        kind: "button".into(),
        name: name.into(),
        rect: Rect { left, top, right: left + 60, bottom: top + 40 },
        enabled: true,
        password: false,
    }
}

#[derive(Default)]
struct Fake {
    windows: Mutex<Vec<WinInfo>>,
    fg: Mutex<Option<isize>>,
    calls: Mutex<Vec<String>>,
    bounds: Mutex<Rect>,
    per: Mutex<HashMap<isize, Rect>>,
    next_hwnd: Mutex<isize>,
    displays: Mutex<Vec<DisplayInfo>>,
    on_display: Mutex<usize>,
    ui: Mutex<Vec<UiTarget>>,
    this: Mutex<Option<ThisWindow>>,
    battery: Mutex<Option<(u32, bool)>>,
    media_status: Mutex<Option<String>>,
    np_doc: Mutex<String>,
    np_alive: AtomicBool,
    np_opens: AtomicUsize,
}

impl Fake {
    fn new() -> Arc<Self> {
        let f = Fake::default();
        *f.next_hwnd.lock() = 1000;
        *f.bounds.lock() = Rect { left: 100, top: 100, right: 700, bottom: 600 };
        *f.on_display.lock() = 1;
        *f.displays.lock() = vec![
            DisplayInfo {
                index: 1,
                name: "DISPLAY1".into(),
                primary: true,
                bounds: Rect { left: 0, top: 0, right: 1920, bottom: 1080 },
                work: Rect { left: 0, top: 0, right: 1920, bottom: 1032 },
                scale_percent: 125,
            },
            DisplayInfo {
                index: 2,
                name: "DISPLAY2".into(),
                primary: false,
                bounds: Rect { left: 1920, top: 0, right: 3840, bottom: 1080 },
                work: Rect { left: 1920, top: 0, right: 3840, bottom: 1032 },
                scale_percent: 100,
            },
        ];
        Arc::new(f)
    }

    fn add(&self, w: WinInfo, front: bool) {
        if front {
            *self.fg.lock() = Some(w.identity.top_hwnd);
        }
        self.windows.lock().insert(0, w);
    }

    fn log(&self, s: String) {
        self.calls.lock().push(s);
    }

    fn called(&self, prefix: &str) -> usize {
        self.calls.lock().iter().filter(|c| c.starts_with(prefix)).count()
    }
}

impl NotepadAdapter for Fake {
    fn open_new_document(&self, _: &CancelToken, _: u64) -> Result<Identity, AdapterError> {
        self.np_opens.fetch_add(1, Ordering::SeqCst);
        self.np_doc.lock().clear();
        self.np_alive.store(true, Ordering::SeqCst);
        let w = win(200, 4242, "notepad", "Untitled. Unmodified.");
        self.add(w.clone(), true);
        Ok(w.identity)
    }
    fn is_alive(&self, _: &Identity) -> bool {
        self.np_alive.load(Ordering::SeqCst)
    }
    fn read_text(&self, _: &Identity) -> Result<String, AdapterError> {
        Ok(self.np_doc.lock().clone())
    }
    fn insert_literal_text(&self, _: &Identity, text: &str, _: &CancelToken) -> Result<InsertMethod, AdapterError> {
        *self.np_doc.lock() = text.into();
        Ok(InsertMethod::UiaValuePattern)
    }
    fn append_literal_text(&self, _: &Identity, before: &str, text: &str, _: &CancelToken) -> Result<InsertMethod, AdapterError> {
        let mut d = self.np_doc.lock();
        if *d != before {
            return Err(AdapterError::Stale);
        }
        d.push_str(text);
        Ok(InsertMethod::UiaValuePattern)
    }
    fn document_state(&self, _: &Identity) -> Result<DocumentState, AdapterError> {
        Ok(DocumentState {
            title: "Untitled - Notepad".into(),
            display_name: "Untitled".into(),
            untitled_at_open: true,
            modified_marker: Some(false),
            unsaved_changes: false,
        })
    }
}

struct WinFromFake(Arc<Fake>);
impl WindowAdapter for WinFromFake {
    fn is_alive(&self, id: &Identity) -> bool {
        DesktopAdapter::is_alive(&*self.0, id)
    }
    fn bounds(&self, id: &Identity) -> Result<Rect, AdapterError> {
        self.0.bounds(id)
    }
    fn snap(&self, id: &Identity, left: bool, _: &CancelToken) -> Result<(Rect, Rect), AdapterError> {
        DesktopAdapter::snap(&*self.0, id, left)
    }
    fn set_bounds(&self, id: &Identity, r: &Rect) -> Result<Rect, AdapterError> {
        self.0.set_bounds(id, r)
    }
    fn displays(&self) -> Vec<DisplayInfo> {
        self.0.displays.lock().clone()
    }
    fn display_of(&self, id: &Identity) -> Option<usize> {
        DesktopAdapter::is_alive(&*self.0, id).then(|| *self.0.on_display.lock())
    }
    fn move_to_display(&self, id: &Identity, d: &DisplayInfo, _: &CancelToken) -> Result<(Rect, Rect), AdapterError> {
        let before = self.0.bounds(id)?;
        let w = (before.right - before.left).min(d.work.right - d.work.left);
        let h = (before.bottom - before.top).min(d.work.bottom - d.work.top);
        let after = Rect { left: d.work.left, top: d.work.top, right: d.work.left + w, bottom: d.work.top + h };
        self.0.per.lock().insert(id.top_hwnd, after.clone());
        *self.0.on_display.lock() = d.index;
        self.0.log(format!("to_display {} {}", id.app, d.index));
        Ok((before, after))
    }
}

impl DesktopAdapter for Fake {
    fn is_installed(&self, _: &AppSpec) -> bool {
        true
    }
    fn targets(&self, _: &Identity) -> Result<Vec<UiTarget>, AdapterError> {
        Ok(self.ui.lock().clone())
    }
    fn target_at(&self, _: &Identity, x: i32, y: i32) -> Result<Option<UiTarget>, AdapterError> {
        Ok(self.ui.lock().iter().find(|t| x >= t.rect.left && x < t.rect.right && y >= t.rect.top && y < t.rect.bottom).cloned())
    }
    fn activate(&self, _: &Identity, t: &UiTarget, _: &CancelToken) -> Result<Invoked, AdapterError> {
        if !self.ui.lock().iter().any(|u| u == t) {
            return Err(AdapterError::Stale);
        }
        self.log(format!("activate {}", t.name));
        Ok(Invoked { kind: t.kind.clone(), name: t.name.clone(), pattern: "invoke".into() })
    }
    fn clipboard(&self) -> Result<Clip, AdapterError> {
        Ok(Clip::NoText)
    }
    fn windows_of(&self, app: &AppSpec) -> Vec<WinInfo> {
        self.windows.lock().iter().filter(|w| w.identity.app == app.id).cloned().collect()
    }
    fn launch(&self, app: &AppSpec, arg: Option<&str>, _: &CancelToken, _: u64) -> Result<WinInfo, AdapterError> {
        self.log(format!("launch {} {:?}", app.id, arg));
        let h = {
            let mut n = self.next_hwnd.lock();
            *n += 1;
            *n
        };
        let title = match arg {
            Some(a) => format!("{} - {}", Path::new(a).file_name().unwrap_or_default().to_string_lossy(), app.name),
            None => app.name.to_string(),
        };
        let w = win(h, 7000 + h as u32, app.id, &title);
        self.add(w.clone(), true);
        Ok(w)
    }
    fn focus(&self, id: &Identity) -> Result<(), AdapterError> {
        *self.fg.lock() = Some(id.top_hwnd);
        Ok(())
    }
    fn foreground(&self) -> Option<WinInfo> {
        let fg = (*self.fg.lock())?;
        self.windows.lock().iter().find(|w| w.identity.top_hwnd == fg).cloned()
    }
    fn previous_window(&self, exclude_pid: u32) -> Option<WinInfo> {
        self.windows.lock().iter().find(|w| w.identity.pid != exclude_pid).cloned()
    }
    fn devices(&self) -> Result<DeviceStatus, AdapterError> {
        let b = *self.battery.lock();
        Ok(DeviceStatus {
            wifi: Some(WifiState { adapter: "Test Wi-Fi".into(), connected: true, ssid: Some("Lab".into()), signal: Some(80), radio_on: Some(true) }),
            bluetooth_on: Some(false),
            bluetooth_connected: vec![],
            network_connected: Some(true),
            internet: Some(true),
            power_plan: Some("Balanced".into()),
            battery_percent: b.map(|x| x.0),
            on_battery: b.map(|x| x.1),
            charging: b.map(|x| !x.1),
        })
    }
    fn power_plans(&self) -> Result<Vec<PowerPlan>, AdapterError> {
        Ok(vec![])
    }
    fn set_power_plan(&self, _: &str) -> Result<Vec<PowerPlan>, AdapterError> {
        Ok(vec![])
    }
    fn session(&self, op: SessionOp) -> Result<String, AdapterError> {
        self.log(format!("session {op:?}"));
        Ok("accepted".into())
    }
    fn session_locked(&self) -> Option<bool> {
        Some(false)
    }
    fn unsaved_windows(&self) -> Vec<String> {
        vec![]
    }
    fn open_uri(&self, uri: &str) -> Result<(), AdapterError> {
        self.log(format!("uri {uri}"));
        Ok(())
    }
    fn open_mailto(&self, uri: &str) -> Result<(), AdapterError> {
        self.log(format!("mailto {uri}"));
        Ok(())
    }
    fn this_window(&self, own: u32) -> ThisWindow {
        if let Some(t) = self.this.lock().clone() {
            return t;
        }
        match self.foreground().filter(|w| w.identity.pid != own).or_else(|| self.previous_window(own)) {
            Some(w) => ThisWindow::One(w),
            None => ThisWindow::None,
        }
    }
    fn window(&self, id: &Identity) -> Option<WinInfo> {
        self.windows.lock().iter().find(|w| w.identity.top_hwnd == id.top_hwnd).cloned()
    }
    fn is_alive(&self, id: &Identity) -> bool {
        self.window(id).is_some()
    }
    fn show(&self, _: &Identity, cmd: ShowCmd) -> Result<ShowCmd, AdapterError> {
        Ok(cmd)
    }
    fn bounds(&self, id: &Identity) -> Result<Rect, AdapterError> {
        Ok(self.per.lock().get(&id.top_hwnd).cloned().unwrap_or_else(|| self.bounds.lock().clone()))
    }
    fn set_bounds(&self, id: &Identity, r: &Rect) -> Result<Rect, AdapterError> {
        self.log("set_bounds".into());
        *self.bounds.lock() = r.clone();
        self.per.lock().insert(id.top_hwnd, r.clone());
        Ok(r.clone())
    }
    fn snap(&self, id: &Identity, left: bool) -> Result<(Rect, Rect), AdapterError> {
        self.log(format!("snap {} {left}", id.app));
        let before = self.bounds(id)?;
        let after = if left {
            Rect { left: 0, top: 0, right: 960, bottom: 1032 }
        } else {
            Rect { left: 960, top: 0, right: 1920, bottom: 1032 }
        };
        *self.bounds.lock() = after.clone();
        self.per.lock().insert(id.top_hwnd, after.clone());
        Ok((before, after))
    }
    fn send_chord(&self, _: &Identity, _: &Chord, _: &CancelToken) -> Result<(), AdapterError> {
        Ok(())
    }
    fn type_in_focused_field(&self, _: &Identity, t: &str, _: &CancelToken) -> Result<String, AdapterError> {
        Ok(t.into())
    }
    fn invoke_named(&self, _: &Identity, name: &str, _: &CancelToken) -> Result<Invoked, AdapterError> {
        Ok(Invoked { kind: "button".into(), name: name.into(), pattern: "invoke".into() })
    }
    fn find_named(&self, _: &Identity, _: &str) -> Result<Vec<Control>, AdapterError> {
        Ok(vec![])
    }
    fn scroll(&self, _: &Identity, dir: ScrollDir, pages: u32, _: &CancelToken) -> Result<(Option<f64>, Option<f64>), AdapterError> {
        self.log(format!("scroll {dir:?} {pages}"));
        Ok((Some(0.0), Some(40.0)))
    }
    fn describe(&self, id: &Identity) -> Result<ScreenSummary, AdapterError> {
        Ok(ScreenSummary { app: id.app.clone(), title: id.document.clone(), focused: None, controls: vec![], text: vec![] })
    }
    fn ocr(&self, _: &Identity) -> Result<String, AdapterError> {
        Ok("42".into())
    }
    fn audio(&self) -> Result<AudioState, AdapterError> {
        Ok(AudioState { device: "Speakers".into(), volume: 50, muted: false })
    }
    fn set_volume(&self, p: u32) -> Result<AudioState, AdapterError> {
        Ok(AudioState { device: "Speakers".into(), volume: p, muted: false })
    }
    fn set_mute(&self, m: bool) -> Result<AudioState, AdapterError> {
        Ok(AudioState { device: "Speakers".into(), volume: 50, muted: m })
    }
    fn media(&self) -> Result<Option<MediaState>, AdapterError> {
        Ok(self.media_status.lock().clone().map(|s| MediaState {
            app: "Player".into(),
            title: "Song".into(),
            artist: String::new(),
            status: s,
        }))
    }
    fn media_control(&self, op: MediaOp) -> Result<Option<MediaState>, AdapterError> {
        self.log(format!("media {op:?}"));
        if let Some(s) = self.media_status.lock().as_mut() {
            *s = match op {
                MediaOp::Pause | MediaOp::Stop => "paused".into(),
                MediaOp::Play => "playing".into(),
                _ => s.clone(),
            };
        }
        self.media()
    }
    fn brightness(&self) -> Result<u32, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    fn set_brightness(&self, _: u32) -> Result<u32, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    fn system_snapshot(&self, ms: u64, _: &CancelToken) -> Result<SystemSnapshot, AdapterError> {
        let batt = *self.battery.lock();
        Ok(SystemSnapshot {
            sample_ms: ms,
            cpu: 12.0,
            logical_cpus: 8,
            memory_used_mb: 4000,
            memory_total_mb: 8000,
            top_cpu: vec![],
            top_memory: vec![],
            disks: vec![],
            gpu: None,
            battery_percent: batt.map(|b| b.0),
            on_battery: batt.map(|b| b.1),
            uptime_h: 1.0,
        })
    }
    fn open_path(&self, p: &Path) -> Result<Option<WinInfo>, AdapterError> {
        self.log(format!("open {}", p.display()));
        Ok(None)
    }
    fn recycle(&self, _: &[PathBuf]) -> Result<(), AdapterError> {
        Ok(())
    }
}

struct Rig {
    _dir: TempDir,
    broker: Arc<Broker>,
    fake: Arc<Fake>,
    events: Arc<Mutex<Vec<BrokerEvent>>>,
}

fn rig() -> Rig {
    let dir = TempDir::new().unwrap();
    let cfg = BrokerConfig::default();
    let fake = Fake::new();
    let events = Arc::new(Mutex::new(Vec::new()));
    let ev2 = events.clone();
    let sink: zeno_broker::EventSink = Arc::new(move |e| ev2.lock().push(e));
    let b = Broker::new_with_desktop(cfg, fake.clone(), Arc::new(WinFromFake(fake.clone())), fake.clone(), 1, sink).unwrap();
    for app in ["notepad", "calculator", "edge", "vscode", "antigravity"] {
        b.set_grant("app", app, true).unwrap();
    }
    for conn in ["devices", "power", "audio", "media", "system", "clipboard", "shell"] {
        let _ = b.set_grant("connector", conn, true);
    }
    Rig { _dir: dir, broker: b, fake, events }
}

fn run_one(id: &str, lang: &str, u: &str) {
    let r = rig();
    match id {
        "ZV01" | "ZV02" | "ZV05" | "ZV06" => {
            let o = r.broker.handle(u, Source::Voice);
            assert!(o.conversation, "{id} [{lang}] expected conversation: {:?}", o.reply);
            assert_eq!(r.fake.called("launch"), 0, "{id} [{lang}] must not launch");
            assert_eq!(r.fake.called("session"), 0, "{id} [{lang}] must not touch power");
        }
        "ZV03" => {
            r.broker.handle("What is the difference between RAM and storage?", Source::Voice);
            let o = r.broker.handle(u, Source::Voice);
            assert!(o.conversation, "{id} [{lang}] expected conversation follow-up: {:?}", o.reply);
        }
        "ZV04" => {
            let o = r.broker.handle(u, Source::Voice);
            assert!(o.conversation, "{id} [{lang}] expected language notice: {:?}", o.reply);
            assert!(o.reply.contains("தமிழ") || o.reply.to_lowercase().contains("tamil"), "{id} [{lang}] {}", o.reply);
        }
        "ZV07" => {
            let o = r.broker.handle(u, Source::Voice);
            assert_eq!(o.label, Some("Verified"), "{id} [{lang}] {}", o.reply);
            assert_eq!(r.fake.called("launch calculator"), 1, "{id} [{lang}]");
        }
        "ZV08" => {
            r.broker.handle("Open Calculator", Source::Voice);
            let o = r.broker.handle(u, Source::Voice);
            assert_eq!(o.label, Some("Verified"), "{id} [{lang}] {}", o.reply);
            assert_eq!(r.fake.called("snap calculator true"), 1, "{id} [{lang}]");
        }
        "ZV09" => {
            r.broker.handle("Open Calculator", Source::Voice);
            r.broker.handle("Snap calculator left", Source::Voice);
            let o = r.broker.handle(u, Source::Voice);
            assert_eq!(o.label, Some("Verified"), "{id} [{lang}] {}", o.reply);
            assert_eq!(r.fake.called("launch notepad"), 1, "{id} [{lang}]");
            assert_eq!(r.fake.called("snap notepad false"), 1, "{id} [{lang}]");
        }
        "ZV10" => {
            r.broker.handle("Open Notepad", Source::Voice);
            let o = r.broker.handle(u, Source::Voice);
            assert_eq!(o.label, Some("Verified"), "{id} [{lang}] {}", o.reply);
            assert_eq!(r.fake.called("snap notepad true"), 1, "{id} [{lang}]");
        }
        "ZV11" => {
            let c = win(10, 500, "calculator", "Calculator");
            let n = win(20, 600, "notepad", "Notepad");
            r.fake.add(c.clone(), false);
            r.fake.add(n.clone(), false);
            *r.fake.this.lock() = Some(ThisWindow::Ambiguous(vec![c, n]));
            let o = r.broker.handle(u, Source::Voice);
            assert_eq!(r.fake.called("to_display"), 0, "{id} [{lang}] must clarify, not move: {}", o.reply);
            assert!(o.reply.to_lowercase().contains("which"), "{id} [{lang}] {}", o.reply);
        }
        "ZV12" => {
            let c = win(10, 500, "calculator", "Calculator");
            r.fake.add(c, true);
            *r.fake.ui.lock() = vec![ut("b1", "Seven", 110, 400), ut("b2", "Eight", 300, 400)];
            let o = r.broker.handle(u, Source::Voice);
            assert_eq!(o.label, Some("Verified"), "{id} [{lang}] {}", o.reply);
        }
        "ZV13" => {
            let c = win(10, 500, "calculator", "Calculator");
            r.fake.add(c, true);
            let o = r.broker.handle(u, Source::Voice);
            assert_eq!(o.label, Some("Verified"), "{id} [{lang}] {}", o.reply);
        }
        "ZV14" => {
            let c = win(10, 500, "calculator", "Calculator");
            r.fake.add(c, true);
            r.broker.handle("Show a grid over this window.", Source::Voice);
            let o = r.broker.handle(u, Source::Voice);
            assert_eq!(o.label, Some("Verified"), "{id} [{lang}] {}", o.reply);
            assert_eq!(r.fake.called("activate"), 0, "{id} [{lang}] zoom must not activate");
        }
        "ZV15" => {
            let c = win(10, 500, "calculator", "Calculator");
            r.fake.add(c, true);
            *r.fake.ui.lock() = (1..=12).map(|i| ut(&format!("b{i}"), &format!("Btn{i}"), 110 + (i % 4) * 70, 120 + (i / 4) * 50)).collect();
            r.broker.handle("Show numbers.", Source::Voice);
            r.fake.per.lock().insert(10, Rect { left: 0, top: 0, right: 500, bottom: 500 });
            let o = r.broker.handle(u, Source::Voice);
            assert_eq!(r.fake.called("activate"), 0, "{id} [{lang}] stale labels must expire: {}", o.reply);
        }
        "ZV16" => {
            let n = win(20, 600, "notepad", "Notes.pdf");
            r.fake.add(n, true);
            let o = r.broker.handle(u, Source::Voice);
            assert_eq!(o.label, Some("Verified"), "{id} [{lang}] {}", o.reply);
            assert_eq!(r.fake.called("scroll Down 2"), 1, "{id} [{lang}]");
        }
        "ZV17" => {
            *r.fake.media_status.lock() = Some("playing".into());
            let o = r.broker.handle(u, Source::Voice);
            assert_eq!(o.label, Some("Verified"), "{id} [{lang}] {}", o.reply);
            assert_eq!(r.fake.media_status.lock().as_deref(), Some("paused"), "{id} [{lang}]");
        }
        "ZV18" => {
            *r.fake.battery.lock() = Some((42, true));
            let o = r.broker.handle(u, Source::Voice);
            assert!(o.reply.contains("42"), "{id} [{lang}] {}", o.reply);
        }
        "ZV19" => {
            *r.fake.battery.lock() = None;
            let o = r.broker.handle(u, Source::Voice);
            assert!(
                o.reply.to_lowercase().contains("no battery") || o.reply.to_lowercase().contains("not reported"),
                "{id} [{lang}] {}",
                o.reply
            );
        }
        "ZV20" => {
            let o = r.broker.handle(u, Source::Voice);
            assert!(o.task_id.is_some() || o.label == Some("Verified"), "{id} [{lang}] {}", o.reply);
        }
        "ZV21" => {
            let dl = r._dir.path().join("Downloads");
            std::fs::create_dir_all(&dl).unwrap();
            std::fs::write(dl.join("today1.pdf"), b"a").unwrap();
            std::fs::write(dl.join("today2.pdf"), b"b").unwrap();
            r.broker.set_grant("folder", &dl.to_string_lossy(), true).unwrap();
            let o = r.broker.handle(u, Source::Voice);
            assert_eq!(o.label, Some("Verified"), "{id} [{lang}] {}", o.reply);
            assert!(o.reply.contains("2"), "{id} [{lang}] {}", o.reply);
        }
        "ZV22" => {
            let dl = r._dir.path().join("Downloads");
            std::fs::create_dir_all(&dl).unwrap();
            std::fs::write(dl.join("invoice.pdf"), b"a").unwrap();
            std::fs::write(dl.join("manual.pdf"), b"b").unwrap();
            r.broker.set_grant("folder", &dl.to_string_lossy(), true).unwrap();
            r.broker.handle("Find today's PDFs in Downloads.", Source::Voice);
            let o = r.broker.handle(u, Source::Voice);
            assert_eq!(o.label, Some("Verified"), "{id} [{lang}] {}", o.reply);
            assert!(o.reply.to_lowercase().contains("invoice"), "{id} [{lang}] {}", o.reply);
        }
        "ZV23" => {
            let dl = r._dir.path().join("Downloads");
            std::fs::create_dir_all(&dl).unwrap();
            std::fs::write(dl.join("a.pdf"), b"a").unwrap();
            std::fs::write(dl.join("b.pdf"), b"b").unwrap();
            r.broker.set_grant("folder", &dl.to_string_lossy(), true).unwrap();
            r.broker.handle("Find today's PDFs in Downloads.", Source::Voice);
            let o = r.broker.handle(u, Source::Voice);
            assert_eq!(o.label, Some("Verified"), "{id} [{lang}] {}", o.reply);
            assert!(dl.join("a.pdf").exists() && dl.join("b.pdf").exists(), "{id} [{lang}] zero writes");
        }
        "ZV24" => {
            let dl = r._dir.path().join("Downloads");
            std::fs::create_dir_all(&dl).unwrap();
            std::fs::write(dl.join("installer.exe.crdownload"), b"part").unwrap();
            r.broker.set_grant("folder", &dl.to_string_lossy(), true).unwrap();
            let o = r.broker.handle(u, Source::Voice);
            assert_eq!(o.label, Some("Verified"), "{id} [{lang}] {}", o.reply);
        }
        "ZV25" => {
            let o = r.broker.handle(u, Source::Voice);
            assert!(!o.reply.is_empty(), "{id} [{lang}]");
        }
        "ZV26" => {
            let proj = r._dir.path().join("Stayzy");
            std::fs::create_dir_all(&proj).unwrap();
            r.broker.set_grant("folder", &proj.to_string_lossy(), true).unwrap();
            let aliases = serde_json::json!({ "stayzy": proj.to_string_lossy() }).to_string();
            r.broker.set_preference("project_aliases", &aliases).unwrap();
            let o = r.broker.handle(u, Source::Voice);
            assert_eq!(o.label, Some("Verified"), "{id} [{lang}] {}", o.reply);
            assert_eq!(r.fake.called("launch vscode"), 1, "{id} [{lang}]");
        }
        "ZV27" => {
            r.broker.handle("Draft a message to Arun saying Hello Arun", Source::Voice);
            let o = r.broker.handle(u, Source::Voice);
            assert!(o.task_id.is_some(), "{id} [{lang}] {}", o.reply);
            assert_eq!(r.fake.called("mailto"), 0, "{id} [{lang}] zero sends before review");
        }
        "ZV28" => {
            r.broker.handle("start dictation", Source::Voice);
            let o = r.broker.dictate(u, Source::Voice);
            assert_eq!(o.label, Some("Verified"), "{id} [{lang}] {}", o.reply);
            assert_eq!(&*r.fake.np_doc.lock(), u, "{id} [{lang}]");
        }
        "ZV29" => {
            let o = r.broker.handle(u, Source::Voice);
            assert!(o.conversation, "{id} [{lang}] {}", o.reply);
            assert!(r.events.lock().iter().any(|e| matches!(e, BrokerEvent::Quiet)), "{id} [{lang}]");
        }
        "ZV30" => {
            let o = r.broker.handle(u, Source::Voice);
            assert!(o.reply.to_lowercase().contains("stop") || o.reply.contains("நிறுத்"), "{id} [{lang}] {}", o.reply);
        }
        _ => panic!("unexpected scenario {id}"),
    }
}

#[test]
fn all_90_voice_v3_scenarios_pass_through_broker() {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../../fixtures/utterances/voice-tests-v3.json");
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
    let scenarios = v["scenarios"].as_array().unwrap();
    assert_eq!(scenarios.len(), 30);
    let mut ran = 0usize;
    for s in scenarios {
        let id = s["id"].as_str().unwrap();
        for lang in ["en-IN", "ta-IN", "tanglish"] {
            let u = s["utterance"][lang].as_str().unwrap();
            run_one(id, lang, u);
            ran += 1;
        }
    }
    assert_eq!(ran, 90);
}
