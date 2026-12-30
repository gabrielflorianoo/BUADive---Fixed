use buadive_core::{ProviderKind, ReasoningEffort};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelInfo {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// Reasoning effort levels supported by this specific model (e.g. ["low","medium","high","xhigh"]).
    /// Empty means the model does not expose a separate reasoning effort selector.
    #[serde(default)]
    pub supported_efforts: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderStatus {
    pub kind: ProviderKind,
    pub id: String,
    pub label: String,
    pub short_label: String,
    pub command: String,
    pub executable_path: Option<String>,
    pub installed: bool,
    /// None for unsupported probes, timeouts and unrecognized CLI errors.
    #[serde(default)]
    pub signed_in: Option<bool>,
    #[serde(skip)]
    pub account_email: Option<String>,
    pub login_command: String,
    pub protocol: String,
    pub supports_effort: bool,
    pub effort_levels: Vec<String>,
    pub supports_vision: bool,
    pub models: Vec<ModelInfo>,
    pub source: String,
}

#[derive(Debug, Clone)]
pub struct ChatImage {
    pub mime_type: String,
    pub base64_data: String,
}

/// Line in a prompt after which everything only describes this moment: the picture notes and the
/// list of what is on the screen. The conversation keeps what stands before it. Two things come
/// of that: old screens are not read again with every question, and the start of the next question
/// is letter for letter the start of this one, so the server has it ready.
pub const RIGHT_NOW: &str = "\n[RIGHT NOW]\n";

/// A question as later questions of the same conversation remember it.
pub fn remembered(prompt: &str, pictures: usize) -> String {
    match prompt.rsplit_once(RIGHT_NOW) {
        Some((lasting, _)) => format!("{lasting}\n[The screen of that moment is left out, its ids are not valid any more]"),
        None if pictures > 0 => format!("{prompt}\n[{pictures} picture(s) were attached]"),
        None => prompt.to_string(),
    }
}

#[derive(Debug, Clone)]
pub struct TurnRequest {
    pub system_prompt: String,
    pub prompt: String,
    pub images: Vec<ChatImage>,
    pub model: String,
    pub effort: ReasoningEffort,
    /// True on step 1 of a task (starts a fresh session on warm ACP); false reuses the warm task session!
    pub new_session: bool,
}

#[derive(Debug, Clone)]
pub enum TurnDelta {
    Thought(String),
    Text(String),
    /// Tokens of the question, and how many of them the server still had from the last one.
    Read { tokens: u64, known: u64 },
    /// The answer was late, so the question went out twice. `second`: that one is heard now.
    Twice { second: bool },
}

#[derive(Debug, Clone)]
pub struct TurnResponse {
    pub raw_text: String,
    pub thoughts: String,
    pub elapsed_ms: u64,
}

/// Capabilities advertised by a provider transport (DIVE2.md §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderCapabilities {
    /// Whether this provider reliably streams ordered text/action tokens incrementally.
    pub supports_streaming_actions: bool,
    /// Whether this provider can run background sidecar compaction without interrupting the main turn.
    pub supports_sidecar_compaction: bool,
    /// Whether the provider keeps a warm persistent process/HTTP pool across turns.
    pub supports_persistent_session: bool,
}

impl ProviderCapabilities {
    pub fn for_kind(kind: &ProviderKind) -> Self {
        match kind {
            ProviderKind::Antigravity
            | ProviderKind::Cursor
            | ProviderKind::Kiro
            | ProviderKind::OpenCode => Self {
                supports_streaming_actions: true,
                supports_sidecar_compaction: true,
                supports_persistent_session: true,
            },
            ProviderKind::Codex | ProviderKind::Claude => Self {
                supports_streaming_actions: true,
                supports_sidecar_compaction: false,
                supports_persistent_session: true,
            },
            ProviderKind::OpenAiByok | ProviderKind::AnthropicByok | ProviderKind::GeminiByok | ProviderKind::OpenCodeGo => Self {
                supports_streaming_actions: true,
                supports_sidecar_compaction: true,
                supports_persistent_session: true,
            },
            ProviderKind::Grok | ProviderKind::Pi => Self {
                supports_streaming_actions: false,
                supports_sidecar_compaction: false,
                supports_persistent_session: false,
            },
        }
    }
}
