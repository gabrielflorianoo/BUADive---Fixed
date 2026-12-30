//! Files that are rewritten at every step (the trace, the recent tabs), saved by one background
//! thread so that no action waits for a busy disk. Only the newest text of each file is written.
use parking_lot::{Condvar, Mutex};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Once};
use std::time::Duration;

/// Writes that arrive this close together become one.
const GATHER: Duration = Duration::from_millis(300);

static PENDING: Mutex<Option<HashMap<PathBuf, Arc<String>>>> = Mutex::new(None);
static ARRIVED: Condvar = Condvar::new();
static DISK: Mutex<()> = Mutex::new(());
static WRITER: Once = Once::new();

pub fn write(path: PathBuf, text: String) {
    WRITER.call_once(|| {
        let _ = std::thread::Builder::new().name("save-later".into()).spawn(|| loop {
            {
                let mut pending = PENDING.lock();
                while pending.as_ref().is_none_or(HashMap::is_empty) {
                    ARRIVED.wait(&mut pending);
                }
            }
            std::thread::sleep(GATHER);
            flush();
        });
    });
    PENDING.lock().get_or_insert_default().insert(path, Arc::new(text));
    ARRIVED.notify_one();
}

/// The newest text of the file, whether or not it reached the disk yet.
pub fn read(path: &Path) -> Option<String> {
    let waiting = PENDING.lock().as_ref().and_then(|p| p.get(path).cloned());
    waiting.map(|t| t.to_string()).or_else(|| std::fs::read_to_string(path).ok())
}

/// Writes what is waiting, now. Call it before the program ends.
pub fn flush() {
    let _disk = DISK.lock();
    let waiting: Vec<(PathBuf, Arc<String>)> = PENDING.lock().iter().flatten().map(|(p, t)| (p.clone(), t.clone())).collect();
    for (path, text) in waiting {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(&path, text.as_bytes());
        // A newer text may have come in while this one was being written.
        let mut pending = PENDING.lock();
        if let Some(map) = pending.as_mut() {
            if map.get(&path).is_some_and(|now| Arc::ptr_eq(now, &text)) {
                map.remove(&path);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_text_is_read_at_once_and_reaches_the_disk() {
        let path = std::env::temp_dir().join(format!("buadive-later-{}", std::process::id())).join("a.txt");
        write(path.clone(), "one".into());
        write(path.clone(), "two".into());
        assert_eq!(read(&path).as_deref(), Some("two"));
        flush();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "two");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}
