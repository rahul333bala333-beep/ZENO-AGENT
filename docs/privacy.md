# Privacy and data handling

| Data | Where | Retention |
|---|---|---|
| Microphone audio | in memory while push-to-talk is held; one WAV clip in `%LOCALAPPDATA%\ai.zeno.desktop\tmp` during transcription | deleted right after transcription; stale clips are deleted at startup. The mic stream exists only while listening |
| Transcripts and typed commands | in memory (conversation log, last 60 lines) | cleared by "Forget this session"; never written to disk or logs |
| Task history | SQLite `zeno.db`: redacted summaries ("Notepad: type 22 characters"), step tools/status/evidence | 7 days; "Clear history" in Task history |
| Operation intents | SQLite: tool + SHA-256 digest of arguments (never the arguments) | with their task |
| Grants, preferences | SQLite | until you change them; export from Permissions → "What do you remember?" |
| Provider API keys (future planner) | Windows Credential Manager only | never in files or logs |

Not collected: screenshots, raw keystrokes, clipboard, message bodies or credentials.
The sidecar runs with `HF_HUB_OFFLINE=1` and only reads clips from the private
audio directory. Cloud planning is off. When it's added, every request will show
a data preview and need your consent, and ZENO will never switch to the cloud on
its own after a failure. Spoken replies use on-device Windows voices only; online
"natural" voices are filtered out.
