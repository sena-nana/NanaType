use std::sync::Arc;

use nana_ui::ButtonKind;
use nana_ui::runtime::view::{
    AnyView, IntoView, StyledComponent, collapse, disclosure_toggle, keyed, signal, widget,
};
use nana_ui::runtime::{Activate, Button, Stack, Text};
use nana_ui_core::{AlignSpec, ControlSize, LengthSpec, SemanticColorRole, TextWeight};
use nanatype_settings::Settings;

use crate::msg::Msg;
use crate::ui::kit::{self, Row, Shown, Type, gap, hint};
use crate::ui::{I18N, Ui};

/// Attach a stable search/reveal anchor key (`"anchor:<id>"`) to `view`.
pub fn anchor<V: IntoView>(id: &'static str, view: V) -> AnyView {
    keyed(format!("anchor:{id}"), view).into_any()
}

/// Attach a stable search/reveal anchor key (`"anchor:<id>"`) to `row`.
pub fn anchor_row(id: &'static str, row: Row) -> Row {
    Row::inset(keyed(format!("anchor:{id}"), row))
}

/// A page's title.
pub fn heading(ui: Ui, key: &str) -> AnyView {
    Type::PageTitle.view(ui.now_t(key))
}

/// A heading inside a card, below the page title.
pub fn subheading(ui: Ui, key: &str) -> AnyView {
    Type::Strong.view(ui.now_t(key))
}

/// A titled group of rows. An empty `title_key` leaves the title out (the
/// page heading already names it).
pub fn section<V: IntoView>(ui: Ui, title_key: &str, rows: Vec<V>) -> AnyView {
    section_with(ui, title_key, rows.into_iter().map(|r| (r, None)).collect())
}

/// [`section`] whose rows may hide dynamically.
pub fn section_with<V: IntoView>(ui: Ui, title_key: &str, rows: Vec<(V, Shown)>) -> AnyView {
    let title = (!title_key.is_empty()).then(|| ui.now_t(title_key));
    kit::section_titled(title, rows)
}

/// The rows that only mean something while a master toggle is on, for
/// [`section_with`].
pub fn when_on<V: IntoView>(
    ui: Ui,
    enabled: impl Fn(&Settings) -> bool + Send + Sync + Copy + 'static,
    rows: Vec<V>,
) -> (Row, Shown) {
    kit::shown_if(
        Row::inset(widget(Stack::column(0.0)).children(kit::rows(rows))),
        move || ui.chrome.settings.with(|s| enabled(s)),
    )
}

/// A feature's card: its master row leads, and the rows that only mean
/// something while `enabled` holds fold away with it.
pub fn toggled_section<M: IntoView, V: IntoView>(
    ui: Ui,
    title_key: &str,
    master: M,
    enabled: impl Fn(&Settings) -> bool + Send + Sync + Copy + 'static,
    rows: Vec<V>,
) -> AnyView {
    section_with(
        ui,
        title_key,
        vec![(Row::inset(master), None), when_on(ui, enabled, rows)],
    )
}

/// The page's Advanced part: a divider line that heads the cards below it,
/// collapsed by default and expanded when `ui.settings_ui.advanced_open` is
/// set.
///
/// What it opens is a run of whole cards, so the toggle is not a card of its
/// own: it is a heading across the page (chevron, title, a hairline to the
/// far end, then Expand/Collapse) and the cards hang under it. Put it last
/// on a page: everything after the line belongs to it.
pub fn collapsible_advanced(ui: Ui, title_key: &str, body: impl IntoView) -> AnyView {
    let local_open = signal(ui.settings_ui.advanced_open.get_untracked());
    let expanded = move || local_open.get() || ui.settings_ui.advanced_open.get();
    let state = widget(
        Text::new(ui.now_t("settings-advanced-expand"))
            .style(Type::Caption.style())
            .color(SemanticColorRole::Muted),
    )
    .bind(move |t: &mut Text| {
        let k = if expanded() {
            "settings-advanced-collapse"
        } else {
            "settings-advanced-expand"
        };
        let next = I18N.t_in(ui.chrome.locale.get(), k);
        if t.value != next {
            t.value = next;
        }
    });
    // The hairline runs from the title to the state word, so the line reads
    // as a break in the page rather than a control boxed on its own. It is
    // the button's decoration, not a separator of its own: painted, not
    // announced.
    let mut rule = Stack::row(0.0).width(LengthSpec::Fill).with_layout(|l| {
        l.height = Some(LengthSpec::Px(kit::HAIRLINE));
        l.min_width = Some(LengthSpec::Px(0.0));
        l.align_self = Some(AlignSpec::Center);
    });
    rule.node_style_mut()
        .set_background(Some(SemanticColorRole::BorderSoft));
    let trailing = widget(
        Stack::row(0.0)
            .gap_step(gap::step::CONTROL)
            .align(AlignSpec::Center)
            .width(LengthSpec::Fill),
    )
    .children((widget(rule), state));
    let toggle = keyed(
        "settings-advanced-toggle",
        disclosure_toggle(ui.now_t(title_key), expanded)
            .label_style(|t| {
                let mut t = t.weight(TextWeight::Semibold);
                Arc::make_mut(&mut t.style.layout).flex_grow = Some(0.0);
                t
            })
            .trailing(trailing)
            .on_toggle(move |next| {
                local_open.set(next);
                ui.settings_ui.advanced_open.set(next);
            }),
    );

    let content = keyed(
        "settings-advanced-body",
        collapse(
            expanded,
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::SECTION)
                    .width(LengthSpec::Fill),
            )
            .children(body),
        ),
    );

    // A group's gap, not a control's: the line heads groups that bring
    // their own titles, and those must not sit on it.
    widget(
        Stack::column(0.0)
            .gap_step(gap::step::GROUP)
            .width(LengthSpec::Fill),
    )
    .key("settings-advanced-section")
    .children((toggle, content))
    .into_any()
}

/// Label on the left, control on the right; stacks when narrow.
pub fn row(ui: Ui, label_key: &str, hint_key: Option<&str>, control: AnyView) -> Row {
    match hint_key {
        Some(key) => kit::row_marked(ui.now_t(label_key), ui.now_t(key), control),
        None => kit::row_text(ui.now_t(label_key), None, control),
    }
}

/// [`row`] with a status badge after its label.
pub fn row_status(
    ui: Ui,
    label_key: &str,
    hint_key: Option<&str>,
    badge: AnyView,
    control: AnyView,
) -> Row {
    row_status_text(ui, ui.now_t(label_key), hint_key, badge, control)
}

pub fn row_status_text(
    ui: Ui,
    label: String,
    hint_key: Option<&str>,
    badge: AnyView,
    control: AnyView,
) -> Row {
    kit::row_accessory(label, hint_key.map(|k| ui.now_t(k)), badge, control)
}

/// A help mark whose tooltip carries the detail a heading leaves out.
pub fn info_tip(ui: Ui, key: &str) -> AnyView {
    kit::hint_mark(ui.now_t(key))
}

/// [`row`] with a help button after its label.
pub fn row_tip(ui: Ui, label_key: &str, tip_key: &str, control: AnyView) -> Row {
    row(ui, label_key, Some(tip_key), control)
}

/// [`section_with`] whose title line ends in `tools`.
pub fn section_tools<V: IntoView>(
    ui: Ui,
    title_key: &str,
    tools: Vec<AnyView>,
    rows: Vec<(V, Shown)>,
) -> AnyView {
    kit::section_tools(ui.now_t(title_key), tools.into_any(), rows)
}

/// An icon tool that sends `msg`, named and tipped by `key`.
pub fn tool(
    ui: Ui,
    glyph: nana_ui::runtime::Icon,
    key: &str,
    msg: impl Fn() -> Msg + Send + 'static,
) -> AnyView {
    kit::tool(glyph, ui.now_t(key), msg)
}

/// [`row`] whose hint follows the settings.
pub fn row_live_hint(
    ui: Ui,
    label_key: &str,
    hint: impl Fn() -> Option<String> + Send + 'static,
    control: AnyView,
) -> Row {
    kit::row_hint_fn(ui.now_t(label_key), hint, control)
}

/// [`row`] whose hint and caution line under the row follow the signals they read.
pub fn row_live_notice(
    ui: Ui,
    label_key: &str,
    hint: impl Fn() -> Option<String> + Send + 'static,
    notice: impl Fn() -> Option<String> + Send + 'static,
    control: AnyView,
) -> Row {
    kit::row_notice_fn(ui.now_t(label_key), hint, notice, control)
}

/// A card's empty list as one row: what is missing on the left, the button
/// that adds it on the right.
pub fn empty_row(ui: Ui, text_key: &str, action: AnyView) -> Row {
    kit::line(hint(ui.now_t(text_key)), action)
}

/// A small button that sends `msg`.
pub fn button(ui: Ui, key: &str, msg: impl Fn() -> Msg + Send + 'static) -> AnyView {
    kit::button(ui.now_t(key), msg)
}

/// The view's call to action: [`button`] in the primary kind.
pub fn primary(ui: Ui, key: &str, msg: impl Fn() -> Msg + Send + 'static) -> AnyView {
    widget(
        Button::new(ui.now_t(key))
            .kind(ButtonKind::Primary)
            .size(ControlSize::Small),
    )
    .on_cx(move |_, _: &Activate, cx| cx.dispatch_program_all(msg()))
    .into_any()
}
