//! detect-kind (DK-4, ratification pending) -- the row function of the report CSV, shared by
//! `clean --report` (here) and, later, `ocr --format csv` (task SD-3; shared-detect ruling
//! addendum (a): "One row function ... takes BASE-space text boxes").
//!
//! A row is built from a base-space text box:
//!   * **kind** -- joined in BASE space over the box's member blocks: `Balloon` if ANY member
//!     is `Balloon`, else `FreeText` (Fable detect-kind ruling 2, two-valued per the
//!     maintainer's 2026-12-13 decision). Members are picked by [`kind_of_box`]'s three steps
//!     (shared-detect ruling, Addendum 2 (b)); step 1 is today's join, the blocks inside the box
//!     ([`Rect::contains_rect`]), and steps 2-3 only answer when it finds none, which happens
//!     with negative tight padding. The join reads each block's stored `kind`, never its
//!     `tb`/`tf` (ruling 1(b)). Known limit (ruling 2, graft G2): containment also counts a
//!     block that `filter_boxes` removed but that lies inside another box's tight rect.
//!   * **rect** -- scaled to ORIGINAL space only here, when the row is made, with the same
//!     truncating [`pc_preprocess::scale_to_original`] `OcrAnalytic.removed` uses, so the row's
//!     coordinates are today's. A split strip's offset is added by the caller.
//!   * **text** -- one OCR read of the box ([`read_box_text`]), passed in, so the row itself
//!     stays a pure function.

use pc_config::PreprocessorConfig;
use pc_core::{BlockKind, DetectedBlock, PageDataRaw, Rect, ReportRow, StageError, TextBox};
use pc_ocr::OcrEngineFactory;

/// The kind of the report row for the tight box `tight` (shared-detect ruling, Addendum 2 (b)).
/// Its members are picked from `blocks` (base space, same frame as `tight`) in three steps,
/// stopping at the first that finds any:
///   1. the blocks whose rect lies inside the box ([`Rect::contains_rect`]) -- exactly today's
///      join, and the one that answers whenever the tight padding is non-negative (a tight box
///      is then the padded union of its member blocks);
///   2. the blocks that overlap the box with POSITIVE area (edge contact does not count);
///   3. the single block whose centre is nearest the box's centre; on a tie, the first in
///      `blocks` (detection) order.
///
/// Steps 2 and 3 exist for negative `box_padding_initial` / `box_right_padding_initial` (legal
/// profile values), which shrink or invert a tight box so it may contain or even touch none of
/// its blocks. Then: `Balloon` if any member is `Balloon`, else `FreeText`, reading each
/// member's stored kind.
///
/// Errors (never a silent label), both pipeline bugs:
///   * `blocks` is empty -- no text box can come from a page with no block;
///   * a member without a classification -- a report row is only built on a run that
///     classified every block.
pub fn kind_of_box(tight: Rect, blocks: &[DetectedBlock]) -> Result<BlockKind, StageError> {
    let mut members: Vec<&DetectedBlock> = blocks
        .iter()
        .filter(|block| tight.contains_rect(&block.rect))
        .collect();
    if members.is_empty() {
        members = blocks
            .iter()
            .filter(|block| overlaps_with_positive_area(tight, block.rect))
            .collect();
    }
    if members.is_empty() {
        members.extend(nearest_centre(tight, blocks));
    }
    if members.is_empty() {
        return Err(StageError::InvalidInput(format!(
            "report box {tight:?}: the page has no detected block to take a kind from"
        )));
    }
    let mut kind = BlockKind::FreeText;
    for block in members {
        let Some(classification) = block.classification else {
            return Err(StageError::InvalidInput(format!(
                "report box {tight:?}: member block {:?} has no classification",
                block.rect
            )));
        };
        if classification.kind == BlockKind::Balloon {
            kind = BlockKind::Balloon;
        }
    }
    Ok(kind)
}

/// Whether `a` and `b` intersect with positive area (an inverted rect intersects nothing).
fn overlaps_with_positive_area(a: Rect, b: Rect) -> bool {
    let width = i64::from(a.x2.min(b.x2)) - i64::from(a.x1.max(b.x1));
    let height = i64::from(a.y2.min(b.y2)) - i64::from(a.y1.max(b.y1));
    width > 0 && height > 0
}

/// The centre of `rect` as `(x, y)` in `f64`, without rounding (an inverted rect included).
fn centre(rect: Rect) -> (f64, f64) {
    (
        (f64::from(rect.x1) + f64::from(rect.x2)) / 2.0,
        (f64::from(rect.y1) + f64::from(rect.y2)) / 2.0,
    )
}

/// The block whose centre is nearest `tight`'s centre; the first one on a tie. `None` iff
/// `blocks` is empty.
fn nearest_centre(tight: Rect, blocks: &[DetectedBlock]) -> Option<&DetectedBlock> {
    let (cx, cy) = centre(tight);
    let mut best: Option<(f64, &DetectedBlock)> = None;
    for block in blocks {
        let (bx, by) = centre(block.rect);
        let distance = (bx - cx).powi(2) + (by - cy).powi(2);
        if best.is_none_or(|(nearest, _)| distance < nearest) {
            best = Some((distance, block));
        }
    }
    best.map(|(_, block)| block)
}

/// One report row for `text_box` (BASE space): its kind by [`kind_of_box`] over `blocks`, its
/// rect in ORIGINAL space (`scale_to_original(text_box.rect, scale)`), and `text` as given.
pub fn report_row(
    text_box: &TextBox,
    blocks: &[DetectedBlock],
    scale: f64,
    text: String,
) -> Result<ReportRow, StageError> {
    Ok(ReportRow {
        rect: pc_preprocess::scale_to_original(text_box.rect, scale),
        text,
        kind: kind_of_box(text_box.rect, blocks)?,
    })
}

/// One OCR read of `text_box` for the report, through the same code as the cleaning pass
/// ([`pc_preprocess::run_ocr_pass`] with this one box, a blacklist that matches every read and
/// no size cap), so crop and engine selection are not duplicated. Independent of the profile's
/// `ocr_enabled`, `ocr_max_size` and blacklist, so it cannot change what is cleaned.
///
/// DEVIATION(9)-style fail-open: when no text comes back (engine error, no engine for the
/// box's language, box off the canvas) the text is EMPTY and a WARN names the page and box --
/// the row is kept. Only a failure to load `page.base_image` is an `Err` (it depends on this
/// image, so the caller fails only this page).
pub fn read_box_text(
    text_box: &TextBox,
    page: &PageDataRaw,
    config: &PreprocessorConfig,
    factory: &dyn OcrEngineFactory,
) -> Result<String, StageError> {
    let mut read_config = config.clone();
    read_config.ocr_blacklist_pattern = ".*".to_string();
    read_config.ocr_max_size = i64::MAX;
    let mut result =
        pc_preprocess::run_ocr_pass(vec![text_box.clone()], page, &read_config, factory)?;
    match result.analytic.removed.pop() {
        Some(removed) => Ok(removed.text),
        None => {
            tracing::warn!(
                page = %page.original_path.display(),
                rect = ?text_box.rect,
                "report: no OCR text for this box; its row is kept with empty text"
            );
            Ok(String::new())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pc_core::{ImageHandle, Language};
    use pc_ocr::OcrEngine;
    use std::io::Write;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct CapturedLog(Arc<Mutex<Vec<u8>>>);

    impl Write for CapturedLog {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for CapturedLog {
        type Writer = CapturedLog;
        fn make_writer(&'a self) -> Self::Writer {
            self.clone()
        }
    }

    struct Failing;

    impl OcrEngine for Failing {
        fn languages(&self) -> &[Language] {
            &[Language::Japanese]
        }
        fn recognize(&self, _crop: &image::DynamicImage) -> Result<String, StageError> {
            Err(StageError::Inference("engine down".into()))
        }
    }

    struct Echo;

    impl OcrEngine for Echo {
        fn languages(&self) -> &[Language] {
            &[Language::Japanese]
        }
        fn recognize(&self, crop: &image::DynamicImage) -> Result<String, StageError> {
            Ok(format!("{}x{}", crop.width(), crop.height()))
        }
    }

    struct Only<E: OcrEngine + Sync + Send>(E);

    impl<E: OcrEngine + Sync + Send> OcrEngineFactory for Only<E> {
        fn engine_for(&self, _lang: Option<Language>) -> Option<&dyn OcrEngine> {
            Some(&self.0)
        }
    }

    fn page() -> PageDataRaw {
        let image = image::DynamicImage::ImageRgb8(image::RgbImage::new(64, 64));
        PageDataRaw {
            schema_version: pc_core::SCHEMA_VERSION,
            original_path: "page01.png".into(),
            base_image: ImageHandle::from_memory(image.clone()),
            raw_mask: ImageHandle::from_memory(image),
            scale: 1.0,
            image_size: (64, 64),
            blocks: Vec::new(),
        }
    }

    fn text_box() -> TextBox {
        TextBox {
            rect: Rect::new(4, 4, 28, 30),
            language: Some(Language::Japanese),
        }
    }

    /// The report read ignores the profile's cleaning gates: a box above `ocr_max_size`, with a
    /// blacklist that matches nothing and `ocr_enabled = false`, is still read ("24x26" by
    /// hand). Red if the read inherits the cleaning pass's size cap or blacklist (the text
    /// would be empty) or reads a different crop.
    #[test]
    fn the_report_read_ignores_the_cleaning_gates_and_returns_the_text() {
        let mut config = pc_config::Profile::default().preprocessor;
        config.ocr_enabled = false;
        config.ocr_max_size = 1;
        config.ocr_blacklist_pattern = "nothing-matches-this".into();
        let text = read_box_text(&text_box(), &page(), &config, &Only(Echo)).unwrap();
        assert_eq!(text, "24x26");
    }

    /// DEVIATION(9)-style fail-open (DK-4 brief item 5): an engine error gives EMPTY text (not
    /// an `Err`, not the error message) and a WARN naming the page. Red if the failure
    /// propagates, leaks the error text into the row, or is silent.
    #[test]
    fn a_failed_report_read_is_empty_text_with_a_warning() {
        let log = CapturedLog::default();
        let subscriber = tracing_subscriber::fmt()
            .with_writer(log.clone())
            .with_ansi(false)
            .with_max_level(tracing::Level::WARN)
            .finish();
        let config = pc_config::Profile::default().preprocessor;
        let text = tracing::subscriber::with_default(subscriber, || {
            read_box_text(&text_box(), &page(), &config, &Only(Failing))
        })
        .unwrap();
        assert_eq!(text, "");
        let captured = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
        assert!(
            captured.contains("report: no OCR text for this box")
                && captured.contains("page01.png"),
            "{captured}"
        );
    }
}
