//! Window layouts: corners, halves and thirds, centering, resizing, two
//! windows side by side or stacked, tiling, full screen, closing an app
//! through its own close (which asks about unsaved work) and listing the
//! open apps. Every move is read back (DWM frame) and can be undone.

use super::*;
use crate::adapters::desktop::CloseOutcome;

/// Gap between arranged windows (physical px).
const GAP: i32 = 8;

/// The rectangle for a named position inside a work area.
pub(crate) fn place_rect(work: &Rect, pos: &str, current: &Rect) -> Option<Rect> {
    let (l, t, r, b) = (work.left, work.top, work.right, work.bottom);
    let (w, h) = (r - l, b - t);
    let (mx, my) = (l + w / 2, t + h / 2);
    let third = w / 3;
    Some(match pos {
        "top_left" => Rect { left: l, top: t, right: mx, bottom: my },
        "top_right" => Rect { left: mx, top: t, right: r, bottom: my },
        "bottom_left" => Rect { left: l, top: my, right: mx, bottom: b },
        "bottom_right" => Rect { left: mx, top: my, right: r, bottom: b },
        "top_half" => Rect { left: l, top: t, right: r, bottom: my },
        "bottom_half" => Rect { left: l, top: my, right: r, bottom: b },
        "left_third" => Rect { left: l, top: t, right: l + third, bottom: b },
        "middle_third" => Rect { left: l + third, top: t, right: l + 2 * third, bottom: b },
        "right_third" => Rect { left: l + 2 * third, top: t, right: r, bottom: b },
        "center" => {
            // Keep its size (at most 90 % of the work area), centered.
            let cw = (current.right - current.left).clamp(200, w * 9 / 10);
            let ch = (current.bottom - current.top).clamp(150, h * 9 / 10);
            Rect { left: mx - cw / 2, top: my - ch / 2, right: mx - cw / 2 + cw, bottom: my - ch / 2 + ch }
        }
        _ => return None,
    })
}

/// Grow or shrink around the center by `pct` percent, kept inside the work area.
pub(crate) fn resize_rect(work: &Rect, cur: &Rect, pct: i32) -> Rect {
    let (w, h) = (cur.right - cur.left, cur.bottom - cur.top);
    let nw = (w * (100 + pct) / 100).clamp(240, work.right - work.left);
    let nh = (h * (100 + pct) / 100).clamp(160, work.bottom - work.top);
    let cx = (cur.left + cur.right) / 2;
    let cy = (cur.top + cur.bottom) / 2;
    let mut left = cx - nw / 2;
    let mut top = cy - nh / 2;
    left = left.clamp(work.left, work.right - nw);
    top = top.clamp(work.top, work.bottom - nh);
    Rect { left, top, right: left + nw, bottom: top + nh }
}

/// Rectangles for `n` windows (1–4) in a layout.
pub(crate) fn arrange_rects(work: &Rect, n: usize, layout: &str) -> Vec<Rect> {
    let (l, t, r, b) = (work.left, work.top, work.right, work.bottom);
    let (mx, my) = ((l + r) / 2, (t + b) / 2);
    let g = GAP / 2;
    match (n, layout) {
        (0, _) => vec![],
        (1, _) => vec![work.clone()],
        (2, "stacked") => vec![Rect { left: l, top: t, right: r, bottom: my - g }, Rect { left: l, top: my + g, right: r, bottom: b }],
        (2, _) => vec![Rect { left: l, top: t, right: mx - g, bottom: b }, Rect { left: mx + g, top: t, right: r, bottom: b }],
        (3, _) => vec![
            Rect { left: l, top: t, right: mx - g, bottom: b },
            Rect { left: mx + g, top: t, right: r, bottom: my - g },
            Rect { left: mx + g, top: my + g, right: r, bottom: b },
        ],
        _ => vec![
            Rect { left: l, top: t, right: mx - g, bottom: my - g },
            Rect { left: mx + g, top: t, right: r, bottom: my - g },
            Rect { left: l, top: my + g, right: mx - g, bottom: b },
            Rect { left: mx + g, top: my + g, right: r, bottom: b },
        ],
    }
}

/// Apps that toggle real full screen with F11.
fn has_f11(app: &str) -> bool {
    matches!(app, "edge" | "chrome" | "explorer" | "vscode" | "antigravity") || desktop::app_by_id(app).map(|a| a.browser).unwrap_or(false)
}

impl Broker {
    pub(super) fn exec_layout(&self, ctx: &Ctx, ord: u32, a: &Action, sess: &mut Session) -> Done {
        use Action::*;
        match a {
            Place { target, pos } => {
                let (r, id) = match self.resolve_target(target, sess, ctx.task_id) {
                    Ok(x) => x,
                    Err(d) => return d,
                };
                let Some(work) = self.work_area_of(&id) else { return Done::refuse("I can't read the display this window is on.") };
                let cur = match self.window.bounds(&id) {
                    Ok(b) => b,
                    Err(e) => return Done::refuse(format!("I can't read where {} is: {e}.", app_name(&id.app))),
                };
                let Some(want) = place_rect(&work, pos, &cur) else { return Done::clarify("Where should it go? For example top-left, center or right third.") };
                self.move_one(ctx, ord, &r, &id, &want, pos, sess, format!("{} is at the {}.", app_name(&id.app), pos.replace('_', " ")))
            }
            Resize { target, pct } => {
                let (r, id) = match self.resolve_target(target, sess, ctx.task_id) {
                    Ok(x) => x,
                    Err(d) => return d,
                };
                let Some(work) = self.work_area_of(&id) else { return Done::refuse("I can't read the display this window is on.") };
                let cur = match self.window.bounds(&id) {
                    Ok(b) => b,
                    Err(e) => return Done::refuse(format!("I can't read where {} is: {e}.", app_name(&id.app))),
                };
                let want = resize_rect(&work, &cur, *pct);
                if want == cur {
                    return Done::ok(format!("{} is already as {} as this display allows.", app_name(&id.app), if *pct > 0 { "big" } else { "small" }));
                }
                let word = if *pct > 0 { "bigger" } else { "smaller" };
                self.move_one(ctx, ord, &r, &id, &want, &format!("resize {pct}%"), sess, format!("Made {} {word}.", app_name(&id.app)))
            }
            Arrange { targets, layout } => self.arrange(ctx, ord, targets, layout, sess),
            FullScreen { target } => {
                let (r, id) = match self.resolve_target(target, sess, ctx.task_id) {
                    Ok(x) => x,
                    Err(d) => return d,
                };
                if has_f11(&id.app) {
                    let Some(ch) = crate::keys::allowed().into_iter().map(|(_, c)| c).find(|c| c.label == "F11") else {
                        return Done::refuse("Full screen isn't available.");
                    };
                    let dd = self.desktop.clone();
                    let cancel = &ctx.cancel;
                    let res = self.step(ctx, ord, "input.keys", Some(r.clone()), json!({"chord": "F11"}), true, |id| {
                        let id = id.ok_or((StepStatus::Refused, ErrorCode::TargetStale, "missing target".into()))?;
                        dd.send_chord(&id, &ch, cancel).map_err(Self::adapter_err)?;
                        Ok((StepStatus::Verified, "F11 delivered while the target was the foreground window".into(), None))
                    });
                    if res.status == StepStatus::Verified {
                        self.note_window(sess, &r, &id);
                    }
                    return Done::from(&res, format!("{} is full screen. Say \"exit full screen\" or press F11 to leave it.", app_name(&id.app)), "");
                }
                // No full-screen mode: the closest is maximize.
                self.exec_action(ctx, ord, &Action::Window { target: Target::App(id.app.clone()), cmd: ShowCmd::Maximize }, sess)
            }
            CloseApp { target } => self.close_app(ctx, ord, target, sess),
            RunningApps => {
                let apps = self.desktop.running_apps();
                let mut say = String::new();
                let res = self.step(ctx, ord, "apps.running", None, json!({}), false, |_| {
                    say = if apps.is_empty() {
                        "I don't see any app windows open.".into()
                    } else {
                        let items: Vec<String> = apps.iter().map(|(_, name, n)| if *n > 1 { format!("{name} ({n} windows)") } else { name.clone() }).collect();
                        format!("Open now: {}.", items.join(", "))
                    };
                    Ok((StepStatus::Verified, format!("{} apps with visible windows", apps.len()), None))
                });
                Done::from(&res, say, "")
            }
            _ => Done::refuse("That action isn't available here."),
        }
    }

    fn work_area_of(&self, id: &Identity) -> Option<Rect> {
        let ds = self.window.displays();
        let d = self.window.display_of(id).and_then(|i| ds.iter().find(|x| x.index == i).cloned()).or_else(|| ds.iter().find(|d| d.primary).cloned())?;
        Some(d.work)
    }

    #[allow(clippy::too_many_arguments)]
    fn move_one(&self, ctx: &Ctx, ord: u32, r: &str, id: &Identity, want: &Rect, what: &str, sess: &mut Session, ok_say: String) -> Done {
        let wa = self.window.clone();
        let mut moved: Option<(Rect, Rect)> = None;
        let res = self.step(ctx, ord, "window.arrange", Some(r.to_string()), json!({"layout": what}), true, |id| {
            let id = id.ok_or((StepStatus::Refused, ErrorCode::TargetStale, "missing target".into()))?;
            let before = wa.bounds(&id).map_err(Self::adapter_err)?;
            match wa.set_bounds(&id, want) {
                Ok(after) => {
                    moved = Some((before.clone(), after.clone()));
                    Ok((StepStatus::Verified, format!("bounds {before:?} -> {after:?}"), None))
                }
                Err(e) => {
                    // Many apps have a minimum size: report where it really is.
                    let after = wa.bounds(&id).ok();
                    if let Some(a) = &after {
                        if *a != before {
                            moved = Some((before.clone(), a.clone()));
                        }
                    }
                    Ok((StepStatus::Unverified, format!("asked for {want:?}; the window reports {after:?} ({e})"), None))
                }
            }
        });
        if let Some((b, a)) = moved {
            self.push_undo(UndoEntry::Bounds { identity: id.clone(), before: b, after: a });
            self.note_window(sess, r, id);
        }
        Done::from(&res, ok_say, format!("{} moved, but not exactly there (the app may have a minimum size).", app_name(&id.app)))
    }

    fn arrange(&self, ctx: &Ctx, ord: u32, targets: &[Target], layout: &str, sess: &mut Session) -> Done {
        // Resolve every window first: nothing moves unless all are known.
        let mut wins: Vec<(String, Identity)> = Vec::new();
        if targets.is_empty() {
            for (app, _, _) in self.desktop.running_apps() {
                if wins.len() >= 4 {
                    break;
                }
                if !self.policy.lock().grants().iter().any(|g| g.scope_kind == "app" && g.scope_value == app) {
                    continue;
                }
                if let Ok(x) = self.resolve_target(&Target::App(app.clone()), sess, ctx.task_id) {
                    wins.push(x);
                }
            }
            if wins.len() < 2 {
                return Done::clarify("I need at least two open windows of apps you've allowed to arrange them. Which ones?");
            }
        } else {
            for t in targets.iter().take(4) {
                match self.resolve_target(t, sess, ctx.task_id) {
                    Ok(x) => {
                        if wins.iter().any(|(_, w)| w.top_hwnd == x.1.top_hwnd) {
                            return Done::clarify("Those are the same window. Which two windows should I arrange?");
                        }
                        wins.push(x)
                    }
                    Err(d) => return d,
                }
            }
        }
        let Some(work) = self.work_area_of(&wins[0].1) else { return Done::refuse("I can't read the display.") };
        let rects = arrange_rects(&work, wins.len(), layout);
        let mut placed = 0;
        let mut failed: Vec<String> = Vec::new();
        for (i, ((r, id), want)) in wins.iter().zip(rects.iter()).enumerate() {
            let d = self.move_one(ctx, ord + i as u32 * 1000, r, id, want, layout, sess, String::new());
            match d.status {
                StepStatus::Verified => placed += 1,
                StepStatus::Unverified => {
                    placed += 1;
                    failed.push(app_name(&id.app));
                }
                _ => return d,
            }
        }
        let names: Vec<String> = wins.iter().map(|(_, id)| app_name(&id.app)).collect();
        let how = match layout {
            "stacked" => "one above the other",
            "side_by_side" => "side by side",
            _ => "in a grid",
        };
        if failed.is_empty() {
            Done::ok(format!("Arranged {} {how}.", or_list(&names).replace(" or ", " and ")))
        } else {
            Done { status: StepStatus::Unverified, say: format!("Arranged {placed} windows {how}; {} kept a size of its own.", failed.join(", ")), kind: ReplyKind::Result }
        }
    }

    fn close_app(&self, ctx: &Ctx, ord: u32, target: &Target, sess: &mut Session) -> Done {
        let (r, id) = match self.resolve_target(target, sess, ctx.task_id) {
            Ok(x) => x,
            Err(d) => return d,
        };
        if id.app == "unapproved" || desktop::app_by_id(&id.app).is_none() {
            return Done::refuse("I only close apps you've allowed.");
        }
        let title = self.desktop.window(&id).map(|w| w.title).unwrap_or_default();
        // ZENO's own close is not a crash for a watcher of this app.
        self.end_app_watch(&app_name(&id.app));
        let unsaved = desktop::title_suggests_unsaved(&title);
        let dd = self.desktop.clone();
        let name = app_name(&id.app);
        let mut outcome = CloseOutcome::StillOpen;
        let run = |id: Option<Identity>, outcome: &mut CloseOutcome| -> Result<(StepStatus, String, Option<TextDiff>), StepErr> {
            let id = id.ok_or((StepStatus::Refused, ErrorCode::TargetStale, "missing target".into()))?;
            *outcome = dd.close_window(&id, 4000).map_err(Self::adapter_err)?;
            Ok(match outcome {
                CloseOutcome::Closed => (StepStatus::Verified, "the window is gone after the app's own close".into(), None),
                CloseOutcome::AskingToSave => (StepStatus::Unverified, "the app is asking about unsaved work; the choice is yours".into(), None),
                CloseOutcome::StillOpen => (StepStatus::Unverified, "the window is still open".into(), None),
            })
        };
        let res = if unsaved {
            // Signs of unsaved work: the user confirms in the trusted review first.
            let details = vec![
                format!("Window: {}", title.chars().take(80).collect::<String>()),
                "Its title suggests unsaved changes. ZENO asks the app to close normally; the app will ask you whether to save. ZENO never forces it.".into(),
            ];
            self.reviewed_step(ctx, ord, "window.close_unsaved", json!({"app": id.app}), format!("Close {name}?"), details, |_| run(Some(id.clone()), &mut outcome))
        } else {
            self.step(ctx, ord, "window.close", Some(r.clone()), json!({}), true, |i| run(i, &mut outcome))
        };
        match outcome {
            CloseOutcome::Closed => Done::from(&res, format!("Closed {name}."), ""),
            CloseOutcome::AskingToSave => Done { status: StepStatus::Unverified, say: format!("{name} is asking whether to save your work. Choose in its dialog; I won't answer it for you."), kind: ReplyKind::Result },
            CloseOutcome::StillOpen => Done::from(&res, "", format!("{name} is still open (it may be busy or asking something).")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: Rect = Rect { left: 0, top: 0, right: 1920, bottom: 1032 };

    #[test]
    fn named_places_split_the_work_area() {
        let cur = Rect { left: 100, top: 100, right: 900, bottom: 700 };
        assert_eq!(place_rect(&WORK, "top_left", &cur), Some(Rect { left: 0, top: 0, right: 960, bottom: 516 }));
        assert_eq!(place_rect(&WORK, "bottom_right", &cur), Some(Rect { left: 960, top: 516, right: 1920, bottom: 1032 }));
        assert_eq!(place_rect(&WORK, "right_third", &cur), Some(Rect { left: 1280, top: 0, right: 1920, bottom: 1032 }));
        let c = place_rect(&WORK, "center", &cur).unwrap();
        assert_eq!((c.right - c.left, c.bottom - c.top), (800, 600), "center keeps the size");
        assert_eq!((c.left + c.right) / 2, 960);
        assert!(place_rect(&WORK, "nowhere", &cur).is_none());
    }

    #[test]
    fn resize_grows_around_the_center_and_stays_inside() {
        let cur = Rect { left: 760, top: 316, right: 1160, bottom: 716 };
        let r = resize_rect(&WORK, &cur, 20);
        assert_eq!((r.right - r.left, r.bottom - r.top), (480, 480));
        assert_eq!((r.left + r.right) / 2, 960);
        let edge = Rect { left: 1500, top: 600, right: 1920, bottom: 1032 };
        let r = resize_rect(&WORK, &edge, 40);
        assert!(r.right <= 1920 && r.bottom <= 1032 && r.left >= 0 && r.top >= 0, "{r:?}");
        let tiny = resize_rect(&WORK, &Rect { left: 0, top: 0, right: 250, bottom: 170 }, -40);
        assert!(tiny.right - tiny.left >= 240, "never smaller than usable");
    }

    #[test]
    fn arrangements_do_not_overlap() {
        for (n, l) in [(2, "side_by_side"), (2, "stacked"), (3, "grid"), (4, "grid")] {
            let rs = arrange_rects(&WORK, n, l);
            assert_eq!(rs.len(), n);
            for i in 0..rs.len() {
                for j in i + 1..rs.len() {
                    let (a, b) = (&rs[i], &rs[j]);
                    let overlap = a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom;
                    assert!(!overlap, "{l} {n}: {a:?} {b:?}");
                }
            }
        }
    }
}
