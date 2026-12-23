# Installing ZENO 0.4.0 (internal test build)

> **Unsigned build for internal testing.** Windows SmartScreen will warn that the publisher is unknown. Install only on a test PC or test account. Do not distribute.

## Requirements

* Windows 11 x64 (Windows 10 22H2 x64 is untested)
* WebView2 runtime (built into Windows 11)
* For voice: a microphone and about 0.7 GB free (CPU) or 2 GB (NVIDIA GPU). Python is **not** needed: setup fetches a private copy from nuget.org and checks its signature when the PC has none
* For conversation (optional): about 2–4 GB free and 8 GB RAM; ZENO recommends a model for this PC
* Optional: an NVIDIA GPU (much faster speech: ~0.3 s instead of ~2.5 s per command)

## Install

1. Download from the [releases page](https://github.com/rahul333bala333-beep/ZENO-AGENT/releases): `ZENO_0.4.0_x64-setup.exe` (for you only, no administrator rights) **or** `ZENO_0.4.0_x64_en-US.msi` (for all users, needs an administrator). Install one of them, not both. Windows shows "Windows protected your PC" because the build is unsigned: **More info → Run anyway** on a test PC only.
2. Keep the defaults. A Start menu entry and a desktop shortcut are created.
3. ZENO opens the **setup wizard**:
   1. **Microphone**: pick your microphone and speak to see the level. Pick the speech language (Detect, English only, Tamil only).
   2. **Voice engine**: the wizard shows what was found (graphics card, engine, model). Click **Set up voice**. It downloads Python packages (~200 MB; ~1.3 GB with GPU support) and, if selected, the multilingual speech model (~480 MB) into your user folder (`%LOCALAPPDATA%\ZENO`). Progress is shown; you can keep using typed commands.
   3. **Permissions**: *Conversation only* (default; nothing is allowed), *Everyday PC controls* (you see the list first) or *Custom*; optionally start ZENO minimized at sign-in.
   4. **Try it**: "Open Notepad and type project review at four". ZENO opens a new note, types the text once, reads it back and leaves it unsaved.
4. Add more apps, folders, sites and capabilities in **Permissions** when you need them.

5. Optional: **Settings → AI provider → On this PC → Set up** downloads a conversation model and runs it on this PC. **Settings → Voice → Tamil voice** adds a Tamil voice (about 100 MB).

Reopen the wizard any time: **Settings → Setup → Run setup**.

## Where things are

| What | Where |
|---|---|
| Program | `%LOCALAPPDATA%\ZENO` (per-user install folder chosen by the installer) |
| Database (grants, history, routines, reminders, notifications) | `%LOCALAPPDATA%\ai.zeno.desktop\zeno.db` (+ `zeno.db.v<N>.bak` before upgrades) |
| Speech engine | `%LOCALAPPDATA%\ZENO\engine\.venv` |
| Speech model | `%LOCALAPPDATA%\ZENO\models\faster-whisper-small` |
| AI provider keys (optional) | Windows Credential Manager → Windows Credentials → `ZENO/ai/<provider>` |
| Conversation model server and models (optional) | `%LOCALAPPDATA%\ZENO\ollama` and Ollama's model folder |
| Tamil voice (optional) | `%LOCALAPPDATA%\ZENO\voices` |
| Start at sign-in (optional) | `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` → `ZENO` |

## Upgrade

Run the newer installer over the old one. Your data, permissions and exclusions are kept and nothing new is allowed (checked from 0.3.0 to 0.4.0). On first start the database is copied to `zeno.db.v<old>.bak` before it is migrated; if the migration fails the copy is restored and ZENO reports the error.

## Uninstall

Settings → Apps → Installed apps → ZENO → Uninstall. Your data is **kept** unless you tick "Delete the application data". The speech engine and model under `%LOCALAPPDATA%\ZENO` and saved API keys stay too; remove them by hand (see `RECOVERY_GUIDE.md`) for a fully clean removal.

## Developer setup (from source)

See `README.md`: `npm install`, `.\scripts\setup-assistant.ps1 -DownloadModel -Gpu`, `npm run dev`, `.\scripts\test-all.ps1`, `.\scripts\build-release.ps1`.
