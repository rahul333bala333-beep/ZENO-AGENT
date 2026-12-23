# What needs you (0.4.0)

Everything that could be done and checked without a person, another device, an account or a certificate is done. These items can't be finished from here. Each one says what to do, how long it takes and what counts as a pass. Write results in the last column; the requirement IDs are those of `SOP_PROGRESS.md`.

Before you start: install 0.4.0, open **Settings → Setup → Run setup**, set up the voice engine. System should show "Speech on this PC".

## A. At the microphone (about 45 minutes)

### A1. Commands and speed (P2.02, P2.21, T01, ack target) · 10 min
1. System › Voice latency → **Reset**. Allow Notepad, Calculator, Volume and Devices in Permissions.
2. Push to talk and say each line once, in your normal voice. Repeat the list 4 times (32 lines):
   "open notepad and type latency test one" · "what's my volume" · "snap this left" · "undo that" · "what wifi am I on" · "remind me in two minutes to stretch" · "system status" · "Zeno, stop"
3. System › Voice latency → **Copy report**.

**Pass:** 95 % of replies start in under 1.5 s; at least 29 of 32 understood; never a wrong action.

### A2. Tamil and Tanglish, and English (P2.18–P2.21, T03) · 15 min, a Tamil speaker
Read the lines of `MICROPHONE_SCRIPT.md`: 30 each in English, Tamil and Tanglish, with a column to tick.

**Pass:** 27 of 30 per language and never a wrong action. Known so far: 26 recordings of native speakers reading *long formal* sentences gave 24–27 % character errors, so expect long Tamil dictation to be weak; this test is about commands.

### A3. Interrupting (P2.04, P2.08, P2.09, T05) · 5 min
1. Ask "tell me a long story". While ZENO speaks, say **"quiet"** → it stops within about a second and does not answer itself.
2. Say "why is my PC slow", then press **Ctrl+Alt+Q** within 5 seconds → "Stopped"; no result arrives.
3. Hands-free on; ask something; talk over the answer with a new question → the old answer ends.

### A4. Wake word and noise (P2.03, T02) · 10 min
Hands-free on, a video playing nearby, nobody says "Hey Zeno" for 10 minutes. **Pass:** Task history shows no new task.

### A5. The device itself (B11–B13, P2.11, P2.12, R12, R31) · 5 min
Pick another microphone in Settings › Voice; unplug it while listening, plug it in again; mute it. **Pass:** each time a clear message, and hands-free comes back by itself.

### A6. Dictation and names (P2.25, P2.26, P2.28) · 3 min
"Start dictation" → speak three sentences, one containing "delete the file" → "Zeno, end dictation". **Pass:** the words are typed, nothing is deleted.

### A7. Sound of the voice (P2.36, P2.37, U09) · 2 min
Settings › Voice: change speed and volume, press the test button; install the Tamil voice and ask "enna panra?". **Pass:** you hear the difference, and the Tamil is easy to follow.

## B. At the screen (about 10 minutes)

| | Do | Pass | Result |
|---|---|---|---|
| B05, B03, B04 | Click into Notepad, then into ZENO, type "snap this left" | Notepad moves, not ZENO or a helper window | |
| U26, U27 | Settings › Floating assistant → Always. Drag it to a corner, restart ZENO, press its microphone button | It returns to that corner; listening toggles | |
| R05 | Turn on "Start when I sign in", sign out and in | ZENO is in the tray | |
| PS01–PS06 | "Lock my PC"; "shut down in 30 minutes" → approve → "cancel the shutdown"; sleep and restart when it suits you | Each asks first and does what it says | |
| R29 | Turn Wi-Fi off, restart ZENO, use a few commands and your voice | Everything except websites works | |
| I17, I22 | Turn on the battery and network alerts; unplug the charger below the limit; switch Wi-Fi off for a minute | One notice each | |

## C. Things this PC doesn't have

| Item | Needs | Requirements |
|---|---|---|
| Second display, also with another scaling | A monitor or TV on HDMI | B18, W04, W07, U29, T09 |
| Switching the sound output for real | Headphones or Bluetooth speaker: "play sound through the headphones", then "undo that" | M06 |
| Clean install | A new Windows account (needs an administrator) or another PC: install, set up voice and a model, open three apps, uninstall | R24, R08 |
| VS Code | VS Code installed | DA01 |

## D. Accounts and keys (only if you want these features)

| Item | What to add | Requirements |
|---|---|---|
| Email, read-only | IMAP server and an **app password** in Settings › Connectors | EC01–EC04 |
| Calendar feed | The private iCal address in Settings › Connectors (works from a file already) | EC08 |
| Cloud model | Your own API key in Settings › AI provider; every request shows a preview first | P2.41, P2.44 |

Type passwords and keys yourself, in ZENO's own fields. They go to Windows Credential Manager.

## E. Before anyone else gets ZENO

| Item | Needs | Requirements |
|---|---|---|
| Signed installer | A code-signing certificate (OV or EV) | R15 |
| Updates that verify, show progress and roll back | An update server and a signing key | R14–R17, R28 |
