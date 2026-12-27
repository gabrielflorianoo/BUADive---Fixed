//! cargo run --release -p buadive-voice --example transcribe -- <model.onnx> <16 kHz mono wav>...
use buadive_voice::{PreciseEngine, Vocabulary};
use std::path::Path;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    anyhow::ensure!(args.len() >= 2, "Uso: transcribe <model.onnx> <arquivo.wav>...");
    let mut engine = PreciseEngine::load(Path::new(&args[0]), 2)?;
    let vocab = Vocabulary::new([], []);
    for path in &args[1..] {
        let bytes = std::fs::read(path)?;
        let data = bytes.windows(4).position(|w| w == b"data").map_or(44, |i| i + 8);
        let pcm: Vec<f32> = bytes[data..]
            .chunks_exact(2)
            .map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0)
            .collect();
        println!("{path}\t{}", engine.transcribe(&pcm, &vocab)?);
    }
    Ok(())
}
