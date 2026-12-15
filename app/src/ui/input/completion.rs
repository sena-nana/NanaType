//! The `@` / `/` completion list of the rich editor, hung under the token
//! being completed as an IDE does: each row names only the word it fills
//! in, with what it does on the right. The host places it from the editor's
//! layout (`Host::anchor_completion`).
//!
//! The editor keeps focus: its keys choose a row (see
//! `host::completion_key`), and a click fills one in.
use super::*;
use crate::completion::Trigger;
use crate::msg::Complete;
use crate::msg::EditorMsg;
use crate::ui::kit::{gap, icon, popover};
use nana_ui::runtime::view::{Presence, when};
use nana_ui::runtime::{IconGlyph, ListItem, ScrollAxes, ScrollView};
use nana_ui_core::{ElevationRole, RadiusTier};

/// The list's width, maximum viewport height, and a row's height before its first layout, for
/// placing it.
pub const WIDTH: f32 = popover::XL;
pub const MAX_LIST_H: f32 = 240.0;
pub const ROW_ESTIMATE: f32 = 28.0;
/// From the list's edge to a row's label: the frame's padding, the row's,
/// its icon and the gap after it. The list shifts left by it so labels
/// line up under the word they complete.
const LABEL_INSET: f32 = gap::TIGHT + inset::CHIP_X + icon::MD + inset::CHIP_X;

/// A placement of the list in the input window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Anchor {
    /// Left and top, in the window.
    pub at: [f32; 2],
    /// Read from a layout of the current text, with the list's own size:
    /// otherwise it moves once the next frame is laid out.
    pub settled: bool,
}

/// Where the list goes in the input window: its labels under the word it
/// completes, read from the rich editor's last layout; above the line when
/// there is no room below, and kept inside the window. None before the
/// editor is laid out.
pub fn anchor(
    ui: Ui,
    world: &nana_ui::runtime::UiWorld,
    editor: nana_ui::runtime::StableNodeId,
) -> Option<Anchor> {
    let (start, rows) = ui
        .input
        .completion
        .with_untracked(|c| c.as_ref().map(|v| (v.start, v.items.len())))?;
    let (_, layout) = world.text_layout(editor)?;
    // A layout from before the last keystroke ends short of the word.
    let laid_out = layout.lines.last().map_or(0, |l| l.source.end);
    let current = ui.editor_value.with_untracked(|v| v.text().len()) == laid_out;
    let (x, top, height) =
        nana_ui::runtime::internal::rich_editor_caret_box(layout, start.min(laid_out))?;
    // The preview may scale the editor: map its own space onto the window.
    let local = world.layout_box(editor)?;
    let shown = world.presentation_input_bounds(editor)?;
    let scale = if local.width > 0.0 {
        shown.width / local.width
    } else {
        1.0
    };
    let scroll = world
        .scroll_offset(editor)
        .map_or((0.0, 0.0), |s| (s.x, s.y));
    let token_x = shown.x + (x - scroll.0) * scale;
    let line_top = shown.y + (top - scroll.1) * scale;
    let line_bottom = line_top + height * scale;
    // The list's own size once laid out; a row estimate before.
    let measured = ui
        .input
        .completion_node
        .get_untracked()
        .and_then(|n| world.layout_box(n))
        .filter(|b| b.height > 0.0);
    let (win_w, win_h) = (
        ui.input.width.get_untracked(),
        ui.input.height.get_untracked(),
    );
    let max_w = (win_w - 2.0 * gap::TIGHT).max(1.0);
    let (w, h) = measured.map_or(
        (
            WIDTH.min(max_w),
            (rows.min(8) as f32) * ROW_ESTIMATE + ROW_ESTIMATE,
        ),
        |b| (b.width.min(max_w), b.height),
    );
    let left = (token_x - LABEL_INSET)
        .min(win_w - w - gap::TIGHT)
        .max(gap::TIGHT);
    let top = place_vertical(line_top, line_bottom, h, win_h);
    Some(Anchor {
        at: [left, top],
        settled: current && measured.is_some(),
    })
}

/// Choose above/below the editor line according to available vertical space,
/// clamping inside `[gap::TIGHT, win_h - h - gap::TIGHT]`.
fn place_vertical(line_top: f32, line_bottom: f32, h: f32, win_h: f32) -> f32 {
    let below = line_bottom + gap::TIGHT;
    let above = line_top - gap::TIGHT - h;
    let space_below = (win_h - gap::TIGHT - below).max(0.0);
    let space_above = (line_top - 2.0 * gap::TIGHT).max(0.0);
    let preferred = if below + h <= win_h - gap::TIGHT {
        below
    } else if above >= gap::TIGHT || space_above >= space_below {
        above
    } else {
        below
    };
    let max_top = (win_h - h - gap::TIGHT).max(gap::TIGHT);
    preferred.clamp(gap::TIGHT, max_top)
}

pub(super) fn popup(ui: Ui) -> AnyView {
    let shown = move || {
        ui.input.completion_at.get().is_some()
            && ui
                .input
                .completion
                .with(|c| c.as_ref().is_some_and(|v| !v.items.is_empty()))
    };
    let transition = super::super::motion::enter().leave(
        Presence::new(std::time::Duration::from_millis(120))
            .opacity(0.0)
            .scale(0.96)
            .ease(super::super::motion::FADE),
    );
    when(shown, move || {
        let scroll_ref = ui.input.completion_scroll;
        let popup_ref = ui.input.completion_node;
        nana_ui::runtime::view::on_cleanup(move || {
            let _ = scroll_ref.try_set_if_changed(None);
            let _ = popup_ref.try_set_if_changed(None);
        });
        let rows = dynamic(
            move || {
                ui.input.completion.with(|c| {
                    c.as_ref()
                        .map(|v| (v.trigger, Arc::as_ptr(&v.items) as *const () as usize))
                })
            },
            move |key| {
                static COMPLETION_ROWS_TOKEN: std::sync::atomic::AtomicU64 =
                    std::sync::atomic::AtomicU64::new(1);
                let token =
                    COMPLETION_ROWS_TOKEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let nodes = ui.input.completion_row_nodes.get_untracked();
                let Some(view) = ui.input.completion.get_untracked() else {
                    if let Ok(mut guard) = nodes.lock() {
                        *guard = crate::ui::state::CompletionRowNodes {
                            token,
                            items_ptr: 0,
                            nodes: Vec::new(),
                        };
                    }
                    return Vec::new();
                };
                let items_ptr = Arc::as_ptr(&view.items) as *const () as usize;
                let glyph = match key.map(|(t, _)| t) {
                    Some(Trigger::Mention) => ti::AT,
                    _ => ti::SLASH,
                };
                let mut row_nodes = Vec::with_capacity(view.items.len());
                let built: Vec<AnyView> = view
                    .items
                    .iter()
                    .enumerate()
                    .map(|(i, item)| {
                        let nr = nana_ui::runtime::view::node_ref();
                        row_nodes.push(nr);
                        row(ui, view.first + i, item, glyph, nr)
                    })
                    .collect();
                if let Ok(mut guard) = nodes.lock() {
                    *guard = crate::ui::state::CompletionRowNodes {
                        token,
                        items_ptr,
                        nodes: Vec::new(),
                    };
                }
                let mount_nodes = Arc::clone(&nodes);
                nana_ui::runtime::view::on_mount(move |_| {
                    let ids: Vec<Option<nana_ui::runtime::StableNodeId>> =
                        row_nodes.iter().map(|nr| nr.get_untracked()).collect();
                    if let Ok(mut guard) = mount_nodes.lock()
                        && guard.token == token
                    {
                        guard.nodes = ids;
                    }
                });
                nana_ui::runtime::view::on_cleanup(move || {
                    if let Ok(mut guard) = nodes.lock()
                        && guard.token == token
                    {
                        guard.items_ptr = 0;
                        guard.nodes.clear();
                    }
                });
                built
            },
        );
        let list = widget(ScrollView::new(ScrollAxes::Vertical).with_layout(|l| {
            l.width = Some(LengthSpec::Fill);
            l.max_height = Some(LengthSpec::Px(MAX_LIST_H));
            l.min_height = Some(LengthSpec::Px(0.0));
        }))
        .key("input-completion-scroll")
        .node_ref(ui.input.completion_scroll)
        .children(
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::HAIR)
                    .width(LengthSpec::Fill),
            )
            .children(rows),
        );
        let footer = widget(
            Stack::row(0.0)
                .gap_step(gap::step::TIGHT)
                .padding_step(inset::step::CHIP_X, inset::step::CHIP_Y)
                .align(AlignSpec::Center)
                .width(LengthSpec::Fill),
        )
        .children((
            widget(
                Text::new("")
                    .style(crate::ui::kit::Type::Micro.style())
                    .color(SemanticColorRole::Muted),
            )
            .bind(move |t: &mut Text| {
                t.value = ui.input.completion.with(|c| {
                    c.as_ref().map_or_else(String::new, |v| {
                        format!("{} / {}", v.selected + 1, v.items.len())
                    })
                });
            }),
            widget(Stack::spacer()),
            widget(
                Text::new(ui.now_t("completion-hint"))
                    .style(crate::ui::kit::Type::Micro.style())
                    .color(SemanticColorRole::Faint),
            ),
        ));
        widget(
            Stack::column(0.0)
                .surface(SemanticColorRole::Surface)
                .border(SemanticColorRole::Border, super::super::kit::HAIRLINE)
                .radius(RadiusTier::Md)
                .elevation(ElevationRole::Menu)
                .gap_step(gap::step::HAIR)
                .padding_step(inset::step::TIGHT, inset::step::TIGHT)
                .with_layout(|l| {
                    l.position = PositionSpec::Absolute;
                    l.width = Some(LengthSpec::Px(WIDTH));
                }),
        )
        .key("input-completion")
        .node_ref(ui.input.completion_node)
        .bind(move |s: &mut Stack| {
            let [left, top] = ui.input.completion_at.get().unwrap_or_default();
            let max_w = (ui.input.width.get() - 2.0 * gap::TIGHT).max(1.0);
            let l = s.layout_mut();
            l.width = Some(LengthSpec::Px(WIDTH.min(max_w)));
            l.offset_left = Some(LengthSpec::Px(left));
            l.offset_top = Some(LengthSpec::Px(top));
        })
        .children((list, crate::ui::kit::rule(), footer))
    })
    .transition(transition)
    .into_any()
}

fn row(
    ui: Ui,
    i: usize,
    item: &crate::completion::Item,
    glyph: nana_ui::Icon,
    nr: nana_ui::runtime::view::NodeRef,
) -> AnyView {
    let mut row = ListItem::new(item.label.clone()).size(ControlSize::Small);
    row.note = item.note.clone();
    row.detail = item.detail.clone();
    widget(row)
        .node_ref(nr)
        .bind(move |item: &mut ListItem| {
            let selected = ui
                .input
                .completion
                .with(|c| c.as_ref().is_some_and(|v| v.selected == i));
            if item.selected != selected {
                item.selected = selected;
            }
        })
        .leading(widget(
            IconGlyph::new(glyph)
                .size(icon::MD)
                .role(SemanticColorRole::Muted),
        ))
        .on_cx(move |_, _: &Activate, cx| {
            cx.dispatch_program_all(Msg::Editor(EditorMsg::Complete(Complete::Accept(Some(i)))))
        })
        .into_any()
}

#[cfg(test)]
mod tests {
    use super::{gap, place_vertical, popup};
    use crate::completion::{CompletionView, Insert, Item, Trigger};
    use crate::i18n::Locale;
    use crate::ui::Ui;
    use nana_ui::runtime::view::widget;
    use nana_ui::runtime::{DocumentId, RuntimeDocument, Stack};
    use nanatype_settings::Settings;
    use std::sync::Arc;

    fn sample_items(labels: &[&str]) -> Arc<[Item]> {
        labels
            .iter()
            .map(|label| Item {
                label: (*label).into(),
                note: String::new(),
                detail: String::new(),
                insert: Insert::Text((*label).into()),
            })
            .collect::<Vec<_>>()
            .into()
    }

    fn completion_view(
        trigger: Trigger,
        items: Arc<[Item]>,
        selected: usize,
    ) -> Arc<CompletionView> {
        Arc::new(CompletionView {
            trigger,
            start: 0,
            first: 0,
            items,
            selected,
            chosen: false,
        })
    }

    #[test]
    fn vertical_placement_prefers_fit_then_larger_side_clamped() {
        // Fits comfortably below the editor line.
        assert_eq!(
            place_vertical(80.0, 100.0, 120.0, 560.0),
            100.0 + gap::TIGHT
        );

        // Near bottom of window: flips above the editor line.
        assert_eq!(
            place_vertical(460.0, 480.0, 200.0, 560.0),
            460.0 - gap::TIGHT - 200.0
        );

        // Tight window where neither side fits a tall list completely:
        // picks the side with more space (above) and clamps inside [gap::TIGHT, max_top].
        let tight = place_vertical(260.0, 290.0, 320.0, 400.0);
        assert_eq!(tight, gap::TIGHT);

        // Tight window near the top where below has more space: clamps to bottom edge.
        let top_heavy = place_vertical(60.0, 90.0, 320.0, 380.0);
        assert_eq!(top_heavy, 380.0 - 320.0 - gap::TIGHT);
    }

    #[test]
    fn popup_clears_and_repopulates_row_nodes_across_close_reopen_and_switch() {
        let skin = nanatype_theme::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"))
            .load(nanatype_theme::DEFAULT_SKIN)
            .unwrap()
            .skin;
        let ui = Ui::new(Arc::new(Settings::default()), skin, Locale::ZhCn);

        let id = DocumentId::new(1).unwrap();
        let mut doc = RuntimeDocument::new(id);
        doc.context_mut()
            .set_theme_tokens(crate::ui::kit::theme::compile(false))
            .unwrap();
        doc.context_mut()
            .mount_view_root(id, move || widget(Stack::column(0.0)).children(popup(ui)))
            .unwrap();

        let items1 = sample_items(&["alpha", "beta"]);
        let ptr1 = Arc::as_ptr(&items1) as *const () as usize;
        ui.input.completion.set(Some(completion_view(
            Trigger::Command,
            Arc::clone(&items1),
            0,
        )));
        ui.input.completion_at.set(Some([10.0, 20.0]));
        doc.context_mut().flush_reactive().unwrap();

        assert!(ui.input.completion_node.get_untracked().is_some());
        assert!(ui.input.completion_scroll.get_untracked().is_some());
        ui.input.completion_row_nodes.with_untracked(|nodes| {
            let guard = nodes.lock().unwrap();
            assert_eq!(guard.items_ptr, ptr1);
            assert_eq!(guard.nodes.len(), 2);
            for entry in &guard.nodes {
                let row_id = entry.expect("mounted completion row must have a StableNodeId");
                assert!(doc.context().world().contains(row_id));
            }
        });

        // Closing the popup clears both the popup/scroll NodeRefs and row node IDs on cleanup.
        ui.input.completion.set(None);
        ui.input.completion_at.set(None);
        doc.context_mut().flush_reactive().unwrap();

        assert_eq!(ui.input.completion_node.get_untracked(), None);
        assert_eq!(ui.input.completion_scroll.get_untracked(), None);
        ui.input.completion_row_nodes.with_untracked(|nodes| {
            let guard = nodes.lock().unwrap();
            assert_eq!(guard.items_ptr, 0);
            assert!(guard.nodes.is_empty());
        });

        // Reopening with a new items Arc before flushing must not panic or match stale rows.
        let items2 = sample_items(&["gamma", "delta", "epsilon"]);
        let ptr2 = Arc::as_ptr(&items2) as *const () as usize;
        ui.input.completion.set(Some(completion_view(
            Trigger::Mention,
            Arc::clone(&items2),
            1,
        )));
        ui.input.completion_at.set(Some([12.0, 24.0]));
        let pre_flush_lookup = ui.input.completion_row_nodes.with_untracked(|nodes| {
            let guard = nodes.lock().unwrap();
            (guard.items_ptr == ptr2)
                .then(|| guard.nodes.get(1).copied().flatten())
                .flatten()
        });
        assert_eq!(pre_flush_lookup, None);

        doc.context_mut().flush_reactive().unwrap();
        assert!(ui.input.completion_node.get_untracked().is_some());
        assert!(ui.input.completion_scroll.get_untracked().is_some());
        ui.input.completion_row_nodes.with_untracked(|nodes| {
            let guard = nodes.lock().unwrap();
            assert_eq!(guard.items_ptr, ptr2);
            assert_eq!(guard.nodes.len(), 3);
            for entry in &guard.nodes {
                let row_id = entry.expect("reopened completion row must have a StableNodeId");
                assert!(doc.context().world().contains(row_id));
            }
        });

        // Switching items while still open replaces the dynamic branch cleanly.
        let items3 = sample_items(&["zeta"]);
        let ptr3 = Arc::as_ptr(&items3) as *const () as usize;
        ui.input.completion.set(Some(completion_view(
            Trigger::Mention,
            Arc::clone(&items3),
            0,
        )));
        doc.context_mut().flush_reactive().unwrap();

        ui.input.completion_row_nodes.with_untracked(|nodes| {
            let guard = nodes.lock().unwrap();
            assert_eq!(guard.items_ptr, ptr3);
            assert_eq!(guard.nodes.len(), 1);
            let row_id = guard.nodes[0].expect("switched completion row must have a StableNodeId");
            assert!(doc.context().world().contains(row_id));
        });
    }
}
