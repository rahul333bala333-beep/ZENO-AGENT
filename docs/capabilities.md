# ZENO capabilities and permission matrix

Every row is enforced by the broker's tool registry (`apps/desktop/src-tauri/broker/src/registry.rs`, v1.0.0). Anything not listed is refused (unknown tools fail closed).

| Command family | Example (typed or spoken) | Tool(s) | Required grant | Policy | Adapter | OS build tested | Evidence read back | Undo | Tested |
|---|---|---|---|---|---|---|---|---|---|
| New note with text | "Open Notepad and type project review at four" | notepad.open_new_document → insert_literal_text → verify_text → check_unsaved | app: notepad | Act within grant | UIA (ValuePattern; SendInput fallback with focus checks) | Win 11 22631, Store Notepad | new window absent before launch; editor empty + focused; exact text read-back; untitled + modified marker | none (note left unsaved, never closed) | Live ✔ (test-report T01 ×1); `broker_flow::first_demonstration_verified_once` |
| New empty note | "Open Notepad", "Notepad open pannu" | notepad.open_new_document, check_unsaved | app: notepad | Act within grant | UIA | Win 11 22631 | as above | none | parser + workflow tests; live pending |
| Follow-up window snap | "Move it left", "Idha left side-la vai", "Put that window on the left side" | window.snap | app owning the window | Act within grant | Win32 SetWindowPos + DWM frame bounds | — | visible frame within 8 px of the monitor work-area half | previous bounds recorded (undo command pending) | `followup_move_uses_last_verified_window`; live pending |
| Stop | Esc, tray Stop, Ctrl+Alt+Q, "Zeno, stop", "Stop everything", "Cancel" | (broker control) | none | Always available | local | Win 11 22631 | stopped report: cancelled tasks, invalidated approvals, committed work | never reverses committed work | `stop_during_dispatch_*`, `spoken_stop_is_local_and_reserved` |
| Pause / resume | "Pause", "Resume" | (broker control) | none | Always available | local | — | no step starts while paused; targets revalidated on resume | — | `pause_freezes_new_steps_until_resume` |
| Quiet | "Quiet", "Stop speaking" | (UI) | none | Always available | local voice cancel | — | speech stops; tasks continue | — | reducer test |
| Status | "What is still running?", "What did you finish?" | (broker query) | none | Read only | local | — | running list / last task state | — | utterance set |
| Forget session | "Forget this session" | (broker control) | none | Always available | local | — | target refs + conversation cleared | — | workflow test |
| Run project script | "Run it" (Stayzy dialogue) | project.run_script | folder grant | **Review locally** (voice cannot approve) | **not in this build** | — | tracked process + expected address with project marker | stop only the process ZENO started | approval logic unit tests only |
| Dictation | "Start dictation" / "Zeno, end dictation" | — | — | — | **not in this build** | — | — | — | parser only |
| Calculator, VS Code, browser, files, media, devices, power | e.g. "Open Calculator" | — | — | Refused with manual route | **not in this build** | — | — | — | `unknown_and_unsupported_requests_do_nothing` |

## Literal text and dictation rules

* Text after *type / write / enter / put* is literal data: case is kept, and phrases such as "delete the file" or "stop everything" are typed, never executed.
* Wrap text in quotes to keep it exactly, including trailing punctuation: `Open Notepad and type "delete the file."`
* Without quotes, one trailing `.`, `!` or `?` (the end of the command sentence) is removed.
* Verification compares exactly, except that `\r\n` / `\r` equal `\n` and a single implicit trailing paragraph mark from the editor is ignored.

## Policy classes (SOP section 11)

| Class | Applies to | Behaviour |
|---|---|---|
| Act within grant | benign tools inside an explicit grant, confidence ≥ 0.85 | runs automatically, shows the current target and Stop, verifies, reports |
| Ask | low confidence, missing or ambiguous target | one focused question; nothing runs |
| Review locally | overwrite/delete/move files, settings, installs, project code, forms, sends, restart | approval bound to exact action, target, args, session, revision; 60 s; single use; only the trusted local UI can issue it |
| Hand back | passwords, codes, payments, elevation, protected apps, lost focus | ZENO stops and you complete the step |
| Reject | ungranted app/site, unknown tool, model-supplied shell text | nothing runs; reason + manual route |
