//! CTC greedy decode of the recogniser output (spec §16.57 items 1 and 3).
//!
//! Reference `rec_text()` of `order/ocr_order.py`: `idx = out.argmax(1)`, then emit
//! `CHARSET[i]` when `i != prev and i != 0`, with `prev = i` at every step (so a blank between two
//! equal classes splits them). numpy's `argmax` returns the FIRST maximum, so ties go to the lower
//! class index.

use super::charset::{LatinCharset, LATIN_NUM_CLASSES};
use pc_core::StageError;

/// Decode a row-major `[time_steps, num_classes]` score buffer to text.
///
/// Every error is per box (§16.57 item 3): a class dimension other than 838, a buffer that is
/// not a whole number of rows, and a non-finite score anywhere in the buffer (numpy would return
/// the index of the first NaN or of a `+inf`; the port refuses instead). Zero time steps decode to
/// the empty string. The run-fatal session-load check of the class dimension belongs to the
/// engine; this check only keeps the decoder from ever indexing a row of the wrong width.
pub fn greedy_decode(scores: &[f32], num_classes: usize) -> Result<String, StageError> {
    if num_classes != LATIN_NUM_CLASSES {
        return Err(StageError::Inference(format!(
            "Latin recogniser output has {num_classes} classes, expected {LATIN_NUM_CLASSES}"
        )));
    }
    if !scores.len().is_multiple_of(num_classes) {
        return Err(StageError::Inference(format!(
            "Latin recogniser output has {} values, not a whole number of {num_classes}-class rows",
            scores.len()
        )));
    }
    if let Some(position) = scores.iter().position(|v| !v.is_finite()) {
        return Err(StageError::Inference(format!(
            "Latin recogniser output has a non-finite value ({}) at index {position}",
            scores[position]
        )));
    }
    let charset = LatinCharset::embedded();
    let mut text = String::new();
    let mut prev = None;
    for row in scores.chunks_exact(num_classes) {
        // First maximum (numpy semantics): only a strictly greater value moves the index.
        let mut best = 0;
        for (class, &value) in row.iter().enumerate().skip(1) {
            if value > row[best] {
                best = class;
            }
        }
        if prev != Some(best) {
            // `symbol` is `None` for the blank, so the blank emits nothing but still resets `prev`.
            if let Some(symbol) = charset.symbol(best) {
                text.push_str(symbol);
            }
        }
        prev = Some(best);
    }
    Ok(text)
}
