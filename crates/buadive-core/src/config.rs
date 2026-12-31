use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProviderKind {
    Antigravity,
    Codex,
    Claude,
    Cursor,
    OpenCode,
    Grok,
    Kiro,
    Pi,
    OpenAiByok,
    AnthropicByok,
    GeminiByok,
    /// The OpenCode Go subscription over HTTP, without the OpenCode CLI.
    OpenCodeGo,
}

impl ProviderKind {
    pub fn all_byos() -> &'static [ProviderKind] {
        &[
            ProviderKind::Antigravity,
            ProviderKind::Codex,
            ProviderKind::Claude,
            ProviderKind::Cursor,
            ProviderKind::OpenCode,
            ProviderKind::Grok,
            ProviderKind::Kiro,
            ProviderKind::Pi,
        ]
    }

    pub fn all() -> &'static [ProviderKind] {
        &[
            ProviderKind::Antigravity,
            ProviderKind::Codex,
            ProviderKind::Claude,
            ProviderKind::Cursor,
            ProviderKind::OpenCode,
            ProviderKind::Grok,
            ProviderKind::Kiro,
            ProviderKind::Pi,
            ProviderKind::OpenAiByok,
            ProviderKind::AnthropicByok,
            ProviderKind::GeminiByok,
            ProviderKind::OpenCodeGo,
        ]
    }

    pub fn id(&self) -> &'static str {
        match self {
            ProviderKind::Antigravity => "antigravity",
            ProviderKind::Codex => "codex",
            ProviderKind::Claude => "claude",
            ProviderKind::Cursor => "cursor",
            ProviderKind::OpenCode => "opencode",
            ProviderKind::Grok => "grok",
            ProviderKind::Kiro => "kiro",
            ProviderKind::Pi => "pi",
            ProviderKind::OpenAiByok => "openai-byok",
            ProviderKind::AnthropicByok => "anthropic-byok",
            ProviderKind::GeminiByok => "gemini-byok",
            ProviderKind::OpenCodeGo => "opencode-go",
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            ProviderKind::Antigravity => "Antigravity (Gemini)",
            ProviderKind::Codex => "ChatGPT / Codex",
            ProviderKind::Claude => "Claude Code",
            ProviderKind::Cursor => "Cursor",
            ProviderKind::OpenCode => "OpenCode",
            ProviderKind::Grok => "Grok",
            ProviderKind::Kiro => "Kiro",
            ProviderKind::Pi => "Pi",
            ProviderKind::OpenAiByok => "OpenAI (BYOK)",
            ProviderKind::AnthropicByok => "Anthropic (BYOK)",
            ProviderKind::GeminiByok => "Gemini (BYOK)",
            ProviderKind::OpenCodeGo => "OpenCode Go (API)",
        }
    }

    pub fn short_name(&self) -> &'static str {
        match self {
            ProviderKind::Antigravity => "Antigravity",
            ProviderKind::Codex => "Codex",
            ProviderKind::Claude => "Claude",
            ProviderKind::Cursor => "Cursor",
            ProviderKind::OpenCode => "OpenCode",
            ProviderKind::Grok => "Grok",
            ProviderKind::Kiro => "Kiro",
            ProviderKind::Pi => "Pi",
            ProviderKind::OpenAiByok => "OpenAI",
            ProviderKind::AnthropicByok => "Anthropic",
            ProviderKind::GeminiByok => "Gemini",
            ProviderKind::OpenCodeGo => "OpenCode Go",
        }
    }

    pub fn from_id(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "antigravity" | "agy" => Some(ProviderKind::Antigravity),
            "codex" => Some(ProviderKind::Codex),
            "claude" => Some(ProviderKind::Claude),
            "cursor" => Some(ProviderKind::Cursor),
            "opencode" => Some(ProviderKind::OpenCode),
            "grok" => Some(ProviderKind::Grok),
            "kiro" => Some(ProviderKind::Kiro),
            "pi" => Some(ProviderKind::Pi),
            "openai" | "openai-byok" => Some(ProviderKind::OpenAiByok),
            "anthropic" | "anthropic-byok" => Some(ProviderKind::AnthropicByok),
            "gemini" | "gemini-byok" => Some(ProviderKind::GeminiByok),
            "opencode-go" | "go" => Some(ProviderKind::OpenCodeGo),
            _ => None,
        }
    }

    pub fn is_byok(&self) -> bool {
        matches!(
            self,
            ProviderKind::OpenAiByok | ProviderKind::AnthropicByok | ProviderKind::GeminiByok | ProviderKind::OpenCodeGo
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReasoningEffort {
    /// Answer at once. Only some models allow it, see [`AppConfig::normalize_model_variant`].
    #[serde(rename = "none")]
    Off,
    Low,
    Medium,
    High,
    XHigh,
}

impl ReasoningEffort {
    pub fn as_str(&self) -> &'static str {
        match self {
            ReasoningEffort::Off => "none",
            ReasoningEffort::Low => "low",
            ReasoningEffort::Medium => "medium",
            ReasoningEffort::High => "high",
            ReasoningEffort::XHigh => "xhigh",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            ReasoningEffort::Off => "No thinking",
            ReasoningEffort::Low => "Low",
            ReasoningEffort::Medium => "Medium",
            ReasoningEffort::High => "High",
            ReasoningEffort::XHigh => "XHigh",
        }
    }

    pub fn from_str_loose(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "none" | "off" => Some(ReasoningEffort::Off),
            "low" | "minimal" => Some(ReasoningEffort::Low),
            "medium" | "med" => Some(ReasoningEffort::Medium),
            "high" => Some(ReasoningEffort::High),
            "xhigh" | "max" | "extra" => Some(ReasoningEffort::XHigh),
            _ => None,
        }
    }
}

fn default_lens_hotkey() -> String {
    "Alt+Shift+L".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HotkeyConfig {
    /// Default: "Alt+Shift+Space" (non-conflicting with Handy's Alt+Space & Ctrl+Shift+Space)
    pub toggle_notch: String,
    /// Emergency stop key (always Escape during active execution)
    pub emergency_stop: String,
    /// Hold-to-select Dive Lens visual selection hotkey (default: "Alt+Shift+L")
    #[serde(default = "default_lens_hotkey")]
    pub dive_lens: String,
}

impl Default for HotkeyConfig {
    fn default() -> Self {
        Self {
            toggle_notch: "Alt+Shift+Space".to_string(),
            emergency_stop: "Escape".to_string(),
            dive_lens: default_lens_hotkey(),
        }
    }
}

fn default_false() -> bool {
    false
}

fn default_true() -> bool {
    true
}

fn default_speaker_threshold() -> f32 {
    0.72
}

fn default_readiness_ttl_secs() -> u64 {
    120
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VoiceFeedbackMode {
    #[default]
    Silent,
    Brief,
    Conversational,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NotchMode {
    /// Sleek single-row monotone Dynamic Island pill with expandable/hideable output drawer.
    #[default]
    Compact,
    /// Full original multi-row notch showing live speech, plan, tools, and reply.
    Detailed,
}

impl NotchMode {
    pub fn label(self) -> &'static str {
        match self {
            NotchMode::Compact => "Compact",
            NotchMode::Detailed => "Detailed",
        }
    }

    pub fn toggled(self) -> Self {
        match self {
            NotchMode::Compact => NotchMode::Detailed,
            NotchMode::Detailed => NotchMode::Compact,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoiceConfig {
    pub enabled: bool,
    /// Auto-start always-on mic on app launch (pressing Alt+Shift+Space always toggles always-on mic ON/OFF)
    #[serde(default = "default_false")]
    pub always_listening: bool,
    /// Preferred Windows microphone device name (`None` = system default input device)
    #[serde(default)]
    pub input_device: Option<String>,
    pub transcribe_dll_path: String,
    pub stt_model_path: String,
    pub vad_model_path: String,
    /// Number of new words before firing an incremental mid-flight steer
    pub steer_word_stride: usize,
    pub vad_silence_ms: u64,
    pub n_threads: i32,
    pub use_vulkan: bool,
    /// Whisper on OpenRouter reads the speech instead of the local precise model. The audio
    /// leaves the computer.
    #[serde(default)]
    pub cloud_transcription: bool,
    #[serde(default)]
    pub openrouter_api_key: String,
    /// Context-aware phonetic normalization for app names & visible controls (never rewrites quoted/dictated text)
    #[serde(default = "default_true")]
    pub contextual_correction: bool,
    /// Opt-in on-device speaker filtering (off by default; Stop always bypasses speaker checks)
    #[serde(default = "default_false")]
    pub speaker_filter_enabled: bool,
    /// Cosine similarity threshold for enrolled speaker verification (0.50..0.95)
    #[serde(default = "default_speaker_threshold")]
    pub speaker_threshold: f32,
    /// Optional spoken feedback mode (defaults to Silent)
    #[serde(default)]
    pub feedback_mode: VoiceFeedbackMode,
}

pub const PT_MODEL: &str = "vosk-model-small-pt-0.3";
pub const PT_FOLDER: &str = "voice-pt-1";
pub const PT_PRECISE_MODEL: &str = "pt-fastconformer.int8.onnx";
/// Exact size, so an interrupted copy never counts as installed.
pub const PT_PRECISE_BYTES: u64 = 131_279_704;

/// Vosk alone still works. This also needs the model that transcribes final phrases.
pub fn portuguese_complete() -> bool {
    portuguese_pack().is_some_and(|dir| {
        dir.join(PT_PRECISE_MODEL).metadata().is_ok_and(|m| m.len() == PT_PRECISE_BYTES)
    })
}

pub fn portuguese_pack() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
        .join("BUADive-Computer").join(PT_FOLDER);
    let runtime = ["libvosk.dll", "libgcc_s_seh-1.dll", "libwinpthread-1.dll",
        "libstdc++-6.dll", "silero_vad.onnx", "onnxruntime.dll"];
    let files = ["am/final.mdl", "graph/Gr.fst", "graph/HCLr.fst",
        "conf/model.conf", "conf/mfcc.conf", "ivector/final.ie"];
    (runtime.iter().all(|f| dir.join(f).is_file())
        && files.iter().all(|f| dir.join(PT_MODEL).join(f).is_file())).then_some(dir)
}

impl VoiceConfig {
    pub fn use_portuguese(&mut self, dir: &std::path::Path) {
        self.transcribe_dll_path = dir.join("libvosk.dll").to_string_lossy().into_owned();
        self.stt_model_path = dir.join(PT_MODEL).to_string_lossy().into_owned();
        self.vad_model_path = dir.join("silero_vad.onnx").to_string_lossy().into_owned();
        if self.vad_silence_ms == 780 {
            self.vad_silence_ms = 480;
        }
    }

    fn prefer_portuguese(&mut self) {
        let path = std::path::Path::new(&self.stt_model_path);
        let default_model = matches!(path.file_name().and_then(|s| s.to_str()),
            Some("moonshine-streaming-medium-Q8_0.gguf"
                | "nemotron-3.5-asr-streaming-0.6b-Q5_K_M.gguf"
                | "nemotron-3.5-asr-streaming-0.6b-Q8_0.gguf"));
        let adapter = std::path::Path::new(&self.transcribe_dll_path).ends_with("buadive_pt.dll");
        if default_model || adapter || !path.exists() {
            if let Some(dir) = portuguese_pack() {
                self.use_portuguese(&dir);
            }
        }
    }
}

impl Default for VoiceConfig {
    fn default() -> Self {
        let local_app_data = std::env::var("LOCALAPPDATA")
            .unwrap_or_else(|_| r"C:\Users\alish\AppData\Local".to_string());
        let pack = PathBuf::from(&local_app_data).join(r"BUADive-Computer\voice-0.6");
        let moonshine_pack = pack.join("moonshine-streaming-medium-Q8_0.gguf");
        let legacy_model = pack.join("nemotron-3.5-asr-streaming-0.6b-Q5_K_M.gguf");
        let vad = pack.join("silero_vad.onnx");
        let dll = pack.join("transcribe.dll");
        let pack_runtime = dll.is_file() && vad.is_file() && pack.join("onnxruntime.dll").is_file();
        let installed = pack_runtime && (moonshine_pack.is_file() || legacy_model.is_file());
        let candidates = [
            r"C:\AppsNew\LocalJarvis\.venv\Lib\site-packages\transcribe_cpp_native\_native\transcribe.dll".to_string(),
            r"C:\AppsNew\LocalJarvis\.runtime\verify\Lib\site-packages\transcribe_cpp_native\_native\transcribe.dll".to_string(),
            format!(r"{local_app_data}\Handy\transcribe.dll"),
        ];
        let transcribe_dll_path = candidates
            .iter()
            .find(|p| std::path::Path::new(p).is_file())
            .cloned()
            .unwrap_or_else(|| candidates[2].clone());
        let stt_model_path = if let Some(ms) = find_moonshine_medium() {
            ms
        } else if let Some(q8) = find_handy_q8_nemotron() {
            q8
        } else if installed && legacy_model.is_file() {
            legacy_model.to_string_lossy().into_owned()
        } else {
            r"C:\AppsNew\LocalJarvis\models\nemotron-3.5-asr-streaming-0.6b-Q5_K_M.gguf".to_string()
        };
        let mut config = Self {
            enabled: true,
            always_listening: false,
            input_device: None,
            transcribe_dll_path: if pack_runtime { dll.to_string_lossy().into_owned() } else { transcribe_dll_path },
            stt_model_path,
            vad_model_path: if pack_runtime { vad.to_string_lossy().into_owned() } else { r"C:\AppsNew\LocalJarvis\models\silero_vad.onnx".to_string() },
            steer_word_stride: 3,
            vad_silence_ms: 780,
            n_threads: 4,
            cloud_transcription: false,
            openrouter_api_key: String::new(),
            use_vulkan: false,
            contextual_correction: true,
            speaker_filter_enabled: false,
            speaker_threshold: default_speaker_threshold(),
            feedback_mode: VoiceFeedbackMode::Silent,
        };
        config.prefer_portuguese();
        config
    }
}

pub fn find_moonshine_medium() -> Option<String> {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let base = PathBuf::from(local).join("BUADive-Computer");
        for rel in [
            r"models\moonshine-streaming-medium-Q8_0.gguf",
            r"voice-0.6\moonshine-streaming-medium-Q8_0.gguf",
            r"models\moonshine-streaming-medium-F16.gguf",
        ] {
            let p = base.join(rel);
            if p.is_file() {
                return Some(p.to_string_lossy().into_owned());
            }
        }
    }
    let profile = std::env::var("USERPROFILE").ok()?;
    let snapshots = PathBuf::from(profile)
        .join(r".cache\huggingface\hub\models--handy-computer--moonshine-streaming-medium-gguf\snapshots");
    let entries = std::fs::read_dir(snapshots).ok()?;
    for entry in entries.flatten() {
        let candidate = entry.path().join("moonshine-streaming-medium-Q8_0.gguf");
        if candidate.is_file() {
            return Some(candidate.to_string_lossy().into_owned());
        }
    }
    None
}

pub fn moonshine_medium_installed() -> bool {
    find_moonshine_medium().is_some()
}

fn find_handy_q8_nemotron() -> Option<String> {
    let profile = std::env::var("USERPROFILE").ok()?;
    let snapshots = PathBuf::from(profile)
        .join(r".cache\huggingface\hub\models--handy-computer--nemotron-3.5-asr-streaming-0.6b-gguf\snapshots");
    let entries = std::fs::read_dir(snapshots).ok()?;
    for entry in entries.flatten() {
        let candidate = entry.path().join("nemotron-3.5-asr-streaming-0.6b-Q8_0.gguf");
        if candidate.is_file() {
            return Some(candidate.to_string_lossy().into_owned());
        }
    }
    None
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ByokConfig {
    #[serde(default)]
    pub openai_api_key: String,
    #[serde(default)]
    pub openai_base_url: String,
    #[serde(default)]
    pub anthropic_api_key: String,
    #[serde(default)]
    pub anthropic_base_url: String,
    #[serde(default)]
    pub gemini_api_key: String,
    #[serde(default)]
    pub gemini_base_url: String,
    #[serde(default)]
    pub opencode_go_api_key: String,
}

impl ByokConfig {
    /// Whoever set up Go under OpenAI, before it had its own entry, keeps the key.
    pub fn adopt_opencode_go_key(&mut self) {
        if self.opencode_go_api_key.trim().is_empty() && is_opencode_url(&self.openai_base_url) {
            self.opencode_go_api_key = self.openai_api_key.trim().to_string();
        }
    }
}

/// Models that can answer without thinking first. OpenCode Go sorts out its own models.
pub fn may_skip_thinking(provider: &ProviderKind, model: &str) -> bool {
    match provider {
        ProviderKind::OpenCodeGo => true,
        ProviderKind::Codex => matches!(model.trim().to_ascii_lowercase().as_str(), "gpt-6-luna" | "gpt-5.6-luna"),
        _ => false,
    }
}

/// OpenCode's own gateway, which needs a session ID with every request.
pub fn is_opencode_url(url: &str) -> bool {
    let rest = url.trim().strip_prefix("https://").unwrap_or_default();
    let host = rest.split(['/', ':', '?']).next().unwrap_or_default();
    host.eq_ignore_ascii_case("opencode.ai")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderAccount {
    pub id: uuid::Uuid,
    pub name: String,
    pub kind: ProviderKind,
    pub selected: bool,
    pub model: String,
    pub effort: ReasoningEffort,
    #[serde(default)]
    pub api: ByokConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default)]
    pub accounts: Vec<ProviderAccount>,
    #[serde(default)]
    pub default_models: std::collections::HashMap<ProviderKind, (String, ReasoningEffort)>,
    pub provider: ProviderKind,
    pub model: String,
    pub reasoning_effort: ReasoningEffort,
    /// Zero uses the no-progress guard. Positive custom values remain hard turn limits.
    pub max_steps: usize,
    pub animate_cursor: bool,
    pub cursor_glide_ms: u64,
    pub dom_event_steering: bool,
    pub dom_debounce_ms: u64,
    pub human_override_enabled: bool,
    /// Execute validated streamed actions incrementally as tokens arrive (can be toggled off per-user)
    #[serde(default = "default_true")]
    pub streaming_execution: bool,
    /// Strict pointer-independent mode: never move the physical OS cursor; explain when foreground pointer is required
    #[serde(default = "default_false")]
    pub pointer_independent_mode: bool,
    /// Log local decision controller choices alongside the planner without double-dispatching
    #[serde(default = "default_false")]
    pub controller_observation_mode: bool,
    /// Short TTL for scoped provider readiness cache (seconds)
    #[serde(default = "default_readiness_ttl_secs")]
    pub readiness_ttl_secs: u64,
    /// Monitor network reachability & latency to distinguish weak internet from slow providers
    #[serde(default = "default_true")]
    pub network_health_monitoring: bool,
    /// Write the agent's replies in a text bubble instead of the notch.
    #[serde(default = "default_true")]
    pub reply_bubble: bool,
    /// Also write what the agent is about to do, above the result.
    #[serde(default = "default_true")]
    pub reply_thoughts: bool,
    /// The cheap model plans the next part while the current one is being done.
    #[serde(default = "default_true")]
    pub think_ahead: bool,
    /// Simple requests are answered without much thought, and what went wrong gets more.
    #[serde(default = "default_true")]
    pub match_thinking: bool,
    /// Per provider with an API key: a stronger model that takes over a task in which something
    /// went wrong. None: the model in use goes on.
    #[serde(default)]
    pub help_models: std::collections::HashMap<ProviderKind, String>,
    /// A second, cheap model describes the screen after each change.
    #[serde(default = "default_true")]
    pub screen_watcher: bool,
    /// Call the model while a long request is still being spoken, so that it opens what is
    /// needed ahead. It costs one more model call for such requests.
    #[serde(default = "default_true")]
    pub early_thinking: bool,
    /// Start on a typed request after its first words, while the rest is still being written.
    #[serde(default)]
    pub live_typing: bool,
    /// Dynamic Notch presentation style (`compact` animated pill or `detailed` 4-row HUD)
    #[serde(default)]
    pub notch_mode: NotchMode,
    pub hotkeys: HotkeyConfig,
    pub voice: VoiceConfig,
    pub byok: ByokConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            accounts: Vec::new(),
            default_models: Default::default(),
            provider: ProviderKind::Antigravity,
            model: "gemini-helium".to_string(),
            reasoning_effort: ReasoningEffort::Low,
            max_steps: 0,
            animate_cursor: true,
            cursor_glide_ms: 180,
            dom_event_steering: true,
            dom_debounce_ms: 85,
            human_override_enabled: false,
            streaming_execution: true,
            pointer_independent_mode: false,
            controller_observation_mode: false,
            readiness_ttl_secs: default_readiness_ttl_secs(),
            network_health_monitoring: true,
            screen_watcher: true,
            early_thinking: true,
            reply_bubble: true,
            reply_thoughts: true,
            think_ahead: true,
            match_thinking: true,
            help_models: Default::default(),
            live_typing: false,
            notch_mode: NotchMode::Compact,
            hotkeys: HotkeyConfig::default(),
            voice: VoiceConfig::default(),
            byok: ByokConfig::default(),
        }
    }
}

impl AppConfig {
    pub fn account(&self, kind: &ProviderKind) -> Option<&ProviderAccount> {
        self.accounts.iter().find(|a| &a.kind == kind && a.selected)
    }

    pub fn account_id(&self, kind: &ProviderKind) -> Option<uuid::Uuid> {
        self.account(kind).map(|a| a.id)
    }

    pub fn api(&self) -> &ByokConfig {
        self.account(&self.provider).filter(|a| a.kind.is_byok()).map_or(&self.byok, |a| &a.api)
    }

    pub fn save_model(&mut self) {
        if let Some(a) = self.accounts.iter_mut().find(|a| a.kind == self.provider && a.selected) {
            a.model = self.model.clone();
            a.effort = self.reasoning_effort;
        } else {
            self.default_models.insert(self.provider.clone(), (self.model.clone(), self.reasoning_effort));
        }
    }

    pub fn select_account(&mut self, kind: ProviderKind, id: Option<uuid::Uuid>, fallback: &str) {
        self.save_model();
        for a in self.accounts.iter_mut().filter(|a| a.kind == kind) {
            a.selected = Some(a.id) == id;
        }
        let (model, effort) = self.account(&kind).map(|a| (a.model.clone(), a.effort))
            .or_else(|| self.default_models.get(&kind).cloned())
            .unwrap_or((fallback.to_string(), self.reasoning_effort));
        self.provider = kind;
        self.model = model;
        self.reasoning_effort = effort;
    }

    pub fn add_account(&mut self, kind: ProviderKind, name: &str, model: &str) -> Result<()> {
        let name = name.trim();
        anyhow::ensure!(!name.is_empty() && name.chars().count() <= 40, "Enter a name of up to 40 characters.");
        anyhow::ensure!(!name.eq_ignore_ascii_case("Default") && !self.accounts.iter()
            .any(|a| a.kind == kind && a.name.eq_ignore_ascii_case(name)), "Choose another account name.");
        let id = uuid::Uuid::new_v4();
        self.accounts.push(ProviderAccount {
            id, name: name.into(), kind: kind.clone(), selected: false, model: model.into(),
            effort: self.reasoning_effort, api: ByokConfig::default(),
        });
        self.select_account(kind, Some(id), model);
        Ok(())
    }

    pub fn config_path() -> PathBuf {
        let base = std::env::var("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|_| std::env::temp_dir());
        base.join("BUADive-Computer").join("config.json")
    }

    pub fn load() -> Self {
        let mut cfg = Self::load_from(&Self::config_path());
        cfg.normalize_model_variant();
        // Retire the original 24-round default for existing installations.
        if cfg.max_steps == 24 { cfg.max_steps = 0; }
        cfg.voice.prefer_portuguese();
        cfg.byok.adopt_opencode_go_key();
        cfg
    }

    /// The saved settings. A file that is damaged, or holds something this version does not know,
    /// must never reset everything: what can be read is kept, and the last good copy stands in
    /// for a file that cannot be read at all.
    fn load_from(path: &std::path::Path) -> Self {
        let Ok(raw) = std::fs::read_to_string(path) else {
            return std::fs::read_to_string(path.with_extension("backup.json")).ok()
                .and_then(|raw| Self::read(&raw)).unwrap_or_default();
        };
        let raw = raw.trim_start_matches('\u{feff}');
        if let Ok(cfg) = serde_json::from_str(raw) {
            return cfg;
        }
        // It is about to be written over. Keep it.
        let _ = std::fs::copy(path, path.with_extension("unreadable.json"));
        Self::read(raw)
            .or_else(|| std::fs::read_to_string(path.with_extension("backup.json")).ok().and_then(|raw| Self::read(&raw)))
            .unwrap_or_default()
    }

    /// Every setting of `raw` that can be understood, the others as they are from the start.
    /// None if it is not JSON.
    fn read(raw: &str) -> Option<Self> {
        let saved: serde_json::Value = serde_json::from_str(raw.trim_start_matches('\u{feff}')).ok()?;
        saved.as_object()?;
        let mut kept = serde_json::to_value(Self::default()).ok()?;
        Self::keep(&mut kept, "", &saved);
        serde_json::from_value(kept).ok()
    }

    fn keep(all: &mut serde_json::Value, at: &str, saved: &serde_json::Value) {
        let Some(saved) = saved.as_object() else { return };
        for (key, value) in saved {
            let with = |value: serde_json::Value| {
                let mut trial = all.clone();
                trial.pointer_mut(at)?.as_object_mut()?.insert(key.clone(), value);
                serde_json::from_value::<Self>(trial.clone()).is_ok().then_some(trial)
            };
            if let Some(trial) = with(value.clone()) {
                *all = trial;
            } else if let Some(list) = value.as_array() {
                // One account that cannot be read does not take the others with it.
                let good = list.iter().filter(|one| with(serde_json::Value::Array(vec![(*one).clone()])).is_some()).cloned().collect();
                if let Some(trial) = with(serde_json::Value::Array(good)) { *all = trial; }
            } else {
                let at = format!("{at}/{}", key.replace('~', "~0").replace('/', "~1"));
                Self::keep(all, &at, value);
            }
        }
    }

    /// Migrates legacy combined Antigravity IDs like `"gemini-helium-low"` into clean base model
    /// `"gemini-helium"` + `reasoning_effort = Low` so effort is never duplicated in the UI.
    pub fn normalize_model_variant(&mut self) {
        // A provider refuses every request with a level that its model lacks.
        if self.reasoning_effort == ReasoningEffort::Off && !may_skip_thinking(&self.provider, &self.model) {
            self.reasoning_effort = ReasoningEffort::Low;
        }
        // Guard against cross-provider model mismatches (e.g. Antigravity + gpt-6.3-astra)
        let low = self.model.to_ascii_lowercase();
        match self.provider {
            ProviderKind::Antigravity if low.starts_with("gpt-") || low.is_empty() => {
                self.model = "gemini-helium".to_string();
            }
            ProviderKind::Codex if low.starts_with("gemini-") || low.starts_with("claude-") || low.is_empty() => {
                self.model = "gpt-6.3-astra".to_string();
            }
            ProviderKind::Claude if low.starts_with("gemini-") || low.starts_with("gpt-") || low.is_empty() => {
                self.model = "claude-sonnet-5-6".to_string();
            }
            _ => {}
        }
        if self.provider != ProviderKind::Antigravity {
            return;
        }
        for (suf, eff) in [
            ("-xhigh", ReasoningEffort::XHigh),
            ("-high", ReasoningEffort::High),
            ("-medium", ReasoningEffort::Medium),
            ("-low", ReasoningEffort::Low),
        ] {
            if let Some(base) = self.model.strip_suffix(suf) {
                self.model = base.to_string();
                self.reasoning_effort = eff;
                break;
            }
        }
    }

    pub fn save(&self) -> Result<()> {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("failed to create config dir {}", parent.display()))?;
        }
        let body = serde_json::to_string_pretty(self)?;
        Self::write(&path, &body).with_context(|| format!("failed to write config {}", path.display()))
    }

    /// Writes beside the file and then puts it in its place, so that a PC that freezes or a
    /// program that is closed meanwhile leaves the old settings and not half a file.
    fn write(path: &std::path::Path, body: &str) -> std::io::Result<()> {
        use std::io::Write;
        if std::fs::read_to_string(path).is_ok_and(|old| serde_json::from_str::<Self>(&old).is_ok()) {
            std::fs::copy(path, path.with_extension("backup.json"))?;
        }
        let new = path.with_extension("new.json");
        let mut file = std::fs::File::create(&new)?;
        file.write_all(body.as_bytes())?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&new, path)
    }

    pub fn model_display_name(&self) -> String {
        match self.model.as_str() {
            "gemini-helium" => "Gemini Helium".to_string(),
            "gemini-4-neon" => "Gemini Neon".to_string(),
            "gemini-4-carbon" => "Gemini Carbon".to_string(),
            "gemini-4-hydrogen" => "Gemini Hydrogen".to_string(),
            "gemini-pro-orchestrator-neon" => "Orchestrator (Neon)".to_string(),
            "gemini-pro-orchestrator" => "Orchestrator (Carbon)".to_string(),
            "claude-opus-5-6" => "Claude Opus 5.6".to_string(),
            "claude-sonnet-5-6" => "Claude Sonnet 5.6".to_string(),
            "claude-fable-5-2" => "Claude Fable 5.2".to_string(),
            "claude-haiku-5-5" => "Claude Haiku 5.5".to_string(),
            "claude-haiku-4-5" => "Claude Haiku 4.5".to_string(),
            "claude-opus-5-5" => "Claude Opus 5.5".to_string(),
            "claude-sonnet-5-5" => "Claude Sonnet 5.5".to_string(),
            "claude-fable-5-1" => "Claude Fable 5.1".to_string(),
            "claude-sonnet-4-6" => "Claude Sonnet 4.6".to_string(),
            other => other
                .replace("gemini-4-", "")
                .replace("gemini-", "")
                .replace('-', " "),
        }
    }

    /// Row 1 under BUA Dive in sidebar: model name + reasoning effort (e.g. "Gemini Helium · Low").
    pub fn model_effort_label(&self) -> String {
        let model_name = self.model_display_name();
        if self.provider == ProviderKind::OpenCodeGo && self.reasoning_effort == ReasoningEffort::Off && !self.model.starts_with("muse") {
            format!("{model_name} · {}", self.reasoning_effort.label())
        } else if self.model.contains("orchestrator") || self.provider.is_byok() {
            model_name
        } else {
            format!("{} · {}", model_name, self.reasoning_effort.label())
        }
    }

    pub fn model_pill_label(&self) -> String {
        format!("{} · {}", self.account(&self.provider).map_or(self.provider.short_name(), |a| a.name.as_str()), self.model_effort_label())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accounts_keep_separate_models_and_api_settings() {
        let mut c = AppConfig::default();
        c.provider = ProviderKind::Codex;
        c.model = "gpt-6-luna".into();
        c.add_account(ProviderKind::Codex, "Work", "gpt-6-astra").unwrap();
        assert!(c.add_account(ProviderKind::Codex, "work", "duplicate").is_err());
        let id = c.account_id(&ProviderKind::Codex);
        c.select_account(ProviderKind::Codex, None, "unused");
        assert_eq!(c.model, "gpt-6-luna");
        c.select_account(ProviderKind::Codex, id, "unused");
        assert_eq!(c.model, "gpt-6-astra");
        c.byok.openai_api_key = "default-only".into();
        c.add_account(ProviderKind::OpenAiByok, "Gateway", "custom").unwrap();
        let c: AppConfig = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        assert!(c.api().openai_api_key.is_empty());
        assert_eq!(c.account_id(&ProviderKind::Codex), id);
    }

    #[test]
    fn opencode_go_is_an_api_provider_and_takes_over_a_key_saved_under_openai() {
        let go = ProviderKind::OpenCodeGo;
        assert!(go.is_byok() && ProviderKind::all().contains(&go) && !ProviderKind::all_byos().contains(&go));
        assert_eq!(ProviderKind::from_id(go.id()), Some(go));
        assert!(is_opencode_url("https://opencode.ai/inference/go/openai/v1"));
        for other in ["", "https://api.openai.com/v1", "https://opencode.ai.example.com/v1", "http://127.0.0.1:1/opencode.ai", "https://x.com/?u=https://opencode.ai"] {
            assert!(!is_opencode_url(other), "{other}");
        }
        let mut api = ByokConfig { openai_api_key: " oc-key ".into(), openai_base_url: "https://opencode.ai/inference/go/openai/v1".into(), ..Default::default() };
        api.adopt_opencode_go_key();
        assert_eq!(api.opencode_go_api_key, "oc-key");
        let mut api = ByokConfig { openai_api_key: "sk-openai".into(), ..Default::default() };
        api.adopt_opencode_go_key();
        assert!(api.opencode_go_api_key.is_empty(), "an OpenAI key must never go to another company");
        // Settings saved by older versions still load.
        assert!(serde_json::from_str::<ByokConfig>("{\"openai_api_key\":\"k\"}").unwrap().opencode_go_api_key.is_empty());
    }

    #[test]
    fn no_thinking_stays_only_where_the_model_allows_it() {
        let mut cfg = AppConfig { provider: ProviderKind::Codex, model: "gpt-6-luna".into(), reasoning_effort: ReasoningEffort::Off, ..Default::default() };
        cfg.normalize_model_variant();
        assert_eq!(cfg.reasoning_effort, ReasoningEffort::Off);
        let saved = serde_json::to_string(&cfg).unwrap();
        assert!(saved.contains("\"reasoning_effort\":\"none\""));
        assert_eq!(serde_json::from_str::<AppConfig>(&saved).unwrap().reasoning_effort, ReasoningEffort::Off);
        // GPT-6.1 Sol answers "none" with an error.
        cfg.model = "gpt-6.1-sol".into();
        cfg.normalize_model_variant();
        assert_eq!(cfg.reasoning_effort, ReasoningEffort::Low);
    }

    #[test]
    fn default_config_uses_helium_low_and_safe_hotkey() {
        let mut cfg = AppConfig::default();
        assert_eq!(cfg.provider, ProviderKind::Antigravity);
        assert_eq!(cfg.model, "gemini-helium");
        assert_eq!(cfg.reasoning_effort, ReasoningEffort::Low);
        assert_eq!(cfg.hotkeys.toggle_notch, "Alt+Shift+Space");
        assert_eq!(cfg.hotkeys.dive_lens, "Alt+Shift+L");
        assert_eq!(cfg.voice.steer_word_stride, 3);
        assert!(cfg.voice.contextual_correction);
        assert!(!cfg.voice.speaker_filter_enabled);
        assert_eq!(cfg.voice.feedback_mode, VoiceFeedbackMode::Silent);
        assert!(cfg.streaming_execution);
        assert!(!cfg.pointer_independent_mode);
        assert!(cfg.network_health_monitoring);
        assert_eq!(cfg.notch_mode, NotchMode::Compact);
        assert_eq!(cfg.notch_mode.toggled(), NotchMode::Detailed);
        assert_eq!(cfg.readiness_ttl_secs, 120);
        cfg.model = "gemini-4-neon-high".into();
        cfg.normalize_model_variant();
        assert_eq!(cfg.model, "gemini-4-neon");
        assert_eq!(cfg.reasoning_effort, ReasoningEffort::High);
    }

    #[test]
    fn provider_roundtrip() {
        for p in ProviderKind::all() {
            assert_eq!(ProviderKind::from_id(p.id()), Some(p.clone()));
        }
    }

    #[test]
    fn settings_survive_a_damaged_or_unknown_file() {
        let dir = std::env::temp_dir().join(format!("bua-config-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        let mine = AppConfig { model: "mine".into(), think_ahead: false, ..AppConfig::default() };
        let body = serde_json::to_string_pretty(&mine).unwrap();
        AppConfig::write(&path, &body).unwrap();
        AppConfig::write(&path, &body).unwrap();
        // Cut off in the middle: the copy stands in.
        std::fs::write(&path, &body[..body.len() / 2]).unwrap();
        let back = AppConfig::load_from(&path);
        assert!(back.model == "mine" && !back.think_ahead);
        // One thing that is unknown and one that is missing lose only themselves.
        let mut odd = serde_json::to_value(&mine).unwrap();
        odd["notch_mode"] = "from the future".into();
        odd["voice"].as_object_mut().unwrap().remove("n_threads");
        std::fs::write(&path, odd.to_string()).unwrap();
        let back = AppConfig::load_from(&path);
        assert!(back.model == "mine" && !back.think_ahead);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
