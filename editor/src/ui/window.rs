//! The editor's one window: the launcher until a project is open, then the
//! editor filling the window. Toasts sit in its corner.

use nana_ui::runtime::view::{AnyView, EntityRef, IntoView, Signal, dynamic, signal, widget};
use nana_ui::runtime::{
    Activate, Button, Chip, ScrollAxes, ScrollView, Stack, TextChanged, ToastStack,
};
use nana_ui::{ButtonKind, icons_tabler as ti};
use nana_ui_core::ControlSize;
use nana_ui_core::{AlignSpec, LengthSpec, SemanticColorRole};
use nanatype_theme::editor::ProjectKind;
use nanatype_theme::{PackageCapability, SkinOrigin};

use super::Ui;
use super::kit::{Type, gap, inset};
use super::views::{WizardState, kind_key, tr_or};
use crate::msg::Msg;

/// The launcher's page, at most this wide.
const PAGE_MAX_W: f32 = 1120.0;
/// The start panel beside the grids.
const START_W: f32 = 300.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PackageFilter {
    All,
    Skin,
    Sounds,
    Resources,
    Developer,
}

impl PackageFilter {
    fn matches(self, kind: ProjectKind) -> bool {
        match self {
            Self::All => true,
            Self::Skin => kind == ProjectKind::Skin,
            Self::Sounds => kind == ProjectKind::Sounds,
            Self::Resources => kind == ProjectKind::Resources,
            Self::Developer => matches!(kind, ProjectKind::Lua | ProjectKind::Mixed),
        }
    }
}

pub fn editor_window(ui: Ui, toasts: EntityRef<ToastStack>) -> impl IntoView {
    let body = dynamic(
        move || {
            let proj = ui.project.get();
            (
                proj.id,
                proj.package_editor.with(Option::is_some),
                ui.locale.get(),
            )
        },
        move |(_, editing, _)| {
            if *editing {
                return super::views::editor(ui);
            }
            let wizard = signal(WizardState::default());
            widget(ScrollView::new(ScrollAxes::Vertical).with_layout(|l| {
                l.flex_grow = Some(1.0);
                l.flex_shrink = Some(1.0);
                l.height = Some(LengthSpec::Px(0.0));
                l.min_height = Some(LengthSpec::Px(0.0));
            }))
            .children(
                widget(
                    Stack::column(0.0)
                        .width(LengthSpec::Fill)
                        .align(AlignSpec::Center)
                        .padding_step(inset::step::PAGE, inset::step::PAGE),
                )
                .children(
                    widget(
                        Stack::column(0.0)
                            .gap_step(gap::step::GROUP)
                            .max_width(PAGE_MAX_W)
                            .width(LengthSpec::Fill),
                    )
                    .children((
                        header(ui),
                        widget(
                            Stack::row(0.0)
                                .gap_step(gap::step::GROUP)
                                .align(AlignSpec::Start)
                                .wrap(true)
                                .width(LengthSpec::Fill),
                        )
                        .children((
                            widget(Stack::column(0.0).width(LengthSpec::Px(START_W)).shrink(0.))
                                .children(super::views::launcher_with_wizard(ui, wizard)),
                            widget(
                                Stack::column(0.0)
                                    .gap_step(gap::step::GROUP)
                                    .width(LengthSpec::Px(0.))
                                    .grow(1.)
                                    .shrink(1.)
                                    .min_width(LengthSpec::Px(super::views::CARD_W)),
                            )
                            .children((
                                widget(Stack::column(0.).gap_step(gap::step::CONTROL)).children((
                                    Type::Overline.view(ui.now_t("pkgedit-drafts")),
                                    super::views::drafts(ui),
                                )),
                                installed(ui, wizard),
                            )),
                        )),
                        data_dir(ui),
                    )),
                ),
            )
            .into_any()
        },
    )
    .grow();
    let nine_slice_overlay = dynamic(
        move || ui.project.get().id,
        move |_| super::nine_slice::modal(ui),
    );
    let root = widget(
        Stack::fill_column(0.0)
            .surface(SemanticColorRole::Background)
            .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0))),
    )
    .children((body, super::canvas_controls::overlay(ui), nine_slice_overlay));
    super::feedback::with_toasts(root, toasts)
}

/// What this program is.
fn header(ui: Ui) -> AnyView {
    widget(Stack::column(0.0).gap_step(gap::step::TIGHT))
        .children((
            Type::PageTitle.view(ui.now_t("editor-app-title")),
            widget(Type::Caption.text(ui.now_t("editor-app-subtitle"))),
        ))
        .into_any()
}

/// Whose packages it reads.
fn data_dir(ui: Ui) -> AnyView {
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::CONTROL)
            .align(AlignSpec::Center)
            .wrap(true),
    )
    .children((
        widget(
            Type::Caption.text(
                ui.tr(
                    "editor-data-dir",
                    &[(
                        "path",
                        ui.global
                            .data_dir
                            .with_untracked(|d| d.display().to_string())
                            .into(),
                    )],
                ),
            ),
        ),
        widget(
            Button::new(ui.now_t("editor-data-dir-open"))
                .kind(ButtonKind::Text)
                .size(ControlSize::Small),
        )
        .on_cx(move |_, _: &Activate, cx| {
            cx.dispatch_program_all(Msg::OpenFolder(ui.global.data_dir.get_untracked()));
        }),
    ))
    .into_any()
}

/// NanaType's installed packages grouped into My Packages and Built-in Skins.
fn installed(ui: Ui, wizard: Signal<WizardState>) -> AnyView {
    let query = signal(String::new());
    let filter = signal(PackageFilter::All);

    let filter_chips = dynamic(
        move || filter.get(),
        move |active| {
            let options = [
                (
                    PackageFilter::All,
                    tr_or(ui, "pkgedit-launcher-filter-all", "All"),
                ),
                (PackageFilter::Skin, ui.now_t("pkgedit-kind-skin")),
                (PackageFilter::Sounds, ui.now_t("pkgedit-kind-sounds")),
                (PackageFilter::Resources, ui.now_t("pkgedit-kind-resources")),
                (PackageFilter::Developer, ui.now_t("pkgedit-kind-mixed")),
            ];
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::HAIR)
                    .wrap(true)
                    .align(AlignSpec::Center),
            )
            .children(
                options
                    .into_iter()
                    .map(|(which, label)| {
                        widget(
                            Chip::new(label)
                                .selected(*active == which)
                                .size(ControlSize::Small),
                        )
                        .key(format!("launcher-filter-{which:?}"))
                        .on(move |_: &Activate| filter.set(which))
                        .into_any()
                    })
                    .collect::<Vec<_>>(),
            )
            .into_any()
        },
    );

    let rows = dynamic(
        move || (ui.global.packages.get(), query.get(), filter.get()),
        move |(rows, search, active_filter)| {
            if rows.is_empty() {
                return super::kit::empty_state(
                    ui.now_t("packages-none"),
                    Some((
                        ui.now_t("packages-refresh"),
                        Box::new(|| Msg::RefreshPackages),
                    )),
                );
            }
            let locale = ui.locale.get_untracked();
            let q = search.trim().to_lowercase();
            let filtered: Vec<_> = rows
                .iter()
                .filter(|row| {
                    let kind = ProjectKind::of(&row.manifest);
                    if !active_filter.matches(kind) {
                        return false;
                    }
                    if q.is_empty() {
                        return true;
                    }
                    let id = row.manifest.meta.id.to_lowercase();
                    let name = nanatype_theme::localized(
                        &row.manifest.meta.name,
                        locale.tag(),
                        &row.manifest.meta.id,
                    )
                    .to_lowercase();
                    let tags_match = row
                        .manifest
                        .meta
                        .tags
                        .iter()
                        .any(|t| t.to_lowercase().contains(&q));
                    id.contains(&q) || name.contains(&q) || tags_match
                })
                .collect();

            if filtered.is_empty() {
                return super::controls::hint(tr_or(
                    ui,
                    "pkgedit-launcher-no-matches",
                    "No installed packages match your filter.",
                ));
            }

            let make_card = |row: &nanatype_frame::packages::PackageRow| {
                let id = row.manifest.meta.id.clone();
                let builtin = matches!(row.origin, SkinOrigin::Builtin);
                let is_skin = row
                    .manifest
                    .capabilities
                    .contains(&PackageCapability::Skin);
                let kind_label = ui.now_t(kind_key(ProjectKind::of(&row.manifest)));
                let source = super::plugin_view::provenance_label(
                    *ui,
                    super::plugin_view::Provenance::of(&row.origin, &row.integrity),
                    &row.integrity,
                );
                let name = nanatype_theme::localized(&row.manifest.meta.name, locale.tag(), &id);
                let caption = format!("{} · {kind_label} · {source}", row.manifest.meta.version);
                let derive_id = id.clone();
                let create_from = is_skin.then(|| {
                    widget(
                        Button::new(tr_or(
                            ui,
                            "pkgedit-launcher-create-from",
                            "Create from this…",
                        ))
                        .icon(ti::SPARKLES)
                        .kind(ButtonKind::Ghost)
                        .size(ControlSize::Small),
                    )
                    .key(format!("package-create-from:{id}"))
                    .on(move |_: &Activate| {
                        wizard.update(|w| w.open_from_skin(&derive_id));
                    })
                });
                super::views::card(
                    format!("editor-package:{id}"),
                    if builtin { ti::PACKAGE } else { ti::BOX },
                    name,
                    caption,
                    (super::views::package_actions(ui, &id, builtin), create_from),
                )
            };

            let my_cards: Vec<AnyView> = filtered
                .iter()
                .filter(|r| !matches!(r.origin, SkinOrigin::Builtin))
                .map(|r| make_card(r))
                .collect();
            let builtin_cards: Vec<AnyView> = filtered
                .iter()
                .filter(|r| matches!(r.origin, SkinOrigin::Builtin))
                .map(|r| make_card(r))
                .collect();

            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::GROUP)
                    .width(LengthSpec::Fill),
            )
            .children((
                (!my_cards.is_empty()).then(|| {
                    widget(
                        Stack::column(0.0)
                            .gap_step(gap::step::TIGHT)
                            .width(LengthSpec::Fill),
                    )
                    .children((
                        Type::Label.view(tr_or(
                            ui,
                            "pkgedit-launcher-my-packages",
                            "My Packages",
                        )),
                        super::views::grid(my_cards),
                    ))
                }),
                (!builtin_cards.is_empty()).then(|| {
                    widget(
                        Stack::column(0.0)
                            .gap_step(gap::step::TIGHT)
                            .width(LengthSpec::Fill),
                    )
                    .children((
                        Type::Label.view(tr_or(
                            ui,
                            "pkgedit-launcher-builtin-skins",
                            "Built-in Skins",
                        )),
                        super::views::grid(builtin_cards),
                    ))
                }),
            ))
            .into_any()
        },
    );

    widget(
        Stack::column(0.0)
            .gap_step(gap::step::CONTROL)
            .width(LengthSpec::Fill),
    )
    .children((
        widget(
            Stack::row(0.0)
                .gap_step(gap::step::CONTROL)
                .width(LengthSpec::Fill)
                .align(AlignSpec::Center)
                .wrap(true),
        )
        .children((
            widget(super::kit::grow_column(0.0))
                .children(Type::Overline.view(ui.now_t("packages-installed"))),
            super::views::input_box(
                200.0,
                widget(
                    super::kit::text_input(query.get_untracked())
                        .placeholder(tr_or(
                            ui,
                            "pkgedit-launcher-search",
                            "Search installed packages…",
                        ))
                        .label(tr_or(
                            ui,
                            "pkgedit-launcher-search",
                            "Search installed packages…",
                        ))
                        .size(ControlSize::Small),
                )
                .key("launcher-package-search")
                .on(move |e: &TextChanged| query.set(e.value.to_string())),
            ),
            super::kit::button(ui.now_t("packages-refresh"), || Msg::RefreshPackages),
        )),
        filter_chips,
        rows,
    ))
    .into_any()
}
