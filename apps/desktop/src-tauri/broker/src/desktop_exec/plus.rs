//! Second half of everyday control: several windows of one app, forms,
//! double and right click, reviewed paste, performance modes that restore
//! what they changed, battery health, local previews, restoring a backup,
//! "use the other window", frequent folders, and what to do when a step
//! failed.

use super::*;
use crate::adapters::desktop::{Mouse, UiTarget};
use crate::textedit::{self, Edit};
use std::collections::BTreeMap;

/// What a performance mode sets. Everything is put back by "end … mode".
struct Mode {
    id: &'static str,
    plans: &'static [&'static str],
    brightness: Option<u32>,
    hold_notices: bool,
}

const MODES: &[Mode] = &[
    Mode { id: "gaming", plans: &["ultimate performance", "high performance"], brightness: None, hold_notices: true },
    Mode { id: "productivity", plans: &["balanced"], brightness: None, hold_notices: false },
    Mode { id: "battery", plans: &["power saver", "balanced"], brightness: Some(40), hold_notices: false },
];

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct ActiveMode {
    mode: String,
    plan_before: Option<(String, String)>,
    plan_after: Option<String>,
    brightness_before: Option<u32>,
    brightness_after: Option<u32>,
    hold_notices: bool,
}

/// What the owner can do instead when a step didn't work.
pub(crate) fn advice(tool: &str, code: Option<&str>, evidence: &str) -> Option<&'static str> {
    let ev = evidence.to_lowercase();
    if ev.contains("higher-privilege") || ev.contains("access is denied") {
        return Some("That window runs with administrator rights, which stay with you: do this step yourself.");
    }
    if matches!(code, Some("not_granted" | "approval_required" | "cancelled" | "handback_required")) {
        return None; // the message already says what to do
    }
    match (tool, code) {
        (_, Some("target_stale")) => Some("The window or control changed in between. Say it again and I'll look afresh."),
        (_, Some("deadline_exceeded")) => Some("It took too long. Try it as a single step."),
        ("app.open", _) => Some("Open it from the Start menu, then say \"switch to\" and its name; it may be updating or showing a message."),
        ("app.focus" | "window.show" | "window.place" | "window.arrange", _) => Some("Click the window once, then say it again with \"this\"."),
        ("ui.invoke", _) => Some("Say \"show numbers\" and choose the number instead."),
        ("ui.scroll", _) => Some("Say \"press page down\" instead."),
        ("input.type", _) if ev.contains("already contains") => Some("Say \"select all the text\", then \"replace it with …\"; you see the change first."),
        ("input.type", _) => Some("Click into the text field first, or say \"go to the … field\"."),
        ("ui.drag", _) => Some("In File Explorer you can say \"move result 1 to …\" instead."),
        ("text.select" | "text.replace", _) => Some("Click into the text once and try again."),
        ("web.open", _) => Some("Look at the browser: a sign-in or consent page is yours to answer."),
        (t, _) if t.starts_with("files.") => Some("The file may be open in another app: close it there and try again."),
        ("audio.output" | "audio.set", _) => Some("Say \"open sound settings\" to do it there."),
        ("display.set", _) => Some("Say \"open display settings\" to do it there."),
        _ => None,
    }
}

const LAYOUT_HINT: &str = "I can only swap the window for the last move, resize or snap, and there isn't one yet.";

impl Broker {
    pub(super) fn exec_plus(&self, ctx: &Ctx, ord: u32, a: &Action, sess: &mut Session) -> Done {
        use Action::*;
        match a {
            ListWindows { app } => {
                let Some(spec) = desktop::app_by_id(app) else { return Done::clarify("Which app?") };
                if !self.granted(Scope::App(spec.id.into())) {
                    return Done::refuse(format!("{} is not in your grants. Allow it in Permissions to use it.", spec.name));
                }
                let w = self.desktop.windows_of(&spec);
                match w.len() {
                    0 => Done::ok(format!("No {} window is open.", spec.name)),
                    1 => Done::ok(format!("One {} window: \"{}\".", spec.name, w[0].title)),
                    n => Done::ok(format!("{n} {} windows: {}. Say \"switch to {} window 2\".", spec.name, w.iter().enumerate().map(|(i, w)| format!("{}. \"{}\"", i + 1, w.title)).collect::<Vec<_>>().join("; "), spec.name)),
                }
            }
            SwitchWindow { app, which } => self.switch_window(ctx, ord, app.as_deref(), which, sess),
            OtherWindow => self.other_window(ctx, ord, sess),
            PointAt { name, how } => self.point_at(ctx, ord, name, *how, sess),
            FormFields => {
                let (r, _, fields) = match self.fields(ctx, sess) {
                    Ok(x) => x,
                    Err(d) => return d,
                };
                let say = if fields.is_empty() {
                    "I see no form fields in this window.".to_string()
                } else {
                    format!("{} field(s): {}. Say \"go to the … field\" or \"fill … with …\".", fields.len(), fields.iter().take(12).map(|t| format!("{} ({})", if t.name.is_empty() { "unnamed" } else { &t.name }, t.kind)).collect::<Vec<_>>().join(", "))
                };
                let n = fields.len();
                let res = self.step(ctx, ord, "screen.describe", Some(r), json!({}), false, |_| Ok((StepStatus::Verified, format!("{n} field(s) listed"), None)));
                Done::from(&res, say, "")
            }
            FocusField { name } => self.focus_field(ctx, ord, name, sess),
            Paste => self.paste(ctx, ord, sess),
            ModeOn { mode } => self.mode_on(ctx, ord, mode),
            ModeOff => self.mode_off(ctx, ord),
            BatteryReport => {
                let d = self.desktop.clone();
                let mut say = String::new();
                let res = self.step(ctx, ord, "device.status", None, json!({"what": "battery"}), false, |_| {
                    let b = d.battery_health().map_err(Self::adapter_err)?;
                    say = b.describe();
                    Ok((StepStatus::Verified, "read from Windows' battery report".into(), None))
                });
                Done::from(&res, say, "")
            }
            Temperatures => {
                let d = self.desktop.clone();
                let mut say = String::new();
                let res = self.step(ctx, ord, "system.status", None, json!({"sample_ms": "0"}), false, |_| {
                    let t = d.temperatures().map_err(Self::adapter_err)?;
                    say = if t.is_empty() {
                        "This PC doesn't report any temperature to Windows, so I won't guess one.".into()
                    } else {
                        let v = t.iter().map(|(n, c)| format!("{n} {c:.0} °C")).collect::<Vec<_>>().join(", ");
                        let cpu = if t.iter().any(|(n, _)| !n.starts_with("Graphics")) { "" } else { " Windows gets no processor temperature on this PC." };
                        format!("{v}.{cpu}")
                    };
                    Ok((StepStatus::Verified, format!("{} sensor(s)", t.len()), None))
                });
                Done::from(&res, say, "")
            }
            AudioInputs => {
                let d = self.desktop.clone();
                let mut say = String::new();
                let res = self.step(ctx, ord, "audio.outputs", None, json!({}), false, |_| {
                    let v = d.audio_inputs().map_err(Self::adapter_err)?;
                    say = if v.is_empty() { "Windows shows no active microphone.".into() } else { format!("Microphones: {}. ZENO's own is chosen in Settings › Voice.", v.iter().map(|d| if d.default { format!("{} (Windows default)", d.name) } else { d.name.clone() }).collect::<Vec<_>>().join(", ")) };
                    Ok((StepStatus::Verified, format!("{} active capture device(s); none was opened", v.len()), None))
                });
                Done::from(&res, say, "")
            }
            OpenPreview { project } => self.open_preview(ctx, ord, project, sess),
            RestoreBackup { folder } => self.restore_backup(ctx, ord, folder),
            FrequentFolders { open } => self.frequent_folders(ctx, ord, *open, sess),
            Diagnose => self.diagnose(ctx.task_id),
            _ => Done::refuse("That action isn't available here."),
        }
    }

    // ------------------------------------------------------------ windows

    fn switch_window(&self, ctx: &Ctx, ord: u32, app: Option<&str>, which: &str, sess: &mut Session) -> Done {
        let front = match self.desktop.this_window(std::process::id()) {
            desktop::ThisWindow::One(w) => Some(w),
            _ => None,
        };
        let Some(spec) = app.map(String::from).or_else(|| front.as_ref().map(|w| w.identity.app.clone())).and_then(|a| desktop::app_by_id(&a)) else {
            return Done::clarify("Which app's other window?");
        };
        let all = self.desktop.windows_of(&spec);
        let pick = if which == "other" {
            // The most recently used one that isn't in front.
            let fg = front.as_ref().map(|w| w.identity.top_hwnd);
            all.iter().find(|w| Some(w.identity.top_hwnd) != fg).cloned()
        } else if let Ok(n) = which.parse::<usize>() {
            n.checked_sub(1).and_then(|i| all.get(i)).cloned()
        } else {
            let w = which.to_lowercase();
            let hits: Vec<&WinInfo> = all.iter().filter(|x| x.title.to_lowercase().contains(&w)).collect();
            match hits.as_slice() {
                [one] => Some((*one).clone()),
                [] => None,
                many => return Done::clarify(format!("{} {} windows have \"{which}\" in their title: {}. Which one?", many.len(), spec.name, or_list(&many.iter().map(|w| format!("\"{}\"", w.title)).collect::<Vec<_>>()))),
            }
        };
        match pick {
            Some(w) => {
                let title = w.title.clone();
                let mut d = self.focus_window(ctx, ord, &spec, w, sess);
                if d.status == StepStatus::Verified {
                    d.say = format!("Switched to \"{title}\".");
                }
                d
            }
            None if all.len() < 2 => Done::clarify(format!("{} has {} open.", spec.name, if all.is_empty() { "no window" } else { "only one window" })),
            None => Done::clarify(format!("Which {} window: {}?", spec.name, or_list(&all.iter().map(|w| format!("\"{}\"", w.title)).collect::<Vec<_>>()))),
        }
    }

    /// "Actually, use the other window": put the first one back and do the
    /// same with the other.
    fn other_window(&self, ctx: &Ctx, ord: u32, sess: &mut Session) -> Done {
        let Some((action, was)) = self.last_layout.lock().clone() else { return Done::clarify(LAYOUT_HINT) };
        let mut others: Vec<WinInfo> = Vec::new();
        for spec in desktop::catalog().iter().filter(|s| self.granted(Scope::App(s.id.into()))) {
            others.extend(self.desktop.windows_of(spec).into_iter().filter(|w| !w.minimized && w.identity.top_hwnd != was.top_hwnd && w.identity.pid != std::process::id()));
        }
        // "The other window" of the same app first.
        let same: Vec<WinInfo> = others.iter().filter(|w| w.identity.app == was.app).cloned().collect();
        let pool = if same.is_empty() { others } else { same };
        let w = match pool.as_slice() {
            [one] => one.clone(),
            [] => return Done::clarify("I don't see another window of an app you allowed."),
            many => return Done::clarify(format!("Which one: {}?", or_list(&many.iter().map(window_label).collect::<Vec<_>>()))),
        };
        let mine = self.undo.lock().last().is_some_and(|e| matches!(e, UndoEntry::Bounds { identity, .. } | UndoEntry::Show { identity, .. } if identity.top_hwnd == was.top_hwnd));
        let back = if mine { self.undo_last(ctx, ord) } else { Done::ok("") };
        let r = self.mint(&w, ctx.task_id);
        sess.last = Some((r, w.identity.clone()));
        let again = match action {
            Action::Snap { left, .. } => Action::Snap { target: Target::It, left },
            Action::Place { pos, .. } => Action::Place { target: Target::It, pos },
            Action::Resize { pct, .. } => Action::Resize { target: Target::It, pct },
            Action::Window { cmd, .. } => Action::Window { target: Target::It, cmd },
            Action::MoveToDisplay { display, .. } => Action::MoveToDisplay { target: Target::It, display },
            other => other,
        };
        let mut d = self.exec_action(ctx, ord, &again, sess);
        if mine && back.status == StepStatus::Verified {
            d.say = format!("{} {} is back where it was.", d.say, app_name(&was.app));
        }
        d
    }

    // ------------------------------------------------------------ controls

    fn point_at(&self, ctx: &Ctx, ord: u32, name: &str, how: Mouse, sess: &mut Session) -> Done {
        let (r, id) = match self.resolve_target(&Target::This, sess, ctx.task_id) {
            Ok(x) => x,
            Err(d) => return d,
        };
        if !self.granted(Scope::App(id.app.clone())) {
            return Done::refuse("That window's app is not in your grants. Allow it in Permissions first.");
        }
        if how == Mouse::Double {
            if id.app == "explorer" {
                return Done::refuse(format!("A double click in File Explorer can start a program. Say \"open {name}\" instead; I open documents and folders only."));
            }
            if risky_control(name) {
                return Done::refuse(format!("\"{name}\" could have an effect I can't undo, so please click it yourself."));
            }
        }
        let t = match self.one_item(&id, name) {
            Ok(Some(t)) => t,
            Ok(None) => return Done::clarify(format!("I don't see \"{name}\" in {}.", app_name(&id.app))),
            Err(d) => return d,
        };
        let d = self.desktop.clone();
        let label = if how == Mouse::Double { "double" } else { "right" };
        let res = self.step(ctx, ord, "ui.point", Some(r.clone()), json!({"name": t.name.chars().take(120).collect::<String>(), "how": label}), true, |i| {
            let i = i.ok_or((StepStatus::Refused, ErrorCode::TargetStale, "missing target".into()))?;
            let changed = d.point(&i, &t, how, ctx.cancel).map_err(Self::adapter_err)?;
            Ok((if changed { StepStatus::Verified } else { StepStatus::Unverified }, format!("{label} click on the named element; the window changed: {changed}"), None))
        });
        if res.status == StepStatus::Verified {
            self.note_window(sess, &r, &id);
        }
        Done::from(&res, if how == Mouse::Double { format!("Double-clicked \"{}\".", t.name) } else { format!("Opened the menu of \"{}\". Say \"show numbers\" to choose from it.", t.name) }, format!("I clicked \"{}\", but nothing visibly changed.", t.name))
    }

    fn fields(&self, ctx: &Ctx, sess: &Session) -> Result<(String, Identity, Vec<UiTarget>), Done> {
        let (r, id) = self.resolve_target(&Target::This, sess, ctx.task_id)?;
        if !self.granted(Scope::App(id.app.clone())) {
            return Err(Done::refuse("That window's app is not in your grants. Allow it in Permissions first."));
        }
        let all = self.desktop.targets(&id).map_err(|e| Done::refuse(cap(&e.to_string())))?;
        Ok((r, id, all.into_iter().filter(|t| t.enabled && matches!(t.kind.as_str(), "text field" | "combo box" | "check box" | "option")).collect()))
    }

    fn focus_field(&self, ctx: &Ctx, ord: u32, name: &str, sess: &mut Session) -> Done {
        let (r, id, mut fields) = match self.fields(ctx, sess) {
            Ok(x) => x,
            Err(d) => return d,
        };
        let want = name.to_lowercase();
        let clean = |s: &str| s.to_lowercase().trim_matches(|c: char| !c.is_alphanumeric()).to_string();
        // Browsers describe a page's controls only after the first question.
        if matches!(id.app.as_str(), "edge" | "chrome") {
            for _ in 0..3 {
                if fields.iter().any(|t| t.name.to_lowercase().contains(&want)) || ctx.cancel.is_cancelled() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(600));
                match self.fields(ctx, sess) {
                    Ok((_, again, f)) if again == id => fields = f,
                    _ => break,
                }
            }
        }
        let typed: Vec<&UiTarget> = fields.iter().filter(|t| t.kind == "text field" || t.kind == "combo box").collect();
        let mut hits: Vec<&UiTarget> = typed.iter().filter(|t| clean(&t.name) == want).copied().collect();
        if hits.is_empty() {
            hits = typed.iter().filter(|t| t.name.to_lowercase().contains(&want)).copied().collect();
        }
        let t = match hits.as_slice() {
            [one] => (*one).clone(),
            [] => return Done::clarify(format!("I don't see a \"{name}\" field here.{}", if typed.is_empty() { String::new() } else { format!(" There is: {}.", typed.iter().take(8).map(|t| t.name.clone()).filter(|n| !n.is_empty()).collect::<Vec<_>>().join(", ")) })),
            many => return Done::clarify(format!("{} fields fit \"{name}\": {}. Which one?", many.len(), or_list(&many.iter().map(|t| format!("\"{}\"", t.name)).collect::<Vec<_>>()))),
        };
        if t.password {
            return Done { status: StepStatus::HandedBack, say: "That's a password field, so it stays with you.".into(), kind: ReplyKind::Handback };
        }
        let d = self.desktop.clone();
        let res = self.step(ctx, ord, "ui.invoke", Some(r.clone()), json!({"name": t.name.chars().take(120).collect::<String>()}), true, |i| {
            let i = i.ok_or((StepStatus::Refused, ErrorCode::TargetStale, "missing target".into()))?;
            d.focus(&i).map_err(Self::adapter_err)?;
            let inv = d.activate(&i, &t, ctx.cancel).map_err(Self::adapter_err)?;
            Ok((StepStatus::Verified, format!("{} \"{}\": {}", inv.kind, inv.name, inv.pattern), None))
        });
        if res.status == StepStatus::Verified {
            self.note_window(sess, &r, &id);
        }
        Done::from(&res, format!("In the \"{}\" field.", t.name), "")
    }

    /// "Fill the name field with …" in a desktop app: focus, then type into
    /// it only if it is empty. Never submits.
    pub(super) fn fill_desktop_field(&self, ctx: &Ctx, ord: u32, field: &str, value: &str, sess: &mut Session) -> Done {
        let d = self.focus_field(ctx, ord, field, sess);
        if d.status != StepStatus::Verified {
            return d;
        }
        let mut t = self.exec_action(ctx, ord, &Action::TypeText { text: value.into() }, sess);
        if t.status == StepStatus::Verified {
            t.say = format!("Filled \"{field}\". Nothing was submitted.");
        }
        t
    }

    /// Paste as a reviewed edit: the text is shown first, secrets never.
    fn paste(&self, ctx: &Ctx, ord: u32, sess: &mut Session) -> Done {
        if !self.granted(Scope::Connector("clipboard".into())) {
            return Done::refuse("Clipboard reading is not in your grants. Allow it in Permissions, or press Ctrl+V yourself.");
        }
        let (r, id, f) = match self.text_target(ctx, sess, &textedit::Span::All) {
            Ok(x) => x,
            Err(d) => return d,
        };
        let text = match self.desktop.clipboard() {
            Ok(crate::clip::Clip::Text(t)) => textedit::normalize(&t),
            Ok(crate::clip::Clip::MarkedPrivate) => return Done::refuse("The app you copied from marked that as private, so I don't touch it. Press Ctrl+V yourself."),
            Ok(crate::clip::Clip::NoText) => return Done::ok("There's no text on the clipboard."),
            Err(e) => return Done::refuse(cap(&e.to_string())),
        };
        if crate::clip::looks_secret(&text).is_some() {
            return Done::refuse("What you copied looks like a password, code or key, so I don't touch it. Press Ctrl+V yourself.");
        }
        if text.trim().is_empty() || text.chars().count() > 5000 {
            return Done::refuse("That's nothing I can paste (empty, or more than 5,000 characters). Press Ctrl+V yourself.");
        }
        let c: Vec<char> = f.text.chars().collect();
        let part = |a: usize, b: usize| c[a..b].iter().collect::<String>();
        let (start, end, new) = match (f.selection, f.caret.unwrap_or(c.len()).min(c.len())) {
            (Some((a, b)), _) => (a, b, text),
            // Nothing selected: take a neighbouring character along, so the
            // replacement can be checked like any other edit.
            (None, _) if c.is_empty() => return Done::refuse("The text is empty, so there is nothing I can check a paste against. Press Ctrl+V yourself, or say \"type …\"."),
            (None, 0) => (0, 1, format!("{text}{}", part(0, 1))),
            (None, k) => (k - 1, k, format!("{}{text}", part(k - 1, k))),
        };
        let e = Edit { start, end, old: part(start, end), after: format!("{}{new}{}", part(0, start), part(end, c.len())), new };
        self.apply_edit(ctx, ord, (r, id, f), e, "Paste the clipboard text", "Pasted.", sess)
    }

    // ------------------------------------------------------------ modes

    fn active_mode(&self) -> Option<ActiveMode> {
        self.store.lock().get_pref("active_mode").ok().flatten().and_then(|s| serde_json::from_str(&s).ok())
    }

    /// Notices are kept for later while a mode asks for it (safety ones not).
    pub(crate) fn notices_held(&self, rule: &str) -> bool {
        !matches!(rule, "permissions" | "database" | "battery_low" | "reminder") && self.active_mode().is_some_and(|m| m.hold_notices)
    }

    fn mode_on(&self, ctx: &Ctx, ord: u32, mode: &str) -> Done {
        let Some(m) = MODES.iter().find(|m| m.id == mode) else { return Done::clarify("Which mode: gaming, productivity or battery?") };
        if let Some(a) = self.active_mode() {
            return Done::clarify(if a.mode == m.id { format!("{} mode is already on.", cap_word(m.id)) } else { format!("{} mode is on. Say \"end {} mode\" first, so I can put things back.", cap_word(&a.mode), a.mode) });
        }
        if !self.granted(Scope::Connector("devices".into())) {
            return Done::refuse("Device control is not in your grants. Allow it in Permissions to change the power plan.");
        }
        let plans = match self.desktop.power_plans() {
            Ok(p) => p,
            Err(e) => return Done::refuse(cap(&e.to_string())),
        };
        let now = plans.iter().find(|p| p.active).cloned();
        let want = m.plans.iter().find_map(|n| plans.iter().find(|p| p.name.to_lowercase() == *n)).cloned();
        let bright = m.brightness.filter(|_| self.granted(Scope::Connector("display".into()))).and_then(|b| self.desktop.brightness().ok().filter(|cur| *cur > b).map(|cur| (cur, b)));
        let mut details = Vec::new();
        match (&want, &now) {
            (Some(w), Some(n)) if w.guid != n.guid => details.push(format!("Power plan: {} → {}", n.name, w.name)),
            (Some(w), _) => details.push(format!("Power plan: stays {}", w.name)),
            (None, _) => details.push(format!("Power plan: unchanged (this PC only has {})", plans.iter().map(|p| p.name.clone()).collect::<Vec<_>>().join(", "))),
        }
        if let Some((a, b)) = bright {
            details.push(format!("Screen brightness: {a}% → {b}%"));
        }
        if m.hold_notices {
            details.push("ZENO's ordinary notices wait in the notification list; reminders and low battery still show.".into());
        }
        details.push("Background apps and security services are not touched.".into());
        details.push(format!("\"End {} mode\" puts back exactly what this changes, also after a restart.", m.id));
        let d = self.desktop.clone();
        let mut state = ActiveMode { mode: m.id.into(), plan_before: None, plan_after: None, brightness_before: None, brightness_after: None, hold_notices: m.hold_notices };
        let res = self.reviewed_step(ctx, ord, "mode.apply", json!({"mode": m.id}), format!("Turn on {} mode?", m.id), details, |_| {
            let mut ok = true;
            if let (Some(w), Some(n)) = (&want, &now) {
                if w.guid != n.guid {
                    let after = d.set_power_plan(&w.guid).map_err(Self::adapter_err)?;
                    ok &= after.iter().any(|p| p.guid == w.guid && p.active);
                    state.plan_before = Some((n.guid.clone(), n.name.clone()));
                    state.plan_after = Some(w.guid.clone());
                }
            }
            if let Some((a, b)) = bright {
                if let Ok(seen) = d.set_brightness(b) {
                    ok &= (seen as i32 - b as i32).abs() <= 2;
                    state.brightness_before = Some(a);
                    state.brightness_after = Some(seen);
                }
            }
            self.store.lock().set_pref("active_mode", &serde_json::to_string(&state).unwrap_or_default()).map_err(|e| (StepStatus::Failed, ErrorCode::AdapterError, e.to_string()))?;
            Ok((if ok { StepStatus::Verified } else { StepStatus::Unverified }, format!("settings read back as asked: {ok}"), None))
        });
        Done::from(&res, format!("{} mode is on. Say \"end {} mode\" to put things back.", cap_word(m.id), m.id), "Some settings don't read back as asked. Say \"end mode\" to put them back.")
    }

    fn mode_off(&self, ctx: &Ctx, ord: u32) -> Done {
        let Some(m) = self.active_mode() else { return Done::ok("No mode is on.") };
        let d = self.desktop.clone();
        let mut kept = Vec::new();
        let res = self.step(ctx, ord, "mode.end", None, json!({"mode": m.mode}), true, |_| {
            let mut ok = true;
            // Read first: Windows keeps a brightness per plan, so going back
            // to the old plan changes it by itself.
            let untouched = m.brightness_after.is_some_and(|set| d.brightness().is_ok_and(|b| (b as i32 - set as i32).abs() <= 2));
            if let (Some((guid, name)), Some(set)) = (&m.plan_before, &m.plan_after) {
                let now = d.power_plans().map_err(Self::adapter_err)?;
                if now.iter().any(|p| &p.guid == set && p.active) {
                    let back = d.set_power_plan(guid).map_err(Self::adapter_err)?;
                    ok &= back.iter().any(|p| &p.guid == guid && p.active);
                } else {
                    kept.push(format!("you changed the power plan yourself, so I didn't go back to {name}"));
                }
            }
            if let Some(before) = m.brightness_before {
                if untouched {
                    ok &= d.set_brightness(before).is_ok_and(|b| (b as i32 - before as i32).abs() <= 2);
                } else {
                    kept.push("you changed the brightness yourself, so I left it".into());
                }
            }
            let _ = self.store.lock().delete_pref("active_mode");
            Ok((if ok { StepStatus::Verified } else { StepStatus::Unverified }, format!("previous settings read back: {ok}; left alone: {}", kept.len()), None))
        });
        let held = if m.hold_notices { " Notices show again." } else { "" };
        let say = if kept.is_empty() { format!("{} mode is off and everything is as before.{held}", cap_word(&m.mode)) } else { format!("{} mode is off; {}.{held}", cap_word(&m.mode), kept.join(", and ")) };
        Done::from(&res, say, "Mode ended, but a setting doesn't read back as before. Check the power mode in Settings.")
    }

    // ------------------------------------------------------------ projects and files

    /// Open the page of a dev server ZENO started (its own tracked job, so
    /// no separate site grant), and check it by the page's own title.
    fn open_preview(&self, ctx: &Ctx, ord: u32, project: &str, sess: &mut Session) -> Done {
        let running: Vec<Arc<Job>> = self.jobs.lock().values().filter(|j| j.running() && j.kind == "script" && (project.is_empty() || j.title.to_lowercase().ends_with(&format!(" in {}", project.to_lowercase())))).cloned().collect();
        let withurl: Vec<Arc<Job>> = running.iter().filter(|j| j.url.lock().is_some()).cloned().collect();
        let job = match withurl.as_slice() {
            [one] => one.clone(),
            [] if running.is_empty() => return Done::clarify("No project server I started is running. Say \"run dev in\" and the project's name first."),
            [] => return Done::clarify("The server is starting and hasn't printed its address yet. I'll tell you when it's ready."),
            many => return Done::clarify(format!("Which one: {}?", or_list(&many.iter().map(|j| j.title.clone()).collect::<Vec<_>>()))),
        };
        let url = job.url.lock().clone().unwrap_or_default();
        if !jobs::responds(&url) {
            return Done::clarify("The server started, but the page doesn't respond yet. I'll tell you when it does.");
        }
        let Some(spec) = self.browser() else { return Done::refuse("No browser is in your grants. Allow Edge or Chrome in Permissions.") };
        let want = page_title(&url);
        let d = self.desktop.clone();
        let mut opened: Option<WinInfo> = None;
        let res = self.step(ctx, ord, "project.preview", None, json!({"app": spec.id, "url": url.chars().take(200).collect::<String>()}), true, |_| {
            let w = d.launch(&spec, Some(&url), ctx.cancel, 15_000).map_err(Self::adapter_err)?;
            let port = url.rsplit(':').next().unwrap_or("").trim_end_matches('/').to_string();
            let mark = want.clone().unwrap_or(port).to_lowercase();
            let mut title = w.title.clone();
            for _ in 0..15 {
                title = d.window(&w.identity).map(|x| x.title).unwrap_or(title);
                if !mark.is_empty() && title.to_lowercase().contains(&mark) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(200));
            }
            let ok = !mark.is_empty() && title.to_lowercase().contains(&mark);
            opened = Some(w);
            Ok((if ok { StepStatus::Verified } else { StepStatus::Unverified }, format!("browser title \"{title}\"; page title {want:?}"), None))
        });
        if let Some(w) = &opened {
            let r = self.mint(w, ctx.task_id);
            self.note_window(sess, &r, &w.identity);
        }
        Done::from(&res, format!("The preview is open: {url}."), format!("I opened {url}, but the browser's title doesn't show the page yet."))
    }

    fn restore_backup(&self, ctx: &Ctx, ord: u32, folder: &str) -> Done {
        let (dkey, original) = match self.granted_dir(Some(folder)) {
            Ok(x) => x,
            Err(d) => return d,
        };
        let name = original.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let marker = format!("{} backup ", name.to_lowercase());
        // Dated folders made by "back up …", in the granted folders and one level down.
        let mut found: Vec<(String, PathBuf)> = Vec::new();
        let mut look = |d: &Path| {
            for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
                let n = e.file_name().to_string_lossy().to_lowercase();
                if n.starts_with(&marker) && e.path().is_dir() {
                    found.push((n, e.path()));
                }
            }
        };
        for (_, root) in self.roots_now() {
            look(&root);
            for e in std::fs::read_dir(&root).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())) {
                look(&e.path());
            }
        }
        found.sort();
        let Some((_, src)) = found.pop() else { return Done::clarify(format!("I can't find a backup of {name} in your granted folders. Backups are named \"{name} backup\" and a date.")) };
        let roots = self.roots_now();
        let Some(skey) = files::root_of(&roots, &src).map(|(k, _)| k.clone()) else { return Done::refuse("That backup is outside your grants.") };
        // Next to the original when that place is granted too, else inside it.
        let base = original.parent().filter(|p| files::root_of(&roots, p).is_some()).map(Path::to_path_buf).unwrap_or_else(|| original.clone());
        let target = super::filesx::free_name(&base, &format!("{name} restored {}", ids::now().date()));
        let mut budget = 500_000usize;
        let size = super::filesx::dir_size(&src, &mut budget);
        let details = vec![
            format!("From: {}", files::display(&src)),
            format!("To a new folder: {}", files::display(&target)),
            format!("About {}", super::filesx::human_size(size)),
            "Your current folder is not changed: compare, then keep what you need.".into(),
        ];
        let res = self.reviewed_step(ctx, ord, "files.restore", json!({"folder": dkey, "source": skey, "path": files::display(&target)}), format!("Restore the backup of {name}?"), details, |_| {
            let (mut n, mut b) = (0usize, 0u64);
            super::filesx::copy_tree(&src, &target, &mut n, &mut b).map_err(|e| (StepStatus::Failed, ErrorCode::AdapterError, format!("copy stopped after {n} file(s): {e}")))?;
            let mut budget = 500_000usize;
            let got = super::filesx::dir_size(&target, &mut budget);
            Ok((if got == size { StepStatus::Verified } else { StepStatus::Unverified }, format!("{n} file(s), {} copied and measured", super::filesx::human_size(b)), None))
        });
        Done::from(&res, format!("Restored into {}. Your current {name} is unchanged.", files::display(&target)), "The copy's size differs from the backup. Please check it.")
    }

    /// Count opened folders (personal memory: off when memory is off).
    pub(super) fn note_folder_use(&self, path: &Path) {
        if self.memory_disabled() {
            return;
        }
        let mut m = self.folder_use();
        *m.entry(files::display(path)).or_default() += 1;
        while m.len() > 40 {
            let least = m.iter().min_by_key(|(_, n)| **n).map(|(k, _)| k.clone());
            least.and_then(|k| m.remove(&k));
        }
        let _ = self.store.lock().set_pref("folder_use", &serde_json::to_string(&m).unwrap_or_default());
    }

    fn folder_use(&self) -> BTreeMap<String, u32> {
        self.store.lock().get_pref("folder_use").ok().flatten().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    fn frequent_folders(&self, ctx: &Ctx, ord: u32, open: bool, sess: &mut Session) -> Done {
        if self.memory_disabled() {
            return Done::ok("Memory is off, so I don't keep track of folders. Turn it on in Settings › Memory.");
        }
        let roots = self.roots_now();
        let mut v: Vec<(String, u32)> = self.folder_use().into_iter().filter(|(p, _)| Path::new(p).is_dir() && files::root_of(&roots, Path::new(p)).is_some()).collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        let Some((top, _)) = v.first().cloned() else { return Done::ok("I haven't opened folders for you yet, so there's nothing to go by.") };
        if open {
            let p = PathBuf::from(&top);
            let Some(key) = files::root_of(&roots, &p).map(|(k, _)| k.clone()) else { return Done::refuse("That folder is outside your grants.") };
            return self.open_path(ctx, ord, &key, &p, sess);
        }
        Done::ok(format!("The folders you open most: {}.", v.iter().take(5).map(|(p, n)| format!("{} ({n}×)", Path::new(p).file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_else(|| p.clone()))).collect::<Vec<_>>().join(", ")))
    }

    // ------------------------------------------------------------ failures

    /// Advice for the step that just ended a task, if there is any.
    pub(super) fn advice_for(&self, task_id: &str) -> Option<&'static str> {
        let s = self.task_steps(task_id).into_iter().rfind(|s| s.status != "verified" && s.status != "planned")?;
        advice(&s.tool, s.error_code.as_deref(), s.evidence.as_deref().unwrap_or(""))
    }

    /// "What went wrong?": from the record of the last task that failed.
    fn diagnose(&self, this_task: &str) -> Done {
        let Some(t) = self.list_tasks(20).into_iter().find(|t| t.id != this_task && matches!(t.state.as_str(), "failed" | "partial" | "unverified" | "interrupted")) else {
            return Done::ok("Nothing has gone wrong lately.");
        };
        let steps = self.task_steps(&t.id);
        let done = steps.iter().filter(|s| s.status == "verified").count();
        let bad = steps.iter().rfind(|s| s.status != "verified");
        let mut say = format!("It was \"{}\".", t.summary.trim_end_matches('.'));
        if done > 0 {
            say.push_str(&format!(" {done} step(s) worked."));
        }
        match bad {
            Some(s) => {
                say.push_str(&format!(" Then: {}", cap(s.evidence.as_deref().filter(|e| !e.is_empty()).unwrap_or("I couldn't confirm the result"))));
                if let Some(a) = advice(&s.tool, s.error_code.as_deref(), s.evidence.as_deref().unwrap_or("")) {
                    say.push_str(&format!(" {a}"));
                }
            }
            None => say.push_str(&format!(" {}", t.result_text.clone().unwrap_or_else(|| "I have no more detail.".into()))),
        }
        Done::ok(say)
    }
}

fn cap_word(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// The `<title>` of a local page (loopback only, bounded).
fn page_title(url: &str) -> Option<String> {
    use std::io::Read;
    let host = url.split("://").nth(1)?.split(['/', ':']).next()?;
    if !matches!(host, "localhost" | "127.0.0.1") {
        return None;
    }
    let r = ureq::AgentBuilder::new().timeout(Duration::from_secs(3)).redirects(0).build().get(url).call().ok()?;
    let mut s = String::new();
    r.into_reader().take(200_000).read_to_string(&mut s).ok()?;
    let l = s.to_lowercase();
    let a = l.find("<title>")? + 7;
    let b = l[a..].find("</title>")? + a;
    Some(s.get(a..b)?.trim().to_string()).filter(|t| !t.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advice_names_a_way_forward_or_says_nothing() {
        assert!(advice("ui.invoke", Some("adapter_error"), "no control named x").unwrap().contains("show numbers"));
        assert!(advice("input.keys", Some("adapter_error"), "Windows blocked the key input (a higher-privilege window may be in front)").unwrap().contains("administrator"));
        assert!(advice("app.open", Some("not_granted"), "").is_none());
        assert!(advice("window.show", Some("target_stale"), "").unwrap().contains("again"));
    }
}
