//! Detector and recogniser input tensors of the Latin engine (spec §16.57 items 1, 3 and 5).
//!
//! **The oracle is the measured reference** (§16.57 item 1),
//! `docs/experiments/20261129_panel-ocr_latin-ocr_scripts_v01/order/ocr_order.py`:
//!
//! * [`det_tensor`] is the first lines of `detect()` up to the detector session input: 16 px white
//!   padding on every side, scale `min(2.0, 960 / max(h, w))`, sizes rounded ties-to-even to
//!   multiples of 32 with a floor of 32 ([`det_input_size`]), `cv2.resize` with its default
//!   `INTER_LINEAR` ([`cv2_resize_linear_u8`]), RGB to BGR, `(x / 255 - MEAN) / STD` in `f32`
//!   ([`det_normalize`]), NCHW batch 1.
//! * [`rec_tensor`] is the first lines of `rec_text()` up to the recogniser session input: height
//!   48, width `max(16, round(48 w / h))` ([`rec_input_width`]), Pillow `resize(BICUBIC)`
//!   ([`pil_resize_bicubic_rgb`]), RGB to BGR, `(x / 255 - 0.5) / 0.5` in `f32`
//!   ([`rec_normalize`]), NCHW batch 1.
//!
//! Bit-identity to the reference follows from §16.57 items 1, 5 and 7 read together (item 1: the oracle is the Python reference; item 5: expected values are literals from committed Python producers; item 7: the exhaustive list of allowed differences), so the two resizers
//! are ports of the libraries' own fixed-point integer arithmetic, not generic resamplers (the
//! `image` crate's filters do not reproduce either library; it is used here as a container only).
//! The library versions they are pinned against are those of the oracle environment:
//! opencv-python-headless 5.1.0.95 (x86_64) and Pillow 13.0.0. The expected values of the frozen
//! tests (`crates/pc-ocr/tests/lo3_latin_preprocess.rs`) come from those libraries, and
//! `tests/oracle/lo3_check.py --sweep` checks an independent re-implementation against them.
//!
//! Failure class (§16.57 item 3): an empty or zero-size crop is a per-box, fail-open failure, so
//! every zero size here is a [`StageError::Inference`], never a panic.

use image::RgbImage;
use pc_core::StageError;

use super::geometry::{det_input_size, rec_input_width};
use super::params::{DbParams, REC_HEIGHT};

fn zero_size(what: &str, src: (u32, u32), dst: Option<(u32, u32)>) -> StageError {
    let (sw, sh) = src;
    StageError::Inference(match dst {
        Some((w, h)) => format!("latin {what}: zero size, {sw}x{sh} -> {w}x{h}"),
        None => format!("latin {what}: zero-size crop {sw}x{sh}"),
    })
}

fn check_sizes(what: &str, src: &RgbImage, width: u32, height: u32) -> Result<(), StageError> {
    let (sw, sh) = src.dimensions();
    if sw == 0 || sh == 0 || width == 0 || height == 0 {
        return Err(zero_size(what, (sw, sh), Some((width, height))));
    }
    Ok(())
}

// ------------------------------------------------------------------ OpenCV INTER_LINEAR, u8

/// `INTER_RESIZE_COEF_BITS = 11` in OpenCV's `resize.cpp`: the u8 path keeps its interpolation
/// coefficients as integers scaled by 2048.
const CV_COEF_SCALE: f32 = 2048.0;

/// One output index along one axis: the two source indices and their fixed-point weights.
#[derive(Debug, Clone, Copy)]
struct CvTap {
    src: [usize; 2],
    coef: [i32; 2],
}

/// OpenCV `resize.cpp`, the generic `INTER_LINEAR` table set-up, along one axis.
///
/// `scale = 1 / (dst / src)` in `f64`; per output index `f = (float)((d + 0.5) * scale - 0.5)`,
/// `s = cvFloor(f)`, `f -= s`, coefficients `saturate_cast<short>((1 - f) * 2048)` and
/// `saturate_cast<short>(f * 2048)` (`cvRound`, ties to even).
///
/// The two axes differ at the borders (measured against opencv-python-headless 5.1.0.95 by
/// `lo3_check.py --sweep`): on the HORIZONTAL axis (`clamp_coefficients = true`) an index outside
/// `[0, src - 1)` sets `f = 0` and clamps `s`, so the border pixel gets the weight `(2048, 0)`;
/// on the VERTICAL axis only the two row indices are clamped (OpenCV clips `sy + k` when it
/// fetches rows) and the fraction is kept, so a border row is weighted `(1 - f, f)` against
/// itself. Only the vertical case changes bytes: the horizontal sum is exact, so `p * c0 + p * c1`
/// equals `p * 2048` whenever `c0 + c1 == 2048`, whereas the vertical step truncates each term
/// separately (see [`cv2_resize_linear_u8`]).
fn cv_axis(src: u32, dst: u32, clamp_coefficients: bool) -> Vec<CvTap> {
    let scale = 1.0 / (f64::from(dst) / f64::from(src));
    let last = i64::from(src) - 1;
    let index = |i: i64| i.clamp(0, last) as usize;
    (0..dst)
        .map(|d| {
            let mut f = ((f64::from(d) + 0.5) * scale - 0.5) as f32;
            let mut s = f.floor() as i64;
            f -= s as f32;
            if clamp_coefficients {
                if s < 0 {
                    f = 0.0;
                    s = 0;
                }
                if s >= last {
                    f = 0.0;
                    s = last;
                }
            }
            CvTap {
                src: [index(s), index(s + 1)],
                coef: [
                    ((1.0 - f) * CV_COEF_SCALE).round_ties_even() as i32,
                    (f * CV_COEF_SCALE).round_ties_even() as i32,
                ],
            }
        })
        .collect()
}

/// `cv2.resize(src, (width, height))`, default `INTER_LINEAR`, on an 8-bit 3-channel image,
/// byte for byte as opencv-python-headless 5.1.0.95 computes it (§16.57 items 1, 5 and 7).
///
/// Two passes in integers: horizontally `D = S[s0] * a0 + S[s1] * a1` (an `i32` row buffer scaled
/// by 2048), then vertically OpenCV's `VResizeLinearVec_32s8u` step
/// `(((b0 * (D0 >> 4)) >> 16) + ((b1 * (D1 >> 4)) >> 16) + 2) >> 2`, saturated to u8.
///
/// Two OpenCV shortcuts need no code of their own: an unchanged size is a copy (returned as
/// such; at scale 1 every coefficient is `(2048, 0)` and the passes would give the same bytes),
/// and an exact 2x reduction on both axes, which OpenCV routes to its `INTER_AREA` fast path
/// (`(a + b + c + d + 2) >> 2`), gives the same bytes as this generic path because every
/// coefficient is then `(1024, 1024)` and the shifts are exact.
///
/// A zero source or target size is [`StageError::Inference`] (OpenCV asserts instead).
pub fn cv2_resize_linear_u8(
    src: &RgbImage,
    width: u32,
    height: u32,
) -> Result<RgbImage, StageError> {
    check_sizes("cv2 resize", src, width, height)?;
    let (sw, sh) = src.dimensions();
    if (sw, sh) == (width, height) {
        return Ok(src.clone());
    }
    let xs = cv_axis(sw, width, true);
    let ys = cv_axis(sh, height, false);
    let raw = src.as_raw();
    let (src_row, out_row) = (sw as usize * 3, width as usize * 3);

    let mut hor = Vec::with_capacity(sh as usize * out_row);
    for row in raw.chunks_exact(src_row) {
        for t in &xs {
            for c in 0..3 {
                let p = |i: usize| i32::from(row[t.src[i] * 3 + c]);
                hor.push(p(0) * t.coef[0] + p(1) * t.coef[1]);
            }
        }
    }

    let mut out = Vec::with_capacity(height as usize * out_row);
    for t in &ys {
        let (r0, r1) = (
            &hor[t.src[0] * out_row..][..out_row],
            &hor[t.src[1] * out_row..][..out_row],
        );
        for (&d0, &d1) in r0.iter().zip(r1) {
            let v = ((t.coef[0] * (d0 >> 4)) >> 16) + ((t.coef[1] * (d1 >> 4)) >> 16);
            out.push(((v + 2) >> 2).clamp(0, 255) as u8);
        }
    }
    Ok(RgbImage::from_raw(width, height, out).expect("buffer holds width x height x 3 bytes"))
}

// ------------------------------------------------------------------ Pillow BICUBIC, u8

/// Pillow `Resample.c`: `PRECISION_BITS = 32 - 8 - 2`, the fixed-point scale of the 8-bit
/// coefficients.
const PIL_PRECISION_BITS: u32 = 22;

/// Pillow `Resample.c` `bicubic_filter`, `a = -0.5`, support 2.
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

/// One output index along one axis: the first source index and the fixed-point weights of the
/// consecutive source samples from there.
struct PilTaps {
    first: usize,
    weights: Vec<i32>,
}

/// Pillow `Resample.c` `precompute_coeffs` (box `(0, insize)`) followed by
/// `normalize_coeffs_8bpc`.
///
/// `scale = in / out`, `filterscale = max(scale, 1)`, support `2 * filterscale` (the kernel widens
/// when downscaling); per output index `center = (xx + 0.5) * scale`,
/// `xmin = max(0, (int)(center - support + 0.5))`, `xmax = min(in, (int)(center + support + 0.5))`
/// (C casts truncate), weights `bicubic((x + xmin - center + 0.5) / filterscale)` divided by
/// their sum when it is non-zero, then scaled by `2^22` and rounded half away from zero by
/// Pillow's `(int)(±0.5 + w * 2^22)`.
fn pil_axis(insize: u32, outsize: u32) -> Vec<PilTaps> {
    let scale = f64::from(insize) / f64::from(outsize);
    let filterscale = scale.max(1.0);
    let support = 2.0 * filterscale;
    let ss = 1.0 / filterscale;
    let one = f64::from(1_u32 << PIL_PRECISION_BITS);
    (0..outsize)
        .map(|xx| {
            let center = (f64::from(xx) + 0.5) * scale;
            let xmin = ((center - support + 0.5) as i64).max(0);
            let xmax = ((center + support + 0.5) as i64).min(i64::from(insize));
            let w: Vec<f64> = (xmin..xmax)
                .map(|x| bicubic((x as f64 - center + 0.5) * ss))
                .collect();
            let ww: f64 = w.iter().sum();
            let weights = w
                .iter()
                .map(|&k| {
                    let k = if ww != 0.0 { k / ww } else { k };
                    if k < 0.0 {
                        (-0.5 + k * one) as i32
                    } else {
                        (0.5 + k * one) as i32
                    }
                })
                .collect();
            PilTaps {
                first: xmin as usize,
                weights,
            }
        })
        .collect()
}

/// Pillow's `clip8`: drop the fixed-point fraction and saturate to u8.
fn clip8(acc: i32) -> u8 {
    (acc >> PIL_PRECISION_BITS).clamp(0, 255) as u8
}

/// The accumulator's start value: half of one unit, so `clip8` rounds rather than truncates.
const PIL_HALF: i32 = 1 << (PIL_PRECISION_BITS - 1);

/// Pillow `_ImagingResampleHorizontal_8bpc`: one horizontal pass, clipped to u8.
fn pil_horizontal(src: &RgbImage, width: u32) -> RgbImage {
    let (sw, sh) = src.dimensions();
    let taps = pil_axis(sw, width);
    let mut out = Vec::with_capacity(width as usize * sh as usize * 3);
    for row in src.as_raw().chunks_exact(sw as usize * 3) {
        for t in &taps {
            let mut acc = [PIL_HALF; 3];
            for (i, &k) in t.weights.iter().enumerate() {
                let p = &row[(t.first + i) * 3..][..3];
                for c in 0..3 {
                    acc[c] += i32::from(p[c]) * k;
                }
            }
            out.extend(acc.map(clip8));
        }
    }
    RgbImage::from_raw(width, sh, out).expect("buffer holds width x height x 3 bytes")
}

/// Pillow `_ImagingResampleVertical_8bpc`: one vertical pass, clipped to u8.
fn pil_vertical(src: &RgbImage, height: u32) -> RgbImage {
    let (sw, sh) = src.dimensions();
    let taps = pil_axis(sh, height);
    let (raw, row_len) = (src.as_raw(), sw as usize * 3);
    let mut out = Vec::with_capacity(row_len * height as usize);
    for t in &taps {
        for i in 0..row_len {
            let mut acc = PIL_HALF;
            for (j, &k) in t.weights.iter().enumerate() {
                acc += i32::from(raw[(t.first + j) * row_len + i]) * k;
            }
            out.push(clip8(acc));
        }
    }
    RgbImage::from_raw(sw, height, out).expect("buffer holds width x height x 3 bytes")
}

/// `Image.fromarray(src).resize((width, height), Image.BICUBIC)` on an 8-bit RGB image, byte for
/// byte as Pillow 13.0.0 computes it (§16.57 items 1, 5 and 7).
///
/// Pillow `ImagingResampleInner`: one pass per axis whose size changes, each clipped to u8
/// before the next (an unchanged size is a copy). **The ORDER of the two passes depends on the
/// sizes**: the vertical pass runs first when the height shrinks by more than twice the amount
/// the width does, `(in_h - h) > 0 && (in_h - h) > 2 * (in_w - w)`, and the horizontal pass runs
/// first otherwise. The two orders give different bytes, and both occur for line crops. This
/// rule is new in Pillow 13.0.0 (through 12.3.0 the horizontal pass always ran first); it was
/// pinned by measurement (`tests/oracle/lo3_check.py --sweep` against Pillow 13.0.0, and the
/// frozen tests on both sides of the threshold) and confirmed by reading Pillow 13.0.0's
/// `src/libImaging/Resample.c` (lines 863-867, `horizontal_first`; absent from 12.3.0).
///
/// A zero source or target size is [`StageError::Inference`].
pub fn pil_resize_bicubic_rgb(
    src: &RgbImage,
    width: u32,
    height: u32,
) -> Result<RgbImage, StageError> {
    check_sizes("bicubic resize", src, width, height)?;
    let (sw, sh) = src.dimensions();
    let shrink_w = i64::from(sw) - i64::from(width);
    let shrink_h = i64::from(sh) - i64::from(height);
    let vertical_first = shrink_h > 0 && shrink_h > 2 * shrink_w;
    let horizontal = |img: RgbImage| {
        if width == sw {
            img
        } else {
            pil_horizontal(&img, width)
        }
    };
    let vertical = |img: RgbImage| {
        if height == sh {
            img
        } else {
            pil_vertical(&img, height)
        }
    };
    let src = src.clone();
    Ok(if vertical_first {
        horizontal(vertical(src))
    } else {
        vertical(horizontal(src))
    })
}

// ------------------------------------------------------------------ normalisations and tensors

/// ImageNet mean and standard deviation as `detect()` writes them, `(0.485, 0.456, 0.406)` and
/// `(0.229, 0.224, 0.225)`, applied to the BGR-flipped array, so index 0 meets the B channel.
const DET_MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const DET_STD: [f32; 3] = [0.229, 0.224, 0.225];

/// The detector normalisation of one RGB pixel (§16.57 items 1, 5 and 7): output in B, G, R order, each
/// `(x / 255 - DET_MEAN[i]) / DET_STD[i]` evaluated in `f32` (the reference's `float32` numpy
/// arithmetic; a multiply by `1 / 255` or `f64` arithmetic gives different bits).
pub fn det_normalize(rgb: [u8; 3]) -> [f32; 3] {
    let bgr = [rgb[2], rgb[1], rgb[0]];
    std::array::from_fn(|i| (f32::from(bgr[i]) / 255.0 - DET_MEAN[i]) / DET_STD[i])
}

/// The recogniser normalisation of one RGB pixel (§16.57 items 1, 5 and 7): output in B, G, R order, each
/// `(x / 255 - 0.5) / 0.5` evaluated in `f32`, as in `rec_text()`.
pub fn rec_normalize(rgb: [u8; 3]) -> [f32; 3] {
    [rgb[2], rgb[1], rgb[0]].map(|v| (f32::from(v) / 255.0 - 0.5) / 0.5)
}

/// Normalise every pixel and lay the result out as NCHW batch 1: plane `c` of the result is
/// channel `c` of `norm`'s output (B, G, R for both normalisations above).
fn nchw(img: &RgbImage, norm: fn([u8; 3]) -> [f32; 3]) -> Vec<f32> {
    let plane = img.width() as usize * img.height() as usize;
    let mut data = vec![0.0_f32; 3 * plane];
    for (i, p) in img.pixels().enumerate() {
        for (c, v) in norm(p.0).into_iter().enumerate() {
            data[c * plane + i] = v;
        }
    }
    data
}

/// The detector session input for one box crop.
#[derive(Debug, Clone, PartialEq)]
pub struct DetInput {
    /// NCHW, batch 1, planes B, G, R, `3 * height * width` values.
    pub data: Vec<f32>,
    /// Input width (a multiple of 32).
    pub width: u32,
    /// Input height (a multiple of 32).
    pub height: u32,
    /// Width of the crop after the white padding, `crop width + 2 * pad`. The detector map is NOT
    /// resized back to this size (the reference `detect()` reads the map at its own size
    /// `width x height` and scales the boxes by `padded_width / width`, spec §16.57 item 1's reference `detect()`).
    pub padded_width: u32,
    /// Height of the crop after the white padding, `crop height + 2 * pad`.
    pub padded_height: u32,
}

/// The recogniser session input for one line crop.
#[derive(Debug, Clone, PartialEq)]
pub struct RecInput {
    /// NCHW, batch 1, planes B, G, R, `3 * REC_HEIGHT * width` values.
    pub data: Vec<f32>,
    /// Input width; the height is always [`REC_HEIGHT`].
    pub width: u32,
}

/// The detector input for a box crop, as `detect()` builds it (§16.57 items 1, 5 and 7): pad every
/// side with `p.pad` white pixels, resize with [`cv2_resize_linear_u8`] to [`det_input_size`],
/// normalise with [`det_normalize`].
///
/// A crop with a zero side is [`StageError::Inference`] (§16.57 item 3: per box, fail-open).
pub fn det_tensor(crop: &RgbImage, p: &DbParams) -> Result<DetInput, StageError> {
    let (w, h) = crop.dimensions();
    if w == 0 || h == 0 {
        return Err(zero_size("detector input", (w, h), None));
    }
    let (pw, ph) = (w + 2 * p.pad, h + 2 * p.pad);
    let mut padded = RgbImage::from_pixel(pw, ph, image::Rgb([255, 255, 255]));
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

/// The recogniser input for a line crop, as `rec_text()` builds it (§16.57 items 1, 5 and 7):
/// resize with [`pil_resize_bicubic_rgb`] to [`rec_input_width`] x [`REC_HEIGHT`], normalise with
/// [`rec_normalize`].
///
/// A crop with a zero side is [`StageError::Inference`] (§16.57 item 3: per box, fail-open).
pub fn rec_tensor(line: &RgbImage) -> Result<RecInput, StageError> {
    let (w, h) = line.dimensions();
    if w == 0 || h == 0 {
        return Err(zero_size("recogniser input", (w, h), None));
    }
    let nw = rec_input_width(w, h);
    let resized = pil_resize_bicubic_rgb(line, nw, REC_HEIGHT)?;
    Ok(RecInput {
        data: nchw(&resized, rec_normalize),
        width: nw,
    })
}
