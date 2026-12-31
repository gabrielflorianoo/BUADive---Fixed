<div align="center">

<img src="assets/cursor.png" width="60" alt="">

# BUA Dive

**A Ultra Fast Computer Use Agent For Windows, built in RUST.**

Original project by [Ali Sharjeel](https://github.com/AliSharjeell/BUADive) ([MIT License](LICENSE)). This is a modified version.

**Completely free to use with your existing subscriptions.** BUA Dive adds no subscription fee or per-task charge.

Speak while it works. Change your mind mid-task. See every move.

[Get started](#install-on-windows-x64) · [How it works](#how-it-works) · [Build from source](#developer-quick-start) · [Benchmarks](#benchmarks)

<img src="assets/bua-dive-demo.gif" width="880" alt="BUA Dive performing desktop tasks in real time with Gemini Pro Helium Low">

<sub>Recorded with Gemini Pro Helium Low. The montage includes cuts, but all footage plays at real-time speed.</sub>

**[Watch the full demo on YouTube](https://youtu.be/T0ufoQ_AD7Q)**

</div>

Say **“Open YouTube and find a Rust tutorial.”** By the time you reach “and”, BUA Dive can already be opening YouTube. The next update carries the whole sentence so the agent can search in the tab it just opened. Say “actually, make it about ownership” to steer the same run.

Press **Alt+Shift+Space** to talk, or type in the companion app. **Esc** or the square on the notch stops the run.

Drag the notch to the top, bottom, left or right side of the screen. It stays there, clear of the taskbar. You can also choose the side in Settings or say “move a barra para a direita”. When the agent clicks something under the notch, the notch steps aside for a few seconds.

Two agents share the work. One plans and acts with the model you chose. The other only watches the screen. During a task it hands the first a new picture whenever the window changed, so the acting agent never takes screenshots itself. Between tasks, while the microphone is on, the cheapest model of the same subscription (GPT-6 Luna, Claude Haiku 5.5 or Gemini Helium) also describes the screen for the next request. A local comparison notices changes, so a still screen sends nothing. It rests after three minutes without use and can be turned off in Settings > Controls > Screen watcher.

It remembers what it made. For about three hours the app keeps, in memory only, what it wrote, pasted, drew or changed: the exact content, the app, the place on the screen and the request behind it. "Change what you wrote" or "paint the flower pink" then needs no search. Drawings are looked up on the screen again before each request, with every closed area numbered, and `fill_drawing` paints those areas and checks each one. Text typed into password fields is not kept.

Replies are written on the screen as text, above the taskbar, and clicks go through them. Settings > Controls > Replies on screen turns that off.

Searches, filters and other pages of a site load in the tab that already shows it. Say “em uma nova aba” to get a new one.

## Bring your own subscription

Already signed in to a supported CLI? Choose it under **Settings → Providers** and use the model access you already have. BUA Dive connects to **ChatGPT via Codex, Claude Code, Antigravity, Cursor, OpenCode, Grok, Kiro and Pi**. You can switch providers without buying a separate BUA Dive plan.

Your provider’s model access, quotas and charges still apply. If you choose an OpenAI, Anthropic or Gemini API key instead, your provider bills that usage separately. Speech recognition and local desktop shortcuts run on your PC.

### Add or switch accounts

Open **Settings → Providers → + Add provider**. Choose Codex, Claude or Antigravity, name the account, then choose **Sign in**. The vendor CLI opens its own login window. Select **Default** to return to the login you already use on this PC. Each named account has a separate CLI directory, model and reasoning effort.

For an API connection, choose **OpenAI compatible**, **Anthropic** or **Gemini**. Set the model ID, endpoint and key in **Model**, then choose **Test API**. API keys are saved in the local configuration file. Keep that file private.

**OpenCode Go** uses a Go subscription without the OpenCode CLI, which does not run on processors without SSE4.2. Choose **OpenCode Go** in **Model**, paste the key from the [OpenCode console](https://opencode.ai/console) and choose **Test API**, which sends a real message with the selected model. Six models are listed, and any other model ID of the subscription can be typed in. **Reasoning Effort** offers **No thinking** for the models that allow it, which answer sooner and may get harder requests wrong. **Test API** says whether the model thought. Beam Contributor and Iceman Contributor Free read text only and may train on what is sent.

**Sign out** asks for confirmation. Signing out of **Default** affects other apps using that same CLI login. **Remove** forgets a named connection in BUA Dive and leaves its local CLI files in place. Sign out first if you want to disconnect the login.

## Check your connection

Settings shows the email reported by Antigravity for the selected account. After switching accounts, allow a few seconds for the CLI to confirm the change. The notch shows a short plan while a task runs. The timeline keeps the plan with the actions it led to.

If the model is slow, the notch reports the wait after six seconds. A connection error, an authentication failure and a quota limit have separate messages. Choose an available model in Settings before retrying.

## How it works

BUA Dive saves time by deciding which work Windows can do locally and which decisions need a model. A finished one-step command, such as "abra a calculadora" or "scroll down", runs at once without the model. In a spoken request, each part starts as soon as it is complete, even while you keep talking. Before the first local action of a longer request, the selected model must answer a short readiness check. This request can add latency and count against your provider quota. A model-planned run uses its first valid plan as the check. A drawing can take a whole sequence of actions before the agent checks its work.

| What you ask for | What runs under the hood |
| --- | --- |
| “Open Downloads” | The [local command router](crates/buadive-agent/src/local.rs) recognizes a clear destination and opens it locally after the model check. |
| “Select the Save button” | [Windows UI Automation](crates/buadive-uia/src/types.rs) gives the model a compact, DOM-like list of controls with short IDs, positions, state and supported actions. Rust can invoke the control directly. |
| “Wait until Uploading disappears” | [Semantic waits](crates/buadive-agent/src/executor.rs) check a specific element, value or phrase locally. The model can move on as soon as the condition is observed, without spending turns asking if the screen changed. |
| “Draw a house with a red roof” | The [agent loop](crates/buadive-agent/src/harness.rs) makes the whole drawing in one plan, once. It is never erased or drawn again unless you ask. |

### Live speech recognition

Portuguese speech recognition runs on the CPU in two passes. Vosk shows tentative words while you speak. When you pause, a FastConformer model transcribes the whole phrase again and favors command verbs, installed apps and visible controls. The same model also keeps reading the unfinished sentence while you talk, so an app or site opens as soon as its name is heard: in "open Brave and go to Wikipedia", Brave comes forward at "Brave" and the page loads at "Wikipedia". The final phrase passes through the speaker and echo checks before dispatch. Short stop commands can interrupt a running task. The [voice steerer](crates/buadive-voice/src/steerer.rs) retains live three-word steering for the legacy English models.

### Slow computer? Cloud transcription

In **Settings → Voice**, paste your OpenRouter API key and turn on **Cloud transcription**. Whisper Large V3 then reads your speech online instead of the local precise model. It is off by default. While it is on, what the microphone picks up as speech is sent to OpenRouter and the provider it picks, and is billed to your account. The key is kept in `config.json` on your computer. The voice line shows how long the last answer took.

### Works while you talk

**Live chat** (Settings, on by default) starts each complete request while you are still talking: the model can click, type, scroll or search before you finish. A search for YouTube or Google is written in that page's search box as you say it, and sent when you finish. A second, cheap model also plans the request you are still saying. Sending, deleting, buying and shutting down wait for the end of the sentence, and so does closing unless the words leave no doubt. A correction such as "não, abre o outro" drops what you took back. This needs the precise speech model ("alta precisão"), and uses more of your provider quota.

Any part of a request starts once it is complete, not only the ones that open or search something. "Abra o Paint, desenhe uma flor e pinte ela" opens Paint at "Paint" and has the model working on the drawing before you say how to paint it. A question followed by a story is answered during the story.

- **Safety lock.** Closing, deleting, sending, buying and similar steps wait for the whole request. Words that leave no doubt, such as "feche o bloco de notas e não salve", release the lock at once. When what was heard matches no open window, nothing is closed and the agent asks.
- **One plan per request.** The model plans every step at once, also on pages that are not open yet. The program waits for each button to appear, checks the result and asks the model again only when something differs. Harmless steps start while the reply is still being written.
- **Done means seen.** The acting model writes “done” together with its plan, so BUA Dive does not believe it. A second, cheap model compares the screen from before with the one after. If the result is not there, the first model gets told what is really on the screen and tries another way, twice at most. Then you hear that it did not work. Whether a program was closed is asked of Windows, without any model. What was seen in the last minutes stays as a memory for the next requests. Turn it off in **Settings → Controls → Screen watcher**.
- **Thinking that fits.** A plain order is answered at once, and a step that went wrong gets more thought. Other requests use your **Reasoning Effort**. This works with Codex and the API providers. Turn it off in **Settings → Controls → Match thinking to the task**.
- **Thinking ahead.** While the acting model waits for the computer, a second and cheaper one from the same subscription prepares the next part. Turn it off in **Settings → Controls → Think ahead** to save quota.
- **Repeats.** For the same actions coming back ("faça isso 20 vezes", "para cada item", "enquanto tiver o botão"), the model writes the steps once and the program runs up to 100 rounds by itself. It asks the model again when a step fails or another window comes up. Sending, deleting, buying and closing are never repeated this way. A repeat that worked is kept as a recipe.
- **Recipes.** Steps that worked are kept in `recipes.json` in the memory folder. The same request on the same kind of window then runs without a model, and similar requests get the old steps as a hint. A recipe that fails is forgotten. Destructive steps are never replayed.
- **One request closes one tab.** "Feche esse site" closes the page in front without a model and is then over. Saying it twice closes two. It is never picked up again after another request, and only "feche todas as abas" keeps going.
- **"Parar tudo"**, "para", "chega", "pare de fechar" or "não feche mais" stops the run and everything waiting. **"Feche o BUA"** closes the program. **"Para de ouvir"** or **"desativa o modo de voz"** turns the microphone off; click it to listen again. **"Desfaz"** closes a tab that was just opened, brings back one that was just closed, or goes back after a page was loaded; otherwise it presses Ctrl+Z. The voice model knows the names "BUA Dive" and "Jarvis".

### Text on the screen

Replies appear as text over the screen, with the next step in small letters above the result. The text keeps clear of the caret, the pointer and the window area in use, the agent can move it before writing, and "escreve lá em cima" or **Reply position** picks the place.

### One request, done once

A new request takes the place of the one before it, which never comes back by itself. **“Make it red”** or “e coloca uma chaminé” still changes the current one, and **“também abre o Discord”** waits until it is done.

- **Stop**, **Esc**, “pare”, “para de desenhar”, “não desenhe mais” or “eu já falei para você parar” end the task and everything waiting. BUA Dive answers “Parei.” and does not take it up again.
- **“Scratch that”** drops the active task. **“Don’t do the previous task”** drops what waits and keeps the current one.

### Two ways to see change

- **Follow the controls.** [Windows focus and foreground events](crates/buadive-uia/src/watcher.rs) trigger debounced snapshots. The harness can pass a small diff to the model when the UI changes. For a specific condition, a tool can ask for `wait_for: "Save|Retry"`, `wait_gone: "Uploading"` or `watch_id: "e28"` with a baseline value.
- **Follow the pixels.** A [Rust computer-vision loop](crates/buadive-cursor/src/cv_watch.rs) samples **96 × 54** pixels, calculates brightness and Sobel edges, then compares **48 tiles**. It estimates when motion starts and settles. The comparison runs locally without a model call. For spatial tasks such as painting or navigating a 3D viewport, the planner can also receive a 240p overview and request more detail.

### Built for low-effort models

Gemini Helium (Low) is the primary tuning target. Response times vary by account and service conditions. The timeline separates model and tool durations.

The design keeps the model’s job small. It chooses a target and a sequence of tools. Rust handles coordinate resolution, input pacing, wait conditions, existing-tab switching, and change detection.

The [provider layer](crates/buadive-providers/src) keeps persistent warm sessions running for Antigravity (`agy acp`), Codex (`codex app-server`), Claude Code (`claude -p --input-format stream-json --output-format stream-json`), OpenCode (`opencode acp`), Cursor, Kiro, and streaming HTTP/2 BYOK API clients.

### Zero-stall background pre-compaction

Long sessions roll over to a fresh provider context every 10 turns so turn #50 stays just as fast as turn #1. At **turn 7 of 10 (70% full)**, BUA Dive spawns two non-blocking background jobs while the main agent keeps acting uninterrupted:

1. **Standby session pre-warm** (`~56 ms` on warm `agy acp`) so the fresh turn-10 session is already configured with zero setup delay.
2. **Watermarked sidecar pre-compaction** on a separate multiplexed ACP `sessionId` (or lock-free BYOK HTTP/2 call) that distills turns `1..7` into a compact bullet summary while turns `8..10` execute.

At turn 10, BUA Dive swaps in `[Pre-compacted summary (turns 1..W)]` plus only the verbatim delta turns `(W+1)..10` in **0 ms** (never blocking if compaction hasn't finished yet, and paying **$0** on short 1–6 turn tasks). Live `agy acp` (`gemini-helium low`) measurements showed concurrent main-turn latency stayed flat (`2304 ms` vs `2146–2450 ms` baseline) with zero stream collision and full recall of both early compacted facts and in-flight delta updates.

### When a run stalls

Productive tasks can continue beyond the former 24-turn default. BUA Dive stops after three consecutive planning turns without progress, allows one retry for malformed output, and shows provider quota notices with the reset estimate when available. A positive custom `max_steps` still sets a hard limit. Existing configurations with the old default of 24 migrate to automatic mode.

### Watch it work

The notch distinguishes **Thinking**, **Acting**, **Reading**, **Watching** and **Verifying**. A short action title fades in beneath a solid status badge. Replies carry the local time they arrived. The click-through cursor follows drags and strokes and labels shortcuts, scrolling and launches. Rendering runs on a separate thread, so input never waits for a glide to finish.

Try **“Show me where Report.pdf is”** or **“Where is ‘payment due’ written?”** A single matching visible control or line of text gets a click-through outline and label. If the match is unclear, the agent can inspect the screen or ask you to narrow it down.

Open the companion timeline to inspect the utterance, steering updates, UI snapshots, tool calls, results and timings. Copy a step or export the run as Markdown or JSON.

## Install on Windows x64

1. Download **BUA-Dive-Setup.exe** from [Releases](https://github.com/AliSharjeell/BUADive/releases) when available, or [build from source](#developer-quick-start). Close any earlier instance first.
2. Open the installer. It copies the app to `%LOCALAPPDATA%\Programs\BUA Dive`, adds **BUA Dive** to Start and opens the welcome screen. The installed app runs without a Rust toolchain.
3. Choose **Instalar voz em português** or continue with text. The one-time download (about 188 MiB) contains the Portuguese Vosk model, native decoder, Silero VAD, ONNX Runtime and the high-accuracy NVIDIA `stt_pt_fastconformer_hybrid_large_pc` model (CC BY-NC 4.0, non-commercial use). If you already have the earlier pack, **Instalar reconhecimento preciso** downloads only the new model (125 MiB). Without it, recognition falls back to Vosk. The installer checks SHA-256 hashes. An existing complete pack can also be copied to `%LOCALAPPDATA%\BUADive-Computer\voice-pt-1` before launching the app. No internet connection, Python or GPU is needed for recognition once installed. The legacy English pack remains separate.
4. Choose one provider and sign in using its own interface. Onboarding offers Codex and Antigravity. **Settings → Providers** also offers Claude Code, OpenCode and setup guides for other tools. The install buttons use Windows Package Manager and accept its package and source agreements. Windows may ask to approve runtime dependencies. If WinGet is missing, install Microsoft App Installer when prompted, then retry. For direct API access, enter your key in **Controls** and select a matching model. Keys are saved in the local configuration file.

Speech recognition runs locally. Model-based commands send the transcript, relevant screen context and requested screenshots to the selected provider. Only use the app on content you are comfortable sharing. The installer is unsigned.

## Using BUA Dive

- Press **Alt+Shift+Space** to toggle listening. Change it in **Settings → Controls** and click **Save**. Try `Ctrl+Shift+K`. If Windows rejects the shortcut, the current binding stays active. Right-click the tray icon to show the app.
- Listening continues across pauses. One mic session shares a timeline until Stop, a session change or a provider switch. Muting leaves the task running. Use **Stop** on the notch or **Esc** to cancel the task.
- The agent cursor is a visual overlay. UI Automation can activate controls directly. Native clicks, scrolling, drawing and dragging can temporarily move the Windows pointer. Keyboard shortcuts and fallback typing use desktop focus. Avoid competing input during a gesture.
- Open **Settings → Updates** to check manually. BUA Dive checks public GitHub releases at launch and every six hours. It stages newer stable installers with a matching GitHub SHA-256 digest. Installed builds apply them on normal exit or when you choose **Install and restart**. Portable builds only install on explicit restart. Updates do not change your settings or voice files.
- To remove the app, exit it and delete the per-user installation folder and Start menu shortcut. Your settings in `%APPDATA%\BUADive-Computer` and optional local speech files are separate.

## Workspace Crates

| Crate | Purpose |
| --- | --- |
| `buadive-core` | Shared types, persistent `%APPDATA%\BUADive-Computer\config.json`, `SteeringHub`, structured `TraceStore` + Markdown/JSON export |
| `buadive-uia` | Native Windows UI Automation (UIA) DOM extractor, live browser tab discovery/switching (Dia, Chrome, Edge, Brave, Firefox), Chromium/Electron accessibility wake-up, bounded modal-safe pattern executor, and live event watcher |
| `buadive-cursor` | Win32 cursor overlay, native input, screen annotation, clipboard, app discovery, screenshots and visual change detection |
| `buadive-providers` | Persistent warm sessions for ACP (`agy acp`, `opencode acp`, Cursor, Kiro), `codex app-server`, Claude `stream-json`, streaming HTTP/2 BYOK clients, full BYOS CLI discovery, and balanced-brace JSON decision parser |
| `buadive-voice` | WASAPI microphone capture via `cpal`, Silero speech detection, offline Portuguese via Vosk and FastConformer, and legacy GGUF support |
| `buadive-agent` | OpenBUA-inspired DOM-first computer-use agent loop, mid-flight steering merger, recovery guardrails, and out-of-process Win32 sandbox test target |
| `buadive-app` | Dynamic Notch overlay, system tray, global hotkey (`Alt+Shift+Space`), full Companion Observability App, and CLI benchmark runner |

## Developer quick start

```powershell
# Build with the MSVC Rust toolchain and Windows SDK
cargo build --locked --release --workspace

# Launch BUA Dive with the notch, tray and companion app
.\target\release\buadive.exe

# Run local tests without sending a desktop snapshot to a model
cargo test --locked --workspace
.\target\release\buadive.exe test-suite --mode native

# Smoke-test the overlay on an interactive desktop without injecting input
cargo test --locked -p buadive-cursor --test overlay -- --ignored

# Run a live Windows task from CLI with full Markdown trace
.\target\release\buadive.exe run "Open Calculator and compute 57 * 8" --model gemini-helium --effort low

# Simulate live 3-word mid-flight voice steering
.\target\release\buadive.exe run "open youtube and" --steer-after "find a Rust tutorial" --steer-delay-ms 1200 --model gemini-helium --effort low

# Inspect foreground UIA DOM & token count
.\target\release\buadive.exe uia-dump

# Probe all installed BYOS subscription CLIs & discover live models
.\target\release\buadive.exe providers --discover

# Check the configured speech model (Vosk for Portuguese) and feed a short audio buffer
.\target\release\buadive.exe test-stt
.\target\release\buadive.exe test-stt --wav .\portugues.wav

# Render headless PNG screenshots of the Rune Companion UI (`timeline`, `models`, `tests`)
.\target\release\buadive.exe snap --out timeline.png --tab timeline
.\target\release\buadive.exe snap --out notch.png --tab notch
```

## Packaging and releases

Run `.\scripts\package.ps1` from the repository root to create `target\release\BUA-Dive-Setup.exe`. Keep that filename when distributing it. Running `buadive.exe` directly starts the portable version.

For a stable release, update the workspace version and lockfile, push to main, then run [Publish BUA Dive for Windows](https://github.com/AliSharjeell/BUADive/actions/workflows/windows-release.yml) from main. This manual workflow tests the workspace, builds the installer and creates a GitHub release tagged with the executable version. Pushing commits alone does not publish anything. The public updater needs a stable release with that exact asset name and GitHub's SHA-256 digest. A private repository or an empty release list shows “No public release yet”.

## Benchmarks

A few individual Windows runs from development, measured by the agent trace. All three took **zero model turns**. Launch times end when Windows accepts the command, so browser rendering and network time can come afterward.

| Request | Local action | Recorded run |
| --- | --- | ---: |
| “Can you scroll down?” | Wheel input | **12 ms** |
| “Open my file explorer and go to downloads” | Folder launch | **60 ms** |
| “But can you open LinkedIn” | URL launch | **507 ms** |

### Earlier component and model runs

The following Windows 11 measurements predate 0.2.0 and used Antigravity with Gemini Helium Low for model tasks. End-to-end times include provider latency. The component timings show where the local work fits into each run. Reproduce a task with the CLI above and compare the trace on your machine.

| Benchmark | Turns | Duration | Notes |
| --- | --- | --- | --- |
| UIA DOM Extraction (`uia-dump`) | — | `37–70 ms` | `~178` tokens compact prompt |
| Moonshine Medium Streaming Q8_0 (`transcribe.cpp 0.6.0`) | N/A | `652 ms` load | Single CPU run of `test-stt`. ABI check and 100 ms PCM feed passed. This measures model loading, not transcription latency. |
| Live Windows Calculator (`57 * 8 = 456`) | `2` | `11.7 s` (cold ACP) / `1.0 s` exec | Batched Clear + `57*8` + Enter, live UIA DOM diff verified |
| Live 3-Word Mid-Flight Steer (`"open youtube and"` → `"go to mrbeast"`) | `3` | `16.6 s` | Chromium UIA wake-up on `Dia.exe`, pivoted mid-flight to `@MrBeast/videos` |
| Live Notepad Launch & Typing | `2` | `21.8 s` | Speculative 3-action batch (`open_app` + `wait` + `type_text`), verified via UIA event watcher |
| Live `list_apps` + `list_files` + `480p` Screenshot | `2` | `24.1 s` | `list_apps` `0ms`, `list_files` `1ms`, `480p` `PrintWindow` `197ms` (`88 KB`), visually read by `Gemini Helium Low` |
