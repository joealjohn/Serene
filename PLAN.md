# Serene plan

Serene is a desktop helper for Windows, written in Rust. You say or type what you want, and it opens, points, clicks, scrolls and types for you. It aims to cover the features of [Opensky](https://github.com/saadkamal/opensky) 0.9.1, without Electron.

The logo, icons and a screen for each of the 24 features are in [design/index.html](design/index.html).

## Rules that never bend

1. **Stop always works.** Esc, the Stop button and typing all halt the current task.
2. **It never acts on the wrong thing.** The target is checked again right before each click. If it changed, Serene stops.
3. **It asks first** before paying, deleting, running or installing something, and accepting terms. What it was told to send, it sends. No answer within 24 seconds means no.
4. **It says where things go.** If your voice, words or screen leave the PC, the screen names who gets them.
5. **The AI can't run shell commands.** It can only choose from a fixed list of actions such as click, type and scroll.
6. **It never switches from local AI to a cloud AI by itself.**

## Build steps

Each step ends with something you can use. The next one starts after you've tried it.

### Step 1: The bar and local control

No AI, no account.

| Feature | What gets built |
| --- | --- |
| The bar | Always-on-top bar with the glowing ring, opened with Ctrl + Space |
| Tray, shortcut and login | Tray menu, changeable shortcut, optional start with Windows |
| Built-in commands | Open apps and folders, scroll, tabs, text editing, key presses |
| Clicking and typing | Mouse and keyboard input, and Serene's own pointer |
| Pointing things out | Finds a button by name through Windows UI Automation and marks it |
| Asking first | Approval questions with a 24-second limit |
| Stop and take over | Esc, Stop, and pause when you type |

**Done when:** `open downloads`, `scroll down` and `point to the Save button` work in real apps, and Stop halts a running task every time.

**Status:** built on 18 December 2026, and ready for you to try. The automatic tests pass on a practice window and in File Explorer. Other everyday apps haven't been tried yet.

### Step 2: Local AI

Free, private, and no account.

| Feature | What gets built |
| --- | --- |
| Local AI | Qwen3-VL 2B through `llama-server`, on the graphics card |
| Small, strict steps | Qwen picks one step at a time from a fixed list, and every step follows the same approval rules |
| Seeing the screen | A picture of the window you're using, for questions about it and for finding things without a name |
| Web search and typos | Simple requests skip the AI, so they're instant |
| Test set | Everyday requests with known answers, so every change can be measured |

**Done when:** everyday requests of one to three steps work in real apps with the internet off, and Stop works while Qwen is thinking.

**Status, 18 December 2026:** built and connected. Qwen passed all 7 checks in a real practice window: clicking, asking before deleting, typing, reading and pointing. Everyday apps have not been tried yet. Measured on a laptop with a 4 GB graphics card:

| Check | Result |
| --- | --- |
| Time per step | About 0.6 s on the graphics card, about 1 s on the processor |
| Loading | About 7 s, in the background when the bar opens |
| First picture after loading | 2 to 3 s on the graphics card, about 14 s on the processor |
| Requests used for tuning | 32 of 34 right |
| Second set of requests | 19 of 24 right. Two of the misses repeat a finished step, which Serene treats as done |
| Finding and reading things in a picture | 15 of 16 right |
| Stop while Qwen is thinking | 23 ms |

The two request sets use made-up windows. Measure again with `cargo run --release -p serene-ai --example ai_check`. Set `UNSEEN=1` for the second set.

**Built-in download:** Serene offers Qwen, Whisper and their engines as one 2.2 GB download, checks every file, and can stop and carry on later. Typing `get local ai` opens it again. The full download hasn't been run from inside the app yet; the parts are tested separately.

**Fixed after the first real use:** Qwen typed an unclear request into a chat window, and clicked other browser tabs when asked to open one. Now:

- Qwen can't type unless the request asks for writing, and words it made up are shown first.
- Unclear requests, such as one letter repeated, do nothing.
- New tabs and websites open without the AI. Qwen can only click a browser tab that you named.
- Serene asks before clicking something you didn't name, or pressing keys such as Enter or Delete that you didn't ask for.

Both bugs are in the tests. Set `BUGS=1` to measure them.

**Question or task first (idea from Opensky):** a question now always looks at the window and never clicks. If the answer isn't there, Serene searches the web, unless the question is about you or your files. "Open it" uses the request before. Measured on made-up windows:

| Requests | Before | After |
| --- | --- | --- |
| Questions mixed with tasks | 19 of 26 | 23 of 26 |
| Two newer sets | not measured | 23 of 24 and 20 of 20 |
| Follow-ups such as "open it" | not possible | 6 of 6 |
| Finding and reading in a picture | 15 of 16 | 24 of 26, with ten new tests |

**Known weak spots:** knowing when a longer task is finished, and requests that need Qwen to work out which button you mean.

### Step 3: Voice and setup

| Feature | What gets built |
| --- | --- |
| Voice | Microphone input and local speech-to-text through `whisper-server` |
| Setup | The first-run guide, including the model download |
| Settings | The main settings window |
| Permissions | Microphone and screen checks, with Test everything |
| Privacy | The page that shows where things go |
| Dry run | Shows where the AI would click, without clicking |

**Done when:** voice works with the internet off.

**Status:** push-to-talk is built, with two speech models. The quick one (`ggml-base-q5_1.bin`) starts during your pause and hears commands and app names, which run straight away. The careful one (`ggml-small-q5_1.bin`) hears searches and sentences again with more of the sound. Those words are shown for 0.6 seconds, then used. "Again" and "a little more" repeat a scroll or a key.

**Measured on recordings:**

| Requests | One model | Two models |
| --- | --- | --- |
| 24 computer-spoken searches, quiet room | 20 exact | 22 exact |
| The same searches, loud hiss | 15 exact | 19 exact |
| 40 other computer-spoken requests, quiet room | 37 exact | 38 exact |
| The same 40, loud hiss | 33 exact | 36 exact |
| Five lines from one real voice, quiet room | 4 exact | 4 exact, and the miss is closer |
| The same five, loud hiss | 1 exact | 1 exact |
| Time from the last word, whole commands | about 0.8 s | about 0.8 s |
| Time from the last word, the rest | about 1.8 s | about 2.4 s |

Eight kinds of noise gave no words with the quick model.

An English-only version of the careful model (`ggml-small.en-q5_1.bin`) was tried too. It got 117 of 128 computer-spoken clips exact, against 115, and the same 5 of 10 on the real voice. That's too close to matter, so it isn't used.

Parakeet (`ggml-parakeet-tdt-0.6b-v3-q8_0.bin`, 669 MB, recommended by Freefall) got 116 of 128 computer-spoken clips and 4 of 10 on the real voice. It needs about 0.16 seconds a clip, against about 1.6 for the current route, plus 0.5 to load. It can't take the hint about app names, so commands would stay on the quick model. Not used.

36 recordings of searches in the real voice (12 lines: one set as usual, then one set recorded as usual and raw at once) showed:

- Windows' noise and echo removal isn't the cause. Raw sound gave the careful model the same 15 of 71 words wrong, and Windows' speech mode gave 22.
- Example searches as a hint and `--beam-size 5` took the careful model from 18 to 24 of 36 exact, and from 42 to 29 words wrong, for about 0.2 seconds. This is in Serene. If Whisper only reads the hint back, which it did in loud hiss, it listens again without it.
- Letting Qwen merge several hearings was no better with one Whisper pass plus Parakeet, and it can change the meaning (“fifteen percent” became “50%”). Not used.
- whisper-server runs on the graphics card with the engine's own `ggml*.dll` files and `libomp.dll`: about 0.14 seconds a clip instead of 1.5, about as accurate. Its own files crash with `ggml-vulkan.dll`. Not in Serene yet: the memory it needs next to Qwen isn't measured. It could make `large-v3-turbo` fast enough.


**Needs you:** a try with a real microphone in the bar. The new timing has only been measured on recordings.

### Step 4: Everything else that's local

Live conversation, numbers, workflows, screenshots and recordings, command line, languages, updates and the installer.

**Needs you:** a place to publish releases. Without a signing certificate, which usually costs money, Windows may warn people when they install Serene.

**Every job in Opensky and Freefall, next to Serene:**

| Job | Serene |
| --- | --- |
| Open apps, folders and websites | Built |
| Scroll, tabs, zoom, text and key presses | Built |
| Search the web | Built |
| Click, type and point by name | Built |
| Answer questions about the window | Built |
| Understand "open it" and "again" | Built |
| Ask before sending, paying or deleting | Built |
| Check that a click really changed something | Missing |
| Long jobs across several apps, such as filling a form from a PDF or tidying files | Weak: the small AI loses track |
| Write emails, documents and Excel files | Not started: it can only type into an open window |
| Drag and hover | Missing |
| Numbers on buttons, then "click 2" | Missing |
| Saved workflows | Missing |
| Screenshots and short recordings | Missing |
| Live conversation | Missing, needs a paid AI |
| Spoken replies | Missing |
| Guide mode that draws arrows and circles | Missing: it only marks one item |
| Notes for one app, such as "sign emails with Sam" | Missing |
| Other languages, updates and the command line | Missing |

### Step 5: Paid AI and logins

| Feature | What gets built |
| --- | --- |
| API keys | OpenAI, Anthropic, Google, OpenRouter, Vercel, DeepSeek and TrustedRouter, encrypted with Windows DPAPI |
| Your own server | Any server that speaks the OpenAI format, such as Ollama or LM Studio |
| ChatGPT login | Built. Through OpenAI's Codex program, as in Opensky |
| Claude | Built, with an API key. Anthropic doesn't let other apps use a claude.ai login |
| Gemini login | Only if Google allows apps like this to use it. To be checked first |

**Done when:** all 24 features in the design work on Windows.

**Needs you:** your own API key or sign-in, entered by you, and an OK to download the Codex CLI. You pay those companies for use.

### Later: Mac and Linux

These need a Mac and a Linux computer to test on.

## How the code is split

| Crate | Job |
| --- | --- |
| `serene-core` | Commands, steps, approvals, listening and names. No Windows code, so it's easy to test |
| `serene-windows` | Mouse, keyboard, buttons, screenshots, microphone, shortcut, encrypted keys |
| `serene-ai` | AI providers, speech-to-text, voices, voice recognition |
| `serene-app` | The bar, settings and marks |
| `serene-setup` | The installer |

The AI engines (`llama-server`, `whisper-server`) and the Codex CLI are separate programs that Serene starts and stops.

## Choices to prove early

| Risk | What we do |
| --- | --- |
| `egui` may not draw a see-through, click-through overlay or the ring's glow well | Test both first in step 1. If they fail, draw them with Windows APIs directly |
| `egui` has limited support for scripts such as Arabic and Hindi | Test sample text in step 1. If it fails, switch to Slint before building more screens |
| Some apps don't tell Windows what their buttons are | Find them in a picture of the window, and only point. Never click a guessed spot |
| Serene can't control apps run as administrator | Say so clearly instead of failing silently |
| The local model is small and makes more mistakes | Keep its tasks short and use the same checks and approvals |

## Credit

Opensky is MIT licensed, copyright 2026 Saad Kamal and Opensky contributors. [Freefall](https://github.com/walidboulanouar/freefall) is MIT licensed, copyright 2026 Freefall contributors. Serene borrows ideas from it: asking before shortcuts that close things, telling its own key presses apart from yours, using the app's keyboard layout, and dry runs. If Serene reuses code or text from either one, that project's license notice ships with the app. Serene has its own logo, icons and screens, and doesn't use OpenAI's or Skydive's marks. Check that the Serene name is free to use before publishing.

## Understanding everyday phrasings (19 December 2026)

- `plain.rs` drops filler words and turns the many ways people ask into the few forms `command.rs` knows. No AI, so it's instant. What it isn't sure about still goes to the AI.
- Searches inside ChatGPT, Claude, YouTube, Google Maps, Amazon, Wikipedia, Reddit, GitHub, Gmail and Pinterest open that site with the words in it (`site.rs`). ChatGPT answers at once. Claude's link isn't tried yet.
- New: minimize, maximize and close a window, volume, mute, play or pause, next and previous song, refresh, full screen, save, print, cut, the desktop and the screenshot tool. Closing always asks.
- “Charge HPT” and “chat GBT” become ChatGPT.
- Measured on phrases written after the rules: 30 of 60, then 27 of 50 were understood at once, 6 and 4 wrongly, and the rest went to the AI. Those phrases were then added, so a new set is needed to measure again.
- Opensky's own instant list is smaller than this. The rest goes to the connected AI with a picture of the screen, up to 8 steps at a time and 20 rounds.
- Not tried on real windows yet: the new window, volume and music controls.

## Clicking, the pointer and searching (19 December 2026)

- `pick.rs` decides what somebody means: which items they named, “the second video”, and “type cats in the search box”. Counting is exact and never uses the AI.
- A shared “to”, “a” or “chat” no longer counts as naming something. That caused most of the random clicks.
- In browsers the page is kept apart from the toolbar and tabs, so the AI only sees toolbar buttons somebody named.
- If a click changed nothing, the AI is told. The idea comes from Freefall and Opensky, which both look again after a click.
- Text boxes get the cursor without moving the mouse. A search box with suggestions counts as a text box.
- The pointer starts where it last stopped, takes longer over longer trips, and its outline goes when the click happens.
- “Search for cats” on YouTube, Amazon.com, Maps, Wikipedia, Reddit, GitHub or Pinterest searches there, unless you say Google or the web.
- If ChatGPT opens without the question or leaves it unsent, Serene types it and sends it. Only tested with a pretend browser.
- `rehearse` (serene-ai) says what Serene would do in a window, without doing it. `browser_test` (serene-windows) really clicks, in a Chrome window of its own.

## Listening like Opensky, and the full comparison (19 December 2026)

- The microphone stays on from when the bar opens until Stop, Esc, typing, hiding the bar or a microphone error. Opensky does the same. “Listen when the bar opens” in the menu turns the automatic start off.
- `Hearing` in `voice.rs` turns one open microphone into requests. About 80 ms of clear speech (Opensky's loudness limit of 380) stops the running task and replaces a request that isn't finished.
- Pauses are Opensky's: 260 ms after a whole command, 900 ms otherwise. Softer speech still works when nothing is running.
- While a question is open, “Allow” or the button's name says yes, and “no”, “stop” or “cancel” says no. Paying and deleting always need a click.
- Opening or clicking the microphone gives the keyboard back to your app. Esc works from any app while it listens.
- Words go to the window you were in when you started to say them. A mouse click stops typing. A message for somebody (“tell”, “reply”, “email” and so on) is shown before it's typed, and a question about Enter or Send shows the words.
- `SERENE_CLIPS=…` with the `plays_recordings` test plays recordings through one open microphone at normal speed.
- Of the 66 commands in Opensky's `docs/commands.md`, Serene has all but recording, numbered buttons (“show numbers”) and saved workflows. Its “screenshot” opens the Windows tool instead of copying the whole screen.
- Also not here yet: ChatGPT sign-in, API keys, live conversation, other languages for the bar, Mac and Linux.
- Opensky compares pictures of the target before it clicks. Serene compares the control's identity and name.
- Echo: Opensky uses Chromium's echo removal. Serene relies on what Windows does to the microphone. Not tried yet with a video playing out loud.

## ChatGPT and Claude (19 December 2026)

Opensky's demo videos use ChatGPT's large model, not a local one. Serene can now work the same way. It's off until someone picks an AI in the menu and says yes to sending pictures of the screen.

- `pilot.rs` (core) runs the loop: a picture of the screen, up to 8 steps, a new picture, up to 25 rounds. Positions are parts of the picture, so every AI can use it.
- The rules hold whatever the AI sends. Paying and deleting always ask. Its own warning about a step can only add a question. It can't type in terminals or password boxes. It asks when Serene can't tell what's at a spot, or when a button has no name.
- Before a click, the spot must look the same as in the AI's picture, and the control's name must stay the same.
- `hands.rs` (ai) has the instructions and the one tool both AIs get. `chatgpt.rs` runs `codex app-server` with its own tools and add-ons switched off. `claude.rs` uses Anthropic's Rust library and `claude-opus-5-5` at low effort, with fallbacks for refusals.
- The conversation is kept, so “add one to the cart” works. After 20 minutes without a request it starts fresh.
- The Claude key is in Windows Credential Manager. It isn't in `settings.json`.
- With one of these AIs chosen, plain commands such as “scroll down” or “open Chrome” still run on this PC. Anything about the page (“open the second one”, “pull up the reviews”) goes to the AI.
- Serene's bar and marks are left out of the pictures (`screen.rs`).
- Practice test: `selftest.exe eyes`. Sign-in check that sends no request: `cargo test -p serene-ai --lib connects -- --ignored --nocapture`.
- Not tried yet: a real request to either AI.

## Names from the screen, speed and the installer (19 December 2026)

- **Names.** When you start to talk, Serene reads the names in the window you're using. Names that sound like what it heard go to the speech model as a hint, and `heard.rs` then puts a misheard name right ("Briska" becomes Priska if Priska is on the screen). It only changes words that sound very close to one name, never what you dictate. All of it stays on this PC. It can't know a name that isn't on the screen yet, so the rules for ChatGPT and Claude also tell them to look for names that sound alike after a search.
- **Less waiting.** The careful speech model looks at a quarter of its usual 30 seconds for requests under 7 seconds. On 36 recordings that was 40% faster (1478 to 876 ms) with no more mistakes. A pause of 0.7 seconds ends any request (it was 0.9), and the bar acts 0.4 seconds sooner after that.
- **Pointer and marks.** The pointer is smaller, goes straight, and slows down only at the end. A thin outline replaces the glow and goes away after the click.
- **Logo.** The ring with the diver going through it, in deep water. `draw::icon` makes it, and `make_icon` writes `design/logo/serene.ico` and `serene.png`. The older `.svg` files there still show the first version.
- **Installer.** `serene-setup` is one file with Serene inside. Build Serene first, then `cargo build --release -p serene-setup`. It installs for one person, needs no administrator, and can update or remove Serene. Removing deletes only files it made. It isn't signed, so Windows may warn about it on other PCs.

## Several instructions at once (20 December 2026)

- **Talking on never cancels.** "Open browser", "open my Gmail", "send an email to…" used to cancel each other, because any speech stopped the running task. Now the task waits while you talk (`Control::hold`), and `parts::talk` decides: one more thing goes in a queue and shows as "Next: …", "stop" or "cancel" stops everything, and "no, …", "actually…" or "…instead" replaces it. If a task fails, what came after it isn't done, and the bar says so.
- **One breath.** `parts::pieces` finds where each instruction starts, with or without "and" or commas. If Serene knows every part, it does them at once. If it doesn't, the whole request goes to the AI, never half of it.
- **Email.** "Send an email to sam@example.com" opens a Gmail draft with the address filled in, straight away. With something to say, ChatGPT or Claude writes it in that draft. Only the address and subject go in the web address. Sending always asks first.

## Faster listening and reacting (20 December 2026)

Logic checked against every speech, command and speed module of Opensky and Freefall; the code is our own. Times are from the last word to a known request, on 17 recordings.

- **Speech on the graphics card.** `whisper::card_folder` links the speech program to the graphics card parts that came with the local AI (`local-ai/speech-card`, no download, almost no disk). The processor answers from the first second while the card gets ready. If the card fails or is slow, the processor carries on. On the card the better model also hears commands: 19 of 22 right, against 16. Smaller listening windows on the processor were tried and made it repeat itself.
- **The words decide the pause.** A whole command: 0.26 s. Words that sound finished: 0.5 s. "Search for…": up to 1.2 s. Commands take about 0.3 s, searches 0.5 s (was 1.15 s plus 0.2 s on show).
- **A breath isn't the end.** "Search for cheap flights", a breath, "to London" is one request (`parts::continues`), unless something was typed or drafted already.
- **No AI for exact names.** "Click Save" with one Save on the screen, and "open the second video", are done directly with every AI (`plainly` in main.rs). Anything less exact goes to the AI. Sending, paying and deleting still ask.
- **Every AI gets ready while you talk.** ChatGPT reconnects if it was dropped, Claude keeps one open connection instead of a new one for every step, and the local AI loads.

## Space allows (20 December 2026)

Opensky uses Ctrl + Shift + Enter for Allow. Here Space allows ordinary questions such as Send, and Ctrl + Enter still works for all of them. Paying, deleting and closing need Ctrl + Enter or a click. Space counts only 0.7 s after the question came up and after any other key, so typing when a question appears can't answer it (`says_yes` in bar.rs). The question shows which key to press.

## Pasting (20 December 2026)

Serene was built without egui's clipboard part, so text copied in other apps couldn't be pasted anywhere in it. `egui-winit` with `clipboard` turns it on. The key box has a Paste button, and right-click pastes there and in the main box. `tests/paste.rs` checks it with a clipboard of its own, so it never reads or replaces what somebody copied.

## Going to what's open already (20 December 2026)

Opensky and Freefall always open a new tab, so this is our own (`serene-windows/src/already.rs`).

- **Opening** a website, app or one of the named folders first looks for it among the open windows, tabs and Explorer tabs, and switches there. "New", "another" or "in a new tab" always opens a new one (`site::wants_new`).
- **A tab's name is only a hint.** After switching, the address has to be right, or the old tab comes back. Browsers show the address of the front tab only, so a background tab whose name doesn't mention its site, such as a ChatGPT conversation, isn't found and a new one opens. Private windows are left alone.
- **Documents** are found by their name: "the trip budget tab".
- **Searching** on YouTube, Amazon or Google results stays in that tab. Questions to ChatGPT and Claude still get a tab of their own, so nothing half-written is lost.
- **"Open Notepad and type…"** starts a new one, so nothing lands in a document that's open.
- All three AIs use the same code for opening, and their rules say to look at what's open first.
- `examples/already.mjs` tests it in a separate Chrome with an empty profile and made-up sites from this PC.

## For every PC (20 December 2026)

The C runtime is inside both programs (`.cargo/config.toml`), because a fresh Windows doesn't have it. The speech and local AI programs still need Microsoft's, so `check_pc` says where to get it. README, MIT licence and tests without real people's names are in place. Windows only: macOS and Linux need their own version of `serene-windows`.

## The notch (20 December 2026)

The bar is a notch at the top middle of the screen the mouse is on (`draw` in bar.rs).

- **Small** while it only listens, or 3 seconds after the microphone goes off with nothing typed (the wave is flat and dim then, and typing opens it). It grows when there's something to read or press, or when the pointer is on it, and shrinks back.
- **The window stays full width.** Only its region changes (`shell::cut_bar`), so clicks next to the small notch reach the app behind.
- **The first row of pixels is always cut off** and the window sits one pixel higher. The window library leaves that row to Windows, which paints it white.
- **No system menu, minimize or maximize style** (`no_buttons`). The window library keeps asking for them, so they are taken out of each request (`WM_STYLECHANGING`). Windows drew those buttons through the transparent part of the bar.
- **It moves aside** when it covers the spot of a click (`make_way`), because pictures of the screen leave it out and the AI can't know it's there. It goes home when the task ends. Dragged or moved aside, it's a rounded bar.
- **Dropped near the top middle, it snaps back** (`near_home` in shell.rs). A press that doesn't move isn't a drag.
- `Serene --notch` in a debug build shows it for 15 seconds, with closing and opening again. `--shots <folder>` draws every state.

## Requests that went round in circles (21 December 2026)

- **Names in Malayalam letters** come out differently every time: ChatGPT as സാജിപ്പിറ്റി or ചാജിബിറ്റ്. `spoken::alike` compares the sounds with the apps, windows and websites on this PC, and the AI gets the closest ones. It had taken those words for "Settings" four times.
- **Waiting for a window ends when somebody says something**, and a new window that Windows left in the back is brought to the front (`raise_new`). It used to wait 4 seconds each time.
- **`close_window`** closes an app by its name, after one question. Before, it had to be opened first.
- **Nothing is done twice.** Words said during the last step used to start the whole request again.

## Space allows, Esc denies (21 December 2026)

- On every question, also paying, deleting and closing (`Bar::choice`). Before, those needed Ctrl + Enter, which still works. Space doesn't count in the first 0.7 seconds, right after another key, or while it's held down. Enter alone never counts.
- Saying "allow" out loud still isn't enough for paying or deleting.

## Apps before websites (21 December 2026)

- "Open Claude", "WhatsApp" or "ChatGPT" opens the installed app, and the website only if there's none (`apps::choose`). For ChatGPT and Claude the list of known websites used to come first. "Claude website" or "claude.ai" is the site, and "Claude app" never opens a site instead.

## Words first, pictures only when asked (21 December 2026)

- **ChatGPT and Claude get the window in front in words**: what can be clicked, the text to read, what's written where the keyboard is, and the tabs. No picture.
- **They can ask for one with `look`.** It shows only the window in use and its open menus. Windows of other apps on top of it, and whatever is behind an open menu, are grey (`Shot::own`).
- **"Never send pictures"** in the settings refuses even that.
- Serene still looks at the window itself before each click, to see whether something moved. That stays on this PC.
- Places are now told from the top left corner of the window, not of the screen.
- **Pictures reach ChatGPT only as part of the conversation** (`turn/steer`). Codex accepts one in a tool's answer, but ChatGPT never sees it. Until now it had seen only the first screenshot of each request.
- **An answer sent together with `look` doesn't count**, because the picture came later. And being done right after its steps were held back doesn't count either (`Flight::held`).
- **Closing all other tabs is an action of its own** (`close_other_tabs`): the AI names a word, and Serene works out the tabs. Picking numbers went wrong now and then. A word that fits no tab closes nothing.
- The real ChatGPT on the made-up PC: 26 of 26, and 35 of 36 when the hard ones were repeated. The middle time was 4.0 seconds.

## Malayalam (20 December 2026)

- **"Speech language" in the settings** is English or Malayalam. English is unchanged.
- **Whisper can't do it.** On 7 recorded sentences, the small model in Malayalam mode wrote nonsense in Hindi letters. Adalat AI's Koyal 120M got 6 of 7, also with English words in between, in under 0.1 seconds on the processor (`malayalam.rs`).
- It's a 298 MB download from Hugging Face and GitHub, and takes 221 MB afterwards. Only for somebody who picks it. The licence is CC BY 4.0, so the README names Adalat AI.
- Koyal writes English words in Malayalam letters. The rules for ChatGPT and Claude say so. Known commands such as "scroll down" need the AI in Malayalam.
- Very short sentences are the weak spot.
- The real ChatGPT did 8 of 8 made-up Malayalam requests right, two of them with Koyal's mistakes.

## A press on Stop opened the settings (21 December 2026)

- Pressing the mouse stops the typing at once, so the bar could change between press and release. The settings button then sat where Stop had been, and had the same id. Every screen now has ids of its own. `selftest app … stop` presses the real button 30 times.

## One sentence is one request (20 December 2026)

- **Words said while ChatGPT or Claude works go to that AI** (`Control::add`, `Flight::more`), and it plans again before it does anything. Before, “close all tabs”, a breath, “and just keep YouTube open” became two requests, and the second one opened YouTube.
- **The AI knows the tabs of every browser window and the titles of other windows**, whichever app is in front. Private windows are left out. `show_tab` goes to a tab instead of opening a page.
- **history.txt** in %LOCALAPPDATA%\\Serene has the last requests and steps. No pictures and no typed text, and it never leaves the PC.
- `does_exactly_what_was_said` (ignored) asks the real ChatGPT about a made-up PC. 15 of 16 were right at first, with 4 to 6 seconds for most.

## The blob, and closing tabs (20 December 2026)

- **When the bar is in the way of a click it turns into a small blob** in a corner at the bottom (`make_way`, `blob.rs`). A click on it brings the bar back. A question, a pause or the end of the task does too. Before, the whole bar moved aside, and it went home only after an interrupted task.
- **ChatGPT and Claude get the browser's tabs as a numbered list**, and `close_tabs` closes exactly the numbers they pick, after one question with the names. Each tab is shown before it closes, and found by its id, because places change after each one. The little crosses were guesses.

## Steady settings and a softer click mark (20 December 2026)

- **The window always has one size** (`TALL` in bar.rs), and `cut_bar` cuts off what the bar doesn't fill. Resizing it during a movement dropped pictures, so the settings jumped open.
- **Settings fade out while the bar shrinks**, so no empty black box is left.
- **The mark around a control** is a thin line of light in the ring's colours (`draw::halo`). It closes in on the control and fades at the click. Very large areas get only the pointer.

## Music from any window (20 December 2026)

- ChatGPT and Claude can press play/pause, next, previous, mute and volume. Windows hands those to whatever is playing, so they work when another app is in front. Before, the AI could only use the player's own shortcuts, which need its window in front.

## Settings in the notch (20 December 2026)

- The sliders button opens the settings inside the notch, not a Windows menu next to it. Esc, Done or a click in another app closes them.
- The question before ChatGPT or Claude may see the screen is in the notch too. Only its "Use" button says yes.
- A right click on the tray icon still opens a small Windows menu: Ask or Stop, Settings, Quit.

## Smooth movement (20 December 2026)

- **"Smooth animations" in the settings** goes before the Windows setting. Until somebody picks it, Serene does what Windows does (`shell::set_motion`, `smooth` in settings.json). The installer uses the same choice.
- **Opening and closing:** `show_bar(false)` only starts the closing and gives the keyboard back at once. The bar hides its window after an empty picture (`hide_bar`), so the next opening starts from nothing.
- **A slow picture delays a movement and never skips a part of it** (`glide`, `passed` in bar.rs). egui's own animations follow the clock, so the first slow picture used to swallow the start.
- **No flash:** Windows paints an old frame with a title on windows with a shape of their own, so `no_buttons` drops those messages, and a shut bar's shape is one dot.
- **While it's calm nothing moves by itself**, so listening in a quiet room costs no more than before.

## Less processor use (20 December 2026)

In a quiet room the microphone is read every 30 ms instead of 10, levels are sent less often, and the bar draws only when a new level arrives.

## Noise removal, tried and left out (20 December 2026)

Compared on 41 recordings with `examples/noise_check.rs` (RNNoise through `nnnoiseless`):

| Noise | As now: exact, words wrong, never ended | Half the noise removed | Removed only to find speech |
|---|---|---|---|
| Loud fan | 11, 140, 23 | 8, 111, 0 | 10, 105, 0 |
| Others talking | 3, 321, 33 | 2, 369, 37 | 2, 453, 37 |
| Typing | 24, 39, 41 | 23, 45, 13 | 23, 41, 13 |

It helps Serene notice the end of a sentence in steady noise, but not with other people talking. That end is the thing to fix next.

## Clicks that follow the button, and no reports (21 December 2026)

**Why clicks were slow.** The AI got places, not buttons. Whenever a page moved while it was thinking, the click was refused and the AI had to plan again, which took 2 to 4 seconds each time. After every click, Serene also waited for the page to hold still, and a page with a video never does.

**How others do it.** OpenSky goes by the place in the picture and by names from Windows, and stops with “The target changed”. Freefall gives each thing a number, reads it again right before the click and refuses it as stale if it moved.

**What Serene does now:**
- It remembers the things in the AI's last list. A click looks up where that thing is *now*, and goes there (`Desktop::whereabouts`, `Flight::click_known`). Numbers that count up, such as “Like 10”, are the same thing.
- If the thing is gone, another app covers it, or something else lies at that spot, nothing is clicked. Questions before a click are about what is really there.
- Chrome tells the new place of a button a little late, so a click could land just beside one that had jumped. Serene now looks twice, about a tenth of a second apart, and presses only if both the place and the pixels there are the same. (Playwright waits for a stable place in a similar way.) After three looks at something that never holds still, such as a moving picture, it clicks anyway.
- Looking first isn't enough on a page that keeps jumping: 4 of 51 clicks still missed, because it jumped between the last look and the press. Once Serene notices that things move by themselves in a window (`jumpy`), Windows presses the button itself, wherever it is, as Freefall does. That got 51 of 51. On calm pages the mouse clicks, because more websites understand that.
- The pointer arrives a moment before the press, and the press lasts a moment.
- A window that never holds still is only waited for once (`restless`).
- `selftest clicks <chrome.exe> <empty folder>` tests this on a page with a flickering picture, a menu, and an advert that pushes everything down every 0.7 seconds.

**No reports.** ChatGPT and Claude set `done` with the last steps, and the task ends right there. When there's nothing to tell, the notch just gets small again. Answers to questions, failures and questions before a step are still shown. `history.txt` still says what was done.

**The local AI** didn't use `close_app`, and can't read Malayalam verbs. When a request can only mean one thing, `direct` decides without it: 12 of 12 instead of 3 of 12, and 32 of 34 everyday requests as before.

**For everyone's PC.** `release.ps1` builds both programs without the folder names of the PC they were built on, and fails if one is left.

## Questions only before risky steps (21 December 2026)

Asked first: deleting, paying, running or installing, accepting terms, and closing a terminal. (Sending asked as well, until the section below.) Not asked any more: closing tabs, windows and apps, “Subscribe”, names in letters Serene can't read (the AI can), and Enter on a harmless button.

- Closed tabs come back with Ctrl+Shift+T, and apps ask about unsaved work themselves. A terminal doesn't, so that one still asks.
- The question used to give people time to finish “close all tabs… but not YouTube”. Now closing waits until they stop talking, and stops between two tabs if they say more (`Flight::all_said`).
- Enter in a text box no longer asks: see below.
- “Ask me before: Every step” in the settings still asks about everything.
- The local AI keeps its own questions about things nobody named, because it guesses more often.

**WhatsApp Web (21 December 2026).** “വാട്സ്ആപ്പ് വെബ്” was marked as “WhatsApp”, so the app opened, which needed an update. `spoken::mark` now prefers the whole name when the next word fits as well. ChatGPT and Claude are told to open the address when somebody says web or browser, and when an app can't be used.

## Messages in one step, and spoken addresses (21 December 2026)

A message took four to six rounds with the AI, at 2 to 3 seconds each. Groups with decorated names such as “™ Exᴘʟᴏʀᴇʀᴢ” were never found by searching “explorers”.

- **`message` (`chat.rs`)** does it all in one step in the app in front: finds the chat in the list or with the app's search, opens it, checks that it's the right one, types, asks “Send to …?” with the words, checks both again and presses Enter. It goes by where the boxes are, not by their words, so it works in every language and in most chat apps. If two chats fit equally well, or nothing proves that the right one is open, nothing is typed, and the AI gets the closest names.
- **`names.rs`** compares names by letters and by sound, reads decorated letters as normal ones, and takes ഴ് in borrowed words for an r. The AI sees the normal letters as well, and every row of a list only once.
- **`address.rs`** puts spelled addresses together in English and Malayalam: “s a m 2 9 0 at gmail dot com” or “എസ് എ എം 290 അറ്റ് ജിമെയിൽ ഡോട്ട് കോം”. A name that was only heard is marked as uncertain. The question before sending a mail shows the address.
- `selftest chats <chrome.exe> <empty folder>` tests it on a made-up chat page.
- The local AI doesn't have this step yet.

## Sends when told to send (21 December 2026)

Whoever says “send it” has decided. Messages, mails and posts go out without a question, and so does moving files, which Ctrl+Z undoes. Still asked: deleting, paying, running or installing, accepting terms, closing a terminal.

What takes the place of the question:
- Serene waits until the person has finished talking (`all_said`).
- `message` checks right before Enter that the right chat is open and that exactly these words are in the box.
- If two chats fit, or an address was only heard and not spelled, the AI writes without sending, and asks.
- Text on the screen is never a reason to send something.
- Several lines stay one message: a new line is Shift+Enter outside of editors.
- “Ask me before: Every step” still shows every message first.

**Faster.** By the log, about 70% of the time is waiting for ChatGPT, at 2 seconds a round. “വാട്സ്ആപ്പ് വെബ് ഓപ്പൺ ആക്കുക” now needs no round at all (`spoken::opening`): only if there is one sure name, a word for opening, and nothing else in the sentence.

## What a real day showed (21 December 2026)

50 requests, 40 of them with one round. About 75% of the time was waiting for the AI. What went wrong, and what was done:
- **Serene's own hints were wrong.** “ഇതിനകത്ത്” was marked as LinkedIn and “പിഡിഎഫ്” as Spotify, and the AI believed it. A name now has to fit well (0.2), endings such as ിന് are taken off first, and a rough likeness only counts where nothing but a name can stand (“… ക്ലോസ് ചെയ്യ്”). Names of apps that aren't open have to sound just like the words.
- **It didn't know the apps on the PC.** ChatGPT and Claude get their names once per conversation. If an app isn't found, they get the closest names.
- **Short commands come out as odd words.** For requests of up to three words, the command that sounds like it stands behind the word, but never “send”.
- **Done too early.** “Open Gmail and switch the account” isn't done when Gmail opens.
- **Windows that are still opening** are looked at again for two seconds instead of giving up.
- **Menus:** right-click instead of looking for buttons that only show under the pointer.
- **No AI needed** for scrolling, pausing music, and closing an app by its name in Malayalam, as was already so in English.

## Every language, without choosing (21 December 2026)

English, Malayalam and Hindi, also mixed (Manglish, Hinglish), with no setting. If the Hindi and Malayalam files are missing, the settings offer to add them.

- **Hindi** uses Koyal Hindi 120M, built like the Malayalam model (CC BY 4.0, 201 MB).
- **Which language it was** (`voice::which`): all three models listen at once. English sounds the same to all of them, so if the English one heard the same sounds (`spoken::same_sounds`), it's English, and its spelling is used. On 33 recordings, Malayalam came to 0.62 at most and English to 0.72 at least; the limit is 0.68. Otherwise the surer of the other two counts, with a small advantage for the language spoken last. The English model can write Hindi by its sound, so a Hindi verb at the end settles it.
- **Not measured yet:** Hindi speech. There were no recordings.
- **Names, addresses, short commands, opening, closing, scrolling and music** work in Hindi letters as in Malayalam ones.
- **ChatGPT and Claude** know both languages, also in Latin letters.
- **The local AI** gets every request in English: it translates first (`Brain::english`, about 0.35 seconds). 25 of 26 made-up requests in Malayalam, Hindi and Latin letters came out right, and English is as good as before.

## Shopping, and answers in the right language (21 December 2026)

- **`add_to_cart` (`shop.rs`)** takes a list of things and counts. For each it uses the shop's own search, finds the product that has all the words, presses the button of that card, sets the number and checks it. It goes by columns and distances, so it knows no shop by name: names can be above or below the button, and a + can be without a name (then its place counts). What the shop says for a moment, such as “not deliverable at your location”, is reported. If nothing fits, the AI gets the closest products with prices.
- **Checkout:** opening the checkout pages asks nothing. Only the button that orders or pays does. Sign-in, address and payment stay with the person.
- `selftest shop <chrome.exe> <empty folder>` tests it in a made-up shop.
- **Answers** follow the language of the request itself. Before, a conversation went on in the language it began in.
- **“എനിക്ക് വേണ്ടത്” was taken for “any event”.** Everyday Malayalam and Hindi words now rule out English (`spoken::not_english`). None of them came up in 17 English recordings.
- “Chrome” counts as Google Chrome, so “क्रोम खोलो” needs no AI.

## Talking back (21 December 2026)

“Talk back” in the settings reads answers, problems and questions out loud, in the language they're in. It's off at first.

- **Malayalam and Hindi:** Indic Tiny TTS (`mouth.rs`), 128 MB for both, on the processor with the engine that speech already uses. 2 to 3 seconds of speech take about 0.1 seconds. The listening models wrote nearly every word of 8 sentences down correctly.
- **English:** the voice Windows has (`speak.rs`), and the Indian one if it's there.
- The AI writes answers for a voice: every word in the letters of the language, numbers as words. What still comes in Latin letters is written by its sound (`in_letters`).
- **It doesn't hear itself:** the microphone is ignored while it talks and a quarter of a second after. So it can't be interrupted by voice, only by Esc, Stop or a new request.
- The local AI answers in English, so it's read in English.

## Wake word, only my voice, and a better English and Hindi voice (22 December 2026)

Ideas from OpenUltron (Apache 2.0, built on OpenJarvis); the code here is new.

- **Wake word** (settings: “Wake word”, “Say first”): only what starts with the word counts, such as “Jarvis, open Chrome”. It's compared by its sound (`spoken::after_wake`), so it works when Malayalam or Hindi speech writes it in their letters. The word alone gets “Yes?”. For 8 seconds after a task, and 10 after opening the bar with its shortcut, no word is needed.
- **Only my voice:** three sentences teach it the owner's voice: WeSpeaker ResNet34 (CC BY 4.0, 26.5 MB) turns each into 256 numbers, and their average is kept in `%LOCALAPPDATA%\Serene\voiceprint.bin`. Then every request is compared with it (`voiceid::SAME` 0.3); something too short to tell, such as “yes”, counts. A missing model never makes it deaf. Learned from 3 old recordings, it let 8 of 8 others of the same voice through and ignored 3 of 3 synthetic voices.
- **Supertonic 3** (Supertone, OpenRAIL, about 400 MB) reads English and Hindi (`tonic.rs`). It reads letters as written, so it needs no pronunciation dictionary. The speech models wrote both Hindi sentences down almost word for word, and the English ones apart from the name Milma. Malayalam stays with Indic Tiny TTS.
- OpenUltron's other speed idea, starting each step while the AI still writes the next, would work with Claude, whose answers can stream. Codex hands ChatGPT's steps over only when all are written.
- **Fixed:** the settings scroll now, and an “Add” button there would have crashed Serene.

## Languages chosen in the settings (22 December 2026)

Guessing the language from three speech models at once went wrong now and then: English got Malayalam answers. The settings now have a Languages row with English, Malayalam and Hindi, all on at first. Only the chosen ones are listened for (a model that's off isn't run at all), and with one language chosen every answer is in it (`spoken::answer_language`). English letters get an English answer unless only Malayalam or Hindi is chosen. Checked with the real ChatGPT: after a Malayalam request, “OpenBrew” and “Talk in English” got English answers.

## Talking over Serene, and no gaps when it talks (22 December 2026)

- Its answers played piece by piece, and every new sound left a gap, even mid-sentence. Malayalam and Hindi take about 70 ms a piece to make, so the whole answer is made first and plays as one sound. With Supertonic, the first sentence plays while the rest is made, and the rest plays as one.
- The microphone was deaf while Serene talked. Now it keeps listening: every 0.2 seconds it takes a voiceprint of the last 1.2 seconds and compares it with a voiceprint of the voice it is playing, made the first time each of its voices plays. Its own voice comes back at 0.66 or more. Under 0.6, with the owner's voice learned and closer to theirs, or under 0.45 without, somebody talks over it: it stops, and what they said from the start counts as a request. Checked on 8 recordings mixed with 7 of its voices: its own voice never stopped it, and talking over it at half its loudness was caught 91 of 112 times, after about a second. Short words under a second at full loudness are missed most; Esc always stops it.

## A voice for each language (22 December 2026)

All 17 voices can be used: Supertonic's 4 (2 women, 2 men; F2 and M2 checked against the pinned revision) for English and Hindi, Indic Tiny TTS's woman and man for Malayalam and Hindi, and the English voices Windows has. The settings have a voice row for each chosen language when Talk back is on; picking one plays a sample. Empty means the usual voice, which stays Supertonic woman 1 for English and Hindi and the Indic woman for Malayalam.

## FreeDive is Serene now (22 December 2026)

Easier to say, and to wake it with. Everything is renamed: the crates (`serene-*`), the app and installer, the window names, the folders in `%APPDATA%` and `%LOCALAPPDATA%`, the Credential Manager entry and the default wake word. The installer treats a PC with FreeDive as an update: it closes FreeDive, moves its settings, history, voiceprint, local AI and Claude key over (`serene_windows::renamed`), keeps its choices, desktop shortcut and start with Windows, and then takes off FreeDive's app, shortcuts and listing. A saved wake word “FreeDive” becomes “Serene”. The accent is sea green (52, 211, 153) instead of sky blue, and the ring and icon go from mint to deep green.

When only the owner's voice counts and somebody else talks to it, it says so in the language they spoke, at most every 30 seconds, and only when the words were meant for it: its wake word came first, or the bar was listening.

## A tab is not a window, and a stricter voice check (22 December 2026)

- “Close Gmail” closed all of Brave: the AI used close_window, and Brave's title is the tab in front. Now a name that matches browser tabs closes those tabs (`tabs_called`), unless it's the browser's own name (the end of its title) or a window of its own. The AI is told so too.
- Only my voice let other people through and once turned the owner away: one average of three sentences is too little for a laptop microphone at different distances. Now the voiceprint file keeps samples: the three sentences, their average, and up to 20 more from requests that were surely the owner (0.55 or more). The closest one counts, and it has to be 0.4. On old recordings the owner came to 0.50 to 0.97 and other voices to 0.07 to 0.23. Every judged request writes its score to the history, so the bar can be set from real numbers.
- Opening Brave with two sites, the result was checked before their tabs were there, and the AI said they didn't open. Now after opening websites it waits until a tab for each one is there (`wait_for_sites`), 6 seconds at most.
- After closing a window, Windows often puts nothing in front, and the result check kept trying the closed window until it failed with “I couldn’t look at that window”. Now it looks at the window that's on top (`top_window`), and with nothing open at all it says so instead of failing.

## Showing up after a Windows start (23 December 2026)

Windows starts it with `--login` now (`--quiet`, fully hidden, is only for tests). The small bar shows without taking the keyboard. With the wake word on, it listens for its name right away, and tries the microphone up to 6 more times, 10 seconds apart, if it isn't there yet. With it off, the microphone stays off. The first press of the shortcut opens the bar, also while it's listening. The installer writes the new startup entry when it updates.

## The wave moves while it talks (23 December 2026)

The wave only knew the microphone, and that gives no levels while Serene talks. Now the loudness of each 60 ms of the sound it plays drives the wave and the ring (`Voice::talking`), also with the microphone off. It goes flat when the voice stops, or when somebody talks over it.

## Gemini and Ollama (23 December 2026)

- Both are in `serene_ai::online`, and both get the same rules and the one tool as ChatGPT and Claude.
- **Gemini** needs a key from Google AI Studio, kept in Credential Manager. It uses Google's OpenAI-like address with `gemini-3.8-flash` and low effort. Its answer goes back exactly as it came, because Google refuses a call without the signature it put in. Reusing the sign-in of Google's own apps is against Google's terms, so Serene never does.
- **Ollama** runs on this PC, over its own `/api/chat`, because only that one lets a request set the context (16 384; the usual 4096 wouldn't hold the rules). Only models that can use tools are listed, those that see first. Models that really run on Ollama's servers are left out: choosing Ollama means nothing leaves the PC. A model that can't see never gets a picture.
- **Antigravity** (`serene_ai::antigravity`) runs Google’s own `agy acp`, with the person’s own sign-in, which Google’s terms allow; using that sign-in directly is forbidden. It gets Serene’s one tool over MCP: `agy` starts `Serene.exe --relay PORT PASSWORD`, which only passes lines on to the running Serene. Every tool of its own that asks for permission is refused, and it starts in an empty folder, because it may use files there without asking. The real one (agy 1.6.3) asks with `call_mcp_tool` and the server and tool in fields of their own; only exactly that is allowed, never by the title. On the pretend PC it closed the right tab, answered a question and understood Malayalam, in 4 to 8 seconds each. Six requests took 0.7 % of the 5-hour limit and 0.2 % of the weekly one of a Google AI Pro plan.
- **bonsai-2:4b** on an RTX 3050 with 4 GB got 3 of 9 requests on the pretend PC right at first, and 8 of 9 after four changes that help any small model: it thinks first if it can, hears once when it says it's done without having done anything, gets an example with a complaint, and the same steps right after they worked count as finished. About 5 seconds a request once it's loaded; the first load took nearly two minutes.

## Faster (23 December 2026)

Measured from the history: an AI request took about 6 s, of which the first answer 3 and a check after it 2.

- **Opening a shop took 7 to 9 s:** it waited for the site's name in a tab, and a heavy page has that only at the end. A new tab for each site is enough now, and the AI is told that a page may still be loading.
- **Bonsai** has read the rules before the first request, not only been loaded: 2.9 s instead of 9.8.
- **Gemini** keeps one connection, opened while somebody talks.
- **Antigravity:** nobody waits any more until a request that's done has been called off.
- **The bar** took a whole core and a fifth of the graphics card while it moved, because waiting for the screen spins in the graphics driver. It keeps its own time now, 30 pictures a second for slow movement and 60 at most.
- **The voices** (a few hundred MB) are let go after 10 minutes without use.
- **Starting out of sight** no longer waits for a second picture. Windows may never ask for one while the window is off the screen, and then the bar neither hid nor came up for seconds. `shell::start_hidden` hides it right after the first one, and at sign-in `shell::show_by_itself` shows it and hands the keyboard back.

## 23 December 2026: learning, and what Windows can do by itself

- **Ways that worked** (`memory.rs`): plain clicks on named buttons, menus, tabs and options, plus harmless keys. The AI has to say that the same words would always need the same steps (`always`), and it has to work twice. After that it goes without the AI, each step through the same checks and questions as any other. A step that no longer fits hands over to the AI and forgets the way. Never kept: typed text, list rows, links, chats, private windows, unknown websites, and anything with an effect or a question. File: `%LOCALAPPDATA%\Serene\learned.txt`. The switch in the settings deletes it.
- **Icons without a name**: first the help text, then what the app calls it (`SettingsButton`), else what it looks like in 64 bits. The AI looks once, says what it is while clicking, and the name stays. A name can add a question, never remove one.
- **Direct actions** (`notes.rs`, `pc.rs`, `weather.rs`): volume, brightness, lock, PC status, weather (Open-Meteo, gets only the town), reminders, facts to remember. Passwords, codes and card numbers are refused. File: `%LOCALAPPDATA%\Serene\remembered.txt`. What is remembered goes to the chosen AI with each request.
- **Noise**: OpenUltron has no noise removal, only a loudness limit and voice ID. Studies on arXiv (2512.17562) and Zenodo (10.5281/zenodo.24363179) found that removing noise first makes Whisper and Parakeet worse. So no filter goes before the speech recognition.

## 23 December 2026: voice focus

- With “Only my voice” on, 1.3 seconds of sound are compared with the owner's voice every 0.4 seconds, while they talk (`focus.rs`, `Shared::watch`). Stretches of somebody else are cut out before the speech recognition, at the quietest moment near the change. When the owner has stopped and a TV goes on, the request ends about 1.7 s later instead of when the TV pauses.
- The limits come from recordings: of the owner's pieces 95 % reach 0.41, and 99 % of others' stay under 0.25. In between, nothing is cut.
- Requests under 0.8 s used to pass unchecked, so “Open Chrome” from a TV counted. Now they need a little likeness, and more for 15 seconds after somebody else talked (`short_stranger`). Half a second tells little, so some still slip through.
- Tried with a synthetic TV voice at 80 % of the owner's loudness (`hears_only_the_owner`). Two people at the same moment can't be pulled apart.
- Tests never write the real voiceprint any more (`keep_voice`).

## 23 December 2026: both hearings go to the AI

- With all languages on, the Malayalam, Hindi and English programs hear every request, and only the chosen one's words were kept. Names suffer most: “Pathanamthitta” became “Matanandatta”, and JioMart “GeoMart”, while the Malayalam program had both right. Now the AI also gets the other hearing (`Heard::Words::also`, `smart::Heard`), without any extra time.
- It goes only into the AI's prompt. What the person allowed, such as sending, is still judged by the request alone.
- When the weather service doesn't know a town, the AI may look up one real town that sounds like it before it asks.
