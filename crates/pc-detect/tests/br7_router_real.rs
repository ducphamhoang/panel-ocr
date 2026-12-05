//! Task T3 / T3g (BR-7 / RT-4 item 5) -- opt-in, real weights (spec §16.59 DRAFT item R20; Fable
//! ruling 7.3: the 235-block decision parity GATES the profile task). Both tests need the real
//! 168,481,531 B `detector.onnx` (sha256 065744e9...bd195, upstream HF commit
//! 16e8a622f91fabc6b5b65c96d32d1183f8843546) at `$ROUTER_MODEL`. `#[ignore]`: CI never runs them
//! (§7.2: "CI must not run models").
//!
//! Both run the model through THIS crate's session (`OnnxBalloonRouter`, the repo's bundled ONNX
//! Runtime 1.24.2, the `image` crate's decoders and the repo's resize twin) and compare the
//! routing DECISIONS with an independent runtime: onnxruntime 1.32.0 in Python with OpenCV's
//! decode and resize. Decisions are the gate, not scores (rule 7: no defensible score tolerance
//! exists at a 0.003 margin); score differences are printed as a diagnostic.
//!
//! ```text
//! ROUTER_MODEL=/path/detector.onnx [ROUTER_PARITY=/path/parity_p2.json ROUTER_PAGES=/path/pages] \
//!   cargo test -p pc-detect --features onnx --test br7_router_real -- --ignored --nocapture
//! ```
//!
//! FROZEN once committed. `onnx` tier only.

#![cfg(feature = "onnx")]

use pc_core::device::DevicePolicy;
use pc_core::Rect;
use pc_detect::router::{route_blocks, route_scores, BalloonRouter};
use pc_detect::router_onnx::OnnxBalloonRouter;
use std::collections::BTreeMap;
use std::path::PathBuf;

fn env_path(name: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(name).unwrap_or_else(|| panic!("set {name}")))
}

fn real_router() -> OnnxBalloonRouter {
    OnnxBalloonRouter::from_path_with_policy(&env_path("ROUTER_MODEL"), &DevicePolicy::cpu())
        .expect("the real model has the pinned signature")
}

#[test]
#[ignore = "needs the real router model at $ROUTER_MODEL"]
// R20, DIAGNOSTIC page (Fable ruling 7.4). The pinned file loads through the repo's own ONNX
// Runtime (bundled 1.24.2; the measurement used 1.32.0; the model is opset 18 and uses
// GridSample, so this load is itself a check), and on the committed recorded page routes the
// three recorded blocks as the independent runtime did: the bottom block (674,1397,740,1438) is
// skipped, the two balloon blocks kept. The overlaps are 1.000 / 0.000, but the DROP rests on a
// text_free detection scored 0.303 against the 0.3 gate, so a red here is not by itself a port
// bug; the 235-block run below is the gate. Expected literals: independent runtime (plan_engineer
// M6, plan_architect RT3-18); they need the recorded-fixture review of their derivation.
fn the_real_router_routes_the_committed_page_like_the_independent_runtime() {
    let router = real_router();
    let page = pc_testkit::paths::load_recorded_page_raw(
        "detector/ja_Pepper-and-Carrot_by-David-Revoy_E01P01#raw.json",
    );
    let base = page.base_image.load().unwrap().to_rgb8();
    assert_eq!(
        base.dimensions(),
        (1200, 1660),
        "premise: the recorded base image"
    );
    let detections = router.detect_balloons(&base).unwrap();
    assert_eq!(
        detections.len(),
        300,
        "RT-DETR emits one detection per query"
    );
    for block in &page.blocks {
        let scores = route_scores(block.rect, &detections);
        println!(
            "E01P01 block {:?}: tb {:.6} tf {:.6}",
            block.rect, scores.tb, scores.tf
        );
        // Diagnostic: every overlapping text detection with its score, so the 0.303-vs-0.3
        // margin is visible in the output rather than hidden behind the decision.
        for det in &detections {
            let overlap = pc_detect::router::overlap_fraction(block.rect, det);
            if overlap > 0.0
                && det.class != pc_detect::router::BalloonClass::Bubble
                && det.score >= 0.1
            {
                println!(
                    "    {:?} score {:.6} overlap {overlap:.6}",
                    det.class, det.score
                );
            }
        }
    }
    let routed = route_blocks(page.blocks, &detections);
    let rects =
        |blocks: &[pc_core::DetectedBlock]| blocks.iter().map(|b| b.rect).collect::<Vec<_>>();
    assert_eq!(
        rects(&routed.kept),
        vec![Rect::new(567, 74, 663, 123), Rect::new(607, 631, 724, 703)]
    );
    let skipped = routed
        .skipped_not_balloon
        .iter()
        .map(|s| s.block.rect)
        .collect::<Vec<_>>();
    assert_eq!(skipped, vec![Rect::new(674, 1397, 740, 1438)]);
}

/// One row of the emulation's parity file (`rt/parity_p2.json`).
#[derive(serde::Deserialize)]
struct ParityRow {
    page: String,
    block: usize,
    rect: [i32; 4],
    tb: f64,
    tf: f64,
    drop: bool,
}

#[test]
#[ignore = "T3g gate: needs $ROUTER_MODEL, $ROUTER_PARITY (JSON) and $ROUTER_PAGES (page JPEGs)"]
// T3g / Fable ruling 7.3 (pre-registered bar 235/235): on the 49-page validation set, every
// block's lenient keep/drop decision from this crate's session equals the decision the Python
// emulation recorded (onnxruntime 1.32.0, OpenCV decode and INTER_LINEAR resize). The router runs
// on the original page JPEG with `orig_target_sizes` = its own size and the block rects as given
// in the file, exactly as the emulation did. Anti-vacuity literals: 235 blocks, 43 drops in the
// file (independent of this crate), on the 38 of the 49 pages that have any block (a page with no
// block has no decision, so the router is not run on it). Every mismatch is printed with both
// sides' tb/tf.
fn real_router_decisions_match_the_measured_emulation_on_the_49_page_set() {
    let router = real_router();
    let rows: Vec<ParityRow> =
        serde_json::from_slice(&std::fs::read(env_path("ROUTER_PARITY")).unwrap()).unwrap();
    let pages_dir = env_path("ROUTER_PAGES");
    assert_eq!(rows.len(), 235, "premise: the pre-registered block count");
    assert_eq!(
        rows.iter().filter(|r| r.drop).count(),
        43,
        "premise: the emulation's drop count"
    );

    let mut by_page: BTreeMap<&str, Vec<&ParityRow>> = BTreeMap::new();
    for row in &rows {
        by_page.entry(row.page.as_str()).or_default().push(row);
    }
    assert_eq!(by_page.len(), 38, "premise: pages with at least one block");
    let (mut compared, mut rust_drops, mut mismatches) = (0_usize, 0_usize, Vec::new());
    let (mut max_dtb, mut max_dtf) = (0.0_f64, 0.0_f64);
    for (page, page_rows) in &by_page {
        let image = image::open(pages_dir.join(format!("{page}.jpg")))
            .unwrap_or_else(|e| panic!("{page}.jpg: {e}"))
            .to_rgb8();
        let detections = router.detect_balloons(&image).unwrap();
        for row in page_rows {
            let [x1, y1, x2, y2] = row.rect;
            let scores = route_scores(Rect::new(x1, y1, x2, y2), &detections);
            let drop = scores.drops_lenient();
            compared += 1;
            rust_drops += usize::from(drop);
            max_dtb = max_dtb.max((scores.tb - row.tb).abs());
            max_dtf = max_dtf.max((scores.tf - row.tf).abs());
            if drop != row.drop {
                mismatches.push(format!(
                    "{page} block {} rect {:?}: rust drop={drop} tb {:.6} tf {:.6} | emulation drop={} tb {:.6} tf {:.6}",
                    row.block, row.rect, scores.tb, scores.tf, row.drop, row.tb, row.tf
                ));
            }
        }
    }
    println!(
        "parity: {} pages, {compared} blocks, rust drops {rust_drops}, emulation drops 43, mismatches {}, max |dtb| {max_dtb:.6}, max |dtf| {max_dtf:.6}",
        by_page.len(),
        mismatches.len()
    );
    for line in &mismatches {
        println!("MISMATCH {line}");
    }
    assert_eq!(compared, 235);
    assert!(
        mismatches.is_empty(),
        "{} decision(s) differ:\n{}",
        mismatches.len(),
        mismatches.join("\n")
    );
}
