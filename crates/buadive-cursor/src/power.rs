//! Turning the computer off, and the sound of a reminder.
use anyhow::{anyhow, Result};
use std::os::windows::process::CommandExt;

#[link(name = "powrprof")]
unsafe extern "system" {
    fn SetSuspendState(hibernate: u8, force: u8, no_wakes: u8) -> u8;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn MessageBeep(kind: u32) -> i32;
}

/// Tests go all the way to here and no further.
fn only_a_test() -> bool { std::env::var_os("BUADIVE_KEEP_ON").is_some() }

/// `restart` or not. Programs with something unsaved still ask, as with the button in the menu.
pub fn off(restart: bool) -> Result<()> {
    if only_a_test() { return Ok(()); }
    let done = std::process::Command::new("shutdown").args([if restart { "/r" } else { "/s" }, "/t", "0"]).creation_flags(0x0800_0000).output()?;
    if !done.status.success() { return Err(anyhow!("Windows refused: {}", String::from_utf8_lossy(&done.stderr).trim())); }
    Ok(())
}

pub fn sleep() -> Result<()> {
    if only_a_test() { return Ok(()); }
    if unsafe { SetSuspendState(0, 0, 0) } == 0 { return Err(anyhow!("this computer can't be put to sleep: {}", std::io::Error::last_os_error())); }
    Ok(())
}

/// The sound that Windows makes for a notice, three times.
pub fn chime() {
    for _ in 0..3 {
        unsafe { MessageBeep(0x40) };
        std::thread::sleep(std::time::Duration::from_millis(900));
    }
}
