//! Small parts every window shares: tags, badges, status dots, callouts,
//! empty states, text fields and the
//! transparency checker.

use std::sync::Arc;

use nana_ui::ButtonKind;
use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{AnyView, El, IntoView, SearchInput, Signal, widget};
use nana_ui::runtime::{
    Activate, Button, ColorField, EmptyState, Icon, IconButton, IconGlyph, NodeStyle, NumberInput,
    SemanticPaint, Stack, StatusBadge, Switch, Text, TextArea, TextInput,
};
use nana_ui_core::ControlSize;
use nana_ui_core::{
    AlignSpec, JustifySpec, LengthSpec, RadiusTier, SemanticColorMix, SemanticColorRole,
};
use nanatype_model::Rgba8;

use super::tokens::{DOT, Tone, Type, gap, inset};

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
    style.padding_step = None;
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
    st.background = Some(SemanticColorRole::Surface);
    st.border = Some(SemanticColorRole::BorderSoft);
    st.foreground = Some(SemanticColorRole::Danger);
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

/// Unified settings link button placed on the trailing side of popover footers.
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
    /// wash, which the pointer does not change.
    pub const CHOSEN: Self = Self {
        background: SemanticColorRole::AccentSoft,
        border: SemanticColorRole::Accent,
        foreground: SemanticColorRole::AccentOnSoft,
        hovered_background: SemanticColorRole::AccentSoft,
        hovered_border: SemanticColorRole::Accent,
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
        style.background = Some(self.background);
        style.border = Some(self.border);
        style.foreground = Some(self.foreground);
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
    item.style.radius = Some(RadiusTier::Full);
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
