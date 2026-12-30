//! What plays in any program, whether it is in front or not. Windows keeps a list of it for the
//! media keys, and unlike those keys it tells what is playing already: "pausa" twice must not
//! start the music again.
use anyhow::{anyhow, Result};
use std::time::{Duration, Instant};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

/// One that plays or could go on playing.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Playing {
    /// The program, such as "Spotify.exe" or "MSEdge".
    pub app: String,
    pub plays: bool,
    /// The one that the media keys would go to.
    pub current: bool,
}

/// What came of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Came {
    /// The program that did it.
    Done(String),
    /// It was like that already.
    Already(String),
    /// Nothing plays, or nothing is there that could.
    Nothing,
}

/// Programs that only play music. Everything else may show a video.
fn is_music(app: &str) -> bool {
    let app = app.to_lowercase();
    ["spotify", "deezer", "music", "itunes", "tidal", "winamp", "foobar", "aimp"].iter().any(|m| app.contains(m))
}

/// Which of them is meant. `of` is "music", "video" or nothing, and `front` the program in front.
pub fn meant(all: &[Playing], play: bool, of: &str, front: &str) -> Option<usize> {
    let mut left: Vec<usize> = (0..all.len()).filter(|i| all[*i].plays != play).collect();
    let mut keep = |test: &dyn Fn(&Playing) -> bool| {
        let some: Vec<usize> = left.iter().copied().filter(|i| test(&all[*i])).collect();
        if !some.is_empty() { left = some; }
    };
    match of {
        "music" => keep(&|p| is_music(&p.app)),
        "video" => keep(&|p| !is_music(&p.app)),
        _ => {}
    }
    let front = front.to_lowercase();
    let front = front.trim_end_matches(".exe");
    keep(&|p| front.len() >= 3 && p.app.to_lowercase().contains(front));
    keep(&|p| p.current);
    left.first().copied()
}

/// Runs `body` on a thread of its own because of how COM is set up elsewhere. A program that does
/// not answer holds nobody up.
fn with_list<T: Send + 'static>(body: impl FnOnce(&Manager) -> windows::core::Result<T> + Send + 'static) -> Result<T> {
    let (tell, told) = std::sync::mpsc::channel();
    std::thread::Builder::new().name("buadive-media".into()).spawn(move || {
        let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
        let done = Manager::RequestAsync().and_then(|m| m.get()).and_then(|m| body(&m));
        let _ = tell.send(done);
        if com { unsafe { CoUninitialize() }; }
    })?;
    Ok(told.recv_timeout(Duration::from_secs(2)).map_err(|_| anyhow!("Windows did not tell what is playing"))??)
}

fn list(manager: &Manager) -> windows::core::Result<Vec<(Session, Playing)>> {
    let now = manager.GetCurrentSession().ok().and_then(|s| s.SourceAppUserModelId().ok());
    let all = manager.GetSessions()?;
    let mut out = Vec::new();
    for i in 0..all.Size()? {
        let Ok(one) = all.GetAt(i) else { continue };
        let Ok(app) = one.SourceAppUserModelId() else { continue };
        let plays = match one.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()) {
            Ok(Status::Playing) => true,
            Ok(Status::Paused | Status::Stopped) => false,
            // Still being opened, or closed.
            _ => continue,
        };
        out.push((one, Playing { current: now.as_ref() == Some(&app), app: app.to_string(), plays }));
    }
    Ok(out)
}

/// Lets the music or the video go on, or stops it, wherever it is.
pub fn set_playing(play: bool, of: &str, front: &str) -> Result<Came> {
    let (of, front) = (of.to_owned(), front.to_owned());
    with_list(move |manager| {
        let all = list(manager)?;
        let told: Vec<Playing> = all.iter().map(|(_, p)| p.clone()).collect();
        let Some(i) = meant(&told, play, &of, &front) else {
            return Ok(told.iter().find(|p| p.plays == play).map_or(Came::Nothing, |p| Came::Already(name(&p.app))));
        };
        let one = &all[i].0;
        let asked = if play { one.TryPlayAsync()?.get()? } else { one.TryPauseAsync()?.get()? };
        // The program says yes before it did it, and some say yes and do nothing.
        let begun = Instant::now();
        while asked && begun.elapsed() < Duration::from_millis(700) {
            if (one.GetPlaybackInfo()?.PlaybackStatus()? == Status::Playing) == play {
                return Ok(Came::Done(name(&told[i].app)));
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        Ok(Came::Nothing)
    })
}

/// The title and who it is by, of what is playing now.
pub fn title() -> Result<Option<(String, String)>> {
    with_list(|manager| {
        let all = list(manager)?;
        let told: Vec<Playing> = all.iter().map(|(_, p)| p.clone()).collect();
        let Some(i) = meant(&told, false, "music", "") else { return Ok(None) };
        let about = all[i].0.TryGetMediaPropertiesAsync()?.get()?;
        let title = about.Title()?.to_string();
        Ok((!title.trim().is_empty()).then(|| (title, about.Artist().map(|a| a.to_string()).unwrap_or_default())))
    })
}

/// "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify" and "Spotify.exe" as people say it.
fn name(app: &str) -> String {
    let last = app.rsplit('!').next().unwrap_or(app).rsplit(['\\', '/']).next().unwrap_or(app);
    let last = last.strip_suffix(".exe").unwrap_or(last);
    match last.to_lowercase().as_str() {
        "msedge" => "Edge".into(),
        "chrome" => "Chrome".into(),
        "app" | "" => "the player".into(),
        // Firefox and Brave may only give a number.
        l if l.chars().filter(|c| c.is_ascii_digit()).count() > l.len() / 3 => "the browser".into(),
        _ => last.split('.').next().unwrap_or(last).to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(app: &str, plays: bool, current: bool) -> Playing { Playing { app: app.into(), plays, current } }

    #[test]
    fn the_right_one_is_paused() {
        let all = [one("Brave", true, true), one("Spotify.exe", true, false), one("MSEdge", false, false)];
        assert_eq!(meant(&all, false, "", ""), Some(0));
        assert_eq!(meant(&all, false, "music", "brave.exe"), Some(1));
        assert_eq!(meant(&all, false, "video", ""), Some(0));
        assert_eq!(meant(&all, false, "", "Spotify.exe"), Some(1));
        // What plays already is not started, and what stands still is not paused.
        assert_eq!(meant(&all, true, "", ""), Some(2));
        assert_eq!(meant(&all[..1], true, "", ""), None);
        // Music in the browser, if nothing else plays.
        assert_eq!(meant(&all[..1], false, "music", ""), Some(0));
        assert_eq!(meant(&[], false, "", ""), None);
    }

    #[test]
    fn names_are_as_people_say_them() {
        assert_eq!(name("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"), "Spotify");
        assert_eq!(name("Spotify.exe"), "Spotify");
        assert_eq!(name("308046B0AF4A39CB"), "the browser");
        assert_eq!(name("MSEdge"), "Edge");
    }
}
