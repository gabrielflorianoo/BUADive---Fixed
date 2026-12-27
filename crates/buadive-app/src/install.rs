//! Per-user, pinned voice pack. Download to staging and verify before publishing.
use anyhow::{Context, Result, ensure};
use buadive_core::{
    VoiceConfig,
    config::{PT_FOLDER, PT_MODEL, PT_PRECISE_BYTES, PT_PRECISE_MODEL, portuguese_pack},
};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use tokio::io::AsyncWriteExt;

const FILES: [(&str, &str, u64, &str); 5] = [
    (
        "vosk.whl",
        "https://files.pythonhosted.org/packages/c0/4c/deb0861f7da9696f8a255f1731bb73e9412cca29c4b3888a3fcb2a930a59/vosk-0.3.45-py3-none-win_amd64.whl",
        13997596,
        "6994ddc68556c7e5730c3b6f6bad13320e3519b13ce3ed2aa25a86724e7c10ac",
    ),
    (
        "runtime.whl",
        "https://files.pythonhosted.org/packages/a9/3e/27039badc39a1b01628b6b40b1ff1bf4a886e6dfb2f311c483606b7c86f7/onnxruntime-1.32.0-cp312-cp312-win_amd64.whl",
        16698767,
        "efe7456952c243a05a53d5b8732953625144642c2f3989094277f6217f0c0c40",
    ),
    (
        "silero_vad.onnx",
        "https://raw.githubusercontent.com/snakers4/silero-vad/v6.3/src/silero_vad/data/silero_vad.onnx",
        2204103,
        "f6f4407b41e05e277e7f5cfd9b9ae957b1dfe763c6076a934734c0b448e09b31",
    ),
    (
        "pt.zip",
        "https://alphacephei.com/vosk/models/vosk-model-small-pt-0.3.zip",
        32453112,
        "6e1ce909032e1afa7a88e68a3d628ecafff302bdf195befab308826c395e93b7",
    ),
    // NVIDIA stt_pt_fastconformer_hybrid_large_pc, CC BY-NC 4.0, exported by sherpa-onnx.
    (
        PT_PRECISE_MODEL,
        "https://huggingface.co/csukuangfj/sherpa-onnx-nemo-stt_pt_fastconformer_hybrid_large_pc-int8/resolve/main/model.int8.onnx",
        PT_PRECISE_BYTES,
        "cc4135abd8cf485f2588fa584a9fd2e006e26ab5cae23703e3db37c9151f75b5",
    ),
];

pub fn folder() -> Result<PathBuf> {
    Ok(
        PathBuf::from(
            std::env::var_os("LOCALAPPDATA").context("Missing local application folder")?,
        )
        .join("BUADive-Computer")
        .join(PT_FOLDER),
    )
}

pub fn configure(cfg: &mut VoiceConfig, dir: &Path) {
    cfg.enabled = true;
    cfg.use_portuguese(dir);
}

const LIBRARIES: [&str; 5] = [
    "onnxruntime.dll",
    "libvosk.dll",
    "libwinpthread-1.dll",
    "libstdc++-6.dll",
    "libgcc_s_seh-1.dll",
];

fn unpack(archive: &Path, root: &Path) -> Result<()> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(archive)?)?;
    for i in 0..zip.len() {
        let mut file = zip.by_index(i)?;
        if !file.is_file() {
            continue;
        }
        let Some(path) = file.enclosed_name() else {
            continue;
        };
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let out = if LIBRARIES.contains(&name) {
            root.join(name)
        } else if path.starts_with(PT_MODEL) {
            let model = root.join(PT_MODEL);
            match name {
                "final.mdl" => model.join("am/final.mdl"),
                "mfcc.conf" => model.join("conf/mfcc.conf"),
                "word_boundary.int" => model.join("graph/phones/word_boundary.int"),
                "Gr.fst" | "HCLr.fst" | "disambig_tid.int" | "phones.txt" => {
                    model.join("graph").join(name)
                }
                _ => root.join(path),
            }
        } else {
            continue;
        };
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::io::copy(&mut file, &mut std::fs::File::create(out)?)?;
    }
    Ok(())
}

pub async fn download(dir: &Path, mut progress: impl FnMut(u8)) -> Result<()> {
    let client = reqwest::Client::builder()
        .https_only(true)
        .connect_timeout(std::time::Duration::from_secs(15))
        .read_timeout(std::time::Duration::from_secs(45))
        .build()?;
    tokio::fs::create_dir_all(dir).await?;
    // Windows locks DLLs in use, so an installed pack only gets what it lacks.
    let upgrade = portuguese_pack().is_some_and(|pack| pack == dir);
    let files: Vec<_> = FILES.into_iter().filter(|f| !upgrade || f.0 == PT_PRECISE_MODEL).collect();
    let total = files.iter().map(|f| f.2).sum::<u64>();
    let mut received = 0;
    let mut percent = 0;
    for (name, url, size, hash) in files {
        let stage = dir.join(format!("{name}.part"));
        let dest = dir.join(name);
        let mut response = client.get(url).send().await?.error_for_status()?;
        let mut file = tokio::fs::File::create(&stage).await?;
        let mut digest = Sha256::new();
        let mut count = 0;
        while let Some(bytes) = response.chunk().await? {
            count += bytes.len() as u64;
            ensure!(count <= size, "Unexpected size for {name}");
            digest.update(&bytes);
            file.write_all(&bytes).await?;
            let current = ((received + count) * 100 / total) as u8;
            if current != percent {
                progress(current);
                percent = current;
            }
        }
        file.flush().await?;
        drop(file);
        ensure!(
            count == size && format!("{:x}", digest.finalize()) == hash,
            "Could not verify {name}. Retry the download."
        );
        if name.ends_with(".whl") || name.ends_with(".zip") {
            let (source, root) = (stage.clone(), dir.to_owned());
            tokio::task::spawn_blocking(move || unpack(&source, &root)).await??;
            tokio::fs::remove_file(stage).await?;
        } else {
            tokio::fs::rename(stage, dest).await?;
        }
        received += size;
    }
    if upgrade {
        return Ok(());
    }
    let model = dir.join(PT_MODEL);
    tokio::fs::write(
        model.join("conf/model.conf"),
        include_str!("../../../assets/vosk-pt.conf"),
    )
    .await?;
    ensure!(
        model.join("am/final.mdl").is_file(),
        "Missing Portuguese model"
    );
    for name in LIBRARIES {
        ensure!(dir.join(name).is_file(), "Missing {name} in voice pack");
    }
    Ok(())
}

#[tokio::test]
#[ignore = "Downloads the pinned Windows voice pack (188 MiB)"]
async fn verify_voice_pack() -> Result<()> {
    let path = std::env::temp_dir().join(format!("buadive-voice-test-{}", std::process::id()));
    std::fs::create_dir(&path)?;
    download(&path, |p| {
        if p % 10 == 0 {
            println!("{p}%");
        }
    })
    .await?;
    check_pack(&path)
}

#[cfg(test)]
fn check_pack(path: &Path) -> Result<()> {
    let mut cfg = VoiceConfig::default();
    configure(&mut cfg, path);
    let engine = buadive_voice::TranscribeEngine::load(
        Path::new(&cfg.transcribe_dll_path),
        Path::new(&cfg.stt_model_path),
        2,
        false,
    )?;
    println!("Loaded Vosk {}", engine.version());
    drop(engine);
    let vad = buadive_voice::VadEngine::load_or_fallback(Path::new(&cfg.vad_model_path), 512, 32);
    assert_eq!(vad.label(), "Silero Neural VAD");
    Ok(())
}

#[test]
#[ignore = "Requires a local BUA_DIVE_TEST_PACK directory"]
fn verify_existing_pack() -> Result<()> {
    let path = PathBuf::from(std::env::var("BUA_DIVE_TEST_PACK")?);
    check_pack(&path)
}
