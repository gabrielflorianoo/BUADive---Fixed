// Compatibility entrypoints for the installed BUA Dive 2.0.1 transcribe ABI.
#[path = "../../crates/buadive-voice/src/vosk.rs"]
mod vosk;
use std::{
    ffi::{CStr, CString, c_char},
    path::Path,
};

pub struct Session {
    engine: vosk::Portuguese,
    text: CString,
}
#[repr(C)]
pub struct Text {
    size: u64,
    full: *const c_char,
    bytes: u64,
    reserved: [u64; 5],
}
#[unsafe(no_mangle)]
pub extern "C" fn transcribe_abi_struct_size(id: i32) -> usize {
    match id {
        0 => 32,
        1 => 24,
        2 => 112,
        3 => 24,
        9 => 48,
        10 => 64,
        _ => 0,
    }
}
macro_rules! init {
    ($name:ident,$id:literal) => {
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $name(ptr: *mut u64) {
            if !ptr.is_null() {
                unsafe {
                    *ptr = transcribe_abi_struct_size($id) as u64;
                }
            }
        }
    };
}
init!(transcribe_model_load_params_init, 0);
init!(transcribe_session_params_init, 1);
init!(transcribe_run_params_init, 2);
init!(transcribe_stream_params_init, 3);
init!(transcribe_stream_update_init, 9);
init!(transcribe_stream_text_init, 10);
#[unsafe(no_mangle)]
pub extern "C" fn transcribe_init_backends(_: *const c_char) -> i32 {
    0
}
#[unsafe(no_mangle)]
pub extern "C" fn transcribe_version() -> *const c_char {
    c"Vosk PT-BR 0.3.45".as_ptr()
}
#[unsafe(no_mangle)]
pub extern "C" fn transcribe_status_string(_: i32) -> *const c_char {
    c"Vosk PT-BR: falha no reconhecimento local".as_ptr()
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn transcribe_open(
    path: *const c_char,
    _: *const u64,
    _: *const u64,
    out: *mut *mut Session,
) -> i32 {
    if path.is_null() || out.is_null() {
        return -1;
    }
    let Ok(name) = (unsafe { CStr::from_ptr(path) }).to_str() else {
        return -1;
    };
    let Some(dir) = Path::new(name).parent() else {
        return -1;
    };
    let dir = if dir.ends_with("am") {
        dir.parent().unwrap_or(dir)
    } else {
        dir
    };
    let Some(pack) = dir.parent() else { return -1 };
    let Ok(engine) = vosk::Portuguese::load(&pack.join("libvosk.dll"), dir) else {
        return -1;
    };
    unsafe {
        *out = Box::into_raw(Box::new(Session {
            engine,
            text: CString::default(),
        }));
    }
    0
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn transcribe_close(s: *mut Session) {
    if !s.is_null() {
        unsafe {
            drop(Box::from_raw(s));
        }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn transcribe_stream_reset(s: *mut Session) {
    if let Some(s) = unsafe { s.as_mut() } {
        s.engine.reset();
        s.text = CString::default();
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn transcribe_stream_begin(
    s: *mut Session,
    _: *const u64,
    _: *const u64,
) -> i32 {
    unsafe {
        transcribe_stream_reset(s);
    }
    0
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn transcribe_stream_feed(
    s: *mut Session,
    data: *const f32,
    n: i32,
    _: *mut u64,
) -> i32 {
    let Some(s) = (unsafe { s.as_mut() }) else {
        return -1;
    };
    if n < 0 || data.is_null() {
        return -1;
    }
    let Ok(text) = s
        .engine
        .feed(unsafe { std::slice::from_raw_parts(data, n as usize) })
    else {
        return -1;
    };
    // The original overlay executes complete three-word prefixes. Keep its
    // preview under that threshold without changing the typed input setting.
    // Vosk partials have no trailing whitespace or punctuation.
    let preview = text.rsplitn(4, ' ').nth(3)
        .map_or(text.as_str(), |prefix| &text[prefix.len() + 1..]);
    s.text = CString::new(preview).unwrap_or_default();
    0
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn transcribe_stream_finalize(s: *mut Session, _: *mut u64) -> i32 {
    let Some(s) = (unsafe { s.as_mut() }) else {
        return -1;
    };
    let Ok(text) = s.engine.finalize() else {
        return -1;
    };
    s.text = CString::new(text).unwrap_or_default();
    0
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn transcribe_stream_get_text(s: *mut Session, out: *mut Text) -> i32 {
    let Some(s) = (unsafe { s.as_ref() }) else {
        return -1;
    };
    let Some(out) = (unsafe { out.as_mut() }) else {
        return -1;
    };
    out.full = s.text.as_ptr();
    out.bytes = s.text.as_bytes().len() as u64;
    0
}
