//! Live mirror: the typewriter follows the draft as it is typed.
//!
//! Units are compared by text and attributes, never deduplicated, so typing
//! the same character twice reveals it twice.

use nanatype_model::{Document, UnitSlice};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MirrorDelta {
    /// Units unchanged at the start; they stay revealed.
    pub common_prefix: u32,
    /// Units of `prev` after the prefix that disappeared.
    pub removed: u32,
    /// Units of `next` after the prefix that should reveal.
    pub appended: u32,
}

/// Compare pre-segmented unit slices from `prev` and `next` to find the shared
/// prefix (matching paragraph index, text, and inline attributes).
pub fn mirror_delta_slices(prev: &[UnitSlice<'_>], next: &[UnitSlice<'_>]) -> MirrorDelta {
    let common = prev.iter().zip(next).take_while(|(x, y)| x.same(y)).count();
    MirrorDelta {
        common_prefix: common as u32,
        removed: (prev.len() - common) as u32,
        appended: (next.len() - common) as u32,
    }
}

pub fn mirror_delta(prev: &Document, next: &Document) -> MirrorDelta {
    mirror_delta_slices(&prev.unit_slices(), &next.unit_slices())
}

/// Match retained units through middle edits without restarting the suffix, using
/// pre-segmented unit slices.
/// Trim the common edges first and bound the middle diff's memory cost.
pub fn mirror_matches_slices(prev: &[UnitSlice<'_>], next: &[UnitSlice<'_>]) -> Vec<Option<usize>> {
    let mut out = vec![None; next.len()];
    let mut first = 0;
    while first < prev.len().min(next.len()) && prev[first].same_content(&next[first]) {
        out[first] = Some(first);
        first += 1;
    }
    let (mut ae, mut be) = (prev.len(), next.len());
    while ae > first && be > first && prev[ae - 1].same_content(&next[be - 1]) {
        ae -= 1;
        be -= 1;
        out[be] = Some(ae);
    }
    let (n, m) = (ae - first, be - first);
    if n.saturating_mul(m) <= 262_144 {
        let mut lengths = vec![0u32; (n + 1) * (m + 1)];
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                lengths[i * (m + 1) + j] = if prev[first + i].same_content(&next[first + j]) {
                    lengths[(i + 1) * (m + 1) + j + 1] + 1
                } else {
                    lengths[(i + 1) * (m + 1) + j].max(lengths[i * (m + 1) + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < n && j < m {
            if prev[first + i].same_content(&next[first + j]) {
                out[first + j] = Some(first + i);
                i += 1;
                j += 1;
            } else if lengths[(i + 1) * (m + 1) + j] >= lengths[i * (m + 1) + j + 1] {
                i += 1;
            } else {
                j += 1;
            }
        }
    } else {
        // A bounded lookahead for wholesale long-document replacements.
        let mut i = first;
        for (j, next_unit) in next.iter().enumerate().take(be).skip(first) {
            if let Some(k) = (i..ae.min(i + 64)).find(|&k| prev[k].same_content(next_unit)) {
                out[j] = Some(k);
                i = k + 1;
            }
        }
    }
    out
}

/// Match retained units through middle edits without restarting the suffix.
/// Trim the common edges first and bound the middle diff's memory cost.
pub fn mirror_matches(prev: &Document, next: &Document) -> Vec<Option<usize>> {
    mirror_matches_slices(&prev.unit_slices(), &next.unit_slices())
}

/// Reveal offsets for the appended units: a short stagger so a paste or an
/// IME commit ripples in instead of popping, capped so a long paste does not
/// lag behind typing.
pub fn mirror_offsets(appended: u32, stagger_ms: u32, cap_ms: u32) -> Vec<u32> {
    let step = if appended > 1 {
        stagger_ms.min(cap_ms / appended.max(1))
    } else {
        stagger_ms
    };
    (0..appended).map(|i| i * step).collect()
}

#[cfg(test)]
mod retained_tests {
    use super::*;
    #[test]
    fn unicode_edits_and_repeated_characters_keep_the_unchanged_suffix() {
        let before = Document::plain("Ae\u{301}👩‍💻B");
        let after = Document::plain("A中e\u{301}👩‍💻B");
        assert_eq!(
            mirror_matches(&before, &after),
            vec![Some(0), None, Some(1), Some(2), Some(3)]
        );
        assert_eq!(
            mirror_matches(&Document::plain("AAAA"), &Document::plain("AAxAA")),
            vec![Some(0), Some(1), None, Some(2), Some(3)]
        );
        assert_eq!(
            mirror_matches(&Document::plain("原文"), &Document::plain("新\n原文")),
            vec![None, Some(0), Some(1)]
        );
    }
    #[test]
    fn wholesale_long_replacement_bounds_diff_memory() {
        assert!(
            mirror_matches(
                &Document::plain(&"a".repeat(2000)),
                &Document::plain(&"b".repeat(2000))
            )
            .iter()
            .all(Option::is_none)
        );
    }

    #[test]
    fn slice_diff_handles_styles_ruby_paragraphs_and_atoms() {
        use nanatype_model::{
            AssetRef, Atom, AtomKind, Inline, Paragraph, RubyGroup, Style, TextRun,
        };
        let prev = Document::from_paragraphs(vec![Paragraph::new(vec![
            Inline::Text(TextRun::plain("Ae\u{301}")),
            Inline::Ruby(RubyGroup {
                base: TextRun::plain("仮名"),
                annotation: "かな".into(),
            }),
            Inline::Atom(Atom {
                kind: AtomKind::Sticker,
                asset: AssetRef::Blob("s1".into()),
                height_em: 1.5,
                alt: "s1".into(),
                effects: Default::default(),
            }),
        ])]);
        let next = Document::from_paragraphs(vec![
            Paragraph::new(vec![
                Inline::Text(TextRun::plain("Ae\u{301}")),
                Inline::Ruby(RubyGroup {
                    base: TextRun::plain("仮名"),
                    annotation: "かな".into(),
                }),
                Inline::Atom(Atom {
                    kind: AtomKind::Sticker,
                    asset: AssetRef::Blob("s1".into()),
                    height_em: 1.5,
                    alt: "s1".into(),
                    effects: Default::default(),
                }),
            ]),
            Paragraph::new(vec![Inline::Text(TextRun::styled(
                "👩‍💻!",
                Style {
                    bold: Some(true),
                    ..Style::default()
                },
            ))]),
        ]);
        let prev_slices = prev.unit_slices();
        let next_slices = next.unit_slices();
        let delta = mirror_delta_slices(&prev_slices, &next_slices);
        assert_eq!(delta.common_prefix, 5);
        assert_eq!(delta.removed, 0);
        assert_eq!(delta.appended, 2);

        // Moving content to a new paragraph breaks mirror_delta (para index differs)
        // while mirror_matches_slices still matches across paragraphs.
        let shifted = Document::plain("新\nAe\u{301}");
        let shifted_slices = shifted.unit_slices();
        assert_eq!(
            mirror_delta_slices(&prev_slices, &shifted_slices).common_prefix,
            0
        );
        assert_eq!(
            mirror_matches_slices(&prev_slices, &shifted_slices),
            vec![None, Some(0), Some(1)]
        );
    }
}
