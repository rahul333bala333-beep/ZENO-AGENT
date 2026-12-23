//! Spoken keyboard shortcuts. Only shortcuts on this allow-list can be sent,
//! and only to the approved app in the foreground. Shortcuts that save,
//! close, delete, quit, paste or switch the session (Ctrl+S, Ctrl+W, Alt+F4,
//! Delete, Ctrl+V, Win+L, ...) are not on the list.

use crate::adapters::desktop::Chord;

const VK_BACK: u16 = 0x08;
const VK_TAB: u16 = 0x09;
const VK_RETURN: u16 = 0x0D;
const VK_ESCAPE: u16 = 0x1B;
const VK_PRIOR: u16 = 0x21;
const VK_NEXT: u16 = 0x22;
const VK_END: u16 = 0x23;
const VK_HOME: u16 = 0x24;
const VK_LEFT: u16 = 0x25;
const VK_UP: u16 = 0x26;
const VK_RIGHT: u16 = 0x27;
const VK_DOWN: u16 = 0x28;
const VK_F5: u16 = 0x74;
const VK_F11: u16 = 0x7A;
const VK_OEM_PLUS: u16 = 0xBB;
const VK_OEM_MINUS: u16 = 0xBD;

fn c(label: &str, ctrl: bool, alt: bool, shift: bool, vk: u16) -> Chord {
    Chord { label: label.into(), ctrl, alt, shift, vk }
}

/// Allowed shortcuts: (spoken forms, chord).
pub fn allowed() -> Vec<(Vec<&'static str>, Chord)> {
    let letter = |l: char| l.to_ascii_uppercase() as u16;
    vec![
        (vec!["control f", "ctrl f", "find"], c("Ctrl+F", true, false, false, letter('f'))),
        (vec!["control l", "ctrl l", "address bar"], c("Ctrl+L", true, false, false, letter('l'))),
        (vec!["control t", "ctrl t", "new tab"], c("Ctrl+T", true, false, false, letter('t'))),
        (vec!["control tab", "ctrl tab", "next tab"], c("Ctrl+Tab", true, false, false, VK_TAB)),
        (vec!["control shift tab", "ctrl shift tab", "previous tab"], c("Ctrl+Shift+Tab", true, false, true, VK_TAB)),
        (vec!["control plus", "ctrl plus", "zoom in"], c("Ctrl+Plus", true, false, false, VK_OEM_PLUS)),
        (vec!["control minus", "ctrl minus", "zoom out"], c("Ctrl+Minus", true, false, false, VK_OEM_MINUS)),
        (vec!["control zero", "ctrl zero", "control 0", "reset zoom"], c("Ctrl+0", true, false, false, 0x30)),
        (vec!["control c", "ctrl c", "copy"], c("Ctrl+C", true, false, false, letter('c'))),
        (vec!["control a", "ctrl a", "select all"], c("Ctrl+A", true, false, false, letter('a'))),
        (vec!["control z", "ctrl z"], c("Ctrl+Z", true, false, false, letter('z'))),
        (vec!["control y", "ctrl y", "redo"], c("Ctrl+Y", true, false, false, letter('y'))),
        (vec!["f5", "f 5", "refresh", "reload"], c("F5", false, false, false, VK_F5)),
        (vec!["f11", "f 11", "exit full screen", "leave full screen"], c("F11", false, false, false, VK_F11)),
        (vec!["shift f10", "context menu key"], c("Shift+F10", false, false, true, 0x79)),
        (vec!["alt left", "go back", "back"], c("Alt+Left", false, true, false, VK_LEFT)),
        (vec!["alt right", "go forward", "forward"], c("Alt+Right", false, true, false, VK_RIGHT)),
        (vec!["page down"], c("Page Down", false, false, false, VK_NEXT)),
        (vec!["page up"], c("Page Up", false, false, false, VK_PRIOR)),
        (vec!["home", "control home", "top of the page"], c("Ctrl+Home", true, false, false, VK_HOME)),
        (vec!["end", "control end", "bottom of the page"], c("Ctrl+End", true, false, false, VK_END)),
        (vec!["escape", "esc"], c("Esc", false, false, false, VK_ESCAPE)),
        (vec!["enter", "return"], c("Enter", false, false, false, VK_RETURN)),
        (vec!["tab", "next field"], c("Tab", false, false, false, VK_TAB)),
        (vec!["shift tab", "previous field"], c("Shift+Tab", false, false, true, VK_TAB)),
        (vec!["up", "up arrow", "arrow up"], c("Up", false, false, false, VK_UP)),
        (vec!["down", "down arrow", "arrow down"], c("Down", false, false, false, VK_DOWN)),
        (vec!["left arrow", "arrow left"], c("Left", false, false, false, VK_LEFT)),
        (vec!["right arrow", "arrow right"], c("Right", false, false, false, VK_RIGHT)),
        (vec!["backspace"], c("Backspace", false, false, false, VK_BACK)),
    ]
}

/// Known but refused: (spoken forms, why).
pub fn refused(spoken: &str) -> Option<&'static str> {
    let s = norm(spoken);
    let list: &[(&[&str], &str)] = &[
        (&["control s", "ctrl s", "save"], "Saving can overwrite a file, so it needs your review. Save it yourself with Ctrl+S."),
        (&["control w", "ctrl w", "close tab", "alt f4", "close window", "close it"], "Closing can lose unsaved work. Close it yourself."),
        (&["delete", "del", "shift delete"], "Delete keys can remove data. Press it yourself."),
        (&["control v", "ctrl v"], "A blind paste can insert private content. Say \"paste it here\": I show you the text first."),
        (&["control x", "ctrl x", "cut"], "Say \"copy it\", then \"delete the selection\": you see what goes before it's gone."),
        (&["windows l", "win l", "lock", "control alt delete"], "Session keys stay with you."),
        (&["control p", "ctrl p", "print"], "Printing needs your review. Print it yourself."),
    ];
    list.iter().find(|(forms, _)| forms.contains(&s.as_str())).map(|(_, why)| *why)
}

fn norm(s: &str) -> String {
    s.to_lowercase()
        .replace(['+', '-'], " ")
        .replace("the ", "")
        .replace(" key", "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn parse_chord(spoken: &str) -> Option<Chord> {
    let s = norm(spoken);
    allowed().into_iter().find(|(forms, _)| forms.contains(&s.as_str())).map(|(_, c)| c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowed_and_refused() {
        assert_eq!(parse_chord("Control F").unwrap().label, "Ctrl+F");
        assert_eq!(parse_chord("ctrl+f").unwrap().label, "Ctrl+F");
        assert_eq!(parse_chord("the page down key").unwrap().label, "Page Down");
        assert!(parse_chord("control s").is_none());
        assert!(parse_chord("alt f4").is_none());
        assert!(refused("Control S").is_some());
        assert!(refused("alt+f4").is_some());
        for (_, ch) in allowed() {
            assert!(!(ch.ctrl && (ch.vk == b'S' as u16 || ch.vk == b'W' as u16 || ch.vk == b'V' as u16)), "{}", ch.label);
        }
    }
}
