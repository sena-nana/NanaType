//! Package catalogue listing, two-layer resource/script controls, stickers, and panels.
use super::provenance::{Provenance, integrity_label, provenance_label};
use super::{caption, icon_action, provided};
use crate::msg::{FileTarget, Msg, PackageMsg, SkinMsg};
use crate::ui::Ui;
use crate::ui::kit::{self, Tone, Type, gap, inset};
use nana_ui::ButtonKind;
use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{
    AnyView, IntoView, Signal, dynamic, segmented_option, signal, widget,
};
use nana_ui::runtime::{
    Activate, Button, IconButton, SegmentedControl, SegmentedOptionChosen, Stack, Switch, Text,
    ToggleChanged,
};
use nana_ui_core::{AlignSpec, ControlSize, LengthSpec, SemanticColorRole};
use std::sync::Arc;

/// A package's lead mark on its row.
const PACKAGE_TILE: f32 = 28.0;
/// The room a row's name and summary ask for before its actions take a
/// line of their own.
const IDENTITY_MIN: f32 = 200.0;

/// Which installed packages the Packages page lists.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PackageFilter {
    All,
    Enabled,
    Disabled,
}

impl PackageFilter {
    fn admits(self, on: bool) -> bool {
        match self {
            Self::All => true,
            Self::Enabled => on,
            Self::Disabled => !on,
        }
    }

    /// A collab sticker pack has no off switch: it is in use once
    /// downloaded, and otherwise only in the full list.
    fn admits_stickers(self, ready: bool) -> bool {
        match self {
            Self::All => true,
            Self::Enabled => ready,
            Self::Disabled => false,
        }
    }
}

/// The installed / enabled / disabled tabs over the package list.
fn filter_tabs(ui: Ui) -> AnyView {
    let tab = |filter: PackageFilter, key: &str| {
        segmented_option(ui.now_t(key))
            .selected(move || ui.settings_ui.packages_filter.get() == filter)
            .on(move |_: &SegmentedOptionChosen| ui.settings_ui.packages_filter.set(filter))
            .into_any()
    };
    widget(
        SegmentedControl::new()
            .size(ControlSize::Small)
            .label(ui.now_t("settings-packages")),
    )
    .children((
        tab(PackageFilter::All, "packages-installed"),
        tab(PackageFilter::Enabled, "packages-enabled"),
        tab(PackageFilter::Disabled, "packages-disabled"),
    ))
    .into_any()
}

/// The Packages page's header: the list's tabs, then import a package and
/// reload them all.
pub fn actions(ui: Ui) -> AnyView {
    kit::hstack((
        filter_tabs(ui),
        kit::tool(
            nana_ui::icons_tabler::REFRESH,
            ui.now_t("packages-refresh"),
            || Msg::Package(PackageMsg::Refresh),
        ),
        kit::tool(
            nana_ui::icons_tabler::DOWNLOAD,
            ui.now_t("packages-import"),
            || Msg::PickFile(FileTarget::ImportPackage),
        ),
    ))
}

struct EntryHead<B> {
    id: String,
    glyph: nana_ui::runtime::Icon,
    active: bool,
    title: String,
    badges_and_tags: B,
    subtitle: String,
}

fn list_entry<B: IntoView, A: IntoView, C: IntoView, D: IntoView>(
    head: EntryHead<B>,
    actions: A,
    callouts: C,
    is_open: impl Fn() -> bool + Send + 'static,
    details: D,
) -> AnyView {
    let EntryHead {
        id,
        glyph,
        active,
        title,
        badges_and_tags,
        subtitle,
    } = head;
    let identity = widget(
        Stack::row(0.0)
            .gap_step(gap::step::CONTROL)
            .align(AlignSpec::Center)
            .width(LengthSpec::Px(IDENTITY_MIN))
            .grow(1.0)
            .shrink(1.0)
            .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0))),
    )
    .children((
        kit::icon_tile(
            glyph,
            PACKAGE_TILE,
            if active { Tone::Accent } else { Tone::Neutral },
        ),
        widget(kit::grow_column_step(gap::step::HAIR)).children((
            // A long name is cut before the source badge and labels are.
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::TIGHT)
                    .align(AlignSpec::Center)
                    .wrap(true)
                    .width(LengthSpec::Fill)
                    .with_layout(|l| {
                        l.min_width = Some(LengthSpec::Px(0.0));
                        l.row_gap = Some(LengthSpec::Px(gap::TIGHT));
                    }),
            )
            .children((
                widget(Text::new(title).style({
                    let mut st = Type::Strong.one_line();
                    Arc::make_mut(&mut st.layout).flex_grow = Some(0.0);
                    st
                })),
                badges_and_tags,
            )),
            widget(
                Text::new(subtitle)
                    .style(Type::Caption.one_line())
                    .color(SemanticColorRole::Muted),
            ),
        )),
    ));
    let actions = widget(
        Stack::row(0.0)
            .gap_step(gap::step::TIGHT)
            .align(AlignSpec::Center)
            .wrap(true)
            .shrink(1.0)
            .with_layout(|l| {
                l.min_width = Some(LengthSpec::Px(0.0));
                l.row_gap = Some(LengthSpec::Px(gap::TIGHT));
            }),
    )
    .children(actions);
    let details = widget(Stack::column(0.0).gap_step(gap::step::TIGHT))
        .visible(is_open)
        .children(details);
    widget(
        Stack::column(0.0)
            .gap_step(gap::step::CONTROL)
            .padding_step(inset::step::CARD, inset::step::BAR_Y),
    )
    .key(id)
    .children((
        widget(
            Stack::row(0.0)
                .gap_step(gap::step::CONTROL)
                .align(AlignSpec::Center)
                .wrap(true)
                .width(LengthSpec::Fill)
                .with_layout(|l| l.row_gap = Some(LengthSpec::Px(gap::TIGHT))),
        )
        .children((identity, actions)),
        callouts,
        details,
    ))
    .into_any()
}

/// One installed package as a row of the list:
/// - Layer 1 (non-script capabilities): `resources_on` controlled by `disabled_packages`.
/// - Layer 2 (`Cap::Script`): `script_on` controlled by `enabled_plugins` + consent review.
fn package_row(
    ui: Ui,
    row: &crate::plugins::PackageRow,
    resources_on: bool,
    script_on: bool,
    error: Option<&String>,
    validation_diags: &[crate::ui::scene::PackageDiagnostic],
    open: Signal<Vec<String>>,
) -> AnyView {
    use nanatype_theme::PackageCapability as Cap;
    let package = &row.manifest;
    let id = package.meta.id.clone();
    let name = nanatype_theme::localized(&package.meta.name, ui.locale.get_untracked().tag(), &id);
    let has_script = package.capabilities.contains(&Cap::Script);
    let has_non_script = package.capabilities.iter().any(|c| *c != Cap::Script);
    let builtin = row.origin == nanatype_theme::SkinOrigin::Builtin;
    let glyph = if has_script {
        ti::CODE
    } else if package.capabilities.contains(&Cap::Skin) {
        ti::PALETTE
    } else {
        ti::PACKAGE
    };
    let provenance = Provenance::of(&row.origin, &row.integrity);
    let source_tone = match provenance {
        Provenance::Builtin => Tone::Success,
        Provenance::ThirdParty => Tone::Warning,
        Provenance::Tampered => Tone::Danger,
    };
    // The badge names the source in a word or two; why a seal failed is a
    // sentence, and goes under the row.
    let source = match provenance {
        Provenance::Tampered => ui.now_t("package-integrity-failed"),
        _ => provenance_label(*ui, provenance, &row.integrity),
    };
    let tampered = (provenance == Provenance::Tampered)
        .then(|| kit::callout(Tone::Danger, integrity_label(*ui, &row.integrity)));
    // What the package brings, one label per capability: a package may be
    // a skin, a sound pack and a script at once.
    let capabilities: Vec<AnyView> = package
        .capabilities
        .iter()
        .map(|cap| {
            widget(Stack::row(0.0).with_layout(|l| l.flex_shrink = Some(0.0)))
                .children(kit::tag(ui.now_t(match cap {
                    Cap::Skin => "packages-kind-skin",
                    Cap::Template => "packages-kind-template",
                    Cap::Resources => "packages-kind-resources",
                    Cap::Script => "packages-kind-function",
                    Cap::Sounds => "packages-kind-sounds",
                })))
                .into_any()
        })
        .collect();

    // Two-layer status badges clearly separating non-script resources from script consent/running.
    let resource_status_badge = has_non_script.then(|| {
        if resources_on {
            kit::badge(ui.now_t("packages-resources-enabled"), Tone::Success)
        } else {
            kit::badge(ui.now_t("packages-resources-disabled"), Tone::Neutral)
        }
    });
    let script_status_badge = has_script.then(|| {
        if script_on {
            kit::badge(ui.now_t("packages-script-running"), Tone::Success)
        } else {
            kit::badge(ui.now_t("packages-script-pending"), Tone::Warning)
        }
    });

    let version = format!("{id} · {}", package.meta.version);

    let export = {
        let id = id.clone();
        icon_action(
            ui.chrome_stage(),
            "skins-export",
            ti::FILE_EXPORT,
            move || Msg::Skin(SkinMsg::Export(id.clone())),
        )
    };
    // Removing is asked first: the icon is one slip away from the others.
    // The built-in package cannot go, and its button says so by being off.
    let remove = if builtin {
        widget(
            IconButton::new(ti::TRASH, ui.now_t("packages-remove"))
                .size(ControlSize::Small)
                .disabled(true),
        )
        .into_any()
    } else {
        let remove_id = id.clone();
        crate::ui::kit::confirm_icon(
            *ui,
            ti::TRASH,
            ui.now_t("packages-remove"),
            ui.tr("packages-remove-confirm", &[("name", name.as_str().into())]),
            ui.now_t("packages-remove"),
            move || Msg::Package(PackageMsg::Remove(remove_id.clone())),
        )
    };

    // Script consent & per-script stop toggle: independent of package non-script resources.
    let script_review_btn = (has_script && !script_on).then(|| {
        let id = id.clone();
        widget(
            Button::new(ui.now_t("packages-script-review"))
                .kind(ButtonKind::Subtle)
                .size(ControlSize::Small),
        )
        .key(format!("package-review:{id}"))
        .bind(move |button: &mut Button| {
            ui.plugins.activation.with(|_| ());
            ui.plugins.activation_error.with(|_| ());
            button.disabled = builtin || ui.plugins.activation_busy.get();
        })
        .on_cx(move |_, _: &Activate, cx| {
            cx.dispatch_program_all(Msg::Package(PackageMsg::RequestActivation(id.clone())))
        })
        .into_any()
    });
    let script_toggle = (has_script && script_on).then(|| {
        let id = id.clone();
        let label = ui.now_t("packages-script-disable");
        widget(crate::ui::kit::compact_switch(true).accessible_name(label))
            .key(format!("package-script:{id}"))
            .bind(move |switch: &mut Switch| {
                switch.checked = true;
                switch.disabled = builtin;
            })
            .on_cx(move |_, e: &ToggleChanged, cx| {
                if !e.checked {
                    cx.dispatch_program_all(Msg::Package(PackageMsg::SetScriptEnabled(
                        id.clone(),
                        false,
                    )))
                }
            })
            .into_any()
    });

    // Package resources switch: controls `disabled_packages` independently for non-script
    // capabilities.
    let resources_toggle = has_non_script.then(|| {
        let id = id.clone();
        let label = ui.now_t(if resources_on {
            "packages-disable"
        } else {
            "packages-enable"
        });
        widget(crate::ui::kit::compact_switch(resources_on).accessible_name(label))
            .key(format!("package-resources:{id}"))
            .bind(move |switch: &mut Switch| {
                switch.checked = resources_on;
                switch.disabled = builtin;
            })
            .on_cx(move |_, e: &ToggleChanged, cx| {
                if e.checked != resources_on {
                    cx.dispatch_program_all(Msg::Package(PackageMsg::SetEnabled(
                        id.clone(),
                        e.checked,
                    )))
                }
            })
            .into_any()
    });

    let is_open = {
        let id = id.clone();
        move || open.with(|o| o.contains(&id))
    };
    let fold = fold_button(ui, &id, open, is_open.clone());

    let third_party = (provenance == Provenance::ThirdParty)
        .then(|| kit::callout(Tone::Warning, ui.now_t("package-third-party-warning")));
    let dependencies = (!package.dependencies.is_empty()).then(|| {
        widget(caption(format!(
            "{}: {}",
            ui.now_t("packages-dependencies"),
            package
                .dependencies
                .iter()
                .map(|(id, version)| format!("{id}@{version}"))
                .collect::<Vec<_>>()
                .join(", ")
        )))
    });
    let row_active = if has_non_script {
        resources_on
    } else {
        script_on
    };
    list_entry(
        EntryHead {
            id,
            glyph,
            active: row_active,
            title: name,
            badges_and_tags: (
                kit::badge(source, source_tone),
                resource_status_badge,
                script_status_badge,
                capabilities,
            ),
            subtitle: version,
        },
        (
            export,
            remove,
            script_review_btn,
            script_toggle,
            resources_toggle,
            fold,
        ),
        (
            tampered,
            error.map(|e| kit::callout(Tone::Danger, e.clone())),
            validation_diags
                .iter()
                .map(|diag| {
                    let tone = match diag.severity {
                        crate::ui::scene::PackageDiagSeverity::Error => Tone::Danger,
                        crate::ui::scene::PackageDiagSeverity::Warning => Tone::Warning,
                    };
                    kit::callout(tone, diag.message.clone())
                })
                .collect::<Vec<_>>(),
        ),
        is_open,
        (
            widget(caption(format!(
                "{}: {} · {}: {}",
                ui.now_t("package-author"),
                provided(ui.chrome_stage(), &package.meta.author),
                ui.now_t("package-created-at"),
                provided(ui.chrome_stage(), &package.created_at)
            ))),
            widget(caption(format!(
                "{}: {} · {}: {}",
                ui.now_t("package-license"),
                provided(ui.chrome_stage(), &package.meta.license),
                ui.now_t("package-licensed-to"),
                provided(ui.chrome_stage(), &package.licensed_to)
            ))),
            dependencies,
            third_party,
        ),
    )
}

/// What a sticker pack is doing, in a few words.
pub(crate) fn sticker_status(ui: Ui, pack: &crate::stickers::PackRow) -> String {
    use crate::stickers::Phase;
    let progress = |key: &str, done: usize, total: usize| {
        ui.tr(
            key,
            &[
                ("done", (done as u64).into()),
                ("total", (total as u64).into()),
            ],
        )
    };
    match &pack.phase {
        Phase::NotDownloaded => ui.now_t("stickers-not-downloaded"),
        Phase::Downloading(done, total) => progress("stickers-downloading", *done, *total),
        Phase::Processing(done, total) => progress("stickers-processing", *done, *total),
        Phase::Ready => ui.tr("stickers-ready", &[("count", (pack.count as u64).into())]),
        Phase::Failed(error) => ui.tr("stickers-failed", &[("message", error.clone().into())]),
    }
}

/// A collab sticker pack (one NanaType downloads from its partner project on
/// request) as a row of the package list, laid out like an installed
/// package: download it, open its repository, remove it, and its credits
/// folded away until `open` names it.
fn sticker_row(ui: Ui, pack: &crate::stickers::PackRow, open: Signal<Vec<String>>) -> AnyView {
    use crate::msg::StickerMsg;
    use crate::stickers::Phase;
    let Some(preset) = pack.preset else {
        return widget(Stack::column(0.0)).into_any();
    };
    let id = format!("stickers:{}", preset.id());
    let name = ui.now_t(preset.title_key());
    let ready = pack.phase == Phase::Ready;
    let failed = match &pack.phase {
        Phase::Failed(error) => Some(error.clone()),
        _ => None,
    };
    // The failure is a sentence, and goes under the row.
    let summary = if failed.is_some() {
        preset.id().to_owned()
    } else {
        format!("{} · {}", preset.id(), sticker_status(ui, pack))
    };
    let mut actions = Vec::new();
    if pack
        .repository
        .as_deref()
        .is_some_and(|url| url.starts_with("https://"))
    {
        let root = pack.root.clone();
        actions.push(icon_action(
            ui.chrome_stage(),
            "stickers-repository",
            ti::EXTERNAL_LINK,
            move || Msg::Sticker(StickerMsg::Repository(root.clone())),
        ));
    }
    if !pack.phase.busy() && !ready {
        let (key, glyph) = if pack.phase == Phase::NotDownloaded {
            ("stickers-download", ti::CLOUD_DOWNLOAD)
        } else {
            ("stickers-retry", ti::REFRESH)
        };
        actions.push(icon_action(ui.chrome_stage(), key, glyph, move || {
            Msg::Sticker(StickerMsg::Download(preset))
        }));
    }
    if pack.phase.busy() {
        let root = pack.root.clone();
        actions.push(icon_action(
            ui.chrome_stage(),
            "common-cancel",
            ti::X,
            move || Msg::Sticker(StickerMsg::Remove(root.clone())),
        ));
    } else if pack.phase != Phase::NotDownloaded {
        let root = pack.root.clone();
        actions.push(crate::ui::kit::confirm_icon(
            *ui,
            ti::TRASH,
            ui.now_t("packages-remove"),
            ui.tr("packages-remove-confirm", &[("name", name.as_str().into())]),
            ui.now_t("packages-remove"),
            move || Msg::Sticker(StickerMsg::Remove(root.clone())),
        ));
    }
    let is_open = {
        let id = id.clone();
        move || open.with(|o| o.contains(&id))
    };
    actions.push(fold_button(ui, &id, open, is_open.clone()));
    let location = (pack.phase != Phase::NotDownloaded).then(|| {
        widget(caption(format!(
            "{}: {}",
            ui.now_t("packages-location"),
            pack.root.display()
        )))
    });
    list_entry(
        EntryHead {
            id,
            glyph: ti::MOOD_SMILE,
            active: ready,
            title: name,
            badges_and_tags: (
                kit::badge(ui.now_t("package-source-collab"), Tone::Accent),
                widget(Stack::row(0.0).with_layout(|l| l.flex_shrink = Some(0.0)))
                    .children(kit::tag(ui.now_t("packages-kind-stickers"))),
            ),
            subtitle: summary,
        },
        actions,
        failed.map(|e| {
            kit::callout(
                Tone::Danger,
                ui.tr("stickers-failed", &[("message", e.into())]),
            )
        }),
        is_open,
        (
            widget(caption(format!(
                "{}: {} · {}: {}",
                ui.now_t("package-author"),
                provided(ui.chrome_stage(), &pack.author),
                ui.now_t("package-license"),
                provided(ui.chrome_stage(), &pack.license)
            ))),
            location,
        ),
    )
}

/// The chevron that shows or folds a row's credits; `open` keeps which
/// rows are showing them.
fn fold_button(
    ui: Ui,
    id: &str,
    open: Signal<Vec<String>>,
    shown: impl Fn() -> bool + Clone + Send + 'static,
) -> AnyView {
    let id = id.to_owned();
    widget(
        IconButton::new(ti::CHEVRON_DOWN, ui.now_t("packages-details"))
            .size(ControlSize::Small)
            .with_tooltip(ui.now_t("packages-details")),
    )
    .key(format!("package-details:{id}"))
    .bind(move |b: &mut IconButton| {
        let open = shown();
        b.selected = open;
        b.icon = if open {
            ti::CHEVRON_UP
        } else {
            ti::CHEVRON_DOWN
        };
    })
    .on(move |_: &Activate| {
        open.update(|o| match o.iter().position(|p| *p == id) {
            Some(at) => {
                o.remove(at);
            }
            None => o.push(id.clone()),
        })
    })
    .into_any()
}

pub fn settings(ui: Ui) -> AnyView {
    let chrome = ui.chrome_stage();
    let plugins_stage = ui.plugin_stage();
    let scene_stage = ui.scene_stage();
    let display_stage = ui.display_stage();
    // Which rows show their credits; kept here so a reload of the list (a
    // setting changed, a download moved on) leaves them as they were.
    let open: Signal<Vec<String>> = signal(Vec::new());
    let import_banner = dynamic(
        move || ui.plugins.import_diagnostic.get(),
        move |diag| {
            diag.as_ref()
                .map(|msg| kit::callout(Tone::Danger, msg.clone()))
        },
    );
    let packages = dynamic(
        move || {
            (
                ui.plugins.packages.get(),
                chrome
                    .settings
                    .with(|s| (s.disabled_packages.clone(), s.enabled_plugins.clone())),
                ui.plugins.errors.get(),
                ui.plugins.validation_diagnostics.get(),
                ui.settings_ui.packages_filter.get(),
                ui.media.sticker_packs.get(),
            )
        },
        move |(
            rows,
            (disabled_packages, enabled_plugins),
            errors,
            validation_diags,
            filter,
            stickers,
        )| {
            let collab: Vec<_> = stickers.iter().filter(|p| p.preset.is_some()).collect();
            if rows.is_empty() && collab.is_empty() {
                return kit::empty_state::<Msg>(ui.now_t("packages-none"), None);
            }
            let rows = rows
                .iter()
                .filter_map(|row| {
                    let id = &row.manifest.meta.id;
                    let has_script = row
                        .manifest
                        .capabilities
                        .contains(&nanatype_theme::PackageCapability::Script);
                    let has_non_script = row
                        .manifest
                        .capabilities
                        .iter()
                        .any(|c| *c != nanatype_theme::PackageCapability::Script);
                    let resources_on = !disabled_packages.contains(id);
                    let script_on = has_script && resources_on && enabled_plugins.contains(id);
                    let active = if has_non_script {
                        resources_on
                    } else {
                        script_on
                    };
                    let pkg_diags = validation_diags.get(id).map(Vec::as_slice).unwrap_or(&[]);
                    filter.admits(active).then(|| {
                        (
                            package_row(
                                ui,
                                row,
                                resources_on,
                                script_on,
                                errors.get(id),
                                pkg_diags,
                                open,
                            ),
                            None,
                        )
                    })
                })
                .chain(
                    collab
                        .into_iter()
                        .filter(|pack| {
                            filter.admits_stickers(pack.phase == crate::stickers::Phase::Ready)
                        })
                        .map(|pack| (sticker_row(ui, pack, open), None)),
                )
                .collect::<Vec<_>>();
            if rows.is_empty() {
                return kit::empty_state::<Msg>(ui.now_t("packages-none-filtered"), None);
            }
            kit::section_titled(None, rows)
        },
    );
    let commands = dynamic(
        move || {
            (
                plugins_stage.commands.get(),
                chrome.locale.get(),
                ui.plugins.packages.get(),
            )
        },
        move |(cmds, locale, packages)| {
            let tag = locale.tag();
            let mut groups = Vec::new();
            for (id, list) in cmds.iter() {
                if list.is_empty() {
                    continue;
                }
                let owner_name = packages
                    .iter()
                    .find(|p| &p.manifest.meta.id == id)
                    .map(|p| nanatype_theme::localized(&p.manifest.meta.name, tag, id))
                    .unwrap_or_else(|| id.clone());
                let buttons: Vec<AnyView> = list
                    .iter()
                    .map(|command| {
                        let id = id.clone();
                        let command_id = command.id.clone();
                        let label = nanatype_theme::localized(&command.label, tag, &command.id);
                        widget(Button::new(label).size(ControlSize::Small))
                            .on_cx(move |_, _: &Activate, cx| {
                                cx.dispatch_program_all(Msg::Package(PackageMsg::PluginCommand {
                                    id: id.clone(),
                                    command: command_id.clone(),
                                }))
                            })
                            .into_any()
                    })
                    .collect();
                groups.push(
                    widget(Stack::column(0.0).gap_step(gap::step::TIGHT))
                        .key(format!("plugin-commands:{id}"))
                        .children((
                            widget(caption(owner_name)),
                            widget(
                                Stack::row(0.0)
                                    .gap_step(gap::step::CONTROL)
                                    .wrap(true)
                                    .with_layout(|l| l.row_gap = Some(LengthSpec::Px(gap::TIGHT))),
                            )
                            .children(buttons),
                        ))
                        .into_any(),
                );
            }
            widget(Stack::column(0.0).gap_step(gap::step::CONTROL))
                .children(groups)
                .into_any()
        },
    );
    let panels = dynamic(
        move || {
            (
                chrome.settings.with(|s| s.enabled_plugins.clone()),
                scene_stage.external_templates.get(),
                scene_stage.external_template_owners.get(),
                display_stage.skin.get(),
            )
        },
        move |(enabled, templates, owners, skin)| {
            let mut views = Vec::new();
            for (tmpl_id, spec) in templates.iter() {
                if nanatype_theme::builtin_templates().contains_key(tmpl_id) {
                    continue;
                }
                let Some(pkg) = owners.get(tmpl_id) else {
                    continue;
                };
                if !enabled.contains(pkg) {
                    continue;
                }
                let params: std::collections::BTreeMap<String, nanatype_model::ParamValue> = spec
                    .params
                    .iter()
                    .filter_map(|(k, p)| Some((k.clone(), p.default.clone()?)))
                    .collect();
                let scene = crate::ui::scene::render_scene(crate::ui::scene::SceneInput {
                    stage: *ui,
                    skin: skin.clone(),
                    template: Arc::new(spec.clone()),
                    params: Arc::new(params),
                    urls: display_stage.asset_urls.get(),
                    media: scene_stage.media_scene,
                    lyrics: scene_stage.lyrics_scene,
                    display: display_stage.display,
                    history: ui.history,
                    size: signal(spec.default_size),
                    single_line: signal(false),
                    is_vertical: signal(false),
                    dialogue_source: crate::ui::dialogue::Source::Display,
                    script_package: Some(pkg.clone()),
                    force_universal: false,
                });
                views.push(
                    widget(kit::panel())
                        .key(format!("plugin-panel:{pkg}:{tmpl_id}"))
                        .children(scene)
                        .into_any(),
                );
            }
            widget(Stack::column(0.0).gap_step(gap::step::CONTROL))
                .children(views)
                .into_any()
        },
    );
    // Sections with nothing in them take no room, so the page keeps one
    // rhythm whichever are showing.
    let has_commands = move || {
        plugins_stage
            .commands
            .with(|c| c.values().any(|list| !list.is_empty()))
    };
    let has_panels = move || {
        let enabled = chrome.settings.with(|s| s.enabled_plugins.clone());
        let templates = scene_stage.external_templates.get();
        let owners = scene_stage.external_template_owners.get();
        templates.keys().any(|tmpl_id| {
            !nanatype_theme::builtin_templates().contains_key(tmpl_id)
                && owners.get(tmpl_id).is_some_and(|pkg| enabled.contains(pkg))
        })
    };
    kit::sections((
        widget(Stack::column(0.0))
            .visible(move || ui.plugins.import_diagnostic.with(Option::is_some))
            .children(import_banner),
        packages,
        widget(Stack::column(0.0))
            .visible(has_commands)
            .children(commands),
        widget(Stack::column(0.0))
            .visible(has_panels)
            .children(panels),
    ))
}
