use std::sync::Arc;

use nana_ui::runtime::view::{AnyView, IntoView, segmented_option, signal, widget};
use nana_ui::runtime::{
    Activate, Chip, ChipDismissed, ColorChanged, FocusWithinChanged, NumberChanged, NumberInput,
    RangeField, RangeInput, SegmentedControl, SegmentedOptionChosen, Select, SelectChanged,
    SelectOption, Stack, Switch, TextChanged, TextInput, TextSubmitted, ToggleChanged,
};
use nana_ui_core::{AlignSpec, ControlSize, JustifySpec, LengthSpec};
use nanatype_model::Rgba8;
use nanatype_settings::{ChatFilter, Settings};

use super::layout::button;
use crate::i18n::Locale;
use crate::msg::{ChatFilterField, ChatFilterTarget, Msg, SettingsMsg};
use crate::ui::kit::{self, Type, field, gap};
use crate::ui::{I18N, Ui};

/// Four-kind chat filter chip row (`text`, `super_chat`, `gift`, `member`).
pub fn chat_filter_chips(
    ui: Ui,
    read: fn(&Settings) -> &ChatFilter,
    target: ChatFilterTarget,
) -> AnyView {
    type Kind = (&'static str, ChatFilterField, fn(&ChatFilter) -> bool);
    const KINDS: [Kind; 4] = [
        ("chat-filter-text", ChatFilterField::Text, |f| f.text),
        ("chat-filter-super-chat", ChatFilterField::SuperChat, |f| {
            f.super_chat
        }),
        ("chat-filter-gift", ChatFilterField::Gift, |f| f.gift),
        ("chat-filter-member", ChatFilterField::Member, |f| f.member),
    ];
    let chips: Vec<AnyView> = KINDS
        .into_iter()
        .map(|(key, field, get)| {
            widget(
                Chip::new(ui.now_t(key))
                    .selected(get(read(&ui.chrome.settings.get_untracked())))
                    .size(ControlSize::Small),
            )
            .bind(move |c: &mut Chip| c.selected = ui.chrome.settings.with(|s| get(read(s))))
            .on_cx(move |_, _: &Activate, cx| {
                let enabled = !ui.chrome.settings.with_untracked(|s| get(read(s)));
                cx.dispatch_program_all(Msg::Settings(SettingsMsg::SetChatFilterField {
                    target,
                    field,
                    enabled,
                }));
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
                    kit::text_input("")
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
    on_remove: impl Fn(String) -> SettingsMsg + Send + Sync + Copy + 'static,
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
                cx.dispatch_program_all(Msg::Settings(on_remove(gone.clone())))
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

/// How a setting of type `T` is read and dispatched.
pub type Bound<T> = (fn(&Settings) -> T, fn(T) -> SettingsMsg);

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

pub fn switch(
    ui: Ui,
    get: impl Fn(&Settings) -> bool + Send + Sync + 'static,
    msg: impl Fn(bool) -> SettingsMsg + Send + Sync + Clone + 'static,
) -> AnyView {
    widget(kit::compact_switch(get(&ui
        .chrome
        .settings
        .get_untracked())))
    .bind(move |s: &mut Switch| s.checked = ui.chrome.settings.with(|x| get(x)))
    .on_cx(move |_, e: &ToggleChanged, cx| {
        cx.dispatch_program_all(Msg::Settings(msg(e.checked)));
    })
    .into_any()
}

/// A select whose options are `(value, label)`.
pub fn select(
    ui: Ui,
    options: Vec<(String, String)>,
    get: impl Fn(&Settings) -> String + Send + Sync + Copy + 'static,
    msg: impl Fn(&str) -> SettingsMsg + Send + Sync + Copy + 'static,
) -> AnyView {
    select_width(ui, field::MD, options, get, msg)
}

/// [`select`] at a given width token (such as [`field::LG`] for longer labels).
pub fn select_width(
    ui: Ui,
    width: f32,
    options: Vec<(String, String)>,
    get: impl Fn(&Settings) -> String + Send + Sync + Copy + 'static,
    msg: impl Fn(&str) -> SettingsMsg + Send + Sync + Copy + 'static,
) -> AnyView {
    let opts: Vec<SelectOption> = options
        .iter()
        .map(|(v, l)| SelectOption::new(v.clone(), l.clone()))
        .collect();
    widget(Stack::row(0.0).width(LengthSpec::Px(width)))
        .children(
            widget(
                Select::new(Some(get(&ui.chrome.settings.get_untracked())))
                    .options(opts)
                    .size(ControlSize::Small),
            )
            .bind(move |s: &mut Select| {
                let v: Arc<str> = ui.chrome.settings.with(|x| get(x)).into();
                if s.value.as_ref() != Some(&v) {
                    s.value = Some(v);
                }
            })
            .on_cx(move |_, e: &SelectChanged, cx| {
                cx.dispatch_program_all(Msg::Settings(msg(&e.value)));
            }),
        )
        .into_any()
}

/// [`select`] whose options are re-read as the signals they read change.
pub fn live_select(
    ui: Ui,
    options: impl Fn() -> Vec<(String, String)> + Send + Sync + 'static,
    get: impl Fn(&Settings) -> String + Send + Sync + 'static,
    msg: impl Fn(&str) -> SettingsMsg + Send + Sync + Clone + 'static,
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
                Select::new(Some(get(&ui.chrome.settings.get_untracked())))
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
                let v: Arc<str> = ui.chrome.settings.with(|x| get(x)).into();
                if s.value.as_ref() != Some(&v) {
                    s.value = Some(v);
                }
            })
            .on_cx(move |_, e: &SelectChanged, cx| {
                cx.dispatch_program_all(Msg::Settings(msg(&e.value)));
            }),
        )
        .into_any()
}

pub fn select_keys(ui: Ui, options: &[(&'static str, &'static str)]) -> Vec<(String, String)> {
    let locale = ui.chrome.locale.get_untracked();
    options
        .iter()
        .map(|(v, k)| ((*v).to_owned(), I18N.t_in(locale, k)))
        .collect()
}

fn unit_word(locale: Locale, unit: &str) -> String {
    match unit {
        "s" => I18N.t_in(locale, "unit-seconds"),
        "ms" => I18N.t_in(locale, "unit-ms"),
        _ => unit.to_owned(),
    }
}

pub fn compact_thumb(range: RangeField) -> RangeField {
    kit::compact_range(range)
}

pub fn slider(
    ui: Ui,
    range: (f64, f64, f64),
    unit: &'static str,
    get: impl Fn(&Settings) -> f64 + Send + Sync + Copy + 'static,
    msg: impl Fn(f64) -> SettingsMsg + Send + Sync + Copy + 'static,
) -> AnyView {
    value_slider(ui, range, unit, 1.0, get, msg)
}

pub fn percent(ui: Ui, get: fn(&Settings) -> f64, msg: fn(f32) -> SettingsMsg) -> AnyView {
    value_slider(ui, (0.0, 100.0, 1.0), "%", 100.0, get, move |v| {
        msg(v as f32)
    })
}

pub fn percent_range(
    ui: Ui,
    min_pct: f64,
    max_pct: f64,
    get: fn(&Settings) -> f64,
    msg: fn(f32) -> SettingsMsg,
) -> AnyView {
    value_slider(ui, (min_pct, max_pct, 1.0), "%", 100.0, get, move |v| {
        msg(v as f32)
    })
}

fn value_slider(
    ui: Ui,
    range: (f64, f64, f64),
    unit: &'static str,
    scale: f64,
    get: impl Fn(&Settings) -> f64 + Send + Sync + Copy + 'static,
    msg: impl Fn(f64) -> SettingsMsg + Send + Sync + Copy + 'static,
) -> AnyView {
    let (min, max, step) = range;
    let shown = move |s: &Settings| (get(s) * scale).clamp(min, max);
    let default = shown(&Settings::default());
    widget(Stack::row(0.0).width(LengthSpec::Px(field::MD)))
        .children(
            widget(Stack::row(0.0).grow(1.0).shrink(1.0)).children(
                widget(compact_thumb(
                    RangeField::new(shown(&ui.chrome.settings.get_untracked()), min, max, step)
                        .value_thumb(true)
                        .show_bounds(true)
                        .unit(unit_word(ui.chrome.locale.get_untracked(), unit))
                        .default_value(Some(default))
                        .show_label(false),
                ))
                .bind(move |r: &mut RangeField| {
                    let v = ui.chrome.settings.with(|s| shown(s));
                    if (r.value - v).abs() > f64::EPSILON {
                        r.value = v;
                    }
                    let word = unit_word(ui.chrome.locale.get(), unit);
                    if r.unit.as_deref().unwrap_or("") != word {
                        r.unit = (!word.is_empty()).then(|| word.into());
                    }
                })
                .on_cx(move |_, e: &RangeInput, cx| {
                    cx.dispatch_program_all(Msg::Settings(msg(e.value / scale)));
                }),
            ),
        )
        .into_any()
}

pub fn segmented(
    ui: Ui,
    options: Vec<(String, String)>,
    get: impl Fn(&Settings) -> String + Send + Sync + Copy + 'static,
    msg: impl Fn(&str) -> SettingsMsg + Send + Sync + Copy + 'static,
) -> AnyView {
    let opts: Vec<AnyView> = options
        .into_iter()
        .map(|(value, text)| {
            let current = value.clone();
            segmented_option(text)
                .selected(move || ui.chrome.settings.with(|s| get(s)) == current)
                .on_cx(move |_, _: &SegmentedOptionChosen, cx| {
                    cx.dispatch_program_all(Msg::Settings(msg(&value)));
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
    msg: fn(f64) -> SettingsMsg,
) -> AnyView {
    number_field(ui, range, None, get, msg)
}

pub fn number_unit(
    ui: Ui,
    range: (f64, f64),
    unit_key: &str,
    get: fn(&Settings) -> f64,
    msg: fn(f64) -> SettingsMsg,
) -> AnyView {
    number_field(ui, range, Some(ui.now_t(unit_key)), get, msg)
}

fn number_field(
    ui: Ui,
    range: (f64, f64),
    unit: Option<String>,
    get: fn(&Settings) -> f64,
    msg: fn(f64) -> SettingsMsg,
) -> AnyView {
    let focused = signal(false);
    widget(
        Stack::row(0.0)
            .width(LengthSpec::Px(field::SM))
            .with_layout(crate::ui::tnum),
    )
    .children(
        widget({
            let mut n = kit::number_input(get(&ui.chrome.settings.get_untracked()))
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
            let want = ui.chrome.settings.with(|s| get(s));
            if !focused.get() {
                n.assign(want);
            }
        })
        .on_cx(move |_, e: &NumberChanged, cx| {
            cx.dispatch_program_all(Msg::Settings(msg(e.value)));
        }),
    )
    .into_any()
}

pub fn port(
    ui: Ui,
    get: impl Fn(&Settings) -> u16 + Send + Sync + Copy + 'static,
    msg: impl Fn(u16) -> SettingsMsg + Send + Sync + Copy + 'static,
) -> AnyView {
    let focused = signal(false);
    widget(
        Stack::row(0.0)
            .width(LengthSpec::Px(field::XS))
            .with_layout(crate::ui::mono),
    )
    .children(
        widget({
            let mut input = kit::text_input(get(&ui.chrome.settings.get_untracked()).to_string())
                .size(ControlSize::Small);
            crate::ui::mono(Arc::make_mut(&mut input.style.layout));
            input
        })
        .on(move |e: &FocusWithinChanged| {
            focused.set_if_changed(e.focused);
        })
        .bind(move |input: &mut TextInput| {
            let want = ui.chrome.settings.with(|s| get(s)).to_string();
            if !focused.get() && input.state.value.as_ref() != want.as_str() {
                input.state.replace_value(want);
            }
        })
        .on_cx(move |_, e: &TextChanged, cx| {
            if let Ok(v) = e.value.trim().parse::<u16>()
                && v > 0
            {
                cx.dispatch_program_all(Msg::Settings(msg(v)));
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
    msg: impl Fn(String) -> SettingsMsg + Send + Sync + Copy + 'static,
) -> AnyView {
    text_field(ui, placeholder, width, false, get, msg)
}

pub fn code_text(
    ui: Ui,
    placeholder: String,
    width: f32,
    get: impl Fn(&Settings) -> String + Send + Sync + Copy + 'static,
    msg: impl Fn(String) -> SettingsMsg + Send + Sync + Copy + 'static,
) -> AnyView {
    text_field(ui, placeholder, width, true, get, msg)
}

fn text_field(
    ui: Ui,
    placeholder: String,
    width: f32,
    code: bool,
    get: impl Fn(&Settings) -> String + Send + Sync + Copy + 'static,
    msg: impl Fn(String) -> SettingsMsg + Send + Sync + Copy + 'static,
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
            let mut input = kit::text_input(get(&ui.chrome.settings.get_untracked()))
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
            let want = ui.chrome.settings.with(|s| get(s));
            if !focused.get() && input.state.value.as_ref() != want.as_str() {
                input.state.replace_value(want);
            }
        })
        .on_cx(move |_, e: &TextChanged, cx| {
            cx.dispatch_program_all(Msg::Settings(msg(e.value.to_string())));
        }),
    )
    .into_any()
}

pub fn color(
    ui: Ui,
    fallback: impl Fn(&nanatype_skin::Skin) -> Rgba8 + Send + Sync + Copy + 'static,
    get: fn(&Settings) -> Option<Rgba8>,
    msg: fn(Option<Rgba8>) -> SettingsMsg,
) -> AnyView {
    let default = ui.display.skin.with_untracked(|sk| fallback(sk));
    let start = get(&ui.chrome.settings.get_untracked()).unwrap_or(default);
    widget(
        Stack::row(0.0)
            .width(LengthSpec::Px(field::MD))
            .with_layout(crate::ui::mono),
    )
    .children(
        kit::color_field(start, None, move || {
            let default = ui.display.skin.with(|sk| fallback(sk));
            ui.chrome.settings.with(|s| get(s)).unwrap_or(default)
        })
        .on_cx(move |_, e: &ColorChanged, cx| {
            let c = crate::skin_theme::rgba8_from_f32(e.value);
            cx.dispatch_program_all(Msg::Settings(msg(Some(c))));
        }),
    )
    .into_any()
}
