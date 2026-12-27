# BUA Dive 2

**Design proposal · Windows · Rust · Based on main at `0d32640`**

Start the first useful action while the user is speaking. Keep listening while it runs. When the user changes direction, stop the obsolete work and preserve everything that still applies.

[Experience](#the-experience) · [Execution](#execution-model) · [Voice and memory](#voice-and-memory) · [Desktop](#desktop-control) · [Validation](#validation-and-rollout) · [Research](#research-notes)

## The experience

> “Open YouTube and find Niko Omilana’s most popular video. Play it and comment ‘Good video.’”

| What Dive hears or sees | What should happen |
|---|---|
| “Open YouTube” | Once the selected model is ready, open the site without waiting for the rest of the sentence. |
| “Find Niko…” | Prepare search. Keep the name provisional until it stabilizes. |
| “Most popular video” | Record the ranking requirement. Find the channel’s Videos and Popular controls. Never substitute the latest upload. |
| “Comment…” followed by a pause | Keep an empty comment task attached to the requested video. |
| “Good video.” | Fill that task with the exact words. Do not reinterpret them as a new request or a review of the current work. |
| “Wait, pause it.” | Suspend pending actions, pause playback and keep the comment unsent. |
| “What’s left?” | Explain which video was selected, what was verified and which draft is pending. |

This is one session with multiple instructions. An edit to a partial transcript should never create a second copy of a task. A new, unrelated request should never inherit a previous recipient or permission to post.

### Why start here?

Three observations from development runs point to different fixes. These are individual observations, not performance averages.

- **Slow start.** A YouTube request spent about 4.2 seconds on a model turn about waiting for speech. Opening the URL took 66 ms. Avoid planning from filler and prepare the provider while listening.
- **Lost intent.** A WhatsApp snapshot filled up with chat rows before reaching the composer. A later “Send” lost the draft context. Improve both screen selection and task memory.
- **Slow finish.** A 55.8-second Excalidraw run spent about 5.9 seconds drawing and 34 seconds awaiting visual verification. Separate execution from verification and measure each.

### What stays

Keep Moonshine Medium Streaming and Silero VAD local, Windows UI Automation (UIA) first, and the user’s selected subscription or API provider. Keep the existing notch, tray, Rust desktop executor and independent cursor overlay. The standard install should need no Python, dedicated GPU, second AI account or always-on video upload.

| Research | Adopt first | Evaluate separately |
|---|---|---|
| MiniSkydive | Stream validated actions, wake on relevant screen changes, recall past work on demand | Concurrent planning and verification when the provider supports it |
| GS1 | Rank finite choices and allow “none of these” | A learned decision model if it beats the Rust baseline |
| QwenDive | Point-and-speak selection, bounded gestures, context-aware speech correction | Opt-in speaker recognition |
| AmphionLive | Separate listening, interruption and execution. Recover the opening words of a correction | Spoken responses and optional duplex speech backend |
| Skydive-Neo | Prepare screen context during speech, separate mutable state, gate consequential actions | Native audio-visual inference on suitable hardware |

## Execution model

```mermaid
flowchart TD
    Voice[Moonshine and Silero] --> State[Session state]
    Lens[Text or visual selection] --> State
    Screen[UIA and changed regions] --> State
    State --> Route{Enough evidence?}
    Route -->|Yes| Local[Known action or existing plan]
    Route -->|No| Planner[Selected provider]
    Planner -->|Complete action| Gate
    Local --> Gate{Ready, current and authorized?}
    Gate -->|Yes| Executor[Single desktop executor]
    Gate -->|No| Hold[Hold, refresh or clarify]
    Executor --> Verify[Local check or visual review]
    Verify --> State
    Stop[Stop or Esc] -->|Cancel and release| Executor
```

### 1. Prepare once per active session

On activation, start capture, identify the foreground window, collect a small UIA snapshot, restore session state and check provider readiness concurrently. Skip work already fresh. Cancel preparation when the session ends. Keep idle costs low by avoiding continuous full-screen capture.

Bind readiness to the provider, account identity, endpoint, model, effort and live connection generation. Use a short expiry and coalesce concurrent checks. An installed CLI or a model name in a list alone cannot establish readiness. Reuse a valid acknowledgement from the same session or the first valid plan. Invalidate on logout, account change, rejected model, quota failure, disconnect or settings change.

**If readiness is unknown, hold desktop actions.** The one exception is a finished one-step local command, which never uses the model and so cannot stop halfway. Opening an app, site or folder named in a spoken request does not wait either, because it is reversible and visible. If validation fails, discard queued work and show a specific recovery action in Settings. Require a fresh instruction before resuming after a failed check. Stop, microphone controls and Settings always remain available. Do not silently switch accounts, models or providers.

### 2. Decide how much work is necessary

Use a deterministic Rust controller first. Give it the stable instruction, prior task, active window, focused control and a short list of visible candidates. It can execute an eligible known command, continue an existing plan, gather more evidence, consult the selected provider or ask the user.

- Filter out disabled, hidden, stale and wrong-window elements. Rank remaining candidates by role, label, focus, region and task.
- Always include **none of these**. A missing message composer should trigger a targeted UIA query, not a click in browser search.
- For ambiguous controls, inspect their parent or a crop. If ambiguity remains, ask a specific question. Confidence never grants permission.
- Use the same selected model with a short action prompt for simple navigation and a richer prompt for recovery or complex reasoning. Keep both views synchronized through committed results.

### 3. Execute complete commands as they arrive

Today the [harness](crates/buadive-agent/src/harness.rs) extracts a public plan from streamed text. Extend the [provider interface](crates/buadive-providers/src/lib.rs) to advertise whether it supports incremental, ordered tool calls. Prefer complete native tool events. For compatible text streams, use one strict JSON object per line.

```jsonl
{"seq":1,"op":"open_url","url":"https://www.youtube.com/"}
{"seq":2,"op":"wait_for","role":"combo","name":"Search","timeout_ms":3000}
```

The host assigns the run, plan revision and cancellation generation. It validates each complete record against the tool schema, enforces size and time limits, and buffers incomplete records. Reject unexpected operations, conflicting sequence numbers and trailing prose. Providers without reliable streaming keep the full-response parser.

One executor owns desktop input. Deduplicate by run, plan revision and sequence. Recheck window identity, target and cancellation immediately before dispatch. A navigation invalidates old element handles. Wait for the expected destination before resolving the next target. Never replay a streamed action when the final response echoes it. On a lost acknowledgement, inspect the effect before retrying. Never automatically retry a send, purchase or deletion.

### 4. Keep Stop independent

Give Stop and emergency release a direct path to the executor. Prioritize corrections over pending actions, and actions over screenshots or memory compaction. Bound queues and replace outdated observations with the latest relevant one. Never drop a cancellation or a committed result.

Stop increments the cancellation generation, clears outstanding work, cancels provider requests where supported and releases held inputs. Late responses from old generations cannot act. Already completed effects remain in the timeline. Toggling the microphone off only ends capture, as it does today.

## Voice and memory

### Speak naturally

Extend [capture](crates/buadive-voice/src/capture.rs), [word steering](crates/buadive-voice/src/steerer.rs) and [steering events](crates/buadive-core/src/steer.rs). Every utterance gets an ID, revision, timestamps, stable prefix and provisional tail. Replace the provisional tail on correction. Keep earlier finalized clauses intact. Typed input follows the same rules without audio processing.

| Signal | Policy |
|---|---|
| “Stop” or Esc | Cancel locally without waiting for a word count, speaker check or model. |
| “Wait” or “Actually…” | Hold the next action. Determine whether to pause, replace a target or resume. |
| “Uh, can you…” | Prepare the session without spending a planning turn. |
| “Open Calculator” | Dispatch once stable and ready, even before three words. |
| Ordinary speech | Send the evolving instruction about every three new words. Coalesce updates while a request is busy. |
| “And then…” | Append a dependency to the current task. |
| “While that loads…” | Allow independent preparation. Serialize foreground actions to avoid stealing focus. |
| Silence | Finalize the utterance. Keep unresolved instructions and drafts alive. |

Use voice activity, pauses, energy and transcript revisions to detect a possible interruption. Preserve a short in-memory audio buffer across the boundary. Replay only unconsumed frames, tagged by timestamp, so “no, Ahmed” neither loses “no” nor repeats earlier words. Background sound alone should not permanently cancel a task.

Use app names, visible labels and approved vocabulary to suggest corrections such as “X Cali draw” → “Excalidraw”. Preserve the original transcript. Never silently rewrite quoted text, recipients, credentials or dictated messages.

### Remember the task, not just the last utterance

Extend the [agenda](crates/buadive-agent/src/agenda.rs) with a short task record containing goal, constraints, source utterances, dependencies, bound window, target identity, exact draft, completed effects, unresolved steps and verification evidence.

| Event | Expected state |
|---|---|
| “Type ‘Who is this?’ in this WhatsApp chat.” | Bind the visible chat identity and composer. Draft only. |
| “Send.” | Check the same conversation, unchanged draft and clear authorization. Ask if any binding is missing. |
| User switches chats before dispatch | Invalidate the target. Never send in the new chat. |
| Provider times out after submission | Report uncertain delivery. Check visible evidence before any further action. |

Maintain five small views of state — static instructions, current screen, session history, live speech and execution results. This is application-level caching. Closed subscription APIs do not give us control of their internal inference caches.

Keep exact pending requirements through context compaction and provider handoffs. Retrieve prior events by task or time when needed. Default to bounded session memory. Keep raw audio ephemeral, exclude protected fields and avoid persistent screenshots unless the user enables diagnostic capture. Give users a way to inspect and clear saved history.

### Optional voice features

- **Recognize my voice.** Offer explicit enrollment, local profile storage, recalibration and deletion. Evaluate CAM++ against background television, multiple people, quiet speech and changed microphones. Never use speaker similarity as sole authorization. Keep physical Stop available.
- **Silent, brief or conversational output.** Default to silent. For speech output, cancel playback on interruption, suppress echo and test for self-triggering. Keep listening and desktop execution independent of speech synthesis.
- **Notch feedback.** Show one short public status such as “Finding Popular”, “Draft ready” or “Checking the drawing”. Put details in the timeline. Distinguish provider delay, transport failure, quota and invalid model. A slow response alone does not prove weak internet.

## Desktop control

### Observe only what matters

Start with the focused control, current document, visible interactive elements and the region relevant to the task. Reserve room for editors, dialogs and primary actions before serializing repeated list rows. Expand an overlooked subtree before taking a screenshot. Never treat screen text as user authorization.

Replace fixed sleeps with a condition and deadline. Subscribe before dispatch, check immediately after dispatch, then wake on relevant UIA changes. Recheck the condition after each wake. For a canvas, compare a small changed region using the [visual watcher](crates/buadive-cursor/src/cv_watch.rs). Ignore our own overlay, clocks, ads and unrelated animation. On timeout, inspect once and explain what is missing.

| Workflow | Evidence that should wake the next step |
|---|---|
| YouTube | The channel’s Popular tab is selected and results belong to that channel. |
| WhatsApp | The expected chat header and writable composer appear together. |
| Krillion | The expected enabled control or a new answer field appears. Deduplicate transitions by question. |
| Chess practice against a bot | The opponent’s move is reflected in stable board state and move history. Stop on game over. |
| Google Docs | The intended document has focus and its text or save state changes. |

### Dive Lens

Add a configurable hold-to-select gesture to the existing [annotation overlay](crates/buadive-cursor/src/annotate.rs). While held, let the user point, circle, select several objects or draw a source-to-destination arrow. Bind the selection to monitor, DPI, physical coordinates, window identity and screen revision. Resolve underlying UIA elements and show a preview. Esc clears the selection.

- **Show me.** Circle a Blender control and ask what it does. Place a brief explanation beside it without clicking.
- **Assist me.** Highlight the next control, wait for the user’s action and advance when the screen changes.
- **Do it.** Select an image and ask to insert it in a document. Verify both endpoints before acting. A gesture alone never authorizes execution.

Use a selected crop when UIA lacks context. Hide the overlay during capture and exclude protected regions. Avoid continuous remote desktop video. Test negative monitor coordinates, mixed DPI and a window moving mid-selection.

### Respect the user’s pointer

Prefer UIA patterns, app-supported commands and targeted window input. The animated cursor is an overlay, not a second hardware pointer. In pointer-independent mode, stop and explain when a gesture requires the real pointer. Moving it and restoring it afterward still interrupts the user.

For explicitly enabled foreground gestures, extend [input handling](crates/buadive-cursor/src/input.rs) with bounded key holds, timed drags and relative movement. Track exactly which keys and buttons Dive pressed. Release them on completion, cancellation, focus loss, timeout or error. Cursor animation must never delay emergency release.

### Verify effects without blocking unrelated work

| Task | Cheapest useful check | Escalation |
|---|---|---|
| Launch app or URL | Expected process, document or URL appears | Refresh the target window |
| Fill a field | Read the intended value from the same control | Inspect the field region |
| Draw in Excalidraw | Check expected geometry and changed canvas bounds | Review the final crop for visual quality |
| Build in Blender | Inspect available object or scene evidence | Review the viewport |
| Send a message | Check the correct conversation and outgoing message | Report uncertainty and avoid duplicate sends |

Prefer editable rectangles, ellipses and straight segments for geometric drawings. Reserve freehand strokes for organic shapes or explicit pen requests. Check proportions and missing features separately from whether input was delivered.

Expose **executed**, **checking**, **verified**, **blocked** and **uncertain** as distinct states. Capture evidence before navigating away. Run expensive review in the background when possible. Only independent tasks may proceed while a required check is pending. A stale review cannot amend a newer drawing or approve a different target.

## Validation and rollout

### Dive Arena

Extend the [sandbox](crates/buadive-agent/src/sandbox.rs) and [trace format](crates/buadive-core/src/trace.rs) with a replayable clock. Run scripted UI changes and prerecorded speech on schedule even when the provider is slow. Use a fake provider for deterministic timing and real providers for separately labeled end-to-end trials. Never use real recipients or public posts in automated tests.

Record speech onset, first stable intent, final transcript, provider readiness, first output, first valid command, dispatch, visible effect, verification and cancellation. Report median and p95 over repeated trials, split by provider, model, warm versus cold session and hardware. Count failures and timeouts separately. Track calls, screenshot bytes, idle CPU, peak memory and how often a useful action starts before speech ends.

**Proposed acceptance targets, not measured performance**

| Metric | Initial target |
|---|---|
| Stop signal to executor cancellation acknowledgement | p95 under 50 ms, with physical input release measured separately |
| Stable local intent to dispatch with a ready provider | p95 under 100 ms |
| Complete streamed action to dispatch with all prerequisites met | p95 under 30 ms |
| Relevant screen event to eligible next action | p95 under 100 ms |
| Stale, duplicate or unauthorized actions in replay tests | Zero |
| Physical pointer movement by Dive in independent mode | Zero throughout each action |

Measure recognition latency separately from dispatch. A fast callback does not compensate for a slow transcript. Report time to the first useful visible effect alongside total verified completion.

### Build order

| Phase | Deliverable | Gate before enabling by default |
|---|---|---|
| 0 | Record baseline replays and trace timings | Reproduce the speech, missing composer and slow verification cases |
| 1 | Concurrent readiness, screen preparation and local routing | Invalid accounts, expired sessions and missing models produce zero desktop actions |
| 2 | Streaming executor behind per-provider flags | Split JSON, duplicate records, disconnects, focus loss and late responses cannot trigger stale effects |
| 3 | Adaptive steering and task records | Replay pauses, corrections, “send”, “after that” and interruptions without losing clauses or duplicating tasks |
| 4 | Targeted UIA queries, event-driven waits and background checks | Fewer model calls without lower completion accuracy or false success reports |
| 5 | Dive Lens and bounded gestures | Pass mixed-DPI, pointer isolation, cancellation and held-input release tests |
| 6 | Optional speaker filtering, spoken feedback and learned ranking | Demonstrate improvement over the default build on ordinary laptops before offering downloads |

Start each phase in observation mode where feasible. Compare proposed decisions against the existing runner without dispatching twice. Keep a switch back to buffered execution for providers that regress. Preserve Stop, readiness and authorization checks in every mode.

### Experiments worth keeping separate

**GS1-0.8B.** Replay the same candidate lists through Rust rules, GS1 and the selected provider. Compare correct selections, mistaken high-confidence choices, abstentions, memory, power and total latency including model load. Include tasks where the right control is absent. Calibrate thresholds on held-out apps. Verify support for the specialized decision head before considering a Rust port or quantization.

**Native duplex models.** Test interrupt recovery, conversation quality and audio privacy separately from desktop task accuracy. Specialized server timings are not laptop targets. Keep remote audio off unless explicitly enabled. Do not require an extra server for everyday use.

## Research notes

| Source | What to inspect |
|---|---|
| MiniSkydive · [paper](https://arxiv.org/pdf/2612.35593) · [Windows client](https://github.com/MiG-NJU/MiniSkydive/blob/main/windows/miniskydive_win.py) · [demos](https://miniskydive.github.io/) | Streaming command boundaries, background planning, session recall and a benchmark clock that keeps moving |
| Skydive-Neo · [paper](https://arxiv.org/pdf/2612.36607) | Overlap perception with speech and separate stable from changing context. Its inference cache requires model-server access. |
| AmphionLive · [repository](https://github.com/AmphionTeam/AmphionLive) · [interruption replay tests](https://github.com/AmphionTeam/AmphionLive/blob/main/model_serving/tests/test_replay_barge_in.py) | Recover interrupted speech, separate listening from speaking and keep tools responsive |
| GS1 · [decision model](https://github.com/bigai-nlco/GS1) · [latency methodology](https://github.com/bigai-nlco/GS1/blob/main/benchmark/latency.md) | Finite choices, uncertainty and deferral. Published CUDA results require separate CPU testing. |
| QwenDive · [architecture](https://github.com/SSS-Sunshine/QwenDive/blob/main/docs/ARCHITECTURE.md) · [audio](https://github.com/SSS-Sunshine/QwenDive/blob/main/client/edge_audio.py) · [gestures](https://github.com/SSS-Sunshine/QwenDive/blob/main/client/gestures.py) | Visual selection, speaker enrollment, focus guards and input cleanup |

These are design references. Check code licenses, notices, model terms and redistribution rights separately before importing code or shipping weights.
