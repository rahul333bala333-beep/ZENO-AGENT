# Privacy and data handling

| Data | Where | Retention |
|---|---|---|
| Microphone audio | in memory while push-to-talk is held; one WAV clip in `%LOCALAPPDATA%\ai.zeno.desktop\tmp` during transcription | deleted right after transcription; stale clips are deleted at startup. The mic stream exists only while listening |
| Transcripts and typed commands | in memory (conversation log, last 60 lines) | cleared by "Forget this session"; never written to disk or logs |
| Task history | SQLite `zeno.db`: redacted summaries ("Notepad: type 22 characters"), step tools/status/evidence | 7 days; "Clear history" in Task history |
| Operation intents | SQLite: tool + SHA-256 digest of arguments (never the arguments) | with their task |
| Grants, preferences | SQLite | until you change them; export from Permissions → "What do you remember?" |
| Facts you ask ZENO to remember ("remember that …") | SQLite preference, shown in Settings › Memory | until you remove them or say "forget everything about me" |
| Conversation | in memory, last 12 turns | gone after 15 idle minutes, "forget this session" or closing ZENO |
| Provider API keys | Windows Credential Manager only | never in files or logs |

Not collected: screenshots, raw keystrokes, clipboard, message bodies or credentials.
The sidecar runs with `HF_HUB_OFFLINE=1` and only reads clips from the private
audio directory. Cloud models are off; if you choose one, every request shows a
preview and needs your consent, and ZENO never switches to the cloud on its own
after a failure. A local model runs through Ollama on this PC only (ZENO accepts
no other address and starts it with its cloud features off). Spoken replies use on-device Windows voices only; online
"natural" voices are filtered out.

## What connects to the internet

ZENO's own processes open no connection by themselves. They connect only when you ask for
it: a website, a download, the calendar or mailbox you connected, setup of the speech
engine, a voice or a model, or a cloud model you chose.

One thing ZENO does not control: its window is drawn by Microsoft's **WebView2** runtime
(part of Windows 11), and that runtime opens its own connection to a Microsoft service
(`substrate.office.com`, seen on 2026-12-23) shortly after start. ZENO sends nothing there;
WebView2's switches for background traffic did not stop it.
