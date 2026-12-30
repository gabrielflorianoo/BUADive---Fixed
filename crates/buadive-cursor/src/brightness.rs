//! The brightness of the screen of a notebook, and locking the computer.
use anyhow::{anyhow, Context, Result};
use std::ffi::c_void;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn DeviceIoControl(device: *mut c_void, code: u32, input: *const c_void, input_size: u32, output: *mut c_void, output_size: u32, returned: *mut u32, overlapped: *mut c_void) -> i32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn LockWorkStation() -> i32;
}

const QUERY_SUPPORTED: u32 = 0x23_0494;
const QUERY: u32 = 0x23_0498;
const SET: u32 = 0x23_049C;
/// Plugged in and on battery.
const BOTH: u8 = 3;
/// Some screens are black at 0, and then nobody finds the way back.
pub const DARKEST: u32 = 5;

/// `\\.\LCD` is the panel of a notebook. A desktop has none.
struct Panel(std::fs::File);

impl Panel {
    fn open() -> Result<Self> {
        let file = std::fs::OpenOptions::new().read(true).write(true).open(r"\\.\LCD").context("this computer has no screen of its own")?;
        Ok(Self(file))
    }

    fn ask(&self, code: u32, input: &[u8], output: &mut [u8]) -> Result<usize> {
        let mut got = 0;
        let ok = unsafe {
            DeviceIoControl(self.0.as_raw_handle(), code, input.as_ptr().cast(), input.len() as u32, output.as_mut_ptr().cast(), output.len() as u32, &mut got, std::ptr::null_mut())
        };
        if ok == 0 { return Err(std::io::Error::last_os_error()).context("the screen does not let its brightness be set"); }
        Ok(got as usize)
    }

    /// In percent, as it is now: which source of power counts, and the level for each of them.
    fn now(&self) -> Result<u32> {
        let mut out = [0u8; 3];
        if self.ask(QUERY, &[], &mut out)? < 3 { return Err(anyhow!("the screen did not tell its brightness")); }
        Ok(u32::from(if out[0] == 2 { out[2] } else { out[1] }))
    }

    /// The levels that this screen knows.
    fn levels(&self) -> Result<Vec<u8>> {
        let mut out = [0u8; 256];
        let n = self.ask(QUERY_SUPPORTED, &[], &mut out)?;
        Ok(out[..n].to_vec())
    }
}

/// The level of the screen that is nearest to `wanted`. A step up or down must change something,
/// also on a screen with only a few levels.
fn nearest(levels: &[u8], now: u32, wanted: u32) -> u32 {
    let all = levels.iter().map(|l| u32::from(*l));
    let better: Vec<u32> = all.clone().filter(|l| if wanted > now { *l > now } else { *l < now }).collect();
    let pool = if better.is_empty() { all.collect() } else { better };
    pool.into_iter().min_by_key(|l| l.abs_diff(wanted)).unwrap_or(wanted)
}

/// By the service of Windows, for screens that do not answer directly. It takes about a second.
fn by_service(to: Option<u32>, by: i32) -> Result<(u32, u32)> {
    let to = to.map_or_else(|| format!("$n+({by})"), |t| t.to_string());
    let script = format!(
        "$ErrorActionPreference='Stop';$n=[int](Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightness|Select-Object -First 1).CurrentBrightness;$t=[Math]::Max({DARKEST},[Math]::Min(100,{to}));\
         Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightnessMethods|Select-Object -First 1|Invoke-CimMethod -MethodName WmiSetBrightness -Arguments @{{Timeout=[uint32]0;Brightness=[byte]$t}}|Out-Null;\"$n $t\""
    );
    let out = std::process::Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-Command", &script]).creation_flags(0x0800_0000).output()?;
    let said = String::from_utf8_lossy(&out.stdout);
    let mut numbers = said.split_whitespace().filter_map(|n| n.parse().ok());
    numbers.next().zip(numbers.next()).filter(|_| out.status.success()).ok_or_else(|| anyhow!("the brightness of this screen can't be set by Windows"))
}

/// Sets the brightness `to` this many percent, or changes it `by` so many. Returns what it was and
/// what it is.
pub fn set(to: Option<u32>, by: i32) -> Result<(u32, u32)> {
    let direct = (|| {
        let panel = Panel::open()?;
        let now = panel.now()?;
        let wanted = to.map_or(now as i32 + by, |t| t as i32).clamp(DARKEST as i32, 100) as u32;
        if wanted == now { return Ok((now, now)); }
        let level = nearest(&panel.levels()?, now, wanted);
        panel.ask(SET, &[BOTH, level as u8, level as u8], &mut [])?;
        // Some drivers say yes and do nothing.
        let is = panel.now()?;
        if is == now && level != now { return Err(anyhow!("the screen kept its brightness")); }
        Ok((now, is))
    })();
    direct.or_else(|_| by_service(to, by))
}

/// Shows the lock screen, like Win+L, which no program may press.
pub fn lock() -> Result<()> {
    if unsafe { LockWorkStation() } == 0 { return Err(std::io::Error::last_os_error()).context("Windows did not lock"); }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_always_changes_something() {
        let few = [0, 25, 50, 75, 100];
        assert_eq!(nearest(&few, 50, 60), 75);
        assert_eq!(nearest(&few, 50, 40), 25);
        assert_eq!(nearest(&[], 50, 70), 70);
        let all: Vec<u8> = (0..=100).collect();
        assert_eq!(nearest(&all, 50, 70), 70);
    }
}
