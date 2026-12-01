//! `pc-ocr` — the OCR boundary (spec §9.2).
//!
//! This crate deliberately contains **no stage logic**. It owns exactly the seam that
//! keeps the `candle`/model escape hatch real (§1 rule 4):
//!
//!   * [`OcrEngine`] — recognise text in one cropped box
//!   * [`OcrEngineFactory`] — pick an engine for a (possibly unknown) language
//!
//! `pc-preprocess` depends on this crate for the traits only; the concrete engine is
//! injected as the stage's `Ctx` (§3). The manga-ocr ONNX backend is task **P7**, behind
//! the `onnx` feature — see spec §16.8 item 1 and §16.30/§16.31.

pub mod decode;
pub mod device_divergence;
pub mod engine;
pub mod latin;
pub mod onnx;
pub mod post;
pub mod preprocess;
pub mod vocab;

#[cfg(feature = "onnx")]
pub mod manga;

#[cfg(any(test, feature = "testkit"))]
pub mod mock;

pub use engine::{OcrEngine, OcrEngineFactory};

#[cfg(feature = "onnx")]
pub use manga::{MangaOcrEngine, MangaOcrFactory};

#[cfg(any(test, feature = "testkit"))]
pub use mock::{MockOcrEngine, MockOcrFactory};
