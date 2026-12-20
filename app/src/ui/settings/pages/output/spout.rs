use nana_ui::runtime::{FocusWithinChanged, NumberChanged, NumberInput};

use crate::msg::ObsMsg;
use crate::windows::OverlayId;

use super::super::*;
use super::capture::obs_source_row;

/// `w × h`, as the size hints spell it.
pub(super) fn size_text([w, h]: [u32; 2]) -> String {
    format!("{w} × {h}")
}

pub(super) fn sender_tag_for(ui: Ui, id: OverlayId) -> AnyView {
    let id_init = id.clone();
    let id_bind = id.clone();
    widget(crate::ui::kit::tag_action_frame())
        .children((
            widget(
                Text::new(
                    ui.chrome
                        .settings
                        .with_untracked(|s| id_init.output(s).map(|o| o.name.clone()))
                        .unwrap_or_default(),
                )
                .style(Type::Small.mono()),
            )
            .bind(move |t: &mut Text| {
                let name = ui.chrome.settings.with(|s| {
                    id_bind
                        .output(s)
                        .map(|o| o.name.clone())
                        .unwrap_or_default()
                });
                if t.value != name {
                    t.value = name;
                }
            }),
            widget(
                IconButton::new(ti::COPY, ui.now_t("output-spout-copy"))
                    .size(ControlSize::Small)
                    .with_tooltip(ui.now_t("output-spout-copy")),
            )
            .on_cx(move |_, _: &Activate, cx| {
                let current = ui
                    .chrome
                    .settings
                    .with_untracked(|s| id.output(s).map(|o| o.name.clone()).unwrap_or_default());
                cx.dispatch_program_all(Msg::CopyText(current))
            }),
        ))
        .into_any()
}

/// The preset that follows the window (`SpoutOutput.size` stays `None`).
const FOLLOW_WINDOW: &str = "window";
/// Shown in the fields, and kept as the other side, while following the window.
const SIZE_BASE: [u32; 2] = [1280, 720];

/// Presets that already fit 1080p. Larger ones would be scaled down on save.
const SIZE_PRESETS: [([u32; 2], &str); 6] = [
    ([1280, 720], "16:9 · 720p"),
    ([1920, 1080], "16:9 · 1080p"),
    ([720, 1280], "9:16 · 720p"),
    ([1080, 1920], "9:16 · 1080p"),
    ([1080, 1080], "1:1 · 1080p"),
    ([1440, 1080], "4:3 · 1080p"),
];

fn preset_key([width, height]: [u32; 2]) -> String {
    format!("{width}x{height}")
}

fn shown_size(saved: Option<[u32; 2]>) -> [u32; 2] {
    saved.unwrap_or(SIZE_BASE)
}

/// The fixed size after editing `axis` (0 width, 1 height). The other side
/// stays as shown, and the pair is fitted into 1080p. A value that is not a
/// size leaves the shown pair unchanged.
#[cfg(test)]
pub(super) fn commit_side(saved: Option<[u32; 2]>, axis: usize, value: f64) -> [u32; 2] {
    let shown = shown_size(saved);
    let mut size = shown;
    if let Some(side) = size.get_mut(axis) {
        let next = value.round();
        if next.is_finite() && next >= 0.0 {
            *side = next as u32;
        }
    }
    nanatype_settings::fit_output_size(f64::from(size[0]), f64::from(size[1])).unwrap_or(shown)
}

/// `"window"` follows the window. A known preset stores that size.
pub(super) fn chosen_size(value: &str) -> Option<Option<[u32; 2]>> {
    if value == FOLLOW_WINDOW {
        return Some(None);
    }
    let (width, height) = value.split_once('x')?;
    let size = [width.parse::<u32>().ok()?, height.parse::<u32>().ok()?];
    SIZE_PRESETS
        .iter()
        .any(|(preset, _)| *preset == size)
        .then_some(Some(size))
}

/// Follow-window, a matching preset, or empty when the size is custom.
fn preset_choice(saved: Option<[u32; 2]>) -> String {
    match saved {
        None => FOLLOW_WINDOW.to_owned(),
        Some(size) if SIZE_PRESETS.iter().any(|(preset, _)| *preset == size) => preset_key(size),
        Some(_) => String::new(),
    }
}

fn size_options(ui: Ui) -> Vec<(String, String)> {
    let mut options = vec![(
        FOLLOW_WINDOW.to_owned(),
        I18N.t_in(ui.chrome.locale.get(), "output-spout-size-window"),
    )];
    options.extend(
        SIZE_PRESETS
            .iter()
            .map(|(size, name)| (preset_key(*size), (*name).to_owned())),
    );
    options
}

/// One side. An outside change replaces the field when unfocused; a draft
/// being typed stays.
fn side_field(ui: Ui, axis: usize, label_key: &'static str, id: OverlayId) -> AnyView {
    let initial = shown_size(
        ui.chrome
            .settings
            .with_untracked(|s| id.output(s).and_then(|o| o.size)),
    )[axis];
    let focused = signal(false);
    let id_bind = id.clone();
    widget(
        Stack::row(0.0)
            .width(LengthSpec::Px(field::XS))
            .with_layout(|l| l.flex_shrink = Some(0.0)),
    )
    .children(
        widget({
            let mut input = crate::ui::kit::number_input(f64::from(initial))
                .range(
                    f64::from(nanatype_settings::OUTPUT_MIN),
                    f64::from(nanatype_settings::OUTPUT_MAX_LONG),
                )
                .label(ui.now_t(label_key))
                .size(ControlSize::Small);
            crate::ui::tnum(Arc::make_mut(&mut input.style.layout));
            input
        })
        .on(move |e: &FocusWithinChanged| {
            focused.set_if_changed(e.focused);
        })
        .bind(move |input: &mut NumberInput| {
            let value = shown_size(
                ui.chrome
                    .settings
                    .with(|s| id_bind.output(s).and_then(|o| o.size)),
            )[axis];
            if !focused.get() {
                input.assign(f64::from(value));
            }
        })
        .on_cx(move |_, e: &NumberChanged, cx| {
            let value = e.value;
            cx.dispatch_program_all(Msg::Settings(SettingsMsg::AdjustOutputSizeSide {
                target: id.clone(),
                axis,
                value,
            }));
        }),
    )
    .into_any()
}

/// Width × height, then the presets.
fn size_editor(ui: Ui, id: OverlayId) -> AnyView {
    let id_get = id.clone();
    let id_set = id.clone();
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::TIGHT)
            .align(AlignSpec::Center)
            .wrap(true),
    )
    .children((
        side_field(ui, 0, "output-size-width", id.clone()),
        widget(Type::Caption.text("×")),
        side_field(ui, 1, "output-size-height", id),
        live_select(
            ui,
            move || size_options(ui),
            move |s| preset_choice(id_get.output(s).and_then(|o| o.size)),
            move |value| {
                let size = chosen_size(value).unwrap_or_else(|| {
                    ui.chrome
                        .settings
                        .with_untracked(|s| id_set.output(s).and_then(|o| o.size))
                });
                SettingsMsg::SetOutputSize {
                    target: id_set.clone(),
                    size,
                }
            },
        ),
    ))
    .into_any()
}

/// Downloads Off World Live's Spout2 plugin installer and starts it, with
/// progress on the button and what went wrong beside it.
pub(crate) fn spout_plugin(ui: Ui) -> AnyView {
    spout_plugin_with(ui, "output-obs-plugin-download", false)
}

/// [`spout_plugin`] with its own idle label; `wide` stretches the button
/// across its column and puts the note under it.
pub(crate) fn spout_plugin_with(ui: Ui, idle_key: &'static str, wide: bool) -> AnyView {
    use crate::services::spout_plugin::State;
    let label = move |state: &State| -> String {
        let locale = ui.chrome.locale.get();
        match state {
            State::Idle => I18N.t_in(locale, idle_key),
            State::Downloading { done, total } => I18N.tr_in(
                locale,
                "output-obs-plugin-downloading",
                &[("percent", (done * 100 / (*total).max(1)).to_string().into())],
            ),
            State::Launched => I18N.t_in(locale, "output-obs-plugin-again"),
            State::Failed(_) => I18N.t_in(locale, "output-obs-plugin-retry"),
        }
    };
    let note = move |state: &State| -> String {
        let locale = ui.chrome.locale.get();
        match state {
            State::Launched => I18N.t_in(locale, "output-obs-plugin-launched"),
            State::Failed(detail) if detail == "uac-cancelled" => {
                I18N.t_in(locale, "output-obs-plugin-cancelled")
            }
            State::Failed(detail) => I18N.tr_in(
                locale,
                "output-obs-plugin-failed",
                &[("detail", detail.as_str().into())],
            ),
            _ => String::new(),
        }
    };
    let mut button = Button::new(ui.now_t(idle_key))
        .icon(ti::DOWNLOAD)
        .size(ControlSize::Small);
    if wide {
        Arc::make_mut(&mut button.style.layout).width = Some(LengthSpec::Fill);
    }
    let parts = (
        widget(button)
            .key("output-spout-plugin-btn")
            .bind(move |b: &mut Button| {
                let state = ui.status.spout_plugin.get();
                let enabled = ui.chrome.settings.with(|s| s.output.display.enabled);
                let text = label(&state);
                if b.label != text {
                    b.label = text;
                }
                let kind = if enabled && matches!(*state, State::Idle | State::Failed(_)) {
                    ButtonKind::Primary
                } else {
                    ButtonKind::Subtle
                };
                if b.kind != kind {
                    b.kind = kind;
                }
                b.disabled = matches!(*state, State::Downloading { .. });
            })
            .on_cx(|_, _: &Activate, cx| {
                cx.dispatch_program_all(Msg::Obs(ObsMsg::InstallSpoutPlugin));
            }),
        widget(
            Text::new(String::new())
                .style({
                    let mut st = Type::Small.style();
                    Arc::make_mut(&mut st.layout).min_width = Some(LengthSpec::Px(0.0));
                    st
                })
                .color(SemanticColorRole::Muted),
        )
        .visible(move || !note(&ui.status.spout_plugin.get()).is_empty())
        .bind(move |t: &mut Text| {
            let text = note(&ui.status.spout_plugin.get());
            if t.value != text {
                t.value = text;
            }
        }),
    );
    if wide {
        return widget(
            Stack::column(0.0)
                .gap_step(gap::step::TIGHT)
                .width(LengthSpec::Fill),
        )
        .children(parts)
        .into_any();
    }
    parts.into_any()
}

pub(super) fn igpu_warning_row(ui: Ui) -> (Row, Shown) {
    let body = widget(Stack::column(0.0).padding_step(inset::step::CARD, inset::step::ROW_Y))
        .children(dynamic(
            move || {
                (
                    ui.chrome.locale.get(),
                    ui.status.performance.with(|p| p.gpu_running.clone()),
                )
            },
            move |(locale, running)| {
                let name = running.clone().unwrap_or_else(|| "…".into());
                nana_ui::runtime::view::callout(
                    ti::ALERT_TRIANGLE,
                    StatusTone::Warning,
                    I18N.tr_in(
                        *locale,
                        "output-spout-igpu-warning",
                        &[("name", name.into())],
                    ),
                )
                .into_any()
            },
        ));
    shown_if(Row::inset(body), move || {
        cfg!(windows) && ui.status.performance.with(|p| p.multi_gpu_integrated())
    })
}

pub(super) fn spout_rows(
    ui: Ui,
    id: OverlayId,
    title: String,
    when: Option<fn(&Settings) -> bool>,
) -> [(Row, Shown); 2] {
    let name = row(
        ui,
        "output-spout-name",
        Some(if cfg!(target_os = "macos") {
            "output-spout-name-hint-syphon"
        } else {
            "output-spout-name-hint"
        }),
        sender_tag_for(ui, id.clone()),
    );
    // Only while OBS is linked; collapses cleanly when hidden.
    let source = widget(Stack::column(0.0))
        .visible(move || ui.chrome.settings.with(|s| s.output.obs.enabled))
        .children(obs_source_row(ui, id.clone()))
        .into_any();
    let id_hint = id.clone();
    let size = row_live_hint(
        ui,
        "output-spout-size",
        move || {
            ui.chrome
                .settings
                .with(|s| {
                    s.output.obs.enabled
                        && id_hint.output(s).is_some_and(|o| !o.obs_source.is_empty())
                })
                .then(|| I18N.t_in(ui.chrome.locale.get(), "output-spout-size-fallback"))
        },
        size_editor(ui, id.clone()),
    );
    let id_alpha_get = id.clone();
    let id_alpha_set = id.clone();
    let straight = row_tip(
        ui,
        "output-spout-straight",
        "output-spout-straight-hint",
        switch(
            ui,
            move |s| id_alpha_get.output(s).is_some_and(|o| o.straight_alpha),
            move |straight_alpha| SettingsMsg::SetOutputStraightAlpha {
                target: id_alpha_set.clone(),
                straight_alpha,
            },
        ),
    );
    let id_badge = id.clone();
    let id_en_get = id.clone();
    let id_en_set = id.clone();
    let header = row_status_text(
        ui,
        title,
        None,
        output_badge(ui, move |s| s.get(&id_badge)),
        switch(
            ui,
            move |s| id_en_get.output(s).is_some_and(|o| o.enabled),
            move |enabled| SettingsMsg::SetOutputEnabled {
                target: id_en_set.clone(),
                enabled,
            },
        ),
    );
    [
        match when {
            Some(pred) => shown_if(header, move || ui.chrome.settings.with(|s| pred(s))),
            None => (header, None),
        },
        shown_if(
            Row::inset(widget(Stack::column(0.0)).children((name, source, size, straight))),
            move || {
                ui.chrome.settings.with(|s| {
                    when.is_none_or(|pred| pred(s)) && id.output(s).is_some_and(|o| o.enabled)
                })
            },
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::{SIZE_PRESETS, chosen_size, commit_side};

    #[test]
    fn editing_a_side_while_following_the_window_starts_from_the_base() {
        assert_eq!(commit_side(None, 1, 480.0), [1280, 480]);
        assert_eq!(commit_side(Some([1920, 1080]), 0, 1600.0), [1600, 1080]);
    }

    #[test]
    fn editing_a_side_fits_the_pair_into_1080p() {
        assert_eq!(commit_side(Some([1920, 1080]), 1, 1920.0), [1080, 1080]);
    }

    #[test]
    fn a_side_that_is_not_a_size_keeps_the_shown_pair() {
        assert_eq!(commit_side(Some([1280, 720]), 1, 0.0), [1280, 720]);
    }

    #[test]
    fn choosing_the_window_clears_the_size_and_a_preset_stores_it() {
        assert_eq!(chosen_size("window"), Some(None));
        assert_eq!(chosen_size("1080x1920"), Some(Some([1080, 1920])));
        assert_eq!(chosen_size("3840x2160"), None);
    }

    #[test]
    fn presets_already_fit_1080p() {
        for ([width, height], _) in SIZE_PRESETS {
            assert_eq!(
                nanatype_settings::fit_output_size(f64::from(width), f64::from(height)),
                Some([width, height])
            );
        }
    }
}
