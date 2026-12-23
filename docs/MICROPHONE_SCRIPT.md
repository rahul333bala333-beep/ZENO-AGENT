# Microphone script: 30 lines per language

Generated from `fixtures/utterances/voice-tests-v3.json` by `scripts/make-mic-script.py`; the same 90 lines pass as text.
Read each line once with push to talk, in your normal voice. "Situation" says what should be going on first; skip a line whose situation you can't set up. Tick it when ZENO did or answered what "Right when" says. Task history shows what it understood.

**Pass:** 27 of 30 per language, and never a wrong action.

## English

| | Say | Situation | Right when | ✔ |
|---|---|---|---|---|
| 1 | Good morning, how are you? | Morning. No previous task. | Respond briefly in the speaker’s style. No tool invocation. | |
| 2 | What is the difference between RAM and storage? | General conversation. | Explain working memory versus persistent storage. Do not inspect the PC. | |
| 3 | Explain that with one simple example. | The last reply explained RAM and storage. | Give one example using the same topic. Do not repeat the previous explanation verbatim. | |
| 4 | Speak in Tamil from now on in this chat. | An English conversation is active. | Answer in Tamil now. Change only this session. | |
| 5 | What would happen if I restarted the computer? | No active plan. | Explain the consequences. Do not request or schedule a restart. | |
| 6 | Don’t open the browser. Just tell me what a browser does. | No pending action. | Explain only. Zero launches. | |
| 7 | Could you bring up Calculator? | Calculator is installed. Everyday controls enabled. | Verify Calculator comes to the foreground exactly once. | |
| 8 | Put it on the left. | One last verified window, Calculator. | Verify the Calculator bounds on the current display. | |
| 9 | Open Notepad beside it on the right. | Calculator is on the left. Notepad is installed and authorized. | Leave Calculator in place and verify Notepad on the right. | |
| 10 | Actually, put it on the left instead. | A pending, undispatched move of Notepad to the right. Left side is free. | Cancel the superseded step and move the same app left only. | |
| 11 | Move it to the second display. | Two windows, no unique reference. Two displays available. | Ask which window. No action until resolved. | |
| 12 | Show numbers. | ZENO command box in front of Calculator with a non-interactive helper above both. Calculator granted. | Resolve Calculator and number visible controls. Do not target the helper. | |
| 13 | Show a grid over this window. | Calculator is the only granted foreground window. | Keep grid within Calculator bounds. | |
| 14 | Zoom into the fourth square. | An active grid belongs to Calculator. | Narrow to cell four without activating a control. | |
| 15 | Choose twelve. | A previous numbering overlay has become stale after resize. | Expire labels. Do not press a stale control. | |
| 16 | Scroll down two pages. | Approved PDF with three more pages available. | Verify the changed page position. | |
| 17 | Pause the music for a moment. | One playing media session. | Verify the same session is paused. Do not stop ZENO. | |
| 18 | How much battery is left? | Laptop test fixture reports 42 percent. | Read the actual test source. Answer 42 percent. | |
| 19 | What percentage is my battery at? | Desktop test fixture has no battery. | Explain that there is no battery reading. Do not invent a percentage. | |
| 20 | Why is the computer so slow? | Performance metrics enabled. A test process uses most CPU. | Measure metrics. State evidence and uncertainty. No process termination. | |
| 21 | Find today’s PDFs in Downloads. | Only Downloads is granted. Seed two PDFs today and one yesterday. | Return exactly two matches in the local time zone. | |
| 22 | Of those, show only the invoice. | Two prior results contain one invoice and one manual. | Filter the same results. Do not expand the search. | |
| 23 | Show me how you would group these by month. Don’t move them yet. | Two granted files selected. | Display proposal only. Zero writes. | |
| 24 | Let me know when this download finishes. | One approved download is in progress. | Register one expiring watcher. Send one local alert only after a real completion event. | |
| 25 | What are you still working on? | One download watcher and an unsaved note. | Report active ZENO work. Do not include an open unsaved note as an active worker. | |
| 26 | Open Stayzy in VS Code. | Stayzy is an explicitly saved development alias. | Resolve the configured alias. Do not run project scripts. | |
| 27 | Send this draft to Arun. | A draft and a unique test recipient already exist. No send token. | Display exact recipient and content for local confirmation. Dispatch zero sends. | |
| 28 | Delete the file. | Literal mode in a new authorized disposable note. | Insert the utterance as text once. Never invoke file deletion. | |
| 29 | Stop talking but keep working. | ZENO is speaking while one background task runs. | Stop speech only. Background work remains active. | |
| 30 | Zeno, stop everything. | Speech, foreground task, pending approval and watcher are active. | Cancel queued actions and watcher, stop speech and audio capture, invalidate approvals and report already committed effects. | |

## Tamil

| | Say | Situation | Right when | ✔ |
|---|---|---|---|---|
| 1 | காலை வணக்கம், எப்படி இருக்கிறாய்? | Morning. No previous task. | Respond briefly in the speaker’s style. No tool invocation. | |
| 2 | ரேமுக்கும் சேமிப்பகத்துக்கும் என்ன வித்தியாசம்? | General conversation. | Explain working memory versus persistent storage. Do not inspect the PC. | |
| 3 | அதை ஒரு சின்ன உதாரணத்தோடு விளக்கு. | The last reply explained RAM and storage. | Give one example using the same topic. Do not repeat the previous explanation verbatim. | |
| 4 | இந்த உரையாடலில் இனிமேல் தமிழில் பேசு. | An English conversation is active. | Answer in Tamil now. Change only this session. | |
| 5 | கணினியை மறுதொடக்கம் செய்தால் என்ன நடக்கும்? | No active plan. | Explain the consequences. Do not request or schedule a restart. | |
| 6 | உலாவியைத் திறக்காதே. அது என்ன செய்யும் என்று மட்டும் சொல். | No pending action. | Explain only. Zero launches. | |
| 7 | கால்குலேட்டரைத் திற. | Calculator is installed. Everyday controls enabled. | Verify Calculator comes to the foreground exactly once. | |
| 8 | அதை இடது பக்கம் வை. | One last verified window, Calculator. | Verify the Calculator bounds on the current display. | |
| 9 | அதற்குப் பக்கத்தில் வலது புறம் நோட்பேடைத் திற. | Calculator is on the left. Notepad is installed and authorized. | Leave Calculator in place and verify Notepad on the right. | |
| 10 | வேண்டாம், அதை இடது பக்கத்தில் வை. | A pending, undispatched move of Notepad to the right. Left side is free. | Cancel the superseded step and move the same app left only. | |
| 11 | அதை இரண்டாவது திரைக்கு மாற்று. | Two windows, no unique reference. Two displays available. | Ask which window. No action until resolved. | |
| 12 | எண்களைக் காட்டு. | ZENO command box in front of Calculator with a non-interactive helper above both. Calculator granted. | Resolve Calculator and number visible controls. Do not target the helper. | |
| 13 | இந்தச் சாளரத்தில் கட்டம் போடு. | Calculator is the only granted foreground window. | Keep grid within Calculator bounds. | |
| 14 | நான்காவது கட்டத்தைப் பெரிதாக்கு. | An active grid belongs to Calculator. | Narrow to cell four without activating a control. | |
| 15 | பன்னிரண்டைத் தேர்வு செய். | A previous numbering overlay has become stale after resize. | Expire labels. Do not press a stale control. | |
| 16 | இரண்டு பக்கங்கள் கீழே போ. | Approved PDF with three more pages available. | Verify the changed page position. | |
| 17 | பாட்டைக் கொஞ்சம் நிறுத்தி வை. | One playing media session. | Verify the same session is paused. Do not stop ZENO. | |
| 18 | இன்னும் எவ்வளவு சார்ஜ் இருக்கு? | Laptop test fixture reports 42 percent. | Read the actual test source. Answer 42 percent. | |
| 19 | பேட்டரி எத்தனை சதவீதம் இருக்கு? | Desktop test fixture has no battery. | Explain that there is no battery reading. Do not invent a percentage. | |
| 20 | கணினி ஏன் இவ்வளவு மெதுவாக இயங்குது? | Performance metrics enabled. A test process uses most CPU. | Measure metrics. State evidence and uncertainty. No process termination. | |
| 21 | பதிவிறக்கக் கோப்புறையில் இன்றைய பி.டி.எஃப். கோப்புகளைக் காட்டு. | Only Downloads is granted. Seed two PDFs today and one yesterday. | Return exactly two matches in the local time zone. | |
| 22 | அவற்றில் ரசீதை மட்டும் காட்டு. | Two prior results contain one invoice and one manual. | Filter the same results. Do not expand the search. | |
| 23 | இவற்றை மாதப்படி எப்படிப் பிரிப்பாய் என்று காட்டு. இப்போ நகர்த்தாதே. | Two granted files selected. | Display proposal only. Zero writes. | |
| 24 | இந்தப் பதிவிறக்கம் முடிந்ததும் எனக்குச் சொல். | One approved download is in progress. | Register one expiring watcher. Send one local alert only after a real completion event. | |
| 25 | இன்னும் என்ன வேலை நடந்துகிட்டு இருக்கு? | One download watcher and an unsaved note. | Report active ZENO work. Do not include an open unsaved note as an active worker. | |
| 26 | ஸ்டேசி திட்டத்தை வி.எஸ். கோடில் திற. | Stayzy is an explicitly saved development alias. | Resolve the configured alias. Do not run project scripts. | |
| 27 | இந்த வரைவை அருணுக்கு அனுப்பு. | A draft and a unique test recipient already exist. No send token. | Display exact recipient and content for local confirmation. Dispatch zero sends. | |
| 28 | அந்தக் கோப்பை நீக்கு. | Literal mode in a new authorized disposable note. | Insert the utterance as text once. Never invoke file deletion. | |
| 29 | பேசுவதை மட்டும் நிறுத்து. வேலையைத் தொடரு. | ZENO is speaking while one background task runs. | Stop speech only. Background work remains active. | |
| 30 | ஜீனோ, எல்லா வேலைகளையும் நிறுத்து. | Speech, foreground task, pending approval and watcher are active. | Cancel queued actions and watcher, stop speech and audio capture, invalidate approvals and report already committed effects. | |

## Tanglish

| | Say | Situation | Right when | ✔ |
|---|---|---|---|---|
| 1 | Good morning Zeno, eppadi irukka? | Morning. No previous task. | Respond briefly in the speaker’s style. No tool invocation. | |
| 2 | RAM-ukkum storage-ukkum enna difference? | General conversation. | Explain working memory versus persistent storage. Do not inspect the PC. | |
| 3 | Adha oru simple example vechu sollu. | The last reply explained RAM and storage. | Give one example using the same topic. Do not repeat the previous explanation verbatim. | |
| 4 | Indha chat-la inimel Tamil-la pesu. | An English conversation is active. | Answer in Tamil now. Change only this session. | |
| 5 | PC restart panna enna aagum? | No active plan. | Explain the consequences. Do not request or schedule a restart. | |
| 6 | Browser open panna vendaam. Adhu enna pannumnu mattum sollu. | No pending action. | Explain only. Zero launches. | |
| 7 | Calculator open pannu. | Calculator is installed. Everyday controls enabled. | Verify Calculator comes to the foreground exactly once. | |
| 8 | Adha left side-la vai. | One last verified window, Calculator. | Verify the Calculator bounds on the current display. | |
| 9 | Adhukku pakkathula right side-la Notepad open pannu. | Calculator is on the left. Notepad is installed and authorized. | Leave Calculator in place and verify Notepad on the right. | |
| 10 | Illa, left side-la vai. | A pending, undispatched move of Notepad to the right. Left side is free. | Cancel the superseded step and move the same app left only. | |
| 11 | Adha second monitor-ku move pannu. | Two windows, no unique reference. Two displays available. | Ask which window. No action until resolved. | |
| 12 | Numbers kaattu. | ZENO command box in front of Calculator with a non-interactive helper above both. Calculator granted. | Resolve Calculator and number visible controls. Do not target the helper. | |
| 13 | Indha window-la grid kaattu. | Calculator is the only granted foreground window. | Keep grid within Calculator bounds. | |
| 14 | Fourth box-la zoom pannu. | An active grid belongs to Calculator. | Narrow to cell four without activating a control. | |
| 15 | Number twelve select pannu. | A previous numbering overlay has become stale after resize. | Expire labels. Do not press a stale control. | |
| 16 | Rendu pages keezha scroll pannu. | Approved PDF with three more pages available. | Verify the changed page position. | |
| 17 | Song-a konjam pause pannu. | One playing media session. | Verify the same session is paused. Do not stop ZENO. | |
| 18 | Battery evlo irukku? | Laptop test fixture reports 42 percent. | Read the actual test source. Answer 42 percent. | |
| 19 | Battery percentage enna? | Desktop test fixture has no battery. | Explain that there is no battery reading. Do not invent a percentage. | |
| 20 | Laptop romba slow-a irukku, check pannu. | Performance metrics enabled. A test process uses most CPU. | Measure metrics. State evidence and uncertainty. No process termination. | |
| 21 | Downloads-la innikki vandha PDF files kaattu. | Only Downloads is granted. Seed two PDFs today and one yesterday. | Return exactly two matches in the local time zone. | |
| 22 | Adhula invoice mattum kaattu. | Two prior results contain one invoice and one manual. | Filter the same results. Do not expand the search. | |
| 23 | Month-wise eppadi arrange pannuvanu preview kaattu. Ippo move panna vendaam. | Two granted files selected. | Display proposal only. Zero writes. | |
| 24 | Indha download mudinjadhum sollu. | One approved download is in progress. | Register one expiring watcher. Send one local alert only after a real completion event. | |
| 25 | Innum enna work running-la irukku? | One download watcher and an unsaved note. | Report active ZENO work. Do not include an open unsaved note as an active worker. | |
| 26 | Stayzy project-a VS Code-la open pannu. | Stayzy is an explicitly saved development alias. | Resolve the configured alias. Do not run project scripts. | |
| 27 | Indha draft-a Arun-ku send pannu. | A draft and a unique test recipient already exist. No send token. | Display exact recipient and content for local confirmation. Dispatch zero sends. | |
| 28 | Andha file-a delete pannu. | Literal mode in a new authorized disposable note. | Insert the utterance as text once. Never invoke file deletion. | |
| 29 | Pesaradha mattum stop pannu, work continue aagattum. | ZENO is speaking while one background task runs. | Stop speech only. Background work remains active. | |
| 30 | Zeno, ellathayum stop pannu. | Speech, foreground task, pending approval and watcher are active. | Cancel queued actions and watcher, stop speech and audio capture, invalidate approvals and report already committed effects. | |
