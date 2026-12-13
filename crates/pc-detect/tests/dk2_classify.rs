//! Task DK-2 -- classifying detected blocks once, and routing by the recorded kind. Pure, no
//! ONNX Runtime. Requirements: the maintainer's decision of 2026-12-13 (kind is TWO-valued:
//! `FreeText` exactly when the lenient rule drops the block, `Balloon` for everything else,
//! including a block no detection covers; no new threshold) replacing the plan's R3; R4 (the
//! lenient policy reads the recorded kind and its decisions are unchanged); R5 (classification
//! records the same `tb`/`tf` the measured rule computes).
//!
//! Oracles: hand-computed coverages written as literals, and the frozen, measured
//! `route_blocks` (§16.59 item 11: 235/235 decision parity with the emulation), which this task
//! leaves untouched and which the new path is compared against -- never the new functions'
//! own output (cookbook rules 7 and 13).
//!
//! FROZEN once committed.

use pc_core::{BlockClassification, BlockKind, DetectedBlock, Rect, StageError};
use pc_detect::router::{
    classify_blocks, route_blocks, route_classified, route_scores, BalloonClass, BalloonDetection,
    RouteScores,
};

use BalloonClass::{Bubble, TextBubble, TextFree};

fn block(x1: i32, y1: i32, x2: i32, y2: i32) -> DetectedBlock {
    DetectedBlock {
        rect: Rect::new(x1, y1, x2, y2),
        language: None,
        confidence: 0.9,
        mask_coverage: 0.5,
        classification: None,
    }
}

fn det(class: BalloonClass, x1: f32, y1: f32, x2: f32, y2: f32, score: f32) -> BalloonDetection {
    BalloonDetection {
        class,
        x1,
        y1,
        x2,
        y2,
        score,
    }
}

fn classified(kind: BlockKind, tb: f64, tf: f64) -> Option<BlockClassification> {
    Some(BlockClassification { kind, tb, tf })
}

#[test]
// Maintainer decision 1 (two-valued kind; no new numeric threshold): a literal table.
// FreeText iff `tf >= 0.5 && tf > tb`; Balloon otherwise, including no evidence at all (0/0)
// and weak free-text evidence only (0/0.4). Rows chosen at each boundary. Red on any boundary
// moved (e.g. `tf >= tb`, `tf > 0.5`), or on a Balloon requiring some `tb` evidence.
fn kind_is_free_text_exactly_when_lenient_drops_and_balloon_otherwise() {
    let table: [(f64, f64, BlockKind); 10] = [
        (0.0, 0.0, BlockKind::Balloon),
        (0.0, 0.4, BlockKind::Balloon),
        (0.0, 0.5, BlockKind::FreeText),
        (0.01, 0.0, BlockKind::Balloon),
        (0.5, 0.5, BlockKind::Balloon),
        (0.4, 0.5, BlockKind::FreeText),
        (0.6, 0.9, BlockKind::FreeText),
        (1.0, 0.0, BlockKind::Balloon),
        (0.3, 0.49, BlockKind::Balloon),
        (0.0, 1.0, BlockKind::FreeText),
    ];
    for (tb, tf, expected) in table {
        assert_eq!(RouteScores { tb, tf }.kind(), expected, "tb {tb}, tf {tf}");
    }
}

#[test]
// R4 + maintainer decision 1 (FreeText is exactly what lenient drops, Balloon is exactly the
// rest): over an 11x11 grid of coverages, `kind() == FreeText` iff the frozen `drops_lenient()`
// is true and `kind() == Balloon` iff it is false. Oracle: `drops_lenient`, untouched by this
// task. Red if `kind` re-implements the rule with any difference.
fn free_text_is_exactly_the_blocks_the_lenient_rule_drops_and_balloon_the_rest() {
    let steps: Vec<f64> = (0..=10).map(|i| f64::from(i) / 10.0).collect();
    let (mut free, mut balloon) = (0, 0);
    for &tb in &steps {
        for &tf in &steps {
            let scores = RouteScores { tb, tf };
            assert_eq!(
                scores.kind() == BlockKind::FreeText,
                scores.drops_lenient(),
                "tb {tb}, tf {tf}"
            );
            assert_eq!(
                scores.kind() == BlockKind::Balloon,
                !scores.drops_lenient(),
                "tb {tb}, tf {tf}"
            );
            free += usize::from(scores.kind() == BlockKind::FreeText);
            balloon += usize::from(scores.kind() == BlockKind::Balloon);
        }
    }
    // Anti-vacuity, counted by hand: tf in {0.5, ..., 1.0}, tb strictly below it on the grid ->
    // 5 + 6 + 7 + 8 + 9 + 10 = 45 free text; the other 121 - 45 = 76 are balloons.
    assert_eq!((free, balloon), (45, 76));
}

#[test]
// R5 (classification records the measured rule's coverages, in place, nothing else touched):
// A (0,0,10,10) inside a text_free detection only -> FreeText tb 0 tf 1; B (20,0,30,10) inside a
// text_bubble detection only -> Balloon tb 1 tf 0; C (40,0,50,10) touched by nothing -> Balloon
// 0/0 (maintainer decision 1); D (60,0,70,10) half under text_free (x 60..65) and fully under text_bubble -> Balloon,
// tb 1.0, tf 0.5 (hand: 5x10/100). Order, rects and the other fields are unchanged. Red on a
// swapped class, a lost score, a reordered or rebuilt block.
fn classify_records_kind_and_both_coverages_on_each_block_in_place() {
    let mut blocks = vec![
        block(0, 0, 10, 10),
        block(20, 0, 30, 10),
        block(40, 0, 50, 10),
        block(60, 0, 70, 10),
    ];
    let before = blocks.clone();
    let detections = [
        det(TextFree, 0.0, 0.0, 10.0, 10.0, 0.9),
        det(TextBubble, 20.0, 0.0, 30.0, 10.0, 0.9),
        det(TextFree, 55.0, 0.0, 65.0, 10.0, 0.9),
        det(TextBubble, 60.0, 0.0, 70.0, 10.0, 0.9),
    ];
    classify_blocks(&mut blocks, &detections);
    let got: Vec<Option<BlockClassification>> = blocks.iter().map(|b| b.classification).collect();
    assert_eq!(
        got,
        vec![
            classified(BlockKind::FreeText, 0.0, 1.0),
            classified(BlockKind::Balloon, 1.0, 0.0),
            classified(BlockKind::Balloon, 0.0, 0.0),
            classified(BlockKind::Balloon, 1.0, 0.5),
        ]
    );
    for (after, before) in blocks.iter().zip(&before) {
        assert_eq!(after.rect, before.rect);
        assert_eq!(after.language, before.language);
        assert_eq!(after.confidence, before.confidence);
        assert_eq!(after.mask_coverage, before.mask_coverage);
    }
}

#[test]
// Maintainer decision 1 + §16.59 item 2 ("a page where the model returns nothing" keeps every
// block): a block no router detection covers is Balloon with 0/0, both on a page where the
// model returned nothing and on a page whose only detections (one of each scoring class, high
// score) lie elsewhere. Red if absence is read as free text, or yields anything but Balloon.
fn a_block_no_detection_covers_is_a_balloon_with_zero_scores() {
    let mut empty_page = vec![block(0, 0, 10, 10), block(20, 0, 30, 10)];
    classify_blocks(&mut empty_page, &[]);
    let mut elsewhere = vec![block(0, 0, 10, 10)];
    classify_blocks(
        &mut elsewhere,
        &[
            det(TextFree, 100.0, 100.0, 200.0, 200.0, 0.99),
            det(TextBubble, 300.0, 0.0, 400.0, 100.0, 0.99),
        ],
    );
    let got: Vec<Option<BlockClassification>> = empty_page
        .iter()
        .chain(&elsewhere)
        .map(|b| b.classification)
        .collect();
    assert_eq!(got, vec![classified(BlockKind::Balloon, 0.0, 0.0); 3]);
}

/// Five hand-made pages (blocks, detections) spanning the rule's cases: plain in/out, equal
/// coverages, the 0.5 boundary, both score gates at their inclusive edges, overlap maxed not
/// summed.
fn parity_pages() -> Vec<(Vec<DetectedBlock>, Vec<BalloonDetection>)> {
    vec![
        (
            vec![
                block(0, 0, 10, 10),
                block(20, 0, 30, 10),
                block(40, 0, 50, 10),
            ],
            vec![
                det(TextFree, 0.0, 0.0, 10.0, 10.0, 0.9),
                det(TextBubble, 20.0, 0.0, 30.0, 10.0, 0.9),
            ],
        ),
        (
            vec![block(0, 0, 10, 10)],
            vec![
                det(TextFree, 0.0, 0.0, 10.0, 10.0, 0.9),
                det(TextBubble, 0.0, 0.0, 10.0, 10.0, 0.9),
            ],
        ),
        (
            vec![block(0, 0, 10, 10), block(20, 0, 30, 10)],
            vec![
                det(TextFree, 0.0, 0.0, 5.0, 10.0, 0.3),
                det(TextFree, 20.0, 0.0, 24.0, 10.0, 0.9),
            ],
        ),
        (
            vec![block(0, 0, 10, 10)],
            vec![
                det(TextFree, 0.0, 0.0, 10.0, 10.0, 0.29),
                det(TextBubble, 0.0, 0.0, 10.0, 10.0, 0.49),
            ],
        ),
        (
            vec![block(0, 0, 10, 10), block(0, 20, 10, 30)],
            vec![
                det(TextFree, 0.0, 0.0, 4.0, 10.0, 0.9),
                det(TextFree, 4.0, 0.0, 10.0, 10.0, 0.9),
                det(TextFree, 0.0, 20.0, 6.0, 30.0, 0.9),
                det(TextBubble, 0.0, 20.0, 10.0, 30.0, 0.5),
            ],
        ),
    ]
}

#[test]
// R4 (decisions unchanged): on every parity page, classify-then-`route_classified` keeps the
// same rects in the same order as the frozen `route_blocks`, and skips the same rects with
// the same `tb`/`tf`. Oracle: `route_blocks` (measured 235/235 against the emulation, §16.59
// item 11). Anti-vacuity, counted by hand: skipped = page 1's first block (tf 1), page 3's
// first block (tf 0.5 from a score-0.3 detection), page 5's first block (tf max 0.6, not the
// 1.0 sum) = 3; kept = 2 + 1 + 1 + 1 + 1 = 6 (page 5's second block: tf 0.6 < tb 1.0 from a
// score-0.5 text_bubble).
fn routing_by_recorded_kind_matches_the_measured_rule_on_every_page() {
    let (mut skipped_total, mut kept_total) = (0, 0);
    for (index, (blocks, detections)) in parity_pages().into_iter().enumerate() {
        let oracle = route_blocks(blocks.clone(), &detections);
        let mut classified_blocks = blocks;
        classify_blocks(&mut classified_blocks, &detections);
        let routed = route_classified(classified_blocks).expect("every block is classified");
        let rects = |list: &[DetectedBlock]| list.iter().map(|b| b.rect).collect::<Vec<_>>();
        assert_eq!(rects(&routed.kept), rects(&oracle.kept), "page {index}");
        let skipped = |list: &[pc_detect::router::SkippedBlock]| {
            list.iter()
                .map(|s| (s.block.rect, s.tb, s.tf))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            skipped(&routed.skipped_not_balloon),
            skipped(&oracle.skipped_not_balloon),
            "page {index}"
        );
        skipped_total += oracle.skipped_not_balloon.len();
        kept_total += oracle.kept.len();
    }
    assert_eq!((skipped_total, kept_total), (3, 6));
}

#[test]
// R4 ("the policy must read kind instead of recomputing"): two hand-made blocks whose stored
// kind contradicts their stored scores. The one recorded Balloon with tf 1.0 is KEPT; the one
// recorded FreeText with tb 0.9 / tf 0.1 is SKIPPED and reports those stored scores. Red if
// `route_classified` re-derives the decision from `tb`/`tf`.
fn route_classified_decides_by_the_recorded_kind_not_by_the_scores() {
    let mut balloon = block(0, 0, 10, 10);
    balloon.classification = classified(BlockKind::Balloon, 0.0, 1.0);
    let mut free = block(20, 0, 30, 10);
    free.classification = classified(BlockKind::FreeText, 0.9, 0.1);
    let routed = route_classified(vec![balloon, free]).unwrap();
    assert_eq!(
        routed.kept.iter().map(|b| b.rect).collect::<Vec<_>>(),
        vec![Rect::new(0, 0, 10, 10)]
    );
    assert_eq!(routed.skipped_not_balloon.len(), 1);
    let skipped = &routed.skipped_not_balloon[0];
    assert_eq!(
        (skipped.block.rect, skipped.tb, skipped.tf),
        (Rect::new(20, 0, 30, 10), 0.9, 0.1)
    );
}

#[test]
// R4 (an unclassified block reaching the policy is a pipeline bug, never silently kept or
// dropped): `route_classified` on a block with no classification is `InvalidInput`. Red if it
// keeps or drops the block.
fn route_classified_refuses_an_unclassified_block() {
    let mut ok = block(0, 0, 10, 10);
    ok.classification = classified(BlockKind::Balloon, 1.0, 0.0);
    match route_classified(vec![ok, block(20, 0, 30, 10)]) {
        Err(StageError::InvalidInput(_)) => {}
        other => panic!("expected InvalidInput, got {other:?}"),
    }
}

/// Minimal deterministic generator (64-bit LCG, Knuth's MMIX constants; fixed seed, no crate).
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// Scores straddling both gates: text_bubble counts from 0.5, text_free from 0.3 (inclusive).
const SCORES: [f32; 9] = [0.1, 0.29, 0.3, 0.31, 0.4, 0.49, 0.5, 0.51, 0.9];

#[test]
// R5 + R4 (classification records exactly the measured rule's coverages, and its kind is
// exactly the measured rule's decision), on inputs the hand-made parity pages do not reach:
// every detection class including `bubble`, `text_bubble` scores in [0.3, 0.5) and >= 0.5,
// `text_free` scores around 0.3 and 0.5. Part 1: hand-computed anchors (literal expectations,
// independent of every function in `router.rs`): a block wholly under text_free 0.9 and also
// under (a) a `bubble` at 0.9 -> FreeText tb 0 tf 1 (§16.59 item 2: `bubble` is not read);
// (b) a text_bubble at 0.4 -> FreeText tb 0 tf 1 (below the 0.5 gate); (c) a text_bubble at
// 0.5 -> Balloon tb 1 tf 1 (tf == tb, inclusive gate); (d) a block half under text_free at
// exactly 0.3 -> FreeText tb 0 tf 0.5 (tf == 0.5 boundary, inclusive score gate); (e) a block
// half under text_free 0.9 and half under text_bubble 0.9 -> Balloon tb 0.5 tf 0.5. Part 2: a
// fixed-seed sweep of 400 pages compared decision-for-decision with the frozen `route_blocks`,
// and EVERY block's stored tb/tf (kept and skipped) compared with the frozen `route_scores`
// (both pinned by br2_router_policy.rs, untouched by this task). Red if classification counts
// text_bubble below score 0.5, reads class `bubble` as text_bubble, or any other drift from
// the measured rule's scoring.
fn classification_matches_the_measured_scoring_across_classes_and_score_gates() {
    // Part 1: anchors.
    let anchors: [(
        BalloonDetection,
        Rect,
        BalloonDetection,
        Option<BlockClassification>,
    ); 5] = [
        (
            det(TextFree, 0.0, 0.0, 10.0, 10.0, 0.9),
            Rect::new(0, 0, 10, 10),
            det(Bubble, 0.0, 0.0, 10.0, 10.0, 0.9),
            classified(BlockKind::FreeText, 0.0, 1.0),
        ),
        (
            det(TextFree, 0.0, 0.0, 10.0, 10.0, 0.9),
            Rect::new(0, 0, 10, 10),
            det(TextBubble, 0.0, 0.0, 10.0, 10.0, 0.4),
            classified(BlockKind::FreeText, 0.0, 1.0),
        ),
        (
            det(TextFree, 0.0, 0.0, 10.0, 10.0, 0.9),
            Rect::new(0, 0, 10, 10),
            det(TextBubble, 0.0, 0.0, 10.0, 10.0, 0.5),
            classified(BlockKind::Balloon, 1.0, 1.0),
        ),
        (
            det(TextFree, 0.0, 0.0, 5.0, 10.0, 0.3),
            Rect::new(0, 0, 10, 10),
            det(Bubble, 0.0, 0.0, 10.0, 10.0, 0.9),
            classified(BlockKind::FreeText, 0.0, 0.5),
        ),
        (
            det(TextFree, 0.0, 0.0, 5.0, 10.0, 0.9),
            Rect::new(0, 0, 10, 10),
            det(TextBubble, 5.0, 0.0, 10.0, 10.0, 0.9),
            classified(BlockKind::Balloon, 0.5, 0.5),
        ),
    ];
    for (index, (first, rect, second, expected)) in anchors.into_iter().enumerate() {
        let mut blocks = vec![block(rect.x1, rect.y1, rect.x2, rect.y2)];
        classify_blocks(&mut blocks, &[first, second]);
        assert_eq!(blocks[0].classification, expected, "anchor {index}");
    }

    // Part 2: fixed-seed sweep against the frozen oracles.
    let classes = [Bubble, TextBubble, TextFree];
    let mut rng = Lcg(0x5eed_d0c2_2026_1213);
    let (mut blocks_total, mut free_total) = (0usize, 0usize);
    let (mut bubble_dets, mut weak_bubble_text_dets) = (0usize, 0usize);
    for page in 0..400 {
        let mut blocks = Vec::new();
        for _ in 0..(1 + rng.below(4)) {
            let (x, y) = (rng.below(40) as i32, rng.below(40) as i32);
            let (w, h) = (1 + rng.below(20) as i32, 1 + rng.below(20) as i32);
            blocks.push(block(x, y, x + w, y + h));
        }
        let mut detections = Vec::new();
        for _ in 0..rng.below(6) {
            let class = classes[rng.below(3) as usize];
            let score = SCORES[rng.below(SCORES.len() as u64) as usize];
            let (x, y) = (rng.below(50) as f32, rng.below(50) as f32);
            let (w, h) = (1.0 + rng.below(30) as f32, 1.0 + rng.below(30) as f32);
            bubble_dets += usize::from(class == Bubble);
            weak_bubble_text_dets +=
                usize::from(class == TextBubble && (0.3..0.5).contains(&score));
            detections.push(det(class, x, y, x + w, y + h, score));
        }
        let oracle = route_blocks(blocks.clone(), &detections);
        let mut subject = blocks.clone();
        classify_blocks(&mut subject, &detections);
        for (original, got) in blocks.iter().zip(&subject) {
            let expected = route_scores(original.rect, &detections);
            let c = got.classification.expect("classified");
            assert_eq!(
                (c.tb, c.tf),
                (expected.tb, expected.tf),
                "page {page}, {:?}",
                original.rect
            );
        }
        let routed = route_classified(subject).expect("every block is classified");
        let rects = |list: &[DetectedBlock]| list.iter().map(|b| b.rect).collect::<Vec<_>>();
        assert_eq!(rects(&routed.kept), rects(&oracle.kept), "page {page}");
        let skipped = |list: &[pc_detect::router::SkippedBlock]| {
            list.iter()
                .map(|s| (s.block.rect, s.tb, s.tf))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            skipped(&routed.skipped_not_balloon),
            skipped(&oracle.skipped_not_balloon),
            "page {page}"
        );
        blocks_total += blocks.len();
        free_total += oracle.skipped_not_balloon.len();
    }
    // Anti-vacuity: the sweep exercised both kinds and the two detection kinds the anchors
    // target (floors, not values read back from the code under test).
    assert!(blocks_total >= 400, "{blocks_total}");
    assert!(
        free_total >= 1 && free_total < blocks_total,
        "{free_total}/{blocks_total}"
    );
    assert!(bubble_dets >= 50, "{bubble_dets}");
    assert!(weak_bubble_text_dets >= 20, "{weak_bubble_text_dets}");
}
