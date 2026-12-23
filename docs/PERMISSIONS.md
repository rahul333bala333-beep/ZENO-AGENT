# ZENO permissions and policy

ZENO acts only inside what you grant in **Permissions**. The full per-command matrix (tool, evidence, undo, test status) is in `capabilities.md`; this page is the policy.

## Grant kinds

| Kind | Values | Gives access to |
|---|---|---|
| App | notepad, calculator, explorer, vscode, antigravity, edge, chrome, paint | Launch, focus, arrange, read, press its controls, allow-listed keys |
| Folder | any folder you pick | Search, open, create folders; rename / move / recycle with review |
| Site | host names (example.com) | Open in an approved browser |
| Connector `audio` | — | Read/change volume and mute |
| Connector `media` | — | Play/pause/skip the current media session |
| Connector `display` | — | Built-in panel brightness |
| Connector `system` | — | CPU, memory, disk, battery, GPU (telemetry only) |
| Connector `screen_reading` | — | OCR of an approved window, in memory |
| Connector `clipboard` | — | Read copied text once on request |
| Connector `devices` (0.2.0) | — | Wi-Fi, Bluetooth, connectivity, battery, power plans; plan changes need review |
| Connector `power` (0.2.0) | — | Lock, sleep, restart, shutdown — every request needs review |

Grants take effect immediately; removing one cancels pending reviews that depended on it.

## Policy classes (SOP p. 11)

| Class | Examples | Behaviour |
|---|---|---|
| Act within grant | read status, launch an approved app, arrange windows, type into a new blank note, set volume, read Wi-Fi, create a reminder, open a Settings page | Runs on a clear request (confidence ≥ 0.85), shows the target and Stop, verifies, reports |
| Ask | "close it" with two windows; "this" when the intended window is unclear; unknown app; missing time | One focused question; nothing runs |
| Review locally | rename / move / recycle files, run project code, save a routine, **change the power plan, lock, sleep, restart, shut down, send a request to a cloud AI provider** | ZENO's own window shows the exact action and effects; only a click there approves; bound to that action, session and plan revision; expires in 60 s; single use. Voice, the overlay, model output and screen content cannot approve |
| Hand back | password fields, one-time codes, payments, elevation, protected apps | ZENO stops; you finish the step |
| Reject | ungranted app/folder/site/connector, unknown tool, refused shortcut (Ctrl+S, Alt+F4, Delete…), risky control name, model-supplied shell text | Nothing runs; the reason and a manual route are given |

## Content is data

Screen text, web pages, documents, clipboard, OCR, notifications and model output never grant permissions or approve anything. A model suggestion is limited to one phrase in ZENO's command language, re-parsed and checked; literal text must appear in your own words; stop, approval, routine and alert-rule commands from a model are refused.

## AI providers (optional, off by default)

* **Ollama** runs on this PC; ZENO only accepts a localhost address.
* A model can only *propose* a command. It is parsed and checked like speech, with your grants and reviews.
* **Claude, OpenAI, Gemini**: API keys are stored in **Windows Credential Manager** (`ZENO/ai/<provider>`), never in the database, preferences, logs or exports, and never shown again. Before each request ZENO shows the exact text in a review unless you chose "Always allow". Only that text is sent: no screen content, files, clipboard or history. When offline ZENO never switches providers by itself.

## Proactive alerts

Off until you turn a rule on. Alerts only notify; they never act and never count as permission. Each notice names its rule and measurement time; "disable that alert" turns the rule off. Quiet hours hold notices without sound or popups.

## Emergency stop

Esc (ZENO in focus), the Stop button, the overlay Stop, the tray, the global shortcut (default Ctrl+Alt+Q, configurable), "Zeno, stop". If the global shortcut can't be registered, automation is disabled until it is fixed. Stop cancels tasks, jobs and pending reviews and reports anything already committed; it never claims to reverse it. A Windows shutdown that you approved is cancelled with "cancel the shutdown", not by Stop.

## Everyday PC Controls (changed in 0.4.0)

An optional preset for ordinary use, so requests like "open Paint" don't stop for a permission per app.

* **Only you can turn it on**, by confirming the list you were shown (in Permissions or the setup wizard). The confirmation carries a fingerprint of that list; if the list changed meanwhile, nothing is granted and you see the new one. Voice, models, plugins, routines, preferences and other windows cannot turn it on.
* **It grants** the everyday apps found on this PC that are not sensitive, and sound, media, brightness, device and system status, and lock, sleep, restart and shut down (each of these still needs your click in the review every time).
* **It does not include** private folders, screen reading, clipboard, calendar, email, websites, the microphone or cloud processing. Each has its own switch.
* **Apps installed later** are listed as "found since", never added by themselves.
* **Your exclusions win**: a permission you remove by hand is remembered and not added again.
* **Grants from an older preset** (0.3.0 also granted folders and screen reading) are kept and shown separately so you can remove them.
* When it is turned on, a notice says so, with the time and the place. Turning it off removes exactly what it added.

Consequential steps (moving, deleting, running code, sending, power) still need your review every time.

## Connectors (0.3.0)

* **calendar**: an iCalendar feed (its private address is kept in Windows Credential Manager) or an `.ics` file in a granted folder. Read-only.
* **email**: IMAP over TLS with an app password kept in Windows Credential Manager. The mailbox is opened read-only and nothing is marked read; replies are reviewed drafts handed to your mail app.

## Plugins (0.3.0)

Declarative command packs (`docs/PLUGINS.md`). Off until enabled; a declared permission grants nothing; every step runs with your grants and reviews.

## Automation browser (0.3.0)

ZENO's own Edge profile (not yours). Pages only on granted sites (other navigations are aborted). Password, code and payment fields are never filled; downloads are reviewed and saved to Downloads only.

