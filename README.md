# Serene

Formerly FreeDive.

A desktop assistant for Windows that you talk to or type to. It opens apps and websites, searches, writes, clicks and reads what's on the screen. Written in Rust, without Electron.

It understands **English, Malayalam and Hindi**, also mixed in one sentence, and answers in the same language.

![Serene listening, answering in Malayalam and asking before it clicks Install, next to its settings](docs/serene.png)

## What it can do

- **Use your apps:** “close every tab but YouTube”, “open calculator”, “scroll down”.
- **Write and send:** messages in chat apps, and emails, after checking that the right chat is open.
- **Look things up:** shopping sites, searches, and the weather.
- **Control the PC:** volume, brightness, lock, battery and memory, reminders.
- **Learn:** harmless clicks that worked twice are done without the AI from then on.
- **Listen only to you:** it can learn your voice and leave out a TV or other people.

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

Instead of sending the AI a screenshot for each step, Serene reads the buttons and text that Windows lists for screen readers. It takes a picture only when the AI asks for one. The AI can't run shell commands: it picks from a fixed list of actions, and Serene checks each target again right before it clicks.

| Crate | Job |
| --- | --- |
| `serene-core` | Commands, rules, approvals, listening and names. No Windows code, so it's easy to test |
| `serene-windows` | Windows, buttons, mouse, keyboard, microphone, encrypted keys |
| `serene-ai` | The AI providers, speech recognition, voices and voice recognition |
| `serene-app` | The bar, settings and everything that ties it together |
| `serene-setup` | The installer |

[PLAN.md](PLAN.md) has the decisions, the measurements behind them, and what didn't work.

## What you need

- Windows 10 or 11, 64-bit, on an Intel or AMD processor.
- For speech: a microphone. Speech is worked out on your PC.
- For the thinking, one of these:
  - **Local AI.** Free and private. Needs 8 GB of memory and a 1.9 GB download.
  - **ChatGPT**, with your own ChatGPT account.
  - **Claude** or **Gemini**, with your own API key. It's kept in Windows Credential Manager.
  - **Ollama**, with a model on your PC.
  - **Antigravity**, with your own Google sign-in through Google's Antigravity CLI.

With a cloud AI, your request and the text of the window in use go to that provider. A picture goes only when the AI asks for one, and you can turn that off. Recordings of your voice stay on your PC.

A graphics card that supports Vulkan makes speech and the local AI faster. Without one, the processor does the work.

If Serene says that Microsoft's Visual C++ runtime is missing, [get it from Microsoft](https://aka.ms/vs/17/release/vc_redist.x64.exe).

There is no version for macOS or Linux yet. Seeing the screen, clicking and typing are in `crates/serene-windows`. The rules in `crates/serene-core` don't depend on Windows.

## What doesn't work well yet

- Two people talking at the same moment can't be told apart.
- Names are misheard most, above all names of places and brands.
- Small local models get some requests wrong: `bonsai-2:4b` got 14 of 16 practice requests right.
- Apps that don't tell Windows what their buttons are take longer, because the AI needs a picture.
- Gemini hasn't been tried with a real key yet.
- It has mostly been tested on one PC.

## Build it

Install [Rust](https://rustup.rs) with the MSVC tools, then:

```powershell
powershell -ExecutionPolicy Bypass -File release.ps1
```

The installer is `target\release\Serene-Setup.exe`. The script builds it second, because it contains the app, and makes sure that neither program names folders on your PC.

Run the tests with `cargo test --workspace`. They need no AI, microphone or account.

## What it asks first

Serene asks before it deletes, pays, runs or agrees to something, and before it closes a terminal. What you tell it to send, it sends at once. Other things happen at once: closed tabs come back with Ctrl + Shift + T, and apps ask about unsaved work themselves. Space allows, Esc denies. In the settings, you can make it ask before every click and key.

## Thanks

The ideas owe a lot to [Opensky](https://github.com/saadkamal/opensky) and [Freefall](https://github.com/walidboulanouar/freefall). The code here is new. Speech uses [whisper.cpp](https://github.com/ggml-org/whisper.cpp), and the local AI uses [llama.cpp](https://github.com/ggml-org/llama.cpp) with Qwen3-VL. Malayalam and Hindi speech use [Koyal Malayalam](https://huggingface.co/adalat-ai/koyal-ml-120m-1.0) and [Koyal Hindi ASR 120M](https://huggingface.co/adalat-ai/koyal-hi-120m-1.0) by Adalat AI ([CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)) with [ONNX Runtime](https://github.com/microsoft/onnxruntime). Malayalam and Hindi answers are read out with [Indic Tiny TTS](https://huggingface.co/sulabhkatiyar/indic-tiny-tts-malayalam) by Sulabh Katiyar ([CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)), trained on AI4Bharat’s [Rasa](https://huggingface.co/datasets/ai4bharat/Rasa) recordings, with the [Vocos](https://huggingface.co/charactr/vocos-mel-24khz) vocoder (MIT). English and Hindi answers can use [Supertonic 3](https://huggingface.co/Supertone/supertonic-3) by Supertone (OpenRAIL: it must not be used to impersonate people or to mislead). Only my voice uses [WeSpeaker ResNet34](https://huggingface.co/Wespeaker/wespeaker-voxceleb-resnet34-LM) (CC BY 4.0). The wake word and only my voice follow ideas from [OpenUltron](https://github.com/codeWithNitish01/OpenUltron). They are downloaded when needed and have their own licences.

MIT licence. See [LICENSE](LICENSE).
