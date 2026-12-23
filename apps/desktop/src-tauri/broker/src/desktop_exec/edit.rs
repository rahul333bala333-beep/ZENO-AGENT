//! Text selection and editing, drag and drop, and the audio output device.

use super::*;
use crate::adapters::desktop::{AudioOutput, TextField, UiTarget};
use crate::textedit;

/// Devices whose name or kind fits what was said ("my headset").
pub(crate) fn match_outputs<'a>(all: &'a [AudioOutput], said: &str) -> Vec<&'a AudioOutput> {
    let n = said.to_lowercase();
    let n = n.trim().trim_start_matches("the ").trim_start_matches("my ").trim();
    let lower = |d: &AudioOutput| d.name.to_lowercase();
    let exact: Vec<&AudioOutput> = all.iter().filter(|d| lower(d) == n).collect();
    if !exact.is_empty() {
        return exact;
    }
    const HEAD: &[&str] = &["headset", "headphone", "headphones", "earphone", "earphones", "earbuds", "buds", "airpods"];
    const SPEAK: &[&str] = &["speaker", "speakers", "laptop speaker", "laptop speakers"];
    const SCREEN: &[&str] = &["tv", "monitor", "hdmi", "display", "television"];
    let any = |d: &AudioOutput, ws: &[&str]| ws.iter().any(|w| lower(d).contains(w));
    if HEAD.contains(&n) {
        return all.iter().filter(|d| any(d, &["headset", "headphone", "earphone", "earbud", "buds", "airpod", "hands-free"])).collect();
    }
    if SPEAK.contains(&n) {
        return all.iter().filter(|d| any(d, &["speaker"])).collect();
    }
    if SCREEN.contains(&n) {
        return all.iter().filter(|d| any(d, &["hdmi", "display audio", "nvidia high definition", "tv", "monitor"])).collect();
    }
    let words: Vec<&str> = n.split_whitespace().filter(|w| !matches!(*w, "device" | "output" | "audio" | "sound")).collect();
    if words.is_empty() {
        return vec![];
    }
    all.iter().filter(|d| words.iter().all(|w| lower(d).contains(w))).collect()
}

fn names(all: &[AudioOutput]) -> String {
    all.iter().map(|d| if d.default { format!("{} (in use)", d.name) } else { d.name.clone() }).collect::<Vec<_>>().join(", ")
}

fn chars(t: &str, a: usize, b: usize) -> String {
    t.chars().skip(a).take(b - a).collect()
}

fn short(s: &str) -> String {
    let one = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() > 80 { format!("{}…", one.chars().take(80).collect::<String>()) } else { one }
}

impl Broker {
    /// The window and its editable text, inside the grant.
    pub(super) fn text_target(&self, ctx: &Ctx, sess: &Session, span: &textedit::Span) -> Result<(String, Identity, TextField), Done> {
        // "Replace it" is about the text selected last, even if another
        // window came to the front meanwhile.
        let t = if *span == textedit::Span::Current { Target::It } else { Target::This };
        let (r, id) = self.resolve_target(&t, sess, ctx.task_id)?;
        if !self.granted(Scope::App(id.app.clone())) {
            let app = if id.app == "unapproved" { "That app".into() } else { app_name(&id.app) };
            return Err(Done::refuse(format!("{app} is not in your grants. Allow it in Permissions to select or edit text there.")));
        }
        match self.desktop.text_field(&id) {
            Ok(f) if f.writable => Ok((r, id, f)),
            Ok(_) => Err(Done::refuse("That text is read-only.")),
            Err(crate::adapters::AdapterError::Other(m)) if m.starts_with("handback") => Err(Done { status: StepStatus::HandedBack, say: "That's a password field, so it stays with you.".into(), kind: ReplyKind::Handback }),
            Err(e) => Err(Done::refuse(cap(&e.to_string()))),
        }
    }

    /// One reviewed text change: select, compare, replace, read everything back.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn apply_edit(&self, ctx: &Ctx, ord: u32, (r, id, f): (String, Identity, TextField), e: textedit::Edit, title: &str, say: &str, sess: &mut Session) -> Done {
        let d = self.desktop.clone();
        let mut details = vec![format!("In: {} (\"{}\")", app_name(&id.app), short(&id.document))];
        details.extend(textedit::preview(&f.text, &e));
        // The exact texts are part of what is approved.
        let args = json!({"what": title.chars().take(200).collect::<String>(), "old_sha": sha(&e.old), "new_sha": sha(&e.new), "doc_sha": sha(&f.text)});
        let res = self.reviewed_on(ctx, ord, "text.replace", Some((r.clone(), id.clone())), args, format!("{title} in {}?", app_name(&id.app)), details, |id| {
            let id = id.ok_or((StepStatus::Refused, ErrorCode::TargetStale, "missing target".into()))?;
            let got = d.select_text(&id, &f.key, &f.text, e.start, e.end, ctx.cancel).map_err(Self::adapter_err)?;
            if got != e.old {
                return Err((StepStatus::Refused, ErrorCode::TargetStale, "I couldn't select exactly that text, so I changed nothing".into()));
            }
            let seen = d.replace_selection(&id, &f.key, &f.text, &e.old, &e.new, ctx.cancel).map_err(Self::adapter_err)?;
            let ok = seen == e.after;
            Ok((if ok { StepStatus::Verified } else { StepStatus::Unverified }, format!("replaced {} with {} characters; the whole text reads back as expected: {ok}", e.old.chars().count(), e.new.chars().count()), None))
        });
        if res.status == StepStatus::Verified {
            self.note_window(sess, &r, &id);
            self.push_undo(UndoEntry::Text { identity: id, key: f.key, before: f.text, after: e.after, start: e.start, old: e.old, new: e.new });
        }
        Done::from(&res, say, "I made the change, but the text doesn't read back the way I expected. Please check it; Ctrl+Z undoes it.")
    }

    pub(super) fn exec_edit(&self, ctx: &Ctx, ord: u32, a: &Action, sess: &mut Session) -> Done {
        use Action::*;
        let d = self.desktop.clone();
        match a {
            SelectText { span } => {
                let (r, id, f) = match self.text_target(ctx, sess, span) {
                    Ok(x) => x,
                    Err(d) => return d,
                };
                let (s, e) = match textedit::locate(&f.text, f.selection, span) {
                    Ok(x) => x,
                    Err(m) => return Done::clarify(cap(&m)),
                };
                let want = chars(&f.text, s, e);
                let res = self.step(ctx, ord, "text.select", Some(r.clone()), json!({"what": span.label().chars().take(200).collect::<String>()}), true, |id| {
                    let id = id.ok_or((StepStatus::Refused, ErrorCode::TargetStale, "missing target".into()))?;
                    let got = d.select_text(&id, &f.key, &f.text, s, e, ctx.cancel).map_err(Self::adapter_err)?;
                    Ok((if got == want { StepStatus::Verified } else { StepStatus::Unverified }, format!("{} characters selected; read back {}", want.chars().count(), if got == want { "equal" } else { "different" }), None))
                });
                if res.status == StepStatus::Verified {
                    self.note_window(sess, &r, &id);
                }
                Done::from(&res, format!("Selected {}: \"{}\".", span.label(), short(&want)), "I tried to select it, but the app shows a different selection.")
            }
            EditText { span, op } => {
                let (r, id, f) = match self.text_target(ctx, sess, span) {
                    Ok(x) => x,
                    Err(d) => return d,
                };
                let at = match textedit::locate(&f.text, f.selection, span) {
                    Ok(x) => x,
                    Err(m) => return Done::clarify(cap(&m)),
                };
                let e = textedit::plan(&f.text, at, op);
                if e.old == e.new {
                    return Done::ok("It already says that; nothing changed.");
                }
                let title = format!("Change {}", span.label().chars().take(80).collect::<String>());
                let say = if e.new.is_empty() { format!("Deleted {}.", span.label()) } else { format!("Changed {}. The rest is as it was.", span.label()) };
                self.apply_edit(ctx, ord, (r, id, f), e, &title, &say, sess)
            }
            DragDrop { item, dest } => self.drag_drop(ctx, ord, item, dest, sess),
            AudioOutputs => {
                let mut say = String::new();
                let res = self.step(ctx, ord, "audio.outputs", None, json!({}), false, |_| {
                    let v = d.audio_outputs().map_err(Self::adapter_err)?;
                    say = match v.len() {
                        0 => "Windows shows no active sound output.".into(),
                        1 => format!("Only one sound output is active: {}.", v[0].name),
                        n => format!("{n} sound outputs: {}.", names(&v)),
                    };
                    Ok((StepStatus::Verified, format!("{} active playback device(s)", v.len()), None))
                });
                Done::from(&res, say, "")
            }
            SetAudioOutput { name } => {
                if !self.granted(Scope::Connector("audio".into())) {
                    return Done::refuse("Volume control is not in your grants. Allow it in Permissions to change the sound output.");
                }
                let all = match d.audio_outputs() {
                    Ok(v) => v,
                    Err(e) => return Done::refuse(cap(&e.to_string())),
                };
                let hits = match_outputs(&all, name);
                let pick = match hits.as_slice() {
                    [one] => (*one).clone(),
                    [] => return Done::clarify(format!("I don't see \"{name}\" among the active sound outputs: {}. If it's a Bluetooth device, connect it first.", names(&all))),
                    many => return Done::clarify(format!("Which one: {}?", or_list(&many.iter().map(|d| d.name.clone()).collect::<Vec<_>>()))),
                };
                if pick.default {
                    return Done::ok(format!("Sound already goes to {}.", pick.name));
                }
                let before = all.iter().find(|x| x.default).cloned();
                let details = vec![
                    format!("From: {}", before.as_ref().map(|b| b.name.clone()).unwrap_or_else(|| "no default output".into())),
                    format!("To: {}", pick.name),
                    "All apps that follow the Windows default move to it. \"Undo that\" switches back.".into(),
                ];
                let res = self.reviewed_step(ctx, ord, "audio.output", json!({"device": pick.id.chars().take(200).collect::<String>()}), format!("Send sound to {}?", pick.name), details, |_| {
                    let now = d.set_audio_output(&pick.id).map_err(Self::adapter_err)?;
                    let ok = now.iter().any(|x| x.id == pick.id && x.default);
                    Ok((if ok { StepStatus::Verified } else { StepStatus::Unverified }, format!("default playback device read back: {ok}"), None))
                });
                if let (StepStatus::Verified, Some(b)) = (res.status, before) {
                    self.push_undo(UndoEntry::AudioOutput { before: b, after: pick.clone() });
                }
                Done::from(&res, format!("Sound now goes to {}.", pick.name), "I asked Windows to switch, but it still reports the old output. Choose it in Settings › Sound.")
            }
            _ => Done::refuse("That action isn't available here."),
        }
    }

    /// Exactly one visible element with this name, or a question.
    pub(super) fn one_item(&self, id: &Identity, name: &str) -> Result<Option<UiTarget>, Done> {
        let hits = self.desktop.find_items(id, name).map_err(|e| Done::refuse(cap(&e.to_string())))?;
        match hits.as_slice() {
            [] => Ok(None),
            [one] => Ok(Some(one.clone())),
            many => Err(Done::clarify(format!("{} things here are called \"{name}\" ({}). Say the full name of the one you mean.", many.len(), many.iter().take(4).map(|t| format!("{} \"{}\"", t.kind, t.name)).collect::<Vec<_>>().join(", ")))),
        }
    }

    fn drag_drop(&self, ctx: &Ctx, ord: u32, item: &str, dest: &str, sess: &mut Session) -> Done {
        let (r, id) = match self.resolve_target(&Target::This, sess, ctx.task_id) {
            Ok(x) => x,
            Err(d) => return d,
        };
        if !self.granted(Scope::App(id.app.clone())) {
            return Done::refuse("That window's app is not in your grants. Allow it in Permissions first.");
        }
        let a = match self.one_item(&id, item) {
            Ok(Some(t)) => t,
            Ok(None) => return Done::clarify(format!("I don't see \"{item}\" in {}.", app_name(&id.app))),
            Err(d) => return d,
        };
        // The destination: in the same window, else the window of a named app.
        let (to, b) = match self.one_item(&id, dest) {
            Err(d) => return d,
            Ok(Some(t)) => (id.clone(), t),
            Ok(None) => {
                let Some(app) = desktop::resolve_app(dest) else { return Done::clarify(format!("I don't see \"{dest}\" in {}.", app_name(&id.app))) };
                if !self.granted(Scope::App(app.id.into())) {
                    return Done::refuse(format!("{} is not in your grants. Allow it in Permissions first.", app.name));
                }
                let Some(w) = self.desktop.windows_of(&app).into_iter().find(|w| !w.minimized) else { return Done::clarify(format!("No {} window is open.", app.name)) };
                let f = match self.desktop.text_field(&w.identity) {
                    Ok(f) => f,
                    Err(_) => return Done::refuse(format!("I can't find a safe place in {} to drop it. Name the exact spot, for example a folder or list.", app.name)),
                };
                let spot = self.desktop.find_items(&w.identity, &f.name).ok().and_then(|v| v.into_iter().find(|t| t.key == f.key));
                match spot {
                    Some(t) => (w.identity, t),
                    None => return Done::refuse(format!("I can't find a safe place in {} to drop it.", app.name)),
                }
            }
        };
        if a.key == b.key {
            return Done::clarify("That's the same thing twice. Where should it go?");
        }
        let place = if to.top_hwnd == id.top_hwnd { String::new() } else { format!(" in {}", app_name(&to.app)) };
        let details = vec![
            format!("Drag: {} \"{}\" in {}", a.kind, a.name, app_name(&id.app)),
            format!("Onto: {} \"{}\"{place}", b.kind, b.name),
            "ZENO moves the mouse for about a second. Moving it yourself, or Esc, cancels.".into(),
            "What a drop does is up to the app: in File Explorer it moves the file (or copies it to another drive).".into(),
        ];
        let d = self.desktop.clone();
        let mut seen = desktop::DragSeen::default();
        let cut = |s: &str| s.chars().take(120).collect::<String>();
        let args = json!({"item": cut(&a.name), "dest": cut(&b.name), "item_key": cut(&a.key), "dest_key": cut(&b.key)});
        let res = self.reviewed_on(ctx, ord, "ui.drag", Some((r.clone(), id.clone())), args, format!("Drag \"{}\" onto \"{}\"?", cut(&a.name), cut(&b.name)), details, |src| {
            let src = src.ok_or((StepStatus::Refused, ErrorCode::TargetStale, "missing target".into()))?;
            // The review took the focus and time: the adapter finds both ends
            // again and refuses if anything changed.
            seen = d.drag(&src, &a, &to, &b, ctx.cancel).map_err(Self::adapter_err)?;
            let ok = seen.left_source || seen.at_destination;
            Ok((if ok { StepStatus::Verified } else { StepStatus::Unverified }, format!("item left its place: {}; seen at the destination: {}", seen.left_source, seen.at_destination), None))
        });
        if res.status == StepStatus::Verified {
            self.note_window(sess, &r, &id);
        }
        let say = if seen.at_destination { format!("Dragged \"{}\" onto \"{}\"; it's there now.", a.name, b.name) } else { format!("Dragged \"{}\" onto \"{}\"; it left its old place.", a.name, b.name) };
        Done::from(&res, say, format!("I dropped \"{}\" on \"{}\", but nothing visibly changed. The app may not accept it.", a.name, b.name))
    }
}

fn sha(s: &str) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(s.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outputs_are_matched_by_name_or_kind() {
        let o = |n: &str| AudioOutput { id: n.into(), name: n.into(), default: false };
        let all = vec![o("Speakers (Realtek(R) Audio)"), o("Headphones (WH-1000XM4 Stereo)"), o("LG TV (NVIDIA High Definition Audio)")];
        let m = |s: &str| match_outputs(&all, s).iter().map(|d| d.name.clone()).collect::<Vec<_>>();
        assert_eq!(m("my headset"), vec!["Headphones (WH-1000XM4 Stereo)"]);
        assert_eq!(m("the speakers"), vec!["Speakers (Realtek(R) Audio)"]);
        assert_eq!(m("tv"), vec!["LG TV (NVIDIA High Definition Audio)"]);
        assert_eq!(m("wh-1000xm4"), vec!["Headphones (WH-1000XM4 Stereo)"]);
        assert!(m("bose").is_empty() && m("audio device").is_empty());
    }
}
