//! The precise reading done by Whisper on OpenRouter, for computers too slow to do it themselves.
//! The audio of what is said leaves the computer while this is on.
use anyhow::{anyhow, Context, Result};
use base64::Engine;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const URL: &str = "https://openrouter.ai/api/v1/audio/transcriptions";
const MODEL: &str = "openai/whisper-large-v3";
const RATE: u32 = 16_000;

pub(crate) struct Cloud {
    runtime: tokio::runtime::Runtime,
    client: reqwest::Client,
    key: String,
}

impl Cloud {
    pub(crate) fn new(key: &str) -> Result<Self> {
        Ok(Self {
            runtime: tokio::runtime::Builder::new_current_thread().enable_all().build()?,
            client: reqwest::Client::builder().timeout(Duration::from_secs(8)).build()?,
            key: key.trim().to_owned(),
        })
    }

    /// `stale` is set when newer audio makes this answer useless: the request is then dropped.
    pub(crate) fn transcribe(&self, pcm: &[f32], stale: &AtomicBool) -> Result<String> {
        let body = json!({
            "model": MODEL,
            "language": "pt",
            "temperature": 0,
            "input_audio": { "data": base64::engine::general_purpose::STANDARD.encode(wav(pcm)), "format": "wav" },
        });
        self.runtime.block_on(async {
            let request = async {
                let reply = self.client.post(URL).bearer_auth(&self.key).json(&body).send().await.context("Sem conexão com o OpenRouter")?;
                let status = reply.status();
                if !status.is_success() {
                    return Err(anyhow!("{}", refusal(status.as_u16())));
                }
                text_of(&reply.json::<Value>().await.context("Resposta ilegível do OpenRouter")?)
            };
            let dropped = async {
                while !stale.load(Ordering::SeqCst) {
                    tokio::time::sleep(Duration::from_millis(25)).await;
                }
            };
            tokio::select! {
                said = request => said,
                _ = dropped => Err(anyhow!("superseded")),
            }
        })
    }
}

fn refusal(status: u16) -> String {
    match status {
        401 | 403 => "O OpenRouter recusou a chave de API".into(),
        402 => "Sem créditos no OpenRouter".into(),
        429 => "O OpenRouter pediu para esperar (muitos pedidos)".into(),
        other => format!("O OpenRouter respondeu com erro {other}"),
    }
}

/// Whisper writes these for noise that nobody said.
fn text_of(reply: &Value) -> Result<String> {
    let text = reply["text"].as_str().context("Resposta sem texto do OpenRouter")?.trim();
    let bare = text.to_lowercase().trim_matches(|c: char| !c.is_alphanumeric()).to_owned();
    let invented = matches!(bare.as_str(), "obrigado" | "obrigada" | "tchau" | "e aí" | "legendas" | "música" | "thank you")
        || bare.contains("amara.org") || bare.starts_with("legendas pela") || bare.starts_with("legenda adriana")
        || bare.contains("inscreva-se no canal") || bare.starts_with("obrigado por assistir");
    Ok(if invented { String::new() } else { text.to_owned() })
}

/// 16 kHz mono 16-bit, the smallest thing every provider reads.
fn wav(pcm: &[f32]) -> Vec<u8> {
    let bytes = pcm.len() as u32 * 2;
    let mut out = Vec::with_capacity(44 + bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + bytes).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    for field in [16u32, 0x0001_0001, RATE, RATE * 2, 0x0010_0002] {
        out.extend_from_slice(&field.to_le_bytes());
    }
    out.extend_from_slice(b"data");
    out.extend_from_slice(&bytes.to_le_bytes());
    for &s in pcm {
        out.extend_from_slice(&((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_is_sent_as_a_wav_file_and_noise_words_are_ignored() {
        let file = wav(&[0.0, 1.0, -1.0]);
        assert_eq!((file.len(), &file[..4], &file[8..16], &file[20..24]), (50, &b"RIFF"[..], &b"WAVEfmt "[..], &[1, 0, 1, 0][..]));
        assert_eq!(&file[32..36], &[2, 0, 16, 0]);
        assert_eq!(text_of(&json!({"text": " Abre o Discord. "})).unwrap(), "Abre o Discord.");
        for noise in ["Obrigado.", "Legendas pela comunidade Amara.org"] {
            assert_eq!(text_of(&json!({"text": noise})).unwrap(), "");
        }
        assert!(text_of(&json!({"error": "x"})).is_err());
    }
}
