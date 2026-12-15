//! Settings building blocks: a section, a labelled row, and controls bound to
//! one settings field each.

use std::sync::{Arc, LazyLock};

use crate::i18n::Locale;
use nana_ui::ButtonKind;
use nana_ui::runtime::view::{
    AnyView, IntoView, collapse, disclosure_toggle, keyed, segmented_option, signal, widget,
};
use nana_ui::runtime::{
    Activate, Button, Chip, ChipDismissed, ColorChanged, FocusWithinChanged, NumberChanged,
    NumberInput, RangeField, RangeInput, SegmentedControl, SegmentedOptionChosen, Select,
    SelectChanged, SelectOption, Stack, StatusBadge, Switch, Text, TextChanged, TextInput,
    TextSubmitted, ToggleChanged,
};
use nana_ui_core::{AlignSpec, JustifySpec, LengthSpec};
use nana_ui_core::{ControlSize, StatusTone};
use nanatype_model::Rgba8;
use nanatype_settings::{ChatFilter, Settings};

use crate::msg::Msg;
use crate::output::OutputStatuses;
use crate::ui::{BliveFeedKind, I18N, LinkState, LinkStatus, Ui};

pub static ICON_PNG_B64: LazyLock<String> =
    LazyLock::new(|| crate::assets::base64(include_bytes!("../../../assets/tray-64.png")));

pub use crate::ui::controls::{confirm, confirm_icon, hint};

use crate::ui::kit;

pub use crate::ui::kit::{
    Row, Shown, Type, block, field, gap, icon, inset, lazy_shown_if, row_text, rows, shown_if,
};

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
///
/// The card insets nothing itself, so each row is a [`Row`] that brings its
/// own inset: a [`row`], a [`block`] for full-width content (a note, a
/// preview), or a [`kit::line`] for anything else (a list entry, an
/// action).
pub fn section<V: IntoView>(ui: Ui, title_key: &str, rows: Vec<V>) -> AnyView {
    section_with(ui, title_key, rows.into_iter().map(|r| (r, None)).collect())
}

/// [`section`] whose rows may hide dynamically.
pub fn section_with<V: IntoView>(ui: Ui, title_key: &str, rows: Vec<(V, Shown)>) -> AnyView {
    let title = (!title_key.is_empty()).then(|| ui.now_t(title_key));
    crate::ui::kit::section_titled(title, rows)
}

/// The rows that only mean something while a master toggle is on, for
/// [`section_with`]. They fold away together when disabled, so a switched-off
/// feature does not show a page of dead settings.
pub fn when_on<V: IntoView>(
    ui: Ui,
    enabled: impl Fn(&Settings) -> bool + Send + Sync + Copy + 'static,
    rows: Vec<V>,
) -> (Row, Shown) {
    shown_if(
        Row::inset(widget(Stack::column(0.0)).children(crate::ui::kit::rows(rows))),
        move || ui.settings.with(|s| enabled(s)),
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

/// An expandable Advanced settings section card, collapsed by default and
/// automatically expanded when `ui.settings_ui.advanced_open` is set (e.g. from search).
pub fn collapsible_advanced(ui: Ui, title_key: &str, body: impl IntoView) -> AnyView {
    let local_open = signal(ui.settings_ui.advanced_open.get_untracked());
    let expanded = move || local_open.get() || ui.settings_ui.advanced_open.get();
    // What activating the header does next, at its far end.
    let state = widget(
        Text::new(ui.now_t("settings-advanced-expand"))
            .style(Type::Caption.style())
            .color(nana_ui_core::SemanticColorRole::Muted),
    )
    .bind(move |t: &mut Text| {
        let k = if expanded() {
            "settings-advanced-collapse"
        } else {
            "settings-advanced-expand"
        };
        let next = I18N.t_in(ui.locale.get(), k);
        if t.value != next {
            t.value = next;
        }
    });
    // NanaUI's disclosure header: it carries the expanded state for
    // assistive technology and turns its chevron as the body opens.
    let toggle = keyed(
        "settings-advanced-toggle",
        disclosure_toggle(ui.now_t(title_key), expanded)
            .trailing(state)
            .on_toggle(move |next| {
                local_open.set(next);
                ui.settings_ui.advanced_open.set(next);
            }),
    );

    let header_card = widget(kit::card_frame(nana_ui_core::RadiusTier::Lg).width(LengthSpec::Fill))
        .children(block(toggle));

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

    widget(
        Stack::column(0.0)
            .gap_step(gap::step::CONTROL)
            .width(LengthSpec::Fill),
    )
    .key("settings-advanced-section")
    .children((header_card, content))
    .into_any()
}

/// Period of a connecting badge's breath (ms).
const PULSE_MS: u64 = 1200;

/// Whether any link badge on the visible page is breathing, so the settings
/// window needs frames for it.
pub fn links_pulsing(ui: Ui) -> bool {
    !ui.reduced_motion.get_untracked()
        && matches!(
            ui.settings_ui.page.get_untracked(),
            super::Page::DanmakuHistory | super::Page::StreamExtend
        )
        && (ui.status.links.with_untracked(|l| l.any_connecting())
            || ui.status.output.with_untracked(|o| o.any_connecting())
            || ui.chat.source.with_untracked(|c| c.any_connecting()))
}

/// A link's state as a dot-and-text badge: green connected, amber connecting
/// or waiting for access, red failed, grey off. Connecting breathes unless
/// motion is reduced.
pub fn link_badge(
    ui: Ui,
    get: impl Fn(&LinkStatus) -> &LinkState + Send + Sync + Copy + 'static,
) -> AnyView {
    state_badge(ui, move || ui.status.links.with(|s| get(s).clone()))
}

/// An output sender's state as a dot-and-text badge.
pub fn output_badge(
    ui: Ui,
    get: impl Fn(&OutputStatuses) -> &LinkState + Send + Sync + Clone + 'static,
) -> AnyView {
    state_badge(ui, move || ui.status.output.with(|s| get(s).clone()))
}

pub fn describe_link_state(locale: Locale, state: LinkState) -> (String, StatusTone) {
    match state {
        LinkState::Off => (I18N.t_in(locale, "int-status-off"), StatusTone::Neutral),
        LinkState::Connecting => (
            I18N.t_in(locale, "int-status-connecting"),
            StatusTone::Warning,
        ),
        LinkState::Connected(text) => (text, StatusTone::Success),
        LinkState::NeedsAuth => (
            I18N.t_in(locale, "int-status-needs-token"),
            StatusTone::Warning,
        ),
        LinkState::Error(text) => (text, StatusTone::Danger),
    }
}

/// A dot-and-text badge backed by any reactive [`LinkState`] reader.
pub fn state_badge(
    ui: Ui,
    read: impl Fn() -> LinkState + Send + Sync + Clone + 'static,
) -> AnyView {
    let read_conn = read.clone();
    let describe = move || describe_link_state(ui.locale.get(), read());
    breathing_badge(ui, describe, move || read_conn() == LinkState::Connecting)
}

/// The Bilibili switch's badge: whichever source carries its chat.
pub fn bilibili_badge(ui: Ui) -> AnyView {
    let get = move || {
        use nanatype_settings::{BilibiliLink, BilibiliSource};
        let b = ui.settings.with(|s| s.integrations.bilibili.clone());
        let no_link = b.enabled && b.source == BilibiliSource::Link;
        ui.chat.source.with(|cs| {
            let slot = match (&b.source, b.link) {
                (BilibiliSource::Comet, _) => cs.get(BliveFeedKind::Comet),
                (_, BilibiliLink::Laplace) => cs.get(BliveFeedKind::Laplace),
                (_, BilibiliLink::Blivechat) => cs.get(BliveFeedKind::Blivechat),
            };
            (slot.text.clone(), slot.link, no_link)
        })
    };
    let describe = move || {
        let locale = ui.locale.get();
        let (line, link, enabled_link) = get();
        let unconfigured = enabled_link
            && link == crate::ui::danmaku::Link::Off
            && (line.is_empty()
                || line == I18N.t_in(locale, "int-status-off")
                || line == I18N.t_in(locale, "chat-status-no-room"));
        let text = if unconfigured {
            I18N.t_in(locale, "chat-status-no-room")
        } else if line.is_empty() {
            I18N.t_in(locale, "int-status-off")
        } else {
            line
        };
        let tone = if unconfigured {
            StatusTone::Warning
        } else {
            link.tone().status()
        };
        (text, tone)
    };
    breathing_badge(ui, describe, move || {
        get().1 == crate::ui::danmaku::Link::Connecting
    })
}

/// The other platforms' badge: the 彗星号 connection while they are read.
pub fn comet_badge(ui: Ui) -> AnyView {
    chat_badge(ui, move || {
        if ui.settings.with(|s| s.integrations.comet.other_platforms) {
            ui.chat.source.with(|cs| {
                let slot = cs.get(BliveFeedKind::Comet);
                (slot.text.clone(), slot.link)
            })
        } else {
            (String::new(), crate::ui::danmaku::Link::Off)
        }
    })
}

fn chat_badge(
    ui: Ui,
    get: impl Fn() -> (String, crate::ui::danmaku::Link) + Send + Sync + Copy + 'static,
) -> AnyView {
    use crate::ui::danmaku::Link;
    let describe = move || {
        let locale = ui.locale.get();
        let (line, link) = get();
        let text = if line.is_empty() {
            I18N.t_in(locale, "int-status-off")
        } else {
            line
        };
        (text, link.tone().status())
    };
    breathing_badge(ui, describe, move || get().1 == Link::Connecting)
}

fn breathing_badge(
    ui: Ui,
    describe: impl Fn() -> (String, StatusTone) + Send + Sync + Clone + 'static,
    connecting: impl Fn() -> bool + Send + Sync + 'static,
) -> AnyView {
    // The badge is bound in place rather than swapped by `dynamic`: a
    // switching block builds its branch in a full-width column, which in a
    // shrink-width slot (the row's label accessory or a step row) would
    // expand across the line and squeeze its neighbours.
    let (text, tone) = describe();
    let describe_bind = describe.clone();
    let badge =
        widget(StatusBadge::new(text, tone).compact(true)).bind(move |b: &mut StatusBadge| {
            let (text, tone) = describe_bind();
            let text: Arc<str> = text.into();
            if b.label != text {
                b.label = text;
            }
            b.tone = tone;
        });
    // An idle link says nothing: its switch already shows it is off.
    widget(Stack::row(0.0).with_layout(|l| l.flex_shrink = Some(0.0)))
        .visible(move || describe().1 != StatusTone::Neutral)
        .bind(move |s: &mut Stack| {
            let connecting = connecting();
            let opacity = if connecting && !ui.reduced_motion.get() {
                let phase = (ui.settings_ui.pulse_ms.get() % PULSE_MS) as f32 / PULSE_MS as f32;
                let wave = 0.5 - 0.5 * (phase * std::f32::consts::TAU).cos();
                0.55 + 0.45 * wave
            } else {
                1.0
            };
            crate::ui::restyle(s, |l| l.opacity = Some(opacity));
        })
        .children(badge)
        .into_any()
}

/// Label on the left, control on the right; stacks when narrow. What the
/// setting does (`hint_key`) sits behind a help button after the label, so
/// the row stays one line.
pub fn row(ui: Ui, label_key: &str, hint_key: Option<&str>, control: AnyView) -> Row {
    match hint_key {
        Some(key) => kit::row_marked(ui.now_t(label_key), ui.now_t(key), control),
        None => row_text(ui.now_t(label_key), None, control),
    }
}

/// [`row`] with a status badge after its label (and any help button), so the
/// badge stays with the name while the control sits by itself on the right.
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

/// [`row`] with a help button after its label, for detail worth a look
/// without taking a line of its own.
pub fn row_tip(ui: Ui, label_key: &str, tip_key: &str, control: AnyView) -> Row {
    row(ui, label_key, Some(tip_key), control)
}

/// [`section_with`] whose title line ends in `tools`: the group's own
/// actions as icons ([`tool`]).
pub fn section_tools<V: IntoView>(
    ui: Ui,
    title_key: &str,
    tools: Vec<AnyView>,
    rows: Vec<(V, Shown)>,
) -> AnyView {
    kit::section_tools(ui.now_t(title_key), tools.into_any(), rows)
}

/// An icon tool that sends `msg`, named and tipped by `key`: a group's
/// action on its title line, or a row's at its end.
pub fn tool(
    ui: Ui,
    glyph: nana_ui::runtime::Icon,
    key: &str,
    msg: impl Fn() -> Msg + Send + 'static,
) -> AnyView {
    kit::tool(glyph, ui.now_t(key), msg)
}

/// [`row`] whose hint follows the settings (it is re-read on every change).
pub fn row_live_hint(
    ui: Ui,
    label_key: &str,
    hint: impl Fn() -> Option<String> + Send + 'static,
    control: AnyView,
) -> Row {
    crate::ui::kit::row_hint_fn(ui.now_t(label_key), hint, control)
}

/// [`row`] whose hint and caution line under the row follow the signals they read.
pub fn row_live_notice(
    ui: Ui,
    label_key: &str,
    hint: impl Fn() -> Option<String> + Send + 'static,
    notice: impl Fn() -> Option<String> + Send + 'static,
    control: AnyView,
) -> Row {
    crate::ui::kit::row_notice_fn(ui.now_t(label_key), hint, notice, control)
}

/// Four-kind chat filter chip row (`text`, `super_chat`, `gift`, `member`).
pub fn chat_filter_chips(
    ui: Ui,
    read: fn(&Settings) -> &ChatFilter,
    write: fn(&mut Settings) -> &mut ChatFilter,
) -> AnyView {
    type Kind = (
        &'static str,
        fn(&ChatFilter) -> bool,
        fn(&mut ChatFilter, bool),
    );
    const KINDS: [Kind; 4] = [
        ("chat-filter-text", |f| f.text, |f, v| f.text = v),
        (
            "chat-filter-super-chat",
            |f| f.super_chat,
            |f, v| f.super_chat = v,
        ),
        ("chat-filter-gift", |f| f.gift, |f, v| f.gift = v),
        ("chat-filter-member", |f| f.member, |f, v| f.member = v),
    ];
    let chips: Vec<AnyView> = KINDS
        .into_iter()
        .map(|(key, get, set)| {
            widget(
                Chip::new(ui.now_t(key))
                    .selected(get(read(&ui.settings.get_untracked())))
                    .size(ControlSize::Small),
            )
            .bind(move |c: &mut Chip| c.selected = ui.settings.with(|s| get(read(s))))
            .on_cx(move |_, _: &Activate, cx| {
                let v = !ui.settings.with_untracked(|s| get(read(s)));
                cx.dispatch_program_all(edit(move |s| set(write(s), v)));
            })
            .into_any()
        })
        .collect();
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::TIGHT)
            .wrap(true)
            .align(AlignSpec::Center)
            .justify(JustifySpec::End),
    )
    .children(chips)
    .into_any()
}

/// Split what was typed into terms: one per line, or separated by commas
/// or the ideographic comma.
pub fn split_terms(text: &str) -> impl Iterator<Item = &str> {
    text.split(['\n', ',', '，', '、'])
        .map(str::trim)
        .filter(|w| !w.is_empty())
}

pub fn term_add_field(
    ui: Ui,
    placeholder_key: &str,
    max_chars: usize,
    fill_end: bool,
    on_add: impl Fn(String) -> Msg + Send + Sync + Copy + 'static,
) -> AnyView {
    let draft = signal(String::new());
    let add = move || {
        let text = draft.get_untracked();
        draft.set(String::new());
        on_add(text)
    };
    let mut row = Stack::row(0.0)
        .gap_step(gap::step::CONTROL)
        .wrap(true)
        .align(AlignSpec::Center);
    let mut input_wrap = Stack::row(0.0).width(LengthSpec::Px(field::MD));
    if fill_end {
        row = row
            .justify(JustifySpec::End)
            .shrink(1.0)
            .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0)));
        input_wrap = input_wrap
            .shrink(1.0)
            .with_layout(|l| l.min_width = Some(LengthSpec::Px(field::SM)));
    }
    widget(row)
        .children((
            widget(input_wrap).children(
                widget(
                    crate::ui::kit::text_input("")
                        .placeholder(ui.now_t(placeholder_key))
                        .size(ControlSize::Small),
                )
                .bind(move |input: &mut TextInput| {
                    let text = draft.get();
                    if input.state.value.as_ref() != text.as_str() {
                        input.state.replace_value(text);
                    }
                })
                .on(move |e: &TextChanged| draft.set(e.value.chars().take(max_chars).collect()))
                .on_cx(move |_, _: &TextSubmitted, cx| cx.dispatch_program_all(add())),
            ),
            button(ui, "text-match-add-button", add),
        ))
        .into_any()
}

pub fn dismissible_term_chips(
    ui: Ui,
    list: &[String],
    limit: Option<usize>,
    on_remove: impl Fn(&mut Settings, &str) + Send + Sync + Copy + 'static,
) -> AnyView {
    let remove = ui.now_t("text-match-remove");
    let count = limit.unwrap_or(list.len());
    let chips: Vec<AnyView> = list
        .iter()
        .take(count)
        .map(|word| {
            let gone = word.clone();
            widget(
                Chip::new(word.as_str())
                    .dismissible(true)
                    .close_label(remove.clone())
                    .size(ControlSize::Small),
            )
            .on_cx(move |_, _: &ChipDismissed, cx| {
                let gone = gone.clone();
                cx.dispatch_program_all(edit(move |s| on_remove(s, &gone)))
            })
            .into_any()
        })
        .collect();
    let mut row = Stack::row(0.0).gap_step(gap::step::TIGHT).wrap(true);
    if limit.is_some() {
        row = row.width(LengthSpec::Fill);
    }
    widget(row).children(chips).into_any()
}

/// How a setting of type `T` is read and written.
pub type Bound<T> = (fn(&Settings) -> T, fn(&mut Settings, T));

/// A host and its port on one line: `host : port`.
pub fn address(ui: Ui, host: Bound<String>, port_of: Bound<u16>) -> AnyView {
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::TIGHT)
            .align(AlignSpec::Center),
    )
    .children((
        code_text(ui, "127.0.0.1".into(), field::SM, host.0, host.1),
        widget(Type::Caption.text(":")),
        port(ui, port_of.0, port_of.1),
    ))
    .into_any()
}

/// A card's empty list as one row: what is missing on the left, the button
/// that adds it on the right.
pub fn empty_row(ui: Ui, text_key: &str, action: AnyView) -> Row {
    kit::line(hint(ui.now_t(text_key)), action)
}

/// A small button that sends `msg`.
pub fn button(ui: Ui, key: &str, msg: impl Fn() -> Msg + Send + 'static) -> AnyView {
    crate::ui::kit::button(ui.now_t(key), msg)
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

pub fn edit(f: impl FnOnce(&mut Settings) + Send + 'static) -> Msg {
    Msg::Edit(Box::new(f))
}

pub fn switch(
    ui: Ui,
    get: impl Fn(&Settings) -> bool + Send + Sync + 'static,
    set: impl Fn(&mut Settings, bool) + Send + Sync + Clone + 'static,
) -> AnyView {
    widget(kit::compact_switch(get(&ui.settings.get_untracked())))
        .bind(move |s: &mut Switch| s.checked = ui.settings.with(|x| get(x)))
        .on_cx(move |_, e: &ToggleChanged, cx| {
            let v = e.checked;
            let set = set.clone();
            cx.dispatch_program_all(edit(move |s| set(s, v)));
        })
        .into_any()
}

/// A select whose options are `(value, label)`.
pub fn select(
    ui: Ui,
    options: Vec<(String, String)>,
    get: impl Fn(&Settings) -> String + Send + Sync + Copy + 'static,
    set: impl Fn(&mut Settings, &str) + Send + Sync + Copy + 'static,
) -> AnyView {
    select_width(ui, field::MD, options, get, set)
}

/// [`select`] at a given width token (such as [`field::LG`] for longer labels).
pub fn select_width(
    ui: Ui,
    width: f32,
    options: Vec<(String, String)>,
    get: impl Fn(&Settings) -> String + Send + Sync + Copy + 'static,
    set: impl Fn(&mut Settings, &str) + Send + Sync + Copy + 'static,
) -> AnyView {
    let opts: Vec<SelectOption> = options
        .iter()
        .map(|(v, l)| SelectOption::new(v.clone(), l.clone()))
        .collect();
    widget(Stack::row(0.0).width(LengthSpec::Px(width)))
        .children(
            widget(
                Select::new(Some(get(&ui.settings.get_untracked())))
                    .options(opts)
                    .size(ControlSize::Small),
            )
            .bind(move |s: &mut Select| {
                let v: Arc<str> = ui.settings.with(|x| get(x)).into();
                if s.value.as_ref() != Some(&v) {
                    s.value = Some(v);
                }
            })
            .on_cx(move |_, e: &SelectChanged, cx| {
                let v = e.value.to_string();
                cx.dispatch_program_all(edit(move |s| set(s, &v)));
            }),
        )
        .into_any()
}

/// [`select`] whose options are re-read as the signals they read change
/// (a list another program gives).
pub fn live_select(
    ui: Ui,
    options: impl Fn() -> Vec<(String, String)> + Send + Sync + 'static,
    get: impl Fn(&Settings) -> String + Send + Sync + 'static,
    set: impl Fn(&mut Settings, &str) + Send + Sync + Clone + 'static,
) -> AnyView {
    let cached = signal(Vec::<(String, String)>::new());
    let initial_raw = options();
    let initial: Vec<SelectOption> = initial_raw
        .iter()
        .map(|(v, l)| SelectOption::new(v.clone(), l.clone()))
        .collect();
    cached.set(initial_raw);
    widget(Stack::row(0.0).width(LengthSpec::Px(field::MD)))
        .children(
            widget(
                Select::new(Some(get(&ui.settings.get_untracked())))
                    .options(initial)
                    .size(ControlSize::Small),
            )
            .bind(move |s: &mut Select| {
                let raw = options();
                if cached.with_untracked(|prev| prev.as_slice() != raw.as_slice()) {
                    cached.set(raw.clone());
                    s.options = raw
                        .into_iter()
                        .map(|(v, l)| SelectOption::new(v, l))
                        .collect();
                }
                let v: Arc<str> = ui.settings.with(|x| get(x)).into();
                if s.value.as_ref() != Some(&v) {
                    s.value = Some(v);
                }
            })
            .on_cx(move |_, e: &SelectChanged, cx| {
                let v = e.value.to_string();
                let set = set.clone();
                cx.dispatch_program_all(edit(move |s| set(s, &v)));
            }),
        )
        .into_any()
}

pub fn select_keys(ui: Ui, options: &[(&'static str, &'static str)]) -> Vec<(String, String)> {
    let locale = ui.locale.get_untracked();
    options
        .iter()
        .map(|(v, k)| ((*v).to_owned(), I18N.t_in(locale, k)))
        .collect()
}

/// A unit's word in `locale`: "s" and "ms" are localised, a sign ("%",
/// "×") or an empty unit is as it is.
fn unit_word(locale: Locale, unit: &str) -> String {
    match unit {
        "s" => I18N.t_in(locale, "unit-seconds"),
        "ms" => I18N.t_in(locale, "unit-ms"),
        _ => unit.to_owned(),
    }
}

/// Height of a settings slider's box, and so of its value capsule: a
/// caption-sized capsule, under the rows' other small controls.
const THUMB_H: f32 = 18.0;

/// `range` at the small control size with a capsule [`THUMB_H`] tall, so
/// the reading sits in the row like NanaType's other small controls.
pub fn compact_thumb(range: RangeField) -> RangeField {
    let mut range = range.size(ControlSize::Small);
    let l = Arc::make_mut(&mut range.style.layout);
    l.height = Some(LengthSpec::Px(THUMB_H));
    l.min_height = Some(LengthSpec::Px(THUMB_H));
    l.padding_top = Some(LengthSpec::Px(0.0));
    l.padding_bottom = Some(LengthSpec::Px(0.0));
    range
}

/// A slider over one settings field: the reading, with its unit, inside a
/// wide thumb and the range's ends either side of the track; Alt/⌥ drags
/// finely and a click on the thumb types a value. It ends in 恢复默认,
/// dimmed while the field holds its default.
pub fn slider(
    ui: Ui,
    range: (f64, f64, f64),
    unit: &'static str,
    get: impl Fn(&Settings) -> f64 + Send + Sync + Copy + 'static,
    set: impl Fn(&mut Settings, f64) + Send + Sync + Copy + 'static,
) -> AnyView {
    value_slider(ui, range, unit, 1.0, get, set)
}

/// A 0–1 value shown as a percentage.
pub fn percent(ui: Ui, get: fn(&Settings) -> f64, set: fn(&mut Settings, f64)) -> AnyView {
    value_slider(ui, (0.0, 100.0, 1.0), "%", 100.0, get, set)
}

/// A 0–1 value shown as a percentage with custom `[min_pct, max_pct]` bounds.
pub fn percent_range(
    ui: Ui,
    min_pct: f64,
    max_pct: f64,
    get: fn(&Settings) -> f64,
    set: fn(&mut Settings, f64),
) -> AnyView {
    value_slider(ui, (min_pct, max_pct, 1.0), "%", 100.0, get, set)
}

/// [`slider`] reading the field times `scale` (a 0–1 field as 0–100%).
fn value_slider(
    ui: Ui,
    range: (f64, f64, f64),
    unit: &'static str,
    scale: f64,
    get: impl Fn(&Settings) -> f64 + Send + Sync + Copy + 'static,
    set: impl Fn(&mut Settings, f64) + Send + Sync + Copy + 'static,
) -> AnyView {
    let (min, max, step) = range;
    let shown = move |s: &Settings| (get(s) * scale).clamp(min, max);
    let default = shown(&Settings::default());
    widget(Stack::row(0.0).width(LengthSpec::Px(field::MD)))
        .children(
            widget(Stack::row(0.0).grow(1.0).shrink(1.0)).children(
                widget(compact_thumb(
                    RangeField::new(shown(&ui.settings.get_untracked()), min, max, step)
                        .value_thumb(true)
                        .show_bounds(true)
                        .unit(unit_word(ui.locale.get_untracked(), unit))
                        .default_value(Some(default))
                        .show_label(false),
                ))
                .bind(move |r: &mut RangeField| {
                    let v = ui.settings.with(|s| shown(s));
                    if (r.value - v).abs() > f64::EPSILON {
                        r.value = v;
                    }
                    let word = unit_word(ui.locale.get(), unit);
                    if r.unit.as_deref().unwrap_or("") != word {
                        r.unit = (!word.is_empty()).then(|| word.into());
                    }
                })
                .on_cx(move |_, e: &RangeInput, cx| {
                    let v = e.value / scale;
                    cx.dispatch_program_all(edit(move |s| set(s, v)));
                }),
            ),
        )
        .into_any()
}

/// A choice among a few short options, all in view: a segmented control.
pub fn segmented(
    ui: Ui,
    options: Vec<(String, String)>,
    get: impl Fn(&Settings) -> String + Send + Sync + Copy + 'static,
    set: impl Fn(&mut Settings, &str) + Send + Sync + Copy + 'static,
) -> AnyView {
    let opts: Vec<AnyView> = options
        .into_iter()
        .map(|(value, text)| {
            let current = value.clone();
            segmented_option(text)
                .selected(move || ui.settings.with(|s| get(s)) == current)
                .on_cx(move |_, _: &SegmentedOptionChosen, cx| {
                    let v = value.clone();
                    cx.dispatch_program_all(edit(move |s| set(s, &v)));
                })
                .into_any()
        })
        .collect();
    widget(SegmentedControl::new().size(ControlSize::Small))
        .children(opts)
        .into_any()
}

pub fn number(
    ui: Ui,
    range: (f64, f64),
    get: fn(&Settings) -> f64,
    set: fn(&mut Settings, f64),
) -> AnyView {
    number_field(ui, range, None, get, set)
}

/// [`number`] with its unit (the `unit_key` message) drawn after the
/// number, so the label names only the quantity.
pub fn number_unit(
    ui: Ui,
    range: (f64, f64),
    unit_key: &str,
    get: fn(&Settings) -> f64,
    set: fn(&mut Settings, f64),
) -> AnyView {
    number_field(ui, range, Some(ui.now_t(unit_key)), get, set)
}

fn number_field(
    ui: Ui,
    range: (f64, f64),
    unit: Option<String>,
    get: fn(&Settings) -> f64,
    set: fn(&mut Settings, f64),
) -> AnyView {
    let focused = signal(false);
    widget(
        Stack::row(0.0)
            .width(LengthSpec::Px(field::SM))
            .with_layout(crate::ui::tnum),
    )
    .children(
        widget({
            let mut n = kit::number_input(get(&ui.settings.get_untracked()))
                .range(range.0, range.1)
                .size(ControlSize::Small);
            if let Some(unit) = unit {
                n = n.unit(unit);
            }
            crate::ui::tnum(Arc::make_mut(&mut n.style.layout));
            n
        })
        .on(move |e: &FocusWithinChanged| {
            focused.set_if_changed(e.focused);
        })
        .bind(move |n: &mut NumberInput| {
            let want = ui.settings.with(|s| get(s));
            if !focused.get() {
                n.assign(want);
            }
        })
        .on_cx(move |_, e: &NumberChanged, cx| {
            let v = e.value;
            cx.dispatch_program_all(edit(move |s| set(s, v)));
        }),
    )
    .into_any()
}

/// A port: a short field without steppers, in the mono role. Text that is
/// not a port number (yet) is left unsaved.
pub fn port(
    ui: Ui,
    get: impl Fn(&Settings) -> u16 + Send + Sync + Copy + 'static,
    set: impl Fn(&mut Settings, u16) + Send + Sync + Copy + 'static,
) -> AnyView {
    let focused = signal(false);
    widget(
        Stack::row(0.0)
            .width(LengthSpec::Px(field::XS))
            .with_layout(crate::ui::mono),
    )
    .children(
        widget({
            let mut input = kit::text_input(get(&ui.settings.get_untracked()).to_string())
                .size(ControlSize::Small);
            crate::ui::mono(Arc::make_mut(&mut input.style.layout));
            input
        })
        .on(move |e: &FocusWithinChanged| {
            focused.set_if_changed(e.focused);
        })
        .bind(move |input: &mut TextInput| {
            let want = ui.settings.with(|s| get(s)).to_string();
            if !focused.get() && input.state.value.as_ref() != want.as_str() {
                input.state.replace_value(want);
            }
        })
        .on_cx(move |_, e: &TextChanged, cx| {
            if let Ok(v) = e.value.trim().parse::<u16>()
                && v > 0
            {
                cx.dispatch_program_all(edit(move |s| set(s, v)));
            }
        }),
    )
    .into_any()
}

pub fn text(
    ui: Ui,
    placeholder: String,
    width: f32,
    get: impl Fn(&Settings) -> String + Send + Sync + Copy + 'static,
    set: impl Fn(&mut Settings, String) + Send + Sync + Copy + 'static,
) -> AnyView {
    text_field(ui, placeholder, width, false, get, set)
}

/// [`text`] for a value typed literally (a host, an OSC address), in the
/// mono role.
pub fn code_text(
    ui: Ui,
    placeholder: String,
    width: f32,
    get: impl Fn(&Settings) -> String + Send + Sync + Copy + 'static,
    set: impl Fn(&mut Settings, String) + Send + Sync + Copy + 'static,
) -> AnyView {
    text_field(ui, placeholder, width, true, get, set)
}

fn text_field(
    ui: Ui,
    placeholder: String,
    width: f32,
    code: bool,
    get: impl Fn(&Settings) -> String + Send + Sync + Copy + 'static,
    set: impl Fn(&mut Settings, String) + Send + Sync + Copy + 'static,
) -> AnyView {
    let focused = signal(false);
    widget(
        Stack::row(0.0)
            .width(LengthSpec::Px(width))
            .with_layout(|l| {
                if code {
                    crate::ui::mono(l);
                }
            }),
    )
    .children(
        widget({
            let mut input = kit::text_input(get(&ui.settings.get_untracked()))
                .placeholder(placeholder)
                .size(ControlSize::Small);
            if code {
                crate::ui::mono(Arc::make_mut(&mut input.style.layout));
            }
            input
        })
        .on(move |e: &FocusWithinChanged| {
            focused.set_if_changed(e.focused);
        })
        .bind(move |input: &mut TextInput| {
            let want = ui.settings.with(|s| get(s));
            if !focused.get() && input.state.value.as_ref() != want.as_str() {
                input.state.replace_value(want);
            }
        })
        .on_cx(move |_, e: &TextChanged, cx| {
            let v = e.value.to_string();
            cx.dispatch_program_all(edit(move |s| set(s, v)));
        }),
    )
    .into_any()
}

/// A colour well and its hex value; the hex is in the mono role.
pub fn color(
    ui: Ui,
    fallback: impl Fn(&nanatype_theme::Skin) -> Rgba8 + Send + Sync + Copy + 'static,
    get: fn(&Settings) -> Option<Rgba8>,
    set: fn(&mut Settings, Option<Rgba8>),
) -> AnyView {
    let default = ui.skin.with_untracked(|sk| fallback(sk));
    let start = get(&ui.settings.get_untracked()).unwrap_or(default);
    widget(
        Stack::row(0.0)
            .width(LengthSpec::Px(field::MD))
            .with_layout(crate::ui::mono),
    )
    .children(
        kit::color_field(start, None, move || {
            let default = ui.skin.with(|sk| fallback(sk));
            ui.settings.with(|s| get(s)).unwrap_or(default)
        })
        .on_cx(move |_, e: &ColorChanged, cx| {
            let c = crate::skin_theme::rgba8_from_f32(e.value);
            cx.dispatch_program_all(edit(move |s| set(s, Some(c))));
        }),
    )
    .into_any()
}
