//! What the stage shows and how: the toolbar's view, scenario and size
//! choices, the canvas strip's motion, zoom and background (including OBS green
//! screen), the sample text, and the stage itself, drawn through the skin
//! renderer on a private [`Stage`].
//!
//! [`Stage`]: super::Stage
use super::{ProjectUi, Ui, controls::hint, kit, preview};
use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{AnyView, IntoView, dynamic, signal, widget};
use nana_ui::runtime::{
    Activate, Checkbox, Popover, PopoverClosed, PopoverToggled, Select, SelectChanged,
    SelectOption, Stack, TextChanged, ToggleChanged,
};
use nana_ui_core::{
    AlignSpec, ControlSize, LengthSpec, OverflowSpec, PaintColor, PaintTransform, PointerEventsSpec,
    PopoverPlacement, PositionSpec, SemanticColorRole, TransformOrigin,
};
use nanatype_frame::ui::editor_geometry::Capture;
use std::sync::Arc;

/// The size presets the toolbar offers: label and logical width × height.
const PRESETS: [(&str, [&str; 2]); 3] = [
    ("pkgedit-landscape", ["800", "240"]),
    ("pkgedit-portrait", ["300", "600"]),
    ("pkgedit-narrow", ["240", "160"]),
];
/// A dimension field in the stage settings.
const DIMENSION_W: f32 = 88.0;
/// The live preview's selects.
const COMPACT_SELECT_W: f32 = 120.0;
/// The sample text under the stage.
const SAMPLE_H: f32 = 52.0;
/// OBS Green Screen (#00b140) in normalized sRGB.
const OBS_GREEN_SCREEN: [f32; 4] = [0.0, 177.0 / 255.0, 64.0 / 255.0, 1.0];

fn tr(ui: Ui, key: &str) -> String {
    let v = ui.now_t(key);
    if v == key {
        super::schema::fallback_t(key).unwrap_or(key).to_owned()
    } else {
        v
    }
}

fn bound_select(
    key: &'static str,
    options: Vec<SelectOption>,
    value: impl Fn() -> String + Send + 'static,
    changed: impl Fn(&str) + Send + 'static,
) -> AnyView {
    widget(
        Select::new(None::<String>)
            .size(ControlSize::Small)
            .options(options),
    )
    .key(key)
    .bind(move |s: &mut Select| {
        let v = Some(Arc::<str>::from(value()));
        if s.value != v {
            s.value = v;
        }
    })
    .on(move |e: &SelectChanged| changed(&e.value))
    .into_any()
}

/// Display, history or input box.
pub fn surface(ui: Ui) -> AnyView {
    let proj = ui.proj();
    let surfaces = [
        preview::Surface::Display,
        preview::Surface::History,
        preview::Surface::Input,
    ];
    bound_select(
        "package-editor-preview-surface",
        ["windows-display", "windows-history", "windows-input"]
            .iter()
            .enumerate()
            .map(|(i, k)| SelectOption::new(i.to_string(), ui.now_t(k)))
            .collect(),
        move || {
            surfaces
                .iter()
                .position(|s| *s == proj.package_editor_surface.get())
                .unwrap_or(0)
                .to_string()
        },
        move |value| {
            if let Ok(i) = value.parse::<usize>()
                && let Some(s) = surfaces.get(i)
            {
                proj.package_editor_surface.set(*s);
            }
        },
    )
}

/// Scenario preset indices (`0..=6` fixed, `7..` declared portrait variants).
pub const SCENARIO_STANDARD: usize = 0;
pub const SCENARIO_LONG: usize = 1;
pub const SCENARIO_NO_SPEAKER: usize = 2;
pub const SCENARIO_REPLY: usize = 3;
pub const SCENARIO_PORTRAIT: usize = 4;
pub const SCENARIO_HISTORY: usize = 5;
pub const SCENARIO_CUSTOM: usize = 6;
const SCENARIO_VARIANT_BASE: usize = 7;

fn scenario_options(ui: Ui) -> Vec<SelectOption> {
    let mut opts = vec![
        SelectOption::new("0", tr(ui, "pkgedit-scenario-standard")),
        SelectOption::new("1", tr(ui, "pkgedit-scenario-long")),
        SelectOption::new("2", tr(ui, "pkgedit-scenario-no-speaker")),
        SelectOption::new("3", tr(ui, "pkgedit-scenario-reply")),
        SelectOption::new("4", tr(ui, "pkgedit-scenario-portrait")),
        SelectOption::new("5", tr(ui, "pkgedit-scenario-history")),
        SelectOption::new("6", tr(ui, "pkgedit-scenario-custom")),
    ];
    ui.proj().package_editor.with(|v| {
        if let Some(view) = v
            && let Some(skin) = &view.report.skin
        {
            for (i, name) in skin.dialogue.portrait.variants.keys().enumerate() {
                opts.push(SelectOption::new(
                    (SCENARIO_VARIANT_BASE + i).to_string(),
                    format!("{} · {name}", tr(ui, "pkgedit-scenario-portrait")),
                ));
            }
        }
    });
    opts
}

fn apply_scenario(ui: Ui, id: usize) {
    let proj = ui.proj();
    proj.preview_scenario.set(id);
    match id {
        SCENARIO_STANDARD => {
            proj.package_editor_surface.set(preview::Surface::Display);
            proj.preview_speaker.set(ui.now_t("skins-preview-name"));
            proj.preview_text.set(ui.now_t("skin-edit-sample"));
        }
        SCENARIO_LONG => {
            proj.package_editor_surface.set(preview::Surface::Display);
            proj.preview_speaker.set(ui.now_t("skin-edit-long-name"));
            proj.preview_text.set(format!(
                "{}\n{}",
                ui.now_t("skin-edit-history-long"),
                ui.now_t("skin-edit-history-long-body")
            ));
        }
        SCENARIO_NO_SPEAKER => {
            proj.package_editor_surface.set(preview::Surface::Display);
            proj.preview_speaker.set(String::new());
            proj.preview_text.set(ui.now_t("skin-edit-sample"));
        }
        SCENARIO_REPLY => {
            proj.package_editor_surface.set(preview::Surface::Display);
            proj.preview_speaker.set(ui.now_t("skins-preview-name"));
            proj.preview_text
                .set(ui.now_t("skin-edit-history-host-more"));
        }
        SCENARIO_PORTRAIT => {
            proj.package_editor_surface.set(preview::Surface::Display);
            proj.preview_speaker.set(ui.now_t("skins-preview-name"));
            let variant = proj.package_editor.with_untracked(|v| {
                v.as_ref()
                    .and_then(|v| v.report.skin.as_ref())
                    .and_then(|s| s.dialogue.portrait.variants.keys().next().cloned())
            });
            if let Some(var) = variant {
                proj.preview_text
                    .set(format!("[expr={var}] {}", ui.now_t("skin-edit-sample")));
            } else {
                proj.preview_text.set(ui.now_t("skin-edit-sample"));
            }
        }
        SCENARIO_HISTORY => {
            proj.package_editor_surface.set(preview::Surface::History);
        }
        SCENARIO_CUSTOM => {}
        other if other >= SCENARIO_VARIANT_BASE => {
            proj.package_editor_surface.set(preview::Surface::Display);
            proj.preview_speaker.set(ui.now_t("skins-preview-name"));
            let idx = other - SCENARIO_VARIANT_BASE;
            let variant = proj.package_editor.with_untracked(|v| {
                v.as_ref()
                    .and_then(|v| v.report.skin.as_ref())
                    .and_then(|s| s.dialogue.portrait.variants.keys().nth(idx).cloned())
            });
            if let Some(var) = variant {
                proj.preview_text
                    .set(format!("[expr={var}] {}", ui.now_t("skin-edit-sample")));
            }
        }
        _ => {}
    }
}

/// Test scenario presets dropdown wired to `proj.preview_scenario`.
pub fn scenario(ui: Ui) -> AnyView {
    let proj = ui.proj();
    widget(Select::new(Some("0")).size(ControlSize::Small))
        .key("editor-preview-scenario")
        .bind(move |s: &mut Select| {
            let options = scenario_options(ui);
            if s.options != options {
                s.options = options;
            }
            let value = Some(Arc::<str>::from(proj.preview_scenario.get().to_string()));
            if s.value != value {
                s.value = value;
            }
        })
        .on(move |e: &SelectChanged| {
            if let Ok(id) = e.value.parse::<usize>() {
                apply_scenario(ui, id);
            }
        })
        .into_any()
}

/// Landscape, portrait, narrow, the skin's own size, or what was typed.
pub fn size_preset(ui: Ui) -> AnyView {
    let proj = ui.proj();
    let mut options = PRESETS
        .iter()
        .map(|(key, [w, h])| SelectOption::new(*key, format!("{} {w}×{h}", ui.now_t(key))))
        .collect::<Vec<_>>();
    options.push(SelectOption::new(
        "default",
        ui.now_t("pkgedit-default-size"),
    ));
    options.push(SelectOption::new("custom", ui.now_t("pkgedit-custom-size")));
    bound_select(
        "editor-preview-preset",
        options,
        move || {
            let size = proj.preview_size.get();
            if size.iter().all(|v| v.trim().is_empty()) {
                return "default".into();
            }
            PRESETS
                .iter()
                .find(|(_, s)| size[0] == s[0] && size[1] == s[1])
                .map_or("custom", |(k, _)| *k)
                .into()
        },
        move |value| {
            if value == "default" {
                proj.preview_size.set(Default::default());
            } else if let Some((_, [w, h])) = PRESETS.iter().find(|(k, _)| *k == value) {
                proj.preview_size.set([(*w).into(), (*h).into()]);
            }
        },
    )
}

/// The stage's logical width and height.
fn dimensions(ui: Ui) -> AnyView {
    let proj = ui.proj();
    widget(
        Stack::row(0.)
            .gap_step(kit::gap::step::TIGHT)
            .align(AlignSpec::Center),
    )
    .children(
        (0..2)
            .map(|i| {
                widget(Stack::row(0.).width(LengthSpec::Px(DIMENSION_W)))
                    .children(
                        widget(
                            kit::text_input(proj.preview_size.get_untracked()[i].clone())
                                .placeholder(ui.now_t(if i == 0 {
                                    "pkgedit-width"
                                } else {
                                    "pkgedit-height"
                                }))
                                .size(ControlSize::Small),
                        )
                        .key(format!("editor-preview-dimension-{i}"))
                        .bind(move |input: &mut nana_ui::runtime::TextInput| {
                            let value = proj.preview_size.get()[i].clone();
                            if input.state.value.as_str() != value {
                                input.state = nana_ui::runtime::TextInputState::new(value);
                            }
                        })
                        .on(move |e: &TextChanged| {
                            proj.preview_size
                                .update(|size| size[i] = e.value.to_string())
                        }),
                    )
                    .into_any()
            })
            .collect::<Vec<_>>(),
    )
    .into_any()
}

/// Static, playing, reduced motion, or without advanced effects.
pub fn motion(ui: Ui) -> AnyView {
    let proj = ui.proj();
    bound_select(
        "editor-preview-mode",
        [
            "pkgedit-static",
            "pkgedit-play",
            "pkgedit-reduced",
            "pkgedit-effects-off",
        ]
        .iter()
        .enumerate()
        .map(|(i, k)| SelectOption::new(i.to_string(), ui.now_t(k)))
        .collect(),
        move || proj.preview_mode.get().to_string(),
        move |value| {
            if let Ok(mode) = value.parse() {
                proj.preview_mode.set(mode);
            }
        },
    )
}

/// Play the entrance again.
pub fn replay(ui: Ui) -> AnyView {
    let proj = ui.proj();
    let host = proj.preview_host;
    widget(super::shell::tool(ti::REFRESH, ui.now_t("pkgedit-replay")))
        .key("editor-preview-replay")
        .on(move |_: &Activate| {
            proj.preview_mode.set(0);
            proj.preview_mode.set(1);
            host.preview_playback.set((0, 0));
            host.shader_preview.set(false);
            host.shader_preview.set(true);
        })
        .into_any()
}

/// Fit the stage, or a fixed zoom.
pub fn zoom(ui: Ui) -> AnyView {
    let proj = ui.proj();
    bound_select(
        "editor-preview-zoom",
        [
            ("fit", "pkgedit-fit"),
            ("0.5", "50%"),
            ("1", "100%"),
            ("2", "200%"),
        ]
        .map(|(v, k)| SelectOption::new(v, if v == "fit" { ui.now_t(k) } else { k.into() }))
        .to_vec(),
        move || {
            proj.preview_viewport
                .get()
                .zoom
                .map(|z| z.to_string())
                .unwrap_or_else(|| "fit".into())
        },
        move |value| {
            proj.preview_viewport
                .update(|v| v.zoom = value.parse().ok())
        },
    )
}

/// Checkerboard, white, dark or OBS green screen (`#00b140`) behind the skin.
fn background(ui: Ui) -> AnyView {
    let proj = ui.proj();
    bound_select(
        "editor-preview-background",
        [
            "pkgedit-checker",
            "pkgedit-white",
            "pkgedit-dark",
            "pkgedit-greenscreen",
        ]
        .iter()
        .enumerate()
        .map(|(i, k)| SelectOption::new(i.to_string(), tr(ui, k)))
        .collect(),
        move || proj.preview_viewport.get().background.to_string(),
        move |value| {
            proj.preview_viewport
                .update(|v| v.background = value.parse().unwrap_or(0))
        },
    )
}

/// Less-used stage options behind one button: scenario preset, typed size,
/// what is behind the skin, sample line and personal NanaType settings.
pub fn settings(ui: Ui) -> AnyView {
    let proj = ui.proj();
    let open = signal(false);
    let host = proj.preview_host;
    widget(
        Popover::new()
            .trigger_icon(ti::ADJUSTMENTS, ui.now_t("pkgedit-stage-settings"))
            .bare_trigger(true)
            .compact_trigger(true)
            .placement(PopoverPlacement::Bottom)
            .width(kit::popover::MD),
    )
    .key("editor-stage-settings")
    .bind(move |p: &mut Popover| p.open = open.get())
    .on(move |e: &PopoverToggled| open.set(e.open))
    .on(move |_: &PopoverClosed| open.set(false))
    .children(
        widget(Stack::column(0.).gap_step(kit::gap::step::CONTROL)).children((
            hint(tr(ui, "pkgedit-stage-scenario")),
            scenario(ui),
            hint(ui.now_t("pkgedit-stage-size")),
            dimensions(ui),
            size_error(ui),
            hint(ui.now_t("pkgedit-stage-background")),
            background(ui),
            hint(ui.now_t("pkgedit-stage-sample")),
            sample(ui),
            widget(Checkbox::new(
                ui.now_t("pkgedit-simulate"),
                proj.preview_simulate.get_untracked(),
            ))
            .key("editor-preview-simulate")
            .bind(move |c: &mut Checkbox| c.checked = proj.preview_simulate.get())
            .on(move |e: &ToggleChanged| {
                host.skin_drafts.set(Default::default());
                proj.preview_simulate.set(e.checked);
            }),
        )),
    )
    .into_any()
}

/// The sample speaker and text the stage shows.
fn sample(ui: Ui) -> AnyView {
    let proj = ui.proj();
    widget(
        Stack::column(0.)
            .gap_step(kit::gap::step::TIGHT)
            .width(LengthSpec::Fill),
    )
    .children((
        widget(
            kit::text_input(proj.preview_speaker.get_untracked())
                .placeholder(ui.now_t("pkgedit-speaker"))
                .label(ui.now_t("pkgedit-speaker"))
                .size(ControlSize::Small),
        )
        .key("editor-preview-speaker")
        .bind(move |input: &mut nana_ui::runtime::TextInput| {
            super::views::sync_text(&mut input.state, proj.preview_speaker.get());
        })
        .on(move |e: &TextChanged| {
            proj.preview_scenario.set(SCENARIO_CUSTOM);
            proj.preview_speaker.set(e.value.to_string());
        }),
        widget(
            kit::text_area(proj.preview_text.get_untracked())
                .height(SAMPLE_H)
                .label(ui.now_t("pkgedit-stage-sample")),
        )
        .key("editor-preview-text")
        .bind(move |area: &mut nana_ui::runtime::TextArea| {
            super::views::sync_text(&mut area.state, proj.preview_text.get());
        })
        .on(move |e: &TextChanged| {
            proj.preview_scenario.set(SCENARIO_CUSTOM);
            proj.preview_text.set(e.value.to_string());
        }),
    ))
    .into_any()
}

/// The parameter test values of the draft skin, never written to it.
pub fn params(ui: Ui) -> AnyView {
    let proj = ui.proj();
    let host = proj.preview_host;
    dynamic(
        move || {
            proj.package_editor
                .with(|v| v.as_ref().map(|v| Arc::as_ptr(&v.report) as usize))
        },
        move |_| {
            proj.package_editor
                .get_untracked()
                .and_then(|v| v.report.skin.clone())
                .and_then(|skin| {
                    nanatype_frame::ui::param_controls::view(host, &skin.meta.id.clone(), skin)
                })
                .unwrap_or_else(|| hint(ui.now_t("pkgedit-params-none")))
        },
    )
    .into_any()
}

fn size_error(ui: Ui) -> AnyView {
    let proj = ui.proj();
    dynamic(
        move || proj.preview_size.get(),
        move |size| {
            if size.iter().enumerate().any(|(i, v)| {
                !v.trim().is_empty()
                    && v.trim().parse::<f32>().ok().is_none_or(|v| {
                        !v.is_finite() || !(if i == 0 { 160. } else { 96. }..=8192.).contains(&v)
                    })
            }) {
                widget(
                    kit::Type::Caption
                        .text(ui.now_t("pkgedit-preview-size-error"))
                        .color(SemanticColorRole::Danger),
                )
                .key("editor-preview-size-error")
                .into_any()
            } else {
                widget(Stack::column(0.)).into_any()
            }
        },
    )
    .into_any()
}

/// Shown while the stage draws an older skin than the source.
pub fn stale(ui: Ui) -> AnyView {
    let proj = ui.proj();
    widget(
        nana_ui::runtime::Button::new(ui.now_t("pkgedit-preview-stale"))
            .icon(ti::CLOCK_PAUSE)
            .kind(nana_ui::ButtonKind::Ghost)
            .size(ControlSize::Small),
    )
    .key("editor-preview-stale")
    .visible(move || {
        proj.package_editor
            .with(|v| v.as_ref().is_some_and(|v| v.preview_stale))
    })
    .into_any()
}

/// Synchronize editor preview options onto the isolated `preview_host` `Stage`
/// before building `stage_view_options`, eliminating reactive `watch_effect` ping-pong.
fn sync_preview_host(ui: Ui, proj: ProjectUi, base: &nanatype_theme::Skin) {
    let host = proj.preview_host;
    let mut settings = if proj.preview_simulate.get_untracked() {
        (*ui.settings.get_untracked()).clone()
    } else {
        nanatype_settings::Settings::default()
    };
    let mode = proj.preview_mode.get_untracked();
    settings.skin.motion = mode == 1;
    settings.skin.advanced_effects = mode != 3;
    let mut draft =
        preview::Draft::load(&settings, &base.meta.id, host, Some(base.dialogue.overscan));
    if let Some(current) = host
        .skin_drafts
        .with_untracked(|m| m.get(&base.meta.id).cloned())
    {
        draft.params = current.params;
    }
    let size = proj.preview_size.get_untracked();
    for pane in [&mut draft.display, &mut draft.history] {
        pane.width = size[0].clone();
        pane.height = size[1].clone();
    }
    if draft.profile(base).is_err() {
        let previous = host
            .skin_drafts
            .with_untracked(|m| m.get(&base.meta.id).cloned());
        for pane in [&mut draft.display, &mut draft.history] {
            pane.width = previous
                .as_ref()
                .map(|d| d.display.width.clone())
                .unwrap_or_default();
            pane.height = previous
                .as_ref()
                .map(|d| d.display.height.clone())
                .unwrap_or_default();
        }
    }
    let text = proj.preview_text.get_untracked();
    draft.display.text = text.clone();
    draft.history.text = text;
    host.preview_name
        .set_if_changed(proj.preview_speaker.get_untracked());
    host.reduced_motion
        .set_if_changed(mode == 2 || ui.reduced_motion.get_untracked());
    host.shader_preview.set_if_changed(mode == 1);
    host.settings.set(Arc::new(settings));
    if host
        .skin_drafts
        .with_untracked(|m| m.get(&base.meta.id) != Some(&draft))
    {
        host.skin_drafts.update(|m| {
            m.insert(base.meta.id.clone(), draft);
        });
    }
}

fn green_screen_stage(
    ui: Ui,
    host: super::Stage,
    assets: Arc<preview::StageAssets>,
    urls: Arc<std::collections::HashMap<String, String>>,
    surface: preview::Surface,
    width: nana_ui::runtime::view::Signal<f32>,
    options: preview::Viewport,
) -> AnyView {
    let available = width.get();
    let draft = preview::draft(host, &assets.base.meta.id, Some(assets.base.dialogue.overscan));
    assets.pick_family(&draft.pane(surface == preview::Surface::History).font);
    let Some((view, [w, h])) = preview::sample(
        host,
        &assets.base,
        &assets.base.meta.id,
        &draft,
        surface,
        urls,
    ) else {
        return hint(ui.now_t("skin-edit-invalid"));
    };
    let scale = options
        .zoom
        .unwrap_or_else(|| ((available - 24.0).max(1.0) / w).min(340.0 / h).min(1.0));
    let stage = widget(
        Stack::column(0.0)
            .width(LengthSpec::Px(w * scale))
            .height(LengthSpec::Px(h * scale))
            .with_layout(|l| {
                l.position = PositionSpec::Relative;
                l.overflow_x = OverflowSpec::Hidden;
                l.overflow_y = OverflowSpec::Hidden;
            }),
    )
    .key("skin-preview-box")
    .editor_part(host, "canvas")
    .children(
        widget(
            Stack::column(0.0)
                .width(LengthSpec::Px(w))
                .height(LengthSpec::Px(h))
                .with_layout(move |l| {
                    l.position = PositionSpec::Absolute;
                    l.offset_left = Some(LengthSpec::Px(0.0));
                    l.offset_top = Some(LengthSpec::Px(0.0));
                    l.pointer_events = Some(PointerEventsSpec::None);
                    l.transforms.transform = Some(PaintTransform {
                        a: scale,
                        b: 0.0,
                        c: 0.0,
                        d: scale,
                        e: 0.0,
                        f: 0.0,
                    });
                    l.transforms.origin = Some(TransformOrigin {
                        x: LengthSpec::Px(0.0),
                        y: LengthSpec::Px(0.0),
                    });
                }),
        )
        .key("skin-preview-canvas")
        .children(view),
    );
    let caption = format!("{} × {} px · {:.0}%", w.round(), h.round(), scale * 100.0);
    widget(Stack::column(0.).gap_step(kit::gap::step::CONTROL))
        .children((
            widget(
                Stack::column(0.)
                    .padding_xy(12., 12.)
                    .with_layout(move |l| {
                        l.paint_colors.background = Some(PaintColor::srgb(OBS_GREEN_SCREEN));
                    }),
            )
            .children(stage),
            hint(caption),
        ))
        .into_any()
}

/// The draft skin on its private stage, `width` wide.
pub fn stage(ui: Ui) -> AnyView {
    let proj = ui.proj();
    let width = signal(560_f32);
    let host = proj.preview_host;
    let prepared = signal(None::<(usize, nanatype_i18n::Locale, Arc<preview::StageAssets>)>);
    let stage = dynamic(
        move || {
            (
                proj.canvas_preview
                    .with(|s| s.as_ref().map(|s| Arc::as_ptr(s) as usize)),
                proj.package_editor
                    .with(|v| v.as_ref().map(|v| Arc::as_ptr(&v.report) as usize)),
                proj.package_editor_surface.get(),
                ui.locale.get(),
                proj.preview_simulate.get(),
                ui.settings.with(|s| Arc::as_ptr(s) as usize),
                proj.preview_mode.get(),
                proj.preview_size.get(),
                (proj.preview_text.get(), proj.preview_speaker.get()),
                (proj.preview_scenario.get(), proj.preview_viewport.get()),
                ui.reduced_motion.get(),
            )
        },
        move |(_, _, surface, _, _, _, _, _, _, (scenario_id, viewport), _)| {
            let Some(view) = proj.package_editor.get_untracked() else {
                return widget(Stack::column(0.)).into_any();
            };
            let (Some(skin), Some(files)) = (view.report.skin.clone(), view.report.files.clone())
            else {
                return hint(ui.now_t("pkgedit-preview-none"));
            };
            let key = Arc::as_ptr(&view.report) as usize;
            let locale = ui.locale.get_untracked();
            let cached = prepared
                .get_untracked()
                .filter(|(k, l, _)| *k == key && *l == locale)
                .map(|(_, _, a)| a);
            let assets = cached.unwrap_or_else(|| {
                let assets = Arc::new(preview::StageAssets::prepare(
                    (*skin).clone(),
                    move |p| files.read(p).ok(),
                    locale.tag(),
                ));
                prepared.set(Some((key, locale, assets.clone())));
                assets
            });
            let mut assets = proj
                .canvas_preview
                .get_untracked()
                .map(|skin| Arc::new(assets.with_dialogue(skin.dialogue.clone())))
                .unwrap_or(assets);

            // When previewing a portrait variant scenario, temporarily swap portrait image in preview.
            if *scenario_id == SCENARIO_PORTRAIT || *scenario_id >= SCENARIO_VARIANT_BASE {
                let idx = scenario_id.saturating_sub(SCENARIO_VARIANT_BASE);
                if let Some((_, img)) = assets.base.dialogue.portrait.variants.iter().nth(idx) {
                    let mut d = assets.base.dialogue.clone();
                    d.portrait.visible = true;
                    d.portrait.image = Some(img.clone());
                    assets = Arc::new(assets.with_dialogue(d));
                }
            }

            sync_preview_host(ui, proj, &assets.base);
            if viewport.background == 3 {
                green_screen_stage(
                    ui,
                    host,
                    assets,
                    view.report.urls.clone(),
                    *surface,
                    width,
                    *viewport,
                )
            } else {
                preview::stage_view_options(
                    host,
                    assets,
                    view.report.urls.clone(),
                    *surface,
                    width,
                    "skin-preview-box",
                    Some(proj.preview_viewport),
                )
            }
        },
    );
    widget(
        Stack::column(0.)
            .width(LengthSpec::Fill)
            .align(AlignSpec::Center),
    )
    .key("package-editor-preview")
    .on(move |e: &nana_ui::runtime::SizeChanged| width.set(e.width))
    .children((stage, size_error(ui)))
    .into_any()
}

/// The stage under its own controls: the files workspace's live preview.
pub fn compact(ui: Ui) -> AnyView {
    widget(
        Stack::column(0.)
            .gap_step(kit::gap::step::CONTROL)
            .padding_step(kit::inset::step::PANEL, kit::inset::step::BAR_Y)
            .width(LengthSpec::Fill),
    )
    .children((
        widget(
            Stack::row(0.)
                .gap_step(kit::gap::step::TIGHT)
                .align(AlignSpec::Center)
                .wrap(true),
        )
        .children((
            super::shell::sized(COMPACT_SELECT_W, surface(ui)),
            super::shell::sized(COMPACT_SELECT_W, scenario(ui)),
            super::shell::sized(COMPACT_SELECT_W, motion(ui)),
            replay(ui),
            super::shell::sized(COMPACT_SELECT_W, zoom(ui)),
            settings(ui),
            stale(ui),
        )),
        stage(ui),
    ))
    .into_any()
}
