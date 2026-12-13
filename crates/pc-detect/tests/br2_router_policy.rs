//! Task T2 (BR-2 / RT-3) -- the balloon router's pure parts (spec §16.59, PENDING ratification;
//! maintainer decision "Router rule (fixed, measured; do not redesign)", docs/WORKSTATE.md
//! entry (11): "tb = max over `text_bubble` detections with score >= 0.5 of
//! area(block ∩ det)/area(block); tf = the same for `text_free` with score >= 0.3 ... Policy P2
//! (lenient) drops a block iff tf >= 0.5 and tf > tb (unknowns stay in stream A)").
//! Default tier: no ONNX Runtime, no model file.
//!
//! FROZEN once committed. Every expected value is a hand-computed literal from the geometry
//! written in the test (area arithmetic shown in the comment), never read back from
//! `route_blocks`, `route_scores` or `overlap_fraction` (cookbook rules 7 and 13). The rule's
//! oracle is the validation emulation `rt/route.py` (P2 branch): `keep = not (tf >= 0.5 and
//! tf > tb)`, `tb` over class 1 with score >= 0.5, `tf` over class 2 with score >= 0.3, each the
//! MAX over detections of `area(block ∩ det) / area(block)`, and `0` for a zero-area block.
//!
//! Adapted from the engineer's draft `br2_router_policy.rs` per the Fable ruling: the trait is
//! `BalloonRouter` (T2 brief), a skipped block carries its `tb`/`tf` (ruling 7.1), an unknown
//! label is refused (ruling 7.2), and the architect's exact-f32-boundary cases (RT3-6/7) and
//! resize-twin test (RT3-14, its first half) are added.

use image::{Rgb, RgbImage};
use pc_core::{DetectedBlock, Rect, StageError};
use pc_detect::onnx::{resize_bilinear_rgb, to_nchw};
use pc_detect::router::{
    decode_router_outputs, overlap_fraction, route_blocks, route_scores, router_input,
    BalloonClass, BalloonDetection, BalloonRouter, MockBalloonRouter, RouteScores, RoutedBlocks,
    SkippedBlock, ROUTER_INPUT_SIZE,
};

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

/// The largest f32 strictly below `value`.
fn next_down(value: f32) -> f32 {
    assert!(value > 0.0);
    f32::from_bits(value.to_bits() - 1)
}

use BalloonClass::{Bubble, TextBubble, TextFree};

/// `(kept rects, skipped rects)`, in output order.
fn rects(routed: &RoutedBlocks) -> (Vec<Rect>, Vec<Rect>) {
    (
        routed.kept.iter().map(|b| b.rect).collect(),
        routed
            .skipped_not_balloon
            .iter()
            .map(|s| s.block.rect)
            .collect(),
    )
}

/// One block (0,0,10,10), area 100, routed against `detections`; true = kept.
fn ten_by_ten_is_kept(detections: &[BalloonDetection]) -> bool {
    let routed = route_blocks(vec![block(0, 0, 10, 10)], detections);
    match rects(&routed) {
        (kept, skipped) if kept.len() == 1 && skipped.is_empty() => true,
        (kept, skipped) if kept.is_empty() && skipped.len() == 1 => false,
        other => panic!("one block must land in exactly one list: {other:?}"),
    }
}

// ------------------------------------------------------------------ overlap measure

#[test]
// R3: the overlap is area(block ∩ det) / area(block). Block 10x10 = 100; det covers x 0..5
// of it = 50; 50/100 = 0.5 exactly. Red if the denominator is the detection's area
// (first case 50/50 = 1.0) or the union (second case: det (0,0,5,20) has area 100,
// intersection 50, IoU 50/150 = 0.333..).
fn overlap_fraction_divides_the_intersection_by_the_block_area() {
    let b = Rect::new(0, 0, 10, 10);
    assert_eq!(
        overlap_fraction(b, &det(TextFree, 0.0, 0.0, 5.0, 10.0, 0.9)),
        0.5
    );
    assert_eq!(
        overlap_fraction(b, &det(TextFree, 0.0, 0.0, 5.0, 20.0, 0.9)),
        0.5
    );
}

#[test]
// R3: a disjoint detection contributes exactly 0, whichever axis separates it. Each axis'
// overlap is clamped at 0 separately: without the x clamp, det (20,0,30,10) reads
// (-10 * 10) / 100 = -1.0; without both clamps the diagonal det (20,20,30,30) reads
// (-10 * -10) / 100 = +1.0, i.e. full coverage, and the block would be dropped. Red if either
// clamp is removed.
fn a_disjoint_detection_overlaps_zero_on_either_axis() {
    let b = Rect::new(0, 0, 10, 10);
    assert_eq!(
        overlap_fraction(b, &det(TextFree, 20.0, 0.0, 30.0, 10.0, 0.9)),
        0.0
    );
    assert_eq!(
        overlap_fraction(b, &det(TextFree, 0.0, 20.0, 10.0, 30.0, 0.9)),
        0.0
    );
    assert_eq!(
        overlap_fraction(b, &det(TextFree, 20.0, 20.0, 30.0, 30.0, 0.9)),
        0.0
    );
    assert!(ten_by_ten_is_kept(&[det(
        TextFree, 20.0, 20.0, 30.0, 30.0, 0.9
    )]));
}

#[test]
// R3: only the part of a detection inside the block counts. det (-5,0,5,10) overlaps
// x 0..5 = 50 -> 0.5; det (-5,0,4,10) overlaps x 0..4 = 40 -> 0.4. Red if the detection's
// own width is used instead of the clipped intersection.
fn a_detection_partly_outside_the_block_counts_only_its_intersection() {
    let b = Rect::new(0, 0, 10, 10);
    assert_eq!(
        overlap_fraction(b, &det(TextFree, -5.0, 0.0, 5.0, 10.0, 0.9)),
        0.5
    );
    assert_eq!(
        overlap_fraction(b, &det(TextFree, -5.0, 0.0, 4.0, 10.0, 0.9)),
        0.4
    );
}

#[test]
// R3 (the emulation's `a > 0 else 0`): a zero-area block has overlap 0 and is therefore never
// dropped; an inverted detection (x2 < x1) contributes 0. Red if the guard is removed (0/0 is
// NaN, and `NaN != 0.0` fails the first assertion -- the ROUTING half alone would stay green,
// since every comparison with NaN is false and the block is kept), if an empty block is treated
// as fully covered (`1.0`), or if an inverted detection is read with a negative-times-negative
// area.
fn a_zero_area_block_and_an_inverted_detection_contribute_zero() {
    let empty = Rect::new(5, 5, 5, 10);
    assert_eq!(
        overlap_fraction(empty, &det(TextFree, 0.0, 0.0, 100.0, 100.0, 0.9)),
        0.0
    );
    let routed = route_blocks(
        vec![block(5, 5, 5, 10)],
        &[det(TextFree, 0.0, 0.0, 100.0, 100.0, 0.9)],
    );
    assert_eq!(rects(&routed), (vec![Rect::new(5, 5, 5, 10)], vec![]));
    // Inverted on both axes: (10,10) -> (0,0). min(x2)-max(x1) = 0-10 = -10 on each axis.
    assert_eq!(
        overlap_fraction(
            Rect::new(0, 0, 10, 10),
            &det(TextFree, 10.0, 10.0, 0.0, 0.0, 0.9)
        ),
        0.0
    );
}

// ------------------------------------------------------------------ tb and tf

#[test]
// R3/R4: `route_scores` reports tb and tf as the per-class MAX coverage over the detections that
// pass their class's score gate. Block 10x10. text_bubble 0.9 over x 0..6 (60) and 0.9 over
// x 0..2 (20) -> tb 0.6; text_bubble 0.4 over the whole block is below 0.5 -> ignored;
// text_free 0.35 over x 0..8 (80) -> tf 0.8; text_free 0.2 over the whole block is below 0.3 ->
// ignored; a bubble over the whole block is not part of either. Red if a class's gate is
// skipped (tb or tf would read 1.0), if bubble feeds tb (1.0), or if overlaps are summed
// (tb 0.8).
fn route_scores_are_per_class_maxima_over_detections_that_pass_their_score_gate() {
    let scores = route_scores(
        Rect::new(0, 0, 10, 10),
        &[
            det(TextBubble, 0.0, 0.0, 6.0, 10.0, 0.9),
            det(TextBubble, 0.0, 0.0, 2.0, 10.0, 0.9),
            det(TextBubble, 0.0, 0.0, 10.0, 10.0, 0.4),
            det(TextFree, 0.0, 0.0, 8.0, 10.0, 0.35),
            det(TextFree, 0.0, 0.0, 10.0, 10.0, 0.2),
            det(Bubble, 0.0, 0.0, 10.0, 10.0, 0.99),
        ],
    );
    assert_eq!(scores, RouteScores { tb: 0.6, tf: 0.8 });
}

// ------------------------------------------------------------------ the lenient rule

#[test]
// R4: a block inside a confident `text_bubble` is kept. Red if the rule drops on tb.
fn a_block_inside_a_text_bubble_detection_is_kept() {
    assert!(ten_by_ten_is_kept(&[det(
        TextBubble, 0.0, 0.0, 100.0, 100.0, 0.9
    )]));
}

#[test]
// R4: a block inside only a confident `text_free` detection is skipped. Red if the router
// never drops (e.g. an implementation that keeps everything).
fn a_block_inside_only_a_text_free_detection_is_skipped_not_balloon() {
    assert!(!ten_by_ten_is_kept(&[det(
        TextFree, 0.0, 0.0, 100.0, 100.0, 0.9
    )]));
}

#[test]
// R5 ("never drop on absence"): no detection on the page, or none touching the block, keeps
// it. Red if absence is read as "not a balloon" (the strict P1 policy, which the maintainer
// did not choose).
fn a_block_with_no_detection_touching_it_is_kept() {
    assert!(ten_by_ten_is_kept(&[]));
    assert!(ten_by_ten_is_kept(&[det(
        TextFree, 50.0, 50.0, 90.0, 90.0, 0.9
    )]));
}

#[test]
// R4 tie: tf == tb == 1.0 keeps (the rule is `tf > tb`, strict). Red under `tf >= tb`.
fn equal_text_free_and_text_bubble_overlap_keeps_the_block() {
    assert!(ten_by_ten_is_kept(&[
        det(TextFree, 0.0, 0.0, 10.0, 10.0, 0.9),
        det(TextBubble, 0.0, 0.0, 10.0, 10.0, 0.9),
    ]));
}

#[test]
// R4: both above 0.5, the larger decides. tb = 60/100 = 0.6, tf = 80/100 = 0.8 -> skipped;
// swapped -> kept. Red if the comparison with tb is dropped (second case skipped too) or
// reversed (first case kept).
fn text_free_must_strictly_exceed_text_bubble_to_drop() {
    assert!(!ten_by_ten_is_kept(&[
        det(TextBubble, 0.0, 0.0, 6.0, 10.0, 0.9),
        det(TextFree, 0.0, 0.0, 8.0, 10.0, 0.9),
    ]));
    assert!(ten_by_ten_is_kept(&[
        det(TextBubble, 0.0, 0.0, 8.0, 10.0, 0.9),
        det(TextFree, 0.0, 0.0, 6.0, 10.0, 0.9),
    ]));
}

#[test]
// R4 boundary: tf exactly 0.5 (50/100) drops; tf 0.4 (40/100) keeps. Red under `tf > 0.5`
// (first case kept) or a lower cut such as `tf >= 0.4` (second case dropped).
fn text_free_overlap_of_exactly_half_drops_and_below_half_keeps() {
    assert!(!ten_by_ten_is_kept(&[det(
        TextFree, 0.0, 0.0, 5.0, 10.0, 0.9
    )]));
    assert!(ten_by_ten_is_kept(&[det(
        TextFree, 0.0, 0.0, 4.0, 10.0, 0.9
    )]));
}

#[test]
// R4: tf is the MAX over detections, not the sum: two text_free boxes of 30/100 each
// (x 0..3 and x 7..10) give tf = 0.3 -> kept. Red if overlaps are summed (0.6 -> dropped).
fn overlaps_are_maxed_over_detections_not_summed() {
    assert!(ten_by_ten_is_kept(&[
        det(TextFree, 0.0, 0.0, 3.0, 10.0, 0.9),
        det(TextFree, 7.0, 0.0, 10.0, 10.0, 0.9),
    ]));
}

#[test]
// R4: the overlap is against the BLOCK's area. A 10x10 block inside a 1000x1000 text_free box
// is fully covered (1.0 -> dropped); a 100x100 block containing a 10x10 text_free box is
// 1 % covered (kept). Red under det-area (case 2 reads 1.0) or IoU (case 1 reads 1e-4).
fn coverage_is_measured_against_the_block_not_the_detection() {
    let small = route_blocks(
        vec![block(10, 10, 20, 20)],
        &[det(TextFree, 0.0, 0.0, 1000.0, 1000.0, 0.9)],
    );
    assert_eq!(rects(&small), (vec![], vec![Rect::new(10, 10, 20, 20)]));
    let large = route_blocks(
        vec![block(0, 0, 100, 100)],
        &[det(TextFree, 0.0, 0.0, 10.0, 10.0, 0.9)],
    );
    assert_eq!(rects(&large), (vec![Rect::new(0, 0, 100, 100)], vec![]));
}

// ------------------------------------------------------------------ score thresholds

#[test]
// R4: text_free counts from score 0.3 inclusive. 0.3_f32 -> dropped; the largest f32 below
// 0.3_f32 and 0.29 -> kept. Red if the text_free cut is 0.5 (first case kept), strict `> 0.3`
// (first case kept) or absent / lowered (second and third cases dropped). Note: 0.3_f32 rounds
// UP from 0.3 and its predecessor is below 0.3, so f32- and f64-domain comparisons agree on
// every f32 score; this test does not (and need not) pin the domain.
fn text_free_counts_from_score_0_3_inclusive() {
    assert!(!ten_by_ten_is_kept(&[det(
        TextFree, 0.0, 0.0, 10.0, 10.0, 0.3
    )]));
    assert!(ten_by_ten_is_kept(&[det(
        TextFree,
        0.0,
        0.0,
        10.0,
        10.0,
        next_down(0.3)
    )]));
    assert!(ten_by_ten_is_kept(&[det(
        TextFree, 0.0, 0.0, 10.0, 10.0, 0.29
    )]));
}

#[test]
// R4: text_bubble counts from score 0.5 inclusive. With a full-cover text_free (tf = 1.0):
// a full-cover text_bubble at 0.5 gives tb = 1.0 -> tie -> kept; at the largest f32 below 0.5
// and at 0.49 it does not count, tb = 0 -> dropped. Red if the text_bubble cut is 0.3 (second
// and third cases kept) or strict `> 0.5` (first case dropped).
fn text_bubble_counts_from_score_0_5_inclusive() {
    let text_free = det(TextFree, 0.0, 0.0, 10.0, 10.0, 0.9);
    assert!(ten_by_ten_is_kept(&[
        text_free,
        det(TextBubble, 0.0, 0.0, 10.0, 10.0, 0.5)
    ]));
    assert!(!ten_by_ten_is_kept(&[
        text_free,
        det(TextBubble, 0.0, 0.0, 10.0, 10.0, next_down(0.5))
    ]));
    assert!(!ten_by_ten_is_kept(&[
        text_free,
        det(TextBubble, 0.0, 0.0, 10.0, 10.0, 0.49)
    ]));
}

#[test]
// R4: class 0 (`bubble`, the balloon outline without text) is not part of the rule. A block
// covered by a 0.99 `bubble` and a text_free is dropped; a `bubble` alone keeps it (absence).
// Red if `bubble` is counted into tb (first case kept) or into tf (second case dropped).
fn bubble_class_detections_never_count_as_balloon_text() {
    assert!(!ten_by_ten_is_kept(&[
        det(Bubble, 0.0, 0.0, 10.0, 10.0, 0.99),
        det(TextFree, 0.0, 0.0, 10.0, 10.0, 0.9),
    ]));
    assert!(ten_by_ten_is_kept(&[det(
        Bubble, 0.0, 0.0, 10.0, 10.0, 0.99
    )]));
}

// ------------------------------------------------------------------ order and identity

#[test]
// R6: kept blocks keep their input (NMS) order and every field unchanged; a skipped block is
// returned unchanged too, with the tb/tf that decided it (Fable ruling 7.1: reported with its
// scores, so nothing disappears and a narrow margin is diagnosable). Blocks A (0,0,10,10),
// B (20,0,30,10) inside a text_free box (19,-1,31,11) -> tf 100/100 = 1.0, tb 0.0;
// C (40,0,50,10). Red if the router re-orders, rebuilds blocks with other field values, loses
// the skipped block, or reports other scores.
fn kept_and_skipped_blocks_keep_input_order_field_values_and_their_scores() {
    let mut a = block(0, 0, 10, 10);
    a.confidence = 0.81;
    a.mask_coverage = 0.11;
    let mut b = block(20, 0, 30, 10);
    b.confidence = 0.62;
    let mut c = block(40, 0, 50, 10);
    c.mask_coverage = 0.0;
    let routed = route_blocks(
        vec![a.clone(), b.clone(), c.clone()],
        &[det(TextFree, 19.0, -1.0, 31.0, 11.0, 0.9)],
    );
    assert_eq!(routed.kept, vec![a, c]);
    assert_eq!(
        routed.skipped_not_balloon,
        vec![SkippedBlock {
            block: b,
            tb: 0.0,
            tf: 1.0
        }]
    );
}

// ------------------------------------------------------------------ model input

#[test]
// R7 (model input): 640x640, planar RGB, value / 255, no mean/std. A uniform 30x20 page of
// (51, 102, 153) must give exactly 0.2 / 0.4 / 0.6 on EVERY element of the three planes
// (51/255, 102/255, 153/255 are exactly 0.2, 0.4, 0.6 in the reals, so the f32 division
// returns the nearest f32 to each). Red under ImageNet mean/std, BGR order, interleaved HWC,
// or letterboxing (padding pixels are not 0.2).
fn router_input_is_a_stretched_640_square_planar_rgb_tensor_over_255() {
    assert_eq!(ROUTER_INPUT_SIZE, 640);
    let page = RgbImage::from_pixel(30, 20, Rgb([51, 102, 153]));
    let input = router_input(&page);
    let plane = 640 * 640;
    assert_eq!(input.images.len(), 3 * plane);
    for (channel, expected) in [(0, 0.2_f32), (1, 0.4_f32), (2, 0.6_f32)] {
        let values = &input.images[channel * plane..(channel + 1) * plane];
        assert!(
            values.iter().all(|v| *v == expected),
            "plane {channel} must be all {expected}"
        );
    }
}

#[test]
// R7 + plan risk (architect §1 item 3: on the recorded page E01P01 a different resize filter
// moved the deciding text_free score 0.303 -> 0.287 and flipped the decision): the router input
// is resized with the repo's pinned cv2-INTER_LINEAR twin `pc_detect::onnx::resize_bilinear_rgb`
// (half-pixel centres), not another filter. On a 7x5 page with distinct per-pixel, per-channel
// values the tensor must equal `to_nchw(resize_bilinear_rgb(page, 640, 640))` element for
// element. The oracle is the pinned resizer (an independent, separately tested function), not
// the router. Red if the router uses `image::imageops::resize` (any filter), nearest
// neighbour, or a letterbox.
fn router_input_resizes_with_the_pinned_cv2_inter_linear_twin() {
    let page = RgbImage::from_fn(7, 5, |x, y| {
        Rgb([
            (x * 37 + y * 11) as u8,
            (250 - x * 29 - y * 7) as u8,
            ((x * y * 13 + 3) % 256) as u8,
        ])
    });
    let expected = to_nchw(&resize_bilinear_rgb(&page, 640, 640));
    assert_eq!(expected.len(), 3 * 640 * 640, "premise");
    assert_eq!(router_input(&page).images, expected);
}

#[test]
// R7: `orig_target_sizes` is [[W, H]] of the image the router sees (the scaled base image),
// width first. Red if the order is [H, W].
fn router_input_reports_width_then_height() {
    let page = RgbImage::from_pixel(30, 20, Rgb([255, 255, 255]));
    assert_eq!(router_input(&page).orig_target_size, [30, 20]);
}

// ------------------------------------------------------------------ model output

#[test]
// R8: labels 0/1/2 are bubble/text_bubble/text_free; boxes are xyxy in the pixels of the
// image the router saw; one detection per query, in query order, no score filter here (the
// thresholds belong to the rule). Red if the label map is shifted or boxes are read as xywh.
fn decode_maps_labels_and_reads_xyxy_boxes_for_every_query() {
    let detections = decode_router_outputs(
        &[0, 1, 2],
        &[
            1.0, 2.0, 3.0, 4.0, //
            5.0, 6.0, 7.0, 8.0, //
            9.0, 10.0, 11.0, 12.0,
        ],
        &[0.1, 0.5, 0.05],
    )
    .unwrap();
    assert_eq!(
        detections,
        vec![
            det(Bubble, 1.0, 2.0, 3.0, 4.0, 0.1),
            det(TextBubble, 5.0, 6.0, 7.0, 8.0, 0.5),
            det(TextFree, 9.0, 10.0, 11.0, 12.0, 0.05),
        ]
    );
}

#[test]
// R8 failure class (Fable ruling 6(a) and 7.2): output the pinned model cannot produce is a
// per-image `StageError::Inference`, never a silent skip -- an unknown label (3, -1), lengths that
// disagree (labels vs scores, labels vs boxes), and a non-finite box or score. Red if any of
// them is ignored or decoded, or classified as another error kind.
fn decode_refuses_output_the_pinned_model_cannot_produce() {
    let cases: [(&[i64], &[f32], &[f32]); 6] = [
        (&[3], &[0.0, 0.0, 1.0, 1.0], &[0.9]),
        (&[-1], &[0.0, 0.0, 1.0, 1.0], &[0.9]),
        (&[1, 2], &[0.0, 0.0, 1.0, 1.0], &[0.9, 0.9]),
        (&[1], &[0.0, 0.0, 1.0, 1.0], &[0.9, 0.9]),
        (&[1], &[0.0, 0.0, f32::NAN, 1.0], &[0.9]),
        (&[1], &[0.0, 0.0, 1.0, 1.0], &[f32::INFINITY]),
    ];
    for (labels, boxes, scores) in cases {
        match decode_router_outputs(labels, boxes, scores) {
            Err(StageError::Inference(_)) => {}
            other => panic!("{labels:?} {boxes:?} {scores:?}: expected Inference, got {other:?}"),
        }
    }
}

#[test]
// R8: a model that returns no queries decodes to no detections (absence, not an error -- the
// rule then keeps every block). Red if empty output is refused.
fn decode_of_empty_output_is_no_detections() {
    assert_eq!(decode_router_outputs(&[], &[], &[]).unwrap(), vec![]);
}

// ------------------------------------------------------------------ the test double

#[test]
// The `BalloonRouter` test double (T2 brief) that the wiring task (T4) injects: it returns its
// scripted detections, records each call and the size of the image it saw, and a failing double
// returns a per-image `StageError::Inference`. Red if the double ignores its script, does not
// count, or fails with another error kind (T4's per-image classification would then be tested
// against the wrong error).
fn the_mock_router_returns_its_script_and_records_calls_and_image_sizes() {
    let script = vec![det(TextFree, 1.0, 2.0, 3.0, 4.0, 0.7)];
    let router = MockBalloonRouter::new(script.clone());
    assert_eq!(router.calls(), 0);
    let as_trait: &dyn BalloonRouter = &router;
    assert_eq!(
        as_trait.detect_balloons(&RgbImage::new(30, 20)).unwrap(),
        script
    );
    assert_eq!(
        as_trait.detect_balloons(&RgbImage::new(8, 6)).unwrap(),
        script
    );
    assert_eq!(router.calls(), 2);
    assert_eq!(router.seen_sizes(), vec![(30, 20), (8, 6)]);

    let failing = MockBalloonRouter::failing();
    match failing.detect_balloons(&RgbImage::new(4, 4)) {
        Err(StageError::Inference(_)) => {}
        other => panic!("expected Inference, got {other:?}"),
    }
    assert_eq!(failing.calls(), 1);
}
