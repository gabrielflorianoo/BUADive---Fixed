#![cfg(windows)]
use buadive_cursor::*;
use std::time::Instant;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::*;

fn t(name: &str, f: &mut dyn FnMut() -> usize) {
    let mut v = Vec::new(); let mut n = 0;
    for i in 0..31 { let b = Instant::now(); n = f(); if i > 0 { v.push(b.elapsed().as_secs_f64() * 1000.0); } }
    v.sort_by(f64::total_cmp);
    println!("[PIC] {name}: median {:.1} ms, best {:.1}, 90% {:.1}, worst {:.1}, size {n}", v[15], v[0], v[27], v[29]);
}

/// Into a picture of our own memory, 1:1 or reduced.
fn grab(l: i32, t: i32, w: i32, h: i32, ow: i32, oh: i32, mode: STRETCH_BLT_MODE) -> Vec<u8> {
    unsafe {
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(screen);
        let bmi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: 40, biWidth: ow, biHeight: -oh, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() }, ..Default::default() };
        let mut bits = std::ptr::null_mut();
        let bmp = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
        let old = SelectObject(dc, bmp);
        if (w, h) == (ow, oh) { BitBlt(dc, 0, 0, w, h, screen, l, t, SRCCOPY).unwrap(); }
        else { SetStretchBltMode(dc, mode); let _ = SetBrushOrgEx(dc, 0, 0, None); let _ = StretchBlt(dc, 0, 0, ow, oh, screen, l, t, w, h, SRCCOPY); }
        let _ = GdiFlush();
        let out = std::slice::from_raw_parts(bits as *const u8, (ow * oh * 4) as usize).to_vec();
        SelectObject(dc, old);
        let _ = DeleteObject(bmp);
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        out
    }
}

/// Averages of boxes, in one pass over the rows.
fn shrink(src: &[u8], w: usize, h: usize, ow: usize, oh: usize) -> Vec<u8> {
    let mut out = vec![0u8; ow * oh * 4];
    let xs: Vec<usize> = (0..=ow).map(|x| x * w / ow).collect();
    let mut sums = vec![0u32; ow * 3];
    for y in 0..oh {
        let (y0, y1) = (y * h / oh, ((y + 1) * h / oh).max(y * h / oh + 1).min(h));
        sums.fill(0);
        for row in y0..y1 {
            let line = &src[row * w * 4..(row + 1) * w * 4];
            for x in 0..ow {
                let (mut b, mut g, mut r) = (0u32, 0u32, 0u32);
                for px in line[xs[x] * 4..xs[x + 1].max(xs[x] + 1).min(w) * 4].chunks_exact(4) { b += px[0] as u32; g += px[1] as u32; r += px[2] as u32; }
                sums[x * 3] += b; sums[x * 3 + 1] += g; sums[x * 3 + 2] += r;
            }
        }
        for x in 0..ow {
            let n = ((y1 - y0) * (xs[x + 1].max(xs[x] + 1) - xs[x])) as u32;
            for c in 0..3 { out[(y * ow + x) * 4 + c] = (sums[x * 3 + c] / n) as u8; }
        }
    }
    out
}

#[test]
#[ignore = "Needs a desktop"]
fn how_long_pictures_take() {
    let mut edge = std::process::Command::new(r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe").args(["--app=https://example.com", "--window-size=1000,720", "--window-position=0,0", "--no-first-run", "--user-data-dir=C:\\picprofile"]).spawn().unwrap();
    std::thread::sleep(std::time::Duration::from_secs(5));
    let hwnd = front_app_window().unwrap_or(0);
    println!("[PIC] window {:?}", window_title(hwnd));
    let (_, l, tp, r, b) = foreground_window_rect().unwrap();
    let (w, h) = (r - l, b - tp);
    let _ = HWND::default();
    t("print", &mut || ScreenPrint::capture(hwnd).map_or(0, |_| 1));
    t("print again", &mut || ScreenPrint::capture(hwnd).map_or(0, |_| 1));
    t("own 1:1", &mut || grab(l, tp, w, h, w, h, HALFTONE).len());
    t("own coloroncolor 480", &mut || grab(l, tp, w, h, 480, 270, COLORONCOLOR).len());
    t("own halftone 480", &mut || grab(l, tp, w, h, 480, 270, HALFTONE).len());
    t("own halftone 854", &mut || grab(l, tp, w, h, 854, 480, HALFTONE).len());
    let whole = grab(l, tp, w, h, w, h, HALFTONE);
    t("shrink to print", &mut || shrink(&whole, w as usize, h as usize, 480, 270).len());
    t("shrink to 480p", &mut || shrink(&whole, w as usize, h as usize, 667, 480).len());
    t("just the DC", &mut || unsafe { let d = GetDC(None); ReleaseDC(None, d); 0 });
    t("one pixel", &mut || grab(l, tp, 1, 1, 1, 1, HALFTONE).len());
    t("window 480", &mut || capture_screenshot(ScreenResolution::P480, ScreenshotScope::Window, &[]).map_or(0, |s| s.base64_data.len()));
    t("whole screen 1:1", &mut || { let (sw, sh) = (1024, 768); grab(0, 0, sw, sh, sw, sh, HALFTONE).len() });
    let _ = edge.kill();
}
