# ZENO capabilities and permission matrix

Every row is enforced by the broker's tool registry (`apps/desktop/src-tauri/broker/src/registry.rs`, **v1.3.0**). Anything not listed is refused (unknown tools fail closed). "Live ✔" means it was run against the real Windows adapter on the development PC (Windows 11 22631, i5-12500H, RTX 3050 Laptop) and the evidence column was read back; see `docs/TEST_REPORT.md`. Workflow tests with test doubles check broker logic only and never qualify an adapter.

Grants live in **Permissions**: apps, capabilities (connectors), folders and sites. Review-locally steps show a panel in ZENO's main window; only a click there approves (never voice, model output, screen content or the overlay), once, within 60 s, bound to the exact action, session and plan revision. Stop, a grant change or the 60 s timeout deny it.

## Apps, windows and input

| Command family | Examples (typed or spoken) | Tool | Grant | Policy | Evidence read back | Undo | Tested |
|---|---|---|---|---|---|---|---|
| New note with text | "Open Notepad and type project review at four" | notepad.* | app: notepad | Act | new window absent before launch; empty focused editor; exact read-back; unsaved | none (note left open, unsaved) | Live ✔ (T01 ×1, earlier build); workflow tests |
| Dictation | "Start dictation" … "Zeno, end dictation" | notepad.append_literal_text | app: notepad | Act | document equals last verified text before the write; read-back equals it plus the new text | none | 3 workflow tests; live mic pending |
| Open / switch app | "Open Calculator and switch back to Notepad", "Calculator open pannu", "notepad-ku po", "நோட்பேட் திற" | app.open, app.focus | app: \<id\> | Act | a new top-level window of the approved app appears and is the foreground window / the target is the foreground window | none | Live ✔ Calculator open & switch; workflow tests |
| Minimize / maximize / restore | "Minimize Calculator", "Restore it" | window.show | app owning the window | Act | IsIconic / IsZoomed match | "undo that" restores the previous state if unchanged | Live ✔ |
| Snap | "Snap this left", "Put the browser on the right", "Idha left side-la vai", "Move it left" | window.place / window.snap | app owning the window | Act | DWM frame within 8 px of the work-area half | "undo that" restores bounds if the window hasn't moved | Live ✔ snap + undo |
| Displays | "Move this to display two and maximize it", "Put it on the other screen", "List my monitors", "Idha display two-ku move pannu" | display.list, window.to_display | app owning the window | Act | MonitorFromWindow is the requested display and the DWM frame lies inside its work area; size kept (clamped), relative position kept, two-phase move for mixed scaling | "undo that" restores bounds | Live ✔ list (1 display, 1920 x 1080 at 125 %); a missing display is asked about, never guessed (test). Move between two displays: **pending (one monitor on this PC)** |
| Shortcuts | "Press Control F", "go back", "refresh", "new tab", "zoom in", "page down" | input.keys | app in front | Act (allow-list) | target is the foreground window right before and after SendInput; the app's response is not observed | — | Live ✔ Esc in Calculator (display 12 → 0) |
| Refused shortcuts | Ctrl+S, Ctrl+W, Alt+F4, Delete, Ctrl+V, Ctrl+P, Win+L | — | — | Reject (manual route) | nothing sent | — | unit + workflow tests |
| Type in a field | "Press Control F and find billing" | input.type | app in front | Act | focused element is an **empty, non-password** text field of the target; ValuePattern read-back equals the text | — | workflow tests; live pending |
| Press a control | "Click the Seven button", "click Next" | ui.invoke | app in front | Act; controls named delete/send/pay/buy/install/save/close… are refused | exactly one on-screen control has the name; Invoke/Select/Toggle succeeded (effect not observed) | — | Live ✔ Calculator 7 + 5 = 12 |
| Scroll | "Scroll down two pages" | ui.scroll | app in front | Act | ScrollPattern position moved in that direction | — | workflow tests; live pending |
| Screen understanding | "What's on my screen?", "screen-la enna irukku" | screen.describe | app in front | Act | UIA title, focused control, visible text and named controls | — | Live ✔ ("Display is 12") |
| Read the screen (OCR) | "Read the screen" | screen.ocr | connector: screen_reading **and** the app's grant | Act | Windows.Media.Ocr over the window's own pixels, in memory | — | Live ✔ (read "12") |
| Clipboard | "Read the text I just copied", "What's on my clipboard?" | clipboard.read | connector: clipboard | Act | CF_UNICODETEXT read once; content marked private by the copying app (ExcludeClipboardContentFromMonitorProcessing, CanIncludeInClipboardHistory = 0) is not read; passwords, codes, card numbers and keys are described, not spoken or shown; the text never enters evidence, history or logs | — | Live ✔ read once (evidence: character count only) |
| Numbered targets | "Show numbers", "Choose twelve", "Hide numbers", "numbers kaattu" | ui.number, ui.invoke | app owning the window | Act; risky names (close, delete, send, pay, …) refused; password fields handed back | enabled on-screen UIA controls numbered in reading order; before pressing, the window is re-read and the layout fingerprint (bounds, ids, names, places) must match, else the numbers expire and nothing is pressed; the control is matched by runtime id, name and place, then pressed through its UIA pattern (focus for text fields); after a press ZENO renumbers if the app changed its layout | — | Live ✔ Calculator 7 + 5 = 12 by numbers; layout change expired old numbers; Close refused |
| Grid | "Show grid", "Zoom into four", "Choose five" | ui.grid, ui.invoke | app owning the window | Act | 3 x 3 grid limited to the window, zoom to 1/27; a cell is first previewed (smallest of the window's own controls under its centre), a second "choose" on the same unchanged control presses it through UIA. No raw mouse clicks; grid expires if the window moves | — | Live ✔ zoom 8, preview + press "Three" |

"This" is the approved window in front, or the window behind ZENO when ZENO itself is in front; "it/that" is the last window ZENO verified (2 minutes); an unapproved app in front is never acted on.

## System

| Command family | Examples | Tool | Grant | Policy | Evidence | Undo | Tested |
|---|---|---|---|---|---|---|---|
| Volume | "What's my volume?", "Set the volume to forty percent", "volume kammi pannu", "mute" | audio.status, audio.set | connector: audio | Act | Core Audio master level / mute read back (±1) | "undo that" if unchanged since | Live ✔ 68 → 60 → undo 68 |
| Media | "Pause the music", "next song", "what's playing", "paatu nirutthu" | media.control, media.status | connector: media | Act | media session status/title changes as requested | — | Live ✔ "nothing playing" path; play/pause with a real player pending |
| Brightness | "What's the brightness?", "Set brightness to 60" | display.status, display.set | connector: display | Act | WMI read-back (±2); external monitors report "unsupported" | "undo that" if unchanged | Live ✔ read (100%); set pending |
| Diagnostics | "System status", "Why is my PC slow?" (30 s background job + notification) | system.status | connector: system | Act (read) | GetSystemTimes, process times, memory, disks, battery; **GPU only from nvidia-smi** | — | Live ✔ quick status incl. RTX 3050; 30 s job: workflow test |

Bluetooth device switching, Wi-Fi switching, printing and installing apps are **not implemented**; ZENO opens the Settings page and never claims that opening Settings completed a change.

## Devices, power and session (0.2.0)

| Command family | Examples | Tool | Grant | Policy | Evidence | Undo | Tested |
|---|---|---|---|---|---|---|---|
| Device status | "What Wi-Fi am I on?", "show Bluetooth", "am I online?", "is the laptop charging?", "what power plan am I on?" | device.status | connector: devices | Act (read) | WlanQueryInterface, Windows.Devices.Radios/Enumeration, NLM GetConnectivity, PowerGetActiveScheme, GetSystemPowerStatus | — | Live ✔ (AX201 Wi-Fi 90 %, BT off, online, High performance, 100 % plugged in) |
| Power plan | "Switch to the power saver plan" | power.plan | connector: devices | **Review locally** | PowerGetActiveScheme reads back the plan; only plans Windows lists | "undo that" if unchanged | Live list ✔; switch: workflow tests (not run live) |
| Session | "Lock my PC", "put the computer to sleep", "restart my computer in 10 minutes", "shut down the PC in 30 minutes" | session.power | connector: power | **Review locally** (lists windows that may hold unsaved work) | lock: WTS session state; sleep: SetSuspendState returned; restart/shutdown: shutdown.exe accepted a delayed request (never /f) | "cancel the shutdown" | workflow tests (not run live) |
| Cancel shutdown | "Cancel the shutdown" | session.cancel | — | Act | shutdown /a exit 0 / 1116 | — | workflow test |
| Settings route | "Open Bluetooth settings" (12 allow-listed pages) | settings.open | — | Act | allow-listed ms-settings: URI opened | — | workflow test |

## Reminders, alerts, model fallback (0.2.0)

| Command family | Examples | Tool | Grant | Policy | Evidence | Tested |
|---|---|---|---|---|---|---|
| Reminder / timer | "Remind me in ten minutes to stretch", "remind me at 5 pm to call the client", "set a timer for 3 minutes" | reminder.create | — | Act | pending row read back with the confirmed local time; duplicates within 60 s refused | unit + workflow |
| Cancel reminders | "Cancel my reminders", "cancel the reminder about the standup" | reminder.cancel | — | Act | rows no longer pending | workflow |
| Alert rules | "Turn on low battery alerts", "disable that alert" | alerts.config | — | Act | preference read back; alerts only notify | workflow |
| Explain / briefing | "Why did you tell me?", "daily briefing" | notify.explain | — | Act (read) | last notification's rule, source, measurement time | workflow |
| Model fallback | anything the parser doesn't understand, with a provider chosen | (re-parsed command's own tool) | the command's own grant; cloud: consent review | as the resulting command | the resulting command's evidence | workflow (fake planner), sidecar mocked HTTP |

## Files (granted folders only)

| Command family | Examples | Tool | Grant | Policy | Evidence | Undo | Tested |
|---|---|---|---|---|---|---|---|
| Find / refine | "Find this week's PDFs", "Only show invoices" | files.find | folder | Act (read) | entries inside the grant; links leaving it skipped; list with paths and modified dates | — | Live ✔ (scratch folder) |
| Open | "Open result two", "Open the Archive folder" | files.open | folder | Act; programs and scripts refused | the window that came forward | — | workflow tests; live pending |
| Create folder | "Create a folder called Reports 2026" | files.create_folder | folder | Act | folder exists and did not before | "undo that" removes it if still empty | Live ✔ create + undo |
| Rename / move | "Rename result 1 to Invoice March", "Move them to Archive" | files.rename, files.move | folder | **Review locally** | destination exists with the source size; source gone; no overwrite; no cross-drive moves | "undo that" moves back if unchanged | workflow tests (approve/deny/stop/voice); live: review raised, expired after 60 s, file unchanged ✔ |
| Delete | "Delete result 3" | files.recycle | folder | **Review locally** | every path gone; to the Recycle Bin (restorable) | Recycle Bin | workflow tests; live pending |

## Web, projects, routines, jobs

| Command family | Examples | Tool | Grant | Policy | Evidence | Tested |
|---|---|---|---|---|---|---|
| Open a site | "Open github.com" | web.open | site + browser app | Act | approved browser window comes forward with a title naming the site; address bar is not read | Live ✔ example.com in Edge |
| Web search | "Search the web for Tauri overlay windows" | web.open | search site + browser app | Act | title names the engine or query words | workflow tests |
| Open project | "Open Stayzy in VS Code / Antigravity" | project.open | folder (project in a granted folder) + editor app | Act | editor window title names the project folder | Live ✔ fixtures/stayzy in Antigravity |
| Run project script | "Run dev in Stayzy" | project.run_script | folder | **Review locally** (shows working directory and the exact npm command) | tracked process tree; "ready" only when the printed local address accepts connections; notification on ready/exit | workflow logic; live pending |
| Jobs | "What jobs are running?", "Stop the server" | job.stop | — | Act | ZENO's own process tree exited | workflow tests |
| Routines | "When I say work mode, open Notepad, Calculator and Edge" → "Start work mode" | routine.save | — | **Review locally** (dry run) | saved row with steps and version; every step re-checked at run time | workflow tests |
| Undo | "Undo that" | undo.apply | same grant as the original change | Act | after-state still holds before undoing; before-state read back | Live ✔ (volume, snap, folder) |

## Voice and control

| Command family | Examples | Notes |
|---|---|---|
| Stop | Esc, overlay Stop, tray Stop, Ctrl+Alt+Q, "Zeno, stop", "Stop everything" | Cancels tasks and jobs, denies pending reviews, closes the mic, silences speech, ends hands-free; never reverses committed work |
| Quiet / Pause / Resume / Forget this session | | as before |
| Hands-free | "Hey Zeno …" | opt-in; segments without the wake word are discarded; own voice ignored; 8 s follow-up window |

## Literal text and dictation rules

* Text after *type / write / enter* is literal: case is kept, and phrases such as "delete the file" or "stop everything" are typed, never executed. In a multi-step command, "type …" takes the rest of the sentence.
* Spoken numbers are converted only for command slots (volume, brightness, pages, result numbers); typed text keeps the words as spoken.
* Quotes keep text exactly; otherwise one trailing `.`, `!` or `?` is removed.

## Policy classes (SOP section 11)

| Class | Applies to | Behaviour |
|---|---|---|
| Act within grant | benign tools inside an explicit grant, confidence ≥ 0.85 | runs automatically, shows the target and Stop, verifies, reports |
| Ask | low confidence, missing or ambiguous target, several matches | one focused question; nothing runs |
| Review locally | move, rename, recycle files; run project code; save a routine | trusted panel in ZENO's main window; bound to exact action, session, revision; 60 s; single use |
| Hand back | password fields, codes, payments, elevation, lost focus | ZENO stops and you complete the step |
| Reject | ungranted app/folder/site/capability, unknown tool, refused shortcut or risky control | nothing runs; reason + manual route |

## New in 0.4.0

| Command family | Examples | Tool | Grant | Policy | Evidence | Undo | Tested |
|---|---|---|---|---|---|---|---|
| Select and edit text | "Select the last line", "replace it with …", "make it uppercase" | text.select, text.replace | app in front | Act in ZENO's own note; **review** elsewhere with before and after | the field reads back exactly as planned; the rest is unchanged | "undo that" if nothing changed since | Live ✔ Notepad, WordPad |
| Paste | "Paste it here" | text.replace | app **and** connector: clipboard | **Review** with the text and place | read back | "undo that" | Live ✔ |
| Drag and drop | "Drag report.pdf onto Archive" | ui.drag | app(s) in front | Both items found by name; checked again before the press; ambiguous names ask | source or target reads back changed, otherwise *unverified* | — | Live ✔ Explorer |
| Sound output | "Play sound through the headphones" | audio.output | connector: audio | Act | the default device reads back | previous device | list and call live; real switch needs a second device |
| Suggest a correction | "Fix the errors in stayzy" | project.suggest_fix, project.apply_fix | folder | Reading: act. Writing: **review** of the difference | file equals the reviewed text; refuses if it changed meanwhile | "undo that" restores it byte for byte | Live ✔ |
| Install dependencies | "Install the dependencies in stayzy" | project.install_deps | folder | **Review** of the exact command; install scripts off by default | exit code and the installed folder | — | Live ✔ npm, pip |
| Find on page | "Find refund on this page" | input.type / browser.read | browser app / site | Act | the find bar's text and its result label | — | Live ✔ |
| Modes | "Turn on gaming mode" | mode.apply, mode.end | connector: devices | **Review** | each setting reads back | ending the mode restores everything | Live ✔ |
| Local answers | "What time is it?", "what can you do?" | — | — | Act (nothing is touched) | this PC's clock; your permissions | — | Live ✔ |

