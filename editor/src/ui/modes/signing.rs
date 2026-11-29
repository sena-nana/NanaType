//! Publishing: 3-stage artist-friendly Publish flow.
//! 1. Pre-publish Checklist (blockers w/ Locate & Fix, warnings w/ quick fixes, pass summary).
//! 2. 3-tier Distribution & Protection cards + collapsible Advanced Signing Options.
//! 3. Primary Export `.ntpkg` button.
use crate::msg::Msg;
use crate::session::{Action, EditorView, Mode};
use crate::shortcuts::hinted;
use crate::ui::controls::hint;
use crate::ui::kit::{self, Tone, Type, gap, inset};
use crate::ui::properties;
use crate::ui::schema::{self, ViewMode};
use crate::ui::shell::tool;
use crate::ui::views::*;
use crate::ui::{Drawer, Ui, rows};
use nana_ui::runtime::view::{AnyView, IntoView, collapse, disclosure_toggle, dynamic, signal, widget};
use nana_ui::runtime::{Activate, Button, Checkbox, Stack, ToggleChanged};
use nana_ui::{ButtonKind, icons_tabler as ti};
use nana_ui_core::{AlignSpec, ControlSize, LengthSpec, RadiusTier, SemanticColorRole};
use nanatype_theme::editor::{AssetKind, Level, SourceDiagnostic};
use nanatype_theme::{INTEGRITY_FILE, MANIFEST, PACKAGE_MANIFEST, PackageCapability, SOUNDS_MANIFEST};
use std::collections::BTreeSet;
use std::sync::Arc;

fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KiB", bytes as f64 / 1024.0)
    } else {
        format!("{:.2} MiB", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn infer_skin_layer_path(view: &EditorView, diag: &SourceDiagnostic) -> Vec<String> {
    let mut candidate: Option<Vec<String>> = None;
    if let Some((prefix, _)) = diag.message.split_once(':') {
        let trimmed = prefix.trim();
        if !trimmed.is_empty() && trimmed.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_')) {
            candidate = Some(trimmed.split('.').map(str::to_owned).collect());
        }
    }
    if candidate.is_none()
        && let Some(text) = view.documents.get(MANIFEST)
    {
        let prefix = &text[..diag.offset.min(text.len())];
        for line in prefix.lines().rev() {
            let trimmed = line.trim();
            if let Some(inner) = trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                let clean = inner.trim_matches(|c| c == '[' || c == ']').trim();
                if !clean.is_empty() {
                    candidate = Some(clean.split('.').map(str::to_owned).collect());
                    break;
                }
            }
        }
    }
    let Some(mut path) = candidate else {
        return Vec::new();
    };
    if let Ok((eff, _)) = properties::effective(view, MANIFEST) {
        while !path.is_empty() {
            if nanatype_theme::editor::value_at(&eff, &path)
                .is_some_and(|v| v.is_table())
            {
                return path;
            }
            path.pop();
        }
    }
    Vec::new()
}

fn locate_diagnostic(ui: Ui, view: &EditorView, diag: SourceDiagnostic, is_developer: bool) -> Msg {
    let proj = ui.proj();
    if !is_developer {
        if diag.path == PACKAGE_MANIFEST {
            proj.mode.set(Mode::Package);
            return Msg::PackageEditor(Action::Select(PACKAGE_MANIFEST.into()));
        }
        if diag.path == SOUNDS_MANIFEST {
            proj.mode.set(Mode::Sounds);
            return Msg::PackageEditor(Action::Select(SOUNDS_MANIFEST.into()));
        }
        if diag.path == MANIFEST && Mode::Design.available(view) {
            let layer = infer_skin_layer_path(view, &diag);
            proj.properties_file.set(MANIFEST.into());
            proj.properties_path.set(layer);
            proj.mode.set(Mode::Design);
            return Msg::PackageEditor(Action::Select(MANIFEST.into()));
        }
    }
    proj.mode.set(Mode::Files);
    Msg::PackageEditor(Action::Reveal(diag))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProtectionTier {
    Open,
    Standard,
    Locked,
}

pub fn view(ui: Ui) -> AnyView {
    let proj = ui.proj();
    dynamic(
        move || {
            (
                proj.view_mode.get(),
                proj.package_editor.with(|v| {
                    v.as_ref().map(|v| {
                        (
                            format!("{:?}", v.seal),
                            v.key.clone(),
                            v.key_checked,
                            Arc::as_ptr(&v.files) as usize,
                            Arc::as_ptr(&v.report) as usize,
                            (v.validating, v.report.errors(), v.dirty, v.revision),
                        )
                    })
                }),
            )
        },
        move |(view_mode_override, _)| {
            let Some(view) = view_of(ui) else {
                return widget(Stack::column(0.)).into_any();
            };
            let has_lua = view
                .metadata
                .as_ref()
                .is_some_and(|m| m.capabilities.contains(&PackageCapability::Lua));
            let has_skin = view
                .metadata
                .as_ref()
                .is_some_and(|m| m.capabilities.contains(&PackageCapability::Skin));
            let is_developer = view_mode_override
                .unwrap_or_else(|| schema::effective_view_mode(proj.id, has_lua))
                == ViewMode::Developer;

            let signed = matches!(view.seal, Ok(Some(_)));
            let own = matches!((&view.seal, &view.key), (Ok(Some(seal)), Some(key)) if &seal.fingerprint == key);
            let editable_manifest = view
                .files
                .iter()
                .any(|f| f.path == PACKAGE_MANIFEST && f.editable);

            // ---- Stage 1: Pre-publish Checklist -----------------------------
            let all_diags: Vec<SourceDiagnostic> = view
                .syntax
                .iter()
                .chain(view.report.diagnostics.iter())
                .cloned()
                .collect();
            let blocker_diags: Vec<SourceDiagnostic> = all_diags
                .iter()
                .filter(|d| d.level == Level::Error)
                .cloned()
                .collect();
            let warn_diags: Vec<SourceDiagnostic> = all_diags
                .iter()
                .filter(|d| d.level == Level::Warning)
                .cloned()
                .collect();
            let errors = blocker_diags.len();

            let check_header = rows::item(
                Some(if view.validating {
                    Tone::Neutral
                } else if errors > 0 {
                    Tone::Danger
                } else {
                    Tone::Success
                }),
                hint(if view.validating {
                    ui.now_t("pkgedit-validating")
                } else if errors > 0 {
                    ui.tr("pkgedit-errors", &[("count", (errors as i64).into())])
                } else {
                    ui.now_t("pkgedit-valid")
                }),
                (errors > 0).then(|| {
                    widget(button(ui, "pkgedit-problems").kind(ButtonKind::Ghost))
                        .key("package-editor-publish-problems")
                        .on(move |_: &Activate| proj.drawer.set(Drawer::Problems))
                }),
            );

            let blocker_rows: Vec<AnyView> = blocker_diags
                .iter()
                .take(5)
                .enumerate()
                .map(|(idx, diag)| {
                    let msg = format!("{}:{}: {}", diag.path, diag.line, diag.message);
                    let diag_c = diag.clone();
                    let view_c = view.clone();
                    rows::item(
                        Some(Tone::Danger),
                        widget(readable(msg).color(SemanticColorRole::Danger)),
                        widget(
                            Button::new(tr_or(
                                ui,
                                "pkgedit-publish-locate-fix",
                                "Locate & Fix",
                            ))
                            .icon(ti::LOCATION)
                            .kind(ButtonKind::Ghost)
                            .size(ControlSize::Small),
                        )
                        .key(format!("editor-publish-fix:{idx}"))
                        .on_cx(move |_, _: &Activate, cx| {
                            cx.dispatch_program_all(locate_diagnostic(
                                ui,
                                &view_c,
                                diag_c.clone(),
                                is_developer,
                            ));
                        }),
                    )
                })
                .collect();

            // Artist/Release quality warnings
            let mut warning_rows: Vec<AnyView> = Vec::new();
            for (idx, diag) in warn_diags.iter().take(4).enumerate() {
                let msg = format!("{}:{}: {}", diag.path, diag.line, diag.message);
                let diag_c = diag.clone();
                let view_c = view.clone();
                warning_rows.push(rows::item(
                    Some(Tone::Warning),
                    widget(readable(msg)),
                    widget(
                        Button::new(tr_or(
                            ui,
                            "pkgedit-publish-locate-fix",
                            "Locate & Fix",
                        ))
                        .kind(ButtonKind::Ghost)
                        .size(ControlSize::Small),
                    )
                    .key(format!("editor-publish-warn-fix:{idx}"))
                    .on_cx(move |_, _: &Activate, cx| {
                        cx.dispatch_program_all(locate_diagnostic(
                            ui,
                            &view_c,
                            diag_c.clone(),
                            is_developer,
                        ));
                    }),
                ));
            }
            if let Some(meta) = &view.metadata {
                if meta.preview.trim().is_empty() {
                    warning_rows.push(rows::item(
                        Some(Tone::Warning),
                        hint(tr_or(ui, "pkgedit-publish-warn-cover", "No cover image set")),
                        (
                            (has_skin && editable_manifest && view.report.skin.is_some()).then(
                                || {
                                    widget(
                                        Button::new(tr_or(
                                            ui,
                                            "pkgedit-pkg-capture-cover",
                                            "Capture Canvas as Cover",
                                        ))
                                        .icon(ti::CAMERA)
                                        .kind(ButtonKind::Ghost)
                                        .size(ControlSize::Small),
                                    )
                                    .on_cx(send(|| Action::CaptureCover))
                                },
                            ),
                            widget(
                                Button::new(tr_or(
                                    ui,
                                    "pkgedit-publish-jump-package",
                                    "Edit in Package Info",
                                ))
                                .kind(ButtonKind::Ghost)
                                .size(ControlSize::Small),
                            )
                            .on(move |_: &Activate| proj.mode.set(Mode::Package)),
                        ),
                    ));
                }
                if meta.author.trim().is_empty() {
                    warning_rows.push(rows::item(
                        Some(Tone::Warning),
                        hint(tr_or(
                            ui,
                            "pkgedit-publish-warn-author",
                            "Author name is empty",
                        )),
                        widget(
                            Button::new(tr_or(
                                ui,
                                "pkgedit-publish-jump-package",
                                "Edit in Package Info",
                            ))
                            .kind(ButtonKind::Ghost)
                            .size(ControlSize::Small),
                        )
                        .on(move |_: &Activate| proj.mode.set(Mode::Package)),
                    ));
                }
                if meta.license.trim().is_empty() {
                    warning_rows.push(rows::item(
                        Some(Tone::Warning),
                        hint(tr_or(
                            ui,
                            "pkgedit-publish-warn-license",
                            "License is empty",
                        )),
                        widget(
                            Button::new(tr_or(
                                ui,
                                "pkgedit-publish-jump-package",
                                "Edit in Package Info",
                            ))
                            .kind(ButtonKind::Ghost)
                            .size(ControlSize::Small),
                        )
                        .on(move |_: &Activate| proj.mode.set(Mode::Package)),
                    ));
                }
            }

            let mut referenced: BTreeSet<&str> = view
                .report
                .references
                .iter()
                .map(|r| r.target.as_str())
                .collect();
            if let Some(meta) = &view.metadata
                && !meta.preview.is_empty()
            {
                referenced.insert(meta.preview.as_str());
            }
            let unused_count = view
                .files
                .iter()
                .filter(|f| {
                    f.dependency.is_none()
                        && matches!(
                            f.kind,
                            AssetKind::Image | AssetKind::Audio | AssetKind::Font | AssetKind::Shader
                        )
                        && !referenced.contains(f.path.as_str())
                })
                .count();
            if unused_count > 0 {
                let translated = ui.tr(
                    "pkgedit-publish-warn-unused",
                    &[("count", (unused_count as i64).into())],
                );
                let text = if translated == "pkgedit-publish-warn-unused" {
                    format!("{unused_count} unused asset(s) in package")
                } else {
                    translated
                };
                warning_rows.push(rows::item(
                    Some(Tone::Warning),
                    hint(text),
                    widget(
                        Button::new(tr_or(
                            ui,
                            "pkgedit-publish-jump-assets",
                            "Review in Assets",
                        ))
                        .kind(ButtonKind::Ghost)
                        .size(ControlSize::Small),
                    )
                    .on(move |_: &Activate| proj.mode.set(Mode::Files)),
                ));
            }

            let local_files: Vec<_> = view
                .files
                .iter()
                .filter(|f| f.dependency.is_none() && f.path != INTEGRITY_FILE)
                .collect();
            let total_bytes: u64 = view.files.iter().map(|f| f.bytes).sum();
            let img_count = local_files
                .iter()
                .filter(|f| f.kind == AssetKind::Image)
                .count();
            let font_count = local_files
                .iter()
                .filter(|f| f.kind == AssetKind::Font)
                .count();
            let audio_count = local_files
                .iter()
                .filter(|f| f.kind == AssetKind::Audio)
                .count();
            let pass_summary = (errors == 0 && !view.validating).then(|| {
                let summary_text = {
                    let t = ui.tr(
                        "pkgedit-publish-summary",
                        &[
                            ("files", (local_files.len() as i64).into()),
                            ("size", format_bytes(total_bytes).into()),
                        ],
                    );
                    if t == "pkgedit-publish-summary" {
                        format!(
                            "Ready · {} files · {}",
                            local_files.len(),
                            format_bytes(total_bytes)
                        )
                    } else {
                        t
                    }
                };
                let assets_breakdown = format!(
                    "{summary_text} ({}: {img_count} · {}: {font_count} · {}: {audio_count})",
                    tr_or(ui, "pkgedit-assets-filter-images", "Images"),
                    tr_or(ui, "pkgedit-assets-filter-fonts", "Fonts"),
                    tr_or(ui, "pkgedit-assets-filter-audio", "Audio"),
                );
                kit::callout(Tone::Success, assets_breakdown)
            });

            let stage1 = rows::group(
                tr_or(ui, "pkgedit-publish-stage1", "1. Pre-publish Checklist"),
                (),
                (
                    check_header,
                    blocker_rows,
                    warning_rows,
                    pass_summary,
                ),
            );

            // ---- Stage 2: 3-tier Distribution & Protection ------------------
            let local_paths: Vec<String> = local_files.iter().map(|f| f.path.clone()).collect();
            let all_set: BTreeSet<String> = local_paths.iter().cloned().collect();
            let manifest_only: BTreeSet<String> = BTreeSet::from([PACKAGE_MANIFEST.to_owned()]);
            let current_tier = match &view.seal {
                Ok(Some(seal)) => {
                    if seal.protected.len() <= 1 && seal.protected.contains(PACKAGE_MANIFEST) {
                        ProtectionTier::Standard
                    } else {
                        ProtectionTier::Locked
                    }
                }
                _ => ProtectionTier::Open,
            };

            let tier_card = |tier: ProtectionTier,
                             icon: nana_ui::runtime::Icon,
                             title_key: &str,
                             title_fb: &str,
                             desc_key: &str,
                             desc_fb: &str,
                             action_btn: Option<AnyView>| {
                let active = current_tier == tier && (!signed || own || tier != ProtectionTier::Open);
                widget(
                    kit::card_frame(RadiusTier::Md)
                        .width(LengthSpec::Px(224.0))
                        .gap_step(gap::step::TIGHT)
                        .padding_step(inset::step::PANEL, inset::step::ROW_Y)
                        .surface(if active {
                            SemanticColorRole::Selected
                        } else {
                            SemanticColorRole::Surface
                        }),
                )
                .key(format!("editor-publish-tier:{tier:?}"))
                .children((
                    widget(
                        Stack::row(0.)
                            .gap_step(gap::step::TIGHT)
                            .align(AlignSpec::Center)
                            .width(LengthSpec::Fill),
                    )
                    .children((
                        kit::icon_tile(
                            icon,
                            kit::icon::MD,
                            if active { Tone::Accent } else { Tone::Neutral },
                        ),
                        widget(Type::Strong.text(tr_or(ui, title_key, title_fb)).truncating()),
                    )),
                    widget(readable(tr_or(ui, desc_key, desc_fb))),
                    active.then(|| {
                        kit::badge(tr_or(ui, "pkgedit-tier-active", "Current"), Tone::Accent)
                    }),
                    action_btn,
                ))
                .into_any()
            };

            let can_change_seal = !signed || own;
            let open_btn = (signed && own).then(|| {
                widget(
                    Button::new(tr_or(ui, "pkgedit-tier-apply-open", "Use Open Share"))
                        .kind(ButtonKind::Ghost)
                        .size(ControlSize::Small),
                )
                .key("editor-publish-tier-open")
                .on_cx(send(|| Action::Unseal))
                .into_any()
            });
            let std_btn = (can_change_seal && current_tier != ProtectionTier::Standard).then(|| {
                let set = manifest_only.clone();
                widget(
                    Button::new(tr_or(
                        ui,
                        "pkgedit-tier-apply-standard",
                        "Sign Standard",
                    ))
                    .kind(ButtonKind::Primary)
                    .size(ControlSize::Small),
                )
                .key("editor-publish-tier-standard")
                .on_cx(move |_, _: &Activate, cx| {
                    proj.protect.set(set.clone());
                    cx.dispatch_program_all(Msg::PackageEditor(Action::Sign(set.clone())));
                })
                .into_any()
            });
            let locked_btn = (can_change_seal && current_tier != ProtectionTier::Locked).then(|| {
                let set = all_set.clone();
                widget(
                    Button::new(tr_or(ui, "pkgedit-tier-apply-locked", "Sign Locked"))
                        .kind(ButtonKind::Ghost)
                        .size(ControlSize::Small),
                )
                .key("editor-publish-tier-locked")
                .on_cx(move |_, _: &Activate, cx| {
                    proj.protect.set(set.clone());
                    cx.dispatch_program_all(Msg::PackageEditor(Action::Sign(set.clone())));
                })
                .into_any()
            });

            let tier_cards = widget(
                Stack::row(0.)
                    .gap_step(gap::step::CONTROL)
                    .wrap(true)
                    .width(LengthSpec::Fill),
            )
            .children((
                tier_card(
                    ProtectionTier::Open,
                    ti::WORLD,
                    "pkgedit-tier-open-title",
                    "Open Share",
                    "pkgedit-tier-open-desc",
                    "Unsigned; anyone can open and edit everything",
                    open_btn,
                ),
                tier_card(
                    ProtectionTier::Standard,
                    ti::SHIELD_CHECK,
                    "pkgedit-tier-standard-title",
                    "Standard Publish",
                    "pkgedit-tier-standard-desc",
                    "Signed; protects package.toml while keeping styles remixable",
                    std_btn,
                ),
                tier_card(
                    ProtectionTier::Locked,
                    ti::LOCK,
                    "pkgedit-tier-locked-title",
                    "Locked Release",
                    "pkgedit-tier-locked-desc",
                    "Signed; locks manifest, styles & all assets read-only",
                    locked_btn,
                ),
            ));

            let other_signer_notice = (signed && !own).then(|| {
                widget(
                    Stack::row(0.)
                        .gap_step(gap::step::CONTROL)
                        .align(AlignSpec::Center)
                        .wrap(true),
                )
                .children((
                    kit::callout(Tone::Warning, ui.now_t("pkgedit-signed-other")),
                    widget(button(ui, "pkgedit-derive").kind(ButtonKind::Primary))
                        .on(move |_: &Activate| proj.derive_open.set(true)),
                ))
            });

            // ---- Collapsible Advanced Signing Options -----------------------
            let seal_tip = ui.now_t(match (signed, own) {
                (true, true) => "pkgedit-signed-own",
                (true, false) => "pkgedit-signed-other",
                _ => "pkgedit-seal-note",
            });
            let seal = rows::row(
                ui.now_t("pkgedit-seal-status"),
                (
                    widget(Stack::column(0.).grow(1.).shrink(1.))
                        .key("package-editor-seal")
                        .children(hint(crate::ui::plugin_view::integrity_label(
                            *ui, &view.seal,
                        ))),
                    kit::hint_mark(seal_tip),
                    own.then(|| {
                        widget(button(ui, "pkgedit-unseal"))
                            .key("package-editor-unseal")
                            .on_cx(send(|| Action::Unseal))
                    }),
                ),
            );
            let key_control = match (&view.key, view.key_checked) {
                (Some(fingerprint), _) => widget(
                    readable(fingerprint.clone()).style(Type::Caption.mono()),
                )
                .key("package-editor-key")
                .into_any(),
                (None, false) => natural(
                    widget(button(ui, "pkgedit-key-load"))
                        .key("package-editor-key-load")
                        .on_cx(send(|| Action::LoadKey)),
                ),
                (None, true) => natural(
                    widget(button(ui, "pkgedit-key-create"))
                        .key("package-editor-key-create")
                        .on_cx(send(|| Action::CreateKey)),
                ),
            };
            let key = rows::row(
                ui.now_t(match (&view.key, view.key_checked) {
                    (Some(_), _) => "pkgedit-key-fingerprint",
                    (None, true) => "pkgedit-key-none",
                    (None, false) => "pkgedit-key-title",
                }),
                (
                    widget(Stack::column(0.).grow(1.).shrink(1.)).children(key_control),
                    kit::hint_mark(ui.now_t("pkgedit-key-note")),
                ),
            );
            let protect: Option<AnyView> = (!signed).then(|| {
                let every = all_set.clone();
                let all_for_sign = all_set.clone();
                let boxes = local_paths
                    .iter()
                    .map(|path| {
                        let manifest = path == PACKAGE_MANIFEST;
                        let (bound, toggled) = (path.clone(), path.clone());
                        widget(Checkbox::new(path.clone(), manifest).disabled(manifest))
                            .key(node_key("package-editor-protect", path))
                            .bind(move |c: &mut Checkbox| {
                                let on = manifest || proj.protect.with(|p| p.contains(&bound));
                                if c.checked != on {
                                    c.checked = on;
                                }
                            })
                            .on(move |e: &ToggleChanged| {
                                proj.protect.update(|p| {
                                    if e.checked {
                                        p.insert(toggled.clone());
                                    } else {
                                        p.remove(&toggled);
                                    }
                                })
                            })
                            .into_any()
                    })
                    .collect::<Vec<_>>();
                let can_sign = view.key.is_some();
                rows::group(
                    ui.now_t("pkgedit-protect-title"),
                    (
                        kit::hint_mark(ui.now_t("pkgedit-protect")),
                        widget(tool(ti::CHECKS, ui.now_t("pkgedit-protect-all")))
                            .key("package-editor-protect-all")
                            .on(move |_: &Activate| proj.protect.set(every.clone())),
                        widget(tool(ti::SQUARE, ui.now_t("pkgedit-protect-none")))
                            .key("package-editor-protect-none")
                            .on(move |_: &Activate| proj.protect.set(BTreeSet::new())),
                    ),
                    (
                        widget(Stack::column(0.).gap_step(gap::step::HAIR)).children(boxes),
                        natural(
                            widget(button(ui, "pkgedit-sign").kind(ButtonKind::Primary))
                                .key("package-editor-sign")
                                .bind(move |b: &mut Button| b.disabled = !can_sign)
                                .on_cx(send(move || {
                                    Action::Sign(proj.protect.with_untracked(|p| {
                                        p.intersection(&all_for_sign).cloned().collect()
                                    }))
                                })),
                        ),
                    ),
                )
            });

            let adv_open = signal(is_developer);
            let adv_section = widget(
                Stack::column(0.)
                    .gap_step(gap::step::TIGHT)
                    .width(LengthSpec::Fill),
            )
            .children((
                disclosure_toggle(
                    tr_or(
                        ui,
                        "pkgedit-publish-advanced",
                        "Advanced Signing Options",
                    ),
                    adv_open,
                )
                .size(ControlSize::Small),
                collapse(
                    adv_open,
                    widget(
                        Stack::column(0.)
                            .gap_step(gap::step::CONTROL)
                            .width(LengthSpec::Fill),
                    )
                    .children((
                        rows::group(ui.now_t("pkgedit-signing-title"), (), (seal, key)),
                        protect,
                    )),
                ),
            ));

            let stage2 = rows::group(
                tr_or(
                    ui,
                    "pkgedit-publish-stage2",
                    "2. Distribution & Protection",
                ),
                (),
                (tier_cards, other_signer_notice, adv_section),
            );

            // ---- Stage 3: Primary Export .ntpkg button ----------------------
            let stage3 = rows::group(
                tr_or(ui, "pkgedit-publish-stage3", "3. Export Package"),
                kit::hint_mark(ui.now_t("pkgedit-intro")),
                natural(
                    widget(
                        Button::new(hinted(ui.now_t("pkgedit-export"), "Mod+E"))
                            .icon(ti::UPLOAD)
                            .kind(ButtonKind::Primary)
                            .size(ControlSize::Medium),
                    )
                    .key("package-editor-publish-export")
                    .on_cx(send(|| Action::Export)),
                ),
            );

            rows::form("package-editor-signing", (stage1, stage2, stage3))
        },
    )
    .into_any()
}
