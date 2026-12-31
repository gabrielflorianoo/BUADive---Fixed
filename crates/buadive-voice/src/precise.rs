//! High-accuracy second pass for Brazilian Portuguese.
//!
//! Vosk keeps producing live text while the user talks. When the phrase ends, the
//! whole recording goes through a FastConformer CTC model that hears far better but
//! needs complete phrases. Everything stays on this computer.
use crate::lexicon::Vocabulary;
use crate::mel::{BINS, MelFrontend};
use anyhow::{Context, Result, anyhow, ensure};
use ort::session::{RunOptions, Session};
use ort::value::Tensor;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

const BLANK: usize = 128;
const BEAM: usize = 12;
const TOP_TOKENS: usize = 8;
const FLOOR: f32 = -9.0;

pub struct PreciseEngine {
    session: Session,
    mel: MelFrontend,
    tokens: Vec<String>,
    /// How long the silence behind the last "não" was, in milliseconds. For the tests.
    pub silence_after_no: Option<usize>,
}

impl PreciseEngine {
    pub fn load(model: &Path, threads: usize) -> Result<Self> {
        Self::load_with(model, threads, true)
    }

    /// `eager`: between two steps of one reading, the threads wait awake instead of going to sleep
    /// and being woken hundreds of times. They sleep as soon as the reading is over.
    pub fn load_with(model: &Path, threads: usize, eager: bool) -> Result<Self> {
        ensure!(model.is_file(), "Modelo preciso não encontrado em {}", model.display());
        let env = crate::silero::ensure_ort_env(model)?;
        let session = Session::builder(&env)
            .map_err(|e| anyhow!("{e}"))?
            .with_intra_threads(threads.max(1))
            .map_err(|e| anyhow!("{e}"))?
            .with_intra_op_spinning(eager)
            .map_err(|e| anyhow!("{e}"))?
            // Idle worker threads must sleep: the app listens all day.
            .with_config_entry("session.force_spinning_stop", "1")
            .map_err(|e| anyhow!("{e}"))?
            .commit_from_file(model)
            .map_err(|e| anyhow!("{}: {e}", model.display()))?;
        let tokens: Vec<String> = include_str!("../data/pt-tokens.txt")
            .lines()
            .filter_map(|l| l.rsplit_once(' ').map(|(t, _)| t.to_owned()))
            .collect();
        ensure!(tokens.len() == BLANK + 1, "Vocabulário do modelo inválido");
        Ok(Self { session, mel: MelFrontend::new(), tokens, silence_after_no: None })
    }

    pub fn transcribe(&mut self, pcm: &[f32], vocab: &Vocabulary) -> Result<String> {
        self.run(pcm, vocab, &RunOptions::new()?)
    }

    fn run(&mut self, pcm: &[f32], vocab: &Vocabulary, options: &RunOptions) -> Result<String> {
        if pcm.len() < 1600 {
            return Ok(String::new());
        }
        let (features, frames) = self.mel.compute(pcm);
        let outputs = self.session.run_with_options(
            ort::inputs![
                "audio_signal" => Tensor::from_array(([1usize, BINS, frames], features))?,
                "length" => Tensor::from_array(([1usize], vec![frames as i64]))?,
            ],
            options,
        )?;
        let (_, scores) = outputs[0].try_extract_tensor::<f32>()?;
        let mut text = decode(scores, &self.tokens, vocab);
        // The model writes "Não, fecha" for "não fecha" too, so only the sound counts.
        self.silence_after_no = None;
        if let Some((from, to)) = opening_no(&text) {
            let silence = silence_after_no(scores, &self.tokens, pcm);
            text.replace_range(from..to, if silence.is_some_and(|ms| ms >= PAUSE) { "," } else { "" });
            self.silence_after_no = silence;
        }
        Ok(vocab.repair_opening(&vocab.repair_names(&tidy(&text))))
    }
}

/// Where the comma stands or would stand behind a "não" at the beginning, if more follows. Not a
/// full stop, which the model writes only where a sentence ends.
fn opening_no(text: &str) -> Option<(usize, usize)> {
    let mut words = text.split_whitespace().take(5).peekable();
    while let Some(word) = words.next() {
        let bare = word.trim_end_matches([',', '?']);
        if matches!(bare.to_lowercase().as_str(), "não" | "nao") {
            // "Não, não, abre": the last one counts.
            if words.peek()?.to_lowercase().trim_end_matches([',', '?']) == "não" { continue; }
            let from = word.as_ptr() as usize - text.as_ptr() as usize;
            return Some((from + bare.len(), from + word.len()));
        }
    }
    None
}

/// Milliseconds. In 16 orders said in one breath the longest silence was 60, for the closed mouth in
/// "não pesquisa" and "não toca", and with a pause of a quarter of a second it was 140 or more.
const PAUSE: usize = 95;

/// "Não, abre o YouTube" and "não abre o YouTube" are the same letters. What tells them apart is the
/// moment of silence behind the first word, whatever the model writes. In milliseconds.
fn silence_after_no(scores: &[f32], tokens: &[String], pcm: &[f32]) -> Option<usize> {
    const WINDOW: usize = 160;
    let rows = scores.len() / tokens.len();
    if rows == 0 { return None; }
    // The likeliest letter of every moment: each piece with its first and its last row.
    let mut heard: Vec<(usize, usize, usize)> = Vec::new();
    for (at, row) in scores.chunks_exact(tokens.len()).enumerate() {
        let id = (0..row.len()).max_by(|a, b| row[*a].total_cmp(&row[*b])).unwrap_or(BLANK);
        if id == BLANK { continue; }
        match heard.last_mut() {
            Some((last, _, to)) if *last == id && *to + 1 == at => *to = at,
            _ => heard.push((id, at, at)),
        }
    }
    let mut words: Vec<(String, usize, usize)> = Vec::new();
    for (id, from, to) in heard {
        let piece = &tokens[id];
        match piece.strip_prefix('▁') {
            Some(start) => words.push((start.to_owned(), from, to)),
            None => match words.last_mut() {
                Some((word, _, end)) => { word.push_str(piece); *end = to; }
                None => words.push((piece.clone(), from, to)),
            },
        }
    }
    // The comma is a letter of its own for the model, right behind the word.
    for (word, ..) in &mut words { while word.ends_with([',', '?', '.']) { word.pop(); } }
    let at = (0..words.len().min(5)).find(|i| words[*i].0.to_lowercase() == "não" && words.get(i + 1).is_some_and(|w| w.0.to_lowercase() != "não"))?;
    let next = words.get(at + 1)?;
    let sample = |row: usize| (row * pcm.len() / rows).min(pcm.len());
    let loud = |part: &[f32]| (part.iter().map(|s| s * s).sum::<f32>() / part.len().max(1) as f32).sqrt();
    let mut levels: Vec<f32> = pcm.chunks(WINDOW).map(loud).collect();
    levels.sort_unstable_by(f32::total_cmp);
    let voice = levels[levels.len() * 9 / 10];
    // The model may tell of a letter a little before or after it is heard. So the silence counts
    // only after a sound, and not the one before the sentence.
    let (mut run, mut longest, mut begun) = (0, 0, false);
    for part in pcm[sample(words[at].1)..sample(next.1 + 3)].chunks(WINDOW) {
        let level = loud(part);
        if level > voice * 0.1 {
            if begun { longest = longest.max(run); }
            begun |= level > voice * 0.3;
            run = 0;
        } else {
            run += part.len();
        }
    }
    // It often knows the next word before the sound of it, and then the silence is the end of this.
    if begun { longest = longest.max(run); }
    Some(longest / 16)
}

/// Two readings of one sentence, before and after a pause, as one text. The model starts each with
/// a capital letter and ends it with a full stop.
pub fn join(before: &str, after: &str) -> String {
    // After these the sentence goes on.
    const GOES_ON: &[&str] = &[
        "e", "ou", "mas", "que", "para", "pra", "pro", "por", "pelo", "pela", "com", "sem", "de", "do", "da", "dos", "das", "no", "na", "nos", "nas", "em", "num", "numa", "ao", "aos", "à", "às",
        "o", "a", "os", "as", "um", "uma", "sobre", "até", "quando", "se", "porque", "como", "onde", "depois", "então", "também", "chamado", "chamada", "dizendo", "escrito",
    ];
    let (before, after) = (before.trim(), after.trim());
    if before.is_empty() || after.is_empty() {
        return if before.is_empty() { after } else { before }.to_owned();
    }
    let first = after.split_whitespace().next().unwrap_or_default();
    let low = first.to_lowercase();
    if GOES_ON.contains(&low.trim_end_matches(',')) && !before.ends_with('?') {
        return format!("{} {low}{}", before.trim_end_matches(['.', ',']), &after[first.len()..]);
    }
    if before.ends_with(['.', '?', '!', ',']) { format!("{before} {after}") } else { format!("{before}. {after}") }
}

/// Join the hyphenated words the model writes apart.
fn tidy(text: &str) -> String {
    let mut out = format!(" {} ", text.trim());
    for (from, to) in [(" e mail", " e-mail"), (" E mail", " E-mail"), (" wi fi", " Wi-Fi"), (" print screen", " print")] {
        out = out.replace(from, to);
    }
    out.trim().to_owned()
}

#[derive(Clone)]
struct Beam {
    /// Text with '▁' marking word starts, as the model spells it.
    text: String,
    last: usize,
    /// Path probability ending in blank and in the last token.
    blank: f32,
    token: f32,
    /// Vocabulary score of finished words, then the byte where the open word starts.
    settled: f32,
    word: usize,
    command: bool,
}

impl Beam {
    fn acoustic(&self) -> f32 {
        add(self.blank, self.token)
    }

    fn total(&self, vocab: &Vocabulary, complete: bool) -> f32 {
        let word = self.text[self.word..].to_lowercase();
        self.acoustic() + self.settled + vocab.score(&word, complete, self.command)
    }

    fn extend(&self, id: usize, piece: &str, vocab: &Vocabulary) -> Self {
        let mut next = self.clone();
        (next.last, next.blank, next.token) = (id, f32::NEG_INFINITY, f32::NEG_INFINITY);
        if piece.starts_with('▁') {
            let word = self.text[self.word..].to_lowercase();
            let bare = word.trim_matches(['.', ',', '?', '!']);
            if !bare.is_empty() {
                next.settled += vocab.score(&word, true, self.command);
                next.command = Vocabulary::can_start_command(Some(bare)) || word.ends_with(['.', ',', '?', '!']);
            }
            next.word = self.text.len() + '▁'.len_utf8();
        }
        next.text.push_str(piece);
        next
    }
}

fn add(a: f32, b: f32) -> f32 {
    let (hi, lo) = if a > b { (a, b) } else { (b, a) };
    if lo == f32::NEG_INFINITY { hi } else { hi + (lo - hi).exp().ln_1p() }
}

/// CTC prefix beam search that also weighs how plausible each word is.
fn decode(scores: &[f32], tokens: &[String], vocab: &Vocabulary) -> String {
    let mut beams = vec![Beam {
        text: String::new(),
        last: BLANK,
        blank: 0.0,
        token: f32::NEG_INFINITY,
        settled: 0.0,
        word: 0,
        command: true,
    }];
    let mut order: Vec<usize> = Vec::with_capacity(tokens.len());
    for row in scores.chunks_exact(tokens.len()) {
        order.clear();
        order.extend((0..tokens.len()).filter(|t| row[*t] >= FLOOR));
        order.sort_unstable_by(|a, b| row[*b].total_cmp(&row[*a]));
        order.truncate(TOP_TOKENS);
        let mut next: HashMap<(String, usize), Beam> = HashMap::with_capacity(BEAM * TOP_TOKENS);
        for beam in &beams {
            let total = beam.acoustic();
            let mut stay = beam.clone();
            (stay.blank, stay.token) = (f32::NEG_INFINITY, f32::NEG_INFINITY);
            for &id in &order {
                let p = row[id];
                if id == BLANK {
                    stay.blank = total + p;
                    continue;
                }
                // A repeated token extends the same sound unless a blank came between.
                let from = if id == beam.last {
                    stay.token = beam.token + p;
                    beam.blank
                } else {
                    total
                };
                if from + p > f32::NEG_INFINITY {
                    let mut grown = beam.extend(id, &tokens[id], vocab);
                    grown.token = from + p;
                    merge(&mut next, grown);
                }
            }
            if stay.acoustic() > f32::NEG_INFINITY {
                merge(&mut next, stay);
            }
        }
        if next.is_empty() {
            continue;
        }
        let mut ranked: Vec<(f32, Beam)> =
            next.into_values().map(|b| (b.total(vocab, false), b)).collect();
        // The text breaks ties so the same audio always gives the same answer.
        ranked.sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.text.cmp(&b.1.text)));
        ranked.truncate(BEAM);
        beams = ranked.into_iter().map(|(_, b)| b).collect();
    }
    beams
        .iter()
        .max_by(|a, b| a.total(vocab, true).total_cmp(&b.total(vocab, true)))
        .map(|b| b.text.replace('▁', " ").trim().to_owned())
        .unwrap_or_default()
}

fn merge(all: &mut HashMap<(String, usize), Beam>, beam: Beam) {
    all.entry((beam.text.clone(), beam.last))
        .and_modify(|b| {
            b.blank = add(b.blank, beam.blank);
            b.token = add(b.token, beam.token);
        })
        .or_insert(beam);
}

struct Job {
    id: u64,
    pcm: Vec<f32>,
    vocab: Vocabulary,
    cancel: Cancel,
}

/// Leaves one core for the rest of the computer, which matters on old quad-cores.
pub fn threads() -> usize {
    std::thread::available_parallelism().map_or(2, |n| n.get()).saturating_sub(1).clamp(1, 3)
}

const LOADING: u8 = 0;
const READY: u8 = 1;
const FAILED: u8 = 2;

/// Runs the precise model on its own thread so microphone audio is never lost.
pub struct PreciseWorker {
    jobs: mpsc::Sender<Job>,
    results: mpsc::Receiver<(u64, Result<String>)>,
    state: Arc<AtomicU8>,
    running: Option<(u64, usize, Cancel)>,
    cloud: bool,
    /// Answer for the current recording, kept until `finish` takes it.
    answer: Option<Result<String>>,
    next: u64,
}

#[derive(Clone)]
enum Cancel {
    Local(Arc<RunOptions>),
    Cloud(Arc<std::sync::atomic::AtomicBool>),
}

impl PreciseWorker {
    /// Reads with Whisper on OpenRouter. `report` hears how long each answer took, or why
    /// there was none.
    pub fn cloud(key: &str, report: impl Fn(std::result::Result<u128, String>) + Send + 'static) -> Option<Self> {
        let engine = crate::cloud::Cloud::new(key).map_err(|e| tracing::warn!("Cloud transcription unavailable: {e:#}")).ok()?;
        let (jobs, job_rx) = mpsc::channel::<Job>();
        let (result_tx, results) = mpsc::channel();
        std::thread::Builder::new()
            .name("buadive-voice-cloud".into())
            .spawn(move || {
                while let Ok(mut job) = job_rx.recv() {
                    while let Ok(newer) = job_rx.try_recv() {
                        job = newer;
                    }
                    let Cancel::Cloud(stale) = &job.cancel else { continue };
                    let started = Instant::now();
                    let result = engine.transcribe(&job.pcm, stale);
                    if !stale.load(Ordering::SeqCst) {
                        report(result.as_ref().map(|_| started.elapsed().as_millis()).map_err(|e| format!("{e:#}")));
                    }
                    if result_tx.send((job.id, result)).is_err() {
                        break;
                    }
                }
            })
            .ok()?;
        Some(Self { jobs, results, state: Arc::new(AtomicU8::new(READY)), running: None, cloud: true, answer: None, next: 1 })
    }

    pub fn is_cloud(&self) -> bool {
        self.cloud
    }

    /// `None` when the model is not installed. `on_ready` runs once it can be used.
    pub fn start(model: PathBuf, on_ready: impl FnOnce() + Send + 'static) -> Option<Self> {
        if !model.is_file() {
            return None;
        }
        let (jobs, job_rx) = mpsc::channel::<Job>();
        let (result_tx, results) = mpsc::channel();
        let state = Arc::new(AtomicU8::new(LOADING));
        let shared = Arc::clone(&state);
        std::thread::Builder::new()
            .name("buadive-voice-precise".into())
            .spawn(move || {
                let started = Instant::now();
                let threads = threads();
                let mut engine = match PreciseEngine::load(&model, threads) {
                    Ok(engine) => engine,
                    Err(e) => {
                        tracing::warn!("Precise Portuguese model unavailable, using Vosk: {e:#}");
                        shared.store(FAILED, Ordering::SeqCst);
                        return;
                    }
                };
                // The first run allocates buffers. Pay that before the user speaks.
                let _ = engine.transcribe(&[0.0; 16_000], &Vocabulary::new([], []));
                shared.store(READY, Ordering::SeqCst);
                on_ready();
                tracing::info!("Precise Portuguese model ready in {}ms", started.elapsed().as_millis());
                while let Ok(mut job) = job_rx.recv() {
                    // Only the newest recording matters.
                    while let Ok(newer) = job_rx.try_recv() {
                        job = newer;
                    }
                    let started = Instant::now();
                    let Cancel::Local(options) = &job.cancel else { continue };
                    let result = engine.run(&job.pcm, &job.vocab, options);
                    tracing::info!(
                        "Precise pass: {:.1}s of audio in {}ms",
                        job.pcm.len() as f32 / 16_000.0,
                        started.elapsed().as_millis()
                    );
                    if result_tx.send((job.id, result)).is_err() {
                        break;
                    }
                }
            })
            .ok()?;
        Some(Self { jobs, results, state, running: None, cloud: false, answer: None, next: 1 })
    }

    pub fn available(&self) -> bool {
        self.state.load(Ordering::SeqCst) != FAILED
    }

    pub fn pending(&self) -> bool {
        self.running.is_some()
    }

    /// Starts recognizing a recording and drops any older one.
    pub fn submit(&mut self, pcm: &[f32], vocab: Vocabulary) -> Result<()> {
        self.cancel();
        let cancel = if self.cloud { Cancel::Cloud(Default::default()) } else { Cancel::Local(Arc::new(RunOptions::new()?)) };
        let id = self.next;
        self.next += 1;
        self.jobs
            .send(Job { id, pcm: pcm.to_vec(), vocab, cancel: cancel.clone() })
            .ok()
            .context("O reconhecimento preciso parou")?;
        self.running = Some((id, pcm.len(), cancel));
        Ok(())
    }

    /// The user kept talking: free the CPU right away.
    pub fn cancel(&mut self) {
        self.answer = None;
        match self.running.take() {
            Some((_, _, Cancel::Local(options))) => { let _ = options.terminate(); }
            Some((_, _, Cancel::Cloud(stale))) => stale.store(true, Ordering::SeqCst),
            None => {}
        }
    }

    /// The answer for the current recording if it is already done.
    pub fn peek(&mut self) -> Option<&str> {
        let id = self.running.as_ref()?.0;
        while let Ok((done, result)) = self.results.try_recv() {
            if done == id {
                self.answer = Some(result);
            }
        }
        self.answer.as_ref()?.as_deref().ok()
    }

    /// Waits for the current recording. `None` means Vosk's text should be used.
    pub fn finish(&mut self, keep_waiting: impl Fn() -> bool) -> Option<String> {
        let (id, samples) = self.running.as_ref().map(|r| (r.0, r.1))?;
        if let Some(result) = self.answer.take() {
            self.running = None;
            return result.map_err(|e| tracing::warn!("Precise pass failed: {e:#}")).ok();
        }
        let limit = Duration::from_millis(4000 + samples as u64 / 16 * 2);
        let started = Instant::now();
        while started.elapsed() < limit && self.available() && keep_waiting() {
            match self.results.recv_timeout(Duration::from_millis(40)) {
                Ok((done, result)) if done == id => {
                    self.running = None;
                    return result.map_err(|e| tracing::warn!("Precise pass failed: {e:#}")).ok();
                }
                Ok(_) | Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        tracing::warn!("Precise pass did not finish in time, using Vosk");
        self.cancel();
        None
    }
}

impl Drop for PreciseWorker {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens() -> Vec<String> {
        include_str!("../data/pt-tokens.txt")
            .lines()
            .map(|l| l.rsplit_once(' ').unwrap().0.to_owned())
            .collect()
    }

    /// One frame per listed token with the given probabilities, blanks in between.
    fn frames(steps: &[&[(&str, f32)]]) -> Vec<f32> {
        let tokens = tokens();
        let mut out = Vec::new();
        for step in steps {
            let mut row = vec![-20.0f32; tokens.len()];
            for (piece, p) in *step {
                row[tokens.iter().position(|t| t == piece).unwrap()] = p.ln();
            }
            out.extend(row);
            let mut blank = vec![-20.0f32; tokens.len()];
            blank[BLANK] = 0.0;
            out.extend(blank);
        }
        out
    }

    #[test]
    fn close_sounds_resolve_to_the_command_only_at_the_start() {
        let vocab = Vocabulary::new([], []);
        // "aba" slightly louder than "abra".
        let first = frames(&[&[("▁a", 1.0)], &[("b", 1.0)], &[("a", 0.6), ("ra", 0.4)], &[("▁o", 1.0)]]);
        assert_eq!(decode(&first, &tokens(), &vocab), "abra o");
        let later = frames(&[
            &[("▁e", 0.5), ("▁a", 0.5)], &[("▁a", 1.0)], &[("b", 1.0)], &[("a", 0.9), ("ra", 0.1)],
        ]);
        assert!(decode(&later, &tokens(), &vocab).ends_with('a'));
        // A clear word always wins over the vocabulary.
        let clear = frames(&[&[("▁a", 1.0)], &[("b", 1.0)], &[("a", 0.99999), ("ra", 0.00001)]]);
        assert_eq!(decode(&clear, &tokens(), &vocab), "aba");
    }

    #[test]
    fn a_pause_after_no_is_heard() {
        let tokens = tokens();
        // One row is 80 ms, and every piece is heard in one of them.
        let row = |piece: Option<&str>| {
            let mut row = vec![-20.0f32; tokens.len()];
            row[piece.map_or(BLANK, |p| tokens.iter().position(|t| t == p).unwrap())] = 0.0;
            row
        };
        let said = |rest: usize| {
            let mut rows = vec![row(None), row(Some("▁n")), row(Some("ão"))];
            rows.extend((0..rest + 1).map(|_| row(None)));
            rows.extend([row(Some("▁a")), row(Some("b")), row(Some("re")), row(None)]);
            let voice = |n: usize| (0..n).map(|i| (i as f32 * 0.3).sin() * 0.3).collect::<Vec<f32>>();
            let pcm = [voice(4 * 1_280), vec![0.001; rest * 1_280], voice(4 * 1_280)].concat();
            (rows.concat(), pcm)
        };
        let (scores, pcm) = said(4);
        assert!(silence_after_no(&scores, &tokens, &pcm).unwrap() >= PAUSE);
        // "Não abre" in one breath, and the closed mouth of a consonant.
        for rest in [0, 1] {
            let (scores, pcm) = said(rest);
            assert!(silence_after_no(&scores, &tokens, &pcm).unwrap() < PAUSE, "{rest}");
        }
        assert_eq!(opening_no("Não abre o"), Some((4, 4)));
        assert_eq!(opening_no("Jarvis, não abre"), Some((12, 12)));
        assert_eq!(opening_no("Não, abre"), Some((4, 5)));
        assert_eq!(opening_no("Não, não, abre"), Some((10, 11)));
        assert!(opening_no("Não").is_none() && opening_no("Abre o Discord e o YouTube não").is_none());
    }

    #[test]
    fn repeated_tokens_need_a_blank_and_silence_is_empty() {
        let vocab = Vocabulary::new([], []);
        let tokens = tokens();
        let mut held = vec![-20.0f32; tokens.len()];
        held[tokens.iter().position(|t| t == "▁a").unwrap()] = 0.0;
        assert_eq!(decode(&[held.clone(), held].concat(), &tokens, &vocab), "a");
        assert_eq!(decode(&frames(&[]), &tokens, &vocab), "");
        let double = frames(&[&[("▁c", 1.0)], &[("ar", 1.0)], &[("r", 1.0)], &[("r", 1.0)], &[("o", 1.0)]]);
        assert_eq!(decode(&double, &tokens, &vocab), "carrro");
        assert_eq!(tidy("Abre o e mail."), "Abre o e-mail.");
    }

    #[test]
    fn a_sentence_read_in_two_pieces_is_one_again() {
        assert_eq!(join("Escreve um e-mail.", "Para o João."), "Escreve um e-mail para o João.");
        assert_eq!(join("Abra o Brave.", "E pesquise gatos."), "Abra o Brave e pesquise gatos.");
        assert_eq!(join("Abra o Brave.", "Pesquise gatos."), "Abra o Brave. Pesquise gatos.");
        assert_eq!(join("Fecha a aba", "Abre o Discord."), "Fecha a aba. Abre o Discord.");
        assert_eq!(join("Que horas são?", "E o tempo?"), "Que horas são? E o tempo?");
        assert_eq!(join("", "Oi."), "Oi.");
        assert_eq!(join("Oi.", ""), "Oi.");
    }

    #[test]
    fn missing_model_falls_back_without_a_worker() {
        assert!(PreciseWorker::start(PathBuf::from("nao-existe.onnx"), || {}).is_none());
    }
}
