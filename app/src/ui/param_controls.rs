//! Controls for declared params, generated from their schema: a skin's,
//! edited in its unsaved preview draft (only Save writes it to settings), or
//! a custom overlay's template, written to settings as it changes.
use std::collections::BTreeMap;
use std::sync::Arc;

use nana_ui::runtime::view::{
    AnyView, IntoView, Signal, dynamic, segmented_option, signal, widget,
};
use nana_ui::runtime::{
    Activate, Chip, ColorChanged, RangeField, RangeInput, SegmentedControl, SegmentedOptionChosen,
    Select, SelectChanged, SelectOption, Stack, Switch, Text, TextChanged, TextHorizontalAlignment,
    TextInput, TextInputState, ToggleChanged,
};
use nana_ui_core::ControlSize;
use nana_ui_core::{AlignSpec, LengthSpec, OverflowSpec, SemanticColorRole};
use nanatype_model::{ParamValue, Rgba8};
use nanatype_settings::OverlayWindowConfig;
use nanatype_theme::{
    ParamError, ParamSet, ParamSpec, ParamType, Resolved, Skin, TemplateSpec, localized,
};

use super::kit::{Type, field, gap};
use super::preview::ParamDraft;
use super::{Stage, kit};
use crate::msg::Msg;

const READOUT_W: f32 = 56.0;
/// Enums with this many short options or fewer show as a segmented control.
const SEGMENTED_MAX: usize = 3;
/// Longest option label allowed in a segmented dense row before falling back to Select.
const SEGMENTED_LABEL_MAX_CHARS: usize = 4;

/// The overlay whose template params a panel edits.
#[derive(Clone)]
pub enum OverlayRef {
    Lyrics,
    Custom(Arc<str>),
}

impl OverlayRef {
    fn get<'a>(&self, s: &'a nanatype_settings::Settings) -> Option<&'a OverlayWindowConfig> {
        match self {
            Self::Lyrics => Some(&s.overlays.lyrics.window),
            Self::Custom(id) => s
                .overlays
                .custom
                .iter()
                .find(|c| *c.id == **id)
                .map(|c| &c.overlay),
        }
    }

    fn get_mut<'a>(
        &self,
        s: &'a mut nanatype_settings::Settings,
    ) -> Option<&'a mut OverlayWindowConfig> {
        match self {
            Self::Lyrics => Some(&mut s.overlays.lyrics.window),
            Self::Custom(id) => s
                .overlays
                .custom
                .iter_mut()
                .find(|c| *c.id == **id)
                .map(|c| &mut c.overlay),
        }
    }

    fn key(&self) -> &str {
        match self {
            Self::Lyrics => "lyrics",
            Self::Custom(id) => id,
        }
    }
}

/// Where a panel's values live.
#[derive(Clone)]
enum Source {
    /// A skin preview's unsaved draft.
    Skin { skin_id: Arc<str>, skin: Arc<Skin> },
    /// An overlay's saved template params. Typed text that does not parse
    /// yet stays on the page in `raw`.
    Overlay {
        overlay: OverlayRef,
        template: Arc<TemplateSpec>,
        raw: Signal<BTreeMap<String, String>>,
    },
}

impl Source {
    fn set(&self) -> ParamSet<'_> {
        match self {
            Self::Skin { skin, .. } => skin.param_set(),
            Self::Overlay { template, .. } => template.param_set(),
        }
    }

    /// The values as the panel shows them, tracked.
    fn draft(&self, ui: Stage) -> ParamDraft {
        match self {
            Self::Skin { skin_id, .. } => super::preview::draft(ui, skin_id).params,
            Self::Overlay { overlay, raw, .. } => ParamDraft {
                values: ui.settings.with(|s| {
                    overlay
                        .get(s)
                        .map(|o| o.template_params.clone())
                        .unwrap_or_default()
                }),
                raw: raw.get(),
            },
        }
    }

    /// Change the values; an overlay's come back as the settings edit to send.
    fn change(&self, ui: Stage, f: impl FnOnce(&mut ParamDraft)) -> Option<Msg> {
        match self {
            Self::Skin { skin_id, .. } => {
                super::preview::change(ui, skin_id, |d| f(&mut d.params));
                None
            }
            Self::Overlay {
                overlay,
                template,
                raw,
            } => {
                let mut d = nana_ui::runtime::view::untrack(|| self.draft(ui));
                f(&mut d);
                raw.set(d.raw);
                let mut values = d.values;
                template.param_set().retain_valid(&mut values);
                let overlay = overlay.clone();
                Some(super::settings::controls::edit(move |s| {
                    if let Some(o) = overlay.get_mut(s) {
                        o.template_params = values;
                    }
                }))
            }
        }
    }

    fn key_prefix(&self) -> &'static str {
        match self {
            Self::Skin { .. } => "skin-param",
            Self::Overlay { .. } => "overlay-param",
        }
    }
}

/// One declared param, cheap to move into callbacks.
#[derive(Clone)]
struct Param {
    ui: Stage,
    source: Source,
    id: Arc<str>,
}

impl Param {
    fn spec(&self) -> &ParamSpec {
        &self.source.set().params[&*self.id]
    }
    fn current(&self) -> Option<Resolved> {
        self.source
            .draft(self.ui)
            .current(self.source.set(), &self.id)
    }
    fn set(&self, value: ParamValue) -> Option<Msg> {
        self.source.change(self.ui, |d| d.set(&self.id, value))
    }
    fn input(&self, text: &str) -> Option<Msg> {
        let set = self.source.set();
        self.source.change(self.ui, |d| {
            let _ = d.input(set, &self.id, text);
        })
    }
    /// Typed text that does not parse yet, if any.
    fn raw(&self) -> Option<String> {
        self.source.draft(self.ui).raw.get(&*self.id).cloned()
    }
    fn key(&self) -> String {
        format!("{}-{}", self.source.key_prefix(), self.id)
    }
}

/// Send an overlay's settings edit, if the change made one.
macro_rules! send {
    ($cx:expr, $msg:expr) => {
        if let Some(m) = $msg {
            $cx.dispatch_program_all(m);
        }
    };
}

fn locale(ui: Stage) -> String {
    ui.locale.get_untracked().tag().to_owned()
}

/// Why typed text is refused, worded for the page.
fn error_text(ui: Stage, e: &ParamError) -> String {
    match e {
        ParamError::NotANumber | ParamError::WrongType(_) => ui.now_t("skin-params-invalid-number"),
        ParamError::OutOfRange { min, max } => ui.tr(
            "skin-params-out-of-range",
            &[("min", (*min).into()), ("max", (*max).into())],
        ),
        ParamError::BadColor | ParamError::NeedsOpaque => ui.now_t("skin-params-invalid-color"),
        ParamError::UnknownOption => ui.now_t("skin-params-invalid-option"),
        ParamError::TooLong { max, .. } => {
            ui.tr("skin-params-text-too-long", &[("max", (*max).into())])
        }
        ParamError::Empty => ui.now_t("skin-params-text-empty"),
        ParamError::ControlCharacter => ui.now_t("skin-params-text-control"),
    }
}

fn number_text(v: f32, spec: &ParamSpec) -> String {
    let step = spec.step.unwrap_or(0.01);
    let decimals = if step.fract() == 0.0 {
        0
    } else {
        (-step.log10()).ceil().clamp(0.0, 4.0) as usize
    };
    match spec.unit.as_deref() {
        // A fraction shown as a percentage.
        Some("%") => format!("{}%", (v * 100.0).round()),
        Some(unit) => format!("{v:.decimals$} {unit}"),
        None => format!("{v:.decimals$}"),
    }
}

fn number(p: Param) -> AnyView {
    let (min, max) = p.spec().range();
    let step = p.spec().step.unwrap_or((max - min) / 100.0);
    let value = move |p: &Param| match p.current() {
        Some(Resolved::Number(v)) => f64::from(v),
        _ => min,
    };
    let (slider, readout) = (p.clone(), p.clone());
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::TIGHT)
            .width(LengthSpec::Px(field::DENSE))
            .align(AlignSpec::Center),
    )
    .children((
        widget(
            Stack::row(0.0)
                .grow(1.0)
                .shrink(1.0)
                .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0))),
        )
        .children(
            widget(
                RangeField::new(value(&p), min, max, step)
                    .size(ControlSize::Small)
                    .show_value(false)
                    .show_label(false),
            )
            .bind(move |r: &mut RangeField| {
                let v = value(&slider);
                if (r.value - v).abs() > f64::EPSILON {
                    r.value = v;
                }
            })
            .on_cx(move |_, e: &RangeInput, cx| {
                let v = ((e.value - min) / step).round() * step + min;
                send!(cx, p.set(ParamValue::Number(v.clamp(min, max))));
            }),
        ),
        widget(
            Text::new(String::new())
                .style({
                    let mut st = Type::Small.style();
                    st.text_horizontal_alignment = TextHorizontalAlignment::End;
                    let l = Arc::make_mut(&mut st.layout);
                    l.width = Some(LengthSpec::Px(READOUT_W));
                    l.flex_shrink = Some(0.0);
                    l.overflow_x = OverflowSpec::Hidden;
                    l.white_space = nana_ui_core::WhiteSpaceSpec::Nowrap;
                    super::tnum(l);
                    st
                })
                .truncating()
                .color(SemanticColorRole::Muted),
        )
        .bind(move |t: &mut Text| {
            let s = number_text(value(&readout) as f32, readout.spec());
            if t.value != s {
                t.value = s;
            }
        }),
    ))
    .into_any()
}

/// A text field showing the draft's unparsed text, else `shown` of the
/// current value.
fn typed_field(p: Param, width: LengthSpec, shown: fn(Option<Resolved>) -> String) -> AnyView {
    let read = {
        let p = p.clone();
        move || p.raw().unwrap_or_else(|| shown(p.current()))
    };
    let key = p.key();
    widget(
        Stack::row(0.0)
            .width(width)
            .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0))),
    )
    .children(
        widget({
            let mut input = kit::text_input(read()).size(ControlSize::Small);
            Arc::make_mut(&mut input.style.layout).width = Some(LengthSpec::Fill);
            input
        })
        .key(key)
        .bind(move |input: &mut TextInput| {
            let text = read();
            if input.state.value.as_str() != text {
                input.state = TextInputState::new(text);
            }
        })
        .on_cx(move |_, e: &TextChanged, cx| send!(cx, p.input(&e.value))),
    )
    .into_any()
}

fn color(p: Param) -> AnyView {
    let rgba = |p: &Param| match p.current() {
        Some(Resolved::Color(c)) => c,
        _ => Rgba8::BLACK,
    };
    let alpha = p.spec().alpha == Some(true);
    let label = p.spec().label(&p.id, &locale(p.ui));
    let key = p.key();
    let (read, write) = (p.clone(), p);
    // `ColorField` fills its parent, so the row fixes its width to match
    // every other dense control and keeps the hex input inside the frame.
    widget(
        Stack::row(0.0)
            .width(LengthSpec::Px(field::DENSE))
            .align(AlignSpec::Center)
            .with_layout(|l| {
                l.max_width = Some(LengthSpec::Percent(100.0));
                l.min_width = Some(LengthSpec::Px(0.0));
                l.flex_shrink = Some(0.0);
                super::mono(l);
            }),
    )
    .children(
        kit::color_field(rgba(&read), Some(label), move || rgba(&read))
            .key(key)
            .on_cx(move |_, e: &ColorChanged, cx| {
                let mut c = crate::skin_theme::rgba8_from_f32(e.value);
                if !alpha {
                    c.a = 255;
                }
                send!(cx, write.set(ParamValue::Text(c.to_hex())));
            }),
    )
    .into_any()
}

fn toggle(p: Param) -> AnyView {
    let on = |p: &Param| matches!(p.current(), Some(Resolved::Bool(true)));
    let read = p.clone();
    widget(Switch::new("", on(&p)))
        .bind(move |s: &mut Switch| s.checked = on(&read))
        .on_cx(move |_, e: &ToggleChanged, cx| send!(cx, p.set(ParamValue::Bool(e.checked))))
        .into_any()
}

fn choice(p: Param) -> AnyView {
    let lang = locale(p.ui);
    let options: Vec<(String, String)> = p
        .spec()
        .options
        .iter()
        .map(|o| (o.id.clone(), localized(&o.name, &lang, &o.id)))
        .collect();
    let chosen = |p: &Param| match p.current() {
        Some(Resolved::Enum { id, .. }) => id,
        _ => String::new(),
    };
    if options.len() <= SEGMENTED_MAX
        && options
            .iter()
            .all(|(_, l)| l.chars().count() <= SEGMENTED_LABEL_MAX_CHARS)
    {
        let segments: Vec<AnyView> = options
            .into_iter()
            .map(|(value, text)| {
                let (read, write, id) = (p.clone(), p.clone(), value.clone());
                segmented_option(text)
                    .selected(move || chosen(&read) == id)
                    .on_cx(move |_, _: &SegmentedOptionChosen, cx| {
                        send!(cx, write.set(ParamValue::Text(value.clone())))
                    })
                    .into_any()
            })
            .collect();
        return widget(
            Stack::row(0.0)
                .justify(nana_ui_core::JustifySpec::End)
                .with_layout(|l| l.max_width = Some(LengthSpec::Px(field::DENSE))),
        )
        .children(widget(SegmentedControl::new().size(ControlSize::Small)).children(segments))
        .into_any();
    }
    let read = p.clone();
    let mut select = Select::new(Some(chosen(&p)))
        .options(
            options
                .into_iter()
                .map(|(v, l)| SelectOption::new(v, l))
                .collect::<Vec<_>>(),
        )
        .size(ControlSize::Small);
    Arc::make_mut(&mut select.style.layout).width = Some(LengthSpec::Px(field::DENSE));
    widget(select)
        .bind(move |s: &mut Select| {
            let v: Arc<str> = chosen(&read).into();
            if s.value.as_ref() != Some(&v) {
                s.value = Some(v);
            }
        })
        .on_cx(move |_, e: &SelectChanged, cx| {
            send!(cx, p.set(ParamValue::Text(e.value.to_string())))
        })
        .into_any()
}

/// One labelled param, with the reason its typed text is refused.
fn row(p: Param) -> AnyView {
    let name = p.spec().label(&p.id, &locale(p.ui));
    let error = {
        let (read, p) = (p.clone(), p.clone());
        dynamic(
            move || read.raw(),
            move |raw| {
                let e = p.spec().parse_input(raw.as_ref()?).err()?;
                Some(widget(
                    Text::new(error_text(p.ui, &e))
                        .style({
                            let mut st = Type::Caption.style();
                            Arc::make_mut(&mut st.layout).min_width = Some(LengthSpec::Px(0.0));
                            st
                        })
                        .color(SemanticColorRole::Danger),
                ))
            },
        )
    };
    let control = match p.spec().kind {
        ParamType::Number => number(p),
        ParamType::Color => color(p),
        ParamType::Bool => toggle(p),
        ParamType::Enum => choice(p),
        ParamType::Text => typed_field(p, LengthSpec::Px(field::DENSE), |r| match r {
            Some(Resolved::Text(t)) => t,
            _ => String::new(),
        }),
    };
    widget(
        Stack::column(0.0)
            .gap_step(gap::step::TIGHT)
            .width(LengthSpec::Fill),
    )
    .children((kit::dense_row(name, control), error))
    .into_any()
}

/// "Default" and each preset; the one the values match is selected.
fn presets(ui: Stage, source: Source) -> AnyView {
    let read = source.clone();
    dynamic(
        move || {
            let set = read.set();
            let d = read.draft(ui);
            let defaults = d.resolved(set) == set.defaults();
            let preset = (!defaults)
                .then(|| d.matching_preset(set).map(str::to_owned))
                .flatten();
            (defaults, preset)
        },
        move |(defaults, preset)| {
            let lang = locale(ui);
            let reset = source.clone();
            let mut chips = vec![
                widget(
                    Chip::new(ui.now_t("skin-params-default"))
                        .selected(*defaults)
                        .size(ControlSize::Small),
                )
                .on_cx(move |_, _: &Activate, cx| {
                    send!(cx, reset.change(ui, |d| *d = ParamDraft::default()))
                })
                .into_any(),
            ];
            for (name, spec) in source.set().ordered_presets() {
                let (source, name_) = (source.clone(), name.to_owned());
                chips.push(
                    widget(
                        Chip::new(localized(&spec.name, &lang, name))
                            .selected(preset.as_deref() == Some(name))
                            .size(ControlSize::Small),
                    )
                    .on_cx(move |_, _: &Activate, cx| {
                        let set = source.set();
                        send!(cx, source.change(ui, |d| d.apply_preset(set, &name_)))
                    })
                    .into_any(),
                );
            }
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::TIGHT)
                    .wrap(true)
                    .width(LengthSpec::Fill),
            )
            .children(chips)
        },
    )
    .into_any()
}

/// Contrast checks the draft currently fails, one caption each.
fn warnings(ui: Stage, source: Source, skin: Arc<Skin>) -> AnyView {
    let read_skin = skin.clone();
    dynamic(
        move || {
            let values = source.draft(ui).resolved(read_skin.param_set());
            read_skin
                .failed_checks(&values)
                .into_iter()
                .map(|(c, ratio)| (c.foreground.clone(), c.background.clone(), ratio, c.min))
                .collect::<Vec<_>>()
        },
        move |failed| {
            let lang = locale(ui);
            let name = |p: &str| {
                skin.params
                    .get(p)
                    .map_or(p.to_owned(), |s| s.label(p, &lang))
            };
            let lines: Vec<AnyView> = failed
                .iter()
                .map(|(fg, bg, ratio, min)| {
                    let text = ui.tr(
                        "skin-params-contrast",
                        &[
                            ("foreground", name(fg).into()),
                            ("background", name(bg).into()),
                            ("ratio", format!("{ratio:.1}").into()),
                            ("min", format!("{min:.1}").into()),
                        ],
                    );
                    widget(
                        Text::new(text)
                            .style({
                                let mut st = Type::Caption.style();
                                Arc::make_mut(&mut st.layout).min_width = Some(LengthSpec::Px(0.0));
                                st
                            })
                            .color(SemanticColorRole::Warning),
                    )
                    .into_any()
                })
                .collect();
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::TIGHT)
                    .width(LengthSpec::Fill),
            )
            .children(lines)
        },
    )
    .into_any()
}

/// The params section of skin `id`'s preview controls, or nothing when the
/// skin declares none.
pub fn view(ui: Stage, id: &str, skin: Arc<Skin>) -> Option<AnyView> {
    let source = Source::Skin {
        skin_id: id.into(),
        skin: skin.clone(),
    };
    panel(ui, source, Some(skin))
}

/// The params `overlay`'s template declares, written to the overlay's
/// settings; nothing when the template declares none.
pub fn overlay_view(
    ui: Stage,
    overlay: OverlayRef,
    template: Arc<TemplateSpec>,
) -> Option<AnyView> {
    panel(
        ui,
        Source::Overlay {
            overlay,
            template,
            raw: signal(BTreeMap::new()),
        },
        None,
    )
}

/// Title, presets, the params by group and, for a skin, its contrast checks.
fn panel(ui: Stage, source: Source, checks: Option<Arc<Skin>>) -> Option<AnyView> {
    let set = source.set();
    if set.is_empty() {
        return None;
    }
    let lang = locale(ui);
    let mut parts: Vec<AnyView> = vec![
        // What the params are for stays a tooltip on their title.
        widget(
            Stack::row(0.0)
                .gap_step(gap::step::HAIR)
                .align(AlignSpec::Center),
        )
        .children((
            Type::Strong.view(ui.now_t(match source {
                Source::Skin { .. } => "skin-params-title",
                Source::Overlay { .. } => "overlay-params-title",
            })),
            crate::ui::kit::hint_mark(ui.now_t(match source {
                Source::Skin { .. } => "skin-params-hint",
                Source::Overlay { .. } => "overlay-params-hint",
            })),
        ))
        .into_any(),
    ];
    if !set.presets.is_empty() {
        parts.push(presets(ui, source.clone()));
    }
    for (group, params) in set.ordered_params() {
        let mut group_rows: Vec<AnyView> = Vec::new();
        if let Some((g, spec)) = group.and_then(|g| Some((g, set.groups.get(g)?))) {
            group_rows.push(Type::Overline.view(localized(&spec.name, &lang, g)));
        }
        for (param, _) in params {
            group_rows.push(row(Param {
                ui,
                source: source.clone(),
                id: param.into(),
            }));
        }
        parts.push(
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::TIGHT)
                    .width(LengthSpec::Fill),
            )
            .children(group_rows)
            .into_any(),
        );
    }
    let key = match &source {
        Source::Skin { .. } => "skin-params".to_owned(),
        Source::Overlay { overlay, .. } => format!("overlay-params-{}", overlay.key()),
    };
    if let Some(skin) = checks {
        parts.push(warnings(ui, source, skin));
    }
    Some(
        widget(
            Stack::column(0.0)
                .gap_step(gap::step::GROUP)
                .width(LengthSpec::Fill),
        )
        .key(key)
        .children(parts)
        .into_any(),
    )
}
