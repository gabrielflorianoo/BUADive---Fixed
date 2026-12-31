use crate::corrector::ContextSpeechCorrector;
use crate::TranscribeEngine;
use crate::precise::PreciseWorker;
use crate::resampler::Resampler16k;
use crate::ring::AudioRingBuffer;
use crate::silero::VadEngine;
use crate::speaker::{SpeakerProfile, SpeakerVerifier};
use crate::speech_out::SpeechFeedbackGuard;
use crate::steerer::{classify_speech_signal, IncrementalWordSteerer, SteerDecision};
use anyhow::{anyhow, Result};
use buadive_core::{SteerEvent, SteerSignal, SteeringHub, VoiceConfig};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use parking_lot::RwLock;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Default)]
pub struct VoiceUiState {
    pub ready: bool,
    pub listening: bool,
    pub mic_name: String,
    pub backend_label: String,
    pub partial_transcript: String,
    pub last_heard: String,
    pub rms_level: f32,
    pub waveform: [f32; 16],
    pub last_error: Option<String>,
}

enum VoiceCmd {
    Reload(VoiceConfig),
    StartListening,
    StopListening,
    SetDevice(Option<String>),
    Shutdown,
}

/// Enumerates all Windows WASAPI input microphones (deduplicated, with the system default listed first).
pub fn list_input_devices() -> Vec<String> {
    let host = cpal::default_host();
    let default_name = host
        .default_input_device()
        .and_then(|d| d.name().ok());
    let mut names = Vec::new();
    if let Some(ref def) = default_name {
        names.push(def.clone());
    }
    if let Ok(devs) = host.input_devices() {
        for d in devs {
            if let Ok(name) = d.name() {
                if !name.trim().is_empty() && !names.iter().any(|existing| existing == &name) {
                    names.push(name);
                }
            }
        }
    }
    names
}

fn select_input_device(preferred: Option<&str>) -> Result<cpal::Device> {
    let host = cpal::default_host();
    if let Some(target) = preferred.map(str::trim).filter(|s| !s.is_empty()) {
        if let Ok(devs) = host.input_devices() {
            for d in devs {
                if d.name().ok().as_deref() == Some(target) {
                    return Ok(d);
                }
            }
        }
        tracing::warn!(
            "Preferred microphone {:?} not found; falling back to system default",
            target
        );
    }
    host.default_input_device()
        .ok_or_else(|| anyhow!("no default microphone found"))
}

/// Manages true always-listening local WASAPI microphone capture, anti-aliased 16 kHz resampling,
/// local streaming STT, pre-speech buffered VAD,
/// and live ~3-word mid-flight steering into `SteeringHub`.
#[derive(Clone)]
pub struct VoiceEngine {
    tx: mpsc::Sender<VoiceCmd>,
    ui_state: Arc<RwLock<VoiceUiState>>,
    listening_flag: Arc<AtomicBool>,
    corrector: ContextSpeechCorrector,
    speech_guard: SpeechFeedbackGuard,
}

impl VoiceEngine {
    pub fn start(cfg: VoiceConfig, hub: SteeringHub) -> Self {
        let (tx, rx) = mpsc::channel::<VoiceCmd>();
        let ui_state = Arc::new(RwLock::new(VoiceUiState {
            backend_label: "Initializing local STT...".into(),
            ..Default::default()
        }));
        let listening_flag = Arc::new(AtomicBool::new(false));
        let corrector = ContextSpeechCorrector::new();
        let speech_guard = SpeechFeedbackGuard::new(cfg.feedback_mode);

        let ui_bg = Arc::clone(&ui_state);
        let flag_bg = Arc::clone(&listening_flag);
        let corr_bg = corrector.clone();
        let guard_bg = speech_guard.clone();
        std::thread::Builder::new()
            .name("buadive-voice-worker".into())
            .spawn(move || {
                run_voice_worker(cfg, hub, rx, ui_bg, flag_bg, corr_bg, guard_bg);
            })
            .ok();

        Self {
            tx,
            ui_state,
            listening_flag,
            corrector,
            speech_guard,
        }
    }

    pub fn corrector(&self) -> &ContextSpeechCorrector {
        &self.corrector
    }

    pub fn speech_guard(&self) -> &SpeechFeedbackGuard {
        &self.speech_guard
    }

    pub fn reload(&self, config: VoiceConfig) {
        let _ = self.tx.send(VoiceCmd::Reload(config));
    }

    pub fn start_listening(&self) {
        self.listening_flag.store(true, Ordering::SeqCst);
        let _ = self.tx.send(VoiceCmd::StartListening);
    }

    pub fn stop_listening(&self) {
        self.listening_flag.store(false, Ordering::SeqCst);
        let _ = self.tx.send(VoiceCmd::StopListening);
    }

    /// Preserve the current listening state when selecting an input device.
    pub fn set_input_device(&self, device_name: Option<String>) {
        let _ = self.tx.send(VoiceCmd::SetDevice(device_name));
    }

    pub fn toggle_listening(&self) -> bool {
        if self.is_listening() {
            self.stop_listening();
            false
        } else {
            self.start_listening();
            true
        }
    }

    pub fn is_listening(&self) -> bool {
        self.listening_flag.load(Ordering::SeqCst)
    }

    pub fn ui_state(&self) -> VoiceUiState {
        self.ui_state.read().clone()
    }

    pub fn shutdown(&self) {
        self.listening_flag.store(false, Ordering::SeqCst);
        let _ = self.tx.send(VoiceCmd::Shutdown);
    }
}

fn run_voice_worker(
    cfg: VoiceConfig,
    hub: SteeringHub,
    cmd_rx: mpsc::Receiver<VoiceCmd>,
    ui: Arc<RwLock<VoiceUiState>>,
    listening_flag: Arc<AtomicBool>,
    corrector: ContextSpeechCorrector,
    speech_guard: SpeechFeedbackGuard,
) {
    let mut cfg = cfg;
    loop {
        let Some(next) =
            run_with_config(&cfg, &hub, &cmd_rx, &ui, &listening_flag, &corrector, &speech_guard)
        else {
            break;
        };
        cfg = next;
    }
}

fn run_with_config(
    cfg: &VoiceConfig,
    hub: &SteeringHub,
    cmd_rx: &mpsc::Receiver<VoiceCmd>,
    ui: &Arc<RwLock<VoiceUiState>>,
    listening_flag: &Arc<AtomicBool>,
    corrector: &ContextSpeechCorrector,
    speech_guard: &SpeechFeedbackGuard,
) -> Option<VoiceConfig> {
    speech_guard.set_mode(cfg.feedback_mode);
    let profile = SpeakerProfile::load(&SpeakerProfile::default_path());
    let speaker_verifier = SpeakerVerifier::new(
        cfg.speaker_filter_enabled,
        cfg.speaker_threshold,
        profile,
    );
    let mut engine: Option<TranscribeEngine> = None;
    if cfg.enabled {
        match TranscribeEngine::load(
            Path::new(&cfg.transcribe_dll_path),
            Path::new(&cfg.stt_model_path),
            cfg.n_threads,
            cfg.use_vulkan,
        ) {
            Ok(eng) => {
                let label = format!("{} ({})", eng.model_label(), eng.version());
                tracing::info!("Local STT ready: {}", label);
                let mut st = ui.write();
                st.ready = true;
                st.backend_label = label;
                st.last_error = None;
                engine = Some(eng);
            }
            Err(e) => {
                tracing::warn!("Local STT unavailable (text steering still active): {e:#}");
                let mut st = ui.write();
                st.ready = false;
                st.backend_label = "Text mode (local STT model/DLL unavailable)".into();
                st.last_error = Some(format!("{e:#}"));
            }
        }
    } else {
        let mut st = ui.write();
        st.backend_label = "Voice disabled in settings".into();
    }

    // Loads in the background. Vosk answers alone until it is ready or if it is missing.
    let mut precise = match engine {
        Some(TranscribeEngine::Vosk(_)) if cfg.cloud_transcription && !cfg.openrouter_api_key.trim().is_empty() => {
            ui.write().backend_label = "Português (Brasil) · Whisper na nuvem".into();
            let ui = Arc::clone(ui);
            PreciseWorker::cloud(&cfg.openrouter_api_key, move |answer| {
                let mut st = ui.write();
                match answer {
                    Ok(ms) => {
                        st.backend_label = format!("Português (Brasil) · Whisper na nuvem ({:.1} s)", ms as f64 / 1000.0);
                        st.last_error = None;
                    }
                    Err(why) => st.last_error = Some(why),
                }
            })
        }
        Some(TranscribeEngine::Vosk(_)) => {
            let ui = Arc::clone(ui);
            PreciseWorker::start(
                Path::new(&cfg.vad_model_path).with_file_name(buadive_core::config::PT_PRECISE_MODEL),
                move || ui.write().backend_label = "Português (Brasil) · alta precisão".into(),
            )
        }
        _ => None,
    };

    let mut steerer = IncrementalWordSteerer::new(cfg.steer_word_stride);
    // The precise pass starts at the first short pause, so a longer silence limit
    // stops cutting people off mid-sentence without making them wait for it.
    let silence_ms = cfg.vad_silence_ms.max(if precise.is_some() { 640 } else { 0 });
    let mut vad = VadEngine::load_or_fallback(
        Path::new(&cfg.vad_model_path),
        silence_ms.clamp(380, 1100),
        32,
    );

    let mut selected_device: Option<String> = cfg.input_device.clone();

    // Auto-start true always-listening mode as soon as local STT is ready!
    if engine.is_some() && cfg.always_listening {
        listening_flag.store(true, Ordering::SeqCst);
    }

    loop {
        if listening_flag.load(Ordering::SeqCst) {
            let Some(ref mut stt) = engine else {
                listening_flag.store(false, Ordering::SeqCst);
                continue;
            };

            steerer.reset();
            vad.reset();
            {
                let mut st = ui.write();
                st.listening = true;
                st.partial_transcript.clear();
                st.last_error = None;
            }

            let res = run_continuous_listening(
                stt,
                precise.as_mut(),
                &mut steerer,
                &mut vad,
                &hub,
                &ui,
                &listening_flag,
                &cmd_rx,
                &mut selected_device,
                cfg.contextual_correction,
                corrector,
                &speaker_verifier,
                speech_guard,
            );

            stt.reset();
            match res {
                Ok(ListenExit::Reload(cfg)) => return Some(cfg),
                Ok(ListenExit::Shutdown) => {
                    let mut st = ui.write();
                    st.listening = false;
                    st.rms_level = 0.0;
                    st.waveform = [0.0; 16];
                    break;
                }
                Ok(ListenExit::SwitchDevice) => {
                    // Immediately re-enter the loop with the newly selected microphone!
                    continue;
                }
                Ok(ListenExit::Muted) => {
                    let mut st = ui.write();
                    st.listening = false;
                    st.rms_level = 0.0;
                    st.waveform = [0.0; 16];
                }
                Err(e) => {
                    tracing::error!("Always-listening mic stream error: {e:#}");
                    {
                        let mut st = ui.write();
                        st.listening = false;
                        st.rms_level = 0.0;
                        st.waveform = [0.0; 16];
                        st.last_error = Some(format!("Mic error: {e:#}"));
                    }
                    // If user did not mute, retry cleanly after a short backoff (e.g. USB mic reconnect)
                    if listening_flag.load(Ordering::SeqCst) {
                        std::thread::sleep(Duration::from_secs(2));
                    }
                }
            }
            continue;
        }

        // Idle / muted: block on commands with 0% CPU usage
        match cmd_rx.recv() {
            Ok(VoiceCmd::Reload(cfg)) => return Some(cfg),
            Ok(VoiceCmd::Shutdown) | Err(_) => break,
            Ok(VoiceCmd::StartListening) => {
                if engine.is_some() {
                    listening_flag.store(true, Ordering::SeqCst);
                } else {
                    listening_flag.store(false, Ordering::SeqCst);
                }
            }
            Ok(VoiceCmd::SetDevice(dev)) => {
                selected_device = dev;
            }
            Ok(VoiceCmd::StopListening) => {
                listening_flag.store(false, Ordering::SeqCst);
                let mut st = ui.write();
                st.listening = false;
                st.rms_level = 0.0;
                st.waveform = [0.0; 16];
            }
        }
    }
    None
}

enum ListenExit {
    Reload(VoiceConfig),
    Muted,
    SwitchDevice,
    Shutdown,
}

/// Always use Windows WASAPI's native `default_input_config()` (e.g. 44.1 kHz or 48 kHz)
/// and resample cleanly with `Resampler16k`. Never override rate/channels on WASAPI shared mode!
fn open_default_input_config(
    device: &cpal::Device,
) -> Result<(cpal::StreamConfig, cpal::SampleFormat)> {
    let def = device.default_input_config()?;
    let fmt = def.sample_format();
    Ok((def.into(), fmt))
}

fn build_resampled_input_stream(
    device: &cpal::Device,
    stream_cfg: &cpal::StreamConfig,
    sample_fmt: cpal::SampleFormat,
    pcm_tx: mpsc::SyncSender<Vec<f32>>,
) -> Result<cpal::Stream> {
    let src_rate = stream_cfg.sample_rate.0;
    let channels = stream_cfg.channels as usize;
    let err_fn = |err| tracing::warn!("cpal audio input error: {err}");

    let stream = match sample_fmt {
        cpal::SampleFormat::F32 => {
            let mut resampler = Resampler16k::new(src_rate, channels);
            device.build_input_stream(
                stream_cfg,
                move |data: &[f32], _| {
                    let mono16 = resampler.push_interleaved(data);
                    if !mono16.is_empty() {
                        if pcm_tx.try_send(mono16).is_err() { sound_was_lost(); }
                    }
                },
                err_fn,
                None,
            )?
        }
        cpal::SampleFormat::I16 => {
            let mut resampler = Resampler16k::new(src_rate, channels);
            device.build_input_stream(
                stream_cfg,
                move |data: &[i16], _| {
                    let f32s: Vec<f32> = data.iter().map(|&s| s as f32 / 32768.0).collect();
                    let mono16 = resampler.push_interleaved(&f32s);
                    if !mono16.is_empty() {
                        if pcm_tx.try_send(mono16).is_err() { sound_was_lost(); }
                    }
                },
                err_fn,
                None,
            )?
        }
        cpal::SampleFormat::U16 => {
            let mut resampler = Resampler16k::new(src_rate, channels);
            device.build_input_stream(
                stream_cfg,
                move |data: &[u16], _| {
                    let f32s: Vec<f32> = data
                        .iter()
                        .map(|&s| (s as f32 - 32768.0) / 32768.0)
                        .collect();
                    let mono16 = resampler.push_interleaved(&f32s);
                    if !mono16.is_empty() {
                        if pcm_tx.try_send(mono16).is_err() { sound_was_lost(); }
                    }
                },
                err_fn,
                None,
            )?
        }
        other => return Err(anyhow!("unsupported mic sample format {:?}", other)),
    };
    Ok(stream)
}

/// Runs ONE continuous always-listening mic session across unlimited utterances until muted, device-switched, or shutdown.
#[allow(clippy::too_many_arguments)]
fn run_continuous_listening(
    stt: &mut TranscribeEngine,
    mut precise: Option<&mut PreciseWorker>,
    steerer: &mut IncrementalWordSteerer,
    vad: &mut VadEngine,
    hub: &SteeringHub,
    ui: &Arc<RwLock<VoiceUiState>>,
    listening_flag: &Arc<AtomicBool>,
    cmd_rx: &mpsc::Receiver<VoiceCmd>,
    selected_device: &mut Option<String>,
    contextual_correction: bool,
    corrector: &ContextSpeechCorrector,
    speaker_verifier: &SpeakerVerifier,
    speech_guard: &SpeechFeedbackGuard,
) -> Result<ListenExit> {
    let device = select_input_device(selected_device.as_deref())?;
    let dev_name = device.name().unwrap_or_else(|_| "Default Mic".into());
    let (stream_cfg, sample_fmt) = open_default_input_config(&device)?;
    let src_rate = stream_cfg.sample_rate.0;
    let channels = stream_cfg.channels as usize;

    tracing::info!(
        "Always-listening mic started: {} ({}Hz, {}ch, {:?})",
        dev_name,
        src_rate,
        channels,
        sample_fmt
    );
    ui.write().mic_name = dev_name;

    // About 20 s of 10 ms callbacks. A slow CPU may fall behind while recognizing, and
    // a full queue silently drops the user's words.
    let (pcm_tx, pcm_rx) = mpsc::sync_channel::<Vec<f32>>(2048);
    let stream = build_resampled_input_stream(&device, &stream_cfg, sample_fmt, pcm_tx)?;
    stream.play()?;

    let mut acc: Vec<f32> = Vec::with_capacity(4096);
    // Ephemeral timestamped ring buffer (~1.5s) replays only unconsumed frames across barge-in boundaries
    let mut ring = AudioRingBuffer::new(48);
    let mut utterance_pcm: Vec<f32> = Vec::with_capacity(16_000);
    // Every frame of the phrase, pauses included, for the precise pass.
    let mut phrase: Vec<f32> = Vec::with_capacity(64_000);
    let mut opening = Opening::default();
    let mut pieces = Pieces::default();
    let mut voiced_frames = 0usize;
    let session_clock = Instant::now();
    let session = crate::steerer::next_session();
    let mut utterance = session;
    let mut utterance_onset_ms: Option<u64> = None;
    let mut sent_partial = String::new();
    let mut speech_epoch = hub.cancel_epoch();
    let mut stream_active = false;
    let mut last_partial = String::new();
    let mut speech_frames = 0usize;
    let mut quiet_frames = 0usize;
    let mut last_voice = Instant::now();
    let mut exit_reason = ListenExit::Muted;
    let silence_limit = vad.silence_limit_frames();

    while listening_flag.load(Ordering::SeqCst) {
        let mut switch_now = false;
        while let Ok(c) = cmd_rx.try_recv() {
            match c {
                VoiceCmd::Reload(cfg) => return Ok(ListenExit::Reload(cfg)),
                VoiceCmd::Shutdown => {
                    exit_reason = ListenExit::Shutdown;
                    listening_flag.store(false, Ordering::SeqCst);
                }
                VoiceCmd::StopListening => {
                    exit_reason = ListenExit::Muted;
                    listening_flag.store(false, Ordering::SeqCst);
                }
                VoiceCmd::SetDevice(dev) => {
                    *selected_device = dev;
                    exit_reason = ListenExit::SwitchDevice;
                    switch_now = true;
                }
                VoiceCmd::StartListening => {}
            }
        }
        if switch_now || !listening_flag.load(Ordering::SeqCst) {
            break;
        }

        let chunk = match pcm_rx.recv_timeout(Duration::from_millis(35)) {
            Ok(c) => c,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };

        acc.extend_from_slice(&chunk);
        while acc.len() >= 512 {
            let frame: Vec<f32> = acc.drain(..512).collect();
            let (voiced, rms, _prob, ended) = vad.process(&frame);
            let now_ms = session_clock.elapsed().as_millis() as u64;
            let frame_seq = ring.push(now_ms, rms, voiced, frame.clone());

            {
                let mut st = ui.write();
                st.rms_level = rms;
                st.waveform.rotate_left(1);
                st.waveform[15] = (rms * 32.0).clamp(0.06, 1.0);
            }

            if !stream_active {
                if voiced {
                    // Cancel any active spoken feedback immediately on user barge-in!
                    speech_guard.cancel_on_barge_in();
                    stt.begin_stream()?;
                    stream_active = true;
                    utterance = crate::steerer::next_session();
                    utterance_onset_ms = Some(now_ms);
                    utterance_pcm.clear();
                    phrase.clear();
                    voiced_frames = 0;
                    opening = Opening::default();
                    pieces = Pieces::default();
                    sent_partial.clear();
                    speech_epoch = hub.cancel_epoch();
                    steerer.reset();
                    last_partial.clear();
                    speech_frames = 0;
                    quiet_frames = 0;

                    // Replay ONLY unconsumed ring frames (up to 14 frames / ~448ms) so opening
                    // interruption syllables ("no, Ahmed") are never clipped or double-fed!
                    let lead = ring.take_unconsumed_pcm(14);
                    if !lead.is_empty() {
                        if utterance_pcm.len() < 48_000 {
                            utterance_pcm.extend_from_slice(&lead);
                        }
                        phrase.extend_from_slice(&lead);
                        voiced_frames += 1;
                        stt.feed_voiced(&lead, true)?;
                        // Current frame was included in `lead`, skip feeding it twice!
                        speech_frames += 1;
                        quiet_frames = 0;
                        continue;
                    }
                } else {
                    continue;
                }
            }

            speech_frames += 1;
            let gap = quiet_frames;
            if voiced {
                quiet_frames = 0;
                last_voice = Instant::now();
            } else {
                quiet_frames += 1;
            }
            // 192 ms of quiet after it.
            if quiet_frames == 6 && lone_stop_word(&last_partial) {
                hub.request_cancel();
            }
            ring.mark_consumed(frame_seq);
            phrase.extend_from_slice(&frame);
            voiced_frames += usize::from(voiced);
            if quiet_frames == EARLY_PASS_FRAMES
                && voiced_frames >= MIN_VOICED_FRAMES
                && matches!(stt, TranscribeEngine::Vosk(_))
                && !last_partial.is_empty()
            {
                // Read the screen while the phrase is still being finished.
                hub.send(SteerEvent::speech_pause(last_partial.clone()));
            }
            // "Eu já falei para você parar": a short pause is enough. Waiting for the full one and
            // for the precise model would leave the agent working meanwhile. "Para" alone may
            // still become "para o João", so it waits.
            if quiet_frames == COMMAND_PAUSE_FRAMES && last_partial.split_whitespace().count() >= 2 && buadive_core::speech::is_stop_all(&last_partial)
                && !buadive_core::speech::no_may_go_on(&last_partial)
            {
                tracing::info!("Voice stop at a pause: {:?}", last_partial);
                hub.request_cancel();
            }
            let mut command_done = false;
            if let Some(worker) = precise.as_deref_mut().filter(|w| w.available()) {
                if opening.checking {
                    // The precise model is reading the part of the sentence said so far.
                    if let Some(text) = worker.peek().map(|t| as_meant(&pieces.with(t))) {
                        tracing::info!("Heard so far: {text:?}");
                        opening.answer(&text, phrase.len());
                        worker.cancel();
                    }
                } else if quiet_frames >= COMMAND_PAUSE_FRAMES {
                    // "Abra a calculadora" needs no more words. Longer requests get the full pause.
                    if let Some(text) = worker.peek().map(|t| as_meant(&pieces.with(t))) {
                        command_done = buadive_core::portuguese::is_complete_command(&text);
                        if !command_done {
                            // Probably the end. Begin now, and let the full pause confirm it.
                            opening.paused(&text);
                        }
                    }
                }
                if voiced && !opening.checking {
                    // Still talking: the early attempt is missing words. After a real pause what
                    // was said before it stands, and is not read again with what follows.
                    if gap > 0 { pieces.reading &= gap >= PIECE_PAUSE_FRAMES; }
                    if !pieces.reading {
                        worker.cancel();
                    } else if let Some(text) = worker.peek().map(str::to_owned) {
                        if pieces.keep(&text) { tracing::info!("Read up to the pause: {:?}", pieces.text); }
                        worker.cancel();
                    }
                } else if quiet_frames == EARLY_PASS_FRAMES && voiced_frames >= MIN_VOICED_FRAMES {
                    opening.checking = false;
                    pieces.read_to(phrase.len());
                    worker.submit(&phrase[pieces.from..], corrector.vocabulary())?;
                }
            }
            if voiced && utterance_pcm.len() < 48_000 {
                utterance_pcm.extend_from_slice(&frame);
            }

            {
                let text = stt.feed_voiced(&frame, voiced)?;
                let trimmed = text.trim();
                opening.unchanged += 1;
                if !trimmed.is_empty() && trimmed != last_partial {
                    opening.unchanged = 0;
                    if last_partial.is_empty() && matches!(stt, TranscribeEngine::Vosk(_)) {
                        // The first word: open the connection to the model and wake the browser, which
                        // takes a second to begin telling about its page.
                        hub.send(SteerEvent::speech_pause(trimmed));
                    }
                    last_partial = trimmed.to_string();
                    ui.write().partial_transcript = last_partial.clone();

                    // Instant voice abort command while an agent task is running (bypasses speaker & echo filters)
                    if is_cancel_command(&last_partial) && !lone_stop_word(&last_partial) || stops_already(&last_partial) {
                        tracing::info!("Voice cancel keyword detected: {:?}", last_partial);
                        hub.request_cancel();
                    } else if !matches!(stt, TranscribeEngine::Vosk(_))
                        && !speech_guard.is_likely_self_echo(&last_partial, false)
                        && speech_epoch == hub.cancel_epoch()
                    {
                        // Only legacy engines dispatch provisional commands. Portuguese
                        // hypotheses stay on screen until the final speaker/echo checks.
                        let corrected_out = if contextual_correction {
                            corrector.correct(&last_partial)
                        } else {
                            crate::corrector::CorrectionOutcome {
                                raw_transcript: last_partial.clone(),
                                corrected: last_partial.clone(),
                                applied_replacements: Vec::new(),
                            }
                        };
                        loop {
                            let (decision, signal) =
                                steerer.on_partial_adaptive(&corrected_out.corrected, false);
                            match decision {
                                SteerDecision::Stop { .. } => {
                                    hub.request_cancel();
                                    break;
                                }
                                SteerDecision::Hold { raw } => {
                                    hub.set_paused(true);
                                    let mut ev = SteerEvent::voice_partial(raw.clone(), raw, 1)
                                        .in_session(session)
                                        .in_utterance(utterance)
                                        .with_revision(steerer.revision())
                                        .with_signal(SteerSignal::Hold)
                                        .with_raw_transcript(corrected_out.raw_transcript.clone());
                                    if let Some(onset) = utterance_onset_ms {
                                        ev = ev.with_speech_onset_ms(onset);
                                    }
                                    hub.send(ev);
                                    break;
                                }
                                SteerDecision::PrepareSession { raw } => {
                                    let mut ev = SteerEvent::prepare_session(raw)
                                        .in_session(session)
                                        .in_utterance(utterance);
                                    if let Some(onset) = utterance_onset_ms {
                                        ev = ev.with_speech_onset_ms(onset);
                                    }
                                    hub.send(ev);
                                    break;
                                }
                                SteerDecision::EmitPartial {
                                    full,
                                    delta,
                                    word_count,
                                    ..
                                } => {
                                    tracing::info!(
                                        "Voice steer ({} words, {:?}): full={:?} delta={:?}",
                                        word_count,
                                        signal,
                                        full,
                                        delta
                                    );
                                    sent_partial = full.clone();
                                    let mut ev = SteerEvent::voice_partial(full, delta, word_count)
                                        .in_session(session)
                                        .in_utterance(utterance)
                                        .with_revision(steerer.revision())
                                        .with_signal(signal)
                                        .with_raw_transcript(corrected_out.raw_transcript.clone());
                                    if let Some(onset) = utterance_onset_ms {
                                        ev = ev.with_speech_onset_ms(onset);
                                    }
                                    hub.send(ev);
                                }
                                SteerDecision::None | SteerDecision::Finalize { .. } => break,
                            }
                        }
                    }
                }
            }

            if matches!(stt, TranscribeEngine::Vosk(_)) {
                if voiced {
                    if let Some(worker) = precise.as_deref_mut().filter(|w| w.available() && !w.pending()) {
                        if (!worker.is_cloud() || phrase.len() >= opening.checked + 16_000) && opening.should_check(&last_partial, phrase.len()) {
                            worker.submit(&phrase[pieces.from..], corrector.vocabulary())?;
                        }
                    }
                }
                let mut heard: Vec<SteerEvent> = Vec::new();
                while let Some(command) = opening.next(&last_partial, voiced) {
                    heard.push(SteerEvent::first_step(command));
                }
                heard.extend(opening.next_parts());
                heard.extend(opening.typing.take().map(|(site, words)| SteerEvent::typing(site, words)));
                if voiced {
                    heard.extend(opening.draft(&last_partial, phrase.len()));
                }
                for event in heard {
                    if speech_epoch == hub.cancel_epoch()
                        && !speech_guard.is_likely_self_echo(&event.text, false)
                        && speaker_verifier.verify(&utterance_pcm, false).should_accept_for_capture()
                    {
                        tracing::info!("Heard while the user speaks: {:?}", event.text);
                        hub.send(event.in_session(session).in_utterance(utterance));
                    }
                }
            }

            // Wall-clock gaps between recognizer updates are not pauses. On a
            // loaded CPU, several voiced frames can share the same transcript.
            let mut vad_done = ended || quiet_frames >= silence_limit;
            if vad_done && quiet_frames < UNFINISHED_PAUSE_FRAMES {
                // "Não tire print da" … the rest is about to come.
                let heard = precise.as_deref_mut().and_then(|w| w.peek().map(|t| pieces.with(t)));
                vad_done = !buadive_core::portuguese::is_unfinished(heard.as_deref().unwrap_or(&last_partial));
            }
            let max_len = speech_frames >= 900;
            if vad_done || max_len || command_done {
                let better = match precise.as_deref_mut().filter(|w| w.available()) {
                    // A click or cough is too short to be a word.
                    Some(_) if voiced_frames < MIN_VOICED_FRAMES => Some(String::new()),
                    Some(worker) => {
                        if !worker.pending() || std::mem::take(&mut opening.checking) {
                            worker.submit(&phrase[pieces.from..], corrector.vocabulary())?;
                        }
                        worker.finish(|| listening_flag.load(Ordering::SeqCst)).map(|t| pieces.with(&t))
                    }
                    None => None,
                };
                if !listening_flag.load(Ordering::SeqCst) {
                    break;
                }
                let final_text = match better {
                    Some(text) => text,
                    None => stt.finalize()?,
                };
                let chosen_raw = if final_text.trim().is_empty() && !matches!(stt, TranscribeEngine::Vosk(_)) {
                    last_partial.trim().to_string()
                } else {
                    final_text.trim().to_string()
                };

                if !chosen_raw.is_empty() && !is_filler_noise(&chosen_raw) {
                    let chosen_raw = as_meant(&chosen_raw);
                    let is_stop = is_cancel_command(&chosen_raw) || buadive_core::speech::is_stop_all(&chosen_raw);
                    let spk = speaker_verifier.verify(&utterance_pcm, is_stop);
                    let echo = speech_guard.is_likely_self_echo(&chosen_raw, is_stop);
                    let corr = if contextual_correction {
                        corrector.correct(&chosen_raw)
                    } else {
                        crate::corrector::CorrectionOutcome {
                            raw_transcript: chosen_raw.clone(),
                            corrected: chosen_raw.clone(),
                            applied_replacements: Vec::new(),
                        }
                    };
                    let chosen = as_meant(&corr.corrected);
                    tracing::info!(
                        "Voice utterance finalized: {:?} (speaker={:?}, echo={})",
                        chosen,
                        spk,
                        echo
                    );
                    {
                        let mut st = ui.write();
                        st.last_heard = chosen.clone();
                        st.partial_transcript.clear();
                    }
                    if is_stop {
                        hub.request_cancel();
                    } else if echo || !spk.should_accept_for_capture() {
                        tracing::debug!("Ignored utterance (echo={} speaker={:?})", echo, spk);
                    } else if speech_epoch != hub.cancel_epoch()
                        || same_transcript(&chosen, &sent_partial)
                    {
                        // Stop must also suppress a late confirmation after cancellation.
                    } else if let SteerDecision::Finalize {
                        full, word_count, ..
                    } = steerer.on_final(&chosen)
                    {
                        let sig = classify_speech_signal(&full);
                        let mut ev = SteerEvent::voice_final(full, word_count)
                            .in_session(session)
                            .in_utterance(utterance)
                            .with_revision(steerer.revision() + 1)
                            .with_signal(sig)
                            .with_quiet_ms(last_voice.elapsed().as_millis() as u64)
                            .with_raw_transcript(corr.raw_transcript);
                        if let Some(onset) = utterance_onset_ms {
                            ev = ev.with_speech_onset_ms(onset);
                        }
                        hub.send(ev);
                    }
                } else {
                    ui.write().partial_transcript.clear();
                }

                // Reset ONLY this utterance and STAY ALWAYS LISTENING!
                stt.reset();
                steerer.reset();
                vad.reset_utterance();
                utterance_pcm.clear();
                utterance_onset_ms = None;
                last_partial.clear();
                stream_active = false;
                speech_frames = 0;
                quiet_frames = 0;
            }
        }
    }

    drop(stream);
    Ok(exit_reason)
}

/// 192 ms of quiet: long enough to skip the gaps between syllables.
const EARLY_PASS_FRAMES: usize = 6;
/// 384 ms of quiet ends a phrase that already is a whole command.
const COMMAND_PAUSE_FRAMES: usize = 12;
/// 1.6 s of quiet when the last word clearly needs another one.
const UNFINISHED_PAUSE_FRAMES: usize = 50;
/// 128 ms of voice, shorter than any spoken command.
const MIN_VOICED_FRAMES: usize = 4;

/// 288 ms of quiet in the middle of a sentence: between two clauses, not inside a word.
const PIECE_PAUSE_FRAMES: usize = 9;

/// The sentence up to its last pause, which is read only once. Without this, the last word of a
/// long sentence was waited for as long as it takes to read all of it, and on an old processor
/// that is longer than the answer of the model.
#[derive(Default)]
struct Pieces {
    text: String,
    /// Where the part that still has to be read begins, in samples.
    from: usize,
    /// Where the reading that began at the last pause ends.
    to: usize,
    /// That reading goes on although the user speaks again.
    reading: bool,
}

impl Pieces {
    fn read_to(&mut self, end: usize) {
        (self.to, self.reading) = (end, true);
    }

    /// All of the sentence, given what the rest of it says.
    fn with(&self, rest: &str) -> String {
        crate::precise::join(&self.text, rest)
    }

    /// Takes over what was read up to the pause. Not if it is too short to be read well on its
    /// own, or if the speaker only stopped to think: "manda para o … João".
    fn keep(&mut self, text: &str) -> bool {
        const LEAST: usize = 19_200;
        // A bit of the pause goes with the next part.
        const QUIET: usize = 2_400;
        self.reading = false;
        if self.to < self.from + LEAST || text.split_whitespace().count() < 2 || buadive_core::portuguese::is_unfinished(text) {
            return false;
        }
        self.text = self.with(text);
        self.from = self.to - QUIET;
        true
    }
}

/// Parts of the current sentence that run before it ends.
#[derive(Default)]
struct Opening {
    /// Parts already sent.
    sent: usize,
    /// Frames since the live text last changed.
    unchanged: usize,
    /// The precise model is reading what was said so far.
    checking: bool,
    checks: usize,
    /// Audio that the last check covered, in samples.
    checked: usize,
    /// Audio time that the last check took, and where it ended, in samples.
    cost: usize,
    answered: usize,
    /// Settled parts, as heard by the precise model.
    steps: Vec<String>,
    /// A name that may still grow, and how much audio the check that heard it covered.
    growing: Option<(String, usize)>,
    /// Complete parts of any kind, for the agent to think about, and how many it already has.
    parts: Vec<buadive_core::speech::Part>,
    /// Parts in the check before, to send only what two checks heard alike.
    before: Vec<String>,
    parts_sent: usize,
    /// Something in the sentence is an order or a question.
    asked: bool,
    /// What the precise model heard last.
    heard: String,
    /// Commands that change the view and were sent already, so that none goes twice.
    instant: Vec<String>,
    /// Parts, counted from the start, that the agent was told to get ready for.
    drafted: usize,
    /// How long the part was when it was last drafted, and how often that happened.
    drafted_words: usize,
    drafts: u8,
    /// The search being said: what the last reading held and how many words are shown.
    query: (String, usize),
    /// Words for the search box that are still to be sent.
    typing: Option<(&'static str, String)>,
}

impl Opening {
    /// Live text often mishears names ("petiscos" for "Wikipédia"), so the precise model keeps
    /// reading the sentence while the user talks. It rests between checks for half the time that
    /// one takes, and stops early when the sentence asks for nothing that can run now.
    fn should_check(&mut self, live: &str, samples: usize) -> bool {
        const FIRST: usize = 14_400;
        // Long sentences take longer to read, so they are read less often.
        let more = (samples / 10).max(5_120);
        let dictation = self.checks >= 3 && self.sent == 0 && !self.asked && !buadive_core::portuguese::may_act_early(live);
        if self.checking || self.checks >= 40 || dictation || samples < FIRST || live.split_whitespace().count() < 2
            || samples < self.checked + more || samples < self.answered + self.cost / 2
        {
            return false;
        }
        self.checking = true;
        self.checks += 1;
        self.checked = samples;
        true
    }

    /// The precise model finished reading. `samples` is how much was recorded by now.
    fn answer(&mut self, text: &str, samples: usize) {
        use buadive_core::portuguese::{growing_name, ready_steps};
        self.checking = false;
        self.cost = samples.saturating_sub(self.checked);
        self.answered = samples;
        self.heard = text.to_string();
        self.steps = ready_steps(text, self.sent > 0);
        self.asked |= buadive_core::speech::parts(text).iter().any(|p| p.asks);
        let bare = |t: &str| t.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
        let settled = buadive_core::speech::settled_parts(text);
        // Heard alike twice, or followed by the next request already: its audio is complete then.
        let all = buadive_core::speech::parts(text);
        let alike = settled.iter().enumerate()
            .take_while(|(i, p)| self.before.get(*i).is_some_and(|before| *before == bare(&p.text)) || all.get(i + 1).is_some_and(|next| next.asks))
            .count();
        self.before = settled.iter().map(|p| bare(&p.text)).collect();
        // Words heard the same twice are shown in the search box. The last one may be half said.
        match all.last().and_then(|p| buadive_core::portuguese::search_so_far(&p.text)) {
            Some((site, query)) => {
                let same: Vec<&str> = query.split_whitespace().zip(self.query.0.split_whitespace()).take_while(|(a, b)| a == b).map(|(a, _)| a).collect();
                let kept = same.len().min(query.split_whitespace().count().saturating_sub(1));
                if kept > 0 && kept != self.query.1 {
                    self.typing = Some((site, same[..kept].join(" ")));
                }
                self.query = (query, kept);
            }
            None => self.query = Default::default(),
        }
        if alike > self.parts_sent {
            self.parts = settled[..alike].to_vec();
        }
        // "YouTube" runs once 0.3 s more speech did not turn it into "YouTube Music".
        let name = growing_name(text);
        match (&self.growing, name) {
            (Some((before, heard)), Some(now)) if *before == now => {
                if self.checked >= heard + 4_800 {
                    self.steps.push(now);
                }
            }
            (_, now) => self.growing = now.map(|n| (n, self.checked)),
        }
    }

    /// The user stopped for a moment and the whole recording was read.
    fn paused(&mut self, text: &str) {
        if buadive_core::portuguese::is_unfinished(text) {
            return;
        }
        self.steps = buadive_core::portuguese::paused_steps(text, self.sent > 0);
        self.parts = buadive_core::speech::parts(text);
    }

    /// Parts that the agent does not have yet, each with the sentence up to its end.
    fn next_parts(&mut self) -> Vec<SteerEvent> {
        if self.parts.len() <= self.parts_sent || !self.parts.iter().any(|p| p.asks) {
            return Vec::new();
        }
        let new = (self.parts_sent..self.parts.len()).map(|i| {
            let so_far = buadive_core::speech::join_parts(self.parts[..=i].iter().map(|p| p.text.as_str()));
            SteerEvent::part(self.parts[i].text.clone(), so_far, i)
        }).collect();
        self.parts_sent = self.parts.len();
        new
    }

    /// The next part to run. Live text is trusted only for the name of an app or site and for
    /// whole commands that change the view, never for what to search.
    fn next(&mut self, live: &str, voiced: bool) -> Option<String> {
        use buadive_core::portuguese::{canonical, is_instant, named_app, settled_steps, steps};
        loop {
            let step = self.steps.get(self.sent).cloned().or_else(|| self.next_instant(live)).or_else(|| {
                if self.sent > 0 { return None; }
                let first = settled_steps(live).into_iter().next()
                    .filter(|s| canonical(s).is_some_and(|c| !c.contains('?') && !c.starts_with("search ") && c != "open browser"));
                // 256 ms without a longer name, while the user is still talking.
                first.or_else(|| (voiced && self.unchanged >= 8).then(|| named_app(live)).flatten())
            })?;
            self.sent += 1;
            if is_instant(&step) {
                // The live text and the precise model may split the sentence differently.
                let command = canonical(&step).unwrap_or_default();
                let said = |texts: &[String]| texts.iter().filter(|t| canonical(t).as_deref() == Some(command.as_str())).count();
                let times = said(&steps(live)).max(said(&self.steps)).max(1);
                if self.instant.iter().filter(|c| **c == command).count() >= times {
                    continue;
                }
                self.instant.push(command);
            }
            return Some(step);
        }
    }

    /// A command that changes the view, from the live text. Waiting for the precise model or
    /// for the end of the sentence would only delay it.
    fn next_instant(&self, live: &str) -> Option<String> {
        use buadive_core::portuguese::{is_instant, is_instant_now, steps};
        /// 320 ms in which the words did not change.
        const SAME: usize = 10;
        let all = steps(live);
        let step = all.get(self.sent)?;
        let ready = if self.sent + 1 < all.len() { is_instant(step) } else { self.unchanged >= SAME && is_instant_now(step) };
        ready.then(|| step.clone())
    }

    /// A long request that only the model can do: it gets ready while the user goes on.
    /// One per part, after 2 s of speech.
    fn draft(&mut self, live: &str, samples: usize) -> Option<SteerEvent> {
        use buadive_core::portuguese::{canonical, is_fragment};
        use buadive_core::speech;
        const LEAST: usize = 24_000;
        // Without the precise model the live text has to do.
        const NO_PRECISE: usize = 40_000;
        let text = if !self.heard.is_empty() { self.heard.as_str() } else if samples >= NO_PRECISE { live } else { return None };
        if samples < LEAST || speech::is_stop_all(text) || speech::is_stop_doing(text) {
            return None;
        }
        let parts = speech::parts(text);
        let index = parts.len().checked_sub(1)?;
        let open = &parts[index];
        let length = open.text.split_whitespace().count();
        // Again once much more was said about the same part.
        let grown = index + 1 == self.drafted && length >= self.drafted_words + 4;
        let waits = (index >= self.drafted || grown) && self.drafts < 4 && index >= self.parts_sent && index <= self.parts_sent.max(self.sent);
        if !waits || !open.asks || length < 3 || canonical(&open.text).is_some()
            // "Eu preciso que" says nothing yet.
            || length <= 6 && open.text.split_whitespace().last().is_some_and(|w| ["que", "você", "voce"].contains(&w.to_lowercase().as_str()))
            || is_fragment(&open.text) || speech::closing(&open.text).is_some()
        {
            return None;
        }
        (self.drafted, self.drafted_words, self.drafts) = (index + 1, length, self.drafts + 1);
        let so_far = speech::join_parts(parts.iter().map(|p| p.text.as_str()));
        Some(SteerEvent::draft(open.text.clone(), so_far, index))
    }
}

#[test]
fn a_search_is_shown_as_far_as_it_was_heard_twice() {
    let mut o = Opening::default();
    o.answer("pesquise gatos persas no youtube", 16_000);
    assert_eq!(o.typing, None);
    o.answer("pesquise gatos persas filhotes no youtube", 24_000);
    assert_eq!(o.typing.take(), Some(("youtube", "gatos persas".into())));
}

#[test]
fn a_sentence_is_read_only_from_its_last_pause() {
    let second = 16_000;
    let mut p = Pieces::default();
    p.read_to(2 * second);
    assert!(p.keep("Abra o bloco de notas."));
    assert_eq!((p.from, p.with("E escreva oi.").as_str()), (2 * second - 2_400, "Abra o bloco de notas e escreva oi."));
    // Too short to be read well, and a pause to think.
    p.read_to(3 * second);
    assert!(!p.keep("E escreva."));
    p.read_to(4 * second);
    assert!(!p.keep("E escreva para o"));
    assert_eq!(p.from, 2 * second - 2_400);
    p.read_to(5 * second);
    assert!(p.keep("E escreva para o João."));
    assert_eq!(p.with(""), "Abra o bloco de notas e escreva para o João.");
}

#[test]
fn commands_that_change_the_view_run_as_they_are_said() {
    let mut o = Opening::default();
    assert_eq!(o.next("desce a página", true), None, "the words may still grow");
    o.unchanged = 10;
    assert_eq!(o.next("desce a página", true).as_deref(), Some("desce a página"));
    assert_eq!(o.next("desce a página", true), None, "once only");
    // The precise model hears the same command and it does not run again.
    o.answer("Desce a página e abre uma nova aba", 32_000);
    o.unchanged = 0;
    assert_eq!(o.next("desce a página e abre uma nova aba", true), None);
    o.unchanged = 10;
    assert_eq!(o.next("desce a página e abre uma nova aba", true).as_deref(), Some("abre uma nova aba"));
    // The next order began, so the one before runs without waiting.
    let mut o = Opening::default();
    assert_eq!(o.next("aumenta o volume e depois abre o spotify", true).as_deref(), Some("aumenta o volume"));
    // One word may become anything, and what writes or destroys always waits.
    // "Abaixa o som" may go on with "do vídeo".
    for live in ["desce", "abaixa o som", "aumenta o volume", "cola o texto", "fecha a aba", "salva o arquivo", "aperta enter", "volta a página", "minimiza a janela"] {
        let mut o = Opening::default();
        o.unchanged = 20;
        assert_eq!(o.next(live, true), None, "{live}");
    }
}

#[test]
fn a_long_request_is_prepared_before_it_ends() {
    let second = 16_000;
    let mut o = Opening::default();
    let said = "escreve um e-mail para o meu chefe dizendo que";
    assert!(o.draft(said, second).is_none(), "too soon");
    assert!(o.draft(said, 2 * second).is_none(), "the precise model may still answer");
    let event = o.draft(said, 3 * second).expect("a draft");
    assert_eq!((event.signal, event.revision), (buadive_core::SteerSignal::Draft, 0));
    assert!(o.draft(said, 4 * second).is_none(), "one per part");
    for said in ["Jarvis eu preciso que", "ontem eu fui na padaria com a minha mãe", "para de escrever o e-mail agora", "fecha a aba do youtube agora", "abre o bloco de notas"] {
        assert!(Opening::default().draft(said, 4 * second).is_none(), "{said}");
    }
}

#[test]
fn parts_of_a_sentence_run_before_it_ends() {
    let mut o = Opening::default();
    assert_eq!(o.next("abrir bloco de notas", true), None);
    o.unchanged = 8;
    assert_eq!(o.next("abrir bloco de notas", false), None);
    assert_eq!(o.next("abrir bloco de notas", true).as_deref(), Some("abrir bloco de notas"));
    assert_eq!(o.next("abrir bloco de notas e colar", true), None);
    // A misheard search in the live text never runs.
    assert_eq!(Opening::default().next("procura receita de bolo no youtube e clica", true), None);
}

/// The user's sentence: the live text never contains the names, the precise model does.
#[test]
fn names_run_as_soon_as_the_precise_model_hears_them() {
    let second = 16_000;
    let live = "você poderia abrir este navegador da web que já está";
    let mut o = Opening::default();
    assert!(!o.should_check("você poderia", second / 2), "too short");
    assert!(o.should_check("você poderia abrir", second));
    assert!(!o.should_check("você poderia abrir este", 2 * second), "one at a time");
    o.answer("Você poderia abrir", second + second / 2);
    assert_eq!(o.next(live, true), None);
    assert!(!o.should_check(live, second + second * 5 / 8), "rests for a moment");
    assert!(o.should_check(live, 2 * second));
    o.answer("Você poderia abrir este navegador Brave", 2 * second + 6000);
    assert_eq!(o.next(live, true).as_deref(), Some("você poderia abrir este navegador brave"));
    assert_eq!(o.next(live, true), None);
    assert!(o.should_check(live, 4 * second));
    o.answer("Você poderia abrir este navegador Brave que já está aberto e entrar no site da Wikipédia", 4 * second + 6000);
    assert_eq!(o.next(live, true).as_deref(), Some("entrar no site da wikipédia"));

    // Names that may grow wait for one more check.
    let mut o = Opening::default();
    assert!(o.should_check("abre o youtube", second));
    o.answer("Abre o YouTube", second + 5000);
    assert_eq!(o.next("", true), None);
    assert!(o.should_check("abre o youtube", 2 * second));
    o.answer("Abre o YouTube", 2 * second + 5000);
    assert_eq!(o.next("", true).as_deref(), Some("abre o youtube"));
    assert!(o.should_check("abre o youtube", 3 * second));
    o.answer("Abre o YouTube e procura receita de bolo e clica", 3 * second + 5000);
    assert_eq!(o.next("", true).as_deref(), Some("procura receita de bolo no youtube"));

    // Anything else goes to the agent as soon as the next part begins, or at a pause.
    let mut o = Opening::default();
    assert!(o.should_check("abra o paint e", second));
    // One reading is enough for a part once the next request began.
    o.answer("Abra o Paint e desenhe uma flor", 2 * second);
    assert!(o.next_parts().iter().map(|e| e.text.as_str()).eq(["Abra o Paint"]));
    o.answer("Abra o Paint e desenhe uma flor e pinte ela", 2 * second);
    let parts: Vec<_> = o.next_parts().into_iter().map(|e| (e.text, e.stable_prefix, e.revision)).collect();
    assert_eq!(parts, [("desenhe uma flor".to_string(), "Abra o Paint, desenhe uma flor".to_string(), 1)]);
    assert!(o.next_parts().is_empty());
    o.paused("Abra o Paint e desenhe uma flor e pinte de");
    assert!(o.next_parts().is_empty(), "more words must follow");
    o.paused("Abra o Paint e desenhe uma flor e pinte ela de rosa.");
    assert_eq!(o.next_parts()[0].text, "pinte ela de rosa.");
    // A search runs at the pause too.
    let mut o = Opening::default();
    o.paused("Abre a Wikipédia e pesquisa sobre cachorros.");
    assert_eq!([o.next("", false).unwrap(), o.next("", false).unwrap()], ["abre a wikipédia", "pesquisa sobre cachorros no wikipedia"]);

    // Dictation and small talk stop costing processor time after three checks.
    let (mut o, mut checks) = (Opening::default(), 0);
    for i in 2..40 {
        if o.should_check("hoje eu fui na padaria com a minha mãe", i * second / 2) {
            checks += 1;
            o.answer("Hoje eu fui na padaria com a minha mãe", i * second / 2 + 4000);
        }
    }
    assert_eq!(checks, 3);
}

/// The computer fell behind and a piece of sound was thrown away, which looks like bad hearing.
fn sound_was_lost() {
    static LOST: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = LOST.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if n % 100 == 0 { tracing::warn!("The computer is too slow: {} pieces of sound were lost", n + 1); }
}

fn bare_words(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric() || c.is_whitespace()).collect::<String>().trim().to_ascii_lowercase()
}

/// A word that stops everything alone, and begins "pare a música" or "cancela o timer" just as
/// well. It counts once nothing follows it.
fn lone_stop_word(text: &str) -> bool {
    matches!(bare_words(text).as_str(), "stop" | "cancel" | "abort" | "pare" | "cancele" | "cancela" | "cancelar")
}

fn is_cancel_command(text: &str) -> bool {
    let clean = bare_words(text);
    matches!(clean.as_str(), "stop" | "cancel" | "abort" | "stop now" | "cancel that"
        | "pare" | "pare agora" | "para tudo" | "pare tudo" | "parar tudo" | "cancela tudo" | "cancele tudo" | "cancele" | "cancela" | "cancelar" | "abortar")
}

/// The names as they are written, and without a "não," that only begins the sentence.
fn as_meant(text: &str) -> String {
    let named = buadive_core::speech::fix_names(text);
    let meant = buadive_core::speech::without_opening_no(&named);
    if meant != named { tracing::info!("An order after a \"não\": {named:?}"); }
    meant
}

/// "Pare de fechar" can't turn into anything else, so it stops before the sentence ends.
/// "Não feche…" can: "não feche, minimize".
fn stops_already(partial: &str) -> bool {
    let first = partial.split_whitespace().next().unwrap_or_default().to_lowercase();
    matches!(first.as_str(), "para" | "pare" | "parar") && buadive_core::speech::is_stop_doing(partial)
}

fn same_transcript(a: &str, b: &str) -> bool {
    let normalized = |s: &str| s.trim().trim_end_matches(['.', '?', '!', ',']).to_lowercase();
    normalized(a) == normalized(b)
}

#[test]
fn confirmation_and_stray_speech_do_not_redirect_a_command() {
    assert!(same_transcript("Like this video.", "like this video"));
    assert!(!same_transcript("play this video", "pause this video"));
    assert!(is_cancel_command("Pare agora!"));
    assert!(is_cancel_command("Cancele."));
    assert!(!is_cancel_command("para"));
    assert!(stops_already("pare de fechar") && stops_already("para de fechar as"));
    assert!(!stops_already("para") && !stops_already("para de") && !stops_already("não feche") && !stops_already("para de tocar"));
    assert!(!is_cancel_command("escreva cancelar"));
    assert!(!is_filler_noise("Abra a calculadora"));
    assert!(is_filler_noise("I."));
    assert!(is_filler_noise("Uh, can you"));
    assert!(is_filler_noise("And you know"));
    assert!(!is_filler_noise("Pause."));
    assert!(!is_filler_noise("Open Google Docs"));
}

fn is_filler_noise(text: &str) -> bool {
    !crate::steerer::has_actionable_text(text)
}

/// Live diagnostic probe for `buadive test-mic`: opens default WASAPI input, records `duration_ms`,
/// resamples to 16 kHz, and reports device info, sample count, ambient/peak RMS, and Silero neural VAD probabilities.
pub fn probe_microphone(duration_ms: u64) -> Result<String> {
    let cfg = buadive_core::VoiceConfig::default();
    let host = cpal::default_host();
    let device = host
        .default_input_device()
        .ok_or_else(|| anyhow!("no default microphone found"))?;
    let dev_name = device.name().unwrap_or_else(|_| "Default Mic".into());
    let (stream_cfg, sample_fmt) = open_default_input_config(&device)?;
    let (pcm_tx, pcm_rx) = mpsc::sync_channel::<Vec<f32>>(256);
    let stream = build_resampled_input_stream(&device, &stream_cfg, sample_fmt, pcm_tx)?;
    stream.play()?;

    let mut vad = VadEngine::load_or_fallback(Path::new(&cfg.vad_model_path), 512, 32);
    let mut acc = Vec::new();
    let mut total_samples = 0usize;
    let mut peak_rms = 0.0f32;
    let mut min_rms = f32::MAX;
    let mut peak_prob = 0.0f32;
    let mut voiced_frames = 0usize;
    let mut total_frames = 0usize;
    let started = Instant::now();
    let target = Duration::from_millis(duration_ms.max(300));

    while started.elapsed() < target {
        if let Ok(chunk) = pcm_rx.recv_timeout(Duration::from_millis(40)) {
            total_samples += chunk.len();
            acc.extend_from_slice(&chunk);
            while acc.len() >= 512 {
                let frame: Vec<f32> = acc.drain(..512).collect();
                let (voiced, rms, prob, _) = vad.process(&frame);
                peak_rms = peak_rms.max(rms);
                min_rms = min_rms.min(rms);
                peak_prob = peak_prob.max(prob);
                if voiced {
                    voiced_frames += 1;
                }
                total_frames += 1;
            }
        }
    }
    drop(stream);

    Ok(format!(
        "Device: {} | Native: {}Hz {}ch {:?} | VAD: {} | 16kHz samples: {} ({} frames) | min_rms={:.5} peak_rms={:.5} | peak_speech_prob={:.3} | voiced_frames={}/{}",
        dev_name,
        stream_cfg.sample_rate.0,
        stream_cfg.channels,
        sample_fmt,
        vad.label(),
        total_samples,
        total_frames,
        if min_rms == f32::MAX { 0.0 } else { min_rms },
        peak_rms,
        peak_prob,
        voiced_frames,
        total_frames
    ))
}
