//! The O1 reading order and the line join (spec §16.57 items 1, 7(b) and 7(c)).

use super::geometry::LineBox;

/// Sort line boxes into O1 reading order: by the vertical centre `(y0 + y1) / 2` as a real
/// number (NOT the older harness's floor division, §16.57 item 1), then `x0`, then -- the total
/// order of §16.57 item 7(c) -- `y0`, `x1`, `y1`.
///
/// Because the key is the whole box, boxes with equal keys are identical, so the result depends
/// only on the multiset of boxes and never on the order a contour tracer reported them in
/// (`imageproc`'s order differs from OpenCV's on 887 of 1049 real maps, §16.57 item 7(c)).
///
/// The centre is compared through the integer `y0 + y1`: halving is monotone and exact, so the
/// order is the same as comparing the float `(y0 + y1) / 2`, without a float in the key.
pub fn order_o1(mut boxes: Vec<LineBox>) -> Vec<LineBox> {
    boxes.sort_unstable_by_key(|b| (b.y0 + b.y1, b.x0, b.y0, b.x1, b.y1));
    boxes
}

/// Join recognised line texts (§16.57 item 7(b)): each line is trimmed, lines that are then empty
/// are dropped, and the rest are joined with one U+0020. Whitespace inside a line is kept. No
/// lines, or only blank ones, give the empty string.
pub fn join_lines<S: AsRef<str>>(lines: &[S]) -> String {
    lines
        .iter()
        .map(|line| line.as_ref().trim())
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}
