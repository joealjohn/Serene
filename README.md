<div align="center">

# Serene

**A voice assistant that uses your Windows PC for you.**

Say or type what you want, in English, Malayalam or Hindi.<br>
Serene opens, clicks, writes, searches and answers, in the apps you already have.

![Rust](https://img.shields.io/badge/Rust-2021-34d399)
![Windows 10 and 11](https://img.shields.io/badge/Windows-10%20%7C%2011-34d399)
![Licence: MIT](https://img.shields.io/badge/licence-MIT-34d399)

![Serene listening, answering in Malayalam and asking before it clicks Install, next to its settings](docs/serene.png)

</div>

## Contents

- [What it does](#what-it-does)
- [Using it](#using-it)
- [AI modes](#ai-modes)
- [Voice and languages](#voice-and-languages)
- [What it asks first](#what-it-asks-first)
- [Privacy](#privacy)
- [Settings](#settings)
- [Install](#install)
- [How it works](#how-it-works)
- [Tests and measurements](#tests-and-measurements)
- [What doesn't work well yet](#what-doesnt-work-well-yet)
- [Thanks](#thanks)

## What it does

| | You say, for example |
| --- | --- |
| **Apps and windows** | “Open calculator” · “Close every tab but YouTube” · “Scroll down” |
| **Searching** | “Search YouTube for guitar lessons” · “How much is the purple camera?” |
| **Messages and email** | “Tell Maya on WhatsApp that I'll be late” |
| **Shopping** | “Add two of these to the cart” |
| **The PC itself** | “Set the volume to 40” · “Make the screen darker” · “Lock my computer” |
| **Weather and reminders** | “Will it rain in London tomorrow?” · “Remind me in 20 minutes to check the oven” |
| **Remembering** | “Remember that I park on level 3” |

Some of these need one of the smarter AI modes. [The table below](#ai-modes) shows which.

Serene also **learns**: harmless clicks that worked twice for the same words are done without the AI from then on.

## Using it

Press **Ctrl + Space**. The bar comes down from the top of the screen, and you can talk or type.

| | |
| :---: | :---: |
| ![The bar, ready](docs/screens/ready.png)<br>**Ready.** Type, or press the microphone | ![The bar while somebody talks](docs/screens/listening.png)<br>**Listening.** Your words show up as you talk |
| ![The bar while it works](docs/screens/working.png)<br>**Working.** What it does now, and what comes next | ![An answer in the bar](docs/screens/answer-english.png)<br>**Answering.** In the bar, and out loud if you like |
| ![The bar, paused](docs/screens/paused.png)<br>**Paused.** It waits as soon as you type something yourself | ![The bar, small](docs/screens/resting.png)<br>**Resting.** Small and out of the way |

**Esc** or the Stop button ends whatever it's doing. You can also talk over it while it speaks.

<details>
<summary><b>Commands that work without an AI</b></summary>
<br>

Type “help” to see these in the bar. With one of the smarter AI modes, clicking and pointing at things you name go to that AI.

![A list of example commands](docs/screens/examples.png)

</details>

## AI modes

Simple commands never need an AI. For everything else, you choose one of six in the settings, and can switch at any time. Serene never switches from an AI on your PC to one in the cloud by itself.

| Mode | Where it runs | What you need | Cost |
| --- | --- | --- | --- |
| [On this PC](#on-this-pc) | Your PC | 8 GB of memory, 2.2 GB download | Free |
| [ChatGPT](#chatgpt) | OpenAI | Codex app, signed in with ChatGPT | Counts towards your plan |
| [Claude](#claude) | Anthropic | An Anthropic API key | Per request |
| [Gemini](#gemini) | Google | A Google AI Studio key | Free or paid key |
| [Ollama](#ollama) | Your PC | Ollama, and a model that can use tools | Free |
| [Antigravity](#antigravity) | Google | Google's Antigravity CLI, signed in | Counts towards your plan |

| | On this PC | The other five |
| --- | :---: | :---: |
| Apps, tabs, typing, searching | ✓ | ✓ |
| Clicking and answering about the screen | ✓ | ✓ |
| Messages in one step, shopping carts | – | ✓ |
| Volume, brightness, weather, reminders | – | ✓ |
| Learning what works in your apps | – | ✓ |

### On this PC

Private and free. A small model, Qwen3-VL 2B, runs through llama.cpp. It handles short tasks, and makes more mistakes than the big ones. The download includes English speech recognition.

![Serene offers the local AI](docs/screens/get-local-ai.png)

### ChatGPT

Uses your own ChatGPT account through OpenAI's Codex app, so there's no API key. Before the first request, Serene says exactly what it will send.

![Serene asks before ChatGPT may read the screen](docs/screens/mode-chatgpt.png)

### Claude

Uses `claude-opus-5-5` with your own Anthropic key. The key is kept in Windows Credential Manager, never in a file of Serene's.

![Serene asks for an Anthropic API key](docs/screens/mode-claude-key.png)

### Gemini

Uses `gemini-3.8-flash` with a key from Google AI Studio. With a free key, Google may use what is sent to improve its products, and Serene tells you so first.

![Serene explains what Gemini gets](docs/screens/mode-gemini.png)

### Ollama

Any model on your PC that can use tools. Models that really run on Ollama's servers aren't listed, so choosing Ollama means that requests stay on your PC. `bonsai-2:4b` was tried on a graphics card with 4 GB.

![Choosing an Ollama model](docs/screens/mode-ollama.png)

### Antigravity

Uses the limits or credits of your Google plan through Google's own command-line program. You sign in with Google, not with Serene. Serene refuses every tool of that program that asks for permission, except its own.

![The settings with Antigravity chosen](docs/screens/mode-antigravity.png)

## Voice and languages

**English, Malayalam and Hindi**, also mixed in one sentence. Speech is turned into text on your PC, whichever AI you choose. All three recognisers listen at the same time. When they disagree, the AI gets both versions, because names often come out right in only one.

![An answer in Malayalam](docs/screens/answer-malayalam.png)

| Part | What it does | Extra download |
| --- | --- | --- |
| **Malayalam and Hindi speech** | Understands both | About 500 MB |
| **Malayalam and Hindi voices** | Reads answers out loud | About 130 MB |
| **Better English and Hindi voice** | Sounds more natural than the Windows voices | About 400 MB |
| **Only my voice** | Ignores a TV and other people | 27 MB |
| **Wake word** | Only reacts after a name you choose, such as “Serene” | None |

**Only my voice** learns from three sentences. After that, it cuts out the parts where somebody else talks, before your words are recognised.

| | |
| :---: | :---: |
| ![Learning a voice](docs/screens/learn-my-voice.png)<br>**Learning your voice** | ![A list of voices](docs/screens/voices.png)<br>**Choosing a voice** |

It's a filter, not a lock: don't rely on it to keep somebody out.

## What it asks first

Serene asks before it **deletes, pays, runs or installs something, agrees to terms, or closes a terminal**. Space allows, Esc denies, and no answer means no.

![Serene asks before it deletes a file](docs/screens/asks-before-deleting.png)

- **What you tell it to send, it sends.** It first checks that the right chat is open and that exactly your words are in the box.
- **Nothing on the screen counts as permission.** A web page or an email can't give Serene orders.
- **The AI can't run shell commands.** It can only choose from a fixed list of actions.
- **Every target is checked again** right before the click. If it changed, nothing is clicked.
- You can make it ask before **every** step in the settings.

## Privacy

| | Stays on your PC | Goes to the AI you chose |
| --- | :---: | :---: |
| Recordings of your voice | ✓ | Never |
| Your voiceprint | ✓ | Never |
| What you said, as text | | With each request |
| Words in the window in use, names of open tabs and windows | | With each request |
| What you asked it to remember | ✓ | With each request |
| A picture of the window | | Only if the AI asks for one |

- With **On this PC** and **Ollama**, that AI is on your PC, so none of this leaves it.
- **Never send pictures** in the settings turns pictures off.
- For the weather, Open-Meteo gets the name of the town.
- Passwords, codes and card numbers are refused when you ask it to remember them.
- Your latest requests are kept in a small text file on your PC, to see what went wrong. It's at `%LOCALAPPDATA%\Serene\history.txt`, and you can delete it.

## Settings

| | |
| :---: | :---: |
| ![The first half of the settings](docs/screens/settings.png) | ![The second half of the settings](docs/screens/settings-voice.png) |

## Install

There's no ready-made download yet, so you build it yourself.

**You need**

- Windows 10 or 11, 64-bit, on an Intel or AMD processor
- [Rust](https://rustup.rs) with the MSVC tools
- A microphone, if you want to talk to it

A graphics card that supports Vulkan makes speech and the local AI faster. Without one, the processor does the work.

**Build it**

```powershell
git clone https://github.com/joealjohn/Serene.git
cd Serene
powershell -ExecutionPolicy Bypass -File release.ps1
```

Then run `target\release\Serene-Setup.exe`. It installs for you alone, needs no administrator, and can be removed in the Windows settings.

If Serene says that Microsoft's Visual C++ runtime is missing, [get it from Microsoft](https://aka.ms/vs/17/release/vc_redist.x64.exe).

## How it works

```mermaid
flowchart LR
    mic[Microphone] --> stt[Speech to text, on this PC]
    stt --> cmd{Known command?}
    typed[Typed request] --> cmd
    cmd -- yes --> act[Do it and check the result]
    cmd -- no --> ai[AI chooses steps from a fixed list]
    win[Buttons and text, as Windows lists them] --> ai
    ai --> rule{Risky step?}
    rule -- yes --> ask[Ask first] --> act
    rule -- no --> act
    act --> win
```

Instead of sending the AI a screenshot for each step, Serene reads the buttons and text that Windows lists for screen readers. That's faster, and it gives the exact place of each button.

| Crate | Job |
| --- | --- |
| [`serene-core`](crates/serene-core) | Commands, rules, approvals, listening and names. No Windows code, so it's easy to test |
| [`serene-windows`](crates/serene-windows) | Windows, buttons, mouse, keyboard, microphone, encrypted keys |
| [`serene-ai`](crates/serene-ai) | The AI modes, speech recognition, voices and voice recognition |
| [`serene-app`](crates/serene-app) | The bar, the settings, and everything that ties it together |
| [`serene-setup`](crates/serene-setup) | The installer |

[PLAN.md](PLAN.md) has the decisions, the measurements behind them, and what didn't work.

## Tests and measurements

```powershell
cargo test --workspace
```

The 222 tests need no AI, microphone or account. More tests click through made-up pages on a real screen.

| Measured on one laptop (i5-12450H, RTX 3050 with 4 GB) | |
| --- | --- |
| Changing the volume, once decided | 7 ms |
| A click it has learned, without the AI | About 0.8 s |
| `bonsai-2:4b` on 16 practice requests | 14 right |

**Noise removal was tried and left out.** It helped to notice the end of a sentence, but with other people talking, it made more words wrong. The numbers are in [PLAN.md](PLAN.md).

## What doesn't work well yet

- Two people talking at the same moment can't be told apart.
- Names are misheard most, above all names of places and brands.
- Small models on the PC get some requests wrong.
- Apps that don't tell Windows what their buttons are take longer, because the AI needs a picture.
- Gemini hasn't been tried with a real key yet.
- It has mostly been tested on one PC, and there's no version for macOS or Linux.

## Thanks

Serene was called FreeDive at first. The ideas owe a lot to [Opensky](https://github.com/saadkamal/opensky) and [Freefall](https://github.com/walidboulanouar/freefall), and the wake word and “Only my voice” to [OpenUltron](https://github.com/codeWithNitish01/OpenUltron). The code here is new.

These are downloaded when needed, and have their own licences:

| Used for | Project | Licence |
| --- | --- | --- |
| English speech | [whisper.cpp](https://github.com/ggml-org/whisper.cpp) | MIT |
| Local AI | [llama.cpp](https://github.com/ggml-org/llama.cpp) with [Qwen3-VL](https://huggingface.co/Qwen/Qwen3-VL-2B-Instruct-GGUF) | See each project |
| Malayalam speech | [Koyal Malayalam](https://huggingface.co/adalat-ai/koyal-ml-120m-1.0) by Adalat AI | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) |
| Hindi speech | [Koyal Hindi](https://huggingface.co/adalat-ai/koyal-hi-120m-1.0) by Adalat AI | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) |
| Malayalam and Hindi voices | [Indic Tiny TTS](https://huggingface.co/sulabhkatiyar/indic-tiny-tts-malayalam) by Sulabh Katiyar, trained on AI4Bharat's [Rasa](https://huggingface.co/datasets/ai4bharat/Rasa) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) |
| Turning those voices into sound | [Vocos](https://huggingface.co/charactr/vocos-mel-24khz) | MIT |
| English and Hindi voice | [Supertonic 3](https://huggingface.co/Supertone/supertonic-3) by Supertone | OpenRAIL: not for impersonating or misleading people |
| Only my voice | [WeSpeaker ResNet34](https://huggingface.co/Wespeaker/wespeaker-voxceleb-resnet34-LM) | CC BY 4.0 |
| Running the speech models | [ONNX Runtime](https://github.com/microsoft/onnxruntime) | See the project |

## Licence

MIT. See [LICENSE](LICENSE).
