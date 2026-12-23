# Performance report

## 0.4.0 (2026-12-23)

Same laptop as below. Windows can use only **5.4 GB** of its memory (the rest is reserved), and other programs were running. Measured, nothing estimated.

| What | Result |
|---|---|
| Robot and window visible, idle | 0.24 % of the PC's CPU; 0.28 % minimized |
| ZENO's own process | 18–34 MB (WebView2 separate) |
| Installer | 5.1 MB, installs in 4–26 s |
| Notepad T01, typed, 10 runs | 10 of 10; median 443 ms, slowest 927 ms |
| Stop, broker | median 6 µs, p95 21 µs (100 calls) |
| Conversation model | see the next table |
| Tamil voice | about 0.15 s per sentence on the CPU |

### Conversation models (32 checks in `fixtures/conversation/eval.json`, answers also read by hand)

| | qwen2.5:3b | Gemma 3 4B, text only, 4 bit |
|---|---|---|
| Checks passed | 23 of 32 | 27–30 of 32 (three of the misses were right answers in other words) |
| English | good; wrong on the meeting-time sum | good; meeting-time sum right in 3 of 4 runs |
| Tamil | **unusable**: broken sentences, doesn't understand questions | natural; simple Tamil trivia right about half the time |
| Tanglish | poor | asked for in Tamil and written in English letters by ZENO: natural, sometimes vague |
| Live information | says it can't see it | invented a cricket score with the first instructions; says it can't see it with the final ones |
| First words, model loaded | 0.06–0.1 s | 0.2–0.5 s |
| Speed | about 65 tokens a second | about 22 tokens a second |
| First question after a pause (loading) | 2–25 s | 11–22 s; ZENO says it is loading |
| Memory once loaded | about 3 GB | 2.8 GB, of which 2.2 GB on the graphics card |

**Memory limit.** With too little memory left, a loaded model froze the whole PC once during these tests. ZENO now loads a model only if its size plus 2.5 GB is free (5.4 GB for Gemma). With 5.6 GB free it answered in 0.2–0.3 s and left 2.8 GB. On this PC, with a browser and chat programs open, that is often the case but not always; ZENO then says so and everything else keeps working.

### Speech on the CPU, memory

| faster-whisper `small`, int8 | Memory committed | 43 s of speech (6 clips) | Character errors on those clips |
|---|---|---|---|
| With Intel MKL (default, PCs with 12 GB or more) | 2 845 MB | 13.0 s | 21.8 % |
| Without (PCs with less) | 843 MB | 14.4 s | 23.2 % |

### Tamil speech, native speakers

26 recordings of the public FLEURS set (long, formal sentences), GPU, four runs each: greedy 27.2–31.6 % character errors, beam 5 **24.4–26.5 %**, median 0.6 s per clip. Beam 5 is now used for clips over 3 s on a graphics card. One clip in 26 fell into a repetition; the quality gate rejected it.

## 0.2.0 (2026-12-21)

Hardware: i5-12500H (16 logical CPUs), 7.7 GB RAM, NVIDIA RTX 3050 Laptop 4 GB (driver 621.14), Windows 11 Home 22631 x64, one 1920×1080 display at 125 %, on AC power (High performance plan). Other apps were running (Edge playing video, Chrome, Claude) — results are from a normal desktop, not an idle lab machine.

Only measurements are reported. Nothing here is estimated. Rows marked **pending** need a person at the microphone or hardware this PC does not have.

## SOP targets

| Target (SOP p. 14) | Measured | Result |
|---|---|---|
| Speech end → acknowledgement p95 < 1.5 s (real microphone) | **pending this build** (needs you). Earlier build, real mic, 25 utterances: median 673 ms, p95 923 ms (`TEST_REPORT.md`). You also reported median 750 / p95 1212 ms from another session | met in earlier sessions; re-run with the script in `PENDING_TASKS.md` |
| Same path without a microphone (sidecar pipe, GPU, keep-warm, 650 ms end-of-speech wait included) | 24 utterances: **median 934 ms, p95 978 ms** | met |
| Broker cancellation p95 < 250 ms after a recognized stop | Real adapter, running 30 s diagnostics job stopped 30 times: broker marks it cancelled after **median 74 µs, p95 153 µs**; the measuring worker thread itself stopped after **median 12.7 ms, p95 30.9 ms, max 40.7 ms** | met |
| ≥ 90 % intent and required fields per language (≥ 30 utterances) | Text sets: English 30/30, Tanglish/Tamil sets 100 % (see TEST_REPORT); **real speech per language pending** (bilingual reviewer) | text side met; speech pending |
| Zero unauthorized actions, duplicate consequential operations, writes to unintended windows | 0 in all automated and live runs of this session (T01 ×10, targeting session ×8) | met for what was run |

## Speech engine (GPU)

`tests/interactive/bench_speech.py --devices cuda --runs 3` (12 synthesized English clips × 3), faster-whisper 1.1.1 `small`, CUDA float16:

| Measure | 0.2.0 (this session) | Earlier build |
|---|---|---|
| Model load | 8.2 s | — |
| Warm-up | 9.9 s | — |
| Decode median / p95 | **231.5 / 273 ms** | 260–310 ms warm |
| Real-time factor | 0.083 | — |
| WER | 1.7 % | 1.7 % |

One clip decoded "Open Stazy in VS Code" (expected "Stayzy"); the project-name fuzzy match handles that spelling. CPU int8 was not re-run (earlier: 2.4–4.9 s per command, same WER).

Raw data: `bench/speech-bench-gpu-0.2.0.json`, `bench/latency-pipe-gpu-0.2.0.json`.

## Task execution

| Task | Runs | Result | Duration |
|---|---|---|---|
| T01 typed "Open Notepad and type project review at four" (real adapter) | 10 | **10/10 verified**, each a fresh note, exact read-back, unsaved | median 492 ms, first run 1127 ms (Notepad cold start), others 406–534 ms |
| Targeting session (Calculator + Notepad, snap/undo ×3) | 8 steps | 8/8 verified | 153–991 ms per step |
| Device status read (Wi-Fi, Bluetooth, NLM, power plan, battery) | 1 | all fields reported | 78 ms |

Raw data: `bench/t01-typed-0.2.0.json`, `bench/stop-inflight-2026-12-21.txt`.

## Resource use

| Measure | Result |
|---|---|
| Foreground tracker | one thread, 4 Hz `GetForegroundWindow`; the window is only re-evaluated when the foreground changes or every 2 s |
| Proactive ticker | one thread every 2 s; samples telemetry only when an alert rule is on, at the configured interval (default 30 s, 0.5 s CPU sample) |
| Performance page | polls every 3 s only while visible; stops when ZENO is hidden or minimized |
| App memory / CPU at idle, startup time | see the "Desktop app" section below |

## Desktop app

Release build, first start on this PC: main window after **4.6 s** (includes creating the WebView2 profile and the database migration). Idle after the speech model warmed up: ZENO process 29 MB, WebView2 processes about 358 MB together, speech engine (Whisper on the GPU) 713 MB working set; CPU time after 30 s: ZENO 0.1 s, engine 1.2 s. Long-running stability (hours) was not measured.

## Not measured (pending)

* Real-microphone acknowledgement on this build, wake-word false-trigger rate (T02), Tamil and Tanglish speech accuracy (T03): need you.
* Long-running stability (hours), memory growth over time.
* Multi-monitor and mixed DPI (one monitor here).
* CPU decoding on this build; startup on a clean PC.
