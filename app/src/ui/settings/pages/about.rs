use super::*;
#[cfg(feature = "updates")]
use crate::msg::UpdateMsg;
use crate::msg::WindowMsg;

use nana_ui::runtime::Icon;

/// A licence or notice text's scroll height.
const LICENCE_H: f32 = 300.0;

/// The logo's size in the About header.
const ABOUT_ICON: f32 = 56.0;

/// Who made NanaType and where to find them; the logs card; the local data
/// folder and diagnostics; then the notices and licences, each folded until
/// asked for.
pub(super) fn about(ui: Ui) -> AnyView {
    let sections = vec![
        section_with(ui, "", identity(ui)),
        section(ui, "", vec![logs_card(ui)]),
        section(ui, "", local(ui)),
        section_with(ui, "about-disclaimer", notices(ui)),
        section_with(ui, "about-licenses", licences(ui)),
    ];
    crate::ui::kit::sections(sections)
}

/// The logo, name and version, the official links and custom skins.
fn identity(ui: Ui) -> Vec<(Row, Shown)> {
    let locale = ui.locale.get_untracked();
    let build = I18N.tr_in(
        locale,
        "about-build",
        &[("build", env!("NANATYPE_BUILD_ID").into())],
    );
    let version_chip = crate::ui::kit::mono_tag(format!("v{}", env!("CARGO_PKG_VERSION")));
    let header = widget(
        Stack::row(0.0)
            .gap_step(gap::step::GROUP)
            .padding_step(inset::step::CARD, inset::step::CARD)
            .align(AlignSpec::Center)
            // Sized to its content, the header took the card's width for the
            // text beside the logo and ran past the card's right edge.
            .width(LengthSpec::Fill),
    )
    .children((
        super::super::logo(ABOUT_ICON),
        widget(crate::ui::kit::grow_column_step(gap::step::TIGHT)).children((
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::CONTROL)
                    .wrap(true)
                    .align(AlignSpec::Center),
            )
            .children((Type::PageTitle.view("NanaType"), version_chip)),
            Type::Lead.view(ui.now_t("app-tagline")),
            hint(build),
        )),
    ));
    let rows = vec![
        (Row::inset(header), None),
        (
            row_text(
                ui.now_t("about-repository"),
                Some(HOMEPAGE.trim_start_matches("https://").to_owned()),
                link_icon(ui, "about-open-link", ti::EXTERNAL_LINK, HOMEPAGE),
            ),
            None,
        ),
        (
            row_text(
                ui.now_t("about-bilibili"),
                Some("UID 82717585".to_owned()),
                link_icon(ui, "about-open-link", ti::EXTERNAL_LINK, BILIBILI),
            ),
            None,
        ),
        (
            row(
                ui,
                "about-custom-skins",
                Some("about-custom-skins-body"),
                link_icon(ui, "about-contact", ti::BRAND_BILIBILI, BILIBILI),
            ),
            None,
        ),
    ];
    #[cfg(feature = "updates")]
    let rows = {
        let mut rows = rows;
        rows.insert(1, (update_row(ui), None));
        rows
    };
    rows
}

/// The update check's state and what can be done next.
#[cfg(feature = "updates")]
fn update_row(ui: Ui) -> Row {
    Row::inset(widget(Stack::column(0.0)).children(dynamic(
        move || ui.update.get(),
        move |state| update_status(ui, state),
    )))
}

#[cfg(feature = "updates")]
fn update_status(ui: Ui, state: &crate::app::update::State) -> Row {
    use crate::app::update::State;
    use nanatype_update::Kind;
    let locale = ui.locale.get_untracked();
    let tr = |key: &str, args: &[(&str, nanatype_i18n::Arg<'_>)]| I18N.tr_in(locale, key, args);
    let check = || button(ui, "update-check", || Msg::Update(UpdateMsg::Check));
    let (title, detail, buttons) = match state {
        State::Idle => (ui.now_t("about-update"), None, vec![check()]),
        State::Checking => (ui.now_t("update-checking"), None, Vec::new()),
        State::UpToDate => (
            ui.now_t("update-up-to-date"),
            Some(tr(
                "update-current",
                &[("version", nanatype_update::current().into())],
            )),
            vec![check()],
        ),
        State::Available { version, size } => (
            tr("update-available", &[("version", version.as_str().into())]),
            Some(tr(
                "update-available-hint",
                &[("size", megabytes(*size).into())],
            )),
            vec![
                button(ui, "update-notes", || Msg::Update(UpdateMsg::OpenNotes)),
                button(ui, "update-skip", || Msg::Update(UpdateMsg::Skip)),
                primary(ui, "update-download", || Msg::Update(UpdateMsg::Download)),
            ],
        ),
        State::Downloading {
            version,
            done,
            total,
            ..
        } => (
            tr(
                "update-downloading",
                &[("version", version.as_str().into())],
            ),
            Some(tr(
                "update-downloading-hint",
                &[("percent", (done * 100 / (*total).max(1)).to_string().into())],
            )),
            vec![button(ui, "update-cancel", || {
                Msg::Update(UpdateMsg::Cancel)
            })],
        ),
        State::Ready { version, kind, .. } => {
            let (hint_key, action) = match kind {
                Kind::Installer => ("update-ready-installer", "update-install"),
                Kind::Dmg => ("update-ready-dmg", "update-open"),
                _ => ("update-ready-folder", "update-open"),
            };
            (
                tr("update-ready", &[("version", version.as_str().into())]),
                Some(ui.now_t(hint_key)),
                vec![primary(ui, action, || Msg::Update(UpdateMsg::Install))],
            )
        }
        State::Failed { message, detail } => (
            message.clone(),
            Some(detail.clone()),
            vec![button(ui, "update-retry", || Msg::Update(UpdateMsg::Check))],
        ),
    };
    row_text(title, detail, controls(buttons))
}

#[cfg(feature = "updates")]
fn megabytes(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
}

/// Guidance for sending logs after closing the app, above a full-width primary
/// button that opens the logs folder.
fn logs_card(ui: Ui) -> Row {
    let logs = crate::paths::Paths::resolve().logs;
    let mut open = Button::new(ui.now_t("about-logs"))
        .icon(ti::FOLDER_OPEN)
        .kind(ButtonKind::Primary)
        .size(ControlSize::Small);
    Arc::make_mut(&mut open.style.layout).width = Some(LengthSpec::Fill);
    block((
        hint(ui.now_t("about-logs-hint")),
        widget(open).on_cx(move |_, _: &Activate, cx| {
            cx.dispatch_program_all(Msg::OpenFolder(logs.clone()))
        }),
    ))
}

/// The data folder, logging/diagnostics options, and the first-run guide again.
fn local(ui: Ui) -> Vec<Row> {
    let data = crate::paths::Paths::resolve().data;
    let folder = |key: &str, path: std::path::PathBuf| {
        widget(
            Button::new(ui.now_t(key))
                .icon(ti::FOLDER_OPEN)
                .kind(ButtonKind::Subtle)
                .size(ControlSize::Small),
        )
        .on_cx(move |_, _: &Activate, cx| cx.dispatch_program_all(Msg::OpenFolder(path.clone())))
        .into_any()
    };
    vec![
        row(
            ui,
            "about-folders",
            None,
            controls(vec![folder("about-data", data)]),
        ),
        toggle_row!(ui, "about-verbose-logs", diagnostics.verbose),
        row(
            ui,
            "about-diagnostics",
            Some("about-diagnostics-hint"),
            icon_action(ui, "about-export", ti::UPLOAD, || Msg::ExportDiagnostics),
        ),
        // Reopen the 4-step onboarding inside the Input Workbench.
        row(
            ui,
            "about-setup-guide",
            None,
            widget(
                IconButton::new(ti::ARROW_RIGHT, ui.now_t("about-open"))
                    .size(ControlSize::Small)
                    .with_tooltip(ui.now_t("about-open")),
            )
            .on_cx(move |_, _: &Activate, cx| {
                ui.onboard_step.set(0);
                ui.onboard_completed.set(0);
                crate::ui::InputPopupPanel::None.show(ui, cx);
                cx.dispatch_program_all(edit(|s| {
                    s.general.onboarding_done = false;
                    s.general.onboarding_step = 0;
                    s.overlays.display.visible = true;
                }));
                cx.dispatch_program_all(Msg::Window(WindowMsg::Show(WindowKind::Input)));
            })
            .into_any(),
        ),
    ]
}

/// That NanaType is unaffiliated, and where the built-in Echo-Live skins'
/// designs come from; the long wording of each unfolds under its row.
fn notices(ui: Ui) -> Vec<(Row, Shown)> {
    let open = signal(false);
    let echo_open = signal(false);
    vec![
        (
            row(
                ui,
                "about-disclaimer-unofficial",
                Some("about-disclaimer-unofficial-hint"),
                fold_toggle(ui, open),
            ),
            None,
        ),
        shown_if(block(hint(ui.now_t("about-disclaimer-body"))), move || {
            open.get()
        }),
        (
            row_text(
                "Echo-Live · Sheep-realms".to_owned(),
                None,
                controls(vec![
                    link_icon(
                        ui,
                        "about-source-repository",
                        ti::EXTERNAL_LINK,
                        "https://github.com/sheep-realms/Echo-Live",
                    ),
                    link_icon(
                        ui,
                        "about-design-upstream-license",
                        ti::LICENSE,
                        "https://github.com/sheep-realms/Echo-Live/blob/master/copyright.md",
                    ),
                    fold_toggle(ui, echo_open),
                ]),
            ),
            None,
        ),
        shown_if(block(hint(ui.now_t("about-design-echo"))), move || {
            echo_open.get()
        }),
    ]
}

/// Each licence's source stays a click away; its text is embedded for
/// offline reading and unfolds under its row. The fonts close the list.
fn licences(ui: Ui) -> Vec<(Row, Shown)> {
    let entries = vec![
        (
            crate::distribution::LICENSE_LABEL,
            "about-license-project",
            HOMEPAGE,
            None,
            crate::distribution::LICENSE_TEXT,
        ),
        (
            "jim-ph · Vintage Keyboard · CC0-1.0",
            "about-source-key-sounds",
            "https://freesound.org/people/jim-ph/packs/12363/",
            None,
            include_str!("../../../../../packaging/licenses/KeySounds-CC0.txt"),
        ),
        (
            "Glaneur de sons · Bubbles · CC BY 3.0",
            "about-source-key-sounds-bubble",
            "https://freesound.org/people/Glaneur%20de%20sons/packs/6686/",
            None,
            include_str!("../../../../../packaging/licenses/KeySounds-Bubble-CC-BY-3.0.txt"),
        ),
    ];
    let mut rows = Vec::new();
    for (name, description, url, mirror, licence) in entries {
        let open = signal(false);
        let mut buttons = vec![link_icon(
            ui,
            "about-source-repository",
            ti::EXTERNAL_LINK,
            url,
        )];
        if let Some(mirror) = mirror {
            buttons.push(link_icon(ui, "about-source-mirror", ti::BOOK, mirror));
        }
        buttons.push(fold_toggle(ui, open));
        rows.push((row_text(name.to_owned(), None, controls(buttons)), None));
        // What was taken and on what terms, then the licence itself.
        let mut text = vec![
            hint(ui.now_t(description)),
            widget(Stack::column(0.0).height(LengthSpec::Px(gap::CONTROL))).into_any(),
        ];
        text.extend(licence_lines(licence));
        rows.push(shown_if(licence_panel(text), move || open.get()));
    }
    if !nanatype_theme::BuiltinFonts::shipped().fonts().is_empty() {
        let open = signal(false);
        rows.push((row(ui, "about-fonts", None, fold_toggle(ui, open)), None));
        rows.push(shown_if(font_licence_panel(ui), move || open.get()));
    }
    rows
}

/// A small icon button that sends `msg`, its name as the tooltip.
pub(super) fn icon_action(
    ui: Ui,
    key: &str,
    icon: Icon,
    msg: impl Fn() -> Msg + Send + 'static,
) -> AnyView {
    widget(
        IconButton::new(icon, ui.now_t(key))
            .size(ControlSize::Small)
            .with_tooltip(ui.now_t(key)),
    )
    .on_cx(move |_, _: &Activate, cx| cx.dispatch_program_all(msg()))
    .into_any()
}

/// [`icon_action`] that opens `url` in the browser.
fn link_icon(ui: Ui, key: &str, icon: Icon, url: &'static str) -> AnyView {
    icon_action(ui, key, icon, move || Msg::OpenUrl(url))
}

/// A row's controls, side by side; they wrap rather than run off the card
/// at a large UI scale.
pub(super) fn controls(buttons: Vec<AnyView>) -> AnyView {
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::CONTROL)
            .align(AlignSpec::Center)
            .wrap(true)
            .shrink(1.0)
            .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0))),
    )
    .children(buttons)
    .into_any()
}

/// The chevron that unfolds (and folds back) what `open` shows.
fn fold_toggle(ui: Ui, open: Signal<bool>) -> AnyView {
    // Each chevron shows while it would change `open`.
    let toggle = |icon: Icon, key: &str, opens: bool| {
        widget(
            IconButton::new(icon, ui.now_t(key))
                .size(ControlSize::Small)
                .with_tooltip(ui.now_t(key)),
        )
        .visible(move || open.get() != opens)
        .on(move |_: &Activate| open.set(opens))
        .into_any()
    };
    controls(vec![
        toggle(ti::CHEVRON_DOWN, "about-expand", true),
        toggle(ti::CHEVRON_UP, "about-collapse", false),
    ])
}

/// Long text in a fixed-height scrolling panel, inset like the rows.
fn licence_panel(lines: Vec<AnyView>) -> Row {
    Row::inset(
        widget(Stack::column(0.0).padding_step(inset::step::CARD, inset::step::ROW_Y)).children(
            widget(
                ScrollView::new(ScrollAxes::Vertical)
                    .gutter_theme(nana_ui_core::ThemeToken::Space(inset::step::BAR_X))
                    .with_layout(|l| {
                        l.height = Some(LengthSpec::Px(LICENCE_H));
                    }),
            )
            .children(widget(Stack::column(0.0)).children(lines)),
        ),
    )
}

/// Each font this build embeds, its author, version and licence, and the
/// licence's full text, in a scrolling panel. Shown under About's
/// "Open-source fonts" row.
pub fn font_licence_panel(ui: Ui) -> Row {
    let fonts = nanatype_theme::BuiltinFonts::shipped().fonts();
    let locale = ui.locale.get_untracked();
    let entries: Vec<AnyView> = fonts
        .iter()
        .map(|font| {
            let name = font.family().unwrap_or_else(|| font.path.to_owned());
            let mut facts = Vec::new();
            if let Some(author) = font.author() {
                facts.push(I18N.tr_in(locale, "about-fonts-author", &[("author", author.into())]));
            }
            if let Some(version) = font.version() {
                facts.push(I18N.tr_in(
                    locale,
                    "about-fonts-version",
                    &[("version", version.into())],
                ));
            }
            facts.push(match font.license_name() {
                Some(l) => l.to_owned(),
                None => I18N.t_in(locale, "about-fonts-license-other"),
            });
            widget(Stack::column(0.0).gap_step(gap::step::TIGHT))
                .children((
                    widget(Text::new(name).style(Type::Strong.style())),
                    hint(facts.join(" · ")),
                    widget(Stack::column(0.0)).children(licence_lines(font.license)),
                ))
                .into_any()
        })
        .collect();
    licence_panel(vec![
        widget(Stack::column(0.0).gap_step(gap::step::SECTION))
            .children(entries)
            .into_any(),
    ])
}

/// A licence's text as it is laid out upstream: one text per line (a text
/// folds its line breaks), a blank line as a gap.
pub(super) fn licence_lines(text: &str) -> Vec<AnyView> {
    text.trim_end()
        .lines()
        .map(|line| {
            if line.trim().is_empty() {
                widget(Stack::column(0.0).height(LengthSpec::Px(gap::CONTROL))).into_any()
            } else {
                let mut st = Type::Micro.mono();
                crate::ui::kit::wrap_anywhere(&mut st);
                Arc::make_mut(&mut st.layout).min_width = Some(LengthSpec::Px(0.0));
                widget(
                    Text::new(line.to_owned())
                        .style(st)
                        .color(SemanticColorRole::Muted),
                )
                .into_any()
            }
        })
        .collect()
}

/// Where the project lives.
pub(super) const HOMEPAGE: &str = "https://github.com/sena-nana/NanaType";

/// The developer's Bilibili space.
pub(super) const BILIBILI: &str = "https://space.bilibili.com/82717585";
