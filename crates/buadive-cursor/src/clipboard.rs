use anyhow::{anyhow, Context, Result};
use arboard::{Clipboard, ImageData};
use std::borrow::Cow;
use std::ffi::c_void;
use std::path::{Path, PathBuf};

const CF_HDROP: u32 = 15;
const GMEM_MOVEABLE: u32 = 0x0002;
const GMEM_ZEROINIT: u32 = 0x0040;

#[repr(C)]
struct DropFilesHeader {
    p_files: u32,
    pt_x: i32,
    pt_y: i32,
    f_nc: i32,
    f_wide: i32,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn OpenClipboard(hwnd_new_owner: *mut c_void) -> i32;
    fn EmptyClipboard() -> i32;
    fn SetClipboardData(u_format: u32, h_mem: *mut c_void) -> *mut c_void;
    fn CloseClipboard() -> i32;
    fn GetClipboardData(u_format: u32) -> *mut c_void;
    fn EnumClipboardFormats(u_format: u32) -> u32;
    fn GetClipboardSequenceNumber() -> u32;
    fn GetClipboardOwner() -> *mut c_void;
    fn IsHungAppWindow(hwnd: *mut c_void) -> i32;
    fn RegisterClipboardFormatW(name: *const u16) -> u32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GlobalAlloc(u_flags: u32, dw_bytes: usize) -> *mut c_void;
    fn GlobalLock(h_mem: *mut c_void) -> *mut c_void;
    fn GlobalUnlock(h_mem: *mut c_void) -> i32;
    fn GlobalFree(h_mem: *mut c_void) -> *mut c_void;
    fn GlobalSize(h_mem: *mut c_void) -> usize;
}

/// Everything on the clipboard, to be put back later.
pub struct Kept(Vec<(u32, Vec<u8>)>);

/// Closes the clipboard however the function ends.
struct Opened;

impl Opened {
    fn new() -> Option<Self> {
        for _ in 0..5 {
            if unsafe { OpenClipboard(std::ptr::null_mut()) } != 0 { return Some(Self); }
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
        None
    }

    fn put(&self, format: u32, data: &[u8]) -> bool {
        unsafe {
            let mem = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, data.len().max(1));
            if mem.is_null() { return false; }
            let to = GlobalLock(mem);
            if to.is_null() { GlobalFree(mem); return false; }
            std::ptr::copy_nonoverlapping(data.as_ptr(), to.cast(), data.len());
            GlobalUnlock(mem);
            let done = !SetClipboardData(format, mem).is_null();
            if !done { GlobalFree(mem); }
            done
        }
    }
}

impl Drop for Opened {
    fn drop(&mut self) { unsafe { CloseClipboard(); } }
}

/// Reads all that is on the clipboard. `None` if some of it could not be put back as it was, such
/// as a drawing, or if it is very large.
pub fn clipboard_keep() -> Option<Kept> {
    const TEXT_ANSI: u32 = 1;
    const BITMAP: u32 = 2;
    const TEXT_OEM: u32 = 7;
    const DIB: u32 = 8;
    const PALETTE: u32 = 9;
    const DIB_V5: u32 = 17;
    let owner = unsafe { GetClipboardOwner() };
    // Its owner may still have to write the data, and one that hangs would hold us up.
    if !owner.is_null() && unsafe { IsHungAppWindow(owner) } != 0 { return None; }
    let _open = Opened::new()?;
    let (mut kept, mut all, mut size) = (Vec::new(), Vec::new(), 0);
    let mut format = 0;
    loop {
        format = unsafe { EnumClipboardFormats(format) };
        if format == 0 { break; }
        all.push(format);
    }
    for &format in &all {
        // Windows makes these from the others again.
        if matches!(format, TEXT_ANSI | TEXT_OEM | PALETTE) || format == BITMAP && all.iter().any(|f| matches!(*f, DIB | DIB_V5)) { continue; }
        // Handles of the graphics system and data that only its owner understands.
        if matches!(format, BITMAP | 3 | 14 | 0x80..=0x8E | 0x200..=0x3FF) { return None; }
        unsafe {
            let mem = GetClipboardData(format);
            // Promised, but not there: nothing that could be put back.
            if mem.is_null() { continue; }
            let len = GlobalSize(mem);
            size += len;
            if size > 8 << 20 { return None; }
            let from = GlobalLock(mem);
            if from.is_null() { return None; }
            kept.push((format, std::slice::from_raw_parts(from.cast::<u8>(), len).to_vec()));
            GlobalUnlock(mem);
        }
    }
    Some(Kept(kept))
}

/// Puts text on the clipboard for one paste, without a trace in the clipboard history. Returns
/// the number by which [`clipboard_give_back`] sees that nobody changed it since.
pub fn clipboard_lend_text(text: &str) -> Result<u32> {
    const UNICODE: u32 = 13;
    let wide = |t: &str| -> Vec<u8> { t.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect() };
    let named = |name: &str| { let w: Vec<u16> = name.encode_utf16().chain([0]).collect(); unsafe { RegisterClipboardFormatW(w.as_ptr()) } };
    {
        let open = Opened::new().ok_or_else(|| anyhow!("the clipboard is in use"))?;
        unsafe { EmptyClipboard(); }
        anyhow::ensure!(open.put(UNICODE, &wide(&text.replace("\r\n", "\n").replace('\n', "\r\n"))), "the clipboard took no text");
        for secret in ["ExcludeClipboardContentFromMonitorProcessing", "CanIncludeInClipboardHistory", "CanUploadToCloudClipboard"] {
            open.put(named(secret), &0u32.to_le_bytes());
        }
    }
    Ok(unsafe { GetClipboardSequenceNumber() })
}

/// Takes the lent text off the clipboard, so that a paste which a slow program carries out only now
/// puts in nothing. Returns the new number. `None` if somebody copied something else since.
pub fn clipboard_withdraw(lent: u32) -> Option<u32> {
    {
        let _open = Opened::new()?;
        if unsafe { GetClipboardSequenceNumber() } != lent { return None; }
        unsafe { EmptyClipboard(); }
    }
    Some(unsafe { GetClipboardSequenceNumber() })
}

/// Puts back what was there before, unless something else was copied since `lent`.
pub fn clipboard_give_back(kept: Kept, lent: Option<u32>) {
    if lent.is_some_and(|lent| unsafe { GetClipboardSequenceNumber() } != lent) { return; }
    let Some(open) = Opened::new() else { return };
    unsafe { EmptyClipboard(); }
    for (format, data) in &kept.0 { open.put(*format, data); }
}

#[derive(Debug, Clone)]
pub enum ClipboardContent {
    Text(String),
    Image { width: usize, height: usize },
    Empty,
}

/// Reads current Windows clipboard text (truncated cleanly to `max_chars`), or reports if the
/// clipboard currently holds an image.
pub fn clipboard_read(max_chars: usize) -> Result<ClipboardContent> {
    let mut cb = Clipboard::new().context("failed to open Windows clipboard")?;
    match cb.get_text() {
        Ok(text) => {
            let cap = max_chars.clamp(64, 32_000);
            let truncated: String = text.chars().take(cap).collect();
            if truncated.is_empty() {
                if let Ok(img) = cb.get_image() {
                    return Ok(ClipboardContent::Image {
                        width: img.width,
                        height: img.height,
                    });
                }
                return Ok(ClipboardContent::Empty);
            }
            Ok(ClipboardContent::Text(truncated))
        }
        Err(_) => {
            if let Ok(img) = cb.get_image() {
                return Ok(ClipboardContent::Image {
                    width: img.width,
                    height: img.height,
                });
            }
            Ok(ClipboardContent::Empty)
        }
    }
}

/// Copies UTF-8 text to the Windows clipboard in <2ms.
pub fn clipboard_write_text(text: &str) -> Result<()> {
    let mut cb = Clipboard::new().context("failed to open Windows clipboard")?;
    cb.set_text(text.to_string())
        .context("failed to write text to Windows clipboard")
}

/// Whether the clipboard has exactly this text now.
pub fn clipboard_holds_text(text: &str) -> bool {
    let plain = |t: &str| t.replace("\r\n", "\n");
    Clipboard::new().and_then(|mut cb| cb.get_text()).is_ok_and(|now| plain(&now) == plain(text))
}

/// Copies RGBA8 image bytes directly to the Windows clipboard (ready for instant Ctrl+V paste!).
pub fn clipboard_write_image_rgba(width: usize, height: usize, rgba: Vec<u8>) -> Result<()> {
    let expected = width
        .checked_mul(height)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| anyhow!("clipboard image dimensions overflow: {}x{}", width, height))?;
    if rgba.len() != expected {
        return Err(anyhow!(
            "clipboard RGBA buffer size mismatch: got {}, expected {}",
            rgba.len(),
            expected
        ));
    }
    let mut cb = Clipboard::new().context("failed to open Windows clipboard")?;
    cb.set_image(ImageData {
        width,
        height,
        bytes: Cow::Owned(rgba),
    })
    .context("failed to write image to Windows clipboard")
}

/// Decodes a PNG or JPEG image file from disk (supports `"Downloads\\file.jpg"` shorthand!) and
/// copies its RGBA pixels directly onto the Windows clipboard (`CF_DIB`), ready for instant
/// `Ctrl+V` pasting into Excalidraw, Figma, Paint, Google Docs, Discord, or WhatsApp!
pub fn clipboard_write_image_file(raw_path: &str) -> Result<(PathBuf, u32, u32)> {
    let p = resolve_user_file_path(raw_path);
    if !p.exists() {
        return Err(anyhow!("image file not found: {}", p.display()));
    }
    let img = image::open(&p)
        .with_context(|| format!("failed to decode image file {}", p.display()))?
        .to_rgba8();
    let (w, h) = img.dimensions();
    clipboard_write_image_rgba(w as usize, h as usize, img.into_raw())?;
    Ok((p, w, h))
}

/// Places one or more existing file/folder paths on the Windows clipboard in standard `CF_HDROP`
/// format (identical to Ctrl+C in File Explorer), ready for instant `Ctrl+V` file paste into
/// Discord, WhatsApp, Slack, Gmail, File Explorer, or any file-accepting app!
pub fn clipboard_write_files(paths: &[String]) -> Result<Vec<PathBuf>> {
    let mut resolved = Vec::new();
    for raw in paths {
        let p = resolve_user_file_path(raw);
        if !p.exists() {
            return Err(anyhow!("file not found for clipboard copy: {}", p.display()));
        }
        let abs = std::fs::canonicalize(&p).unwrap_or(p);
        // Strip Windows \\?\ extended-length prefix so Explorer/Chromium CF_HDROP consumers accept it
        let clean_str = abs.to_string_lossy();
        let normalized = clean_str
            .strip_prefix(r"\\?\")
            .map(PathBuf::from)
            .unwrap_or(abs);
        resolved.push(normalized);
    }
    if resolved.is_empty() {
        return Err(anyhow!("clipboard_copy_files requires at least one file path"));
    }

    let payload = build_cf_hdrop_bytes(&resolved);
    unsafe {
        let hglobal = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, payload.len());
        if hglobal.is_null() {
            return Err(anyhow!("GlobalAlloc failed for CF_HDROP"));
        }
        let ptr = GlobalLock(hglobal) as *mut u8;
        if ptr.is_null() {
            GlobalFree(hglobal);
            return Err(anyhow!("GlobalLock failed for CF_HDROP"));
        }
        std::ptr::copy_nonoverlapping(payload.as_ptr(), ptr, payload.len());
        GlobalUnlock(hglobal);

        if OpenClipboard(std::ptr::null_mut()) == 0 {
            GlobalFree(hglobal);
            return Err(anyhow!("OpenClipboard failed"));
        }
        EmptyClipboard();
        let set_ok = !SetClipboardData(CF_HDROP, hglobal).is_null();
        CloseClipboard();
        if !set_ok {
            GlobalFree(hglobal);
            return Err(anyhow!("SetClipboardData(CF_HDROP) failed"));
        }
    }
    Ok(resolved)
}

fn resolve_user_file_path(raw: &str) -> PathBuf {
    let t = raw.trim().trim_matches('"');
    let p = Path::new(t);
    if p.is_absolute() {
        return p.to_path_buf();
    }
    let profile = std::env::var("USERPROFILE").unwrap_or_else(|_| r"C:\Users\Public".into());
    let low = t.to_ascii_lowercase();
    for (prefix, folder) in [
        ("downloads\\", "Downloads"),
        ("downloads/", "Downloads"),
        ("desktop\\", "Desktop"),
        ("desktop/", "Desktop"),
        ("documents\\", "Documents"),
        ("documents/", "Documents"),
    ] {
        if low.starts_with(prefix) {
            return PathBuf::from(&profile)
                .join(folder)
                .join(&t[prefix.len()..]);
        }
    }
    PathBuf::from(t)
}

fn build_cf_hdrop_bytes(paths: &[PathBuf]) -> Vec<u8> {
    let header_size = std::mem::size_of::<DropFilesHeader>();
    let mut utf16: Vec<u16> = Vec::new();
    for p in paths {
        utf16.extend(p.to_string_lossy().encode_utf16());
        utf16.push(0);
    }
    utf16.push(0); // double-NUL terminator

    let header = DropFilesHeader {
        p_files: header_size as u32,
        pt_x: 0,
        pt_y: 0,
        f_nc: 0,
        f_wide: 1,
    };
    let mut buf = Vec::with_capacity(header_size + utf16.len() * 2);
    let hdr_bytes = unsafe {
        std::slice::from_raw_parts((&header as *const DropFilesHeader) as *const u8, header_size)
    };
    buf.extend_from_slice(hdr_bytes);
    for unit in utf16 {
        buf.extend_from_slice(&unit.to_le_bytes());
    }
    buf
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_valid_utf16_cf_hdrop_buffer() {
        assert_eq!(std::mem::size_of::<DropFilesHeader>(), 20);
        let bytes = build_cf_hdrop_bytes(&[PathBuf::from(r"C:\Temp\a.txt")]);
        // 20-byte header + (13 chars + 1 NUL + 1 final NUL) * 2 = 50 bytes
        assert_eq!(bytes.len(), 50);
        assert_eq!(u32::from_le_bytes(bytes[0..4].try_into().unwrap()), 20);
        assert_eq!(i32::from_le_bytes(bytes[16..20].try_into().unwrap()), 1);
        assert_eq!(&bytes[46..50], &[0, 0, 0, 0]);
    }
}

#[cfg(test)]
mod lending {
    use super::*;

    /// Needs a desktop, and nobody else who copies at the same time.
    #[test]
    #[ignore = "Uses the clipboard"]
    fn what_was_copied_comes_back() {
        let mut cb = Clipboard::new().unwrap();
        cb.set_html("<b>copied</b> before", Some("copied before")).unwrap();
        drop(cb);
        let kept = clipboard_keep().unwrap();
        let lent = clipboard_lend_text("one\ntwo").unwrap();
        assert!(clipboard_holds_text("one\ntwo"));
        clipboard_give_back(kept, Some(lent));
        let mut cb = Clipboard::new().unwrap();
        assert_eq!(cb.get_text().unwrap(), "copied before");
        assert!(cb.get().html().unwrap().contains("<b>copied</b>"));
        // Something newer stays.
        drop(cb);
        let kept = clipboard_keep().unwrap();
        let lent = clipboard_lend_text("lent").unwrap();
        clipboard_write_text("newer").unwrap();
        clipboard_give_back(kept, Some(lent));
        assert!(clipboard_holds_text("newer"));
    }
}
