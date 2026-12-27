//! Native, incremental Portuguese ASR. The model stays loaded while muted.
//! Vosk consumes signed PCM at 16 kHz. Silero owns the utterance boundary.
use anyhow::{Context, Result, ensure};
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::Path;
use std::ptr::NonNull;

type Handle = *mut c_void;
type NewModel = unsafe extern "C" fn(*const c_char) -> Handle;
type NewRecognizer = unsafe extern "C" fn(Handle, f32) -> Handle;
type Release = unsafe extern "C" fn(Handle);
type Accept = unsafe extern "C" fn(Handle, *const i16, c_int) -> c_int;
type Read = unsafe extern "C" fn(Handle) -> *const c_char;

pub struct Portuguese {
    _library: libloading::Library,
    model: NonNull<c_void>,
    recognizer: NonNull<c_void>,
    free_model: Release,
    free_recognizer: Release,
    reset_recognizer: Release,
    accept: Accept,
    partial: Read,
    finish: Read,
    pending: usize,
    pcm: Vec<i16>,
    text: String,
}

impl Portuguese {
    pub fn load(dll: &Path, dir: &Path) -> Result<Self> {
        ensure!(
            dir.join("am/final.mdl").is_file() || dir.join("final.mdl").is_file(),
            "Modelo de português incompleto em {}",
            dir.display()
        );
        let model_path = CString::new(dir.to_string_lossy().as_bytes())?;
        // All symbols are resolved before allocating native objects. Keep the DLL
        // loaded until both objects are freed, including on a device switch.
        unsafe {
            #[cfg(windows)]
            let lib: libloading::Library = {
                // LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32
                libloading::os::windows::Library::load_with_flags(std::path::absolute(dll)?, 0x900)?
                    .into()
            };
            #[cfg(not(windows))]
            let lib = libloading::Library::new(dll)?;
            let alternatives = *lib.get::<unsafe extern "C" fn(Handle, c_int)>(
                b"vosk_recognizer_set_max_alternatives\0",
            )?;
            let new_model = *lib.get::<NewModel>(b"vosk_model_new\0")?;
            let new_recognizer = *lib.get::<NewRecognizer>(b"vosk_recognizer_new\0")?;
            let free_model = *lib.get::<Release>(b"vosk_model_free\0")?;
            let free_recognizer = *lib.get::<Release>(b"vosk_recognizer_free\0")?;
            let reset_recognizer = *lib.get::<Release>(b"vosk_recognizer_reset\0")?;
            let accept = *lib.get::<Accept>(b"vosk_recognizer_accept_waveform_s\0")?;
            let partial = *lib.get::<Read>(b"vosk_recognizer_partial_result\0")?;
            let finish = *lib.get::<Read>(b"vosk_recognizer_final_result\0")?;
            let model = NonNull::new(new_model(model_path.as_ptr()))
                .context("Não foi possível carregar o modelo de português")?;
            let Some(recognizer) = NonNull::new(new_recognizer(model.as_ptr(), 16000.0)) else {
                free_model(model.as_ptr());
                anyhow::bail!("Não foi possível iniciar o reconhecimento de fala");
            };
            alternatives(recognizer.as_ptr(), 6);
            let mut engine = Self {
                _library: lib,
                model,
                recognizer,
                free_model,
                free_recognizer,
                reset_recognizer,
                accept,
                partial,
                finish,
                pending: 0,
                pcm: Vec::with_capacity(512),
                text: String::new(),
            };
            // Pay lazy acoustic initialization once before the mic starts.
            engine.feed(&[0.0; 8192])?;
            engine.finalize()?;
            engine.reset();
            Ok(engine)
        }
    }

    pub fn reset(&mut self) {
        unsafe { (self.reset_recognizer)(self.recognizer.as_ptr()) };
        self.pending = 0;
        self.text.clear();
    }

    pub fn feed(&mut self, samples: &[f32]) -> Result<String> {
        if !samples.is_empty() {
            self.pcm.clear();
            self.pcm
                .extend(samples.iter().map(|s| (s * 32768.0).round() as i16));
            let status = unsafe {
                (self.accept)(
                    self.recognizer.as_ptr(),
                    self.pcm.as_ptr(),
                    self.pcm.len().try_into()?,
                )
            };
            ensure!(status >= 0, "Falha ao processar áudio com o Vosk");
            self.pending += samples.len();
            // Do not force an endpoint on Vosk's own silence hint. Decode every
            // sample exactly once and only request a new hypothesis every 128 ms.
            if self.pending >= 2048 {
                self.pending %= 2048;
                self.text = self.read(self.partial, "partial")?;
            }
        }
        Ok(self.text.clone())
    }

    pub fn finalize(&mut self) -> Result<String> {
        self.read(self.finish, "text")
    }

    fn read(&self, read: Read, key: &str) -> Result<String> {
        // The recognizer owns the returned JSON until its next call.
        let ptr = unsafe { read(self.recognizer.as_ptr()) };
        ensure!(!ptr.is_null(), "Vosk não retornou um resultado");
        let bytes = unsafe { CStr::from_ptr(ptr) }.to_bytes();
        let value: serde_json::Value = serde_json::from_slice(bytes)?;
        if key == "text" {
            if let Some(options) = value["alternatives"].as_array() {
                return select_transcript(options);
            }
        }
        Ok(value[key]
            .as_str()
            .context("Resposta inválida do Vosk")?
            .trim()
            .to_owned())
    }
}

impl Drop for Portuguese {
    fn drop(&mut self) {
        unsafe {
            (self.free_recognizer)(self.recognizer.as_ptr());
            (self.free_model)(self.model.as_ptr());
        }
    }
}

// Kaldi scores are log-likelihoods, not percentages. Prefer an actual opening
// verb only when an otherwise identical, short app name is a close alternative.
// Never add words absent from the lattice or change the destination.
fn select_transcript(options: &[serde_json::Value]) -> Result<String> {
    let Some(first) = options.first() else {
        return Ok(String::new());
    };
    let best = first["text"]
        .as_str()
        .context("Alternativa sem texto")?
        .trim();
    let target = |text: &str| {
        text.strip_prefix("a ")
            .or_else(|| text.strip_prefix("o "))
            .unwrap_or(text)
            .to_owned()
    };
    let name = target(best);
    if matches!(
        name.as_str(),
        "calculadora"
            | "bloco de notas"
            | "navegador"
            | "explorador de arquivos"
            | "gerenciador de tarefas"
            | "calendário"
            | "terminal"
            | "configurações"
            | "google"
            | "youtube"
    ) {
        if let Some(score) = first["confidence"].as_f64() {
            for item in options.iter().skip(1) {
                let Some(text) = item["text"].as_str() else {
                    continue;
                };
                let Some((verb, rest)) = text.split_once(' ') else {
                    continue;
                };
                if matches!(verb, "abra" | "abre" | "abrir")
                    && target(rest) == name
                    && item["confidence"]
                        .as_f64()
                        .is_some_and(|n| n >= score - 3.5)
                {
                    return Ok(text.to_owned());
                }
            }
        }
    }
    Ok(best.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn opening_verbs_require_same_destination_and_close_score() {
        let pick = |a, b, diff: f32| {
            select_transcript(&[
                json!({"text": a, "confidence": 100.0}),
                json!({"text": b, "confidence": 100.0 - diff}),
            ])
            .unwrap()
        };
        assert_eq!(
            pick("a calculadora", "abra calculadora", 2.),
            "abra calculadora"
        );
        assert_eq!(
            pick("bloco de notas", "abra o bloco de notas", 1.),
            "abra o bloco de notas"
        );
        assert_eq!(pick("calculadora", "abra o terminal", 1.), "calculadora");
        assert_eq!(pick("calculadora", "abra a calculadora", 5.), "calculadora");
        assert_eq!(pick("digite google", "abra google", 1.), "digite google");
        assert_eq!(pick("joão", "abra joão", 1.), "joão");
        assert_eq!(pick("", "abra google", 1.), "");
    }
}
