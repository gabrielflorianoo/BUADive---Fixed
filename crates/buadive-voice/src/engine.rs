use crate::{ffi, vosk::Portuguese};
use anyhow::Result;
use std::path::Path;

pub enum TranscribeEngine {
    Vosk(Portuguese),
    Legacy(Box<ffi::TranscribeEngine>),
}

impl TranscribeEngine {
    pub fn load(dll: &Path, model: &Path, threads: i32, vulkan: bool) -> Result<Self> {
        if dll
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("libvosk.dll"))
        {
            return Portuguese::load(dll, model).map(Self::Vosk);
        }
        Ok(Self::Legacy(Box::new(ffi::TranscribeEngine::load(
            dll, model, threads, vulkan,
        )?)))
    }

    pub fn model_label(&self) -> &str {
        match self {
            Self::Vosk(_) => "Português (Brasil) · Vosk",
            Self::Legacy(engine) => engine.model_label(),
        }
    }

    pub fn version(&self) -> &str {
        match self {
            Self::Vosk(_) => "0.3.45",
            Self::Legacy(engine) => engine.version(),
        }
    }

    pub fn begin_stream(&mut self) -> Result<()> {
        match self {
            Self::Vosk(engine) => Ok(engine.reset()),
            Self::Legacy(engine) => engine.begin_stream(),
        }
    }

    pub fn feed(&mut self, samples: &[f32]) -> Result<String> {
        match self {
            Self::Vosk(engine) => engine.feed(samples),
            Self::Legacy(engine) => engine.feed(samples),
        }
    }

    pub fn feed_voiced(&mut self, samples: &[f32], voiced: bool) -> Result<String> {
        match self {
            Self::Vosk(engine) => engine.feed(samples),
            Self::Legacy(engine) => engine.feed_voiced(samples, voiced),
        }
    }

    pub fn finalize(&mut self) -> Result<String> {
        match self {
            Self::Vosk(engine) => engine.finalize(),
            Self::Legacy(engine) => engine.finalize(),
        }
    }

    pub fn reset(&mut self) {
        match self {
            Self::Vosk(engine) => engine.reset(),
            Self::Legacy(engine) => engine.reset(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "Uses the installed offline Portuguese pack"]
    fn local_portuguese_stream_resets_without_replaying_words() -> Result<()> {
        let pack = buadive_core::config::portuguese_pack().expect("Portuguese pack required");
        let mut engine = TranscribeEngine::load(
            &pack.join("libvosk.dll"),
            &pack.join(buadive_core::config::PT_MODEL),
            1, false,
        )?;
        if let Some(file) = std::env::var_os("BUA_TEST_PT_PCM") {
            let bytes = std::fs::read(file)?;
            let audio: Vec<_> = bytes.chunks_exact(2)
                .map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.)
                .collect();
            engine.begin_stream()?;
            for chunk in audio.chunks(512) {
                engine.feed(chunk)?;
            }
            assert!(engine.finalize()?.contains("calculadora"));
        }
        for _ in 0..2 {
            engine.reset();
            engine.begin_stream()?;
            for _ in 0..20 {
                assert!(engine.feed_voiced(&[0.0; 512], false)?.is_empty());
            }
            assert!(engine.finalize()?.is_empty());
        }
        Ok(())
    }
}
