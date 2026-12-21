use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use nana_ui::ButtonKind;
use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{AnyView, IntoView, dynamic, signal, widget};
use nana_ui::runtime::{
    Activate, Button, ColorChanged, Icon, IconButton, NumberChanged, NumberInput, NumberScrubbing,
    RangeField, RangeInput, RangeMarker, Select, SelectChanged, SelectOption, Stack, Switch,
    ToggleChanged,
};
use nana_ui_core::ControlSize;
use nana_ui_core::{AlignSpec, LengthSpec};
use nanatype_model::Rgba8;
use nanatype_skin::PreparedSkin;

use super::{Draft, change, draft};
use crate::msg::{FontImportFor, Msg, SkinMsg};
use crate::ui::Ui;
use crate::ui::kit::{self, gap, hint};
use crate::ui::settings::controls::{section, subheading};

/// The body size (px) and line height (× size) the profile accepts.
const SIZE_RANGE: (f64, f64) = (8.0, 200.0);
const LINE_RANGE: (f64, f64) = (1.0, 3.0);
const LINE_STEP: f64 = 0.05;

/// The line heights the slider snaps to: tight, comfortable, double and
/// the ends. The skin's own value joins them (see [`line_marks`]).
const LINE_SNAPS: [f64; 6] = [1.0, 1.2, 1.5, 2.0, 2.5, 3.0];

fn surface_key(base: &str, surface: &str) -> String {
    format!("{base}-{surface}")
}

/// `value` as a draft field: empty when it is the skin's own `default`, so
/// the field keeps following the skin.
fn unless_default(value: f32, default: f32) -> String {
    if (value - default).abs() < 1e-4 {
        String::new()
    } else {
        value.to_string()
    }
}

/// A small icon action labelled, and tooltipped, by `key`.
pub(super) fn action(ui: Ui, icon: Icon, key: &str) -> IconButton {
    kit::icon_button_small(icon, ui.now_t(key), true)
}

/// The body size: a number field, the skin's size while the draft has none.
fn size_field(ui: Ui, id: &str, surface: &str, default: f32) -> AnyView {
    let (read_key, write_key) = (surface.to_owned(), surface.to_owned());
    let read_id = id.to_owned();
    let write_id = id.to_owned();
    let write = move |value: f64| {
        change(ui, &write_id, |d| {
            d.pane_mut(&write_key).size = unless_default(value as f32, default)
        });
    };
    let read = move || {
        draft(ui, &read_id)
            .pane(&read_key)
            .size
            .trim()
            .parse::<f32>()
            .unwrap_or(default)
    };
    // The value last shown, so only outside changes (reset, discard)
    // replace what is being typed.
    let shown = Arc::new(AtomicU32::new(read().to_bits()));
    let mut input = kit::number_input(f64::from(read()))
        .range(SIZE_RANGE.0, SIZE_RANGE.1)
        .step(1.0)
        .label(ui.now_t("skin-edit-size"))
        .size(ControlSize::Small);
    kit::dense_width(Arc::make_mut(&mut input.style.layout));
    kit::dense_row(
        ui.now_t("skin-edit-size"),
        widget(input)
            .key(surface_key("skin-edit-size", surface))
            .bind(move |input: &mut NumberInput| {
                let v = read();
                if shown.swap(v.to_bits(), Ordering::Relaxed) != v.to_bits() {
                    input.assign(f64::from(v));
                }
            })
            // a drag previews as it goes, as the sliders do
            .on({
                let write = write.clone();
                move |e: &NumberScrubbing| write(e.value)
            })
            .on(move |e: &NumberChanged| write(e.value)),
    )
}

/// The slider's marks: [`LINE_SNAPS`] and the skin's `default`, which
/// stands in for a snap too close to tell apart on the track.
pub(super) fn line_marks(default: f64) -> Vec<RangeMarker> {
    let mut values: Vec<f64> = LINE_SNAPS
        .into_iter()
        .filter(|v| (v - default).abs() >= 0.1)
        .chain([default])
        .collect();
    values.sort_by(f64::total_cmp);
    values
        .into_iter()
        .map(|v| RangeMarker::new(v, ""))
        .collect()
}

/// A slider row's label, drawn like a [`kit::dense_row`]'s: the caption's
/// size in the text colour, so the column's labels read alike.
fn slider_label(text: String) -> AnyView {
    widget(nana_ui::runtime::Text::new(text).style(kit::Type::Caption.style())).into_any()
}

/// The row a slider runs across beside its label. Its thumb is shorter than
/// a small control, so the row keeps a small control's height: it then
/// stands as tall as the [`kit::dense_row`]s around it.
fn slider_row() -> nana_ui::runtime::view::El<Stack> {
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::GROUP)
            .align(AlignSpec::Center)
            .width(LengthSpec::Fill)
            .padding_xy(0.0, kit::inset::CHIP_Y)
            .with_layout(|l| {
                // Border box: the floor takes in the padding.
                l.min_height = Some(LengthSpec::Px(
                    nana_ui_core::UI_METRICS.small_control_height() + 2.0 * kit::inset::CHIP_Y,
                ));
            }),
    )
}

/// The line height: a slider across the row with its reading in the
/// thumb, marks it snaps to as it is dragged, and the skin's own line
/// height to go back to.
fn line_slider(ui: Ui, id: &str, surface: &str, default: f32) -> AnyView {
    let (read_key, write_key) = (surface.to_owned(), surface.to_owned());
    let read_id = id.to_owned();
    let write_id = id.to_owned();
    let (min, max) = LINE_RANGE;
    let skin_value = f64::from(default).clamp(min, max);
    let value = move || {
        draft(ui, &read_id)
            .pane(&read_key)
            .line_height
            .trim()
            .parse::<f64>()
            .unwrap_or(f64::from(default))
            .clamp(min, max)
    };
    let mut range = kit::compact_range(
        RangeField::new(value(), min, max, LINE_STEP)
            .value_thumb(true)
            .markers(line_marks(skin_value))
            .unit("×")
            .default_value(Some(skin_value))
            .label(ui.now_t("skin-edit-line"))
            .show_label(false),
    );
    // The track takes the row past the label, so dragging has room; the
    // marks stand for the ends the bounds used to spell out.
    let l = Arc::make_mut(&mut range.style.layout);
    l.flex_grow = Some(1.0);
    l.min_width = Some(LengthSpec::Px(0.0));
    slider_row()
        .children((
            slider_label(ui.now_t("skin-edit-line")),
            widget(range)
                .key(surface_key("skin-edit-line", surface))
                .bind(move |r: &mut RangeField| {
                    let v = value();
                    if (r.value - v).abs() > f64::EPSILON {
                        r.value = v;
                    }
                })
                .on(move |e: &RangeInput| {
                    // The skin's own mark may sit off the step; it stays exact.
                    let v = if (e.value - skin_value).abs() < 1e-6 {
                        skin_value
                    } else {
                        ((e.value / LINE_STEP).round() * LINE_STEP).clamp(min, max)
                    };
                    change(ui, &write_id, |d| {
                        d.pane_mut(&write_key).line_height = unless_default(v as f32, default)
                    });
                }),
        ))
        .into_any()
}

/// The font list for `query`: the skin's own first, then every built-in,
/// installed and imported family any of whose names holds it, each with its
/// localized name as a hint. `current` stays listed whatever the query, as
/// does a family saved before the list offered it.
fn font_options(ui: Ui, query: &str, current: &str) -> Vec<SelectOption> {
    let catalog = ui.media.font_catalog.get();
    let mut options = vec![SelectOption::new("", ui.now_t("common-skin-default"))];
    for f in catalog.iter() {
        if f.matches(query) || f.name.eq_ignore_ascii_case(current) {
            let mut option = SelectOption::new(f.name.clone(), f.name.clone());
            if let Some(hint) = f.hint() {
                option = option.hint(hint.to_owned());
            }
            options.push(option);
        }
    }
    if !current.is_empty()
        && !options
            .iter()
            .any(|o| o.value.eq_ignore_ascii_case(current))
    {
        options.push(SelectOption::new(current.to_owned(), current.to_owned()));
    }
    options
}

/// The skin-wide body font: a list of every family the app can draw, a
/// search field narrowing it, and an import for a missing font file.
fn font_select(ui: Ui, id: &str) -> AnyView {
    let query = signal(String::new());
    let read_id = id.to_owned();
    let write_id = id.to_owned();
    let import_id = id.to_owned();
    let mut select = Select::new(Some(String::new()))
        .label(ui.now_t("skin-edit-font"))
        .size(ControlSize::Small);
    kit::dense_width(Arc::make_mut(&mut select.style.layout));
    let search = kit::search_input(query)
        .placeholder(ui.now_t("font-search"))
        .accessible_name(ui.now_t("font-search"))
        .size(ControlSize::Small)
        .input_key("skin-font-search")
        .shell_style(|style| {
            let l = Arc::make_mut(&mut style.layout);
            l.min_width = Some(LengthSpec::Px(0.0));
            l.flex_grow = Some(1.0);
        });
    widget(
        Stack::column(0.0)
            .gap_step(gap::step::TIGHT)
            .width(LengthSpec::Fill),
    )
    .children((
        kit::dense_row(
            ui.now_t("skin-edit-font"),
            widget(select)
                .key("skin-edit-font")
                .bind(move |s: &mut Select| {
                    let font: Arc<str> = draft(ui, &read_id).font.trim().into();
                    let options = query.with(|q| font_options(ui, q, &font));
                    if s.options != options {
                        s.options = options;
                    }
                    if s.value.as_ref() != Some(&font) {
                        s.value = Some(font);
                    }
                })
                .on(move |e: &SelectChanged| {
                    change(ui, &write_id, |d| d.font = e.value.to_string());
                }),
        ),
        {
            let row = widget(
                Stack::row(0.0)
                    .gap_step(gap::step::TIGHT)
                    .align(AlignSpec::Center)
                    .width(LengthSpec::Fill),
            )
            .children((
                search,
                widget({
                    let mut btn = action(ui, ti::UPLOAD, "font-import");
                    Arc::make_mut(&mut btn.style.layout).flex_shrink = Some(0.0);
                    btn
                })
                .key("skin-font-import")
                .on_cx(move |_, _: &Activate, cx| {
                    cx.dispatch_program_all(Msg::ImportFont(FontImportFor::SkinText {
                        skin: import_id.clone(),
                    }));
                }),
            ));
            crate::ui::settings::controls::anchor("font-import", row)
        },
    ))
    .into_any()
}

/// Size, colour and line height of component `surface` in skin `id`.
pub(in crate::ui::settings) fn pane_fields(
    ui: Ui,
    id: &str,
    base: &PreparedSkin,
    surface: &str,
    log: bool,
) -> AnyView {
    let text = if log {
        base.history.text.clone()
    } else {
        base.dialogue.text.clone()
    };
    widget(
        Stack::column(0.0)
            .gap_step(gap::step::TIGHT)
            .width(LengthSpec::Fill),
    )
    .children((
        size_field(ui, id, surface, text.size),
        line_slider(ui, id, surface, text.line_height),
    ))
    .into_any()
}

/// One base-palette colour: a picker showing the skin's own colour while the
/// draft sets none.
fn palette_color(
    ui: Ui,
    id: &str,
    label_key: &str,
    key: &str,
    default: Rgba8,
    get: fn(&Draft) -> Option<Rgba8>,
    set: fn(&mut Draft, Option<Rgba8>),
) -> AnyView {
    let read_id = id.to_owned();
    let write_id = id.to_owned();
    let rgba = move || get(&draft(ui, &read_id)).unwrap_or(default);
    kit::dense_row(
        ui.now_t(label_key),
        widget(Stack::row(0.0).with_layout(kit::dense_width)).children(
            kit::color_field(rgba(), Some(ui.now_t(label_key)), rgba)
                .key(key.to_owned())
                .on(move |e: &ColorChanged| {
                    let c = crate::skin_theme::rgba8_from_f32(e.value);
                    change(ui, &write_id, |d| set(d, (c != default).then_some(c)));
                }),
        ),
    )
}

/// The four colours every part of the skin draws from, independent of any
/// component.
fn palette_fields(ui: Ui, id: &str, base: &PreparedSkin) -> AnyView {
    widget(
        Stack::column(0.0)
            .gap_step(gap::step::TIGHT)
            .width(LengthSpec::Fill),
    )
    .key("skin-palette")
    .children((
        subheading(ui, "skins-palette"),
        palette_color(
            ui,
            id,
            "skins-palette-text",
            "skin-palette-text",
            base.dialogue.text.color,
            |d| d.palette.text,
            |d, v| d.palette.text = v,
        ),
        palette_color(
            ui,
            id,
            "skins-palette-accent",
            "skin-palette-accent",
            base.palette().accent,
            |d| d.palette.accent,
            |d, v| d.palette.accent = v,
        ),
        palette_color(
            ui,
            id,
            "skins-palette-surface",
            "skin-palette-surface",
            base.dialogue.box_.color,
            |d| d.palette.surface,
            |d, v| d.palette.surface = v,
        ),
        palette_color(
            ui,
            id,
            "skins-palette-secondary",
            "skin-palette-secondary",
            base.dialogue.nameplate.color,
            |d| d.palette.secondary,
            |d, v| d.palette.secondary = v,
        ),
    ))
    .into_any()
}

/// Display component layout and parts: overflow, auto page turn, name plate
/// visibility and ornament scales.
pub(in crate::ui::settings) fn display_layout_fields(ui: Ui, id: &str) -> AnyView {
    widget(
        Stack::column(0.0)
            .gap_step(gap::step::TIGHT)
            .width(LengthSpec::Fill),
    )
    .visible(move || {
        !ui.chrome
            .settings
            .with(|s| crate::windows::display_single_line(s))
    })
    .children((
        overflow_select(ui, id),
        page_auto_slider(ui, id),
        part_fields(ui, id),
    ))
    .into_any()
}

/// What the dialogue box does with text taller than itself.
fn overflow_select(ui: Ui, id: &str) -> AnyView {
    use nanatype_model::Overflow;
    let read_id = id.to_owned();
    let write_id = id.to_owned();
    let options: Vec<SelectOption> = [
        ("skin", "skins-override-overflow-skin"),
        ("clip", "skins-override-overflow-clip"),
        ("scroll", "skins-override-overflow-scroll"),
        ("page", "skins-override-overflow-page"),
    ]
    .into_iter()
    .map(|(value, key)| SelectOption::new(value, ui.now_t(key)))
    .collect();
    let mut select = Select::new(Some(Arc::<str>::from("skin")))
        .options(options)
        .label(ui.now_t("skins-override-overflow"))
        .size(ControlSize::Small);
    kit::dense_width(Arc::make_mut(&mut select.style.layout));
    kit::dense_row(
        ui.now_t("skins-override-overflow"),
        widget(select)
            .key("skin-overflow")
            .bind(move |s: &mut Select| {
                let v: Arc<str> = draft(ui, &read_id)
                    .overflow
                    .map_or("skin", |o| o.key())
                    .into();
                if s.value.as_ref() != Some(&v) {
                    s.value = Some(v);
                }
            })
            .on(move |e: &SelectChanged| {
                let v = Overflow::from_key(&e.value);
                change(ui, &write_id, |d| d.overflow = v);
            }),
    )
}

/// In page mode, how long a full page stays before it turns on its own.
fn page_auto_slider(ui: Ui, id: &str) -> AnyView {
    let read_id = id.to_owned();
    let write_id = id.to_owned();
    let (min, max, step) = (0.0, 10.0, 0.5);
    let value = move || f64::from(draft(ui, &read_id).overflow_auto_ms.unwrap_or(0)) / 1000.0;
    let mut range = kit::compact_range(
        RangeField::new(value(), min, max, step)
            .value_thumb(true)
            .unit("s")
            .default_value(Some(0.0))
            .label(ui.now_t("skins-override-page-auto"))
            .show_label(false),
    );
    let l = Arc::make_mut(&mut range.style.layout);
    l.flex_grow = Some(1.0);
    l.min_width = Some(LengthSpec::Px(0.0));
    slider_row()
        .children((
            slider_label(ui.now_t("skins-override-page-auto")),
            widget(range)
                .key("skin-page-auto")
                .bind(move |r: &mut RangeField| {
                    let v = value();
                    if (r.value - v).abs() > f64::EPSILON {
                        r.value = v;
                    }
                })
                .on(move |e: &RangeInput| {
                    let v = ((e.value / step).round() * step).clamp(min, max);
                    change(ui, &write_id, |d| {
                        d.overflow_auto_ms = (v > 0.0).then_some((v * 1000.0) as u32)
                    });
                }),
        ))
        .into_any()
}

/// Whether the dialogue name plate shows, and the name plate's and the box
/// ornaments' scale: this skin's own, kept in the draft with the fields above.
pub(in crate::ui::settings) fn part_fields(ui: Ui, id: &str) -> AnyView {
    let read_id = id.to_owned();
    let write_id = id.to_owned();
    let shown = move || draft(ui, &read_id).name_visible != Some(false);
    let switch = kit::compact_switch(shown());
    widget(
        Stack::column(0.0)
            .gap_step(gap::step::TIGHT)
            .width(LengthSpec::Fill),
    )
    .children((
        kit::dense_row(
            ui.now_t("skins-override-name-visible"),
            widget(switch)
                .key("skin-part-name-visible")
                .bind(move |s: &mut Switch| {
                    let v = shown();
                    if s.checked != v {
                        s.checked = v;
                    }
                })
                .on(move |e: &ToggleChanged| {
                    let v = e.checked;
                    change(ui, &write_id, |d| d.name_visible = (!v).then_some(false));
                }),
        ),
        part_scale_slider(
            ui,
            id,
            "skins-override-name-scale",
            "skin-part-name-scale",
            |d| d.name_scale,
            |d, v| d.name_scale = v,
        ),
        part_scale_slider(
            ui,
            id,
            "skins-override-decor-scale",
            "skin-part-decor-scale",
            |d| d.decor_scale,
            |d, v| d.decor_scale = v,
        ),
    ))
    .into_any()
}

/// A part's scale across [`nanatype_settings::SKIN_PART_SCALE`], laid out
/// like the line height: a slider across the row with its reading in the
/// thumb. The skin's own size leaves the draft empty.
fn part_scale_slider(
    ui: Ui,
    id: &str,
    label_key: &str,
    key: &str,
    get: fn(&Draft) -> Option<f32>,
    set: fn(&mut Draft, Option<f32>),
) -> AnyView {
    let read_id = id.to_owned();
    let write_id = id.to_owned();
    let (min, max, step) = nanatype_settings::SKIN_PART_SCALE;
    let value = move || f64::from(get(&draft(ui, &read_id)).unwrap_or(1.0)).clamp(min, max);
    let mut range = kit::compact_range(
        RangeField::new(value(), min, max, step)
            .value_thumb(true)
            .markers(vec![RangeMarker::new(1.0, "")])
            .unit("×")
            .default_value(Some(1.0))
            .label(ui.now_t(label_key))
            .show_label(false),
    );
    let l = Arc::make_mut(&mut range.style.layout);
    l.flex_grow = Some(1.0);
    l.min_width = Some(LengthSpec::Px(0.0));
    slider_row()
        .children((
            slider_label(ui.now_t(label_key)),
            widget(range)
                .key(key.to_owned())
                .bind(move |r: &mut RangeField| {
                    let v = value();
                    if (r.value - v).abs() > f64::EPSILON {
                        r.value = v;
                    }
                })
                .on(move |e: &RangeInput| {
                    let v = ((e.value / step).round() * step).clamp(min, max);
                    let kept = ((v - 1.0).abs() > 1e-3).then_some(v as f32);
                    change(ui, &write_id, |d| set(d, kept));
                }),
        ))
        .into_any()
}

fn font_missing(font: &str, fallback_font: bool, imported: &[crate::fonts::Family]) -> bool {
    let trimmed = font.trim();
    if trimmed.is_empty() {
        return fallback_font;
    }
    // Imported after an earlier check may have cached it as missing.
    if imported.iter().any(|f| {
        f.name.eq_ignore_ascii_case(trimmed)
            || f.aliases.iter().any(|a| a.eq_ignore_ascii_case(trimmed))
    }) {
        return false;
    }
    !crate::skin_theme::available(trimmed)
}

/// Whether `d` sets nothing of its own, so every field follows the skin.
#[cfg(test)]
pub(super) fn follows_skin(d: &Draft) -> bool {
    d.font.is_empty()
        && d.panes.values().all(|pane| *pane == super::Pane::default())
        && *d
            == Draft {
                font: d.font.clone(),
                panes: d.panes.clone(),
                sample: d.sample.clone(),
                ..Default::default()
            }
}

/// Every field of skin `id`'s draft in one column, as the outer skin card
/// shows them.
#[cfg(test)]
pub(super) fn editor(ui: Ui, id: &str, base: Arc<PreparedSkin>, fallback_font: bool) -> AnyView {
    use nanatype_settings::{SURFACE_DISPLAY, SURFACE_HISTORY};
    widget(
        Stack::column(0.0)
            .gap_step(gap::step::GROUP)
            .width(LengthSpec::Fill),
    )
    .children((
        crate::ui::param_controls::view(*ui, id, base.clone()),
        font_select(ui, id),
        palette_fields(ui, id, &base),
        pane_fields(ui, id, &base, SURFACE_DISPLAY, false),
        display_layout_fields(ui, id),
        pane_fields(ui, id, &base, SURFACE_HISTORY, true),
        save_bar(
            ui,
            id,
            base,
            fallback_font,
            |d, _| {
                *d = Draft {
                    sample: std::mem::take(&mut d.sample),
                    ..Default::default()
                }
            },
            None,
        ),
    ))
    .into_any()
}

/// Where skin `id`'s draft stands, and Reset (by `reset`), Discard and Save
/// beside it.
pub(in crate::ui::settings) fn save_bar(
    ui: Ui,
    id: &str,
    base: Arc<PreparedSkin>,
    fallback_font: bool,
    reset: fn(&mut Draft, &str),
    surface: Option<String>,
) -> AnyView {
    let reset_id = id.to_owned();
    let discard_id = id.to_owned();
    let save_id = id.to_owned();
    let valid_id = id.to_owned();
    let valid_base = base.clone();
    let save_base = base.clone();
    let status_id = id.to_owned();
    let pick_id = id.to_owned();
    let reset_surface = surface.unwrap_or_default();
    let status = dynamic(
        move || {
            (
                draft(ui, &status_id),
                ui.chrome
                    .settings
                    .with(|s| s.skin.personalizations.get(&status_id).cloned()),
                ui.media.user_fonts.get(),
            )
        },
        move |(d, saved, imported)| {
            let Ok(profile) = d.profile(&base) else {
                return hint(ui.now_t("skin-edit-invalid"));
            };
            let mut notes = Vec::new();
            let fonts = [d.font.clone()];
            // A built-in font the draft names is registered by the sample;
            // register it here too, whichever of them runs first.
            for font in &fonts {
                ui.media.skin_preview.with_untracked(|p| {
                    if let Some(p) = p.as_ref().filter(|p| p.id == pick_id) {
                        p.assets.pick_family(font);
                    }
                });
            }
            if fonts
                .iter()
                .any(|f| font_missing(f, fallback_font, imported))
            {
                notes.push(ui.now_t("skin-edit-font-missing"));
            }
            notes.push(ui.now_t(if saved.clone().unwrap_or_default() == profile {
                "skin-edit-saved"
            } else {
                "skin-edit-draft-hint"
            }));
            hint(notes.join("\n"))
        },
    );
    // Where the draft stands on the left, what can be done with it on the
    // right.
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::CONTROL)
            .align(AlignSpec::Center)
            .width(LengthSpec::Fill)
            .wrap(true)
            .with_layout(|l| l.row_gap = Some(LengthSpec::Px(gap::TIGHT))),
    )
    .children((
        widget(kit::grow_column_step(gap::step::TIGHT)).children(status),
        widget(
            Stack::row(0.0)
                .gap_step(gap::step::CONTROL)
                .align(AlignSpec::Center)
                .with_layout(|l| l.flex_shrink = Some(0.0)),
        )
        .children((
            widget(action(ui, ti::RESTORE, "skin-edit-reset")).on(move |_: &Activate| {
                let key = reset_surface.clone();
                change(ui, &reset_id, |d| reset(d, &key))
            }),
            widget(action(ui, ti::ARROW_BACK_UP, "skin-edit-discard")).on(move |_: &Activate| {
                ui.preview.skin_drafts.update(|m| {
                    m.remove(&discard_id);
                });
            }),
            widget(
                Button::new(ui.now_t("skin-edit-save"))
                    .icon(ti::DEVICE_FLOPPY)
                    .size(ControlSize::Small)
                    .kind(ButtonKind::Primary),
            )
            .key("skin-edit-save")
            .bind(move |b: &mut Button| {
                b.disabled = draft(ui, &valid_id).profile(&valid_base).is_err()
            })
            .on_cx(move |_, _: &Activate, cx| {
                if let Ok(profile) = draft(ui, &save_id).profile(&save_base) {
                    cx.dispatch_program_all(Msg::Skin(SkinMsg::SavePersonalization {
                        id: save_id.clone(),
                        profile,
                    }));
                }
            }),
        )),
    ))
    .into_any()
}

/// The outer skin card's fields: skin-wide params and presets, shared font
/// and base palette.
pub(super) fn controls(ui: Ui, id: &str, base: Arc<PreparedSkin>, fallback_font: bool) -> AnyView {
    let params = crate::ui::param_controls::view(*ui, id, base.clone());
    let skin_fields = widget(
        Stack::column(0.0)
            .gap_step(gap::step::CONTROL)
            .width(LengthSpec::Fill),
    )
    .children((font_select(ui, id), palette_fields(ui, id, &base)));
    widget(
        Stack::column(0.0)
            .gap_step(gap::step::GROUP)
            .width(LengthSpec::Fill),
    )
    .children((
        params,
        crate::ui::settings::controls::anchor(
            "skins-settings",
            section(ui, "skins-settings", vec![kit::block(skin_fields)]),
        ),
        save_bar(
            ui,
            id,
            base,
            fallback_font,
            |d, _| {
                d.params = Default::default();
                d.clear_visual_style();
            },
            None,
        ),
    ))
    .into_any()
}
