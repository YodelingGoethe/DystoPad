//! Linked scrolling in split view: the editor and the preview show the same part of the document.
//!
//! Both panes know where the source lines are: the editor where each line starts, the preview where each top-level
//! block starts and which line it came from. Paired up, they give offsets that belong together (line 12 at the top of
//! the editor goes with its block at the top of the preview); between them, the offsets are interpolated.

/// Pairs of scroll offsets (editor, preview) that show the same place, both increasing, from (0, 0) to the ends.
/// `tops` has the editor's top of each line, `marks` the preview's (line, top) of each block.
pub fn anchors(
    tops: &[f32],
    marks: &[(usize, f32)],
    editor_max: f32,
    preview_max: f32,
) -> Vec<(f32, f32)> {
    let mut out = vec![(0.0, 0.0)];
    let pairs = marks
        .iter()
        .filter_map(|&(line, p)| Some((*tops.get(line)?, p)))
        .chain([(editor_max, preview_max)]);
    for (e, p) in pairs {
        let (e, p) = (e.clamp(0.0, editor_max), p.clamp(0.0, preview_max));
        let &(le, lp) = out.last().unwrap();
        if e > le && p > lp {
            out.push((e, p));
        }
    }
    out
}

/// The editor's offset to the preview's, or with `back` the preview's to the editor's.
pub fn map(anchors: &[(f32, f32)], x: f32, back: bool) -> f32 {
    let pick = |a: &(f32, f32)| if back { (a.1, a.0) } else { *a };
    let mut prev = pick(&anchors[0]);
    for a in &anchors[1..] {
        let next = pick(a);
        if x <= next.0 {
            let t = ((x - prev.0) / (next.0 - prev.0)).clamp(0.0, 1.0);
            return prev.1 + t * (next.1 - prev.1);
        }
        prev = next;
    }
    prev.1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_offsets_between_the_panes() {
        // Lines 0..10, 20 px each in the editor; blocks at lines 0, 4 and 8 in the preview.
        let tops: Vec<f32> = (0..10).map(|l| 14.0 + 20.0 * l as f32).collect();
        let marks = [(0, 32.0), (4, 200.0), (8, 600.0)];
        let a = anchors(&tops, &marks, 150.0, 500.0);
        // Line 8's block can't reach the top of the preview, so it's left out.
        assert_eq!(a, [(0.0, 0.0), (14.0, 32.0), (94.0, 200.0), (150.0, 500.0)]);
        assert_eq!(map(&a, 94.0, false), 200.0);
        assert_eq!(map(&a, 54.0, false), 116.0);
        assert_eq!(map(&a, 116.0, true), 54.0);
        assert_eq!(map(&a, 1000.0, false), 500.0);
        assert_eq!(map(&a, -5.0, false), 0.0);
        // Nothing to scroll in one of them.
        let a = anchors(&tops, &marks, 0.0, 500.0);
        assert_eq!(map(&a, 0.0, false), 0.0);
        assert_eq!(map(&a, 300.0, true), 0.0);
    }
}
