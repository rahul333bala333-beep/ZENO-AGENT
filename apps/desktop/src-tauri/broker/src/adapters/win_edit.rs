//! Text selection and editing through UI Automation text ranges, and
//! drag and drop between two verified on-screen elements.
//!
//! Nothing here is blind input: a selection is read back before anything is
//! typed over it, and the mouse button goes down only when the element under
//! the pointer is the one that was named, and up only over the named target.

use super::desktop::*;
use super::uia::{self, Uia};
use super::windows_desktop::{alive, force_foreground, hwnd, key, kind_name, norm_name, onscreen, uia_window};
use super::{AdapterError, Identity, Rect};
use crate::cancel::CancelToken;
use crate::textedit::normalize;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn inaccessible(e: windows::core::Error) -> AdapterError {
    AdapterError::Inaccessible(e.message())
}

struct Field {
    el: IUIAutomationElement,
    tp: IUIAutomationTextPattern,
}

fn range_text(r: &IUIAutomationTextRange) -> String {
    unsafe { r.GetText(-1) }.map(|b| normalize(&b.to_string())).unwrap_or_default()
}

fn doc_text(f: &Field) -> Result<String, AdapterError> {
    unsafe { f.tp.DocumentRange() }.map(|r| range_text(&r)).map_err(inaccessible)
}

fn is_password(e: &IUIAutomationElement) -> bool {
    unsafe { e.CurrentIsPassword() }.map(|b| b.as_bool()).unwrap_or(false)
}

fn writable(f: &Field) -> bool {
    unsafe {
        if let Ok(v) = f.el.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId) {
            return !v.CurrentIsReadOnly().map(|b| b.as_bool()).unwrap_or(true);
        }
        // Word and other rich editors have no ValuePattern: ask the text itself.
        let ro = f.tp.DocumentRange().and_then(|r| r.GetAttributeValue(UIA_IsReadOnlyAttributeId));
        ro.ok().and_then(|v| bool::try_from(&v).ok()).map(|ro| !ro).unwrap_or(false)
    }
}

fn as_field(e: &IUIAutomationElement) -> Option<Field> {
    let ct = UIA_CONTROLTYPE_ID(uia::info(e).control_type);
    if ct != UIA_EditControlTypeId && ct != UIA_DocumentControlTypeId && ct != UIA_ComboBoxControlTypeId {
        return None;
    }
    let tp = unsafe { e.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId) }.ok()?;
    Some(Field { el: e.clone(), tp })
}

fn area(e: &IUIAutomationElement) -> i64 {
    unsafe { e.CurrentBoundingRectangle() }.map(|r| (r.right - r.left) as i64 * (r.bottom - r.top) as i64).unwrap_or(0)
}

fn locate(u: &Uia, id: &Identity) -> Result<Field, AdapterError> {
    let root = uia_window(u, id)?;
    if uia::foreground() == hwnd(id) {
        if let Some(f) = u.focused() {
            if unsafe { f.CurrentProcessId() }.unwrap_or(0) as u32 == id.pid {
                if is_password(&f) {
                    return Err(AdapterError::Other("handback: that's a password field".into()));
                }
                if let Some(f) = as_field(&f).filter(writable) {
                    return Ok(f);
                }
            }
        }
    }
    onscreen(u, &root, 4000)
        .iter()
        .filter(|e| !is_password(e))
        .filter_map(as_field)
        .filter(writable)
        .max_by_key(|f| area(&f.el))
        .ok_or_else(|| AdapterError::Other("this window has no text I can edit".into()))
}

fn by_key(u: &Uia, id: &Identity, key: &str) -> Result<Field, AdapterError> {
    let root = uia_window(u, id)?;
    onscreen(u, &root, 4000).iter().find(|e| uia::runtime_id(e).as_deref() == Some(key)).and_then(as_field).ok_or(AdapterError::Stale)
}

/// The selection as character offsets (the first one, if there are several).
fn selection(f: &Field) -> Option<(usize, usize)> {
    unsafe {
        let s = f.tp.GetSelection().ok()?;
        if s.Length().ok()? < 1 {
            return None;
        }
        let r = s.GetElement(0).ok()?;
        let lead = f.tp.DocumentRange().ok()?;
        lead.MoveEndpointByRange(TextPatternRangeEndpoint_End, &r, TextPatternRangeEndpoint_Start).ok()?;
        let a = range_text(&lead).chars().count();
        Some((a, a + range_text(&r).chars().count()))
    }
}

pub fn text_field(id: &Identity) -> Result<TextField, AdapterError> {
    let u = Uia::new().map_err(AdapterError::Inaccessible)?;
    let f = locate(&u, id)?;
    Ok(TextField {
        key: uia::runtime_id(&f.el).ok_or(AdapterError::Stale)?,
        name: uia::info(&f.el).name,
        text: doc_text(&f)?,
        selection: selection(&f).filter(|(a, b)| b > a),
        caret: selection(&f).map(|(a, _)| a),
        writable: true,
    })
}

/// A range over exactly `want`, by counting characters, else by searching
/// for its occurrence (some apps count combined Tamil letters as one).
fn range_of(f: &Field, text: &str, start: usize, end: usize) -> Result<IUIAutomationTextRange, AdapterError> {
    let want: String = text.chars().skip(start).take(end - start).collect();
    unsafe {
        let r = f.tp.DocumentRange().map_err(inaccessible)?;
        r.MoveEndpointByRange(TextPatternRangeEndpoint_End, &r, TextPatternRangeEndpoint_Start).map_err(inaccessible)?;
        let _ = r.MoveEndpointByUnit(TextPatternRangeEndpoint_End, TextUnit_Character, end as i32);
        let _ = r.MoveEndpointByUnit(TextPatternRangeEndpoint_Start, TextUnit_Character, start as i32);
        if range_text(&r) == want {
            return Ok(r);
        }
        let head: String = text.chars().take(start).collect();
        let nth = head.matches(want.as_str()).count();
        let rest = f.tp.DocumentRange().map_err(inaccessible)?;
        let needle = windows::core::BSTR::from(want.as_str());
        for i in 0..=nth {
            let hit = rest.FindText(&needle, false, false).map_err(|_| AdapterError::Other("this app doesn't let me select that text".into()))?;
            if i == nth && range_text(&hit) == want {
                return Ok(hit);
            }
            rest.MoveEndpointByRange(TextPatternRangeEndpoint_Start, &hit, TextPatternRangeEndpoint_End).map_err(inaccessible)?;
        }
    }
    Err(AdapterError::Other("this app doesn't let me select that text".into()))
}

pub fn select_text(id: &Identity, key: &str, text: &str, start: usize, end: usize, cancel: &CancelToken) -> Result<String, AdapterError> {
    let u = Uia::new().map_err(AdapterError::Inaccessible)?;
    let f = by_key(&u, id, key)?;
    if doc_text(&f)? != text {
        return Err(AdapterError::Stale);
    }
    let h = hwnd(id);
    if uia::foreground() != h && !force_foreground(h) {
        return Err(AdapterError::NotFocused);
    }
    if cancel.is_cancelled() {
        return Err(AdapterError::Cancelled);
    }
    let _ = uia::set_focus(&f.el);
    let r = range_of(&f, text, start, end)?;
    unsafe {
        r.Select().map_err(inaccessible)?;
        let _ = r.ScrollIntoView(true);
    }
    std::thread::sleep(Duration::from_millis(80));
    let (a, b) = selection(&f).unwrap_or((0, 0));
    Ok(doc_text(&f)?.chars().skip(a).take(b - a).collect())
}

pub fn replace_selection(id: &Identity, key_: &str, text: &str, selected: &str, with: &str, cancel: &CancelToken) -> Result<String, AdapterError> {
    let u = Uia::new().map_err(AdapterError::Inaccessible)?;
    let f = by_key(&u, id, key_)?;
    let h = hwnd(id);
    if uia::foreground() != h && !force_foreground(h) {
        return Err(AdapterError::NotFocused);
    }
    if doc_text(&f)? != text {
        return Err(AdapterError::Stale);
    }
    let now: String = selection(&f).map(|(a, b)| text.chars().skip(a).take(b - a).collect()).unwrap_or_default();
    if now != selected || selected.is_empty() {
        return Err(AdapterError::Stale);
    }
    if cancel.is_cancelled() {
        return Err(AdapterError::Cancelled);
    }
    // Edit controls take a replacement as one undoable message (Ctrl+Z works).
    let eh = unsafe { f.el.CurrentNativeWindowHandle() }.unwrap_or_default();
    let class = if eh.is_invalid() { String::new() } else { uia::class_name(eh).to_lowercase() };
    if class.contains("edit") {
        let w: Vec<u16> = with.replace('\n', "\r\n").encode_utf16().chain(std::iter::once(0)).collect();
        const EM_REPLACESEL: u32 = 0x00C2;
        let r = unsafe { SendMessageTimeoutW(eh, EM_REPLACESEL, WPARAM(1), LPARAM(w.as_ptr() as isize), SMTO_ABORTIFHUNG, 3000, None) };
        if r.0 == 0 {
            return Err(AdapterError::Other("the app didn't answer; check the text before trying again".into()));
        }
    } else {
        // The selection has the focus: typing replaces it.
        let focus_ok = u.focused().is_some_and(|x| u.same(&x, &f.el) || unsafe { x.CurrentProcessId() }.unwrap_or(0) as u32 == id.pid);
        if !focus_ok {
            return Err(AdapterError::NotFocused);
        }
        if with.is_empty() {
            let seq = [key(0x2E, false), key(0x2E, true)];
            unsafe { SendInput(&seq, std::mem::size_of::<INPUT>() as i32) };
        } else {
            super::windows_notepad::send_unicode(with, h, cancel)?;
        }
    }
    let until = Instant::now() + Duration::from_millis(1500);
    loop {
        std::thread::sleep(Duration::from_millis(60));
        let t = doc_text(&f)?;
        if t != text || Instant::now() > until {
            // Let a slower app finish before the final read.
            std::thread::sleep(Duration::from_millis(120));
            return doc_text(&f);
        }
    }
}

// ------------------------------------------------------------ drag and drop

fn item(e: &IUIAutomationElement) -> Option<UiTarget> {
    let i = uia::info(e);
    if i.offscreen || i.name.trim().is_empty() {
        return None;
    }
    let r = unsafe { e.CurrentBoundingRectangle() }.ok()?;
    if r.right - r.left < 4 || r.bottom - r.top < 4 {
        return None;
    }
    let kind = match kind_name(i.control_type) {
        "" => uia::control_type_name(i.control_type).to_lowercase(),
        k => k.to_string(),
    };
    Some(UiTarget {
        key: uia::runtime_id(e)?,
        kind,
        name: i.name.trim().to_string(),
        rect: Rect { left: r.left, top: r.top, right: r.right, bottom: r.bottom },
        enabled: unsafe { e.CurrentIsEnabled() }.map(|b| b.as_bool()).unwrap_or(false),
        password: is_password(e),
    })
}

fn inside(outer: &Rect, r: &Rect) -> bool {
    r.left >= outer.left - 2 && r.top >= outer.top - 2 && r.right <= outer.right + 2 && r.bottom <= outer.bottom + 2
}

pub fn find_items(id: &Identity, name: &str) -> Result<Vec<UiTarget>, AdapterError> {
    let u = Uia::new().map_err(AdapterError::Inaccessible)?;
    let root = uia_window(&u, id)?;
    let want = norm_name(name);
    let all: Vec<UiTarget> = onscreen(&u, &root, 4000).iter().filter_map(item).collect();
    let mut hits: Vec<UiTarget> = all.iter().filter(|t| norm_name(&t.name) == want).cloned().collect();
    if hits.is_empty() && want.chars().count() >= 3 {
        hits = all.iter().filter(|t| norm_name(&t.name).starts_with(&want)).cloned().collect();
    }
    // A list row and the text inside it are one thing: keep the outer one.
    let kept: Vec<UiTarget> = hits.iter().filter(|t| !hits.iter().any(|o| o.key != t.key && inside(&o.rect, &t.rect) && !(inside(&t.rect, &o.rect) && hits_before(&hits, t, o)))).cloned().collect();
    Ok(kept)
}

/// Same rectangle: the one listed first (the parent) stays.
fn hits_before(hits: &[UiTarget], a: &UiTarget, b: &UiTarget) -> bool {
    let at = |k: &str| hits.iter().position(|h| h.key == k);
    at(&a.key) < at(&b.key)
}

fn center(r: &Rect) -> (i32, i32) {
    ((r.left + r.right) / 2, (r.top + r.bottom) / 2)
}

/// The element on screen at this point is `t` or something inside it.
fn on_top(u: &Uia, (x, y): (i32, i32), t: &UiTarget) -> bool {
    unsafe {
        let Ok(mut e) = u.a.ElementFromPoint(POINT { x, y }) else { return false };
        let Ok(w) = u.a.RawViewWalker() else { return false };
        for _ in 0..25 {
            if uia::runtime_id(&e).as_deref() == Some(t.key.as_str()) {
                return true;
            }
            match w.GetParentElement(&e) {
                Ok(p) => e = p,
                Err(_) => return false,
            }
        }
    }
    false
}

fn still_there(u: &Uia, id: &Identity, t: &UiTarget) -> Result<bool, AdapterError> {
    let root = uia_window(u, id)?;
    Ok(onscreen(u, &root, 4000).iter().filter_map(item).any(|n| n.key == t.key && n.name == t.name && (n.rect.left - t.rect.left).abs() <= 4 && (n.rect.top - t.rect.top).abs() <= 4))
}

fn mouse(dx: i32, dy: i32, flags: MOUSE_EVENT_FLAGS) -> INPUT {
    INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx, dy, mouseData: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 } } }
}

fn send(i: INPUT) -> bool {
    unsafe { SendInput(&[i], std::mem::size_of::<INPUT>() as i32) == 1 }
}

fn move_to(x: i32, y: i32) -> bool {
    let (l, t, w, h) = unsafe { (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN)) };
    // Absolute units (0..65535) over all displays; +half a pixel so the
    // rounding lands on the pixel asked for.
    let n = |v: i32, o: i32, s: i32| (((v - o) as f64 + 0.5) * 65536.0 / s.max(1) as f64) as i32;
    send(mouse(n(x, l, w), n(y, t, h), MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK))
}

fn pointer() -> (i32, i32) {
    let mut p = POINT::default();
    let _ = unsafe { GetCursorPos(&mut p) };
    (p.x, p.y)
}

/// Releases the button (after Esc, so nothing is dropped) however we leave.
struct Held {
    down: bool,
    home: (i32, i32),
}

impl Drop for Held {
    fn drop(&mut self) {
        if self.down {
            let esc = [key(0x1B, false), key(0x1B, true)];
            unsafe { SendInput(&esc, std::mem::size_of::<INPUT>() as i32) };
            std::thread::sleep(Duration::from_millis(80));
            send(mouse(0, 0, MOUSEEVENTF_LEFTUP));
        }
        move_to(self.home.0, self.home.1);
    }
}

fn named_inside(u: &Uia, id: &Identity, name: &str, area: &Rect) -> usize {
    let Ok(root) = uia_window(u, id) else { return 0 };
    let want = norm_name(name);
    onscreen(u, &root, 4000).iter().filter_map(item).filter(|t| norm_name(&t.name) == want && inside(area, &t.rect)).count()
}

/// What the window shows, cheaply: enough to notice that a click did something.
fn look(u: &Uia, id: &Identity) -> (isize, usize, Vec<String>) {
    let items: Vec<String> = uia_window(u, id).map(|r| onscreen(u, &r, 1500).iter().map(|e| { let i = uia::info(e); format!("{}{}{}", i.name, i.control_type, i.focused) }).collect()).unwrap_or_default();
    (uia::hwnd_val(uia::foreground()), uia::top_level_windows().into_iter().filter(|h| uia::is_visible(*h)).count(), items)
}

pub fn point(id: &Identity, t: &UiTarget, how: Mouse, cancel: &CancelToken) -> Result<bool, AdapterError> {
    let u = Uia::new().map_err(AdapterError::Inaccessible)?;
    if !alive(id) {
        return Err(AdapterError::Stale);
    }
    if t.password || !t.enabled {
        return Err(AdapterError::Other("that item can't be clicked".into()));
    }
    let h = hwnd(id);
    if uia::foreground() != h && !force_foreground(h) {
        return Err(AdapterError::NotFocused);
    }
    std::thread::sleep(Duration::from_millis(80));
    if !still_there(&u, id, t)? {
        return Err(AdapterError::Stale);
    }
    let at = center(&t.rect);
    if !on_top(&u, at, t) {
        return Err(AdapterError::Other(format!("\"{}\" is covered by something else, so I didn't click", t.name)));
    }
    if cancel.is_cancelled() {
        return Err(AdapterError::Cancelled);
    }
    let before = look(&u, id);
    let _home = Held { down: false, home: pointer() };
    move_to(at.0, at.1);
    std::thread::sleep(Duration::from_millis(60));
    let p = pointer();
    if (p.0 - at.0).abs() > 6 || (p.1 - at.1).abs() > 6 || uia::foreground() != h || !on_top(&u, at, t) {
        return Err(AdapterError::Other("the mouse or the window moved, so I didn't click".into()));
    }
    let (down, up, n) = match how {
        Mouse::Double => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, 2),
        Mouse::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, 1),
    };
    for _ in 0..n {
        if !send(mouse(0, 0, down)) || !send(mouse(0, 0, up)) {
            return Err(AdapterError::Other("Windows blocked the mouse input (a higher-privilege window may be in front)".into()));
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    for _ in 0..8 {
        std::thread::sleep(Duration::from_millis(120));
        if look(&u, id) != before {
            return Ok(true);
        }
    }
    Ok(false)
}

pub fn drag(from: &Identity, a: &UiTarget, to: &Identity, b: &UiTarget, cancel: &CancelToken) -> Result<DragSeen, AdapterError> {
    let u = Uia::new().map_err(AdapterError::Inaccessible)?;
    if !alive(from) || !alive(to) {
        return Err(AdapterError::Stale);
    }
    if a.password || b.password || !a.enabled || !b.enabled {
        return Err(AdapterError::Other("that item can't be dragged".into()));
    }
    let h: HWND = hwnd(from);
    if uia::foreground() != h && !force_foreground(h) {
        return Err(AdapterError::NotFocused);
    }
    std::thread::sleep(Duration::from_millis(150));
    if !still_there(&u, from, a)? || !still_there(&u, to, b)? {
        return Err(AdapterError::Stale);
    }
    let (src, dst) = (center(&a.rect), center(&b.rect));
    if !on_top(&u, src, a) {
        return Err(AdapterError::Other(format!("\"{}\" is covered by something else, so I didn't touch it", a.name)));
    }
    if !on_top(&u, dst, b) {
        return Err(AdapterError::Other(format!("\"{}\" is covered by something else. Put the windows side by side first", b.name)));
    }
    let had = named_inside(&u, to, &a.name, &b.rect);
    if cancel.is_cancelled() {
        return Err(AdapterError::Cancelled);
    }
    let mut held = Held { down: false, home: pointer() };
    let ours = |x: i32, y: i32| {
        let p = pointer();
        (p.0 - x).abs() <= 6 && (p.1 - y).abs() <= 6
    };
    move_to(src.0, src.1);
    std::thread::sleep(Duration::from_millis(80));
    if !ours(src.0, src.1) || uia::foreground() != h || !on_top(&u, src, a) {
        return Err(AdapterError::Other("the mouse or the window moved, so I didn't start".into()));
    }
    held.down = true;
    if !send(mouse(0, 0, MOUSEEVENTF_LEFTDOWN)) {
        held.down = false;
        return Err(AdapterError::Other("Windows blocked the mouse input (a higher-privilege window may be in front)".into()));
    }
    std::thread::sleep(Duration::from_millis(150));
    const N: i32 = 24;
    for i in 1..=N {
        let (x, y) = (src.0 + (dst.0 - src.0) * i / N, src.1 + (dst.1 - src.1) * i / N);
        move_to(x, y);
        std::thread::sleep(Duration::from_millis(18));
        if cancel.is_cancelled() {
            return Err(AdapterError::Cancelled); // Held: Esc, then release
        }
        if !ours(x, y) {
            return Err(AdapterError::Other("you moved the mouse, so I let go without dropping it".into()));
        }
    }
    std::thread::sleep(Duration::from_millis(300));
    if cancel.is_cancelled() {
        return Err(AdapterError::Cancelled);
    }
    if !ours(dst.0, dst.1) || !alive(to) {
        return Err(AdapterError::Other("the target moved, so I let go without dropping it".into()));
    }
    held.down = false;
    send(mouse(0, 0, MOUSEEVENTF_LEFTUP));
    std::thread::sleep(Duration::from_millis(700));
    drop(held);
    Ok(DragSeen {
        left_source: !still_there(&u, from, a).unwrap_or(false),
        at_destination: named_inside(&u, to, &a.name, &b.rect) > had,
    })
}

