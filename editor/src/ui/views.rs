//! Shared pieces of the editor's views, the launcher, and the 2-step New
//! Package Wizard. The editor itself is laid out in [`super::shell`]; each
//! workspace lives in [`super::modes`].
use crate::msg::{FileTarget, Msg};
use crate::session::{Action, EditorView};
use crate::ui::Ui;
use crate::ui::controls::{confirm, hint, label};
use crate::ui::kit::{self, Tone, Type, gap, inset};
use nana_ui::ButtonKind;
use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{
    AnyView, IntoView, Signal, collapse, disclosure_toggle, dynamic, segmented_option, signal,
    widget,
};
use nana_ui::runtime::{
    Activate, Button, Dialog, DialogToggled, OverlayHost, ScrollAxes, ScrollView, SegmentedControl,
    Select, SelectChanged, SelectOption, Stack, Text, TextChanged, ViewContext,
};
use nana_ui_core::{AlignSpec, ControlSize, DialogSize, LengthSpec, RadiusTier, SemanticColorRole};
use nanatype_theme::editor::{
    CURATED_SKIN_TEMPLATES, DraftOrigin, ProjectKind, SkinStart, generate_package_id,
};
use std::sync::Arc;

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"._-".contains(&c))
        && id.bytes().next().is_some_and(|b| b.is_ascii_alphanumeric())
        && !id.ends_with('.')
        && nanatype_theme::clean_path(id).is_ok()
}

/// The least room the source editor keeps.
pub(crate) const SOURCE_MIN_H: f32 = 160.0;
/// A form's multi-line value.
pub(crate) const FORM_TEXT_H: f32 = 72.0;

pub(crate) type Search = (Signal<String>, Signal<usize>);

/// Translate `key`, falling back to `fallback` if not yet in the active FTL.
pub(crate) fn tr_or(ui: Ui, key: &str, fallback: &str) -> String {
    let translated = ui.now_t(key);
    if translated == key {
        fallback.to_owned()
    } else {
        translated
    }
}

/// A button handler that sends one editor action.
pub(crate) fn send<W: nana_ui::runtime::View>(
    action: impl Fn() -> Action + Send + 'static,
) -> impl FnMut(&mut W, &Activate, &mut ViewContext<'_, W>) + Send + 'static {
    move |_, _, cx| cx.dispatch_program_all(Msg::PackageEditor(action()))
}

/// Run `commit` when focus leaves `field`: with Enter, the way a value typed
/// into a row is written. The field keeps its own width.
pub(crate) fn on_blur(
    field: impl IntoView,
    commit: impl Fn() -> Option<Msg> + Send + 'static,
) -> AnyView {
    widget(
        Stack::row(0.)
            .grow(1.)
            .shrink(1.)
            .min_width(LengthSpec::Px(0.)),
    )
    .on_cx(move |_, e: &nana_ui::runtime::FocusWithinChanged, cx| {
        if !e.focused
            && let Some(msg) = commit()
        {
            cx.dispatch_program_all(msg);
        }
    })
    .children(field)
    .into_any()
}

/// Update a field changed through a picker/template without resetting live typing.
pub(crate) fn sync_text(state: &mut nana_ui::runtime::TextInputState, value: String) {
    if state.value.as_str() != value {
        *state = nana_ui::runtime::TextInputState::new(value);
    }
}

/// Initialize a form draft signal from the session's persisted `forms` map.
pub(crate) fn buffer<T>(ui: Ui, key: impl Into<String>, initial: T) -> Signal<T>
where
    T: Clone + serde::de::DeserializeOwned + Send + Sync + 'static,
{
    let key = key.into();
    let restored = view_of(ui)
        .and_then(|v| v.forms.get(&key).cloned())
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or(initial);
    signal(restored)
}

/// Build an explicit `Action::Buffer` message for a user form edit.
pub(crate) fn buffer_msg<T>(session: u64, key: &str, value: &T, initial: &T) -> Msg
where
    T: PartialEq + serde::Serialize,
{
    Msg::PackageEditor(Action::Buffer {
        session,
        key: key.to_owned(),
        value: if value == initial {
            None
        } else {
            serde_json::to_value(value).ok()
        },
    })
}

/// `YYYY-MM-DD HH:MM` in local time.
pub(crate) fn stamp(unix: u64) -> String {
    let t = unix as i64 + nanatype_frame::localtime::offset_seconds();
    let (days, secs) = (t.div_euclid(86_400), t.rem_euclid(86_400));
    // Howard Hinnant's civil-from-days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}",
        secs / 3600,
        secs / 60 % 60
    )
}

/// Node keys are `/`-separated paths, so file paths inside them need escaping.
pub(crate) fn node_key(prefix: &str, path: &str) -> String {
    format!("{prefix}:{}", path.replace('/', "|"))
}

/// Keep a control at its natural width inside a stretching column.
pub(crate) fn natural(view: impl IntoView) -> AnyView {
    widget(Stack::row(0.)).children(view).into_any()
}

/// A text field up to `max` wide that shrinks with a narrow window.
pub(crate) fn input_box(max: f32, input: impl IntoView) -> AnyView {
    widget(
        Stack::row(0.)
            .width(LengthSpec::Px(max))
            .min_width(LengthSpec::Px(0.))
            .shrink(1.)
            // Wrapped rows do not shrink their items: cap at the line instead.
            .with_layout(|l| l.max_width = Some(LengthSpec::Percent(100.))),
    )
    .children(input)
    .into_any()
}

pub(crate) fn button(ui: Ui, key: &str) -> Button {
    Button::new(ui.now_t(key)).size(ControlSize::Small)
}

/// Wrapping, selectable-looking text that never widens its column.
pub(crate) fn readable(value: impl Into<String>) -> Text {
    let mut style = Type::Caption.style();
    kit::wrap_anywhere(&mut style);
    Text::new(value).style(style)
}

pub(crate) fn kind_key(kind: ProjectKind) -> &'static str {
    match kind {
        ProjectKind::Skin => "pkgedit-kind-skin",
        ProjectKind::Resources => "pkgedit-kind-resources",
        ProjectKind::Lua => "pkgedit-kind-lua",
        ProjectKind::Sounds => "pkgedit-kind-sounds",
        ProjectKind::Mixed => "pkgedit-kind-mixed",
    }
}

pub(crate) fn view_of(ui: Ui) -> Option<Arc<EditorView>> {
    ui.proj().package_editor.get_untracked()
}

// ---- launcher & 2-step New Package Wizard -----------------------------------

/// Cards in the launcher's grids.
pub(crate) const CARD_W: f32 = 248.0;

const LICENSE_PRESETS: &[&str] = &[
    "CC-BY-4.0",
    "CC0-1.0",
    "MIT",
    "Apache-2.0",
    "All Rights Reserved",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WizardGoal {
    Skin,
    Sounds,
    Resources,
    Plugin,
}

impl WizardGoal {
    fn project_kind(self, plugin_mixed: bool) -> ProjectKind {
        match self {
            Self::Skin => ProjectKind::Skin,
            Self::Sounds => ProjectKind::Sounds,
            Self::Resources => ProjectKind::Resources,
            Self::Plugin => {
                if plugin_mixed {
                    ProjectKind::Mixed
                } else {
                    ProjectKind::Lua
                }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SkinTemplateChoice {
    Blank,
    Template(String),
}

#[derive(Debug, Clone)]
pub(crate) struct WizardState {
    pub open: bool,
    pub step: u8,
    pub goal: WizardGoal,
    pub plugin_mixed: bool,
    pub template: SkinTemplateChoice,
    pub inherit: bool,
    pub display_name: String,
    pub author: String,
    pub license_preset: String,
    pub custom_license: String,
    pub id_override: String,
    pub show_advanced_id: bool,
}

impl Default for WizardState {
    fn default() -> Self {
        Self {
            open: false,
            step: 1,
            goal: WizardGoal::Skin,
            plugin_mixed: false,
            template: SkinTemplateChoice::Blank,
            inherit: true,
            display_name: String::new(),
            author: String::new(),
            license_preset: "CC-BY-4.0".into(),
            custom_license: String::new(),
            id_override: String::new(),
            show_advanced_id: false,
        }
    }
}

impl WizardState {
    pub fn open_fresh(&mut self) {
        *self = Self {
            open: true,
            step: 1,
            ..Self::default()
        };
    }

    pub fn open_from_skin(&mut self, base_id: &str) {
        *self = Self {
            open: true,
            step: 2,
            goal: WizardGoal::Skin,
            template: SkinTemplateChoice::Template(base_id.to_owned()),
            inherit: true,
            ..Self::default()
        };
    }

    fn effective_license(&self) -> String {
        if self.license_preset == "__custom__" {
            self.custom_license.trim().to_owned()
        } else {
            self.license_preset.clone()
        }
    }

    fn effective_id(&self) -> String {
        let custom = self.id_override.trim();
        if !custom.is_empty() {
            custom.to_owned()
        } else {
            generate_package_id(&self.display_name, &self.author)
        }
    }
}

/// A launcher card: a glyph, a title over a caption, and its actions.
pub(crate) fn card(
    key: String,
    glyph: nana_ui::runtime::Icon,
    title: String,
    caption: String,
    actions: impl IntoView,
) -> AnyView {
    widget(
        kit::panel()
            .width(LengthSpec::Px(CARD_W))
            .gap_step(gap::step::CONTROL),
    )
    .key(key)
    .children((
        widget(
            Stack::row(0.)
                .gap_step(gap::step::CONTROL)
                .align(AlignSpec::Center),
        )
        .children((
            kit::icon_tile(glyph, kit::icon::LG, kit::Tone::Neutral),
            widget(kit::grow_column(gap::HAIR)).children((
                widget(Type::Strong.text(title).truncating()),
                widget(Type::Caption.text(caption).truncating()),
            )),
        )),
        widget(Stack::row(0.).gap_step(gap::step::TIGHT).wrap(true)).children(actions),
    ))
    .into_any()
}

/// A wrapping grid of launcher cards.
pub(crate) fn grid(cards: Vec<AnyView>) -> AnyView {
    widget(
        Stack::row(0.)
            .gap_step(gap::step::CONTROL)
            .wrap(true)
            .width(LengthSpec::Fill),
    )
    .children(cards)
    .into_any()
}

/// Standalone launcher entrypoint (used by tests and embedded callers).
pub fn launcher(ui: Ui) -> AnyView {
    let wizard = signal(WizardState::default());
    launcher_with_wizard(ui, wizard)
}

/// Quick-start panel + 2-step New Package Wizard dialog.
pub(crate) fn launcher_with_wizard(ui: Ui, wizard: Signal<WizardState>) -> AnyView {
    let open_button = |key: &str, glyph, target: FileTarget, widget_key: &'static str| {
        widget(
            Button::new(ui.now_t(key))
                .icon(glyph)
                .kind(ButtonKind::Ghost)
                .size(ControlSize::Small),
        )
        .key(widget_key)
        .on_cx(move |_, _: &Activate, cx| cx.dispatch_program_all(Msg::PickFile(target)))
        .into_any()
    };

    let quick_panel = widget(kit::panel().gap_step(gap::step::CONTROL))
        .key("package-editor-launcher")
        .children((
            label(ui.now_t("pkgedit-title")),
            widget(readable(ui.now_t("pkgedit-intro"))),
            widget({
                let mut b = Button::new(tr_or(ui, "pkgedit-launcher-new-btn", "New Package…"))
                    .icon(ti::SPARKLES)
                    .kind(ButtonKind::Primary)
                    .size(ControlSize::Medium);
                Arc::make_mut(&mut b.style.layout).width = Some(LengthSpec::Fill);
                b
            })
            .key("package-editor-new")
            .on(move |_: &Activate| wizard.update(WizardState::open_fresh)),
            kit::rule(),
            natural(open_button(
                "pkgedit-open-file",
                ti::PACKAGE,
                FileTarget::EditPackage,
                "editor-open-package",
            )),
            natural(open_button(
                "pkgedit-open-directory",
                ti::FOLDER_OPEN,
                FileTarget::OpenDirectory,
                "editor-open-directory",
            )),
            dynamic(
                move || ui.global.recoveries.get(),
                move |rows| {
                    widget(Stack::column(0.).gap_step(gap::step::CONTROL))
                        .key("editor-recoveries")
                        .children(
                            rows.iter()
                                .map(|r| {
                                    let id = r.id.clone();
                                    let discard = id.clone();
                                    widget(kit::panel().gap_step(gap::step::TIGHT))
                                        .children((
                                            widget(readable(format!(
                                                "{} · {}",
                                                ui.now_t("pkgedit-recovery"),
                                                r.package
                                            ))),
                                            widget(Stack::row(0.).gap_step(gap::step::TIGHT))
                                                .children((
                                                    widget(
                                                        button(ui, "pkgedit-recover")
                                                            .kind(ButtonKind::Primary),
                                                    )
                                                    .on_cx(send(move || {
                                                        Action::RestoreRecovery(id.clone())
                                                    })),
                                                    widget(button(ui, "pkgedit-discard")).on_cx(
                                                        send(move || {
                                                            Action::DiscardRecovery(discard.clone())
                                                        }),
                                                    ),
                                                )),
                                        ))
                                        .into_any()
                                })
                                .collect::<Vec<_>>(),
                        )
                        .into_any()
                },
            ),
        ));

    widget(Stack::column(0.).width(LengthSpec::Fill))
        .children((quick_panel, wizard_modal(ui, wizard)))
        .into_any()
}

fn wizard_modal(ui: Ui, wizard: Signal<WizardState>) -> AnyView {
    let body = dynamic(
        move || {
            let st = wizard.get();
            (
                st.open,
                st.step,
                st.goal,
                st.plugin_mixed,
                st.template.clone(),
                st.inherit,
                st.license_preset.clone(),
                st.show_advanced_id,
            )
        },
        move |(open, step, goal, plugin_mixed, template, inherit, license_preset, adv_id)| {
            if !*open {
                return widget(Stack::column(0.)).into_any();
            }
            let content = if *step == 1 {
                wizard_step1(ui, wizard, *goal, *plugin_mixed)
            } else {
                wizard_step2(
                    ui,
                    wizard,
                    *goal,
                    template,
                    *inherit,
                    license_preset,
                    *adv_id,
                )
            };
            widget(ScrollView::new(ScrollAxes::Vertical).with_layout(|l| {
                l.max_height = Some(LengthSpec::Px(520.0));
                l.width = Some(LengthSpec::Fill);
            }))
            .children(content)
            .into_any()
        },
    );

    let footer = dynamic(
        move || {
            let st = wizard.get();
            (st.open, st.step, st.goal, st.plugin_mixed)
        },
        move |(open, step, _, _)| {
            if !*open {
                return widget(Stack::row(0.)).into_any();
            }
            if *step == 1 {
                widget(
                    Stack::row(0.)
                        .gap_step(gap::step::CONTROL)
                        .align(AlignSpec::Center)
                        .width(LengthSpec::Fill),
                )
                .children((
                    widget(Button::new(ui.now_t("common-cancel")).size(ControlSize::Small))
                        .on(move |_: &Activate| wizard.update(|w| w.open = false)),
                    kit::spacer(),
                    widget(
                        Button::new(tr_or(ui, "pkgedit-wizard-next", "Next"))
                            .icon(ti::ARROW_RIGHT)
                            .kind(ButtonKind::Primary)
                            .size(ControlSize::Small),
                    )
                    .key("editor-wizard-next")
                    .on(move |_: &Activate| wizard.update(|w| w.step = 2)),
                ))
                .into_any()
            } else {
                widget(
                    Stack::row(0.)
                        .gap_step(gap::step::CONTROL)
                        .align(AlignSpec::Center)
                        .width(LengthSpec::Fill),
                )
                .children((
                    widget(
                        Button::new(tr_or(ui, "pkgedit-wizard-back", "Back"))
                            .icon(ti::ARROW_LEFT)
                            .kind(ButtonKind::Ghost)
                            .size(ControlSize::Small),
                    )
                    .key("editor-wizard-back")
                    .on(move |_: &Activate| wizard.update(|w| w.step = 1)),
                    kit::spacer(),
                    widget(
                        Button::new(tr_or(ui, "pkgedit-wizard-create", "Create & Start"))
                            .icon(ti::CHECK)
                            .kind(ButtonKind::Primary)
                            .size(ControlSize::Small),
                    )
                    .key("editor-wizard-create")
                    .bind(move |b: &mut Button| {
                        let st = wizard.get();
                        b.disabled = !valid_id(&st.effective_id());
                    })
                    .on_cx(move |_, _: &Activate, cx| {
                        let st = wizard.get_untracked();
                        let id = st.effective_id();
                        if !valid_id(&id) {
                            return;
                        }
                        let action = match st.goal {
                            WizardGoal::Skin => {
                                let start = match &st.template {
                                    SkinTemplateChoice::Blank => SkinStart::Blank,
                                    SkinTemplateChoice::Template(base_id) => {
                                        if st.inherit {
                                            SkinStart::Inherit {
                                                base_id: base_id.clone(),
                                            }
                                        } else {
                                            SkinStart::Copy {
                                                base_id: base_id.clone(),
                                            }
                                        }
                                    }
                                };
                                let id_override = {
                                    let trimmed = st.id_override.trim();
                                    (!trimmed.is_empty()).then(|| trimmed.to_owned())
                                };
                                Action::CreateSkinProject {
                                    start,
                                    display_name: st.display_name.clone(),
                                    author: st.author.clone(),
                                    license: st.effective_license(),
                                    id_override,
                                }
                            }
                            other => Action::New {
                                kind: other.project_kind(st.plugin_mixed),
                                id,
                            },
                        };
                        wizard.update(|w| w.open = false);
                        cx.dispatch_program_all(Msg::PackageEditor(action));
                    }),
                ))
                .into_any()
            }
        },
    );

    widget(OverlayHost::new())
        .key("editor-wizard-overlay")
        .children(
            widget(
                Dialog::new(tr_or(ui, "pkgedit-wizard-title", "New Package Wizard"))
                    .size(DialogSize::capped(760.0, 92.0)),
            )
            .open(move || wizard.with(|w| w.open))
            .on(move |e: &DialogToggled| {
                if !e.open {
                    wizard.update(|w| w.open = false);
                }
            })
            .body(body)
            .footer(footer),
        )
        .into_any()
}

fn wizard_step1(ui: Ui, wizard: Signal<WizardState>, goal: WizardGoal, plugin_mixed: bool) -> AnyView {
    let goals = [
        (
            WizardGoal::Skin,
            ti::PALETTE,
            "pkgedit-wizard-goal-skin",
            "Make a Skin",
            "pkgedit-wizard-goal-skin-desc",
            "Visual appearance, box, fonts, portrait & effects (Artist Mode)",
        ),
        (
            WizardGoal::Sounds,
            ti::MUSIC,
            "pkgedit-wizard-goal-sounds",
            "Make a Sound Pack",
            "pkgedit-wizard-goal-sounds-desc",
            "Typing sounds, open/advance cues & named sound effects",
        ),
        (
            WizardGoal::Resources,
            ti::PHOTO,
            "pkgedit-wizard-goal-resources",
            "Make an Asset / Font Pack",
            "pkgedit-wizard-goal-resources-desc",
            "Shareable fonts, images, or structured data files",
        ),
        (
            WizardGoal::Plugin,
            ti::SCRIPT,
            "pkgedit-wizard-goal-plugin",
            "Developer Plugin",
            "pkgedit-wizard-goal-plugin-desc",
            "Lua scripting with custom UI & data pipelines (Developer Mode)",
        ),
    ];

    let cards = goals
        .into_iter()
        .map(|(g, glyph, title_k, title_fb, desc_k, desc_fb)| {
            let selected = goal == g;
            let title_str = tr_or(ui, title_k, title_fb);
            let desc_str = tr_or(ui, desc_k, desc_fb);
            widget(
                kit::card_frame(RadiusTier::Md)
                    .width(LengthSpec::Px(328.0))
                    .gap_step(gap::step::TIGHT)
                    .padding_step(inset::step::PANEL, inset::step::PANEL)
                    .surface(if selected {
                        SemanticColorRole::Selected
                    } else {
                        SemanticColorRole::Surface
                    }),
            )
            .children((
                widget(
                    Stack::row(0.)
                        .gap_step(gap::step::CONTROL)
                        .align(AlignSpec::Center),
                )
                .children((
                    kit::icon_tile(
                        glyph,
                        kit::icon::LG,
                        if selected { Tone::Accent } else { Tone::Neutral },
                    ),
                    widget(kit::grow_column(gap::HAIR)).children((
                        widget(Type::Strong.text(title_str.clone())),
                        widget(readable(desc_str)),
                    )),
                )),
                widget(
                    Button::new(title_str)
                        .kind(if selected {
                            ButtonKind::Primary
                        } else {
                            ButtonKind::Ghost
                        })
                        .size(ControlSize::Small),
                )
                .key(format!("editor-wizard-goal-{g:?}"))
                .on(move |_: &Activate| wizard.update(|w| w.goal = g)),
            ))
            .into_any()
        })
        .collect::<Vec<_>>();

    let plugin_toggle = (goal == WizardGoal::Plugin).then(|| {
        widget(
            Stack::row(0.)
                .gap_step(gap::step::CONTROL)
                .align(AlignSpec::Center),
        )
        .children((
            widget(Type::Label.text(tr_or(ui, "pkgedit-wizard-dev-variant", "Plugin structure"))),
            widget(
                SegmentedControl::new()
                    .label(tr_or(ui, "pkgedit-wizard-dev-variant", "Plugin structure"))
                    .size(ControlSize::Small),
            )
            .children((
                segmented_option(Arc::<str>::from(ui.now_t("pkgedit-kind-lua")))
                    .selected(move || !plugin_mixed)
                    .on_select(move || wizard.update(|w| w.plugin_mixed = false)),
                segmented_option(Arc::<str>::from(ui.now_t("pkgedit-kind-mixed")))
                    .selected(move || plugin_mixed)
                    .on_select(move || wizard.update(|w| w.plugin_mixed = true)),
            )),
        ))
    });

    widget(Stack::column(0.).gap_step(gap::step::CONTROL).width(LengthSpec::Fill))
        .children((
            widget(Type::Overline.text(tr_or(
                ui,
                "pkgedit-wizard-step1",
                "Step 1: Choose what to make",
            ))),
            widget(
                Stack::row(0.)
                    .gap_step(gap::step::CONTROL)
                    .wrap(true)
                    .width(LengthSpec::Fill),
            )
            .children(cards),
            plugin_toggle,
        ))
        .into_any()
}

#[allow(clippy::too_many_arguments)]
fn wizard_step2(
    ui: Ui,
    wizard: Signal<WizardState>,
    goal: WizardGoal,
    template: &SkinTemplateChoice,
    inherit: bool,
    license_preset: &str,
    adv_id: bool,
) -> AnyView {
    let locale = ui.locale.get_untracked();
    let packages = ui.global.packages.get_untracked();

    let skin_section = (goal == WizardGoal::Skin).then(|| {
        let blank_selected = matches!(template, SkinTemplateChoice::Blank);
        let mut tpl_cards = vec![
            widget(
                kit::card_frame(RadiusTier::Md)
                    .width(LengthSpec::Px(214.0))
                    .gap_step(gap::step::HAIR)
                    .padding_step(inset::step::PANEL, inset::step::ROW_Y)
                    .surface(if blank_selected {
                        SemanticColorRole::Selected
                    } else {
                        SemanticColorRole::Surface
                    }),
            )
            .children((
                widget(Type::Strong.text(tr_or(ui, "pkgedit-wizard-blank", "Blank Canvas"))),
                widget(readable(tr_or(
                    ui,
                    "pkgedit-wizard-blank-desc",
                    "Visible starter box with clean defaults",
                ))),
                widget(
                    Button::new(tr_or(ui, "pkgedit-wizard-blank", "Blank Canvas"))
                        .kind(if blank_selected {
                            ButtonKind::Primary
                        } else {
                            ButtonKind::Ghost
                        })
                        .size(ControlSize::Small),
                )
                .key("editor-wizard-tpl-blank")
                .on(move |_: &Activate| {
                    wizard.update(|w| w.template = SkinTemplateChoice::Blank);
                }),
            ))
            .into_any(),
        ];

        // Include custom-selected base if opened via "Create from this..." outside curated 8.
        let mut tpl_ids: Vec<String> = CURATED_SKIN_TEMPLATES
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        if let SkinTemplateChoice::Template(ref chosen) = *template
            && !tpl_ids.iter().any(|x| x == chosen)
        {
            tpl_ids.insert(0, chosen.clone());
        }

        for tpl_id in tpl_ids {
            let row = packages.iter().find(|r| r.manifest.meta.id == tpl_id);
            let title = row
                .map(|r| nanatype_theme::localized(&r.manifest.meta.name, locale.tag(), &tpl_id))
                .unwrap_or_else(|| tpl_id.clone());
            let desc = row
                .map(|r| nanatype_theme::localized(&r.manifest.meta.description, locale.tag(), ""))
                .unwrap_or_default();
            let selected = matches!(template, SkinTemplateChoice::Template(s) if s == &tpl_id);
            let pick_id = tpl_id.clone();
            tpl_cards.push(
                widget(
                    kit::card_frame(RadiusTier::Md)
                        .width(LengthSpec::Px(214.0))
                        .gap_step(gap::step::HAIR)
                        .padding_step(inset::step::PANEL, inset::step::ROW_Y)
                        .surface(if selected {
                            SemanticColorRole::Selected
                        } else {
                            SemanticColorRole::Surface
                        }),
                )
                .children((
                    widget(Type::Strong.text(title.clone()).truncating()),
                    (!desc.is_empty()).then(|| widget(readable(desc))),
                    widget(
                        Button::new(title)
                            .kind(if selected {
                                ButtonKind::Primary
                            } else {
                                ButtonKind::Ghost
                            })
                            .size(ControlSize::Small),
                    )
                    .key(format!("editor-wizard-tpl:{tpl_id}"))
                    .on(move |_: &Activate| {
                        wizard.update(|w| w.template = SkinTemplateChoice::Template(pick_id.clone()));
                    }),
                ))
                .into_any(),
            );
        }

        let derive_toggle = matches!(template, SkinTemplateChoice::Template(_)).then(|| {
            widget(
                Stack::column(0.)
                    .gap_step(gap::step::HAIR)
                    .width(LengthSpec::Fill),
            )
            .children((
                widget(
                    Stack::row(0.)
                        .gap_step(gap::step::CONTROL)
                        .align(AlignSpec::Center)
                        .wrap(true),
                )
                .children((
                    widget(Type::Label.text(tr_or(
                        ui,
                        "pkgedit-wizard-derive-mode",
                        "Start mode",
                    ))),
                    widget(
                        SegmentedControl::new()
                            .label(tr_or(ui, "pkgedit-wizard-derive-mode", "Start mode"))
                            .size(ControlSize::Small),
                    )
                    .children((
                        segmented_option(Arc::<str>::from(tr_or(
                            ui,
                            "pkgedit-wizard-inherit",
                            "Inherit (Recommended)",
                        )))
                        .selected(move || inherit)
                        .on_select(move || wizard.update(|w| w.inherit = true)),
                        segmented_option(Arc::<str>::from(tr_or(
                            ui,
                            "pkgedit-wizard-copy",
                            "Standalone Copy",
                        )))
                        .selected(move || !inherit)
                        .on_select(move || wizard.update(|w| w.inherit = false)),
                    )),
                )),
                hint(if inherit {
                    tr_or(
                        ui,
                        "pkgedit-wizard-inherit-desc",
                        "Links base skin & dependencies; only saves your overrides",
                    )
                } else {
                    tr_or(
                        ui,
                        "pkgedit-wizard-copy-desc",
                        "Copies all assets & styles into a self-contained package",
                    )
                }),
            ))
        });

        widget(Stack::column(0.).gap_step(gap::step::CONTROL).width(LengthSpec::Fill))
            .children((
                widget(Type::Label.text(tr_or(
                    ui,
                    "pkgedit-wizard-template",
                    "Starter template",
                ))),
                widget(
                    Stack::row(0.)
                        .gap_step(gap::step::TIGHT)
                        .wrap(true)
                        .width(LengthSpec::Fill),
                )
                .children(tpl_cards),
                derive_toggle,
                kit::rule(),
            ))
    });

    let mut license_opts: Vec<SelectOption> = LICENSE_PRESETS
        .iter()
        .map(|l| SelectOption::new(*l, *l))
        .collect();
    license_opts.push(SelectOption::new(
        "__custom__",
        tr_or(ui, "pkgedit-wizard-license-custom", "Custom…"),
    ));

    let adv_open = signal(adv_id);
    let st_now = wizard.get_untracked();

    widget(Stack::column(0.).gap_step(gap::step::CONTROL).width(LengthSpec::Fill))
        .children((
            widget(Type::Overline.text(tr_or(
                ui,
                "pkgedit-wizard-step2",
                "Step 2: Template & details",
            ))),
            skin_section,
            widget(
                Stack::row(0.)
                    .gap_step(gap::step::CONTROL)
                    .wrap(true)
                    .width(LengthSpec::Fill),
            )
            .children((
                widget(
                    Stack::column(0.)
                        .gap_step(gap::step::HAIR)
                        .grow(1.0)
                        .shrink(1.)
                        .min_width(LengthSpec::Px(220.0)),
                )
                .children((
                    widget(Type::Caption.text(tr_or(
                        ui,
                        "pkgedit-wizard-display-name",
                        "Display name",
                    ))),
                    widget(
                        kit::text_input(st_now.display_name.clone())
                            .placeholder(tr_or(
                                ui,
                                "pkgedit-wizard-display-name-ph",
                                "My Skin",
                            ))
                            .label(tr_or(ui, "pkgedit-wizard-display-name", "Display name"))
                            .size(ControlSize::Small),
                    )
                    .key("editor-wizard-display-name")
                    .on(move |e: &TextChanged| {
                        wizard.update(|w| w.display_name = e.value.to_string());
                    }),
                )),
                widget(
                    Stack::column(0.)
                        .gap_step(gap::step::HAIR)
                        .grow(1.0)
                        .shrink(1.)
                        .min_width(LengthSpec::Px(200.0)),
                )
                .children((
                    widget(Type::Caption.text(tr_or(ui, "pkgedit-wizard-author", "Author"))),
                    widget(
                        kit::text_input(st_now.author.clone())
                            .placeholder(tr_or(ui, "pkgedit-wizard-author-ph", "Your name"))
                            .label(tr_or(ui, "pkgedit-wizard-author", "Author"))
                            .size(ControlSize::Small),
                    )
                    .key("editor-wizard-author")
                    .on(move |e: &TextChanged| {
                        wizard.update(|w| w.author = e.value.to_string());
                    }),
                )),
            )),
            widget(
                Stack::row(0.)
                    .gap_step(gap::step::CONTROL)
                    .align(AlignSpec::Center)
                    .wrap(true)
                    .width(LengthSpec::Fill),
            )
            .children((
                widget(Type::Caption.text(tr_or(ui, "pkgedit-wizard-license", "License"))),
                widget(
                    Select::new(Some(license_preset.to_owned()))
                        .options(license_opts)
                        .size(ControlSize::Small),
                )
                .key("editor-wizard-license")
                .on(move |e: &SelectChanged| {
                    let v = e.value.to_string();
                    wizard.update(|w| w.license_preset = v);
                }),
                (license_preset == "__custom__").then(|| {
                    input_box(
                        240.0,
                        widget(
                            kit::text_input(st_now.custom_license.clone())
                                .placeholder(tr_or(
                                    ui,
                                    "pkgedit-wizard-license-ph",
                                    "e.g. CC-BY-4.0 or All Rights Reserved",
                                ))
                                .label(tr_or(ui, "pkgedit-wizard-license", "License"))
                                .size(ControlSize::Small),
                        )
                        .on(move |e: &TextChanged| {
                            wizard.update(|w| w.custom_license = e.value.to_string());
                        }),
                    )
                }),
            )),
            widget(
                Stack::row(0.)
                    .gap_step(gap::step::TIGHT)
                    .align(AlignSpec::Center)
                    .wrap(true),
            )
            .children((
                widget(Type::Caption.text(format!(
                    "{}:",
                    tr_or(ui, "pkgedit-wizard-id-auto", "Auto-generated ID")
                ))),
                widget(Text::new("").style(Type::Small.mono())).bind(move |t: &mut Text| {
                    let next = wizard.with(|w| w.effective_id());
                    if t.value != next {
                        t.value = next;
                    }
                }),
            )),
            disclosure_toggle(
                tr_or(
                    ui,
                    "pkgedit-wizard-advanced-id",
                    "Advanced: Custom Package ID",
                ),
                adv_open,
            )
            .size(ControlSize::Small),
            collapse(
                adv_open,
                widget(
                    kit::text_input(st_now.id_override)
                        .placeholder(ui.now_t("pkgedit-id-placeholder"))
                        .label(ui.now_t("pkgedit-id-placeholder"))
                        .size(ControlSize::Small),
                )
                .key("package-editor-id")
                .on(move |e: &TextChanged| {
                    wizard.update(|w| {
                        w.show_advanced_id = true;
                        w.id_override = e.value.to_string();
                    });
                }),
            ),
        ))
        .into_any()
}

fn draft_origin_key(origin: &DraftOrigin) -> &'static str {
    match origin {
        DraftOrigin::New => "pkgedit-origin-new",
        DraftOrigin::Installed { .. } => "pkgedit-origin-installed",
        DraftOrigin::Archive { .. } => "pkgedit-origin-archive",
        DraftOrigin::Directory { .. } => "pkgedit-origin-directory",
        DraftOrigin::Copy { .. } => "pkgedit-origin-copy",
    }
}

/// Saved drafts, each to open or discard.
pub fn drafts(ui: Ui) -> AnyView {
    dynamic(
        move || (ui.global.package_drafts.get(), ui.global.packages.get()),
        move |(drafts, packages)| {
            if drafts.is_empty() {
                return hint(ui.now_t("pkgedit-drafts-none"));
            }
            let locale = ui.locale.get_untracked();
            grid(
                drafts
                    .iter()
                    .map(|draft| {
                        let open = draft.id.clone();
                        let discard = draft.id.clone();
                        let matched_row = packages.iter().find(|r| {
                            r.manifest.meta.id == draft.package
                                || matches!(&draft.origin, DraftOrigin::Installed { id } if id == &r.manifest.meta.id)
                        });
                        let title = matched_row
                            .map(|r| {
                                nanatype_theme::localized(
                                    &r.manifest.meta.name,
                                    locale.tag(),
                                    &draft.package,
                                )
                            })
                            .unwrap_or_else(|| draft.package.clone());
                        let type_tag = matched_row
                            .map(|r| ui.now_t(kind_key(ProjectKind::of(&r.manifest))))
                            .unwrap_or_else(|| ui.now_t(draft_origin_key(&draft.origin)));
                        let caption = format!("{type_tag} · {}", stamp(draft.saved_at));
                        card(
                            format!("package-draft:{}", draft.id),
                            ti::PENCIL,
                            title,
                            caption,
                            (
                                widget(button(ui, "pkgedit-open"))
                                    .on_cx(send(move || Action::OpenDraft(open.clone()))),
                                confirm(
                                    *ui,
                                    ui.now_t("pkgedit-discard-question"),
                                    ui.now_t("pkgedit-discard"),
                                    move |armed| {
                                        widget(
                                            button(ui, "pkgedit-discard").kind(ButtonKind::Ghost),
                                        )
                                        .on(move |_: &Activate| armed.set(true))
                                        .into_any()
                                    },
                                    move || {
                                        Msg::PackageEditor(Action::DiscardDraft(discard.clone()))
                                    },
                                ),
                            ),
                        )
                    })
                    .collect(),
            )
        },
    )
    .into_any()
}

/// The per-package editor entries on the packages page.
pub fn package_actions(ui: Ui, id: &str, builtin: bool) -> AnyView {
    let edit = id.to_owned();
    let copy = id.to_owned();
    widget(Stack::row(0.0).gap_step(gap::step::CONTROL).wrap(true))
        .children((
            (!builtin).then(|| {
                widget(button(ui, "pkgedit-edit"))
                    .key(format!("package-edit:{id}"))
                    .on_cx(send(move || Action::OpenInstalled(edit.clone())))
            }),
            widget(button(ui, "pkgedit-copy"))
                .key(format!("package-copy:{id}"))
                .on_cx(send(move || Action::CopyInstalled(copy.clone()))),
        ))
        .into_any()
}

pub use super::shell::editor;
