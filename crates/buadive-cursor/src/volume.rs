//! The volume of the computer, set to a number instead of nudged with keys. "Tira o som" twice
//! must not turn it on again, which is what the mute key does.
use anyhow::{anyhow, Context, Result};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{eMultimedia, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED};

/// Runs `body` with the speakers, on a thread of its own because of how COM is set up elsewhere.
fn speakers<T: Send>(body: impl FnOnce(&IAudioEndpointVolume) -> windows::core::Result<T> + Send) -> Result<T> {
    std::thread::scope(|s| {
        s.spawn(|| unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().context("COM")?;
            let done = (|| {
                let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
                let volume: IAudioEndpointVolume = all.GetDefaultAudioEndpoint(eRender, eMultimedia)?.Activate(CLSCTX_ALL, None)?;
                body(&volume)
            })();
            CoUninitialize();
            done.context("no speakers were found")
        })
        .join()
        .unwrap_or_else(|_| Err(anyhow!("the volume could not be set")))
    })
}

/// Sets the volume to `percent` and turns the sound on, unless it is 0. Returns what it was.
pub fn set(percent: u32) -> Result<u32> {
    let to = percent.min(100) as f32 / 100.0;
    speakers(|v| unsafe {
        let was = v.GetMasterVolumeLevelScalar()?;
        v.SetMasterVolumeLevelScalar(to, std::ptr::null())?;
        if to > 0.0 { v.SetMute(false, std::ptr::null())?; }
        Ok((was * 100.0).round() as u32)
    })
}

/// Moves the volume by `percent` points. Returns where it is now.
pub fn change(percent: i32) -> Result<u32> {
    speakers(|v| unsafe {
        let was = (v.GetMasterVolumeLevelScalar()? * 100.0).round() as i32;
        let to = (was + percent).clamp(0, 100);
        v.SetMasterVolumeLevelScalar(to as f32 / 100.0, std::ptr::null())?;
        if to > 0 { v.SetMute(false, std::ptr::null())?; }
        Ok(to as u32)
    })
}

pub fn mute(silent: bool) -> Result<()> {
    speakers(|v| unsafe { v.SetMute(silent, std::ptr::null()) })
}
