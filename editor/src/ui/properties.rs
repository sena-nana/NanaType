//! The inspector: grouped semantic controls in Artist Mode backed by
//! [`schema`], full raw fields & source navigation in Developer Mode, with
//! inheritance markers, one-click parameter binding, and inline/modal 9-slice
//! editing. The source remains authoritative and is one click away.

#[path = "nine_slice.rs"]
pub mod nine_slice;
#[path = "schema.rs"]
pub mod schema;

use super::{
    Ui,
    controls::hint,
    kit,
    views::{buffer, buffer_msg},
};
use crate::session::EditorView;
use crate::{msg::Msg, session::Action};
use nana_ui::runtime::view::{
    AnyView, IntoView, Signal, collapse, disclosure_toggle, dynamic, segmented, segmented_option,
    signal, widget,
};
use nana_ui::runtime::{
    Activate, Button, Checkbox, ColorChanged, ColorField, IconButton, NumberChanged, NumberInput,
    ScrubChanged, ScrubField, SegmentedControl, Select, SelectChanged, SelectOption, Stack, Switch,
    Text, TextChanged, ToggleChanged,
};
use nana_ui::{ButtonKind, icons_tabler as ti};
use nana_ui_core::{
    AlignSpec, BackgroundImage, BackgroundImageFit, ControlSize, CssGradient, GradientStop,
    LengthSpec, LinearGradient, PaintColor, RadiusTier, SemanticColorRole,
};
use nanatype_model::Rgba8;
use nanatype_theme::editor::AssetKind;
use nanatype_theme::{
    Anchor, ColorRole, Len, MANIFEST, PACKAGE_MANIFEST, PackageCapability, TomlTable,
    editor::{self, PropertyValue as Value},
};
pub use nanatype_theme::editor::table_range;
use schema::{
    ANCHOR_GRID, AssetKindFilter, BUILTIN_FONTS, BoxOrder, COLOR_ROLES, ControlKind, EnumItem,
    FieldSchema, ListKind, NineSliceTarget, SectionSchema, ViewMode, anchor_name,
    anchor_offset_preserve_position, convert_len_unit, effective_view_mode, format_len_toml,
    parse_anchor, parse_len, resolve_color_ref, resolve_color_role, section_for, session_prefs,
    update_session_prefs,
};
use std::collections::BTreeSet;
use std::sync::Arc;

#[derive(Clone, Copy)]
struct InspectorSignals {
    view_mode: Signal<Option<ViewMode>>,
    nine_slice_target: Signal<Option<NineSliceTarget>>,
    anchor_keep_pos: Signal<bool>,
}

/// The inspector's label column.
const LABEL_W: f32 = 104.0;
/// A new field's value.
const NEW_VALUE_H: f32 = 64.0;

pub(crate) fn tr(ui: Ui, key: &str) -> String {
    let translated = ui.now_t(key);
    if translated == key {
        schema::fallback_t(key).unwrap_or(key).to_owned()
    } else {
        translated
    }
}

fn button(ui: Ui, key: &str) -> Button {
    Button::new(tr(ui, key))
        .size(ControlSize::Small)
        .kind(ButtonKind::Ghost)
}

fn commit_decl(file: &str, path: &[String], value: Option<String>, unbind: bool) -> Msg {
    Msg::PackageEditor(Action::SetDeclaration {
        file: file.to_owned(),
        path: path.to_vec(),
        value,
        unbind,
    })
}

fn toml_string(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into())
}

fn as_f64(value: &Value) -> Option<f64> {
    match value {
        Value::Integer(i) => Some(*i as f64),
        Value::Float(f) => Some(*f),
        _ => None,
    }
}

fn format_num(v: f64, whole: bool) -> String {
    if whole {
        format!("{}", v.round() as i64)
    } else {
        let r = (v * 100.0).round() / 100.0;
        if (r - r.round()).abs() < 1e-4 {
            format!("{:.1}", r)
        } else {
            format!("{r}")
        }
    }
}

fn round_clamp(v: f64, min: f64, max: f64, whole: bool) -> f64 {
    let c = v.clamp(min, max);
    if whole {
        c.round()
    } else {
        (c * 100.0).round() / 100.0
    }
}

/// `file`'s declared values over what it inherits, and its own declarations.
pub fn effective(view: &EditorView, file: &str) -> Result<(TomlTable, TomlTable), String> {
    let text = view.documents.get(file).ok_or_else(|| file.to_owned())?;
    let local = editor::parse_document(text).map_err(|e| e.to_string())?;
    let mut effective = if file == MANIFEST {
        (*view.properties).clone()
    } else if file == "sounds.toml" {
        editor::skin_properties(&Default::default())
            .unwrap_or_default()
            .into_iter()
            .filter(|(k, _)| k == "sounds")
            .collect()
    } else {
        Default::default()
    };
    effective.remove("meta");
    nanatype_theme::deep_merge(&mut effective, &local);
    if file == MANIFEST {
        for root in ["params", "param_groups", "presets"] {
            effective
                .entry(root)
                .or_insert_with(|| Value::Table(Default::default()));
        }
        effective
            .entry("param_checks")
            .or_insert_with(|| Value::Array(Vec::new()));
    }
    Ok((effective, local))
}

pub fn inspector(ui: Ui) -> AnyView {
    let proj = ui.proj();
    let file = proj.properties_file;
    let path = proj.properties_path;
    let signals = InspectorSignals {
        view_mode: proj.view_mode,
        nine_slice_target: proj.nine_slice_target,
        anchor_keep_pos: proj.anchor_keep_pos,
    };
    let view_mode_sig = signals.view_mode;
    let nine_slice_sig = signals.nine_slice_target;
    dynamic(
        move || {
            (
                file.get(),
                path.get(),
                view_mode_sig.get(),
                proj.package_editor.with(|v| {
                    v.as_ref().map(|v| {
                        (
                            v.documents.clone(),
                            v.revision,
                            Arc::as_ptr(&v.properties) as usize,
                        )
                    })
                }),
            )
        },
        move |(file, path_value, _, _)| {
            let Some(view) = proj.package_editor.get_untracked() else {
                return hint(String::new());
            };
            if !view.documents.contains_key(file) {
                return hint(ui.now_t("pkgedit-no-file"));
            }
            let (effective_tbl, local) = match effective(&view, file) {
                Ok(v) => v,
                Err(e) => return hint(e),
            };
            let table = if path_value.is_empty() {
                Some(&effective_tbl)
            } else {
                editor::value_at(&effective_tbl, path_value).and_then(Value::as_table)
            };
            let Some(table) = table else {
                return hint(ui.now_t("pkgedit-property-select"));
            };
            let editable = view.files.iter().any(|f| f.path == *file && f.editable);
            let has_lua = view
                .metadata
                .as_ref()
                .is_some_and(|m| m.capabilities.contains(&PackageCapability::Lua));
            let mode = view_mode_sig
                .get_untracked()
                .unwrap_or_else(|| effective_view_mode(proj.id, has_lua));

            let mut rows = vec![title(ui, file, path_value, editable, &view, mode, signals)];

            // Inline 9-slice editor drawer fallback when root OverlayHost modal isn't mounted yet.
            let modal_mounted = session_prefs(proj.id).modal_mounted;
            if !modal_mounted {
                rows.push(
                    dynamic(
                        move || nine_slice_sig.get(),
                        move |target| {
                            let Some(target) = target.clone() else {
                                return widget(Stack::column(0.)).into_any();
                            };
                            widget(
                                Stack::column(0.)
                                    .gap_step(kit::gap::step::HAIR)
                                    .width(LengthSpec::Fill),
                            )
                            .children((
                                widget(
                                    Stack::row(0.)
                                        .align(AlignSpec::Center)
                                        .width(LengthSpec::Fill),
                                )
                                .children((
                                    widget(
                                        kit::Type::Overline
                                            .text(tr(ui, "pkgedit-9s-title"))
                                            .truncating(),
                                    ),
                                    kit::spacer(),
                                    widget(super::shell::tool(
                                        ti::X,
                                        tr(ui, "pkgedit-9s-close"),
                                    ))
                                    .on(move |_: &Activate| {
                                        super::set_nine_slice_target(ui, None);
                                    }),
                                )),
                                nine_slice::editor_panel(ui, target, true),
                            ))
                            .into_any()
                        },
                    )
                    .into_any(),
                );
            }

            let matched_section = section_for(file, path_value);
            if mode == ViewMode::Artist
                && let Some(section) = matched_section
            {
                rows.extend(render_artist_section(
                    ui,
                    &view,
                    file,
                    path_value,
                    table,
                    &effective_tbl,
                    &local,
                    editable,
                    section,
                    signals,
                ));
            } else {
                rows.extend(render_developer_section(
                    ui,
                    &view,
                    file,
                    path_value,
                    table,
                    &effective_tbl,
                    &local,
                    editable,
                    matched_section,
                    signals,
                ));
            }

            widget(
                Stack::column(0.)
                    .gap_step(kit::gap::step::TIGHT)
                    .padding_xy(kit::gap::CONTROL, kit::gap::TIGHT)
                    .width(LengthSpec::Fill),
            )
            .children(rows)
            .into_any()
        },
    )
    .into_any()
}

#[allow(clippy::too_many_arguments)]
fn render_artist_section(
    ui: Ui,
    view: &EditorView,
    file: &str,
    path_value: &[String],
    table: &TomlTable,
    effective_tbl: &TomlTable,
    local: &TomlTable,
    editable: bool,
    section: &'static SectionSchema,
    signals: InspectorSignals,
) -> Vec<AnyView> {
    let mut out = Vec::new();
    let mut handled_keys = BTreeSet::new();

    for grp in section.groups {
        let fields_in_group: Vec<&'static FieldSchema> = section
            .fields
            .iter()
            .filter(|f| f.group == grp.id && !f.developer_only)
            .collect();
        if fields_in_group.is_empty() {
            continue;
        }
        let mut group_rows = Vec::new();
        let mut any_local_override = false;

        for field in &fields_in_group {
            handled_keys.insert(field.key);
            let mut field_path = path_value.to_vec();
            field_path.push(field.key.to_owned());
            let is_local = editor::value_at(local, &field_path).is_some();
            any_local_override |= is_local;

            match field.control {
                ControlKind::OptionalSection { .. } => {
                    let current_opt = table.get(field.key).and_then(Value::as_table);
                    group_rows.push(render_optional_section_card(
                        ui,
                        file,
                        &field_path,
                        field,
                        current_opt,
                        is_local,
                        editable,
                    ));
                }
                _ => {
                    let Some(val) = table.get(field.key) else {
                        continue;
                    };
                    if matches!(val, Value::Table(t) if !t.contains_key("param")) {
                        continue;
                    }
                    group_rows.push(render_schema_field_row(
                        ui,
                        view,
                        file,
                        &field_path,
                        field,
                        val,
                        effective_tbl,
                        local,
                        editable,
                        signals,
                    ));
                }
            }
        }

        if group_rows.is_empty() {
            continue;
        }
        // Keep advanced groups hidden in Artist mode unless already customized locally.
        if grp.advanced && !any_local_override {
            continue;
        }
        let open = signal(grp.default_open || any_local_override);
        out.push(
            widget(
                kit::card_frame(RadiusTier::Md)
                    .padding_step(kit::inset::step::CARD, kit::inset::step::ROW_Y)
                    .gap_step(kit::gap::step::TIGHT)
                    .width(LengthSpec::Fill),
            )
            .children((
                disclosure_toggle(tr(ui, grp.title_key), open).size(ControlSize::Small),
                collapse(
                    open,
                    widget(Stack::column(0.).gap_step(kit::gap::step::TIGHT).width(LengthSpec::Fill))
                        .children(group_rows),
                ),
            ))
            .into_any(),
        );
    }

    // Sub-tables not covered by OptionalSectionCard remain directly navigable.
    let proj_path = ui.proj().properties_path;
    for (key, value) in table {
        if handled_keys.contains(key.as_str()) {
            continue;
        }
        if matches!(value, Value::Table(t) if !t.contains_key("param")) {
            let mut target = path_value.to_vec();
            target.push(key.clone());
            out.push(group_nav_button(proj_path, key, target));
        }
    }

    // Unknown / unmodeled scalar/array fields tucked into a collapsed disclosure.
    let mut unknown_rows = Vec::new();
    for (key, value) in table {
        if handled_keys.contains(key.as_str()) {
            continue;
        }
        if matches!(value, Value::Table(t) if !t.contains_key("param")) {
            continue;
        }
        let mut target = path_value.to_vec();
        target.push(key.clone());
        unknown_rows.push(property(
            ui,
            file,
            &target,
            key,
            value,
            local,
            editable,
            LABEL_W,
        ));
    }
    if !unknown_rows.is_empty() {
        let open = signal(false);
        out.push(
            widget(
                kit::card_frame(RadiusTier::Md)
                    .padding_step(kit::inset::step::CARD, kit::inset::step::ROW_Y)
                    .gap_step(kit::gap::step::TIGHT)
                    .width(LengthSpec::Fill),
            )
            .children((
                disclosure_toggle(tr(ui, "pkgedit-unknown-fields"), open)
                    .size(ControlSize::Small),
                collapse(
                    open,
                    widget(Stack::column(0.).gap_step(kit::gap::step::TIGHT).width(LengthSpec::Fill))
                        .children(unknown_rows),
                ),
            ))
            .into_any(),
        );
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn render_developer_section(
    ui: Ui,
    view: &EditorView,
    file: &str,
    path_value: &[String],
    table: &TomlTable,
    effective_tbl: &TomlTable,
    local: &TomlTable,
    editable: bool,
    matched_section: Option<&'static SectionSchema>,
    signals: InspectorSignals,
) -> Vec<AnyView> {
    let proj_path = ui.proj().properties_path;
    let mut out = Vec::new();
    let (groups, values): (Vec<_>, Vec<_>) = table
        .iter()
        .partition(|(_, v)| matches!(v, Value::Table(t) if !t.contains_key("param")));

    for (key, value) in values {
        if file == PACKAGE_MANIFEST
            && matches!(key.as_str(), "id" | "format" | "schema" | "derived_from")
        {
            continue;
        }
        let mut target = path_value.to_vec();
        target.push(key.clone());
        if let Some(field) = matched_section.and_then(|s| s.field(key))
            && !matches!(field.control, ControlKind::OptionalSection { .. })
        {
            out.push(render_schema_field_row(
                ui,
                view,
                file,
                &target,
                field,
                value,
                effective_tbl,
                local,
                editable,
                signals,
            ));
        } else {
            out.push(property(
                ui, file, &target, key, value, local, editable, LABEL_W,
            ));
        }
    }

    for (key, _) in groups {
        let mut target = path_value.to_vec();
        target.push(key.clone());
        out.push(group_nav_button(proj_path, key, target));
    }

    // In Developer mode, show disabled OptionalSection switches too so tables can be added cleanly.
    if let Some(sec) = matched_section {
        for field in sec.fields {
            if let ControlKind::OptionalSection { .. } = field.control
                && !table.contains_key(field.key)
            {
                let mut target = path_value.to_vec();
                target.push(field.key.to_owned());
                out.push(render_optional_section_card(
                    ui,
                    file,
                    &target,
                    field,
                    None,
                    false,
                    editable,
                ));
            }
        }
    }

    out.push(add_field(ui, file, path_value, table, editable));
    out
}

fn group_nav_button(proj_path: Signal<Vec<String>>, key: &str, target: Vec<String>) -> AnyView {
    let key_str = format!("editor-properties-group:{}", target.join("."));
    widget(Stack::row(0.).width(LengthSpec::Fill))
        .children(
            widget(
                Button::new(key.to_owned())
                    .icon(ti::CHEVRON_RIGHT)
                    .kind(ButtonKind::Ghost)
                    .size(ControlSize::Small),
            )
            .key(key_str)
            .on(move |_: &Activate| proj_path.set(target.clone())),
        )
        .into_any()
}

/// The table's name, where it sits, mode switcher, and the way back up.
fn title(
    ui: Ui,
    file: &str,
    path_value: &[String],
    editable: bool,
    view: &EditorView,
    mode: ViewMode,
    _signals: InspectorSignals,
) -> AnyView {
    let proj = ui.proj();
    let path = proj.properties_path;
    let name = path_value
        .last()
        .cloned()
        .unwrap_or_else(|| file.to_owned());
    let parent = (!path_value.is_empty()).then(|| path_value[..path_value.len() - 1].to_vec());
    let mode_toggle = (file == MANIFEST).then(|| {
        widget(
            SegmentedControl::new()
                .size(ControlSize::Small)
                .label(ui.now_t("pkgedit-inspector")),
        )
        .children((
            segmented_option(Arc::<str>::from(tr(ui, "pkgedit-mode-artist")))
                .selected(move || mode == ViewMode::Artist)
                .on_select(move || super::set_view_mode(ui, Some(ViewMode::Artist))),
            segmented_option(Arc::<str>::from(tr(ui, "pkgedit-mode-developer")))
                .selected(move || mode == ViewMode::Developer)
                .on_select(move || super::set_view_mode(ui, Some(ViewMode::Developer))),
        ))
    });
    let parent_badge = (!view.derived_from.is_empty()).then(|| {
        kit::tag(format!(
            "{}: {}",
            tr(ui, "pkgedit-inherited-parent"),
            view.derived_from
        ))
    });

    widget(
        Stack::column(0.)
            .gap_step(kit::gap::step::HAIR)
            .padding_xy(0., kit::gap::TIGHT),
    )
    .key("editor-properties")
    .children((
        widget(
            Stack::row(0.)
                .gap_step(kit::gap::step::TIGHT)
                .align(AlignSpec::Center),
        )
        .children((
            parent.map(|parent| {
                widget(super::shell::tool(ti::ARROW_UP, ui.now_t("pkgedit-up")))
                    .key("editor-properties-up")
                    .on(move |_: &Activate| path.set(parent.clone()))
            }),
            widget(
                Stack::row(0.)
                    .grow(1.)
                    .shrink(1.)
                    .min_width(LengthSpec::Px(0.)),
            )
            .children(widget(kit::Type::Strong.text(name).truncating())),
            reveal_source(ui, file, path_value, view),
        )),
        widget(
            Stack::row(0.)
                .gap_step(kit::gap::step::TIGHT)
                .align(AlignSpec::Center)
                .wrap(true),
        )
        .children((
            widget(
                Text::new(
                    std::iter::once(file.to_owned())
                        .chain(path_value.iter().cloned())
                        .collect::<Vec<_>>()
                        .join(" › "),
                )
                .style(kit::Type::Small.mono())
                .color(SemanticColorRole::Muted)
                .truncating(),
            ),
            mode_toggle,
        )),
        parent_badge,
        (!editable).then(|| hint(ui.now_t("pkgedit-read-only"))),
    ))
    .into_any()
}

// ---------------------------------------------------------------------------
// Semantic controls
// ---------------------------------------------------------------------------

fn render_optional_section_card(
    ui: Ui,
    file: &str,
    path: &[String],
    field: &'static FieldSchema,
    current: Option<&TomlTable>,
    is_local: bool,
    editable: bool,
) -> AnyView {
    let ControlKind::OptionalSection {
        default_toml,
        sub_path,
    } = field.control
    else {
        return widget(Stack::row(0.)).into_any();
    };
    let enabled = current.is_some();
    let f_toggle = file.to_owned();
    let p_toggle = path.to_vec();
    let proj_path = ui.proj().properties_path;
    let edit_target = path.to_vec();
    let prop_key = format!("editor-property:{file}:{}", path.join("."));

    widget(
        Stack::row(0.)
            .gap_step(kit::gap::step::TIGHT)
            .align(AlignSpec::Center)
            .wrap(true)
            .width(LengthSpec::Fill),
    )
    .key(format!("editor-property-row:{file}:{}", path.join(".")))
    .children((
        inheritance_bar(is_local),
        widget(
            Stack::row(0.)
                .grow(1.)
                .shrink(1.)
                .min_width(LengthSpec::Px(0.)),
        )
        .children(widget(
            kit::Type::Caption
                .text(tr(ui, field.label_key))
                .color(if is_local {
                    SemanticColorRole::Accent
                } else {
                    SemanticColorRole::Muted
                })
                .truncating(),
        )),
        widget(
            Switch::new("", enabled)
                .accessible_name(tr(ui, field.label_key))
                .size(ControlSize::Small)
                .disabled(!editable),
        )
            .key(prop_key)
            .on_cx(move |_, e: &ToggleChanged, cx| {
                let next_val = e.checked.then(|| default_toml.to_owned());
                cx.dispatch_program_all(commit_decl(&f_toggle, &p_toggle, next_val, false));
            }),
        enabled.then(|| {
            let _ = sub_path;
            widget(
                Button::new(tr(ui, "pkgedit-opt-edit"))
                    .icon(ti::CHEVRON_RIGHT)
                    .size(ControlSize::Small)
                    .kind(ButtonKind::Ghost),
            )
            .on(move |_: &Activate| proj_path.set(edit_target.clone()))
        }),
    ))
    .into_any()
}

fn inheritance_bar(is_local: bool) -> AnyView {
    widget(
        Stack::column(0.)
            .width(LengthSpec::Px(2.0))
            .height(LengthSpec::Px(18.0))
            .shrink(0.)
            .surface(if is_local {
                SemanticColorRole::Accent
            } else {
                SemanticColorRole::Border
            }),
    )
    .into_any()
}

#[allow(clippy::too_many_arguments)]
fn render_schema_field_row(
    ui: Ui,
    view: &EditorView,
    file: &str,
    path: &[String],
    field: &'static FieldSchema,
    value: &Value,
    effective_tbl: &TomlTable,
    local: &TomlTable,
    editable: bool,
    signals: InspectorSignals,
) -> AnyView {
    let bound =
        editor::bound_at(local, path) || matches!(value, Value::Table(t) if t.contains_key("param"));
    let present = editor::value_at(local, path).is_some();
    let label_text = tr(ui, field.label_key);
    let prop_key = format!("editor-property:{file}:{}", path.join("."));
    let session = view.session;
    let form_key = format!("properties.{file}:{path:?}");
    let text = match value {
        Value::String(s) => s.clone(),
        _ => editor::literal(value),
    };
    let raw = buffer(ui, &form_key, text.clone());
    let linking = signal(false);

    let control_view: AnyView = if bound {
        // Bound values retain a clean text input + parameter popover/bind controls.
        raw_text_control(ui, file, path, value, &raw, &form_key, &text, session, editable, true)
    } else {
        match field.control {
            ControlKind::Toggle => {
                let b = value.as_bool().unwrap_or(false);
                let f = file.to_owned();
                let p = path.to_vec();
                let fk = form_key.clone();
                let init = text.clone();
                widget(
                    Switch::new("", raw.get_untracked().parse().unwrap_or(b))
                        .accessible_name(tr(ui, field.label_key))
                        .size(ControlSize::Small)
                        .disabled(!editable),
                )
                .key(prop_key)
                .bind(move |s: &mut Switch| s.checked = raw.get().parse().unwrap_or(false))
                .on_cx(move |_, e: &ToggleChanged, cx| {
                    let s = e.checked.to_string();
                    raw.set(s.clone());
                    cx.dispatch_program_all(buffer_msg(session, &fk, &s, &init));
                    cx.dispatch_program_all(commit_decl(&f, &p, Some(s), false));
                })
                .into_any()
            }
            ControlKind::Text { multiline, .. } => {
                if multiline {
                    let fk = form_key.clone();
                    let init_edit = text.clone();
                    let init_blur = text.clone();
                    let f = file.to_owned();
                    let p = path.to_vec();
                    let mut area = kit::text_area(raw.get_untracked()).height(NEW_VALUE_H);
                    let l = Arc::make_mut(&mut area.style.layout);
                    l.width = Some(LengthSpec::Fill);
                    super::views::on_blur(
                        widget(area)
                            .key(prop_key)
                            .bind(move |a: &mut nana_ui::runtime::TextArea| {
                                super::views::sync_text(&mut a.state, raw.get())
                            })
                            .on_cx(move |_, e: &TextChanged, cx| {
                                let s = e.value.to_string();
                                raw.set(s.clone());
                                cx.dispatch_program_all(buffer_msg(session, &fk, &s, &init_edit));
                            }),
                        move || {
                            let val = raw.get_untracked();
                            (val != init_blur)
                                .then(|| commit_decl(&f, &p, Some(toml_string(&val)), false))
                        },
                    )
                } else {
                    raw_text_control(
                        ui, file, path, value, &raw, &form_key, &text, session, editable, false,
                    )
                }
            }
            ControlKind::EnumSegmented(items) => {
                let label = tr(ui, field.label_key);
                render_enum_segmented(ui, file, path, value, items, &label, editable)
            }
            ControlKind::EnumSelect(items) => {
                render_enum_select(ui, file, path, value, items, editable)
            }
            ControlKind::AnchorGrid => {
                render_anchor_grid(ui, file, path, value, effective_tbl, editable, signals)
            }
            ControlKind::ColorOrRole { allow_role } => render_color_or_role(
                ui, file, path, value, effective_tbl, &raw, &form_key, &text, session, editable,
                allow_role,
            ),
            ControlKind::Number { min, max, step, whole, unit } => render_number_control(
                file, path, value, &raw, &form_key, &text, session, editable, min, max, step, whole,
                unit,
            ),
            ControlKind::Len { min, max, step, axis } => {
                render_len_control(ui, file, path, value, effective_tbl, editable, min, max, step, axis)
            }
            ControlKind::BoxFour { order, min, max, step, whole, unit } => render_box_four_control(
                ui, file, path, value, editable, order, min, max, step, whole, unit,
            ),
            ControlKind::Vec2 { min, max, step, whole, unit, labels, len_mode } => render_vec2_control(
                ui, file, path, value, effective_tbl, editable, min, max, step, whole, unit, labels,
                len_mode,
            ),
            ControlKind::AssetSlot { kind } => {
                render_asset_slot(ui, view, file, path, value, editable, kind)
            }
            ControlKind::RepeatableList(kind) => {
                render_repeatable_list(ui, view, file, path, value, effective_tbl, editable, kind)
            }
            ControlKind::OptionalSection { .. } => widget(Stack::row(0.)).into_any(),
        }
    };

    let mut children = vec![row_with_tools(
        ui,
        file,
        path,
        &label_text,
        present,
        bound,
        editable,
        value,
        local,
        control_view,
        effective_tbl,
        linking,
    )];

    // Add parameter bind / create / unbind panel when bindable.
    if let Some(bind_panel) = param_bind_panel(ui, view, file, path, value, bound, editable, effective_tbl, linking) {
        children.push(bind_panel);
    }

    widget(
        Stack::column(0.)
            .gap_step(kit::gap::step::HAIR)
            .width(LengthSpec::Fill),
    )
    .children(children)
    .into_any()
}

#[allow(clippy::too_many_arguments)]
fn row_with_tools(
    ui: Ui,
    file: &str,
    path: &[String],
    caption: &str,
    present: bool,
    bound: bool,
    editable: bool,
    _value: &Value,
    _local: &TomlTable,
    control: AnyView,
    _effective_tbl: &TomlTable,
    link_sig: Signal<bool>,
) -> AnyView {
    let reset_f = file.to_owned();
    let reset_p = path.to_vec();
    let bindable = is_bindable(file, path)
        && ui.proj().package_editor.with_untracked(|v| {
            v.as_ref()
                .and_then(|v| v.report.skin.as_ref())
                .is_some_and(|s| !s.params.is_empty())
        });

    widget(
        Stack::column(0.)
            .gap_step(kit::gap::step::HAIR)
            .width(LengthSpec::Fill),
    )
    .key(format!("editor-property-row:{file}:{}", path.join(".")))
    .children((
        widget(
            Stack::row(0.)
                .gap_step(kit::gap::step::TIGHT)
                .align(AlignSpec::Center)
                .width(LengthSpec::Fill),
        )
        .children((
            inheritance_bar(present),
            widget(
                Stack::row(0.)
                    .grow(1.)
                    .shrink(1.)
                    .min_width(LengthSpec::Px(0.))
                    .gap_step(kit::gap::step::HAIR)
                    .align(AlignSpec::Center),
            )
            .children((
                widget(
                    kit::Type::Caption
                        .text(caption)
                        .color(if present {
                            SemanticColorRole::Accent
                        } else {
                            SemanticColorRole::Muted
                        })
                        .truncating(),
                ),
                bound.then(|| kit::tag(tr(ui, "pkgedit-param-bound-chip"))),
            )),
            bindable.then(|| {
                widget(super::shell::tool(ti::LINK, ui.now_t("pkgedit-bind")))
                    .key(format!("editor-property-link:{file}:{}", path.join(".")))
                    .bind(move |b: &mut IconButton| b.selected = link_sig.get() || bound)
                    .on(move |_: &Activate| link_sig.update(|l| *l = !*l))
            }),
            widget(super::shell::tool(ti::RESTORE, tr(ui, "pkgedit-restore-default")))
                .key(format!("editor-property-inherit:{file}:{}", path.join(".")))
                .bind(move |b: &mut IconButton| b.disabled = !editable || !present)
                .on_cx(move |_, _: &Activate, cx| {
                    cx.dispatch_program_all(commit_decl(&reset_f, &reset_p, None, false));
                }),
        )),
        widget(
            Stack::column(0.)
                .width(LengthSpec::Fill)
                .with_layout(|l| l.padding_left = Some(LengthSpec::Px(8.0))),
        )
        .children(control),
    ))
    .into_any()
}

fn is_bindable(file: &str, path: &[String]) -> bool {
    file == MANIFEST
        && path.first().is_some_and(|p| {
            !matches!(
                p.as_str(),
                "params" | "param_groups" | "presets" | "param_checks" | "meta"
            )
        })
}

#[allow(clippy::too_many_arguments)]
fn raw_text_control(
    _ui: Ui,
    file: &str,
    path: &[String],
    value: &Value,
    raw: &Signal<String>,
    form_key: &str,
    original: &str,
    session: u64,
    editable: bool,
    unbind: bool,
) -> AnyView {
    let string = matches!(value, Value::String(_));
    let key = format!("editor-property:{file}:{}", path.join("."));
    let mut input = kit::text_input(raw.get_untracked())
        .size(ControlSize::Small)
        .read_only(!editable);
    {
        let l = Arc::make_mut(&mut input.style.layout);
        l.width = Some(LengthSpec::Fill);
        l.min_width = Some(LengthSpec::Px(0.));
    }
    let f = file.to_owned();
    let p = path.to_vec();
    let init_blur = original.to_owned();
    let init_edit = original.to_owned();
    let fk = form_key.to_owned();
    let raw_sig = *raw;
    let build_msg = move || {
        let val = raw_sig.get_untracked();
        if val == init_blur && !unbind {
            return None;
        }
        Some(commit_decl(
            &f,
            &p,
            Some(if string { toml_string(&val) } else { val }),
            unbind,
        ))
    };
    let (enter, leave) = (build_msg.clone(), build_msg);
    super::views::on_blur(
        widget(input)
            .key(key)
            .bind(move |a: &mut nana_ui::runtime::TextInput| {
                super::views::sync_text(&mut a.state, raw_sig.get())
            })
            .on_cx(move |_, e: &TextChanged, cx| {
                let s = e.value.to_string();
                raw_sig.set(s.clone());
                cx.dispatch_program_all(buffer_msg(session, &fk, &s, &init_edit));
            })
            .on_cx(move |_, _: &nana_ui::runtime::TextSubmitted, cx| {
                if let Some(msg) = enter() {
                    cx.dispatch_program_all(msg);
                }
            }),
        leave,
    )
}

fn render_enum_segmented(
    ui: Ui,
    file: &str,
    path: &[String],
    value: &Value,
    items: &'static [EnumItem],
    label: &str,
    editable: bool,
) -> AnyView {
    let cur = value.as_str().unwrap_or("").to_owned();
    let key = format!("editor-property:{file}:{}", path.join("."));
    let mut children = Vec::with_capacity(items.len());
    for item in items {
        let f = file.to_owned();
        let p = path.to_vec();
        let val = item.value;
        let selected = cur == val;
        children.push(
            segmented_option(Arc::<str>::from(tr(ui, item.label_key)))
                .selected(move || selected)
                .disabled(!editable)
                .on_cx(move |_, _: &nana_ui::runtime::SegmentedOptionChosen, cx| {
                    cx.dispatch_program_all(commit_decl(&f, &p, Some(toml_string(val)), false));
                }),
        );
    }
    let _ = segmented();
    let group_label = if label.is_empty() {
        path.last().map(String::as_str).unwrap_or("")
    } else {
        label
    };
    widget(
        SegmentedControl::new()
            .size(ControlSize::Small)
            .label(group_label),
    )
    .key(key)
    .children(children)
    .into_any()
}

fn render_enum_select(
    ui: Ui,
    file: &str,
    path: &[String],
    value: &Value,
    items: &'static [EnumItem],
    editable: bool,
) -> AnyView {
    let cur = value.as_str().map(str::to_owned);
    let key = format!("editor-property:{file}:{}", path.join("."));
    let f = file.to_owned();
    let p = path.to_vec();
    let options: Vec<SelectOption> = items
        .iter()
        .map(|it| SelectOption::new(it.value, tr(ui, it.label_key)))
        .collect();
    let mut sel = Select::new(cur).size(ControlSize::Small).options(options);
    sel.disabled = !editable;
    Arc::make_mut(&mut sel.style.layout).width = Some(LengthSpec::Fill);
    widget(sel)
        .key(key)
        .on_cx(move |_, e: &SelectChanged, cx| {
            cx.dispatch_program_all(commit_decl(&f, &p, Some(toml_string(&e.value)), false));
        })
        .into_any()
}

fn read_vec2_f32(table: &TomlTable, path: &[String], fallback: [f32; 2]) -> [f32; 2] {
    let Some(arr) = editor::value_at(table, path).and_then(Value::as_array) else {
        return fallback;
    };
    if arr.len() != 2 {
        return fallback;
    }
    let x = as_f64(&arr[0]).map(|v| v as f32).unwrap_or(fallback[0]);
    let y = as_f64(&arr[1]).map(|v| v as f32).unwrap_or(fallback[1]);
    [x, y]
}

fn render_anchor_grid(
    ui: Ui,
    file: &str,
    path: &[String],
    value: &Value,
    effective_tbl: &TomlTable,
    editable: bool,
    signals: InspectorSignals,
) -> AnyView {
    let cur_anchor = value
        .as_str()
        .and_then(parse_anchor)
        .unwrap_or(Anchor::TopLeft);
    let proj_id = ui.proj().id;
    let keep_pos = signals.anchor_keep_pos;
    let glyphs = ["↖", "↑", "↗", "←", "•", "→", "↙", "↓", "↘"];

    let mut rows = Vec::with_capacity(3);
    for r in 0..3 {
        let mut cells = Vec::with_capacity(3);
        for c in 0..3 {
            let idx = r * 3 + c;
            let target_anchor = ANCHOR_GRID[idx];
            let selected = cur_anchor == target_anchor;
            let f = file.to_owned();
            let p = path.to_vec();
            let parent_path = path[..path.len().saturating_sub(1)].to_vec();
            let eff = effective_tbl.clone();
            let mut btn = Button::new(glyphs[idx])
                .size(ControlSize::Small)
                .kind(if selected {
                    ButtonKind::Primary
                } else {
                    ButtonKind::Ghost
                })
                .disabled(!editable);
            Arc::make_mut(&mut btn.style.layout).width = Some(LengthSpec::Px(30.0));
            cells.push(
                widget(btn)
                    .on_cx(move |_, _: &Activate, cx| {
                        let name = anchor_name(target_anchor);
                        let mut ops = Vec::new();
                        if keep_pos.get_untracked() && !parent_path.is_empty() {
                            let mut off_path = parent_path.clone();
                            off_path.push("offset".into());
                            if editor::value_at(&eff, &off_path).is_some() {
                                let cur_offset = read_vec2_f32(&eff, &off_path, [0.0, 0.0]);
                                let box_size = read_vec2_f32(
                                    &eff,
                                    &["dialogue".into(), "region".into()],
                                    [760.0, 150.0],
                                );
                                let mut size_path = parent_path.clone();
                                size_path.push("size".into());
                                let elem_size = read_vec2_f32(&eff, &size_path, [120.0, 32.0]);
                                let next_off = anchor_offset_preserve_position(
                                    cur_anchor,
                                    target_anchor,
                                    cur_offset,
                                    box_size,
                                    elem_size,
                                );
                                ops.push((
                                    off_path,
                                    Some(format!(
                                        "[{}, {}]",
                                        format_num(f64::from(next_off[0]), false),
                                        format_num(f64::from(next_off[1]), false),
                                    )),
                                    false,
                                ));
                            }
                        }
                        ops.push((p.clone(), Some(toml_string(name)), false));
                        cx.dispatch_program_all(Msg::PackageEditor(Action::BatchDeclarations {
                            file: f.clone(),
                            ops,
                        }));
                    })
                    .into_any(),
            );
        }
        rows.push(
            widget(Stack::row(0.).gap_step(kit::gap::step::HAIR))
                .children(cells)
                .into_any(),
        );
    }

    let keep_switch = widget(
        Switch::new(tr(ui, "pkgedit-keep-pos"), keep_pos.get_untracked()).size(ControlSize::Small),
    )
    .bind(move |s: &mut Switch| s.checked = keep_pos.get())
    .on(move |e: &ToggleChanged| {
        keep_pos.set(e.checked);
        update_session_prefs(proj_id, |p| p.anchor_keep_pos = e.checked);
    });

    widget(Stack::column(0.).gap_step(kit::gap::step::HAIR).width(LengthSpec::Fill))
        .key(format!("editor-property:{file}:{}", path.join(".")))
        .children((
            widget(Stack::column(0.).gap_step(kit::gap::step::HAIR)).children(rows),
            keep_switch,
        ))
        .into_any()
}

#[allow(clippy::too_many_arguments)]
fn render_color_or_role(
    ui: Ui,
    file: &str,
    path: &[String],
    value: &Value,
    effective_tbl: &TomlTable,
    raw: &Signal<String>,
    form_key: &str,
    original: &str,
    session: u64,
    editable: bool,
    allow_role: bool,
) -> AnyView {
    let resolved = value
        .as_str()
        .and_then(|s| resolve_color_ref(s, effective_tbl))
        .unwrap_or(Rgba8::WHITE);
    let init_rgba = [
        resolved.r as f32 / 255.0,
        resolved.g as f32 / 255.0,
        resolved.b as f32 / 255.0,
        resolved.a as f32 / 255.0,
    ];
    let f = file.to_owned();
    let p = path.to_vec();
    let fk = form_key.to_owned();
    let init = original.to_owned();
    let raw_sig = *raw;
    let eff = effective_tbl.clone();

    let picker = widget(ColorField::new(init_rgba).size(ControlSize::Small))
        .bind(move |cf: &mut ColorField| {
            cf.disabled = !editable;
            if let Some(c) = resolve_color_ref(&raw_sig.get(), &eff) {
                let arr = [c.r, c.g, c.b, c.a].map(|v| v as f32 / 255.0);
                if cf.value != arr {
                    *cf = cf.clone().value(arr);
                }
            }
        })
        .on_cx(move |_, e: &ColorChanged, cx| {
            let c = e.value.map(|x| (x.clamp(0., 1.) * 255.).round() as u8);
            let hex = Rgba8::rgba(c[0], c[1], c[2], c[3]).to_hex();
            raw_sig.set(hex.clone());
            cx.dispatch_program_all(buffer_msg(session, &fk, &hex, &init));
            cx.dispatch_program_all(commit_decl(&f, &p, Some(toml_string(&hex)), false));
        });

    let hex_input = raw_text_control(
        ui, file, path, value, raw, form_key, original, session, editable, false,
    );

    let role_chips = allow_role.then(|| {
        let cur_role = value.as_str().and_then(ColorRole::parse);
        let mut chips = Vec::with_capacity(COLOR_ROLES.len());
        for (role, role_name, role_key) in COLOR_ROLES {
            let resolved_role = resolve_color_role(role, effective_tbl);
            let f_chip = file.to_owned();
            let p_chip = path.to_vec();
            let fk_chip = form_key.to_owned();
            let init_chip = original.to_owned();
            let swatch = widget(
                Stack::row(0.)
                    .width(LengthSpec::Px(10.0))
                    .height(LengthSpec::Px(10.0))
                    .radius(RadiusTier::Sm)
                    .with_layout(move |l| {
                        l.paint_colors.background = Some(PaintColor::srgb([
                            resolved_role.r as f32 / 255.0,
                            resolved_role.g as f32 / 255.0,
                            resolved_role.b as f32 / 255.0,
                            resolved_role.a as f32 / 255.0,
                        ]));
                    }),
            );
            let btn = widget(
                Button::new(tr(ui, role_key))
                    .size(ControlSize::Small)
                    .kind(if cur_role == Some(role) {
                        ButtonKind::Primary
                    } else {
                        ButtonKind::Ghost
                    })
                    .disabled(!editable),
            )
            .on_cx(move |_, _: &Activate, cx| {
                let s = role_name.to_owned();
                raw_sig.set(s.clone());
                cx.dispatch_program_all(buffer_msg(session, &fk_chip, &s, &init_chip));
                cx.dispatch_program_all(commit_decl(&f_chip, &p_chip, Some(toml_string(role_name)), false));
            });
            chips.push(
                widget(Stack::row(0.).gap_step(kit::gap::step::HAIR).align(AlignSpec::Center))
                    .children((swatch, btn))
                    .into_any(),
            );
        }
        widget(
            Stack::row(0.)
                .gap_step(kit::gap::step::HAIR)
                .wrap(true)
                .width(LengthSpec::Fill),
        )
        .children(chips)
    });

    widget(Stack::column(0.).gap_step(kit::gap::step::HAIR).width(LengthSpec::Fill))
        .children((
            widget(
                Stack::row(0.)
                    .gap_step(kit::gap::step::TIGHT)
                    .align(AlignSpec::Center)
                    .width(LengthSpec::Fill),
            )
            .children((hex_input, picker)),
            role_chips,
        ))
        .into_any()
}

#[allow(clippy::too_many_arguments)]
fn render_number_control(
    file: &str,
    path: &[String],
    value: &Value,
    raw: &Signal<String>,
    form_key: &str,
    original: &str,
    session: u64,
    editable: bool,
    min: f64,
    max: f64,
    step: f64,
    whole: bool,
    unit: &'static str,
) -> AnyView {
    let initial_num = as_f64(value).unwrap_or(min).clamp(min, max);
    let key = format!("editor-property:{file}:{}", path.join("."));
    let f = file.to_owned();
    let p = path.to_vec();
    let fk = form_key.to_owned();
    let init = original.to_owned();
    let raw_sig = *raw;

    let mut field = NumberInput::new(initial_num)
        .range(min, max)
        .step(step)
        .precision(if whole { 0 } else { 2 })
        .size(ControlSize::Small)
        .disabled(!editable);
    let l = Arc::make_mut(&mut field.style.layout);
    l.width = Some(LengthSpec::Fill);
    l.min_width = Some(LengthSpec::Px(0.));

    let num_widget = widget(field).key(key).on_cx(move |_, e: &NumberChanged, cx| {
        let clamped = round_clamp(e.value, min, max, whole);
        let s = format_num(clamped, whole);
        raw_sig.set(s.clone());
        cx.dispatch_program_all(buffer_msg(session, &fk, &s, &init));
        cx.dispatch_program_all(commit_decl(&f, &p, Some(s), false));
    });

    if unit.is_empty() {
        num_widget.into_any()
    } else {
        widget(
            Stack::row(0.)
                .gap_step(kit::gap::step::HAIR)
                .align(AlignSpec::Center)
                .width(LengthSpec::Fill),
        )
        .children((
            widget(
                Stack::row(0.)
                    .grow(1.)
                    .shrink(1.)
                    .min_width(LengthSpec::Px(0.)),
            )
            .children(num_widget),
            widget(kit::Type::Small.text(unit).color(SemanticColorRole::Muted)),
        ))
        .into_any()
    }
}

#[allow(clippy::too_many_arguments)]
fn render_len_control(
    ui: Ui,
    file: &str,
    path: &[String],
    value: &Value,
    effective_tbl: &TomlTable,
    editable: bool,
    min: f64,
    max: f64,
    step: f64,
    axis: usize,
) -> AnyView {
    let cur_len = parse_len(value).unwrap_or(Len::Px(0.0));
    let (num_val, is_pct) = match cur_len {
        Len::Px(v) => (f64::from(v), false),
        Len::Percent(p) => (f64::from(p), true),
    };
    let box_size = read_vec2_f32(effective_tbl, &["dialogue".into(), "region".into()], [760.0, 150.0]);
    let ref_px = box_size[axis.min(1)].max(1.0);
    let key = format!("editor-property:{file}:{}", path.join("."));

    let (f1, p1) = (file.to_owned(), path.to_vec());
    let (f2, p2) = (file.to_owned(), path.to_vec());

    let mut ni = NumberInput::new(num_val)
        .range(if is_pct { 0.0 } else { min }, if is_pct { 100.0 } else { max })
        .step(step)
        .precision(1)
        .size(ControlSize::Small)
        .disabled(!editable);
    let l = Arc::make_mut(&mut ni.style.layout);
    l.width = Some(LengthSpec::Fill);
    l.min_width = Some(LengthSpec::Px(0.));

    let num_view = widget(ni).key(key).on_cx(move |_, e: &NumberChanged, cx| {
        let len = if is_pct {
            Len::Percent(e.value.clamp(0.0, 200.0) as f32)
        } else {
            Len::Px(e.value.clamp(min, max) as f32)
        };
        cx.dispatch_program_all(commit_decl(&f1, &p1, Some(format_len_toml(len)), false));
    });

    let unit_btn = widget(
        Button::new(tr(ui, if is_pct { "pkgedit-unit-pct" } else { "pkgedit-unit-px" }))
            .size(ControlSize::Small)
            .kind(ButtonKind::Ghost)
            .disabled(!editable),
    )
    .on_cx(move |_, _: &Activate, cx| {
        let converted = convert_len_unit(cur_len, !is_pct, ref_px);
        cx.dispatch_program_all(commit_decl(&f2, &p2, Some(format_len_toml(converted)), false));
    });

    widget(
        Stack::row(0.)
            .gap_step(kit::gap::step::HAIR)
            .align(AlignSpec::Center)
            .width(LengthSpec::Fill),
    )
    .children((
        widget(Stack::row(0.).grow(1.).shrink(1.).min_width(LengthSpec::Px(0.))).children(num_view),
        unit_btn,
    ))
    .into_any()
}

#[allow(clippy::too_many_arguments)]
fn render_box_four_control(
    ui: Ui,
    file: &str,
    path: &[String],
    value: &Value,
    editable: bool,
    order: BoxOrder,
    min: f64,
    max: f64,
    step: f64,
    whole: bool,
    _unit: &'static str,
) -> AnyView {
    let mut vals = [0.0_f64; 4];
    if let Some(arr) = value.as_array()
        && arr.len() == 4
    {
        for i in 0..4 {
            vals[i] = as_f64(&arr[i]).unwrap_or(0.0);
        }
    }
    let all_equal = (vals[0] - vals[1]).abs() < 1e-3
        && (vals[1] - vals[2]).abs() < 1e-3
        && (vals[2] - vals[3]).abs() < 1e-3;
    let locked = signal(all_equal);
    let edge_keys = order.edge_keys();
    let short = order.short_tags();

    let lock_btn = widget(
        Switch::new(tr(ui, "pkgedit-link-edges"), locked.get_untracked())
            .size(ControlSize::Small)
            .disabled(!editable),
    )
    .bind(move |s: &mut Switch| s.checked = locked.get())
    .on(move |e: &ToggleChanged| locked.set(e.checked));

    let make_cell = |idx: usize| -> AnyView {
        let f = file.to_owned();
        let p = path.to_vec();
        let mut ni = NumberInput::new(vals[idx])
            .range(min, max)
            .step(step)
            .precision(if whole { 0 } else { 1 })
            .size(ControlSize::Small)
            .disabled(!editable);
        let l = Arc::make_mut(&mut ni.style.layout);
        l.width = Some(LengthSpec::Fill);
        l.min_width = Some(LengthSpec::Px(0.));
        widget(
            Stack::row(0.)
                .gap_step(kit::gap::step::HAIR)
                .align(AlignSpec::Center)
                .grow(1.0)
                .shrink(1.0)
                .min_width(LengthSpec::Px(0.0)),
        )
        .children((
            widget(kit::Type::Micro.text(short[idx]).color(SemanticColorRole::Muted)),
            widget(ni)
                .key(format!("editor-property:{file}:{}.{idx}", path.join(".")))
                .on_cx(move |_, e: &NumberChanged, cx| {
                    let v = round_clamp(e.value, min, max, whole);
                    let next = if locked.get_untracked() {
                        [v; 4]
                    } else {
                        let mut a = vals;
                        a[idx] = v;
                        a
                    };
                    let toml_arr = format!(
                        "[{}, {}, {}, {}]",
                        format_num(next[0], whole),
                        format_num(next[1], whole),
                        format_num(next[2], whole),
                        format_num(next[3], whole),
                    );
                    cx.dispatch_program_all(commit_decl(&f, &p, Some(toml_arr), false));
                }),
        ))
        .into_any()
    };

    let _ = edge_keys;
    widget(Stack::column(0.).gap_step(kit::gap::step::HAIR).width(LengthSpec::Fill))
        .key(format!("editor-property:{file}:{}", path.join(".")))
        .children((
            lock_btn,
            widget(Stack::row(0.).gap_step(kit::gap::step::TIGHT).width(LengthSpec::Fill))
                .children((make_cell(0), make_cell(1))),
            widget(Stack::row(0.).gap_step(kit::gap::step::TIGHT).width(LengthSpec::Fill))
                .children((make_cell(2), make_cell(3))),
        ))
        .into_any()
}

#[allow(clippy::too_many_arguments)]
fn render_vec2_control(
    ui: Ui,
    file: &str,
    path: &[String],
    value: &Value,
    effective_tbl: &TomlTable,
    editable: bool,
    min: f64,
    max: f64,
    step: f64,
    whole: bool,
    unit: &'static str,
    labels: [&'static str; 2],
    len_mode: bool,
) -> AnyView {
    let arr = value.as_array().cloned().unwrap_or_default();
    let mut cells = Vec::with_capacity(2);
    for idx in 0..2 {
        let mut axis_path = path.to_vec();
        axis_path.push(idx.to_string());
        let item_val = arr.get(idx).cloned().unwrap_or(Value::Float(0.0));
        let ctrl = if len_mode {
            render_len_control(
                ui,
                file,
                &axis_path,
                &item_val,
                effective_tbl,
                editable,
                min,
                max,
                step,
                idx,
            )
        } else {
            let f = file.to_owned();
            let p = axis_path.clone();
            let v = as_f64(&item_val).unwrap_or(0.0);
            let mut ni = NumberInput::new(v)
                .range(min, max)
                .step(step)
                .precision(if whole { 0 } else { 1 })
                .size(ControlSize::Small)
                .disabled(!editable);
            let l = Arc::make_mut(&mut ni.style.layout);
            l.width = Some(LengthSpec::Fill);
            l.min_width = Some(LengthSpec::Px(0.));
            widget(ni)
                .key(format!("editor-property:{file}:{}.{idx}", path.join(".")))
                .on_cx(move |_, e: &NumberChanged, cx| {
                    let nv = round_clamp(e.value, min, max, whole);
                    cx.dispatch_program_all(commit_decl(&f, &p, Some(format_num(nv, whole)), false));
                })
                .into_any()
        };
        cells.push(
            widget(
                Stack::row(0.)
                    .gap_step(kit::gap::step::HAIR)
                    .align(AlignSpec::Center)
                    .grow(1.0)
                    .shrink(1.0)
                    .min_width(LengthSpec::Px(0.0)),
            )
            .children((
                widget(kit::Type::Micro.text(labels[idx]).color(SemanticColorRole::Muted)),
                ctrl,
                (!len_mode && !unit.is_empty())
                    .then(|| widget(kit::Type::Micro.text(unit).color(SemanticColorRole::Muted))),
            ))
            .into_any(),
        );
    }
    widget(Stack::row(0.).gap_step(kit::gap::step::TIGHT).width(LengthSpec::Fill))
        .key(format!("editor-property:{file}:{}", path.join(".")))
        .children(cells)
        .into_any()
}

#[allow(clippy::too_many_arguments)]
fn render_asset_slot(
    ui: Ui,
    view: &EditorView,
    file: &str,
    path: &[String],
    value: &Value,
    editable: bool,
    kind: AssetKindFilter,
) -> AnyView {
    let cur = value.as_str().unwrap_or("").to_owned();
    let mut options: Vec<SelectOption> = view
        .files
        .iter()
        .filter(|fi| match kind {
            AssetKindFilter::Image | AssetKindFilter::NineSlice => {
                matches!(fi.kind, AssetKind::Image)
            }
            AssetKindFilter::Font => matches!(fi.kind, AssetKind::Font),
        })
        .map(|fi| SelectOption::new(fi.path.clone(), fi.path.clone()))
        .collect();
    if !cur.is_empty() && !options.iter().any(|o| o.value.as_ref() == cur) {
        options.insert(0, SelectOption::new(cur.clone(), cur.clone()));
    }

    let preview: Option<AnyView> = match kind {
        AssetKindFilter::Image | AssetKindFilter::NineSlice => {
            view.report.urls.get(&format!("skin:{cur}")).cloned().map(|url| {
                let dark = ui.chrome_dark.get_untracked();
                widget(
                    Stack::column(0.)
                        .width(LengthSpec::Px(40.0))
                        .height(LengthSpec::Px(28.0))
                        .radius(RadiusTier::Sm)
                        .with_layout(move |l| {
                            l.paint.background_layers = vec![
                                BackgroundImage::url_with_fit(url, BackgroundImageFit::Contain),
                                BackgroundImage::url(kit::checker_url(dark)),
                            ];
                        }),
                )
                .into_any()
            })
        }
        AssetKindFilter::Font => Some(
            widget(
                kit::Type::Caption
                    .text("AaBb永")
                    .color(SemanticColorRole::Text),
            )
            .into_any(),
        ),
    };

    let f = file.to_owned();
    let p = path.to_vec();
    let mut sel = Select::new((!cur.is_empty()).then_some(cur))
        .size(ControlSize::Small)
        .options(options);
    sel.disabled = !editable;
    Arc::make_mut(&mut sel.style.layout).width = Some(LengthSpec::Fill);
    let dropdown = widget(sel)
        .key(format!("editor-property:{file}:{}", path.join(".")))
        .on_cx(move |_, e: &SelectChanged, cx| {
            cx.dispatch_program_all(commit_decl(&f, &p, Some(toml_string(&e.value)), false));
        });

    let f_imp = file.to_owned();
    let p_imp = path.to_vec();
    let import_btn = widget(
        Button::new(tr(ui, "pkgedit-import-asset"))
            .icon(ti::UPLOAD)
            .size(ControlSize::Small)
            .kind(ButtonKind::Ghost)
            .disabled(!editable),
    )
    .on_cx(move |_, _: &Activate, cx| {
        cx.dispatch_program_all(Msg::ImportAssetAndBind {
            file: f_imp.clone(),
            path: p_imp.clone(),
            filter: kind,
        });
    });

    let nine_slice_btn = (kind == AssetKindFilter::NineSlice).then(|| {
        let table_path = path[..path.len().saturating_sub(1)].to_vec();
        let f_ns = file.to_owned();
        widget(
            Button::new(tr(ui, "pkgedit-edit-nine-slice"))
                .icon(ti::BORDER_ALL)
                .size(ControlSize::Small)
                .kind(ButtonKind::Ghost),
        )
        .key(format!("editor-property-9s-open:{file}:{}", path.join(".")))
        .on(move |_: &Activate| {
            super::set_nine_slice_target(
                ui,
                Some(NineSliceTarget {
                    file: f_ns.clone(),
                    path: table_path.clone(),
                    label_key: "pkgedit-9s-title".into(),
                }),
            );
        })
    });

    widget(Stack::column(0.).gap_step(kit::gap::step::HAIR).width(LengthSpec::Fill))
        .children((
            widget(
                Stack::row(0.)
                    .gap_step(kit::gap::step::TIGHT)
                    .align(AlignSpec::Center)
                    .width(LengthSpec::Fill),
            )
            .children((preview, widget(Stack::row(0.).grow(1.).shrink(1.).min_width(LengthSpec::Px(0.))).children(dropdown))),
            widget(
                Stack::row(0.)
                    .gap_step(kit::gap::step::HAIR)
                    .wrap(true)
                    .width(LengthSpec::Fill),
            )
            .children((import_btn, nine_slice_btn)),
        ))
        .into_any()
}

#[allow(clippy::too_many_arguments)]
fn render_repeatable_list(
    ui: Ui,
    view: &EditorView,
    file: &str,
    path: &[String],
    value: &Value,
    effective_tbl: &TomlTable,
    editable: bool,
    kind: ListKind,
) -> AnyView {
    let mut rows = Vec::new();
    match kind {
        ListKind::FontFamilies => {
            let arr: Vec<String> = value
                .as_array()
                .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect())
                .unwrap_or_default();
            for (i, fam) in arr.iter().enumerate() {
                let mut next = arr.clone();
                next.remove(i);
                let f = file.to_owned();
                let p = path.to_vec();
                rows.push(
                    widget(
                        Stack::row(0.)
                            .gap_step(kit::gap::step::HAIR)
                            .align(AlignSpec::Center)
                            .width(LengthSpec::Fill),
                    )
                    .children((
                        widget(kit::Type::Small.text(fam.clone()).truncating()),
                        kit::spacer(),
                        widget(super::shell::tool(ti::TRASH, tr(ui, "pkgedit-remove-item")))
                            .bind(move |b: &mut IconButton| b.disabled = !editable)
                            .on_cx(move |_, _: &Activate, cx| {
                                let toml = format!(
                                    "[{}]",
                                    next.iter().map(|s| toml_string(s)).collect::<Vec<_>>().join(", ")
                                );
                                cx.dispatch_program_all(commit_decl(&f, &p, Some(toml), false));
                            }),
                    ))
                    .into_any(),
                );
            }
            let f_sel = file.to_owned();
            let p_sel = path.to_vec();
            let cur_arr = arr.clone();
            let mut builtin = Select::new(None::<String>)
                .size(ControlSize::Small)
                .options(
                    BUILTIN_FONTS
                        .iter()
                        .map(|n| SelectOption::new(*n, *n))
                        .collect::<Vec<_>>(),
                );
            builtin.disabled = !editable;
            Arc::make_mut(&mut builtin.style.layout).width = Some(LengthSpec::Fill);
            rows.push(
                widget(builtin)
                    .on_cx(move |_, e: &SelectChanged, cx| {
                        let mut next = cur_arr.clone();
                        if !next.iter().any(|x| x == e.value.as_ref()) {
                            next.push(e.value.to_string());
                        }
                        let toml = format!(
                            "[{}]",
                            next.iter().map(|s| toml_string(s)).collect::<Vec<_>>().join(", ")
                        );
                        cx.dispatch_program_all(commit_decl(&f_sel, &p_sel, Some(toml), false));
                    })
                    .into_any(),
            );
        }
        ListKind::GradientStops => {
            let stops: Vec<(f64, String)> = value
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|item| {
                            let pair = item.as_array()?;
                            let pos = as_f64(pair.first()?)?.clamp(0.0, 1.0);
                            let col = pair.get(1)?.as_str()?.to_owned();
                            Some((pos, col))
                        })
                        .collect()
                })
                .unwrap_or_default();
            if stops.len() >= 2 {
                let mut grad_stops = Vec::with_capacity(stops.len());
                for (pos, col) in &stops {
                    if let Some(rgba) = resolve_color_ref(col, effective_tbl) {
                        grad_stops.push(GradientStop {
                            position: *pos as f32,
                            color: PaintColor::srgb([
                                rgba.r as f32 / 255.0,
                                rgba.g as f32 / 255.0,
                                rgba.b as f32 / 255.0,
                                rgba.a as f32 / 255.0,
                            ]),
                        });
                    }
                }
                let grad = BackgroundImage::Gradient(CssGradient::Linear(LinearGradient {
                    angle_deg: 90.0,
                    stops: grad_stops,
                }));
                rows.push(
                    widget(
                        Stack::row(0.)
                            .width(LengthSpec::Fill)
                            .height(LengthSpec::Px(14.0))
                            .radius(RadiusTier::Sm)
                            .with_layout(move |l| l.paint.background_layers = vec![grad]),
                    )
                    .into_any(),
                );
            }
            for (i, (pos, col)) in stops.iter().enumerate() {
                let mut rem = stops.clone();
                rem.remove(i);
                let f = file.to_owned();
                let p = path.to_vec();
                rows.push(
                    widget(
                        Stack::row(0.)
                            .gap_step(kit::gap::step::HAIR)
                            .align(AlignSpec::Center)
                            .width(LengthSpec::Fill),
                    )
                    .children((
                        widget(kit::Type::Small.text(format!("{:.0}%  {col}", pos * 100.0)).truncating()),
                        kit::spacer(),
                        widget(super::shell::tool(ti::TRASH, tr(ui, "pkgedit-remove-item")))
                            .bind(move |b: &mut IconButton| b.disabled = !editable)
                            .on_cx(move |_, _: &Activate, cx| {
                                let toml = format_stops(&rem);
                                cx.dispatch_program_all(commit_decl(&f, &p, Some(toml), false));
                            }),
                    ))
                    .into_any(),
                );
            }
            if stops.len() < 8 {
                let f = file.to_owned();
                let p = path.to_vec();
                let mut add_stops = stops;
                rows.push(
                    widget(
                        Button::new(tr(ui, "pkgedit-add-item"))
                            .icon(ti::PLUS)
                            .size(ControlSize::Small)
                            .kind(ButtonKind::Ghost)
                            .disabled(!editable),
                    )
                    .on_cx(move |_, _: &Activate, cx| {
                        add_stops.push((1.0, "#ffffff44".into()));
                        cx.dispatch_program_all(commit_decl(
                            &f,
                            &p,
                            Some(format_stops(&add_stops)),
                            false,
                        ));
                    })
                    .into_any(),
                );
            }
        }
        ListKind::Shadows => {
            let items = value.as_array().cloned().unwrap_or_default();
            for (i, item) in items.iter().enumerate() {
                let f = file.to_owned();
                let p = path.to_vec();
                let mut next = items.clone();
                next.remove(i);
                let summary = item
                    .as_table()
                    .map(|t| {
                        let c = t.get("color").and_then(Value::as_str).unwrap_or("#00000044");
                        let blur = t.get("blur").and_then(as_f64).unwrap_or(0.0);
                        format!("{c} · {blur}px")
                    })
                    .unwrap_or_else(|| format!("#{}", i + 1));
                rows.push(
                    widget(
                        Stack::row(0.)
                            .gap_step(kit::gap::step::HAIR)
                            .align(AlignSpec::Center)
                            .width(LengthSpec::Fill),
                    )
                    .children((
                        widget(kit::Type::Small.text(summary).truncating()),
                        kit::spacer(),
                        widget(super::shell::tool(ti::TRASH, tr(ui, "pkgedit-remove-item")))
                            .bind(move |b: &mut IconButton| b.disabled = !editable)
                            .on_cx(move |_, _: &Activate, cx| {
                                let toml = editor::literal(&Value::Array(next.clone()));
                                cx.dispatch_program_all(commit_decl(&f, &p, Some(toml), false));
                            }),
                    ))
                    .into_any(),
                );
            }
            let f = file.to_owned();
            let p = path.to_vec();
            let items_add = items;
            rows.push(
                widget(
                    Button::new(tr(ui, "pkgedit-add-item"))
                        .icon(ti::PLUS)
                        .size(ControlSize::Small)
                        .kind(ButtonKind::Ghost)
                        .disabled(!editable),
                )
                .on_cx(move |_, _: &Activate, cx| {
                    let mut next = items_add.clone();
                    next.push(
                        editor::parse_document("v = {color=\"#00000055\",dx=0.0,dy=2.0,blur=8.0,spread=0.0,inset=false}")
                            .ok()
                            .and_then(|t| t.get("v").cloned())
                            .unwrap_or(Value::Table(Default::default())),
                    );
                    let toml = editor::literal(&Value::Array(next));
                    cx.dispatch_program_all(commit_decl(&f, &p, Some(toml), false));
                })
                .into_any(),
            );
        }
        ListKind::Variants => {
            let map = value.as_table().cloned().unwrap_or_default();
            for (k, v) in &map {
                let mut item_p = path.to_vec();
                item_p.push(k.clone());
                let f = file.to_owned();
                rows.push(
                    widget(
                        Stack::row(0.)
                            .gap_step(kit::gap::step::HAIR)
                            .align(AlignSpec::Center)
                            .width(LengthSpec::Fill),
                    )
                    .children((
                        widget(
                            kit::Type::Small
                                .text(format!("{k} → {}", v.as_str().unwrap_or("")))
                                .truncating(),
                        ),
                        kit::spacer(),
                        widget(super::shell::tool(ti::TRASH, tr(ui, "pkgedit-remove-item")))
                            .bind(move |b: &mut IconButton| b.disabled = !editable)
                            .on_cx(move |_, _: &Activate, cx| {
                                cx.dispatch_program_all(commit_decl(&f, &item_p, None, false));
                            }),
                    ))
                    .into_any(),
                );
            }
            let default_img = view
                .files
                .iter()
                .find(|fi| matches!(fi.kind, AssetKind::Image))
                .map(|fi| fi.path.clone())
                .unwrap_or_default();
            let f = file.to_owned();
            let p = path.to_vec();
            let next_idx = map.len() + 1;
            rows.push(
                widget(
                    Button::new(tr(ui, "pkgedit-add-item"))
                        .icon(ti::PLUS)
                        .size(ControlSize::Small)
                        .kind(ButtonKind::Ghost)
                        .disabled(!editable),
                )
                .on_cx(move |_, _: &Activate, cx| {
                    let mut target = p.clone();
                    target.push(format!("variant_{next_idx}"));
                    cx.dispatch_program_all(commit_decl(
                        &f,
                        &target,
                        Some(toml_string(&default_img)),
                        false,
                    ));
                })
                .into_any(),
            );
        }
        ListKind::ResponsiveRules => {
            let items = value.as_array().cloned().unwrap_or_default();
            let proj_path = ui.proj().properties_path;
            for (i, item) in items.iter().enumerate() {
                let mut layout_path = path.to_vec();
                layout_path.push(i.to_string());
                layout_path.push("layout".into());
                let summary = item
                    .as_table()
                    .map(|t| {
                        let w = t.get("max_width").and_then(as_f64).unwrap_or(8192.0);
                        let h = t.get("max_height").and_then(as_f64).unwrap_or(8192.0);
                        format!("#{}: ≤{}×{}", i + 1, w.round(), h.round())
                    })
                    .unwrap_or_else(|| format!("#{}", i + 1));
                let f = file.to_owned();
                let p = path.to_vec();
                let mut next = items.clone();
                next.remove(i);
                rows.push(
                    widget(
                        Stack::row(0.)
                            .gap_step(kit::gap::step::HAIR)
                            .align(AlignSpec::Center)
                            .width(LengthSpec::Fill),
                    )
                    .children((
                        widget(kit::Type::Small.text(summary).truncating()),
                        kit::spacer(),
                        widget(
                            Button::new(tr(ui, "pkgedit-opt-edit"))
                                .size(ControlSize::Small)
                                .kind(ButtonKind::Ghost),
                        )
                        .on(move |_: &Activate| proj_path.set(layout_path.clone())),
                        widget(super::shell::tool(ti::TRASH, tr(ui, "pkgedit-remove-item")))
                            .bind(move |b: &mut IconButton| b.disabled = !editable)
                            .on_cx(move |_, _: &Activate, cx| {
                                let toml = editor::literal(&Value::Array(next.clone()));
                                cx.dispatch_program_all(commit_decl(&f, &p, Some(toml), false));
                            }),
                    ))
                    .into_any(),
                );
            }
            let f = file.to_owned();
            let p = path.to_vec();
            let items_add = items;
            rows.push(
                widget(
                    Button::new(tr(ui, "pkgedit-add-item"))
                        .icon(ti::PLUS)
                        .size(ControlSize::Small)
                        .kind(ButtonKind::Ghost)
                        .disabled(!editable),
                )
                .on_cx(move |_, _: &Activate, cx| {
                    let mut next = items_add.clone();
                    next.push(
                        editor::parse_document("v = {max_width=640,max_height=480,layout={}}")
                            .ok()
                            .and_then(|t| t.get("v").cloned())
                            .unwrap_or(Value::Table(Default::default())),
                    );
                    let toml = editor::literal(&Value::Array(next));
                    cx.dispatch_program_all(commit_decl(&f, &p, Some(toml), false));
                })
                .into_any(),
            );
        }
        ListKind::FloatList | ListKind::Polygon => {
            rows.push(
                widget(kit::Type::Small.text(editor::literal(value)).truncating()).into_any(),
            );
        }
    }
    widget(Stack::column(0.).gap_step(kit::gap::step::HAIR).width(LengthSpec::Fill))
        .key(format!("editor-property:{file}:{}", path.join(".")))
        .children(rows)
        .into_any()
}

fn format_stops(stops: &[(f64, String)]) -> String {
    let entries: Vec<String> = stops
        .iter()
        .map(|(p, c)| format!("[{}, {}]", format_num(*p, false), toml_string(c)))
        .collect();
    format!("[{}]", entries.join(", "))
}

// ---------------------------------------------------------------------------
// Parameter binding popover / panel (bind existing, create param, unbind)
// ---------------------------------------------------------------------------

fn infer_param_toml(value: &Value) -> String {
    match value {
        Value::Boolean(b) => format!("{{type='bool',default={b}}}"),
        Value::Integer(i) => {
            let min = (*i).min(0);
            let max = (*i).max(100);
            format!("{{type='number',default={i},min={min},max={max},step=1}}")
        }
        Value::Float(f) => {
            let min = f.min(0.0);
            let max = f.max(100.0);
            format!("{{type='number',default={f},min={min},max={max},step=0.1}}")
        }
        Value::String(s) if s.parse::<Rgba8>().is_ok() => {
            format!("{{type='color',default={}}}", toml_string(s))
        }
        Value::String(s) => format!("{{type='text',default={},max_len=64}}", toml_string(s)),
        _ => "{type='text',default='',max_len=64}".into(),
    }
}

#[allow(clippy::too_many_arguments)]
fn param_bind_panel(
    ui: Ui,
    view: &EditorView,
    file: &str,
    path: &[String],
    value: &Value,
    bound: bool,
    editable: bool,
    effective_tbl: &TomlTable,
    linking: Signal<bool>,
) -> Option<AnyView> {
    if !is_bindable(file, path) {
        return None;
    }
    let parameters = view
        .report
        .skin
        .as_ref()
        .map(|s| s.params.keys().cloned().collect::<Vec<_>>())
        .unwrap_or_default();
    let session = view.session;
    let binding_key = format!("properties.{file}:{path:?}.binding");
    let binding_id = buffer(ui, &binding_key, String::new());
    let new_param_id = signal(path.last().cloned().unwrap_or_else(|| "param".into()));
    let unbind_chk = signal(false);

    let bind_file = file.to_owned();
    let bind_path = path.to_vec();
    let file_own = file.to_owned();
    let path_own = path.to_vec();
    let val_clone = value.clone();
    let eff_clone = effective_tbl.clone();

    Some(
        dynamic(
            move || linking.get() || binding_id.with(|v| !v.is_empty()),
            move |shown| {
                if !*shown {
                    return widget(Stack::row(0.)).into_any();
                }
                let bind_file = bind_file.clone();
                let bind_path = bind_path.clone();
                let binding_key = binding_key.clone();
                let mut rows = Vec::new();

                // Bind existing parameter row (always preserved for test compatibility).
                rows.push(
                    widget(
                        Stack::row(0.)
                            .wrap(true)
                            .gap_step(kit::gap::step::TIGHT)
                            .width(LengthSpec::Fill),
                    )
                    .children((
                        widget(
                            Select::new(None::<String>)
                                .size(ControlSize::Small)
                                .options(
                                    parameters
                                        .iter()
                                        .map(|p| SelectOption::new(p.clone(), p.clone()))
                                        .collect::<Vec<_>>(),
                                ),
                        )
                        .key(format!(
                            "editor-property-parameter:{file_own}:{}",
                            path_own.join(".")
                        ))
                        .bind(move |s: &mut Select| {
                            s.disabled = !editable;
                            s.value = binding_id
                                .with(|v| (!v.is_empty()).then(|| Arc::<str>::from(v.as_str())));
                        })
                        .on_cx(move |_, e: &SelectChanged, cx| {
                            let s = e.value.to_string();
                            binding_id.set(s.clone());
                            cx.dispatch_program_all(buffer_msg(
                                session,
                                &binding_key,
                                &s,
                                &String::new(),
                            ));
                        }),
                        widget(button(ui, "pkgedit-bind"))
                            .key(format!(
                                "editor-property-bind:{file_own}:{}",
                                path_own.join(".")
                            ))
                            .bind(move |b: &mut Button| {
                                b.disabled = !editable || binding_id.with(|v| v.is_empty())
                            })
                            .on_cx({
                                let bind_file = bind_file.clone();
                                let bind_path = bind_path.clone();
                                move |_, _: &Activate, cx| {
                                    cx.dispatch_program_all(commit_decl(
                                        &bind_file,
                                        &bind_path,
                                        Some(format!(
                                            "{{param={}}}",
                                            editor::literal(&Value::String(
                                                binding_id.get_untracked()
                                            ))
                                        )),
                                        unbind_chk.get_untracked(),
                                    ));
                                }
                            }),
                    ))
                    .into_any(),
                );

                // Create parameter from current literal value.
                if !bound {
                    let f_new = bind_file.clone();
                    let p_new = bind_path.clone();
                    let def_toml = infer_param_toml(&val_clone);
                    let mut id_in = kit::text_input(new_param_id.get_untracked())
                        .placeholder(tr(ui, "pkgedit-create-param-id"))
                        .size(ControlSize::Small)
                        .read_only(!editable);
                    Arc::make_mut(&mut id_in.style.layout).width = Some(LengthSpec::Fill);
                    rows.push(
                        widget(
                            Stack::row(0.)
                                .gap_step(kit::gap::step::HAIR)
                                .align(AlignSpec::Center)
                                .wrap(true)
                                .width(LengthSpec::Fill),
                        )
                        .children((
                            widget(
                                Stack::row(0.)
                                    .grow(1.)
                                    .shrink(1.)
                                    .min_width(LengthSpec::Px(80.0)),
                            )
                            .children(widget(id_in).on(move |e: &TextChanged| {
                                new_param_id.set(e.value.to_string());
                            })),
                            widget(
                                Button::new(tr(ui, "pkgedit-create-param"))
                                    .size(ControlSize::Small)
                                    .kind(ButtonKind::Ghost)
                                    .disabled(!editable),
                            )
                            .on_cx(move |_, _: &Activate, cx| {
                                let pid = new_param_id.get_untracked().trim().to_owned();
                                if pid.is_empty() {
                                    return;
                                }
                                cx.dispatch_program_all(Msg::PackageEditor(
                                    Action::BatchDeclarations {
                                        file: f_new.clone(),
                                        ops: vec![
                                            (
                                                vec!["params".into(), pid.clone()],
                                                Some(def_toml.clone()),
                                                false,
                                            ),
                                            (
                                                p_new.clone(),
                                                Some(format!("{{param={}}}", toml_string(&pid))),
                                                false,
                                            ),
                                        ],
                                    },
                                ));
                            }),
                        ))
                        .into_any(),
                    );
                }

                // One-click unbind back to literal + warning when already bound.
                if bound {
                    let f_un = bind_file.clone();
                    let p_un = bind_path.clone();
                    let resolved_literal = editor::value_at(&eff_clone, &bind_path)
                        .filter(|v| !matches!(v, Value::Table(t) if t.contains_key("param")))
                        .map(editor::literal)
                        .unwrap_or_else(|| "\"\"".into());
                    rows.push(
                        widget(
                            Stack::row(0.)
                                .gap_step(kit::gap::step::HAIR)
                                .wrap(true)
                                .align(AlignSpec::Center),
                        )
                        .children((
                            widget(
                                Button::new(tr(ui, "pkgedit-unbind-now"))
                                    .size(ControlSize::Small)
                                    .kind(ButtonKind::Ghost)
                                    .disabled(!editable),
                            )
                            .on_cx(move |_, _: &Activate, cx| {
                                cx.dispatch_program_all(commit_decl(
                                    &f_un,
                                    &p_un,
                                    Some(resolved_literal.clone()),
                                    true,
                                ));
                            }),
                            widget(Checkbox::new(ui.now_t("pkgedit-unbind"), false))
                                .on(move |e: &ToggleChanged| unbind_chk.set(e.checked)),
                        ))
                        .into_any(),
                    );
                }

                widget(
                    Stack::column(0.)
                        .gap_step(kit::gap::step::HAIR)
                        .padding_xy(8.0, 4.0)
                        .width(LengthSpec::Fill),
                )
                .children(rows)
                .into_any()
            },
        )
        .into_any(),
    )
}

/// Add a field under the table, from a template where one fits.
fn add_field(
    ui: Ui,
    file: &str,
    path_value: &[String],
    table: &TomlTable,
    editable: bool,
) -> AnyView {
    let session = super::views::view_of(ui).map_or(0, |v| v.session);
    let prefix = format!("properties.new.{file}:{path_value:?}.");
    let name_key = format!("{prefix}name");
    let value_key = format!("{prefix}value");
    let name = buffer(ui, &name_key, String::new());
    let value = buffer(ui, &value_key, String::from("\"\""));
    let open = signal(false);
    let mut templates_row = Vec::new();
    if file == MANIFEST && path_value == ["params".to_owned()] {
        let templates = [
            ("number", "{type='number',default=1,min=0,max=10,step=1}"),
            ("color", "{type='color',default='#ffffff'}"),
            ("bool", "{type='bool',default=true}"),
            (
                "enum",
                "{type='enum',default='first',options=[{id='first',name={en-US='First',zh-CN='第一个',ja-JP='最初'}}]}",
            ),
            ("text", "{type='text',default='Text',max_len=8}"),
        ];
        templates_row.push(
            widget(
                Select::new(None::<String>)
                    .size(ControlSize::Small)
                    .options(
                        templates
                            .iter()
                            .map(|(k, _)| SelectOption::new(*k, *k))
                            .collect::<Vec<_>>(),
                    ),
            )
            .on(move |e: &SelectChanged| {
                if let Some((kind, template)) =
                    templates.iter().find(|(k, _)| *k == e.value.as_ref())
                {
                    name.set(format!("new_{kind}"));
                    value.set(template.to_string());
                    open.set(true);
                }
            })
            .into_any(),
        );
    }
    if file == MANIFEST
        && path_value == ["dialogue".to_owned()]
        && !table.contains_key("responsive")
    {
        templates_row.push(
            widget(button(ui, "pkgedit-add-responsive"))
                .on(move |_: &Activate| {
                    name.set("responsive".into());
                    value.set("{landscape={},portrait={},rules=[]}".into());
                    open.set(true);
                })
                .into_any(),
        );
    }
    if file == MANIFEST
        && path_value
            .last()
            .is_some_and(|p| matches!(p.as_str(), "param_groups" | "presets"))
    {
        let preset = path_value.last().is_some_and(|p| p == "presets");
        templates_row.push(
            widget(button(ui, "pkgedit-template"))
                .on(move |_: &Activate| {
                    name.set(if preset { "new_preset" } else { "new_group" }.into());
                    value.set(
                        if preset {
                            "{name={zh-CN='新预设',en-US='New preset',ja-JP='新しいプリセット'},values={}}"
                        } else {
                            "{name={zh-CN='新分组',en-US='New group',ja-JP='新しいグループ'},order=0}"
                        }
                        .into(),
                    );
                    open.set(true);
                })
                .into_any(),
        );
    }
    let occupied = table.keys().cloned().collect::<Vec<_>>();
    let target = path_value.to_vec();
    let depth = target.len();
    let f = file.to_owned();
    let form = dynamic(
        move || open.get() || !name.with(String::is_empty),
        move |shown| {
            if !*shown {
                return widget(Stack::column(0.)).into_any();
            }
            let occupied = occupied.clone();
            let f = f.clone();
            let mut target = target.clone();
            let name_key = name_key.clone();
            let value_key = value_key.clone();
            widget(Stack::column(0.).gap_step(kit::gap::step::TIGHT))
                .children((
                    hint(ui.now_t("pkgedit-add-property-hint")),
                    widget(
                        kit::text_input(name.get_untracked())
                            .placeholder(ui.now_t("pkgedit-property-name"))
                            .size(ControlSize::Small),
                    )
                    .bind(move |a: &mut nana_ui::runtime::TextInput| {
                        super::views::sync_text(&mut a.state, name.get())
                    })
                    .on_cx(move |_, e: &TextChanged, cx| {
                        let s = e.value.to_string();
                        name.set(s.clone());
                        cx.dispatch_program_all(buffer_msg(session, &name_key, &s, &String::new()));
                    }),
                    widget(kit::text_area(value.get_untracked()).height(NEW_VALUE_H))
                        .bind(move |a: &mut nana_ui::runtime::TextArea| {
                            super::views::sync_text(&mut a.state, value.get())
                        })
                        .on_cx(move |_, e: &TextChanged, cx| {
                            let s = e.value.to_string();
                            value.set(s.clone());
                            cx.dispatch_program_all(buffer_msg(
                                session,
                                &value_key,
                                &s,
                                &String::from("\"\""),
                            ));
                        }),
                    widget(button(ui, "pkgedit-add").disabled(!editable)).on_cx(
                        move |_, _: &Activate, cx| {
                            let key = name.get_untracked();
                            if key.trim().is_empty() || occupied.contains(&key) {
                                cx.dispatch_program_all(Msg::Notice {
                                    text: ui.now_t("pkgedit-property-exists"),
                                    error: true,
                                });
                                return;
                            }
                            target.truncate(depth);
                            target.push(key);
                            cx.dispatch_program_all(Msg::PackageEditor(Action::SetDeclaration {
                                file: f.clone(),
                                path: target.clone(),
                                value: Some(value.get_untracked()),
                                unbind: false,
                            }));
                        },
                    ),
                ))
                .into_any()
        },
    );
    widget(Stack::column(0.).gap_step(kit::gap::step::TIGHT))
        .children((
            kit::rule(),
            widget(
                Stack::row(0.)
                    .gap_step(kit::gap::step::TIGHT)
                    .align(AlignSpec::Center)
                    .wrap(true),
            )
            .children((
                widget(
                    Button::new(ui.now_t("pkgedit-add-field"))
                        .icon(ti::PLUS)
                        .kind(ButtonKind::Ghost)
                        .size(ControlSize::Small),
                )
                .key("editor-properties-add")
                .on(move |_: &Activate| open.update(|o| *o = !*o)),
                templates_row,
            )),
            form,
        ))
        .into_any()
}

/// Show the table's block in the source: the one place its text is edited.
fn reveal_source(ui: Ui, file: &str, path_value: &[String], view: &EditorView) -> Option<AnyView> {
    let text = view.documents.get(file)?.clone();
    let (start, end) = (!path_value.is_empty())
        .then(|| table_range(&text, path_value))
        .flatten()?;
    let file = file.to_owned();
    let proj = ui.proj();
    Some(
        widget(super::shell::tool(
            ti::CODE,
            ui.now_t("pkgedit-section-reveal"),
        ))
        .key("editor-section-reveal")
        .on_cx(move |_, _: &Activate, cx| {
            let (line, column) = editor::line_column(&text, start);
            proj.split_source.set(true);
            cx.dispatch_program_all(super::shell::reveal(
                ui,
                editor::SourceDiagnostic {
                    path: file.clone(),
                    offset: start,
                    len: end.saturating_sub(start).min(1),
                    line,
                    column,
                    level: editor::Level::Warning,
                    message: String::new(),
                },
            ));
        })
        .into_any(),
    )
}

/// A numeric value that scrubs: whole numbers step by one, others by a tenth.
fn number(value: &Value) -> Option<(f64, bool)> {
    match value {
        Value::Integer(i) => Some((*i as f64, true)),
        Value::Float(f) => Some((*f, false)),
        _ => None,
    }
}

/// One value's row: `caption` in a column `label_w` wide, the control that
/// fits the value, and its tools.
#[allow(clippy::too_many_arguments)]
pub(crate) fn property(
    ui: Ui,
    file: &str,
    path: &[String],
    caption: &str,
    value: &Value,
    local: &TomlTable,
    editable: bool,
    label_w: f32,
) -> AnyView {
    let session = super::views::view_of(ui).map_or(0, |v| v.session);
    let bound =
        editor::bound_at(local, path) || matches!(value,Value::Table(t) if t.contains_key("param"));
    let text = match value {
        Value::String(s) => s.clone(),
        _ => editor::literal(value),
    };
    let form_key = format!("properties.{file}:{path:?}");
    let raw = buffer(ui, &form_key, text.clone());
    let unbind = signal(false);
    let string = matches!(value, Value::String(_));
    let key = format!("editor-property:{file}:{}", path.join("."));
    let original = text.clone();
    let commit = {
        let f = file.to_owned();
        let p = path.to_vec();
        move |value: String| {
            Msg::PackageEditor(Action::SetDeclaration {
                file: f.clone(),
                path: p.clone(),
                value: Some(value),
                unbind: unbind.get_untracked(),
            })
        }
    };
    let typed = {
        let commit = commit.clone();
        let original = original.clone();
        move || {
            let value = raw.get_untracked();
            if value == original && !unbind.get_untracked() {
                return None;
            }
            Some(commit(if string {
                serde_json::to_string(&value).unwrap_or_default()
            } else {
                value
            }))
        }
    };
    let scrub = number(value).filter(|_| !bound);
    let control = if let Value::Boolean(b) = value {
        let form_key = form_key.clone();
        let initial = original.clone();
        widget(
            Checkbox::new(caption, raw.get_untracked().parse().unwrap_or(*b)).disabled(!editable),
        )
        .key(key)
        .bind(move |c: &mut Checkbox| c.checked = raw.get().parse().unwrap_or(false))
        .on_cx({
            let commit = commit.clone();
            move |_, e: &ToggleChanged, cx| {
                let s = e.checked.to_string();
                raw.set(s.clone());
                cx.dispatch_program_all(buffer_msg(session, &form_key, &s, &initial));
                cx.dispatch_program_all(commit(s));
            }
        })
        .into_any()
    } else if let Some((initial_num, whole)) = scrub {
        let commit = commit.clone();
        let form_key = form_key.clone();
        let initial = original.clone();
        let mut field = ScrubField::new(initial_num)
            .range(-1.0e6, 1.0e6)
            .step(if whole { 1.0 } else { 0.1 })
            .precision(if whole { 0 } else { 2 })
            .size(ControlSize::Small)
            .disabled(!editable);
        Arc::make_mut(&mut field.style.layout).width = Some(LengthSpec::Fill);
        widget(field)
            .key(key)
            .on_cx(move |_, e: &ScrubChanged, cx| {
                let value = if whole {
                    (e.value.round() as i64).to_string()
                } else {
                    format!("{}", (e.value * 100.).round() / 100.)
                };
                raw.set(value.clone());
                cx.dispatch_program_all(buffer_msg(session, &form_key, &value, &initial));
                cx.dispatch_program_all(commit(value));
            })
            .into_any()
    } else {
        let mut input = kit::text_input(raw.get_untracked())
            .size(ControlSize::Small)
            .read_only(!editable);
        {
            let l = Arc::make_mut(&mut input.style.layout);
            l.width = Some(LengthSpec::Fill);
            l.min_width = Some(LengthSpec::Px(0.));
        }
        let (enter, leave) = (typed.clone(), typed.clone());
        let form_key = form_key.clone();
        let initial = original.clone();
        super::views::on_blur(
            widget(input)
                .key(key)
                .bind(move |a: &mut nana_ui::runtime::TextInput| {
                    super::views::sync_text(&mut a.state, raw.get())
                })
                .on_cx(move |_, e: &TextChanged, cx| {
                    let s = e.value.to_string();
                    raw.set(s.clone());
                    cx.dispatch_program_all(buffer_msg(session, &form_key, &s, &initial));
                })
                .on_cx(move |_, _: &nana_ui::runtime::TextSubmitted, cx| {
                    if let Some(msg) = enter() {
                        cx.dispatch_program_all(msg);
                    }
                }),
            leave,
        )
    };
    let color = value
        .as_str()
        .and_then(|s| s.parse::<nanatype_model::Rgba8>().ok())
        .map(|c| {
            let form_key = form_key.clone();
            let initial = original.clone();
            widget(
                ColorField::new([
                    c.r as f32 / 255.,
                    c.g as f32 / 255.,
                    c.b as f32 / 255.,
                    c.a as f32 / 255.,
                ])
                .size(ControlSize::Small),
            )
            .bind(move |f: &mut ColorField| {
                f.disabled = !editable;
                if let Ok(c) = raw.get().parse::<nanatype_model::Rgba8>() {
                    let value = [c.r, c.g, c.b, c.a].map(|v| v as f32 / 255.);
                    if f.value != value {
                        *f = f.clone().value(value);
                    }
                }
            })
            .on_cx({
                let commit = commit.clone();
                move |_, e: &ColorChanged, cx| {
                    let c = e.value.map(|x| (x.clamp(0., 1.) * 255.).round() as u8);
                    let hex = nanatype_model::Rgba8::rgba(c[0], c[1], c[2], c[3]).to_hex();
                    raw.set(hex.clone());
                    cx.dispatch_program_all(buffer_msg(session, &form_key, &hex, &initial));
                    cx.dispatch_program_all(commit(
                        serde_json::to_string(&hex).unwrap_or_default(),
                    ));
                }
            })
        })
        .map(|swatch| {
            widget(Stack::row(0.).shrink(0.))
                .children(swatch)
                .into_any()
        });
    let reset_f = file.to_owned();
    let reset_p = path.to_vec();
    let present = editor::value_at(local, path).is_some();
    let parameters = ui.proj().package_editor.with_untracked(|v| {
        v.as_ref()
            .and_then(|v| v.report.skin.as_ref())
            .map(|s| s.params.keys().cloned().collect::<Vec<_>>())
            .unwrap_or_default()
    });
    let bindable = is_bindable(file, path) && !parameters.is_empty();
    let binding_key = format!("properties.{file}:{path:?}.binding");
    let binding_id = bindable.then(|| buffer(ui, &binding_key, String::new()));
    let linking = signal(false);
    let label = widget(
        Stack::row(0.)
            .width(LengthSpec::Px(label_w))
            .shrink(0.)
            .align(AlignSpec::Center),
    )
    .children((!matches!(value, Value::Boolean(_))).then(|| {
        widget(
            kit::Type::Caption
                .text(caption)
                .color(if present {
                    SemanticColorRole::Accent
                } else {
                    SemanticColorRole::Muted
                })
                .truncating(),
        )
    }));
    let row = widget(
        Stack::row(0.)
            .gap_step(kit::gap::step::TIGHT)
            .align(AlignSpec::Center)
            .width(LengthSpec::Fill),
    )
    .key(format!("editor-property-row:{file}:{}", path.join(".")))
    .children((
        inheritance_bar(present),
        label,
        widget(
            Stack::row(0.)
                .grow(1.)
                .shrink(1.)
                .min_width(LengthSpec::Px(0.))
                .gap_step(kit::gap::step::TIGHT)
                .align(AlignSpec::Center),
        )
        .children((control, color)),
        bindable.then(|| {
            widget(super::shell::tool(ti::LINK, ui.now_t("pkgedit-bind")))
                .key(format!("editor-property-link:{file}:{}", path.join(".")))
                .bind(move |b: &mut IconButton| b.selected = linking.get() || bound)
                .on(move |_: &Activate| linking.update(|l| *l = !*l))
        }),
        widget(super::shell::tool(ti::RESTORE, ui.now_t("pkgedit-inherit")))
            .key(format!("editor-property-inherit:{file}:{}", path.join(".")))
            .bind(move |b: &mut IconButton| b.disabled = !editable || !present)
            .on_cx(move |_, _: &Activate, cx| {
                cx.dispatch_program_all(Msg::PackageEditor(Action::SetDeclaration {
                    file: reset_f.clone(),
                    path: reset_p.clone(),
                    value: None,
                    unbind: false,
                }))
            }),
    ));
    let binding = binding_id.map(|id| {
        let bind_file = file.to_owned();
        let bind_path = path.to_vec();
        let file = file.to_owned();
        let path = path.to_vec();
        let binding_key = binding_key.clone();
        dynamic(
            move || linking.get() || id.with(|v| !v.is_empty()),
            move |shown| {
                if !*shown {
                    return widget(Stack::row(0.)).into_any();
                }
                let bind_file = bind_file.clone();
                let bind_path = bind_path.clone();
                let binding_key = binding_key.clone();
                widget(
                    Stack::row(0.)
                        .wrap(true)
                        .gap_step(kit::gap::step::TIGHT)
                        .padding_xy(label_w, 0.),
                )
                .children((
                    widget(
                        Select::new(None::<String>)
                            .size(ControlSize::Small)
                            .options(
                                parameters
                                    .iter()
                                    .map(|p| SelectOption::new(p.clone(), p.clone()))
                                    .collect::<Vec<_>>(),
                            ),
                    )
                    .key(format!(
                        "editor-property-parameter:{file}:{}",
                        path.join(".")
                    ))
                    .bind(move |s: &mut Select| {
                        s.disabled = !editable;
                        s.value =
                            id.with(|v| (!v.is_empty()).then(|| Arc::<str>::from(v.as_str())));
                    })
                    .on_cx(move |_, e: &SelectChanged, cx| {
                        let s = e.value.to_string();
                        id.set(s.clone());
                        cx.dispatch_program_all(buffer_msg(
                            session,
                            &binding_key,
                            &s,
                            &String::new(),
                        ));
                    }),
                    widget(button(ui, "pkgedit-bind"))
                        .key(format!("editor-property-bind:{file}:{}", path.join(".")))
                        .bind(move |b: &mut Button| {
                            b.disabled = !editable || id.with(|v| v.is_empty())
                        })
                        .on_cx(move |_, _: &Activate, cx| {
                            cx.dispatch_program_all(Msg::PackageEditor(Action::SetDeclaration {
                                file: bind_file.clone(),
                                path: bind_path.clone(),
                                value: Some(format!(
                                    "{{param={}}}",
                                    editor::literal(&Value::String(id.get_untracked()))
                                )),
                                unbind: unbind.get_untracked(),
                            }))
                        }),
                ))
                .into_any()
            },
        )
    });
    widget(
        Stack::column(0.)
            .gap_step(kit::gap::step::HAIR)
            .width(LengthSpec::Fill),
    )
    .children((
        row,
        binding,
        bound.then(|| {
            widget(
                Stack::column(0.)
                    .gap_step(kit::gap::step::HAIR)
                    .padding_xy(label_w, 0.),
            )
            .children((
                widget(Checkbox::new(ui.now_t("pkgedit-unbind"), false))
                    .on(move |e: &ToggleChanged| unbind.set(e.checked)),
                widget(
                    kit::Type::Caption
                        .text(ui.now_t("pkgedit-bound-warning"))
                        .color(SemanticColorRole::Warning),
                ),
            ))
        }),
    ))
    .into_any()
}

#[cfg(test)]
mod tests {
    use super::table_range;
    use nanatype_theme::{MANIFEST, editor};

    fn path(p: &str) -> Vec<String> {
        p.split('.').map(str::to_owned).collect()
    }

    #[test]
    fn a_table_block_runs_through_its_sub_tables_to_the_next_table() {
        let text = "id = 1\n[dialogue]\nx = 1\n[dialogue.nameplate] # tag\nsize = 2\n[dialogue.nameplate.shadow]\nblur = 1\n[dialogue.portrait]\nsize = 3\n";
        let (start, end) = table_range(text, &path("dialogue.nameplate")).unwrap();
        assert_eq!(
            &text[start..end],
            "[dialogue.nameplate] # tag\nsize = 2\n[dialogue.nameplate.shadow]\nblur = 1\n"
        );
        let (start, end) = table_range(text, &path("dialogue.portrait")).unwrap();
        assert_eq!(&text[start..end], "[dialogue.portrait]\nsize = 3\n");
        assert!(table_range(text, &path("dialogue.text")).is_none());
    }

    #[test]
    fn array_tables_are_found_by_index() {
        let text = "[[dialogue.decor]]\ntext = 'a'\n[[dialogue.decor]]\ntext = 'b'\n[chrome]\n";
        let (start, end) = table_range(text, &path("dialogue.decor.1")).unwrap();
        assert_eq!(&text[start..end], "[[dialogue.decor]]\ntext = 'b'\n");
    }

    #[test]
    fn optional_section_defaults_parse_as_non_empty_tables() {
        let sec = super::schema::section_for(MANIFEST, &path("dialogue.box")).unwrap();
        for f in sec.fields {
            if let super::schema::ControlKind::OptionalSection { default_toml, .. } = f.control {
                let doc = format!("v = {default_toml}");
                let parsed = editor::parse_document(&doc).expect(f.key);
                assert!(parsed.get("v").and_then(|v| v.as_table()).is_some_and(|t| !t.is_empty()));
            }
        }
    }
}
