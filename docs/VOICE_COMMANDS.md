# ZENO voice and typed commands (parser 1.3.0)

Say "Hey Zeno" first in hands-free mode; with push-to-talk just speak. Every command needs the matching grant in **Permissions**. Commands marked **review** wait for your click in ZENO's own window; voice can never approve them. Literal text after *type*, *remind me … to*, *search the web for* is used exactly as you said it.

## Always available

| Say | Effect |
|---|---|
| "Zeno, stop" / "stop everything" | Stop all work, close the mic, cancel pending reviews. Committed changes are reported, never reversed |
| "quiet" / "stop speaking" | Stop speech only |
| "pause" / "resume" | Freeze / continue new steps (resume rechecks grants) |
| "cancel" | Cancel the current task |
| "forget this session" | Drop "it/that" references |
| "undo that" | Undo the last verified reversible change if nothing changed since |
| "what is still running?" / "what jobs are running?" | Current tasks / background jobs |

## Apps and windows

| Say | Notes |
|---|---|
| "Open Notepad and type project review at four" | New note, exact read-back, left unsaved |
| "Open Calculator and switch back to Notepad" | |
| "Calculator open pannu", "notepad-ku po", "நோட்பேட் திற" | Tanglish / Tamil script |
| "Snap this left", "put the browser on the right", "Idha left side-la vai" | "this" = the window you were using (helpers and overlays are ignored; ZENO asks if unclear) |
| "Move it left" | "it" = the last window ZENO verified (2 minutes) |
| "Minimize Calculator", "maximize this", "restore it" | |
| "Move this to display two and maximize it", "list my monitors" | |

## Screen, mouse and keyboard

| Say | Notes |
|---|---|
| "What's on my screen?", "read the screen" | UI Automation summary / OCR (screen reading grant) |
| "Show numbers" → "choose twelve" → "hide numbers" | Numbers expire when the layout changes |
| "Show grid" → "zoom into four" → "choose five" (twice) | First choose previews, second presses |
| "Click the Seven button" | One named control only; risky names refused |
| "Scroll down two pages" | |
| "Press Control F and find billing" | Allow-listed shortcuts only |
| "Read the text I just copied" | Once; secrets withheld (clipboard grant) |
| "Start dictation" … "Zeno, end dictation" | Literal typing into the note |

## Sound, media, display

"What's my volume?", "set the volume to forty percent", "volume kammi pannu", "mute", "pause the music", "next song", "what's playing", "what's the brightness?", "set brightness to 60".

## Devices, network and power (new in 0.2.0)

| Say | Grant | Notes |
|---|---|---|
| "What Wi-Fi am I on?", "is Wi-Fi on?", "wifi irukka" | devices | SSID and signal as Windows reports them |
| "Show Bluetooth", "what devices are connected" | devices | Radio state and connected devices |
| "Am I online?", "is the internet working?" | devices | Network List Manager |
| "Is the laptop charging?", "battery status" | devices | |
| "What power plan am I on?", "list power plans" | devices | |
| "Switch to the power saver plan", "set the power plan to high performance" | devices, **review** | Undo restores the previous plan |
| "Open Bluetooth settings" (also Wi-Fi, network, display, sound, power, notifications, storage, startup apps, apps, privacy, Windows Update) | — | Opens the page; never counted as making the change |
| "Lock my PC", "put the computer to sleep" | power, **review** | Lock is verified from the session state |
| "Restart my computer", "shut down the PC in 30 minutes", "schedule a shutdown in 2 hours" | power, **review** | Windows shows its notice; apps close normally (never forced); the review lists windows that may hold unsaved work |
| "Cancel the shutdown" | — | Cancels a pending shutdown/restart |
| "Why is my PC slow?", "system status" | system | 30 s background measurement / quick read |

## Reminders, alerts and briefing (new in 0.2.0)

| Say | Notes |
|---|---|
| "Remind me in ten minutes to stretch", "remind me to call Priya in 2 hours" | Confirms the exact local time |
| "Remind me at 5 pm to call the client", "remind me tomorrow at nine to submit the report" | "At 5" means the next 5:00 |
| "Set a timer for 3 minutes" | |
| "What are my reminders?", "cancel my reminders", "cancel the reminder about the standup" | |
| "Turn on low battery alerts" (also high CPU, high memory, low disk space, network, app not responding) | Opt-in; thresholds and quiet hours in Automations › Notifications and alerts |
| "Why did you tell me?" | Rule, source and measurement time of the last notice |
| "Disable that alert", "turn off cpu warnings" | Names the rule it turns off |
| "Daily briefing", "what did I miss?", "what's next?" | Next reminder, running jobs, latest notice, battery/network; says the calendar isn't connected |

## Files, web and projects

"Find this week's PDFs" → "only show invoices" → "open result two"; "create a folder called Reports 2026"; "rename result 1 to Invoice March" (**review**); "move them to Archive" (**review**); "delete result 3" (**review**, Recycle Bin); "open github.com"; "search the web for Tauri overlay windows"; "open Stayzy in VS Code"; "run dev in Stayzy" (**review**); "stop the server".

## Routines

"When I say work mode, open my editor, browser and notes" (dry run, **review**) → "start work mode". Or write one in Automations › Routine editor (dry run from the real parser, versions, rollback).

## When ZENO doesn't understand

With an AI provider chosen in Settings (off by default), ZENO may ask it to rewrite the request as one of the commands above. Cloud providers first show you the exact text in a review ("Send this request to OpenAI?"). The suggestion is announced ("I understood: …") and checked like a spoken command; text you want typed must be in your own words.

## New in 0.3.0

| Say | What happens |
|---|---|
| "Put Notepad and Calculator side by side", "tile my windows" | Arranged, read back, undoable |
| "Put this in the top-left corner", "center it", "make it bigger" | Placed / resized inside the display's work area |
| "Make this full screen", "close Calculator", "what apps are open?" | F11 or maximize; the app's own close (asks about unsaved work); open apps listed |
| "Open WhatsApp", "open Clock" | Any Start-menu app on this PC (after it is allowed) |
| "Summarize report.pdf", "read page 2 of it", "search result 1 for refund" | Document reading with page / sheet / slide references |
| "Find the emails in it", "compare result 1 and result 2", "what's the due date in contract.docx?" | Extraction, comparison, answers |
| "Copy them to Documents", "zip them as reports", "unzip result 1" | Files (unzip is reviewed) |
| "Organize my Downloads by type", "find duplicate files in Downloads", "what's taking space in Downloads" | Reviewed manifest; duplicates by content; sizes |
| "Back up my Documents to Backups" | Reviewed copy into a dated folder |
| "Run work mode every weekday at 9 am", "what's scheduled?", "stop the work mode schedule" | Reviewed schedule; missed runs reported |
| "Tell me when a PDF lands in Downloads", "tell me if Chrome crashes", "stop watching" | Watchers that only notify |
| "Open github.com in ZENO's browser", "summarize this page", "list my tabs", "fill the search box with …" | Automation browser (granted sites only) |
| "Test my internet", "what's using my network", "is my disk busy", "what starts with Windows" | Diagnostics |
| "How much temp junk do I have?", "clean up temp files" | Preview; clean-up is reviewed (Recycle Bin) |
| "Git status of stayzy", "what's in the stayzy project", "check stayzy for errors", "why did the build fail?" | Developer helpers (builds are reviewed) |
| "What does this error mean?", "explain my screen" | Reads the window in front and explains |
| "What's on my calendar today?", "what's my next meeting?", "prepare a calendar entry for the dentist tomorrow at 10 am" | Connected calendar (read-only) |
| "Check my email", "any important emails?", "emails from Arun", "reply to email 2 saying …" | Connected mailbox (read-only); replies are reviewed drafts |
| "Hey Zeno, enna panra?", "En laptop slow-ah irukku, check pannu", "Meanwhile open my project", "Tamil-la explain pannu" | Conversation in your language; work continues in the background |

## New in 0.4.0

| Say | What happens |
|---|---|
| "Select the last line", "select from hello to world", "select all" | Selects in the text field you are in (Notepad, WordPad, web fields that allow it) |
| "Replace it with …", "delete the second paragraph", "make the first word uppercase", "insert … after the last line" | Shows the change first when it is not in ZENO's own note; reads it back; "undo that" |
| "Copy that", "paste it here" | Paste shows the text and the place before anything is inserted |
| "Drag report.pdf onto Archive" | Both are found by name and checked again before the mouse moves |
| "What are my sound outputs?", "play sound through the headphones" | Switches the default output, reads it back, undo |
| "Turn the volume down to 20", "… up by 5", "make it audible again" | The level or step you named |
| "Fix the errors in stayzy" | Asks your model for a correction, shows the difference, writes only after approval; "check stayzy for errors" builds again |
| "Install the dependencies in stayzy" | Reviewed npm or pip install; install scripts stay off unless you ask for them |
| "Start the dev server in stayzy", "open the preview", "go to the city field", "type Chennai" | A field that already has text is never overwritten |
| "Find refund on this page" | Uses the browser's own search and tells you the real number of matches |
| "Switch to the other Notepad window", "double-click …", "next field" | |
| "Restore the backup of Documents" | Into a new folder; your current folder is not touched |
| "How is my battery health?", "how hot is my PC?" | Says so when Windows gives no reading |
| "Turn on gaming mode", "end gaming mode" | Puts back exactly what it changed |
| "What time is it?", "what's the date?", "what can you do?" (also Tamil and Tanglish) | Answered on this PC, no model needed |
| "Remember that I'm vegetarian", "what do you know about me?", "forget everything about me" | Kept only when you ask |
| "Start <routine name>" | Your routine wins over anything else the words could mean |
