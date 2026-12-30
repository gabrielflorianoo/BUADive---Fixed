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

#[repr(C)]
struct Status { line: u8, flag: u8, percent: u8, saver: u8, seconds: u32, full: u32 }

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetSystemPowerStatus(status: *mut Status) -> i32;
    fn GetDiskFreeSpaceExW(folder: *const u16, free: *mut u64, total: *mut u64, all_free: *mut u64) -> i32;
}

/// The charge in percent and whether it is plugged in. `None` without a battery.
pub fn battery() -> Option<(u8, bool)> {
    let mut s = Status { line: 0, flag: 0, percent: 0, saver: 0, seconds: 0, full: 0 };
    (unsafe { GetSystemPowerStatus(&mut s) } != 0 && s.flag & 128 == 0 && s.percent <= 100).then_some((s.percent, s.line == 1))
}

/// Free and whole space of the drive of Windows, in bytes.
pub fn disk() -> Option<(u64, u64)> {
    let drive: Vec<u16> = format!("{}\\", std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into())).encode_utf16().chain([0]).collect();
    let (mut free, mut total, mut all) = (0, 0, 0);
    (unsafe { GetDiskFreeSpaceExW(drive.as_ptr(), &mut free, &mut total, &mut all) } != 0).then_some((free, total))
}
