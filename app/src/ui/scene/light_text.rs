//! `<Text light>`: a template text drawn the way the dialogue's line is, in a
//! skin that has a text light. When its value changes, the characters that
//! differ gather out of light while the old ones scatter into it; a `v-if` on
//! the text plays the same two ways instead of cutting.
use nana_ui::runtime::view::node_ref;
use nana_ui_core::{PaintColor, RichPaintStyle, RichSpanStyle};
use nanatype_model::{Entrance, EntranceKind};
use nanatype_template::TextAlign;
use unicode_segmentation::UnicodeSegmentation;

use super::super::super::text_effects::{TextSchedule, light};
use super::*;

/// Between two characters of one change, and the most a whole change waits.
const STAGGER_MS: u64 = 45;
const STAGGER_TOTAL_MS: u64 = 600;
/// How long old characters take when the skin's line has no exit of its own.
const SCATTER_MS: u16 = 700;

/// Size of a currency sign beside figures in the skin's latin face.
const SIGN_EM: f32 = 0.5;

/// What the text shows; hidden text keeps its last value, and its place.
#[derive(Clone, PartialEq, Default)]
struct Shown {
    text: String,
    visible: bool,
}

/// Per character of `now`, when it is revealed: `Some(0)` stays as it was.
/// Characters are matched by position when the length holds (a clock), and
/// only over the common beginning when it does not.
fn arrivals(was: &Shown, now: &Shown, at: u64) -> Vec<Option<u64>> {
    if !now.visible {
        return vec![None; now.text.graphemes(true).count()];
    }
    let old: Vec<&str> = if was.visible {
        was.text.graphemes(true).collect()
    } else {
        Vec::new()
    };
    let new: Vec<&str> = now.text.graphemes(true).collect();
    let same = kept(&old, &new);
    let changed = same.iter().filter(|kept| !**kept).count() as u64;
    let step = STAGGER_MS.min(STAGGER_TOTAL_MS / changed.max(1));
    let mut turn = 0;
    same.into_iter()
        .map(|kept| {
            if kept {
                return Some(0);
            }
            turn += 1;
            Some(at + (turn - 1) * step)
        })
        .collect()
}

/// Per character of `was`, whether it scatters.
fn departures(was: &Shown, now: &Shown) -> Vec<bool> {
    let old: Vec<&str> = was.text.graphemes(true).collect();
    if !was.visible {
        return vec![false; old.len()];
    }
    let new: Vec<&str> = if now.visible {
        now.text.graphemes(true).collect()
    } else {
        Vec::new()
    };
    let mut stays = kept(&old, &new);
    stays.resize(old.len(), false);
    stays.into_iter().map(|stays| !stays).collect()
}

/// Per character of `new`, whether `old` already shows it in the same place.
fn kept(old: &[&str], new: &[&str]) -> Vec<bool> {
    let mut run = true;
    new.iter()
        .enumerate()
        .map(|(i, ch)| {
            let same = old.get(i) == Some(ch);
            run &= same;
            if old.len() == new.len() { same } else { run }
        })
        .collect()
}

/// The same glyphs in the same places, painting nothing.
fn unpainted(mut rich: RichText) -> RichText {
    let clear = PaintColor::srgb([0.; 4]);
    let spans: Vec<_> = rich
        .spans()
        .iter()
        .map(|(range, style)| {
            let mut style = style.clone();
            style.paint = RichPaintStyle {
                color: Some(clear),
                shadows: Some(Arc::from([])),
                ..Default::default()
            };
            (range.clone(), style)
        })
        .collect();
    rich.set_span(0..rich.text().len(), RichSpanStyle::new().color(clear));
    for (range, style) in spans {
        rich.set_span(range, style);
    }
    rich
}

/// `None` when the skin has no text light: the text is then an ordinary one.
pub(super) fn render(node: &TemplateNode, ctx: &RenderCtx) -> Option<AnyView> {
    let reveal = &ctx.input.skin.dialogue.reveal;
    let spec = reveal
        .light
        .clone()
        .filter(|l| l.intensity > 0.0 && l.color.a > 0)?;
    let TemplateNodeKind::Text {
        text,
        role,
        color,
        size,
        align,
        max_lines,
        ellipsis,
        ..
    } = &node.kind
    else {
        return None;
    };
    let entrance = Entrance {
        kind: EntranceKind::Fade,
        ms: reveal.entrance.ms.max(1),
    };
    let scatter = reveal.exit.as_ref().map_or(SCATTER_MS, |e| e.ms.max(1));
    let style_spec = ctx
        .design_system
        .resolve_text_style(role)
        .cloned()
        .unwrap_or_default();
    let color = color.map(|color| colored_text(color, &ctx.design_system));
    let needs_accent = color == Some(ThemeColor::DynamicCoverAccent)
        || (color.is_none() && text_style_uses_dynamic_accent(&style_spec));
    let layout = node.layout.clone();
    // A box that fills its row aligns the text inside itself; any other is as
    // wide as the text.
    let fills = layout.width.is_some() || layout.flex_grow.is_some();
    let display = role.as_str() == "heading";
    let (size, align, max_lines, ellipsis) = (*size, *align, *max_lines, *ellipsis);
    let ends = align.or(style_spec.align) == Some(TextAlign::End);

    let (tmpl, when) = (text.clone(), node.when.clone());
    let ctx_key = ctx.clone();
    let locale = ctx.chrome.locale;
    let key = move || {
        let (text, visible, accent) = ctx_key.eval_now(|eval| {
            (
                eval_text_template(&tmpl, eval),
                when.as_ref().is_none_or(|cond| eval_condition(cond, eval)),
                needs_accent
                    .then(|| eval.media.get().cover_accent)
                    .flatten(),
            )
        });
        let still = ctx_key.chrome.reduced_motion.get() || !ctx_key.materials_enabled;
        (Shown { text, visible }, accent, still, locale.get())
    };

    let last: Mutex<Option<Shown>> = Mutex::new(None);
    // A window opens on settled text; what turns up later gathers.
    let opened = Mutex::new(false);
    let ctx_build = ctx.clone();
    let build = move |(next, accent, still, locale): &(Shown, Option<Rgba8>, bool, _)| {
        let mut last = last.lock().unwrap_or_else(|e| e.into_inner());
        let first =
            !std::mem::replace(&mut *opened.lock().unwrap_or_else(|e| e.into_inner()), true);
        // Never shown yet: like an unmet `v-if`, it takes no room.
        if last.is_none() && !next.visible {
            return Vec::new();
        }
        // Text that goes away keeps what it said, so nothing around it moves.
        let now = match &*last {
            Some(was) if !next.visible => Shown {
                text: was.text.clone(),
                visible: false,
            },
            _ => next.clone(),
        };
        let was = last.replace(now.clone()).unwrap_or_else(|| Shown {
            text: now.text.clone(),
            visible: first,
        });
        drop(last);

        let skin = &ctx_build.input.skin;
        let mut style = NodeStyle::default();
        let l = Arc::make_mut(&mut style.layout);
        l.min_width = Some(LengthSpec::Px(0.0));
        apply_text_style(
            l,
            skin,
            &ctx_build.design_system,
            &style_spec,
            *accent,
            color,
            size,
            align,
            ctx_build.materials_enabled,
        );
        l.width = Some(if fills {
            LengthSpec::Fill
        } else {
            LengthSpec::Shrink
        });
        match max_lines {
            Some(1) => l.white_space = WhiteSpaceSpec::Nowrap,
            Some(n) => l.text_ext.line_clamp = Some(u16::from(n)),
            None => {}
        }
        if ellipsis {
            l.overflow_x = OverflowSpec::Hidden;
            l.text_overflow_ellipsis = true;
        }
        let look = Look {
            size: size.unwrap_or(style_spec.size),
            color: nanatype_skin::resolve_color_with_skin(
                &ctx_build.design_system,
                color.unwrap_or(style_spec.color),
                *accent,
                Some(skin),
            ),
            weight: skin.fonts.role(style_spec.font).weight,
            line_height: style_spec.line_height,
            sticker_scale: 1.0,
            body: skin.fonts.body.families.first().cloned(),
            name: skin.fonts.name.families.first().cloned(),
            accent: skin.fonts.accent.families.first().cloned(),
            // The line's own hand is for display sizes; captions stay plain.
            latin: skin
                .fonts
                .latin
                .as_ref()
                .filter(|_| display)
                .and_then(|f| f.families.first().map(|fam| (fam.clone(), f.weight))),
            mention: MentionLook::from_skin(skin),
            ink: None,
        };
        let env = Env {
            look: &look,
            urls: &ctx_build.input.urls,
            editor: false,
            locale: *locale,
        };
        let rich = |text: &str| {
            let (mut rich, palette) = to_rich_with_palette(&Document::plain(text), &env);
            // Currency signs come from the text face, which stands far taller
            // than the figures of a script hand.
            if look.latin.is_some() {
                for (at, sign) in text.match_indices(['¥', '￥', '€', '£']) {
                    let small = RichSpanStyle::new().size_em(SIGN_EM);
                    rich.apply_span(at..at + sign.len(), &small);
                }
            }
            (rich, palette)
        };

        let frame = crate::clock::frame_ms().max(1);
        let moves = !still && was != now;
        let at_ms = if moves {
            arrivals(&was, &now, frame)
        } else {
            vec![now.visible.then_some(0); now.text.graphemes(true).count()]
        };
        let (value, palette) = rich(&now.text);
        let node = node_ref();
        let current = widget(
            RichTextView::new(value)
                .decorative()
                .style(style.clone())
                .presentation_chains(
                    palette.chains(&skin.effects, *still),
                    Some(
                        RevealPlan {
                            at_ms: at_ms.clone(),
                            intro: entrance,
                        }
                        .schedule(std::time::Duration::ZERO, frame, *still),
                    ),
                ),
        )
        .node_ref(node);
        let light_layer = |node, value: &str, at_ms: &[Option<u64>], exit| {
            light::component_layer(
                ctx_build.input.stage,
                node,
                spec.clone(),
                TextSchedule {
                    at_ms,
                    value,
                    exit,
                    preview: false,
                },
                entrance.ms,
            )
        };
        let gathering = (moves && at_ms.iter().any(|at| at.is_some_and(|t| t > 0)))
            .then(|| light_layer(node, &now.text, &at_ms, None));
        let leaving = departures(&was, &now);
        let scattering = (moves && leaving.contains(&true)).then(|| {
            let old = node_ref();
            let mut style = style.clone();
            let l = Arc::make_mut(&mut style.layout);
            l.position = PositionSpec::Absolute;
            l.offset_top = Some(LengthSpec::Px(0.));
            if ends && !fills {
                l.offset_right = Some(LengthSpec::Px(0.));
            } else {
                l.offset_left = Some(LengthSpec::Px(0.));
            }
            l.pointer_events = Some(PointerEventsSpec::None);
            l.paint_colors.color = Some(PaintColor::srgb([0.; 4]));
            l.paint.text_material = None;
            l.paint.text_stroke = None;
            l.paint.text_shadows.clear();
            let ghost = widget(
                RichTextView::new(unpainted(rich(&was.text).0))
                    .decorative()
                    .style(style),
            )
            .node_ref(old);
            let at_ms: Vec<_> = leaving.iter().map(|go| go.then_some(0)).collect();
            (
                ghost,
                light_layer(old, &was.text, &at_ms, Some((frame, scatter))),
            )
        });
        let mut parts: Vec<AnyView> = vec![current.into_any()];
        parts.extend(gathering);
        if let Some((ghost, layer)) = scattering {
            parts.push(ghost.into_any());
            parts.push(layer);
        }
        parts
    };

    let mut boxed = widget(Stack::column(0.).with_layout(|l| {
        l.position = PositionSpec::Relative;
        l.min_width = Some(LengthSpec::Px(0.));
        // As wide as its text, like a plain one, until the template says more.
        l.width = Some(LengthSpec::Shrink);
        apply_node_layout(l, &layout);
        // The offsets of the layers inside need a positioned box.
        if l.position != PositionSpec::Absolute {
            l.position = PositionSpec::Relative;
        }
    }));
    if let Some(key) = ctx.scoped_key(node.id.as_ref()) {
        boxed = boxed.key(key);
    }
    Some(boxed.children(dynamic(key, build)).into_any())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(text: &str, visible: bool) -> Shown {
        Shown {
            text: text.into(),
            visible,
        }
    }

    #[test]
    fn only_the_characters_that_change_move() {
        let (was, now) = (shown("21:09", true), shown("21:10", true));
        assert_eq!(
            arrivals(&was, &now, 1000),
            [Some(0), Some(0), Some(0), Some(1000), Some(1045)]
        );
        assert_eq!(departures(&was, &now), [false, false, false, true, true]);
    }

    #[test]
    fn a_change_of_length_keeps_the_common_beginning() {
        let (was, now) = (shown("¥99", true), shown("¥129", true));
        assert_eq!(
            arrivals(&was, &now, 7),
            [Some(0), Some(7), Some(52), Some(97)]
        );
        assert_eq!(departures(&was, &now), [false, true, true]);
        assert_eq!(
            departures(&shown("abc", true), &shown("ab", true)),
            [false, false, true]
        );
    }

    #[test]
    fn a_condition_gathers_and_scatters_the_whole_text() {
        let (off, on) = (shown("月见", false), shown("月见", true));
        assert_eq!(arrivals(&off, &on, 5), [Some(5), Some(50)]);
        assert_eq!(departures(&off, &on), [false, false]);
        assert_eq!(arrivals(&on, &off, 5), [None, None]);
        assert_eq!(departures(&on, &off), [true, true]);
    }

    #[test]
    fn long_text_never_waits_longer_than_the_cap() {
        let long = "光".repeat(200);
        let last = arrivals(&shown("", true), &shown(&long, true), 0).pop();
        assert!(last.flatten().unwrap() <= STAGGER_TOTAL_MS);
    }
}
