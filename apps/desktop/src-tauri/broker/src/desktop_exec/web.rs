//! ZENO's automation browser (Playwright on Edge, a dedicated profile):
//! open allowed sites, read and summarize the page, list / switch / close
//! tabs, fill a form field (never passwords or payment fields; read back),
//! and reviewed downloads into a granted folder. Every page must be on an
//! allowed site; the worker also blocks navigations elsewhere.

use super::*;

/// "1/3" or "1 of 3" → (1, 3); a label without numbers ("No results") → None.
fn find_label(s: &str) -> Option<(u32, u32)> {
    let n: Vec<u32> = s.split(|c: char| !c.is_ascii_digit()).filter_map(|x| x.parse().ok()).collect();
    Some((*n.first()?, *n.get(1)?))
}

#[cfg(test)]
mod tests {
    #[test]
    fn find_bar_labels() {
        assert_eq!(super::find_label("1/3"), Some((1, 3)));
        assert_eq!(super::find_label("2 of 14 matches"), Some((2, 14)));
        assert_eq!(super::find_label("0/0"), Some((0, 0)));
        assert_eq!(super::find_label("No results"), None);
    }
}

impl Broker {
    pub fn set_browser(&self, f: Option<crate::browser::BrowserFn>) {
        *self.browser_fn.lock() = f;
    }

    fn site_grants(&self) -> Vec<String> {
        self.grants().into_iter().filter(|g| g.scope_kind == "site").map(|g| g.scope_value).collect()
    }

    fn bcall(&self, req: Value) -> Result<Value, Done> {
        let Some(f) = self.browser_fn.lock().clone() else {
            return Err(Done::refuse("ZENO's automation browser isn't set up on this PC (it needs the assistant engine; see Settings › Setup)."));
        };
        let mut req = req;
        req["allowed"] = json!(self.site_grants());
        match f(req) {
            Ok(v) if v["ok"].as_bool() == Some(true) => Ok(v),
            Ok(v) => Err(Done::refuse(format!("{}.", v["error"].as_str().unwrap_or("the browser couldn't do that")))),
            Err(e) => Err(Done::refuse(format!("{e}."))),
        }
    }

    /// Host of the page in front in the automation browser (for its grant).
    /// A page is open in ZENO's automation browser.
    pub(super) fn browser_page_open(&self) -> bool {
        self.browser_fn.lock().is_some() && self.current_host().is_some()
    }

    fn current_host(&self) -> Option<String> {
        let f = self.browser_fn.lock().clone()?;
        let v = f(json!({"op": "tabs", "allowed": self.site_grants()})).ok()?;
        let tabs = v["tabs"].as_array()?;
        let url = tabs.last()?["url"].as_str()?.to_string();
        host_of(&url).map(|(h, _)| h)
    }

    /// Search inside the page in use: ZENO's own browser when it was opened
    /// last, else the Edge/Chrome window in front through its find bar.
    pub(super) fn find_on_page(&self, ctx: &Ctx, ord: u32, text: &str, sess: &mut Session) -> Done {
        if self.auto_browser_last.load(std::sync::atomic::Ordering::SeqCst) {
            if let Some(host) = self.current_host() {
                let mut say = String::new();
                let res = self.step(ctx, ord, "browser.read", None, json!({"site": host}), false, |_| {
                    let v = self.bcall(json!({"op": "find", "text": text})).map_err(|d| (StepStatus::Refused, ErrorCode::AdapterError, d.say))?;
                    let n = v["count"].as_u64().unwrap_or(0);
                    say = match (n, v["near"].as_str()) {
                        (0, _) => format!("\"{text}\" isn't on this page."),
                        (n, near) => format!("\"{text}\" is on this page {}{}.", if n == 1 { "once".to_string() } else { format!("{n} times") }, near.map(|s| format!("; first: \"…{s}…\"")).unwrap_or_default()),
                    };
                    Ok((StepStatus::Verified, format!("{n} match(es) in the page's visible text"), None))
                });
                return Done::from(&res, say, "");
            }
        }
        let tgt = if sess.last.is_some() { Target::It } else { Target::This };
        let (r, id) = match self.resolve_target(&tgt, sess, ctx.task_id) {
            Ok(x) => x,
            Err(d) => return d,
        };
        if !matches!(id.app.as_str(), "edge" | "chrome") {
            return Done::clarify("Which page? Open it in Edge or Chrome first, or say \"open <site> in ZENO's browser\".");
        }
        let mut count = None;
        let d = self.desktop.clone();
        let res = self.step(ctx, ord, "input.type", Some(r.clone()), json!({"text": text}), true, |id| {
            let id = id.ok_or((StepStatus::Refused, ErrorCode::TargetStale, "missing target".into()))?;
            let (back, n) = d.find_in_page(&id, text, ctx.cancel).map_err(Self::adapter_err)?;
            let same = back == text;
            count = n.clone();
            Ok((if same { StepStatus::Verified } else { StepStatus::Unverified }, format!("find bar holds {back:?}; it shows {n:?}"), None))
        });
        if res.status == StepStatus::Verified {
            self.note_window(sess, &r, &id);
        }
        let say = match count.as_deref() {
            Some(n) => match find_label(n) {
                Some((_, 0)) | None => format!("\"{text}\" isn't on this page."),
                Some((at, of)) => format!("\"{text}\" is on this page {}; showing match {at}.", if of == 1 { "once".to_string() } else { format!("{of} times") }),
            },
            None => format!("I put \"{text}\" in {}'s find bar; it didn't tell me how many matches there are.", app_name(&id.app)),
        };
        Done::from(&res, say, "I couldn't confirm the search in the find bar. Press Ctrl+F and look there.")
    }

    pub(super) fn exec_web(&self, ctx: &Ctx, ord: u32, a: &Action) -> Done {
        use Action::*;
        match a {
            BrowseAuto { site } => {
                let Some((host, url)) = host_of(site) else { return Done::clarify("Which website? Say its address, like github.com.") };
                let mut out = None;
                let res = self.step(ctx, ord, "browser.open", None, json!({"site": host, "url": url}), true, |_| {
                    let v = self.bcall(json!({"op": "open", "url": url})).map_err(|d| (StepStatus::Refused, ErrorCode::AdapterError, d.say))?;
                    let title = v["title"].as_str().unwrap_or("").to_string();
                    let at = v["url"].as_str().unwrap_or("").to_string();
                    out = Some(title.clone());
                    self.auto_browser_last.store(true, std::sync::atomic::Ordering::SeqCst);
                    let ok = host_of(&at).map(|(h, _)| h == host || h.ends_with(&format!(".{host}"))).unwrap_or(false);
                    Ok((if ok { StepStatus::Verified } else { StepStatus::Unverified }, format!("page \"{title}\" at {at}"), None))
                });
                Done::from(&res, format!("Opened {host} in ZENO's browser{}.", out.filter(|t| !t.is_empty()).map(|t| format!(": \"{t}\"")).unwrap_or_default()), "")
            }
            PageSummary | PageRead => {
                let Some(host) = self.current_host() else { return Done::clarify("ZENO's browser isn't open. Say \"open <site> in ZENO's browser\" first, or \"read the screen\" for another window.") };
                let mut page: Option<Value> = None;
                let res = self.step(ctx, ord, "browser.read", None, json!({"site": host}), false, |_| {
                    let v = self.bcall(json!({"op": "read"})).map_err(|d| (StepStatus::Refused, ErrorCode::AdapterError, d.say))?;
                    let n = v["text"].as_str().map(|t| t.split_whitespace().count()).unwrap_or(0);
                    page = Some(v);
                    Ok((StepStatus::Verified, format!("read {n} words of the page in memory"), None))
                });
                let Some(v) = page else { return Done::from(&res, "", "") };
                let title = v["title"].as_str().unwrap_or("the page").to_string();
                let text = v["text"].as_str().unwrap_or("").to_string();
                // Multilingual pages: summarize the lines in the reply's script first.
                let lang = *self.reply_lang.lock();
                let tamil = |l: &str| l.chars().any(|c| ('\u{0B80}'..='\u{0BFF}').contains(&c));
                let latin = |l: &str| {
                    let letters: Vec<char> = l.chars().filter(|c| c.is_alphabetic()).collect();
                    !letters.is_empty() && letters.iter().filter(|c| c.is_ascii()).count() * 10 >= letters.len() * 8
                };
                let keep: Vec<&str> = text.lines().filter(|l| if lang == crate::concepts::SpokenLang::Tamil { tamil(l) } else { latin(l) }).collect();
                let body = if keep.iter().map(|l| l.split_whitespace().count()).sum::<usize>() >= 20 { keep.join("\n") } else { text.clone() };
                let doc = crate::docs::Doc { kind: "web".into(), name: title.clone(), pages: vec![body], unit: "page".into(), labels: vec![] };
                if matches!(a, PageRead) {
                    let t: String = text.chars().take(1500).collect();
                    return Done::ok(format!("\"{title}\": {t}{}", if text.chars().count() > 1500 { " …" } else { "" }));
                }
                if let Some(s) = self.doc_model("Summarize this web page in three to five short sentences.", &text) {
                    self.remember_result(&format!("Summary of {title}: {s}"));
                    return Done::ok(s);
                }
                let pts: Vec<String> = crate::docs::summarize(&doc, 4).into_iter().map(|(_, s)| s).collect();
                let s = format!("\"{title}\" ({} words). {}", doc.words(), pts.join(" "));
                self.remember_result(&s);
                Done::ok(s)
            }
            BrowserTabs => {
                let mut say = String::new();
                let res = self.step(ctx, ord, "browser.tabs", None, json!({}), false, |_| {
                    let v = self.bcall(json!({"op": "tabs"})).map_err(|d| (StepStatus::Refused, ErrorCode::AdapterError, d.say))?;
                    let tabs: Vec<String> = v["tabs"].as_array().map(|t| t.iter().map(|x| format!("{}. {}", x["index"], x["title"].as_str().unwrap_or("(untitled)"))).collect()).unwrap_or_default();
                    say = if tabs.is_empty() { "ZENO's browser has no tabs open.".into() } else { format!("{} tab(s): {}.", tabs.len(), tabs.join("; ")) };
                    Ok((StepStatus::Verified, format!("{} tab(s)", tabs.len()), None))
                });
                Done::from(&res, say, "")
            }
            SwitchTab { n } | CloseTab { n } => {
                let close = matches!(a, CloseTab { .. });
                let (op, tool) = if close { ("close_tab", "browser.close_tab") } else { ("switch", "browser.switch_tab") };
                let mut say = String::new();
                let res = self.step(ctx, ord, tool, None, json!({"tab": n.to_string()}), true, |_| {
                    let v = self.bcall(json!({"op": op, "index": n})).map_err(|d| (StepStatus::Refused, ErrorCode::AdapterError, d.say))?;
                    say = if close {
                        format!("Closed tab {n} (\"{}\"); {} left.", v["closed"]["title"].as_str().unwrap_or(""), v["left"])
                    } else {
                        format!("Tab {n}: \"{}\".", v["title"].as_str().unwrap_or(""))
                    };
                    Ok((StepStatus::Verified, say.clone(), None))
                });
                Done::from(&res, say, "")
            }
            FillField { field, value } => {
                let Some(host) = self.current_host() else { return Done::clarify("ZENO's browser isn't open.") };
                let mut say = String::new();
                let res = self.step(ctx, ord, "browser.fill", None, json!({"site": host, "field": field, "chars": value.chars().count().to_string()}), true, |_| {
                    let v = self.bcall(json!({"op": "fill", "field": field, "value": value})).map_err(|d| (StepStatus::Refused, ErrorCode::AdapterError, d.say))?;
                    say = format!("Filled \"{field}\" with \"{value}\". Nothing was submitted.");
                    Ok((StepStatus::Verified, format!("field read back: {} characters", v["value"].as_str().map(|s| s.chars().count()).unwrap_or(0)), None))
                });
                Done::from(&res, say, "")
            }
            PageDownload { name } => {
                let Some(host) = self.current_host() else { return Done::clarify("ZENO's browser isn't open.") };
                let roots = files::roots(&self.policy.lock().grants().to_vec(), ids::now());
                let dl = roots.iter().find(|(_, p)| p.file_name().map(|n| n.to_string_lossy().eq_ignore_ascii_case("downloads")).unwrap_or(false)).cloned();
                let Some((key, dir)) = dl else { return Done::refuse("Downloads isn't in your granted folders; allow it in Permissions to save downloads there.") };
                let details = vec![
                    format!("From: {host} (link \"{name}\")"),
                    format!("Saved to: {}", files::display(&dir)),
                    "ZENO never opens or runs what it downloads. Files over 2 GB are removed.".into(),
                ];
                let mut saved = String::new();
                let res = self.reviewed_step(ctx, ord, "browser.download", json!({"site": host, "folder": key, "link": name}), format!("Download \"{name}\" from {host}?"), details, |_| {
                    let v = self.bcall(json!({"op": "download", "name": name, "folder": files::display(&dir)})).map_err(|d| (StepStatus::Refused, ErrorCode::AdapterError, d.say))?;
                    let p = PathBuf::from(v["path"].as_str().unwrap_or(""));
                    let size = v["size"].as_u64().unwrap_or(0);
                    saved = files::display(&p);
                    let ok = std::fs::metadata(&p).map(|m| m.len() == size).unwrap_or(false);
                    Ok((if ok { StepStatus::Verified } else { StepStatus::Unverified }, format!("saved {saved} ({size} bytes)"), None))
                });
                Done::from(&res, format!("Saved it as {saved}."), "")
            }
            _ => Done::refuse("That action isn't available here."),
        }
    }
}
