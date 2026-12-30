//! How long the precise model reads, and whether a sentence read in pieces, cut at its pauses,
//! gives the same words. Needs the model, the runtime and recordings: see `voice-speed.yml`.
use buadive_voice::{precise, PreciseEngine, Resampler16k, Vocabulary};
use std::path::{Path, PathBuf};
use std::time::Instant;

fn wav(path: &Path) -> Vec<f32> {
    let data = std::fs::read(path).unwrap();
    let rate = u32::from_le_bytes(data[24..28].try_into().unwrap());
    let at = data.windows(4).position(|w| w == b"data").unwrap() + 8;
    let pcm: Vec<f32> = data[at..].chunks_exact(2).map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32_768.0).collect();
    Resampler16k::new(rate, 1).push_interleaved(&pcm)
}

/// Words without punctuation and capitals.
fn plain(text: &str) -> Vec<String> {
    text.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_owned).collect()
}

/// Words that are wrong, missing or too many.
fn errors(said: &[String], heard: &[String]) -> usize {
    let mut row: Vec<usize> = (0..=heard.len()).collect();
    for (i, s) in said.iter().enumerate() {
        let mut corner = row[0];
        row[0] = i + 1;
        for (j, h) in heard.iter().enumerate() {
            let next = (corner + usize::from(s != h)).min(row[j] + 1).min(row[j + 1] + 1);
            corner = std::mem::replace(&mut row[j + 1], next);
        }
    }
    row[heard.len()]
}

#[test]
#[ignore = "Needs the speech model"]
fn how_fast_and_how_well_it_reads() {
    let dir = PathBuf::from(std::env::var("BUA_VOICE").expect("BUA_VOICE is the folder with the model"));
    let model = dir.join("pt-fastconformer.int8.onnx");
    let vocab = Vocabulary::new([], []);
    // Each line: the text, then the recordings of its pieces.
    let list = std::fs::read_to_string(dir.join("list.tsv")).unwrap();
    let said: Vec<(String, Vec<Vec<f32>>)> = list.lines().filter(|l| !l.is_empty()).map(|l| {
        let mut cells = l.split('\t');
        (cells.next().unwrap().to_owned(), cells.map(|f| wav(&dir.join(f))).collect())
    }).collect();
    let whole = |pieces: &[Vec<f32>]| pieces.join(&vec![0.0005f32; 5_600][..]);
    let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
    for threads in [1, 2, 3].into_iter().filter(|t| *t <= cores) {
        for eager in [false, true] {
            let mut engine = PreciseEngine::load_with(&model, threads, eager).unwrap();
            engine.transcribe(&[0.0; 16_000], &vocab).unwrap();
            let (mut audio, begun) = (0.0, Instant::now());
            for _ in 0..3 {
                for (_, pieces) in &said {
                    let pcm = whole(pieces);
                    audio += pcm.len() as f64 / 16_000.0;
                    engine.transcribe(&pcm, &vocab).unwrap();
                }
            }
            let took = begun.elapsed().as_secs_f64();
            println!("[MEASURED] {threads} thread(s), {}: one second of speech is read in {:.0} ms", if eager { "awake" } else { "asleep" }, took / audio * 1000.0);
        }
    }
    let mut engine = PreciseEngine::load(&model, precise::threads()).unwrap();
    let (mut words, mut wrong_whole, mut wrong_pieces, mut last_whole, mut last_piece) = (0, 0, 0, 0.0, 0.0);
    for (text, pieces) in &said {
        let begun = Instant::now();
        let at_once = engine.transcribe(&whole(pieces), &vocab).unwrap();
        last_whole += begun.elapsed().as_secs_f64();
        let mut joined = String::new();
        let mut last = 0.0;
        for pcm in pieces {
            let begun = Instant::now();
            joined = precise::join(&joined, &engine.transcribe(pcm, &vocab).unwrap());
            last = begun.elapsed().as_secs_f64();
        }
        last_piece += last;
        let said = plain(text);
        let (a, b) = (errors(&said, &plain(&at_once)), errors(&said, &plain(&joined)));
        words += said.len();
        wrong_whole += a;
        wrong_pieces += b;
        println!("{a} {b} | {text}\n      at once: {at_once}\n      pieces:  {joined}");
    }
    let n = said.len() as f64;
    println!("[MEASURED] of {words} words, wrong at once: {wrong_whole}, in pieces: {wrong_pieces}. After the last word it reads for {:.0} ms at once, {:.0} ms in pieces", last_whole / n * 1000.0, last_piece / n * 1000.0);
    assert!(wrong_pieces <= wrong_whole + words / 25, "reading in pieces costs too many words");
}

/// Names and abbreviations, as people in Brazil say them. Prints what the program makes of each.
#[test]
#[ignore = "Needs the speech model"]
fn what_it_makes_of_names() {
    let dir = PathBuf::from(std::env::var("BUA_VOICE").expect("BUA_VOICE is the folder with the model"));
    let mut engine = PreciseEngine::load(&dir.join("pt-fastconformer.int8.onnx"), precise::threads()).unwrap();
    let vocab = Vocabulary::new([], []);
    let corrector = buadive_voice::ContextSpeechCorrector::new();
    let list = std::fs::read_to_string(dir.join("terms.tsv")).unwrap();
    // "Abre", "abra" and "abrir" are the same order, however the voice said it.
    let same = |text: &str| -> Vec<String> {
        plain(&text.replace("e-mail", "email").replace("E-mail", "email")).into_iter().map(|w| match w.as_str() {
            "abra" | "abrir" => "abre".into(), "feche" | "fechar" => "fecha".into(), "clique" | "clicar" => "clica".into(), "tire" => "tira".into(),
            "ligue" => "liga".into(), "pause" => "pausa".into(), "atualize" => "atualiza".into(), "pro" => "por".into(), _ => w,
        }).collect()
    };
    let (mut all, mut wrong) = (0, 0);
    for line in list.lines().filter(|l| !l.is_empty()) {
        let (text, file) = line.split_once('\t').unwrap();
        let heard = engine.transcribe(&wav(&dir.join(file)), &vocab).unwrap();
        let fixed = buadive_core::speech::fix_names(&corrector.correct(&buadive_core::speech::fix_names(&heard)).corrected);
        let bad = errors(&same(text), &same(&fixed));
        all += 1;
        wrong += usize::from(bad > 0);
        println!("[TERM] {} | {text} | {heard} | {fixed}", if bad == 0 { "ok " } else { "BAD" });
    }
    println!("[MEASURED] {wrong} of {all} sentences with a name have a wrong word");
    // 16 with the recordings of this voice, which spells "PDF" and "Run workflow" its own way.
    assert!(wrong * 100 <= all * 36, "names are read worse than before");
}

/// "Não, abre o YouTube" with pauses of different lengths, and "não abre o YouTube" in one breath.
#[test]
#[ignore = "Needs the speech model"]
fn an_order_after_a_no_is_heard_as_one() {
    let dir = PathBuf::from(std::env::var("BUA_VOICE").expect("BUA_VOICE is the folder with the model"));
    let mut engine = PreciseEngine::load(&dir.join("pt-fastconformer.int8.onnx"), precise::threads()).unwrap();
    let vocab = Vocabulary::new([], []);
    // Without the silence that the synthetic voice leaves at both ends.
    let trimmed = |pcm: Vec<f32>| {
        let loud = |s: &f32| s.abs() > 0.012;
        let (from, to) = (pcm.iter().position(loud).unwrap_or(0), pcm.iter().rposition(loud).map_or(pcm.len(), |i| i + 1));
        pcm[from..to].to_vec()
    };
    let list = std::fs::read_to_string(dir.join("nos.tsv")).unwrap();
    let rows: Vec<Vec<&str>> = list.lines().filter(|l| !l.is_empty()).map(|l| l.split('\t').collect()).collect();
    let orders: Vec<&str> = rows.iter().filter(|r| r[0] == "comma").map(|r| r[1]).collect();
    let clip = |kind: &str, order: &str| trimmed(wav(&dir.join(rows.iter().find(|r| r[0] == kind && r[1] == order).unwrap()[2])));
    let quiet = |ms: usize| (0..ms * 16).map(|i| if i % 2 == 0 { 0.0004 } else { -0.0004 }).collect::<Vec<f32>>();
    let mut found = std::collections::BTreeMap::new();
    for order in &orders {
        let paused = |ms: usize| [clip("no", order), quiet(ms), clip("order", order)].concat();
        for (kind, pcm) in [("comma", clip("comma", order)), ("breath", clip("breath", order)), ("pause 150", paused(150)), ("pause 250", paused(250)), ("pause 400", paused(400)), ("pause 700", paused(700))] {
            let heard = buadive_core::speech::fix_names(&engine.transcribe(&[quiet(200), pcm, quiet(200)].concat(), &vocab).unwrap());
            let meant = buadive_core::speech::without_opening_no(&heard);
            *found.entry(kind).or_insert(0usize) += usize::from(meant != heard);
            println!("[NO] {kind:9} | {:4} ms | {heard} | {meant}", engine.silence_after_no.map_or(-1, |ms| ms as i64));
        }
    }
    println!("[MEASURED] taken as an order after a \"não,\", of {}: {found:?}", orders.len());
    assert!(found["breath"] * 8 <= orders.len(), "\"não abre\" in one breath is no order");
    // Whatever was not heard as an order for certain is still asked about or decided by the agent.
    for kind in ["pause 250", "pause 400", "pause 700"] { assert!(found[kind] * 10 >= orders.len() * 8, "{kind}"); }
}
