//! Host-owned package, plugin consent, and review views rendered with NanaUI widgets.
use crate::msg::{PackageMsg, SkinMsg};
use crate::ui::kit::{self, Tone, Type, gap, icon, inset};
use crate::{
    msg::{FileTarget, Msg},
    ui::Ui,
};
use nana_ui::ButtonKind;
use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{
    AnyView, IntoView, Signal, dynamic, segmented_option, signal, widget,
};
use nana_ui::runtime::{
    Activate, Button, Checkbox, Dialog, DialogCloseRequested, IconButton, IconGlyph, ScrollAxes,
    ScrollView, SegmentedControl, SegmentedOptionChosen, Stack, Switch, Text, ToggleChanged,
};
use nana_ui_core::{AlignSpec, ControlSize, DialogSize, LengthSpec, SemanticColorRole};
use std::sync::Arc;

/// The script source shown for review before it is trusted.
const SOURCE_PREVIEW_H: f32 = 160.0;
/// A package's lead mark on its row.
const PACKAGE_TILE: f32 = 28.0;
/// The room a row's name and summary ask for before its actions take a
/// line of their own.
const IDENTITY_MIN: f32 = 200.0;

/// What a package's signature check found, as a line of copy.
pub fn integrity_label(
    ui: crate::ui::Stage,
    status: &Result<Option<nanatype_theme::SealStatus>, String>,
) -> String {
    match status {
        Ok(Some(s)) => format!(
            "{} · {} · {} {}",
            ui.now_t("package-signature-valid"),
            fingerprint(&s.fingerprint),
            s.protected.len(),
            ui.now_t("package-protected-files")
        ),
        Ok(None) => ui.now_t("package-unsigned"),
        Err(error) => format!("{}: {error}", ui.now_t("package-integrity-failed")),
    }
}

/// Where an installed package comes from, as the package lists show it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provenance {
    /// Shipped inside NanaType.
    Builtin,
    /// Imported from a file or folder; nothing vouches for its source.
    ThirdParty,
    /// Its seal no longer matches its files.
    Tampered,
}

impl Provenance {
    pub fn of(
        origin: &nanatype_theme::SkinOrigin,
        integrity: &Result<Option<nanatype_theme::SealStatus>, String>,
    ) -> Self {
        use nanatype_theme::SkinOrigin;
        match origin {
            SkinOrigin::Builtin => Self::Builtin,
            _ if integrity.is_err() => Self::Tampered,
            SkinOrigin::Directory(_) | SkinOrigin::Archive(_) => Self::ThirdParty,
        }
    }
}

/// The source badge: built-in, third-party, or the failed integrity check.
pub fn provenance_label(
    ui: crate::ui::Stage,
    provenance: Provenance,
    integrity: &Result<Option<nanatype_theme::SealStatus>, String>,
) -> String {
    match provenance {
        Provenance::Builtin => ui.now_t("package-source-builtin"),
        Provenance::ThirdParty => ui.now_t("package-source-third-party"),
        Provenance::Tampered => integrity_label(ui, integrity),
    }
}

pub fn fingerprint(hash: &str) -> String {
    hash.as_bytes()
        .chunks(8)
        .map(|b| String::from_utf8_lossy(b).into_owned())
        .collect::<Vec<_>>()
        .join(" ")
}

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

/// A row's icon action: `glyph`, named and tipped by `key`.
fn icon_action(
    ui: Ui,
    key: &str,
    glyph: nana_ui::runtime::Icon,
    msg: impl Fn() -> Msg + Send + 'static,
) -> AnyView {
    kit::icon_action(glyph, ui.now_t(key), true, msg)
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
                    .width(LengthSpec::Fill)
                    .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0))),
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

/// One installed package as a row of the list: what it is and where it comes
/// from on the left, what can be done with it at the top right (export,
/// remove, the on/off switch), and its credits folded away until `open` names it.
fn package_row(
    ui: Ui,
    row: &crate::plugins::PackageRow,
    on: bool,
    error: Option<&String>,
    validation_diags: &[crate::ui::scene::PackageDiagnostic],
    open: Signal<Vec<String>>,
) -> AnyView {
    use nanatype_theme::PackageCapability as Cap;
    let package = &row.manifest;
    let id = package.meta.id.clone();
    let name = nanatype_theme::localized(&package.meta.name, ui.locale.get_untracked().tag(), &id);
    let functional = package.capabilities.contains(&Cap::Script);
    let builtin = row.origin == nanatype_theme::SkinOrigin::Builtin;
    let glyph = if functional {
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
    let version = format!("{id} · {}", package.meta.version);

    let export = {
        let id = id.clone();
        icon_action(ui, "skins-export", ti::FILE_EXPORT, move || {
            Msg::Skin(SkinMsg::Export(id.clone()))
        })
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
        crate::ui::controls::confirm_icon(
            *ui,
            ti::TRASH,
            ui.now_t("packages-remove"),
            ui.tr("packages-remove-confirm", &[("name", name.as_str().into())]),
            ui.now_t("packages-remove"),
            move || Msg::Package(PackageMsg::Remove(remove_id.clone())),
        )
    };
    // Every package has the switch. Turning a functional one on asks for
    // the review, which grants the consent; until then the switch falls
    // back to off. The built-in package is always on.
    let toggle = {
        let id = id.clone();
        let label = ui.now_t(if on {
            "packages-disable"
        } else {
            "packages-enable"
        });
        widget(crate::ui::kit::compact_switch(on).accessible_name(label))
            .key(format!("package-review:{id}"))
            .bind(move |switch: &mut Switch| {
                ui.plugins.activation.with(|_| ());
                ui.plugins.activation_error.with(|_| ());
                switch.checked = on;
                switch.disabled = builtin || (!on && ui.plugins.activation_busy.get());
            })
            .on_cx(move |_, e: &ToggleChanged, cx| {
                if e.checked != on {
                    cx.dispatch_program_all(Msg::Package(PackageMsg::SetEnabled(
                        id.clone(),
                        e.checked,
                    )))
                }
            })
            .into_any()
    };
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
    list_entry(
        EntryHead {
            id,
            glyph,
            active: on,
            title: name,
            badges_and_tags: (kit::badge(source, source_tone), capabilities),
            subtitle: version,
        },
        (export, remove, toggle, fold),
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
                provided(ui, &package.meta.author),
                ui.now_t("package-created-at"),
                provided(ui, &package.created_at)
            ))),
            widget(caption(format!(
                "{}: {} · {}: {}",
                ui.now_t("package-license"),
                provided(ui, &package.meta.license),
                ui.now_t("package-licensed-to"),
                provided(ui, &package.licensed_to)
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
            ui,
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
        actions.push(icon_action(ui, key, glyph, move || {
            Msg::Sticker(StickerMsg::Download(preset))
        }));
    }
    if pack.phase.busy() {
        let root = pack.root.clone();
        actions.push(icon_action(ui, "common-cancel", ti::X, move || {
            Msg::Sticker(StickerMsg::Remove(root.clone()))
        }));
    } else if pack.phase != Phase::NotDownloaded {
        let root = pack.root.clone();
        actions.push(crate::ui::controls::confirm_icon(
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
                provided(ui, &pack.author),
                ui.now_t("package-license"),
                provided(ui, &pack.license)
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
                ui.settings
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
                    // On unless switched off; a script also needs its consent.
                    let on = !disabled_packages.contains(id)
                        && (!row
                            .manifest
                            .capabilities
                            .contains(&nanatype_theme::PackageCapability::Script)
                            || enabled_plugins.contains(id));
                    let pkg_diags = validation_diags.get(id).map(Vec::as_slice).unwrap_or(&[]);
                    filter.admits(on).then(|| {
                        (
                            package_row(ui, row, on, errors.get(id), pkg_diags, open),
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
        move || ui.plugin_commands.get(),
        move |cmds| {
            let mut buttons = Vec::new();
            for (id, list) in cmds.iter() {
                for command in list {
                    let id = id.clone();
                    let command_id = command.id.clone();
                    buttons.push(
                        widget(Button::new(command.label.clone()).size(ControlSize::Small))
                            .on_cx(move |_, _: &Activate, cx| {
                                cx.dispatch_program_all(Msg::Package(PackageMsg::PluginCommand {
                                    id: id.clone(),
                                    command: command_id.clone(),
                                }))
                            })
                            .into_any(),
                    );
                }
            }
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::CONTROL)
                    .wrap(true)
                    .with_layout(|l| l.row_gap = Some(LengthSpec::Px(gap::TIGHT))),
            )
            .children(buttons)
            .into_any()
        },
    );
    let panels = dynamic(
        move || {
            (
                ui.settings.with(|s| s.enabled_plugins.clone()),
                ui.external_templates.get(),
                ui.external_template_owners.get(),
                ui.skin.get(),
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
                    urls: ui.asset_urls.get(),
                    media: ui.media_scene,
                    lyrics: ui.lyrics_scene,
                    display: ui.display,
                    history: ui.history,
                    partner: ui.partner_scene,
                    size: signal(spec.default_size),
                    single_line: signal(false),
                    is_vertical: signal(false),
                    dialogue_source: crate::ui::dialogue::Source::Display,
                    script_package: Some(pkg.clone()),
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
        ui.plugin_commands
            .with(|c| c.values().any(|list| !list.is_empty()))
    };
    let has_panels = move || {
        let enabled = ui.settings.with(|s| s.enabled_plugins.clone());
        let templates = ui.external_templates.get();
        let owners = ui.external_template_owners.get();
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

/// Modal [`Dialog`] presenting plugin activation consent inside `settings_window`'s `OverlayHost`.
pub fn activation_dialog(ui: Ui) -> AnyView {
    let reviewing = move || {
        ui.plugins.activation.with(Option::is_some)
            || ui.plugins.activation_busy.get()
            || ui.plugins.activation_error.with(Option::is_some)
    };
    let body = widget(ScrollView::new(ScrollAxes::Vertical).with_layout(|l| {
        l.width = Some(LengthSpec::Fill);
        l.flex_grow = Some(1.0);
        l.flex_shrink = Some(1.0);
        l.min_width = Some(LengthSpec::Px(0.0));
        l.min_height = Some(LengthSpec::Px(0.0));
    }))
    .children(activation(ui));

    let close = widget(
        IconButton::new(ti::X, ui.now_t("packages-consent-cancel"))
            .kind(ButtonKind::Ghost)
            .size(ControlSize::Small)
            .with_tooltip(ui.now_t("packages-consent-cancel")),
    )
    .on_cx(|_, _: &Activate, cx| {
        cx.dispatch_program_all(Msg::Package(PackageMsg::CancelActivation));
    });

    widget(Dialog::new(ui.now_t("packages-consent-title")).size(DialogSize::capped(560.0, 88.0)))
        .key("plugin-activation-dialog")
        .title_icon(widget(
            IconGlyph::new(ti::SHIELD_CHECK)
                .size(icon::MD)
                .role(SemanticColorRole::Warning)
                .decorative(),
        ))
        .close_action(close)
        .body(body)
        .bind(move |d: &mut Dialog| {
            let title: Arc<str> = ui.now_t("packages-consent-title").into();
            if d.title != title {
                d.title = title;
            }
        })
        .open(reviewing)
        .on_cx(|_, _: &DialogCloseRequested, cx| {
            cx.dispatch_program_all(Msg::Package(PackageMsg::CancelActivation));
        })
        .into_any()
}

/// [`readable`] in the caption role.
fn caption(value: impl Into<String>) -> Text {
    readable(value)
        .style({
            let mut st = Type::Caption.style();
            kit::wrap_anywhere(&mut st);
            st
        })
        .color(SemanticColorRole::Muted)
}

fn provided(ui: Ui, text: &str) -> String {
    if text.is_empty() {
        ui.now_t("package-unspecified")
    } else {
        text.into()
    }
}
fn readable(value: impl Into<String>) -> Text {
    let mut text = Type::Body.text(value);
    kit::wrap_anywhere(&mut text.style);
    text
}
/// Every declared read with its owner, format, size, source, license and signature coverage.
fn reads(ui: Ui, data: &nanatype_theme::DataAccess) -> String {
    let rows: Vec<_> = data
        .disclosures()
        .map(|d| {
            format!(
                "• {} · {} · {} v{} · {} B\n  {}: {}\n  {}: {}\n  {}",
                d.id,
                d.owner,
                d.format.name(),
                d.format_version,
                d.bytes,
                ui.now_t("package-data-source"),
                d.source,
                ui.now_t("package-data-license"),
                d.license,
                ui.now_t(if d.protected {
                    "package-data-protected"
                } else {
                    "package-data-unprotected"
                }),
            )
        })
        .collect();
    if rows.is_empty() {
        ui.now_t("packages-consent-reads-none")
    } else {
        format!(
            "{}\n{}",
            ui.now_t("packages-consent-reads"),
            rows.join("\n")
        )
    }
}

/// Disclose statically extracted reactive state bindings and declared commands
/// so the consent prompt surfaces every UI and data extension the script exports.
fn script_exports(ui: Ui, review: &crate::plugins::ActivationReview) -> Option<String> {
    let mut parts = Vec::new();
    if !review.commands.is_empty() {
        parts.push(format!(
            "{}: {}",
            ui.now_t("packages-consent-commands"),
            review.commands.join(", ")
        ));
    }
    if !review.state_keys.is_empty() {
        parts.push(format!(
            "{}: {}",
            ui.now_t("packages-consent-bindings"),
            review.state_keys.join(", ")
        ));
    }
    (!parts.is_empty()).then(|| parts.join("\n"))
}
pub fn activation(ui: Ui) -> AnyView {
    let show_source = signal(false);
    dynamic(
        move || ui.plugins.activation.get(),
        move |review| {
            let Some(review) = review else {
                return dynamic(
                    move || {
                        (
                            ui.plugins.activation_busy.get(),
                            ui.plugins.activation_error.get(),
                        )
                    },
                    move |(busy, error)| {
                        if *busy || error.is_some() {
                            widget(kit::panel())
                                .key("plugin-activation-status")
                                .children((
                                    widget(readable(error.clone().unwrap_or_else(|| {
                                        ui.now_t("packages-consent-reviewing")
                                    })))
                                    .key("plugin-activation-message"),
                                    activation_cancel(ui),
                                ))
                                .into_any()
                        } else {
                            widget(Stack::column(0.)).into_any()
                        }
                    },
                )
                .into_any();
            };

            show_source.set(false);
            let is_truncated = review.source.chars().count() > 16000;
            let preview_source = if is_truncated {
                review.source.chars().take(16000).collect::<String>()
            } else {
                review.source.clone()
            };
            let full_source = review.source.clone();

            widget(kit::panel())
                .key("plugin-activation-review")
                .children((
                    widget(readable(format!(
                        "{} · {}\n{}: {}\n{}: {}\n{}: {}\n{}: {}",
                        review.id,
                        review.manifest.meta.version,
                        ui.now_t("package-author"),
                        provided(ui, &review.manifest.meta.author),
                        ui.now_t("package-created-at"),
                        provided(ui, &review.manifest.created_at),
                        ui.now_t("package-licensed-to"),
                        provided(ui, &review.manifest.licensed_to),
                        ui.now_t("package-license"),
                        provided(ui, &review.manifest.meta.license)
                    ))),
                    // Where it comes from, its seal, and the third-party warning.
                    (
                        widget(readable(provenance_label(
                            *ui,
                            Provenance::of(&review.origin, &Ok(None)),
                            &Ok(None),
                        ))),
                        review.integrity.is_some().then(|| {
                            widget(readable(integrity_label(
                                *ui,
                                &Ok(review.integrity.clone()),
                            )))
                        }),
                        matches!(
                            review.origin,
                            nanatype_theme::SkinOrigin::Directory(_)
                                | nanatype_theme::SkinOrigin::Archive(_)
                        )
                        .then(|| {
                            kit::callout(Tone::Warning, ui.now_t("package-third-party-warning"))
                        }),
                    ),
                    kit::callout(Tone::Warning, ui.now_t("packages-consent-risk")),
                    widget(readable(ui.now_t("packages-consent-data"))),
                    widget(readable(reads(ui, &review.data))).key("plugin-consent-reads"),
                    script_exports(ui, review)
                        .map(|text| widget(readable(text)).key("plugin-consent-exports")),
                    widget(Stack::column(0.0).gap_step(gap::step::TIGHT)).children((
                        widget(readable(format!(
                            "{}: {}",
                            ui.now_t("packages-location"),
                            review.location
                        ))),
                        widget(readable(format!(
                            "{}: {}",
                            ui.now_t("packages-script-entry"),
                            review.script_files.join(", ")
                        ))),
                        widget(readable(ui.now_t(
                            if review.integrity.as_ref().is_some_and(|seal| {
                                !review.script_files.is_empty()
                                    && review
                                        .script_files
                                        .iter()
                                        .all(|entry| seal.protected.contains(entry))
                            }) {
                                "packages-entry-protected"
                            } else {
                                "packages-entry-unprotected"
                            },
                        ))),
                        widget(readable(format!(
                            "{}: {}",
                            ui.now_t("packages-content-digest"),
                            fingerprint(&review.digest)
                        ))),
                    )),
                    widget(
                        Button::new(ui.now_t("packages-review-source"))
                            .kind(ButtonKind::Subtle)
                            .size(ControlSize::Small),
                    )
                    .visible(move || is_truncated && !show_source.get())
                    .on(move |_: &Activate| show_source.set(true)),
                    dynamic(
                        move || show_source.get(),
                        move |show| {
                            let text = if *show {
                                full_source.clone()
                            } else {
                                preview_source.clone()
                            };
                            widget({
                                let mut area = kit::text_area(text)
                                    .read_only(true)
                                    .height(SOURCE_PREVIEW_H);
                                crate::ui::mono(Arc::make_mut(&mut area.style.layout));
                                area
                            })
                            .key("plugin-source-code")
                        },
                    ),
                    widget(Stack::column(0.0).gap_step(gap::step::TIGHT)).children((
                        widget(caption(ui.now_t("packages-source-preview-limit")))
                            .visible(move || is_truncated && !show_source.get()),
                        widget(readable(ui.now_t("packages-consent-confirming")))
                            .visible(move || ui.plugins.activation_busy.get()),
                    )),
                    widget(Checkbox::new(ui.now_t("packages-source-trusted"), false))
                        .key("plugin-source-trusted")
                        .bind(move |s: &mut Checkbox| {
                            s.checked = ui.plugins.source_trusted.get();
                            s.disabled = ui.plugins.activation_busy.get();
                        })
                        .on(move |e: &ToggleChanged| ui.plugins.source_trusted.set(e.checked)),
                    widget(Stack::row(0.0).gap_step(gap::step::CONTROL).wrap(true)).children((
                        widget(
                            Button::new(ui.now_t("packages-consent-confirm"))
                                .size(ControlSize::Small)
                                .kind(ButtonKind::Primary),
                        )
                        .key("plugin-consent-confirm")
                        .bind(move |button: &mut Button| {
                            button.disabled =
                                !ui.plugins.source_trusted.get() || ui.plugins.activation_busy.get()
                        })
                        .on_cx(|_, _: &Activate, cx| {
                            cx.dispatch_program_all(Msg::Package(PackageMsg::ConfirmActivation))
                        }),
                        activation_cancel(ui),
                    )),
                ))
                .into_any()
        },
    )
    .into_any()
}

fn activation_cancel(ui: Ui) -> AnyView {
    widget(
        Button::new(ui.now_t("packages-consent-cancel"))
            .kind(ButtonKind::Ghost)
            .size(ControlSize::Small),
    )
    .key("plugin-consent-cancel")
    .on_cx(|_, _: &Activate, cx| {
        cx.dispatch_program_all(Msg::Package(PackageMsg::CancelActivation))
    })
    .into_any()
}
