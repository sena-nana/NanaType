//! Layout parts: cards, sections, rows, dividers and bars. A settings page,
//! the package list and the chat window's cards are all built from these, so
//! their insets, hairlines and radii are one decision.

use nana_ui::runtime::view::SettingsRowElExt as _;
use std::sync::Arc;

use nana_ui::runtime::view::{
    AnyView, IntoView, NodeRef, ViewBuilder, dynamic, node_ref, on_mount, settings_row, widget,
};
use nana_ui::runtime::{AppContext, Divider, HintPlacement, MutationQueue, StableNodeId, Stack};
use nana_ui_core::{AlignSpec, JustifySpec, LengthSpec, RadiusTier, SemanticColorRole};

use super::tokens::{gap, inset};
use nana_ui::runtime::view::RaisedSurfacePainter;

/// One row of a section's card, already on the card's inset.
///
/// A card insets nothing itself (NanaUI's `group_row` adds a hairline, not
/// padding), so a bare button or caption would sit flush against its edge.
/// Only the row builders make one: [`row_text`], [`row_hint_fn`],
/// [`block`] for full-width content and [`line`] for anything else. A view
/// that already carries the card inset says so with [`Row::inset`].
pub struct Row(AnyView);

impl Row {
    /// `view` as a row as it is: it brings the card's inset itself.
    pub fn inset(view: impl IntoView) -> Self {
        Self(view.into_any())
    }
}

impl IntoView for Row {
    fn build(self, vb: &mut ViewBuilder<'_, '_, '_>) {
        self.0.build(vb)
    }

    fn into_any(self) -> AnyView {
        self.0
    }
}

/// Whether a section row is shown; `None` always shows it.
pub type Shown = Option<Box<dyn Fn() -> bool + Send + 'static>>;

/// A row that shows only while `cond` holds, for [`section_titled`].
pub fn shown_if(view: impl IntoView, cond: impl Fn() -> bool + Send + 'static) -> (Row, Shown) {
    (Row::inset(view), Some(Box::new(cond)))
}

/// A row whose content is built lazily only while `cond` holds, for
/// [`section_titled`]. While `cond` is false, a zero-height placeholder is
/// mounted so initial page construction avoids building heavy hidden subtrees.
pub fn lazy_shown_if<F, V>(cond: F, build: impl Fn() -> V + Send + Sync + 'static) -> (Row, Shown)
where
    F: Fn() -> bool + Send + Sync + Clone + 'static,
    V: IntoView + 'static,
{
    let cond_view = cond.clone();
    shown_if(
        Row::inset(dynamic(cond_view, move |visible| {
            if *visible {
                build().into_any()
            } else {
                widget(Stack::column(0.0)).into_any()
            }
        })),
        cond,
    )
}

/// A card's frame: the surface, a soft hairline and (on a light chrome) a
/// short lift, at `radius`. Children are laid out in a column. (No NanaUI
/// `CardKind` draws this: `Raised` has no hairline and lifts on the theme's
/// popover shadow in both modes, `Outlined` has no fill.)
pub fn card_frame(radius: RadiusTier) -> Stack {
    Stack::column(0.0)
        .radius(radius)
        .painter(RaisedSurfacePainter(radius))
}

/// A card holding free-form content: padded on the card inset, its
/// children `gap::CONTROL` apart.
pub fn panel() -> Stack {
    Stack::column(0.0)
        .gap_step(gap::step::CONTROL)
        .padding_step(inset::step::CARD, inset::step::CARD)
        .radius(RadiusTier::Lg)
        .painter(RaisedSurfacePainter(RadiusTier::Lg))
}

/// A titled group of rows inside a raised card; hidden rows collapse cleanly.
/// `None` leaves the title out (the page heading already names it).
pub fn section_titled<V: IntoView>(title: Option<String>, rows: Vec<(V, Shown)>) -> AnyView {
    use nana_ui::runtime::view::group_row;
    let rows = rows
        .into_iter()
        .map(|(view, shown)| match shown {
            Some(cond) => group_row(Row::inset(view)).visible(cond),
            None => group_row(Row::inset(view)),
        })
        .collect();
    nana_ui::runtime::view::settings_group(title, rows)
        .divided(false)
        .into_any()
}

/// [`section_titled`] with icon tools at the end of its title line: the
/// actions on the whole group (add, refresh, open its folder). The tools
/// hang out of the line rather than raising it, so a titled group with
/// tools stands as tall as one without.
pub fn section_tools<V: IntoView>(title: String, tools: AnyView, rows: Vec<(V, Shown)>) -> AnyView {
    widget(Stack::column(0.0).gap_step(nana_ui_core::SpacingStep::Md))
        .children((section_heading(title, tools), section_titled(None, rows)))
        .into_any()
}

/// A group's title line with `tools` at its end, as [`section_tools`] draws
/// it, for a group whose body is not a card of rows.
pub fn section_heading(title: String, tools: AnyView) -> AnyView {
    use nana_ui::runtime::Text;
    use nana_ui::runtime::view::heading_tools;
    use nana_ui_core::{TextWeight, TypeRole};
    widget(
        Stack::row(0.0)
            .align(AlignSpec::Center)
            .width(LengthSpec::Fill)
            .with_layout(|l| l.padding_left = Some(LengthSpec::Px(inset::TIGHT))),
    )
    .children((
        widget(
            Text::new(title)
                .role(TypeRole::Meta)
                .weight(TextWeight::Semibold)
                .color(SemanticColorRole::Muted),
        ),
        spacer(),
        heading_tools(tools),
    ))
    .into_any()
}

/// A heading's or a row's icon tool: `glyph`, named and tipped `label`.
pub fn tool<M: Send + 'static>(
    glyph: nana_ui::runtime::Icon,
    label: String,
    msg: impl Fn() -> M + Send + 'static,
) -> AnyView {
    widget(nana_ui::runtime::IconButton::tool(glyph, label))
        .on_cx(move |_, _: &nana_ui::runtime::Activate, cx| cx.dispatch_program_all(msg()))
        .into_any()
}

/// The inset hairline between two rows of a card.
pub fn divider() -> AnyView {
    widget(Divider::horizontal().inset(inset::CARD)).into_any()
}

/// A full-width hairline (under a bar, between panes).
pub fn rule() -> AnyView {
    widget(Divider::horizontal()).into_any()
}

/// A short vertical hairline between groups of a toolbar: an icon tall, in
/// the stronger border colour, centred in the row.
pub fn vrule() -> AnyView {
    let mut rule = Divider::vertical();
    rule.style.set_background(Some(SemanticColorRole::Border));
    let l = Arc::make_mut(&mut rule.style.layout);
    l.height = Some(LengthSpec::Px(super::tokens::icon::LG));
    l.align_self = Some(AlignSpec::Center);
    l.margin_left = Some(LengthSpec::Px(gap::TIGHT));
    l.margin_right = Some(LengthSpec::Px(gap::TIGHT));
    widget(rule).into_any()
}

/// Rows for a group nested in one card row.
pub fn rows<V: IntoView>(rows: Vec<V>) -> Vec<AnyView> {
    rows.into_iter().map(|r| Row::inset(r).into_any()).collect()
}

/// A full-width block inside a card, inset like the rows.
pub fn block(view: impl IntoView) -> Row {
    Row::inset(
        widget(
            Stack::column(0.0)
                .gap_step(gap::step::CONTROL)
                .padding_step(inset::step::CARD, inset::step::ROW_Y),
        )
        .children(view),
    )
}

/// A row inside a card: `left` takes the room, `right` keeps its width.
/// For rows that are not a label and a control (a list entry, a header).
pub fn line(left: impl IntoView, right: impl IntoView) -> Row {
    use nana_ui_core::{SpacingStep, UI_METRICS, space};
    let min_height = UI_METRICS.compact_control_height + 2.0 * space::SM;
    Row::inset(
        widget(
            Stack::row(0.0)
                .gap_step(gap::step::GROUP)
                .padding_step(inset::step::CARD, SpacingStep::Sm)
                .align(AlignSpec::Center)
                .width(LengthSpec::Fill)
                .with_layout(move |l| l.min_height = Some(LengthSpec::Px(min_height))),
        )
        .children((
            widget(crate::ui::kit::grow_column_step(gap::step::HAIR)).children(left),
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::CONTROL)
                    .align(AlignSpec::Center)
                    .justify(JustifySpec::End)
                    .with_layout(|l| l.flex_shrink = Some(0.0)),
            )
            .children(right),
        )),
    )
}

/// Label (and detail) on the left, control on the right; stacks when narrow.
/// `hint_text` is a value under the label (an address, a version); a detail
/// long enough to read as a paragraph goes behind the row's help button
/// instead ([`row_marked`]), so the row stays one line.
pub fn row_text(label_text: String, hint_text: Option<String>, control: AnyView) -> Row {
    if let Some(text) = hint_text.as_deref().filter(|h| long_hint(h)) {
        return row_marked(label_text, text.to_owned(), control);
    }
    let hint: Option<Arc<str>> = hint_text.map(Into::into);
    inset_row(
        settings_row(label_text)
            .hint(hint)
            .auto_stack(true)
            .control(control_slot(control))
            .into_any(),
    )
}

/// A label and its control on one line, what the setting does behind the
/// row's help button after the label rather than a line under it.
pub fn row_marked(label_text: String, tip: String, control: AnyView) -> Row {
    inset_row(
        settings_row(label_text)
            .hint(Some(Arc::<str>::from(tip)))
            .hint_placement(|| Some(HintPlacement::Help))
            .auto_stack(true)
            .control(control_slot(control))
            .into_any(),
    )
}

/// A row with a status pill or mark on the label's line (after any help
/// button), so the label gives way first while the control stays by itself.
pub fn row_accessory(
    label_text: String,
    tip: Option<String>,
    accessory: AnyView,
    control: AnyView,
) -> Row {
    let placement = tip.is_some().then_some(HintPlacement::Help);
    inset_row(
        settings_row(label_text)
            .hint(tip.map(Arc::<str>::from))
            .hint_placement(move || placement)
            .auto_stack(true)
            .label_accessory(accessory)
            .control(control_slot(control))
            .into_any(),
    )
}

/// A help mark whose tooltip says what a heading or form label leaves out.
pub fn hint_mark(text: String) -> AnyView {
    widget(nana_ui::runtime::IconButton::tool(
        nana_ui::icons_tabler::HELP_CIRCLE,
        text,
    ))
    .into_any()
}

/// A detail at least this wide (a CJK character counts two) reads as a
/// paragraph: under a label it wraps into a block of lines.
const TIP_AT: usize = 72;

fn long_hint(text: &str) -> bool {
    let wide = |c: char| c >= '\u{2E80}';
    text.chars()
        .map(|c| if wide(c) { 2 } else { 1 })
        .sum::<usize>()
        >= TIP_AT
}

/// A label and its control on one line, packed close: the label is cut
/// before the control is, and the row never stacks. For a narrow column of
/// settings, whose controls are [`super::field::DENSE`] wide.
pub fn dense_row(label_text: String, control: impl IntoView) -> AnyView {
    let (label_ref, control_ref) = (node_ref(), node_ref());
    caption_names_controls(label_ref, control_ref);
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::CONTROL)
            .align(AlignSpec::Center)
            .justify(JustifySpec::SpaceBetween)
            .width(LengthSpec::Fill)
            .with_layout(|l| {
                l.padding_top = Some(LengthSpec::Px(inset::CHIP_Y));
                l.padding_bottom = Some(LengthSpec::Px(inset::CHIP_Y));
            }),
    )
    .children((
        widget(
            super::Type::Caption
                .text(label_text)
                .style(super::Type::Caption.one_line()),
        )
        .node_ref(label_ref),
        widget(
            Stack::row(0.0)
                .align(AlignSpec::Center)
                .justify(JustifySpec::End)
                .with_layout(|l| l.flex_shrink = Some(0.0)),
        )
        .node_ref(control_ref)
        .children(control),
    ))
    .into_any()
}

/// [`row_text`] whose hint is re-read as the signals it reads change.
pub fn row_hint_fn(
    label_text: String,
    hint: impl Fn() -> Option<String> + Send + 'static,
    control: AnyView,
) -> Row {
    inset_row(
        settings_row(label_text)
            .hint(move || hint().map(Arc::<str>::from))
            .auto_stack(true)
            .control(control_slot(control))
            .into_any(),
    )
}

/// A row whose hint and caution line under the row follow the signals they read.
pub fn row_notice_fn(
    label_text: String,
    hint: impl Fn() -> Option<String> + Send + 'static,
    notice: impl Fn() -> Option<String> + Send + 'static,
    control: AnyView,
) -> Row {
    inset_row(
        settings_row(label_text)
            .hint(move || hint().map(Arc::<str>::from))
            .notice(move || notice().map(Arc::<str>::from))
            .auto_stack(true)
            .control(control_slot(control))
            .into_any(),
    )
}

/// The row's control, in a slot that spaces it from its neighbours. The row
/// names the slot for assistive technology, and passes its label on to every
/// unnamed control inside (a switch, a slider beside its readout, a field
/// inside its width box): NanaUI's `SettingsRow` does both.
fn control_slot(control: AnyView) -> AnyView {
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::CONTROL)
            .align(AlignSpec::Center)
            .with_layout(|l| {
                l.min_height = Some(LengthSpec::Px(
                    nana_ui_core::UI_METRICS.compact_control_height,
                ));
            }),
    )
    .children(control)
    .into_any()
}

/// Once mounted, let the first text under `caption` name every unnamed
/// control under `controls`: a caption written above or beside its field.
pub fn caption_names_controls(caption: NodeRef, controls: NodeRef) {
    on_mount(move |cx| {
        let label = caption.get_untracked().and_then(|c| {
            let world = cx.world();
            let mut stack = vec![c];
            while let Some(id) = stack.pop() {
                if world.text(id).is_some_and(|t| !t.is_empty()) {
                    return Some(id);
                }
                stack.extend(world.node(id)?.children.into_iter().rev());
            }
            None
        });
        if let (Some(scope), Some(label)) = (controls.get_untracked(), label) {
            name_controls(cx, scope, label);
        }
    });
}

/// Let `label` name every control under `scope` that has no name of its own
/// (a switch, a slider, a field, a select or a segmented choice).
pub fn name_controls(cx: &mut AppContext, scope: StableNodeId, label: StableNodeId) {
    use nana_ui::runtime::AccessibilityRole as R;
    let world = cx.world();
    let mut queue = MutationQueue::new();
    let mut stack = vec![scope];
    while let Some(id) = stack.pop() {
        let Some(node) = world.node(id) else {
            continue;
        };
        let unnamed = world.accessibility(id).is_some_and(|a| {
            matches!(
                a.role,
                R::Switch | R::Slider | R::TextInput | R::ComboBox | R::RadioGroup | R::Checkbox
            ) && a.label.as_deref().is_none_or(str::is_empty)
        });
        if id != scope && unnamed && world.labelled_by(id).is_none() {
            queue.set_labelled_by(id, Some(label));
        }
        stack.extend(node.children);
    }
    if !queue.is_empty() {
        let _ = cx.commit_mutations(queue);
    }
}

fn inset_row(row: AnyView) -> Row {
    Row::inset(widget(Stack::column(0.0).padding_xy(inset::CARD, 0.0)).children(row))
}

/// A column that takes the room a row leaves it (and gives it back when the
/// row is narrow), its height following its content.
pub fn grow_column(gap: f32) -> Stack {
    Stack::column(gap)
        .grow(1.0)
        .shrink(1.0)
        .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0)))
}

/// [`grow_column`] with a theme-responsive [`nana_ui_core::SpacingStep`] gap.
pub fn grow_column_step(step: nana_ui_core::SpacingStep) -> Stack {
    Stack::column(0.0)
        .gap_step(step)
        .grow(1.0)
        .shrink(1.0)
        .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0)))
}

/// A flexible gap that pushes what follows to the end of a row.
pub fn spacer() -> AnyView {
    widget(Stack::row(0.0).grow(1.0).shrink(1.0)).into_any()
}

/// A column of page sections, `gap::SECTION` apart.
pub fn sections(children: impl IntoView) -> AnyView {
    widget(Stack::column(0.0).gap_step(gap::step::SECTION))
        .children(children)
        .into_any()
}
