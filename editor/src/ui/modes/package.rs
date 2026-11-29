//! Package information: `package.toml` grouped for Artists (Cover capture/import,
//! base skin selector, tag chips, current-locale Name/Description, Today button,
//! license presets) while preserving Developer capability/dependency editing.
use crate::msg::Msg;
use crate::session::{Action, EditorView, now_s};
use crate::ui::Ui;
use crate::ui::controls::hint;
use crate::ui::kit::{self, Type, gap};
use crate::ui::rows;
use crate::ui::schema::{self, AssetKindFilter, ViewMode};
use crate::ui::shell::tool;
use crate::ui::views::*;
use nana_ui::ButtonKind;
use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{
    AnyView, IntoView, Signal, collapse, disclosure_toggle, dynamic, signal, widget,
};
use nana_ui::runtime::{
    Activate, Button, Checkbox, Chip, Select, SelectChanged, SelectOption, Stack, Text,
    TextChanged, TextSubmitted, ToggleChanged,
};
use nana_ui_core::{
    AlignSpec, BackgroundImage, BackgroundImageFit, ControlSize, LengthSpec, RadiusTier,
};
use nanatype_theme::editor::{AssetKind, Metadata};
use nanatype_theme::{PACKAGE_MANIFEST, PackageCapability};
use std::collections::BTreeMap;
use std::sync::Arc;

/// What a form writes, or nothing when it would change nothing.
pub(crate) type Apply = Arc<dyn Fn() -> Option<Msg> + Send + Sync>;

const OFFICIAL_TAGS: &[(&str, &str, &str)] = &[
    ("classic", "pkgedit-tag-classic", "Classic"),
    ("streaming", "pkgedit-tag-streaming", "Streaming"),
    ("game", "pkgedit-tag-game", "Game"),
    ("retro", "pkgedit-tag-retro", "Retro"),
    ("cute", "pkgedit-tag-cute", "Cute"),
    ("elegant", "pkgedit-tag-elegant", "Elegant"),
    ("minimal", "pkgedit-tag-minimal", "Minimal"),
];

const LICENSE_PRESETS: &[&str] = &[
    "CC-BY-4.0",
    "CC0-1.0",
    "MIT",
    "Apache-2.0",
    "All Rights Reserved",
];

const LOCALES: &[&str] = &["zh-CN", "zh-TW", "en-US", "ja-JP"];

pub fn view(ui: Ui) -> AnyView {
    let proj = ui.proj();
    dynamic(
        move || {
            (
                proj.view_mode.get(),
                ui.locale.get(),
                proj.package_editor.with(|v| {
                    v.as_ref().map(|v| {
                        (
                            v.metadata.clone(),
                            v.revision,
                            Arc::as_ptr(&v.files) as usize,
                            Arc::as_ptr(&v.report) as usize,
                        )
                    })
                }),
            )
        },
        move |(view_mode_override, _, state)| {
            let Some(view) = view_of(ui) else {
                return widget(Stack::column(0.)).into_any();
            };
            let Some(Some(metadata)) = state.clone().map(|s| s.0) else {
                return rows::form(
                    "package-editor-metadata",
                    hint(ui.now_t("pkgedit-manifest-invalid")),
                );
            };
            let has_lua = metadata.capabilities.contains(&PackageCapability::Lua);
            let is_developer = view_mode_override
                .unwrap_or_else(|| schema::effective_view_mode(proj.id, has_lua))
                == ViewMode::Developer;
            metadata_form(ui, metadata, &view, is_developer)
        },
    )
    .into_any()
}

pub(crate) fn form_editable(ui: Ui, file: &str) -> bool {
    ui.proj().package_editor.with_untracked(|v| {
        v.as_ref()
            .is_some_and(|v| v.files.iter().any(|f| f.path == file && f.editable))
    })
}

/// A one-line field of a form: typing stays in `value`; Enter and leaving
/// the field send what `apply` makes of the form.
#[allow(clippy::too_many_arguments)]
pub(crate) fn text_field(
    key: String,
    session: u64,
    form_key: String,
    initial: String,
    label: String,
    value: Signal<String>,
    placeholder: &str,
    editable: bool,
    apply: Apply,
) -> AnyView {
    let leave = apply.clone();
    on_blur(
        widget({
            let mut input = kit::text_input(value.get_untracked())
                .placeholder(placeholder.to_owned())
                .label(label)
                .read_only(!editable)
                .size(ControlSize::Small);
            let l = Arc::make_mut(&mut input.style.layout);
            l.width = Some(LengthSpec::Fill);
            l.min_width = Some(LengthSpec::Px(0.));
            input
        })
        .key(key)
        .bind(move |a: &mut nana_ui::runtime::TextInput| sync_text(&mut a.state, value.get()))
        .on_cx(move |_, e: &TextChanged, cx| {
            let s = e.value.to_string();
            value.set(s.clone());
            cx.dispatch_program_all(buffer_msg(session, &form_key, &s, &initial));
        })
        .on_cx(move |_, _: &TextSubmitted, cx| {
            if let Some(msg) = apply() {
                cx.dispatch_program_all(msg);
            }
        }),
        move || leave(),
    )
}

fn split_tags(tags: &[String]) -> (Vec<String>, String) {
    let mut official = Vec::new();
    let mut custom = Vec::new();
    for tag in tags {
        if OFFICIAL_TAGS.iter().any(|(id, _, _)| *id == tag) {
            if !official.contains(tag) {
                official.push(tag.clone());
            }
        } else if !tag.trim().is_empty() {
            custom.push(tag.clone());
        }
    }
    (official, custom.join(", "))
}

fn merge_tags(official: &[String], custom_csv: &str) -> Vec<String> {
    let mut out = official.to_vec();
    for raw in custom_csv.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        if !out.iter().any(|t| t == raw) {
            out.push(raw.to_owned());
        }
    }
    out
}

fn cover_image_url(view: &EditorView, path: &str) -> Option<String> {
    if path.trim().is_empty() {
        return None;
    }
    if let Some(url) = view.report.urls.get(&format!("skin:{path}")) {
        return Some(url.clone());
    }
    let bytes = view.report.files.as_ref()?.read(path).ok()?;
    nanatype_frame::media::global().and_then(|m| m.bytes_url(path, &bytes))
}

fn metadata_form(ui: Ui, metadata: Metadata, view: &EditorView, is_developer: bool) -> AnyView {
    let session = view.session;
    let editable = view
        .files
        .iter()
        .any(|f| f.path == PACKAGE_MANIFEST && f.editable);
    let has_skin = metadata.capabilities.contains(&PackageCapability::Skin);
    let current_locale = ui.locale.get_untracked().tag();

    let (init_official_tags, init_custom_tags) = split_tags(&metadata.tags);
    let tags_init = metadata.tags.clone();
    let official_tags = signal(init_official_tags);
    let custom_tags = signal(init_custom_tags.clone());

    let name = buffer(ui, "metadata.name", metadata.name.clone());
    let description = buffer(ui, "metadata.description", metadata.description.clone());
    let min_app = buffer(ui, "metadata.min_app", metadata.min_app.clone());
    let base = buffer(ui, "metadata.base", metadata.base.clone());
    let buffered_tags = buffer(ui, "metadata.tags", tags_init.join(", "));
    let version = buffer(ui, "metadata.version", metadata.version.clone());
    let author = buffer(ui, "metadata.author", metadata.author.clone());
    let created = buffer(ui, "metadata.created", metadata.created_at.clone());
    let licensed_to = buffer(ui, "metadata.licensed_to", metadata.licensed_to.clone());
    let license = buffer(ui, "metadata.license", metadata.license.clone());
    let preview = buffer(ui, "metadata.preview", metadata.preview.clone());
    let capabilities = buffer(ui, "metadata.capabilities", metadata.capabilities.clone());
    let dependencies = buffer(ui, "metadata.dependency_map", metadata.dependencies.clone());

    // Keep official/custom tag signals synced with any buffered tag edits.
    if buffered_tags.get_untracked() != tags_init.join(", ") {
        let parsed: Vec<String> = buffered_tags
            .get_untracked()
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        let (off, cust) = split_tags(&parsed);
        official_tags.set(off);
        custom_tags.set(cust);
    }

    let current = metadata.clone();
    let apply: Apply = Arc::new(move || {
        let merged_tags = merge_tags(&official_tags.get_untracked(), &custom_tags.get_untracked());
        let next = Metadata {
            name: name.get_untracked(),
            description: description.get_untracked(),
            min_app: min_app.get_untracked(),
            base: base.get_untracked(),
            preview: preview.get_untracked(),
            tags: merged_tags,
            version: version.get_untracked().trim().to_owned(),
            author: author.get_untracked(),
            created_at: created.get_untracked().trim().to_owned(),
            licensed_to: licensed_to.get_untracked(),
            license: license.get_untracked(),
            capabilities: capabilities.get_untracked(),
            dependencies: dependencies.get_untracked(),
        };
        if next == current {
            return None;
        }
        Some(Msg::PackageEditor(Action::ApplyMetadata(next)))
    });

    let text_row =
        |key: &str, form_key: &str, initial: String, value: Signal<String>, placeholder: &str| {
            rows::row(
                ui.now_t(key),
                text_field(
                    format!("package-editor-field:{key}"),
                    session,
                    form_key.to_owned(),
                    initial,
                    ui.now_t(key),
                    value,
                    placeholder,
                    editable,
                    apply.clone(),
                ),
            )
        };

    let locale_row = |key: &'static str,
                      form_key: &'static str,
                      initial_map: BTreeMap<String, String>,
                      values: Signal<BTreeMap<String, String>>,
                      locale: &'static str,
                      row_label: String| {
        let (enter, leave) = (apply.clone(), apply.clone());
        rows::row(
            row_label,
            on_blur(
                widget({
                    let mut input =
                        kit::text_input(values.with_untracked(|v| {
                            v.get(locale).cloned().unwrap_or_default()
                        }))
                        .label(format!("{} {locale}", ui.now_t(key)))
                        .read_only(!editable)
                        .size(ControlSize::Small);
                    Arc::make_mut(&mut input.style.layout).width = Some(LengthSpec::Fill);
                    input
                })
                .key(format!("editor-meta-{key}-{locale}"))
                .on_cx(move |_, e: &TextChanged, cx| {
                    values.update(|v| {
                        v.insert(locale.into(), e.value.to_string());
                    });
                    let next_map = values.get_untracked();
                    cx.dispatch_program_all(buffer_msg(
                        session,
                        form_key,
                        &next_map,
                        &initial_map,
                    ));
                })
                .on_cx(move |_, _: &TextSubmitted, cx| {
                    if let Some(msg) = enter() {
                        cx.dispatch_program_all(msg);
                    }
                }),
                move || leave(),
            ),
        )
    };

    let primary_locale: &'static str = LOCALES
        .iter()
        .copied()
        .find(|l| *l == current_locale)
        .unwrap_or("en-US");
    let extra_locales: Vec<&'static str> = LOCALES
        .iter()
        .copied()
        .filter(|l| *l != primary_locale)
        .collect();
    let other_locales_open = signal(false);

    // ---- Cover preview + Capture Canvas + Import Cover ----------------------
    let mut covers = vec![SelectOption::new("", ui.now_t("pkgedit-cover-none"))];
    covers.extend(
        view.files
            .iter()
            .filter(|f| f.kind == AssetKind::Image && f.dependency.is_none())
            .map(|f| SelectOption::new(f.path.clone(), f.path.clone())),
    );
    if !metadata.preview.is_empty() && !covers.iter().any(|o| *o.value == *metadata.preview) {
        covers.push(SelectOption::new(
            metadata.preview.clone(),
            metadata.preview.clone(),
        ));
    }
    let initial_preview = metadata.preview.clone();
    let cover_select = widget(
        Select::new(Some(metadata.preview.clone()))
            .options(covers)
            .size(ControlSize::Small),
    )
    .key("package-editor-cover")
    .bind(move |s: &mut Select| s.disabled = !editable)
    .on_cx({
        let apply = apply.clone();
        move |_, e: &SelectChanged, cx| {
            let s = e.value.to_string();
            preview.set(s.clone());
            cx.dispatch_program_all(buffer_msg(
                session,
                "metadata.preview",
                &s,
                &initial_preview,
            ));
            if let Some(msg) = apply() {
                cx.dispatch_program_all(msg);
            }
        }
    });

    let dark = ui.chrome_dark.get_untracked();
    let cover_thumb = cover_image_url(view, &metadata.preview).map(|url| {
        widget(
            Stack::column(0.)
                .width(LengthSpec::Px(140.0))
                .height(LengthSpec::Px(80.0))
                .radius(RadiusTier::Sm)
                .with_layout(move |l| {
                    l.paint.background_layers = vec![
                        BackgroundImage::url_with_fit(url, BackgroundImageFit::Contain),
                        BackgroundImage::url(kit::checker_url(dark)),
                    ];
                }),
        )
    });

    let cover_row = rows::row(
        ui.now_t("pkgedit-cover"),
        widget(Stack::column(0.).gap_step(gap::step::TIGHT).width(LengthSpec::Fill)).children((
            cover_thumb,
            cover_select,
            widget(
                Stack::row(0.)
                    .gap_step(gap::step::TIGHT)
                    .wrap(true)
                    .align(AlignSpec::Center)
                    .width(LengthSpec::Fill),
            )
            .children((
                has_skin.then(|| {
                    widget(
                        Button::new(tr_or(
                            ui,
                            "pkgedit-pkg-capture-cover",
                            "Capture Canvas as Cover",
                        ))
                        .icon(ti::CAMERA)
                        .kind(ButtonKind::Primary)
                        .size(ControlSize::Small)
                        .disabled(!editable || view.report.skin.is_none()),
                    )
                    .key("package-editor-capture-cover")
                    .on_cx(send(|| Action::CaptureCover))
                }),
                widget(
                    Button::new(tr_or(ui, "pkgedit-pkg-import-cover", "Import Cover…"))
                        .icon(ti::UPLOAD)
                        .kind(ButtonKind::Ghost)
                        .size(ControlSize::Small)
                        .disabled(!editable),
                )
                .key("package-editor-import-cover")
                .on_cx(|_, _: &Activate, cx| {
                    cx.dispatch_program_all(Msg::ImportAssetAndBind {
                        file: PACKAGE_MANIFEST.into(),
                        path: vec!["preview".into()],
                        filter: AssetKindFilter::Image,
                    });
                }),
            )),
        )),
    );

    // ---- Base skin selector (Action::SetBaseWithDep) ------------------------
    let base_row = has_skin.then(|| {
        let cur_base = metadata.base.clone();
        let pkg_id = view.package.clone();
        let base_picker = dynamic(
            move || ui.global.packages.get(),
            move |packages| {
                let locale = ui.locale.get_untracked();
                let mut opts = vec![SelectOption::new(
                    "",
                    tr_or(ui, "pkgedit-pkg-base-none", "None (Standalone)"),
                )];
                for p in packages.iter() {
                    let id = &p.manifest.meta.id;
                    if *id == pkg_id || !p.manifest.capabilities.contains(&PackageCapability::Skin)
                    {
                        continue;
                    }
                    let loc_name =
                        nanatype_theme::localized(&p.manifest.meta.name, locale.tag(), id);
                    opts.push(SelectOption::new(id.clone(), format!("{loc_name} ({id})")));
                }
                if !cur_base.is_empty() && !opts.iter().any(|o| o.value.as_ref() == cur_base) {
                    opts.push(SelectOption::new(cur_base.clone(), cur_base.clone()));
                }
                let mut sel = Select::new(Some(cur_base.clone()))
                    .options(opts)
                    .size(ControlSize::Small);
                sel.disabled = !editable;
                Arc::make_mut(&mut sel.style.layout).width = Some(LengthSpec::Fill);
                widget(sel)
                    .key("package-editor-field:pkgedit-base")
                    .on_cx(move |_, e: &SelectChanged, cx| {
                        let base_id = (!e.value.is_empty()).then(|| e.value.to_string());
                        cx.dispatch_program_all(Msg::PackageEditor(Action::SetBaseWithDep {
                            base_id,
                        }));
                    })
                    .into_any()
            },
        );
        rows::row(ui.now_t("pkgedit-base"), base_picker)
    });

    // ---- Official tag Chips + custom tags -----------------------------------
    let initial_tags_str = tags_init.join(", ");
    let apply_for_tags = apply.clone();
    let tag_chips = dynamic(
        move || official_tags.get(),
        move |selected_tags| {
            let apply_chip = apply_for_tags.clone();
            let initial_tags_c = initial_tags_str.clone();
            widget(
                Stack::row(0.)
                    .gap_step(gap::step::HAIR)
                    .wrap(true)
                    .width(LengthSpec::Fill),
            )
            .children(
                OFFICIAL_TAGS
                    .iter()
                    .map(|&(id, i18n_key, fb)| {
                        let on = selected_tags.iter().any(|t| t == id);
                        let apply_chip = apply_chip.clone();
                        let initial_tags_c = initial_tags_c.clone();
                        widget(
                            Chip::new(tr_or(ui, i18n_key, fb))
                                .selected(on)
                                .disabled(!editable)
                                .size(ControlSize::Small),
                        )
                        .key(format!("package-editor-tag:{id}"))
                        .on_cx(move |_, _: &Activate, cx| {
                            official_tags.update(|list| {
                                if list.iter().any(|t| t == id) {
                                    list.retain(|t| t != id);
                                } else {
                                    list.push(id.to_owned());
                                }
                            });
                            let merged = merge_tags(
                                &official_tags.get_untracked(),
                                &custom_tags.get_untracked(),
                            )
                            .join(", ");
                            buffered_tags.set(merged.clone());
                            cx.dispatch_program_all(buffer_msg(
                                session,
                                "metadata.tags",
                                &merged,
                                &initial_tags_c,
                            ));
                            if let Some(msg) = apply_chip() {
                                cx.dispatch_program_all(msg);
                            }
                        })
                        .into_any()
                    })
                    .collect::<Vec<_>>(),
            )
            .into_any()
        },
    );

    let custom_tags_input = text_field(
        "package-editor-field:pkgedit-tags".into(),
        session,
        "metadata.tags".into(),
        init_custom_tags,
        tr_or(
            ui,
            "pkgedit-pkg-tags-custom",
            "Custom tags (comma-separated)",
        ),
        custom_tags,
        "minimal, cute",
        editable,
        apply.clone(),
    );

    let tags_rows = (
        rows::row(
            tr_or(ui, "pkgedit-pkg-tags-official", "Categories"),
            tag_chips,
        ),
        rows::row(
            tr_or(ui, "pkgedit-pkg-tags-custom", "Custom tags"),
            custom_tags_input,
        ),
    );

    // ---- Created At + Today button ------------------------------------------
    let initial_created = metadata.created_at.clone();
    let created_row = rows::row(
        ui.now_t("package-created-at"),
        widget(
            Stack::row(0.)
                .gap_step(gap::step::TIGHT)
                .align(AlignSpec::Center)
                .width(LengthSpec::Fill),
        )
        .children((
            text_field(
                "package-editor-field:package-created-at".into(),
                session,
                "metadata.created".into(),
                metadata.created_at.clone(),
                ui.now_t("package-created-at"),
                created,
                "YYYY-MM-DD",
                editable,
                apply.clone(),
            ),
            widget(
                Button::new(tr_or(ui, "pkgedit-pkg-created-today", "Today"))
                    .kind(ButtonKind::Ghost)
                    .size(ControlSize::Small)
                    .disabled(!editable),
            )
            .key("package-editor-created-today")
            .on_cx({
                let apply = apply.clone();
                let initial_created = initial_created.clone();
                move |_, _: &Activate, cx| {
                    let today = stamp(now_s()).chars().take(10).collect::<String>();
                    created.set(today.clone());
                    cx.dispatch_program_all(buffer_msg(
                        session,
                        "metadata.created",
                        &today,
                        &initial_created,
                    ));
                    if let Some(msg) = apply() {
                        cx.dispatch_program_all(msg);
                    }
                }
            }),
        )),
    );

    // ---- License preset dropdown + custom input -----------------------------
    let cur_lic = license.get_untracked();
    let lic_preset_val = if LICENSE_PRESETS.contains(&cur_lic.as_str()) {
        cur_lic.clone()
    } else {
        "__custom__".to_owned()
    };
    let mut lic_opts: Vec<SelectOption> = LICENSE_PRESETS
        .iter()
        .map(|l| SelectOption::new(*l, *l))
        .collect();
    lic_opts.push(SelectOption::new(
        "__custom__",
        tr_or(ui, "pkgedit-wizard-license-custom", "Custom…"),
    ));
    let initial_license = metadata.license.clone();
    let license_preset_sig = signal(lic_preset_val);
    let license_row = rows::row(
        ui.now_t("package-license"),
        widget(
            Stack::row(0.)
                .gap_step(gap::step::TIGHT)
                .align(AlignSpec::Center)
                .width(LengthSpec::Fill),
        )
        .children((
            widget(
                Select::new(Some(license_preset_sig.get_untracked()))
                    .options(lic_opts)
                    .size(ControlSize::Small),
            )
            .key("package-editor-license-preset")
            .bind(move |s: &mut Select| {
                s.disabled = !editable;
                let v = Some(Arc::<str>::from(license_preset_sig.get()));
                if s.value != v {
                    s.value = v;
                }
            })
            .on_cx({
                let apply = apply.clone();
                let initial_license = initial_license.clone();
                move |_, e: &SelectChanged, cx| {
                    let val = e.value.to_string();
                    license_preset_sig.set(val.clone());
                    if val != "__custom__" {
                        license.set(val.clone());
                        cx.dispatch_program_all(buffer_msg(
                            session,
                            "metadata.license",
                            &val,
                            &initial_license,
                        ));
                        if let Some(msg) = apply() {
                            cx.dispatch_program_all(msg);
                        }
                    }
                }
            }),
            text_field(
                "package-editor-field:package-license".into(),
                session,
                "metadata.license".into(),
                metadata.license.clone(),
                ui.now_t("package-license"),
                license,
                "CC-BY-4.0",
                editable,
                apply.clone(),
            ),
        )),
    );

    // ---- Capabilities & Dependencies ----------------------------------------
    let capability_box = |cap: PackageCapability, key: &'static str| {
        let apply = apply.clone();
        let initial_caps = metadata.capabilities.clone();
        widget(
            Checkbox::new(
                ui.now_t(key),
                capabilities.with_untracked(|c| c.contains(&cap)),
            )
            .disabled(!editable),
        )
        .key(format!("package-editor-cap:{key}"))
        .bind(move |c: &mut Checkbox| c.checked = capabilities.with(|c| c.contains(&cap)))
        .on_cx(move |_, e: &ToggleChanged, cx| {
            capabilities.update(|c| {
                c.retain(|x| *x != cap);
                if e.checked {
                    c.push(cap);
                }
            });
            let next_caps = capabilities.get_untracked();
            cx.dispatch_program_all(buffer_msg(
                session,
                "metadata.capabilities",
                &next_caps,
                &initial_caps,
            ));
            if let Some(msg) = apply() {
                cx.dispatch_program_all(msg);
            }
        })
    };

    let initial_deps = metadata.dependencies.clone();
    let dependency_rows = metadata
        .dependencies
        .iter()
        .map(|(id, version)| {
            let remove = id.clone();
            let apply = apply.clone();
            let initial_deps = initial_deps.clone();
            rows::item(
                None,
                widget(Text::new(format!("{id}@{version}")).style(Type::Small.mono())),
                editable.then(|| {
                    widget(tool(ti::X, ui.now_t("pkgedit-entry-remove")))
                        .key(node_key("package-editor-dependency-remove", id))
                        .on_cx(move |_, _: &Activate, cx| {
                            dependencies.update(|d| {
                                d.remove(&remove);
                            });
                            let next_deps = dependencies.get_untracked();
                            cx.dispatch_program_all(buffer_msg(
                                session,
                                "metadata.dependency_map",
                                &next_deps,
                                &initial_deps,
                            ));
                            if let Some(msg) = apply() {
                                cx.dispatch_program_all(msg);
                            }
                        })
                }),
            )
        })
        .collect::<Vec<_>>();

    let picker = dynamic(move || ui.global.packages.get(), {
        let apply = apply.clone();
        let initial_deps = initial_deps.clone();
        move |packages: &Arc<Vec<nanatype_frame::packages::PackageRow>>| {
            let apply = apply.clone();
            let initial_deps = initial_deps.clone();
            widget(
                Select::new(None::<String>)
                    .size(ControlSize::Small)
                    .placeholder(ui.now_t("pkgedit-dependency-add"))
                    .options(
                        packages
                            .iter()
                            .map(|p| {
                                let value =
                                    format!("{}@{}", p.manifest.meta.id, p.manifest.meta.version);
                                SelectOption::new(value.clone(), value)
                            })
                            .collect::<Vec<_>>(),
                    ),
            )
            .key("editor-dependency-picker")
            .bind(move |s: &mut Select| s.disabled = !editable)
            .on_cx(move |_, e: &SelectChanged, cx| {
                if let Some((id, version)) = e.value.split_once('@') {
                    dependencies.update(|d| {
                        d.insert(id.to_owned(), version.to_owned());
                    });
                    let next_deps = dependencies.get_untracked();
                    cx.dispatch_program_all(buffer_msg(
                        session,
                        "metadata.dependency_map",
                        &next_deps,
                        &initial_deps,
                    ));
                    if let Some(msg) = apply() {
                        cx.dispatch_program_all(msg);
                    }
                }
            })
            .into_any()
        }
    });

    let caps_group = rows::group(
        ui.now_t("pkgedit-capabilities-title"),
        kit::hint_mark(ui.now_t("pkgedit-capabilities")),
        widget(
            Stack::row(0.)
                .gap_step(gap::step::CONTROL)
                .wrap(true)
                .width(LengthSpec::Fill),
        )
        .children((
            capability_box(PackageCapability::Skin, "packages-kind-skin"),
            capability_box(PackageCapability::Resources, "packages-kind-resources"),
            capability_box(PackageCapability::Lua, "packages-kind-lua"),
            capability_box(PackageCapability::Sounds, "packages-kind-sounds"),
        )),
    );

    let deps_group = rows::group(
        ui.now_t("pkgedit-dependencies-title"),
        kit::hint_mark(ui.now_t("pkgedit-dependencies-hint")),
        (
            dependency_rows
                .is_empty()
                .then(|| hint(ui.now_t("pkgedit-dependencies-none"))),
            dependency_rows,
            picker,
        ),
    );

    let has_pending_adv = view.forms.contains_key("metadata.capabilities")
        || view.forms.contains_key("metadata.dependency_map");
    let adv_open = signal(is_developer || has_pending_adv);
    let advanced_section = if is_developer {
        widget(Stack::column(0.).gap_step(gap::step::GROUP).width(LengthSpec::Fill))
            .children((caps_group, deps_group))
            .into_any()
    } else {
        widget(Stack::column(0.).gap_step(gap::step::TIGHT).width(LengthSpec::Fill))
            .children((
                disclosure_toggle(
                    tr_or(
                        ui,
                        "pkgedit-pkg-advanced-section",
                        "Advanced: Capabilities & Dependencies",
                    ),
                    adv_open,
                )
                .size(ControlSize::Small),
                collapse(
                    adv_open,
                    widget(Stack::column(0.).gap_step(gap::step::GROUP).width(LengthSpec::Fill))
                        .children((caps_group, deps_group)),
                ),
            ))
            .into_any()
    };

    rows::form(
        "package-editor-metadata",
        (
            (!editable).then(|| hint(ui.now_t("pkgedit-manifest-protected"))),
            rows::group(
                ui.now_t("pkgedit-group-basic"),
                (),
                (
                    rows::fact_mono(ui.now_t("pkgedit-id"), view.package.clone()),
                    locale_row(
                        "pkgedit-name",
                        "metadata.name",
                        metadata.name.clone(),
                        name,
                        primary_locale,
                        ui.now_t("pkgedit-name"),
                    ),
                    locale_row(
                        "pkgedit-description",
                        "metadata.description",
                        metadata.description.clone(),
                        description,
                        primary_locale,
                        ui.now_t("pkgedit-description"),
                    ),
                    disclosure_toggle(
                        tr_or(ui, "pkgedit-pkg-other-locales", "Other languages"),
                        other_locales_open,
                    )
                    .size(ControlSize::Small),
                    collapse(
                        other_locales_open,
                        widget(Stack::column(0.).gap_step(gap::step::TIGHT).width(LengthSpec::Fill))
                            .children(
                                extra_locales
                                    .into_iter()
                                    .map(|loc| {
                                        widget(
                                            Stack::column(0.)
                                                .gap_step(gap::step::HAIR)
                                                .width(LengthSpec::Fill),
                                        )
                                        .children((
                                            locale_row(
                                                "pkgedit-name",
                                                "metadata.name",
                                                metadata.name.clone(),
                                                name,
                                                loc,
                                                format!("{} ({loc})", ui.now_t("pkgedit-name")),
                                            ),
                                            locale_row(
                                                "pkgedit-description",
                                                "metadata.description",
                                                metadata.description.clone(),
                                                description,
                                                loc,
                                                format!(
                                                    "{} ({loc})",
                                                    ui.now_t("pkgedit-description")
                                                ),
                                            ),
                                        ))
                                        .into_any()
                                    })
                                    .collect::<Vec<_>>(),
                            ),
                    ),
                    text_row(
                        "pkgedit-version",
                        "metadata.version",
                        metadata.version.clone(),
                        version,
                        "1.0.0",
                    ),
                    text_row(
                        "package-author",
                        "metadata.author",
                        metadata.author.clone(),
                        author,
                        "",
                    ),
                    created_row,
                    text_row(
                        "package-licensed-to",
                        "metadata.licensed_to",
                        metadata.licensed_to.clone(),
                        licensed_to,
                        "",
                    ),
                    license_row,
                ),
            ),
            rows::group(
                ui.now_t("pkgedit-group-listing"),
                (),
                (
                    cover_row,
                    base_row,
                    tags_rows,
                    text_row(
                        "pkgedit-min-app",
                        "metadata.min_app",
                        metadata.min_app.clone(),
                        min_app,
                        "0.1.0",
                    ),
                ),
            ),
            advanced_section,
        ),
    )
}

/// An inline error notice from form validation.
pub(crate) fn notice(ui: Ui, key: &str, error: impl std::fmt::Display) -> Msg {
    Msg::Notice {
        text: format!("{}: {error}", ui.now_t(key)),
        error: true,
    }
}
