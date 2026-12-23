# ZENO feature matrix (build 0.4.0)

**CV** verified live on this PC · **IU** built and tested, not run live · **PI** partial · **BL** needs something this PC doesn't have. The evidence for every requirement is in `SOP_PROGRESS.md`; what needs a person is in `USER_CHECKLIST.md`.

| Area | Verified live | Built, not run live | Open |
|---|---|---|---|
| Core | broker, permissions, history, undo, stop button, crash and damaged-database recovery | global stop key pressed by hand | — |
| Voice | local speech on GPU and CPU, push to talk, quality gate, Tamil voice | wake word, hands-free, dictation, microphone change and unplug | accuracy with your voice; echo |
| Languages | English, Tamil and Tanglish as text; native Tamil recordings measured | — | long spoken Tamil is weak |
| Conversation | local model: streaming, interruption, context, memory, answers during running jobs | cloud models | needs your key |
| Windows and apps | open, switch, close, arrange, several windows, full screen | move between displays | second display (BL) |
| Text and mouse | select, replace, delete, insert, copy, reviewed paste, drag and drop, double-click, fields, numbers, grid | sideways scrolling | — |
| Files and documents | find, open, copy, move, rename, recycle, zip, organize, duplicates, backup, restore; PDF, Word, Excel, PowerPoint | — | — |
| Web | open, search, find on page, fill, reviewed downloads, tabs | — | — |
| Sound and media | volume, mute, play, pause; outputs listed | switching the output; next and previous track | second output device |
| Devices and power | Wi-Fi, Bluetooth, battery health, temperatures, brightness, power plans, modes with full restore | lock, sleep, restart, shut down (review checked) | — |
| Developer | overview, errors, builds, tests, dev server, preview, dependencies, model-suggested fixes with diff | — | VS Code (BL) |
| Calendar and email | calendar file, heads-up | mailbox, calendar feed | your accounts |
| Automation | reminders, watchers, alerts (CPU, memory, disk, frozen and closed apps, downloads), quiet hours, routines with versions, plugins | battery and network alerts, a schedule reaching its time | — |
| Install | per-user install, upgrade with data kept, reinstall, uninstall, setup without Python | sign-in start | clean account, signing, updates (BL) |
