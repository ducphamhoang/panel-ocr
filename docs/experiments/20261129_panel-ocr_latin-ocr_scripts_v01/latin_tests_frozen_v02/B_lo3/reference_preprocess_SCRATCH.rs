//! Detector and recogniser input tensors of the Latin engine (spec §16.57 items 1, 3 and 5),
//! bit-identical to the measured reference `order/ocr_order.py` (`detect()` up to the detector
//! session input, `rec_text()` up to the recogniser session input).
//!
//! SCRATCH REFERENCE written by the LO-3 test-finalization pass to show the frozen tests red ->
//! green; a starting point for the implementer to review, not a trusted artefact.

use image::{Rgb, RgbImage};
use pc_core::StageError;

use super::geometry::{det_input_size, rec_input_width};
use super::params::{DbParams, REC_HEIGHT};

/// ImageNet mean and standard deviation, indexed in B, G, R order as the reference applies them.
const DET_MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const DET_STD: [f32; 3] = [0.229, 0.224, 0.225];

fn zero_size(what: &str, w: u32, h: u32) -> StageError {
    StageError::Inference(format!("latin {what}: zero-size image {w}x{h}"))
}

// ---------------------------------------------------------------- OpenCV INTER_LINEAR, u8

const CV_COEF_SCALE: f32 = 2048.0;

struct CvAxis {
    idx: Vec<(usize, usize)>,
    coef: Vec<(i32, i32)>,
}

/// OpenCV `resize.cpp` (generic path): `f = (float)((d + 0.5) * scale - 0.5)`, `s = floor(f)`,
/// `f -= s`; on the horizontal axis the coefficients are clamped at the borders (`f = 0`), on the
/// vertical axis only the two source indices are.
fn cv_axis(src: u32, dst: u32, clamp_coeffs: bool) -> CvAxis {
    let scale = 1.0 / (f64::from(dst) / f64::from(src));
    let last = i64::from(src) - 1;
    let clampi = |i: i64| i.clamp(0, last) as usize;
    let mut idx = Vec::with_capacity(dst as usize);
    let mut coef = Vec::with_capacity(dst as usize);
    for d in 0..dst {
        let mut f = ((f64::from(d) + 0.5) * scale - 0.5) as f32;
        let mut s = f.floor() as i64;
        f -= s as f32;
        if clamp_coeffs {
            if s < 0 {
                f = 0.0;
                s = 0;
            }
            if s >= last {
                f = 0.0;
                s = last;
            }
        }
        let c0 = ((1.0_f32 - f) * CV_COEF_SCALE).round_ties_even() as i32;
        let c1 = (f * CV_COEF_SCALE).round_ties_even() as i32;
        idx.push((clampi(s), clampi(s + 1)));
        coef.push((c0, c1));
    }
    CvAxis { idx, coef }
}

/// `cv2.resize(src, (width, height))` (INTER_LINEAR) on an 8-bit RGB image.
pub fn cv2_resize_linear_u8(
    src: &RgbImage,
    width: u32,
    height: u32,
) -> Result<RgbImage, StageError> {
    let (sw, sh) = src.dimensions();
    if sw == 0 || sh == 0 || width == 0 || height == 0 {
        return Err(zero_size("cv2 resize", sw.min(width), sh.min(height)));
    }
    if (sw, sh) == (width, height) {
        return Ok(src.clone());
    }
    let xa = cv_axis(sw, width, true);
    let ya = cv_axis(sh, height, false);
    let raw = src.as_raw();
    let row_len = width as usize * 3;
    let mut hor = vec![0_i32; sh as usize * row_len];
    for y in 0..sh as usize {
        let srow = &raw[y * sw as usize * 3..(y + 1) * sw as usize * 3];
        for (dx, (&(s0, s1), &(a0, a1))) in xa.idx.iter().zip(&xa.coef).enumerate() {
            for c in 0..3 {
                hor[y * row_len + dx * 3 + c] =
                    i32::from(srow[s0 * 3 + c]) * a0 + i32::from(srow[s1 * 3 + c]) * a1;
            }
        }
    }
    let mut out = vec![0_u8; height as usize * row_len];
    for (dy, (&(r0, r1), &(b0, b1))) in ya.idx.iter().zip(&ya.coef).enumerate() {
        for i in 0..row_len {
            let v = ((b0 * (hor[r0 * row_len + i] >> 4)) >> 16)
                + ((b1 * (hor[r1 * row_len + i] >> 4)) >> 16);
            out[dy * row_len + i] = ((v + 2) >> 2).clamp(0, 255) as u8;
        }
    }
    Ok(RgbImage::from_raw(width, height, out).expect("buffer sized for width x height x 3"))
}

// ---------------------------------------------------------------- Pillow BICUBIC, u8

const PIL_PRECISION_BITS: u32 = 22;

fn bicubic(x: f64) -> f64 {
    const A: f64 = -0.5;
    let x = x.abs();
    if x < 1.0 {
        ((A + 2.0) * x - (A + 3.0)) * x * x + 1.0
    } else if x < 2.0 {
        (((x - 5.0) * x + 8.0) * x - 4.0) * A
    } else {
        0.0
    }
}

/// Pillow `Resample.c` `precompute_coeffs` + `normalize_coeffs_8bpc`: per output index, the first
/// source index and the fixed-point weights.
fn pil_coeffs(insize: u32, outsize: u32) -> Vec<(usize, Vec<i32>)> {
    let scale = f64::from(insize) / f64::from(outsize);
    let filterscale = scale.max(1.0);
    let support = 2.0 * filterscale;
    let inv = 1.0 / filterscale;
    (0..outsize)
        .map(|xx| {
            let center = (f64::from(xx) + 0.5) * scale;
            let xmin = ((center - support + 0.5) as i64).max(0);
            let xmax = ((center + support + 0.5) as i64).min(i64::from(insize)) - xmin;
            let w: Vec<f64> = (0..xmax)
                .map(|x| bicubic(((x + xmin) as f64 - center + 0.5) * inv))
                .collect();
            let ww: f64 = w.iter().sum();
            let k = w
                .iter()
                .map(|&v| {
                    let v = if ww != 0.0 { v / ww } else { v };
                    let s = v * f64::from(1_u32 << PIL_PRECISION_BITS);
                    if v < 0.0 {
                        (-0.5 + s) as i32
                    } else {
                        (0.5 + s) as i32
                    }
                })
                .collect();
            (xmin as usize, k)
        })
        .collect()
}

fn clip8(ss: i32) -> u8 {
    (ss >> PIL_PRECISION_BITS).clamp(0, 255) as u8
}

fn pil_horizontal(src: &RgbImage, width: u32) -> RgbImage {
    let (sw, sh) = src.dimensions();
    let co = pil_coeffs(sw, width);
    RgbImage::from_fn(width, sh, |x, y| {
        let (xmin, k) = &co[x as usize];
        let mut ss = [1_i32 << (PIL_PRECISION_BITS - 1); 3];
        for (i, &kv) in k.iter().enumerate() {
            let p = src.get_pixel((xmin + i) as u32, y).0;
            for c in 0..3 {
                ss[c] += i32::from(p[c]) * kv;
            }
        }
        Rgb(ss.map(clip8))
    })
}

fn pil_vertical(src: &RgbImage, height: u32) -> RgbImage {
    let (sw, sh) = src.dimensions();
    let co = pil_coeffs(sh, height);
    RgbImage::from_fn(sw, height, |x, y| {
        let (ymin, k) = &co[y as usize];
        let mut ss = [1_i32 << (PIL_PRECISION_BITS - 1); 3];
        for (i, &kv) in k.iter().enumerate() {
            let p = src.get_pixel(x, (ymin + i) as u32).0;
            for c in 0..3 {
                ss[c] += i32::from(p[c]) * kv;
            }
        }
        Rgb(ss.map(clip8))
    })
}

/// `Image.fromarray(src).resize((width, height), Image.BICUBIC)` on an 8-bit RGB image.
pub fn pil_resize_bicubic_rgb(
    src: &RgbImage,
    width: u32,
    height: u32,
) -> Result<RgbImage, StageError> {
    let (sw, sh) = src.dimensions();
    if sw == 0 || sh == 0 || width == 0 || height == 0 {
        return Err(zero_size("bicubic resize", sw.min(width), sh.min(height)));
    }
    let (need_h, need_v) = (width != sw, height != sh);
    let dy = i64::from(sh) - i64::from(height);
    let dx = i64::from(sw) - i64::from(width);
    let horizontal_first = !(dy > 0 && dy > dx * 2);
    let mut cur = src.clone();
    if horizontal_first {
        if need_h {
            cur = pil_horizontal(&cur, width);
        }
        if need_v {
            cur = pil_vertical(&cur, height);
        }
    } else {
        if need_v {
            cur = pil_vertical(&cur, height);
        }
        if need_h {
            cur = pil_horizontal(&cur, width);
        }
    }
    Ok(cur)
}

// ---------------------------------------------------------------- normalisations and tensors

/// Detector normalisation of one RGB pixel; output in B, G, R order.
pub fn det_normalize(rgb: [u8; 3]) -> [f32; 3] {
    let bgr = [rgb[2], rgb[1], rgb[0]];
    std::array::from_fn(|i| (f32::from(bgr[i]) / 255.0 - DET_MEAN[i]) / DET_STD[i])
}

/// Recogniser normalisation of one RGB pixel; output in B, G, R order.
pub fn rec_normalize(rgb: [u8; 3]) -> [f32; 3] {
    let bgr = [rgb[2], rgb[1], rgb[0]];
    bgr.map(|v| (f32::from(v) / 255.0 - 0.5) / 0.5)
}

fn nchw(img: &RgbImage, norm: fn([u8; 3]) -> [f32; 3]) -> Vec<f32> {
    let plane = img.width() as usize * img.height() as usize;
    let mut data = vec![0.0_f32; 3 * plane];
    for (i, p) in img.pixels().enumerate() {
        let v = norm(p.0);
        for c in 0..3 {
            data[c * plane + i] = v[c];
        }
    }
    data
}

/// The detector input: NCHW batch 1, planes B, G, R.
#[derive(Debug, Clone, PartialEq)]
pub struct DetInput {
    pub data: Vec<f32>,
    pub width: u32,
    pub height: u32,
    pub padded_width: u32,
    pub padded_height: u32,
}

/// The recogniser input: NCHW batch 1, planes B, G, R, height [`REC_HEIGHT`].
#[derive(Debug, Clone, PartialEq)]
pub struct RecInput {
    pub data: Vec<f32>,
    pub width: u32,
}

pub fn det_tensor(crop: &RgbImage, p: &DbParams) -> Result<DetInput, StageError> {
    let (w, h) = crop.dimensions();
    if w == 0 || h == 0 {
        return Err(zero_size("detector input", w, h));
    }
    let (pw, ph) = (w + 2 * p.pad, h + 2 * p.pad);
    let mut padded = RgbImage::from_pixel(pw, ph, Rgb([255, 255, 255]));
    image::imageops::replace(&mut padded, crop, i64::from(p.pad), i64::from(p.pad));
    let (nw, nh) = det_input_size(pw, ph, p);
    let resized = cv2_resize_linear_u8(&padded, nw, nh)?;
    Ok(DetInput {
        data: nchw(&resized, det_normalize),
        width: nw,
        height: nh,
        padded_width: pw,
        padded_height: ph,
    })
}

pub fn rec_tensor(line: &RgbImage) -> Result<RecInput, StageError> {
    let (w, h) = line.dimensions();
    if w == 0 || h == 0 {
        return Err(zero_size("recogniser input", w, h));
    }
    let nw = rec_input_width(w, h);
    let resized = pil_resize_bicubic_rgb(line, nw, REC_HEIGHT)?;
    Ok(RecInput {
        data: nchw(&resized, rec_normalize),
        width: nw,
    })
}
