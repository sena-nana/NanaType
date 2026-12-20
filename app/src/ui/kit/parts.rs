//! Small parts every window shares: tags, badges, status dots, callouts,
//! empty states, text fields and the
//! transparency checker.

use std::sync::Arc;

use nana_ui::ButtonKind;
use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{
    AnyView, El, IntoView, SearchInput, Signal, entity_ref, focus_first_in, node_ref, on_mount,
    signal, when, widget,
};
use nana_ui::runtime::{
    Activate, Button, ColorField, EmptyState, Icon, IconButton, IconGlyph, NodeStyle, NumberInput,
    RangeField, RangeResetSide, SemanticPaint, Stack, StatusBadge, Switch, Text, TextArea,
    TextInput, ToggleChanged,
};
use nana_ui_core::ControlSize;
use nana_ui_core::{
    AlignSpec, JustifySpec, LengthSpec, RadiusTier, SemanticColorMix, SemanticColorRole,
};
use nana_ui_platform::KeyState;
use nanatype_model::Rgba8;
use std::sync::Mutex;

use super::layout::card_frame;
use super::tokens::{DOT, Tone, Type, field, gap, inset};
use crate::msg::Msg;
use crate::ui::Ui;

/// Let text break anywhere and keep its line breaks, so a long path, key or
/// log line never widens its column.
pub fn wrap_anywhere(style: &mut NodeStyle) {
    let layout = Arc::make_mut(&mut style.layout);
    layout.text_ext.overflow_wrap = Some(nana_ui_core::OverflowWrapSpec::Anywhere);
    layout.white_space = nana_ui_core::WhiteSpaceSpec::PreWrap;
}

/// A quiet tag: a subtle chip with a soft hairline at the control radius,
/// its text small. For a marker, a capability, a sender name. (NanaUI's
/// `Chip` is a focusable button with a hover state, a full-round pill and
/// body-colour text, so a label that does nothing stays this frame.)
pub fn tag(text: impl Into<String>) -> AnyView {
    tag_styled(Type::Small.text(text).color(SemanticColorRole::Muted))
}

/// [`tag`] in the mono face, for a literal value (an address, a code).
pub fn mono_tag(text: impl Into<String>) -> AnyView {
    tag_styled(
        Text::new(text.into())
            .style(Type::Small.mono())
            .color(SemanticColorRole::Muted),
    )
}

fn tag_styled(text: Text) -> AnyView {
    widget(tag_frame()).children(widget(text)).into_any()
}

/// A tag's frame (NanaUI's), for a tag whose content is bound in place.
pub fn tag_frame() -> Stack {
    nana_ui::runtime::view::tag_frame()
}

/// [`tag_frame`] that ends in an icon button (a sender name and its copy
/// button). The button's square already holds its glyph off the edge, so
/// its side keeps only the tag's vertical inset, the same on its top, end
/// and bottom; the chip inset there doubled the gap after the glyph.
pub fn tag_action_frame() -> Stack {
    let frame = tag_frame();
    let mut style = frame.node_style();
    // The inset step would rewrite all four edges when it resolves.
    style.set_padding_step(None);
    frame.style(style).with_layout(|l| {
        l.padding = None;
        l.padding_left = Some(LengthSpec::Px(inset::CHIP_X));
        l.padding_right = Some(LengthSpec::Px(inset::CHIP_Y));
        l.padding_top = Some(LengthSpec::Px(inset::CHIP_Y));
        l.padding_bottom = Some(LengthSpec::Px(inset::CHIP_Y));
    })
}

/// `stack` with a corner `radius` px that comes from content, not chrome (a
/// skin's history avatar). Chrome names a [`RadiusTier`]; a round frame is
/// [`RadiusTier::Full`].
pub fn corner(stack: Stack, radius: f32) -> Stack {
    stack.radius_px(radius)
}

/// The app's status mark (connected, sealed, queued): NanaUI's status
/// badge, a dot and a label on a 12% wash of `tone`. Settings rows bind a
/// [`StatusBadge`] in place for a live status; this is the fixed one.
pub fn badge(text: impl Into<String>, tone: Tone) -> AnyView {
    // In a row of its own, so a column (a switching block's branch) does
    // not stretch it across its width.
    widget(
        Stack::row(0.0)
            .align(AlignSpec::Center)
            .with_layout(|l| l.flex_shrink = Some(0.0)),
    )
    .children(widget(
        StatusBadge::new(text.into(), tone.status()).compact(true),
    ))
    .into_any()
}

/// A status dot in `tone`'s colour.
pub fn status_dot(tone: Tone) -> AnyView {
    widget(dot_frame().surface(tone.role())).into_any()
}

/// A dot's frame, for a dot whose colour is bound in place.
pub fn dot_frame() -> Stack {
    Stack::row(0.0)
        .width(LengthSpec::Px(DOT))
        .height(LengthSpec::Px(DOT))
        .radius(RadiusTier::Full)
        .with_layout(|l| l.flex_shrink = Some(0.0))
}

/// A one-line note in a tinted box: what went wrong, what to know.
pub fn callout(tone: Tone, text: impl Into<String>) -> AnyView {
    let glyph = match tone {
        Tone::Danger => ti::ALERT_CIRCLE,
        Tone::Warning => ti::ALERT_TRIANGLE,
        Tone::Success => ti::CIRCLE_CHECK,
        _ => ti::INFO_CIRCLE,
    };
    nana_ui::runtime::view::callout(glyph, tone.status(), text.into()).into_any()
}

/// An icon on a tinted circle: a list entry's lead mark.
pub fn icon_tile(glyph: Icon, size: f32, tone: Tone) -> AnyView {
    widget(
        Stack::row(0.0)
            .width(LengthSpec::Px(size))
            .height(LengthSpec::Px(size))
            .align(AlignSpec::Center)
            .justify(JustifySpec::Center)
            .radius(RadiusTier::Full)
            .surface_mix(SemanticColorMix::alpha(tone.role(), 0.12))
            .with_layout(|l| l.flex_shrink = Some(0.0)),
    )
    .children(widget(
        IconGlyph::new(glyph)
            .size(size / 2.0)
            .role(tone.role())
            .decorative(),
    ))
    .into_any()
}

/// An empty list: NanaUI's empty state (a ✦, one line) and, when there
/// is somewhere to go, a quiet text button under it.
pub fn empty_state<M: Send + 'static>(
    text: String,
    action: Option<(String, Box<dyn Fn() -> M + Send + 'static>)>,
) -> AnyView {
    // On the card inset, so it sits in a card row as well as on a page. Its
    // vertical padding stays the component's: that is where it reserves the
    // room its glyph and title are measured into.
    let mut style = NodeStyle::default();
    {
        let l = Arc::make_mut(&mut style.layout);
        l.padding_left = Some(LengthSpec::Px(inset::CARD));
        l.padding_right = Some(LengthSpec::Px(inset::CARD));
    }
    let empty = widget(
        EmptyState::new(text)
            .icon(ti::SPARKLES)
            .compact(true)
            .style(style),
    );
    match action {
        Some((label, msg)) => empty
            .action(
                widget(
                    Button::new(label)
                        .kind(ButtonKind::Subtle)
                        .size(ControlSize::Small),
                )
                .on_cx(move |_, _: &Activate, cx| cx.dispatch_program_all(msg())),
            )
            .into_any(),
        None => empty.into_any(),
    }
}

/// Framed empty-state card with an icon tile, localized title, and localized body.
pub fn empty_card(ui: Ui, icon: Icon, title_key: &str, body_key: &str) -> AnyView {
    empty_card_inner(ui, icon, title_key, body_key, None)
}

/// Framed empty-state card with an icon tile, localized title, localized body,
/// and a primary 1-click action button.
pub fn empty_card_with_action(
    ui: Ui,
    icon: Icon,
    title_key: &str,
    body_key: &str,
    action_label_key: &str,
    on_click_msg: impl Fn() -> Msg + Send + Sync + 'static,
) -> AnyView {
    let action = widget(
        Button::new(ui.now_t(action_label_key))
            .kind(ButtonKind::Primary)
            .size(ControlSize::Small),
    )
    .on_cx(move |_, _: &Activate, cx| cx.dispatch_program_all(on_click_msg()))
    .into_any();
    empty_card_inner(ui, icon, title_key, body_key, Some(action))
}

/// Framed empty-state card with an icon tile, localized title, localized body,
/// and a caller-supplied action view (preserving custom keys and callbacks).
pub fn empty_card_with_action_view(
    ui: Ui,
    icon: Icon,
    title_key: &str,
    body_key: &str,
    action: AnyView,
) -> AnyView {
    empty_card_inner(ui, icon, title_key, body_key, Some(action))
}

fn empty_card_inner(
    ui: Ui,
    icon: Icon,
    title_key: &str,
    body_key: &str,
    action: Option<AnyView>,
) -> AnyView {
    // NanaUI's empty state lays out the glyph, title, message and action
    // with its own vertical padding; only supply the card's horizontal inset.
    let mut style = NodeStyle::default();
    {
        let l = Arc::make_mut(&mut style.layout);
        l.padding_left = Some(LengthSpec::Px(inset::CARD));
        l.padding_right = Some(LengthSpec::Px(inset::CARD));
    }
    let empty = widget(
        EmptyState::new(ui.now_t(title_key))
            .message(ui.now_t(body_key))
            .icon(icon)
            .style(style),
    );
    let empty = match action {
        Some(action) => empty.action(action),
        None => empty,
    };
    widget(
        card_frame(RadiusTier::Lg)
            .width(LengthSpec::Fill)
            .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0))),
    )
    .children(empty)
    .into_any()
}

/// A muted caption hint line.
pub fn hint(text: String) -> AnyView {
    Type::Caption.view(text)
}

/// A [`confirm`] whose initial trigger is a small icon button.
pub fn confirm_icon<M: Send + 'static>(
    ui: crate::ui::Stage,
    glyph: Icon,
    label: String,
    question: String,
    ok_label: String,
    msg: impl Fn() -> M + Send + 'static,
) -> AnyView {
    confirm(
        ui,
        question,
        ok_label,
        move |armed| {
            widget(icon_button_small(glyph, label, true))
                .on(move |_: &Activate| armed.set(true))
                .into_any()
        },
        msg,
    )
}

/// A destructive action asked twice: `trigger` arms it, then the question
/// shows with Cancel and a danger button that sends `msg`.
///
/// Arming hides the trigger the focus was on, so the cancel button takes
/// focus first to avoid accidental confirmation: Esc backs out cleanly, and
/// backing out hands focus back to the trigger.
pub fn confirm<M: Send + 'static>(
    ui: crate::ui::Stage,
    question: String,
    ok_label: String,
    trigger: impl FnOnce(Signal<bool>) -> AnyView + Send + 'static,
    msg: impl Fn() -> M + Send + 'static,
) -> AnyView {
    let armed = signal(false);
    // Whether it was armed since it mounted, so the trigger takes the focus
    // back only from the question, not when the page opens.
    let returning = signal(false);
    let (trigger_ref, cancel_ref) = (node_ref(), node_ref());
    // Both halves are built once and kept: the one not shown waits out of
    // the tree, so the other is in it (and can take the focus) at once.
    let trigger = Mutex::new(Some(trigger));
    let msg = Arc::new(Mutex::new(msg));
    let question_row = move || {
        let (cancel, ok) = (entity_ref::<Button>(), entity_ref::<Button>());
        on_mount(move |cx| {
            for button in [cancel.get(), ok.get()].into_iter().flatten() {
                let _ = cx.on_key(button, move |key| {
                    let esc = key.state == KeyState::Pressed && key.physical.0.as_ref() == "Escape";
                    if esc {
                        armed.set(false);
                    }
                    esc
                });
            }
        });
        let msg = msg.clone();
        // The question takes a line of its own, at most a field wide, and
        // wraps there, the buttons under it: on one line it pushed the
        // row's label into a column a character wide.
        widget(
            Stack::column(0.0)
                .gap_step(gap::step::TIGHT)
                .with_layout(|l| {
                    l.max_width = Some(LengthSpec::Px(field::MD));
                    l.min_width = Some(LengthSpec::Px(0.0));
                }),
        )
        .children((
            widget({
                let mut st = Type::Small.style();
                Arc::make_mut(&mut st.layout).min_width = Some(LengthSpec::Px(0.0));
                Text::new(question.clone())
                    .style(st)
                    .color(SemanticColorRole::Warning)
            }),
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::CONTROL)
                    .align(AlignSpec::Center)
                    .wrap(true),
            )
            .children((
                widget(
                    Button::new(ui.now_t("common-cancel"))
                        .kind(ButtonKind::Ghost)
                        .size(ControlSize::Small),
                )
                .key("confirm-cancel")
                .entity_ref(cancel)
                .node_ref(cancel_ref)
                .on(move |_: &Activate| armed.set(false)),
                widget(
                    Button::new(ok_label.clone())
                        .kind(ButtonKind::Danger)
                        .size(ControlSize::Small),
                )
                .key("confirm-danger")
                .entity_ref(ok)
                .on_cx(move |_, _: &Activate, cx| {
                    armed.set(false);
                    let msg = msg.lock().unwrap_or_else(|e| e.into_inner());
                    cx.dispatch_program_all(msg());
                }),
            )),
        ))
    };
    widget(Stack::row(0.0).align(AlignSpec::Center))
        .children((
            when(armed, question_row)
                .otherwise(move || {
                    let trigger = trigger
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .take()
                        .map(|trigger| trigger(armed));
                    widget(Stack::row(0.0).align(AlignSpec::Center))
                        .node_ref(trigger_ref)
                        .children(trigger)
                })
                .keep_alive()
                // The block's column is full width by default: in a
                // settings row's control slot it took the whole row and
                // squeezed the label to a character a line.
                .css(nana_ui::runtime::view::css! { width: auto; }),
            // Nothing to see: each branch only moves the focus as it mounts.
            when(armed, move || {
                returning.set(true);
                focus_first_in(cancel_ref);
                widget(Stack::row(0.0))
            })
            .otherwise(move || {
                if returning.get_untracked() {
                    focus_first_in(trigger_ref);
                }
                widget(Stack::row(0.0))
            })
            .visible(false),
        ))
        .into_any()
}

/// A small button that sends `msg`.
pub fn button<M: Send + 'static>(label: String, msg: impl Fn() -> M + Send + 'static) -> AnyView {
    widget(
        Button::new(label)
            .kind(ButtonKind::Subtle)
            .size(ControlSize::Small),
    )
    .on_cx(move |_, _: &Activate, cx| cx.dispatch_program_all(msg()))
    .into_any()
}

/// Style for a secondary high-risk button paired alongside a `Primary` default
/// action inside a dialog (avoids two solid high-saturation buttons competing).
pub fn soft_danger_style(base: &NodeStyle) -> NodeStyle {
    let mut st = base.clone();
    {
        let l = Arc::make_mut(&mut st.layout);
        l.border_width = Some(super::tokens::HAIRLINE);
        l.border_style = Some(nana_ui_core::BorderStyle::Solid);
    }
    st.set_background(Some(SemanticColorRole::Surface));
    st.set_border(Some(SemanticColorRole::BorderSoft));
    st.set_foreground(Some(SemanticColorRole::Danger));
    st.interaction.hovered.background = Some(SemanticColorRole::Hover);
    st.interaction.hovered.border = Some(SemanticColorRole::Danger);
    st.interaction.hovered.foreground = Some(SemanticColorRole::Danger);
    st.interaction.pressed.background = Some(SemanticColorRole::Active);
    st.interaction.pressed.border = Some(SemanticColorRole::Danger);
    st.interaction.pressed.foreground = Some(SemanticColorRole::Danger);
    st
}

/// Secondary high-risk button (`Ghost` base + danger ink + subtle hairline) for
/// three-button confirmation dialogs alongside a `Primary` safe default.
pub fn soft_danger_button(label: impl Into<String>) -> Button {
    let btn = Button::new(label)
        .kind(ButtonKind::Ghost)
        .size(ControlSize::Small);
    let style = soft_danger_style(&btn.style);
    btn.style(style)
}

/// A small icon button labelled and tooltipped with `label`.
pub fn icon_button_small(glyph: Icon, label: String, enabled: bool) -> IconButton {
    let mut button = IconButton::new(glyph, label.clone())
        .size(ControlSize::Small)
        .with_tooltip(label);
    button.disabled = !enabled;
    button
}

/// A small icon action with tooltip and click dispatch.
pub fn icon_action<M: Send + 'static>(
    glyph: Icon,
    label: String,
    enabled: bool,
    msg: impl Fn() -> M + Send + 'static,
) -> AnyView {
    widget(icon_button_small(glyph, label, enabled))
        .on_cx(move |_, _: &Activate, cx| cx.dispatch_program_all(msg()))
        .into_any()
}

/// A [`ColorField`] bound to `read`, preserving edits while open.
pub fn color_field(
    initial: Rgba8,
    label: Option<String>,
    read: impl Fn() -> Rgba8 + Send + 'static,
) -> El<ColorField> {
    let mut field = ColorField::new(crate::ui::c(initial)).size(ControlSize::Small);
    if let Some(label) = label {
        field = field.label(label);
    }
    widget(field).bind(move |f: &mut ColorField| {
        let want = crate::ui::c(read());
        if !f.opened && f.value != want {
            *f = f.clone().value(want);
        }
    })
}

/// Unified settings link button, placed in a popover card's top-right corner.
pub fn settings_link_button(
    label: String,
    on_click: impl Fn(&mut nana_ui::runtime::ViewContext<'_, Button>) + Send + 'static,
) -> El<Button> {
    widget(
        Button::new(label)
            .icon(ti::EXTERNAL_LINK)
            .icon_size(super::tokens::icon::SM)
            .kind(ButtonKind::Ghost)
            .size(ControlSize::Small),
    )
    .on_cx(move |_, _: &Activate, cx| on_click(cx))
}

/// What a text field the caret is in paints: NanaUI's focus fill (its
/// resting background deepened a step toward the text) under the hover
/// border, one step firmer than at rest. Never the accent edge: the fill
/// already says where the next key goes.
pub const FIELD_FOCUS: SemanticPaint = SemanticPaint {
    border: Some(SemanticColorRole::BorderStrong),
    ..SemanticPaint::FOCUS_FIELD
};

/// A one-line text field holding `value`, focused with [`FIELD_FOCUS`].
/// Its own style stays NanaUI's, so an invalid field still turns red.
pub fn text_input(value: impl Into<String>) -> TextInput {
    let mut input = TextInput::new(value);
    input.style.interaction.focused = FIELD_FOCUS;
    input
}

/// NanaUI's search field as a capsule, bound to `query`: the search glyph,
/// the field and a clear button in one frame. Escape clears it first.
pub fn search_input(query: Signal<String>) -> SearchInput {
    nana_ui::runtime::view::search_input(query).radius(RadiusTier::Full)
}

/// The colours of a hairline-framed choice (a status capsule, a choice
/// card, a highlighted tool): its fill, hairline and ink at rest, and its
/// fill and hairline under the pointer. One name per state, so "chosen" is
/// the same accent wash on a capsule, a card and a toolbar button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FramePaint {
    pub background: SemanticColorRole,
    pub border: SemanticColorRole,
    pub foreground: SemanticColorRole,
    pub hovered_background: SemanticColorRole,
    pub hovered_border: SemanticColorRole,
}

impl FramePaint {
    /// The chosen one of several, or what a guide points at: the accent
    /// wash. NanaUI marks a selection by its fill alone, so the hairline
    /// takes the fill's colour and never draws an accent outline.
    pub const CHOSEN: Self = Self {
        background: SemanticColorRole::AccentSoft,
        border: SemanticColorRole::AccentSoft,
        foreground: SemanticColorRole::AccentOnSoft,
        hovered_background: SemanticColorRole::AccentSoftHover,
        hovered_border: SemanticColorRole::AccentSoftHover,
    };
    /// A choice not taken, on a panel's background: a card.
    pub const CARD: Self = Self {
        background: SemanticColorRole::Surface,
        border: SemanticColorRole::BorderSoft,
        foreground: SemanticColorRole::Text,
        hovered_background: SemanticColorRole::Hover,
        hovered_border: SemanticColorRole::BorderStrong,
    };
    /// A capsule at rest, on a bar.
    pub const CAPSULE: Self = Self {
        background: SemanticColorRole::Subtle,
        ..Self::CARD
    };
    /// A capsule that wants attention (something is locked).
    pub const WARNING: Self = Self {
        background: SemanticColorRole::Subtle,
        border: SemanticColorRole::Warning,
        foreground: SemanticColorRole::Warning,
        hovered_background: SemanticColorRole::Hover,
        hovered_border: SemanticColorRole::Warning,
    };

    /// Draw `style` in these colours inside a solid hairline.
    pub fn apply(self, style: &mut NodeStyle) {
        let l = Arc::make_mut(&mut style.layout);
        l.border_width = Some(super::tokens::HAIRLINE);
        l.border_style = Some(nana_ui_core::BorderStyle::Solid);
        style.set_background(Some(self.background));
        style.set_border(Some(self.border));
        style.set_foreground(Some(self.foreground));
        style.interaction.hovered.background = Some(self.hovered_background);
        style.interaction.hovered.border = Some(self.hovered_border);
    }

    /// [`Self::CHOSEN`] or `rest`, by whether the choice is taken.
    pub const fn chosen_or(chosen: bool, rest: Self) -> Self {
        if chosen { Self::CHOSEN } else { rest }
    }
}

/// Style a [`ListItem`](nana_ui::runtime::ListItem) as a capsule navigation
/// pill whose selected state uses the accent fill and `AccentText` foreground.
pub fn accent_nav_item(item: &mut nana_ui::runtime::ListItem) {
    item.style.set_radius(Some(RadiusTier::Full));
    item.style.interaction.selected = SemanticPaint {
        background: Some(SemanticColorRole::Accent),
        foreground: Some(SemanticColorRole::AccentText),
        ..SemanticPaint::default()
    };
    item.style.interaction.selected_hovered = SemanticPaint {
        background: Some(SemanticColorRole::AccentStrong),
        foreground: Some(SemanticColorRole::AccentText),
        ..SemanticPaint::default()
    };
    item.style.interaction.selected_pressed = SemanticPaint {
        background: Some(SemanticColorRole::AccentOnSoft),
        foreground: Some(SemanticColorRole::AccentText),
        ..SemanticPaint::default()
    };
    item.style.interaction.hovered = SemanticPaint {
        background: Some(SemanticColorRole::Hover),
        ..SemanticPaint::default()
    };
    item.style.interaction.pressed = SemanticPaint {
        background: Some(SemanticColorRole::Active),
        ..SemanticPaint::default()
    };
}

/// A multi-line text field holding `value`, focused with [`FIELD_FOCUS`].
pub fn text_area(value: impl Into<String>) -> TextArea {
    let mut area = TextArea::new(value);
    area.style.interaction.focused = FIELD_FOCUS;
    area
}

/// A number field holding `value`, focused with [`FIELD_FOCUS`].
pub fn number_input(value: f64) -> NumberInput {
    let mut input = NumberInput::new(value);
    input.style.interaction.focused = FIELD_FOCUS;
    input
}

/// A continuous number field holding `value`, focused with [`FIELD_FOCUS`].
pub fn number_input_continuous(value: f64) -> NumberInput {
    let mut input = NumberInput::continuous(value);
    input.style.interaction.focused = FIELD_FOCUS;
    input
}

/// A row of items `gap::CONTROL` apart, centred.
pub fn hstack(children: impl IntoView) -> AnyView {
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::CONTROL)
            .align(AlignSpec::Center),
    )
    .children(children)
    .into_any()
}

/// A compact-height switch matching [`ControlSize::Small`] controls (`28px`)
/// without writing a control inset that shrinks an empty-label track.
pub fn compact_switch(checked: bool) -> Switch {
    let mut s = Switch::new("", checked);
    s.size = ControlSize::Small;
    s
}

/// Apply square `diameter` × `diameter` zero-padded full-round capsule geometry.
pub fn apply_capsule_icon_layout(style: &mut NodeStyle, diameter: f32) {
    let l = Arc::make_mut(&mut style.layout);
    l.width = Some(LengthSpec::Px(diameter));
    l.min_width = Some(LengthSpec::Px(diameter));
    l.height = Some(LengthSpec::Px(diameter));
    l.min_height = Some(LengthSpec::Px(diameter));
    l.padding_left = Some(LengthSpec::Px(0.0));
    l.padding_right = Some(LengthSpec::Px(0.0));
    l.padding_top = Some(LengthSpec::Px(0.0));
    l.padding_bottom = Some(LengthSpec::Px(0.0));
    l.flex_shrink = Some(0.0);
    style.set_radius(Some(RadiusTier::Full));
}

/// A compact circular icon button (`diameter` px, `RadiusTier::Full`, tooltipped).
pub fn capsule_icon_button(glyph: Icon, label: impl Into<String>, diameter: f32) -> IconButton {
    let label = label.into();
    let mut button = IconButton::new(glyph, label.clone())
        .size(ControlSize::Small)
        .with_tooltip(label);
    apply_capsule_icon_layout(&mut button.style, diameter);
    button
}

/// A compact card row with a truncating label on the left and a bound compact switch on the right.
pub fn switch_row<M: Send + 'static>(
    label: String,
    key: impl ToString,
    checked: impl Fn() -> bool + Send + Sync + 'static,
    on_toggle: impl Fn(bool) -> M + Send + Sync + 'static,
) -> AnyView {
    let initial = checked();
    let sw = widget(compact_switch(initial).accessible_name(label.clone()))
        .key(key.to_string())
        .bind(move |s: &mut Switch| s.checked = checked())
        .on_cx(move |_, e: &ToggleChanged, cx| {
            cx.dispatch_program_all(on_toggle(e.checked));
        });
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::CONTROL)
            .padding_step(inset::step::CARD, inset::step::COMPACT_ROW_Y)
            .align(AlignSpec::Center)
            .width(LengthSpec::Fill)
            .with_layout(|l| l.min_height = Some(LengthSpec::Px(super::tokens::COMPACT_ROW_MIN_H))),
    )
    .children((
        widget(
            Text::new(label)
                .style({
                    let mut st = Type::Label.style();
                    let l = Arc::make_mut(&mut st.layout);
                    l.min_width = Some(LengthSpec::Px(0.0));
                    l.flex_grow = Some(1.0);
                    l.flex_shrink = Some(1.0);
                    st
                })
                .truncating(),
        ),
        sw,
    ))
    .into_any()
}

/// Shared layout for a skin thumbnail card tile: thumbnail preview well over
/// a title row and optional detail/compat line, keeping widths constrained.
pub fn skin_card_tile(
    thumb: AnyView,
    title_row: AnyView,
    detail: Option<AnyView>,
    gap_step: nana_ui_core::SpacingStep,
    footer_pad_x: f32,
) -> AnyView {
    let footer = widget(
        Stack::column(0.0)
            .gap_step(gap::step::HAIR)
            .width(LengthSpec::Fill)
            .padding_xy(footer_pad_x, 0.0)
            .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0))),
    )
    .children((title_row, detail));
    widget(
        Stack::column(0.0)
            .gap_step(gap_step)
            .grow(1.0)
            .shrink(1.0)
            .width(LengthSpec::Fill)
            .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0))),
    )
    .children((thumb, footer))
    .into_any()
}

/// Height of a compact slider's box / value capsule, sitting inline with small controls.
const COMPACT_RANGE_THUMB_H: f32 = 18.0;

/// `range` at the small control size with a compact [`COMPACT_RANGE_THUMB_H`] capsule,
/// its reset button (when it has a default) at the start of the row.
pub fn compact_range(range: RangeField) -> RangeField {
    let mut range = range
        .size(ControlSize::Small)
        .reset_side(RangeResetSide::Start);
    let l = Arc::make_mut(&mut range.style.layout);
    l.height = Some(LengthSpec::Px(COMPACT_RANGE_THUMB_H));
    l.min_height = Some(LengthSpec::Px(COMPACT_RANGE_THUMB_H));
    l.padding_top = Some(LengthSpec::Px(0.0));
    l.padding_bottom = Some(LengthSpec::Px(0.0));
    range
}

/// Apply the shared dense control width (`field::DENSE`, capped at 100%) to a layout.
pub fn dense_width(layout: &mut nana_ui_core::LayoutStyle) {
    layout.width = Some(LengthSpec::Px(field::DENSE));
    layout.max_width = Some(LengthSpec::Percent(100.0));
    layout.min_width = Some(LengthSpec::Px(0.0));
    layout.flex_shrink = Some(0.0);
}

/// A 10px transparency checkerboard tile as a data URL, in the chrome's
/// subtle and hover tones.
pub fn checker_url(dark: bool) -> String {
    fn tile(dark: bool) -> String {
        let p = super::theme::palette(dark);
        let q = |c: nana_ui::theme::SemanticColor| {
            let c = crate::skin_theme::rgba8(c);
            [c.r, c.g, c.b]
        };
        let (a, b) = (q(p.hover), q(p.subtle));
        let img = image::RgbImage::from_fn(20, 20, |x, y| {
            image::Rgb(if (x / 10 + y / 10) % 2 == 0 { a } else { b })
        });
        let mut png = Vec::new();
        let _ = img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png);
        format!("data:image/png;base64,{}", crate::assets::base64(&png))
    }
    static LIGHT: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| tile(false));
    static DARK: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| tile(true));
    if dark { DARK.clone() } else { LIGHT.clone() }
}
