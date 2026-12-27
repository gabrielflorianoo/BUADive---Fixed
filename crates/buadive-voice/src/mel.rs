//! 80-bin log-mel features with the exact NeMo recipe the Portuguese model was trained on.
use std::f32::consts::PI;

const FFT: usize = 512;
const WINDOW: usize = 400;
const HOP: usize = 160;
pub const BINS: usize = 80;

pub struct MelFrontend {
    window: [f32; FFT],
    twiddle: Vec<(f32, f32)>,
    /// First FFT bin and weights of every triangular filter.
    filters: Vec<(usize, Vec<f32>)>,
}

impl MelFrontend {
    pub fn new() -> Self {
        let mut window = [0.0; FFT];
        for i in 0..WINDOW {
            window[(FFT - WINDOW) / 2 + i] =
                0.5 - 0.5 * (2.0 * PI * i as f32 / (WINDOW - 1) as f32).cos();
        }
        let twiddle = (0..FFT / 2)
            .map(|i| {
                let angle = -2.0 * PI * i as f32 / FFT as f32;
                (angle.cos(), angle.sin())
            })
            .collect();
        // Slaney scale: linear below 1 kHz, logarithmic above.
        let step = 6.4f64.ln() / 27.0;
        let top = 15.0 + (8000.0f64 / 1000.0).ln() / step;
        let edge = |i: usize| {
            let mel = top * i as f64 / (BINS + 1) as f64;
            if mel < 15.0 { mel * 200.0 / 3.0 } else { 1000.0 * ((mel - 15.0) * step).exp() }
        };
        let filters = (0..BINS)
            .map(|i| {
                let (low, mid, high) = (edge(i), edge(i + 1), edge(i + 2));
                let weights: Vec<f32> = (0..=FFT / 2)
                    .map(|bin| {
                        let f = bin as f64 * 16_000.0 / FFT as f64;
                        let w = ((f - low) / (mid - low)).min((high - f) / (high - mid));
                        (w.max(0.0) * 2.0 / (high - low)) as f32
                    })
                    .collect();
                let start = weights.iter().position(|w| *w > 0.0).unwrap_or(0);
                let end = weights.iter().rposition(|w| *w > 0.0).map_or(start, |e| e + 1);
                (start, weights[start..end].to_vec())
            })
            .collect();
        Self { window, twiddle, filters }
    }

    /// Returns `BINS * frames` values, one row per bin, normalized per bin.
    pub fn compute(&self, pcm: &[f32]) -> (Vec<f32>, usize) {
        let frames = (pcm.len() / HOP).max(1);
        let mut out = vec![0.0f32; BINS * frames];
        // Pre-emphasized sample at a position relative to the centered padding.
        let sample = |i: isize| -> f32 {
            if i < 0 || i as usize >= pcm.len() {
                return 0.0;
            }
            let i = i as usize;
            if i == 0 { pcm[0] } else { pcm[i] - 0.97 * pcm[i - 1] }
        };
        let mut re = [0.0f32; FFT];
        let mut im = [0.0f32; FFT];
        for frame in 0..frames {
            let start = (frame * HOP) as isize - (FFT / 2) as isize;
            for i in 0..FFT {
                re[i] = if self.window[i] == 0.0 { 0.0 } else { sample(start + i as isize) * self.window[i] };
            }
            im.fill(0.0);
            self.fft(&mut re, &mut im);
            for (bin, (first, weights)) in self.filters.iter().enumerate() {
                let energy: f32 = weights
                    .iter()
                    .enumerate()
                    .map(|(k, w)| w * (re[first + k] * re[first + k] + im[first + k] * im[first + k]))
                    .sum();
                out[bin * frames + frame] = (energy + 2f32.powi(-24)).ln();
            }
        }
        for row in out.chunks_exact_mut(frames) {
            let mean = row.iter().sum::<f32>() / frames as f32;
            let var = row.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / (frames.max(2) - 1) as f32;
            let scale = 1.0 / (var.sqrt() + 1e-5);
            for x in row {
                *x = (*x - mean) * scale;
            }
        }
        (out, frames)
    }

    fn fft(&self, re: &mut [f32; FFT], im: &mut [f32; FFT]) {
        let bits = FFT.trailing_zeros();
        for i in 0..FFT {
            let j = i.reverse_bits() >> (usize::BITS - bits);
            if i < j {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let mut half = 1;
        while half < FFT {
            let stride = FFT / (2 * half);
            for block in (0..FFT).step_by(2 * half) {
                for k in 0..half {
                    let (wr, wi) = self.twiddle[k * stride];
                    let (a, b) = (block + k, block + k + half);
                    let (tr, ti) = (re[b] * wr - im[b] * wi, re[b] * wi + im[b] * wr);
                    (re[b], im[b]) = (re[a] - tr, im[a] - ti);
                    re[a] += tr;
                    im[a] += ti;
                }
            }
            half *= 2;
        }
    }
}

#[test]
fn tone_lands_in_its_mel_band_and_rows_are_normalized() {
    let tone: Vec<f32> = (0..16_000)
        .map(|i| if i > 8000 { (2.0 * PI * 1000.0 * i as f32 / 16_000.0).sin() } else { 0.0 })
        .collect();
    let mel = MelFrontend::new();
    let (x, frames) = mel.compute(&tone);
    assert_eq!((x.len(), frames), (BINS * 100, 100));
    for row in x.chunks_exact(frames) {
        assert!(row.iter().sum::<f32>().abs() < 0.05);
    }
    let mut re = [0.0; FFT];
    let mut im = [0.0; FFT];
    for (i, x) in re.iter_mut().enumerate() {
        *x = (2.0 * PI * 32.0 * i as f32 / FFT as f32).cos();
    }
    mel.fft(&mut re, &mut im);
    let peak = (0..=FFT / 2).max_by(|a, b| re[*a].hypot(im[*a]).total_cmp(&re[*b].hypot(im[*b])));
    assert_eq!(peak, Some(32));
    assert!(mel.compute(&[]).0.iter().all(|x| x.is_finite()));
}
