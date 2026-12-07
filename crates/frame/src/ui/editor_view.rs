//! The draft inside the dialogue box: the rich editor, drawn in the skin's
//! text style. The input window wires its events to the session; the skin
//! preview shows it inert.

use std::sync::Arc;

use nana_ui::runtime::view::{AnyView, EntityRef, IntoView, entity_ref, widget};
use nana_ui::runtime::{RichTextEditor, RichTextEditorEvent, Stack, Text};
use nana_ui_core::{LengthSpec, OverflowSpec, PointerEventsSpec, PositionSpec, SemanticColorRole};
use nanatype_i18n::{Arg, Locale};
use nanatype_model::{Marker, VtsAction};

use super::dialogue::Base;
use super::{I18N, Stage, kit};

/// Text size of the plain (non-preview) editor: a chat box, not the stream.
pub const PLAIN_TEXT_SIZE: f32 = kit::Type::Chat.size();
/// Chrome line-height multiplier for the plain IM composer editor.
const PLAIN_LINE_HEIGHT: f32 = 1.45;
/// Minimum logical height of the plain IM composer editor (starts single-line).
pub const IM_EDITOR_MIN_H: f32 = 44.0;
/// Maximum logical height of the plain IM composer editor before scrolling internally.
pub const IM_EDITOR_MAX_H: f32 = 120.0;

/// The editor's base text. Plain mode (`skin_styled = false`) keeps the rich
/// document's skin-relative sizes and font roles intact and changes only
/// inherited presentation, never stored spans.
fn editor_base(ui: Stage, skin_styled: bool) -> Base {
    let mut base = Base::editor(&ui.skin.get());
    base.sticker_scale = ui.settings.with(|s| s.assets.sticker_scale);
    if !skin_styled {
        base.size = PLAIN_TEXT_SIZE;
        base.line_height = PLAIN_LINE_HEIGHT;
        base.shadow = None;
        base.stroke = None;
        base.weight = kit::Type::Chat.weight();
        base.letter_spacing = 0.0;
        base.align = nanatype_theme::TextAlign::Start;
        base.family = Some(crate::skin_theme::NANA_UI_FAMILIES[0].into());
    }
    base
}

/// What the user did in the draft, for the product to turn into a message.
#[derive(Debug, Clone)]
pub enum EditorEvent {
    /// A context menu was asked for over the rich editor.
    Context {
        x: f32,
        y: f32,
        keyboard: bool,
    },
    Changed(nana_ui_core::RichText),
    /// The rich editor's selection moved (byte offsets).
    Selection(std::ops::Range<usize>),
    Paste,
}

pub fn marker_label(m: &Marker, locale: Locale) -> String {
    let t = |k: &str| I18N.t_in(locale, k);
    let tr = |k: &str, name: &str, v: Arg<'_>| I18N.tr_in(locale, k, &[(name, v)]);
    match m {
        Marker::Wait { ms } => tr("marker-wait", "ms", (*ms).into()),
        Marker::Pause { auto_ms: None } => t("marker-pause"),
        Marker::Pause { auto_ms: Some(ms) } => tr("marker-pause-auto", "ms", (*ms).into()),
        Marker::Page => t("marker-page"),
        Marker::Sound { sound, .. } => tr("marker-sound", "name", sound.as_str().into()),
        Marker::Expression { name, .. } => tr("marker-expression", "name", name.as_str().into()),
        Marker::Portrait { variant } => tr("marker-portrait", "name", variant.as_str().into()),
        Marker::ScreenShake { .. } => t("marker-shake"),
        Marker::Vts(action) => {
            let name = match action {
                VtsAction::Hotkey { hotkey } => hotkey,
                VtsAction::Expression { file, .. } => file,
                VtsAction::Param { name, .. } => name,
            };
            tr("marker-vts", "name", name.as_str().into())
        }
    }
}

/// The input editor as a still sample for a skin preview: it takes neither
/// focus nor input, so it can never edit or send a draft.
pub fn preview_editor(ui: Stage) -> AnyView {
    editor_area(ui, entity_ref(), true, true, |_| None::<()>)
}

/// The draft inside the dialogue box or IM composer: the rich editor. `inert`
/// makes it read-only; `skin_styled` preserves the skin's typography and fills
/// available height (for Settings skin previews), whereas plain IM mode
/// auto-grows between [`IM_EDITOR_MIN_H`] and [`IM_EDITOR_MAX_H`].
pub fn editor_area<M: Send + 'static>(
    ui: Stage,
    editor: EntityRef<RichTextEditor>,
    inert: bool,
    skin_styled: bool,
    send: impl Fn(EditorEvent) -> Option<M> + Clone + Send + Sync + 'static,
) -> AnyView {
    editor_area_responsive(ui, editor, inert, skin_styled, move || skin_styled, send)
}

/// Variant of [`editor_area`] whose height can dynamically toggle between
/// auto-growing (`IM_EDITOR_MIN_H..=IM_EDITOR_MAX_H`) and filling available
/// vertical space when `fill_height()` returns `true`.
pub fn editor_area_responsive<M: Send + 'static>(
    ui: Stage,
    editor: EntityRef<RichTextEditor>,
    inert: bool,
    skin_styled: bool,
    fill_height: impl Fn() -> bool + Clone + Send + Sync + 'static,
    send: impl Fn(EditorEvent) -> Option<M> + Clone + Send + Sync + 'static,
) -> AnyView {
    let text_base = move || editor_base(ui, skin_styled);
    let style_fill = fill_height.clone();
    let style = move || {
        let mut st = text_base().node_style();
        if !skin_styled {
            st.foreground = Some(SemanticColorRole::Text);
        }
        let l = Arc::make_mut(&mut st.layout);
        if !skin_styled {
            l.paint_colors.color = None;
        }
        l.width = Some(LengthSpec::Fill);
        l.min_width = Some(LengthSpec::Px(0.0));
        if skin_styled {
            l.flex_grow = Some(1.0);
            // Held to the text area, so a long draft scrolls inside the editor
            // (which keeps the caret in view) instead of running off the box.
            l.flex_shrink = Some(1.0);
            l.min_height = Some(LengthSpec::Px(0.0));
        } else if style_fill() {
            l.height = Some(LengthSpec::Px(0.0));
            l.flex_grow = Some(1.0);
            l.flex_shrink = Some(1.0);
            l.min_height = Some(LengthSpec::Px(IM_EDITOR_MIN_H));
            l.max_height = None;
        } else {
            l.height = None;
            l.flex_grow = Some(0.0);
            l.flex_shrink = Some(0.0);
            l.min_height = Some(LengthSpec::Px(IM_EDITOR_MIN_H));
            l.max_height = Some(LengthSpec::Px(IM_EDITOR_MAX_H));
        }
        l.overflow_x = OverflowSpec::Hidden;
        l.overflow_y = OverflowSpec::Hidden;
        l.cursor = Some(nana_ui_core::CursorSpec::Text);
        st
    };
    // The placeholder is chrome, not a line: the theme's muted ink with none
    // of the skin's outline or shadow, so it cannot pass for typed text.
    let placeholder_style = move || {
        let mut base = text_base();
        base.shadow = None;
        base.stroke = None;
        let mut st = base.node_style();
        let l = Arc::make_mut(&mut st.layout);
        l.position = PositionSpec::Absolute;
        l.offset_left = Some(LengthSpec::Px(0.0));
        l.offset_right = Some(LengthSpec::Px(0.0));
        l.offset_top = Some(LengthSpec::Px(0.0));
        l.offset_bottom = Some(LengthSpec::Px(0.0));
        l.overflow_y = OverflowSpec::Hidden;
        l.paint_colors.color = None;
        l.pointer_events = Some(PointerEventsSpec::None);
        st.foreground = Some(SemanticColorRole::Muted);
        st
    };
    let apply_box_layout = move |l: &mut nana_ui_core::LayoutStyle, fill: bool| {
        l.position = PositionSpec::Relative;
        if skin_styled {
            l.flex_grow = Some(1.0);
            l.min_height = Some(LengthSpec::Px(0.0));
        } else if fill {
            l.height = Some(LengthSpec::Px(0.0));
            l.flex_grow = Some(1.0);
            l.flex_shrink = Some(1.0);
            l.min_height = Some(LengthSpec::Px(IM_EDITOR_MIN_H));
            l.max_height = None;
        } else {
            l.height = None;
            l.flex_grow = Some(0.0);
            l.flex_shrink = Some(0.0);
            l.min_height = Some(LengthSpec::Px(IM_EDITOR_MIN_H));
            l.max_height = Some(LengthSpec::Px(IM_EDITOR_MAX_H));
        }
    };
    let root_fill = fill_height.clone();
    let root = if skin_styled {
        Stack::fill_column(0.0).with_layout(move |l| apply_box_layout(l, true))
    } else {
        let initial_fill = fill_height();
        Stack::column(0.0)
            .width(LengthSpec::Fill)
            .with_layout(move |l| apply_box_layout(l, initial_fill))
    };
    widget(root)
        .bind(move |s: &mut Stack| {
            if !skin_styled {
                let fill = root_fill();
                let mut next = s.node_style();
                apply_box_layout(Arc::make_mut(&mut next.layout), fill);
                if s.node_style() != next {
                    *s.layout_mut() = Arc::unwrap_or_clone(next.layout);
                }
            }
        })
        .children((
            widget(RichTextEditor::new(ui.editor_value.get_untracked()).disabled(inert))
                .entity_ref(editor)
                // It draws no label: assistive technology hears what it is
                // for, then the hint the empty draft shows.
                .bind(move |e: &mut RichTextEditor| {
                    let locale = ui.locale.get();
                    let name: Arc<str> = I18N.t_in(locale, "editor-label").into();
                    let hint: Arc<str> = I18N.t_in(locale, "editor-placeholder").into();
                    if e.accessible_name.as_ref() != Some(&name) {
                        e.accessible_name = Some(name);
                        e.accessible_description = Some(hint);
                    }
                })
                .on_cx({
                    let send = send.clone();
                    move |_, e: &nana_ui::runtime::SecondaryPress, cx| {
                        if let Some(m) = send(EditorEvent::Context {
                            x: e.x,
                            y: e.y,
                            keyboard: e.keyboard,
                        }) {
                            cx.dispatch_program_all(m);
                        }
                    }
                })
                .bind(move |e: &mut RichTextEditor| {
                    // Rehydrate image objects in place. NanaUI preserves this
                    // editor's selection and undo stack when its value updates.
                    let urls = ui.asset_urls.get();
                    let look = editor_base(ui, skin_styled).look();
                    let value = super::rich::to_rich(
                        &ui.draft.get(),
                        &super::rich::Env {
                            look: &look,
                            urls: &urls,
                            editor: true,
                            locale: ui.locale.get(),
                        },
                    );
                    if e.value != value {
                        if e.value.text() != value.text() {
                            // Binding directly to `value` bypasses NanaUI's
                            // reconciliation: a cleared draft would retain an
                            // out-of-bounds caret and crash the next @ insertion.
                            let mut next = e.clone();
                            next.value = value;
                            nana_ui::runtime::ComponentView::reconcile(e, next);
                        } else {
                            // Image/style-only updates preserve IME preedit,
                            // typing attributes, selection and undo history.
                            e.value = value;
                        }
                    }
                    let st = style();
                    if e.style != st {
                        e.style = st;
                    }
                })
                .on_cx({
                    let send = send.clone();
                    move |_, e: &RichTextEditorEvent, cx| {
                        let event = match e {
                            RichTextEditorEvent::Changed(rich)
                                if !ui.editor_transaction.get_untracked() =>
                            {
                                EditorEvent::Changed(rich.clone())
                            }
                            RichTextEditorEvent::SelectionChanged { selection, attrs } => {
                                if ui.sel_attrs.with_untracked(|a| a != attrs) {
                                    ui.sel_attrs.set(attrs.clone());
                                }
                                EditorEvent::Selection(selection.clone())
                            }
                            RichTextEditorEvent::PasteRequested => EditorEvent::Paste,
                            _ => return,
                        };
                        if let Some(m) = send(event) {
                            cx.dispatch_program_all(m);
                        }
                    }
                }),
            widget(Text::new(ui.now_t("editor-placeholder")))
                .bind(move |t: &mut Text| {
                    let st = placeholder_style();
                    if t.style != st {
                        t.style = st;
                    }
                    let value = I18N.t_in(ui.locale.get(), "editor-placeholder");
                    if t.value != value {
                        t.value = value;
                    }
                })
                // IME preedit does not enter the draft until committed. Hide
                // the empty hint while composing so it cannot overlap preedit.
                // Markers and whitespace show in the editor though the line is
                // blank, so the hint waits for a truly empty draft.
                .key("input-empty-hint")
                .visible(move || !ui.composing.get() && ui.draft.with(|d| d.is_empty())),
        ))
        .into_any()
}
