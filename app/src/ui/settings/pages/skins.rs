use super::*;
use crate::msg::SkinMsg;
use nana_ui::runtime::view::El;

/// A 3px bar pinned down the left edge of a relatively positioned parent.
fn accent_bar_layout(l: &mut nana_ui_core::LayoutStyle) {
    l.position = PositionSpec::Absolute;
    l.offset_left = Some(LengthSpec::Px(0.0));
    l.offset_top = Some(LengthSpec::Px(0.0));
    l.offset_bottom = Some(LengthSpec::Px(0.0));
}

/// The current skin's accent bar: its width, and how far it stays off a
/// card's top and bottom.
const ACCENT_BAR: (f32, f32) = (3.0, 14.0);

/// A skin's colour swatch in the list.
const SWATCH: f32 = 14.0;

/// The header's "Skin library" capsule: a labelled pill that opens the
/// library, the page under this one.
pub(super) fn library_button(ui: Ui) -> AnyView {
    let mut button = Button::new(ui.now_t("skins-library-open"))
        .icon(ti::LAYOUT_GRID)
        .trailing_icon(ti::CHEVRON_RIGHT)
        .size(ControlSize::Small)
        .kind(ButtonKind::Subtle);
    button.style = button
        .style
        .radius(RadiusTier::Full)
        .border(SemanticColorRole::BorderSoft, crate::ui::kit::HAIRLINE);
    widget(button)
        .on(move |_: &Activate| ui.settings_ui.skins_library.set(true))
        .into_any()
}

/// The skin library, a page under Skins: the preview of the skin picked,
/// over every skin as cards or a list, with filters.
pub(super) fn library(ui: Ui) -> AnyView {
    let filter: Signal<Option<String>> = signal(None);
    let previewing: Signal<Option<String>> = signal(None);
    // Cards with thumbnails by default; the list stays for skins whose card
    // cannot say enough (an author's broken skin, a long description).
    let grid = ui.settings_ui.skins_grid;
    let list = dynamic(
        move || {
            (
                ui.media.skins.get(),
                ui.chrome.settings.with(|s| {
                    (
                        s.skin.id.clone(),
                        crate::ui::scene::global_skin_compat_key(s),
                    )
                }),
                ui.scene
                    .external_templates
                    .with(|e| Arc::as_ptr(e) as usize),
                filter.get(),
                grid.get(),
                ui.chrome.chrome_dark.get(),
                ui.chrome.locale.get(),
            )
        },
        move |(_, (active, _), _, shown, grid, _, locale)| {
            let locale = *locale;
            let skins = ui.media.skins.get_untracked();
            let rows = skins
                .iter()
                .filter(|skin| matches_filter(skin, shown.as_deref()));
            if *grid {
                let cards: Vec<AnyView> = rows
                    .map(|skin| skin_card(ui, skin, skin.id == *active, previewing, locale))
                    .collect();
                widget(
                    Stack::row(0.0)
                        .gap_step(gap::step::GROUP)
                        .wrap(true)
                        .padding_step(inset::step::CARD, inset::step::ROW_Y)
                        .with_layout(|l| {
                            l.row_gap = Some(LengthSpec::Px(GRID_GAP));
                        }),
                )
                .children(cards)
                .into_any()
            } else {
                let rows: Vec<AnyView> = rows
                    .map(|skin| skin_list_row(ui, skin, skin.id == *active, previewing, locale))
                    .collect();
                widget(Stack::column(0.0)).children(rows).into_any()
            }
        },
    );
    crate::ui::kit::sections((
        section(
            ui,
            "skins-preview",
            vec![block(skin_preview(ui, previewing))],
        ),
        section(
            ui,
            "",
            vec![
                Row::inset(
                    widget(Stack::column(0.0).padding_step(inset::step::CARD, inset::step::ROW_Y))
                        .children(skin_filters(ui, filter, grid)),
                ),
                // The grid insets itself; list rows run to the card's edge.
                Row::inset(list),
            ],
        ),
    ))
}

/// The Skins page: the active skin's preview, the user's overrides and the
/// interface's effects. The library opens from the header.
pub(super) fn skins(ui: Ui) -> AnyView {
    let previewing: Signal<Option<String>> = signal(None);
    crate::ui::kit::sections((
        anchor(
            "skins",
            section(
                ui,
                "skins-preview",
                vec![block(skin_preview(ui, previewing))],
            ),
        ),
        section(
            ui,
            "",
            vec![anchor_row(
                "skins-single-line",
                row(
                    ui,
                    "skins-single-line",
                    hint_key("skins-single-line").as_deref(),
                    switch(
                        ui,
                        crate::windows::display_single_line,
                        SettingsMsg::SetDisplaySingleLine,
                    ),
                ),
            )],
        ),
        section_with(
            ui,
            "skins-overrides",
            vec![
                (
                    row(
                        ui,
                        "skins-override-name",
                        None,
                        color(
                            ui,
                            |sk| sk.dialogue.nameplate.color,
                            |s| s.skin.overrides.name_color,
                            SettingsMsg::SetSkinOverrideNameColor,
                        ),
                    ),
                    None,
                ),
                (
                    row(
                        ui,
                        "skins-override-box",
                        None,
                        color(
                            ui,
                            |sk| sk.dialogue.box_.color,
                            |s| s.skin.overrides.box_color,
                            SettingsMsg::SetSkinOverrideBoxColor,
                        ),
                    ),
                    None,
                ),
                (
                    row(
                        ui,
                        "skins-override-accent",
                        None,
                        color(
                            ui,
                            |sk| sk.palette().accent,
                            |s| s.skin.overrides.accent,
                            SettingsMsg::SetSkinOverrideAccent,
                        ),
                    ),
                    None,
                ),
                shown_if(
                    row(
                        ui,
                        "skins-override-overflow",
                        None,
                        select(
                            ui,
                            select_keys(
                                ui,
                                &[
                                    ("skin", "skins-override-overflow-skin"),
                                    ("clip", "skins-override-overflow-clip"),
                                    ("scroll", "skins-override-overflow-scroll"),
                                    ("page", "skins-override-overflow-page"),
                                ],
                            ),
                            |s| s.skin.overrides.overflow.map_or("skin", |o| o.key()).into(),
                            |v| SettingsMsg::SetSkinOverrideOverflow(Overflow::from_key(v)),
                        ),
                    ),
                    move || {
                        !ui.chrome
                            .settings
                            .with(|s| crate::windows::display_single_line(s))
                    },
                ),
                shown_if(
                    row_tip(
                        ui,
                        "skins-override-page-auto",
                        "skins-override-page-auto-hint",
                        slider(
                            ui,
                            (0.0, 10.0, 0.5),
                            "s",
                            |s| f64::from(s.skin.overrides.overflow_auto_ms.unwrap_or(0)) / 1000.0,
                            |v| {
                                SettingsMsg::SetSkinOverrideOverflowAutoMs(
                                    (v > 0.0).then_some((v * 1000.0) as u32),
                                )
                            },
                        ),
                    ),
                    move || {
                        !ui.chrome
                            .settings
                            .with(|s| crate::windows::display_single_line(s))
                    },
                ),
                // The button says what it does; the row needs no label.
                (
                    crate::ui::kit::line(
                        (),
                        button(ui, "skins-override-reset", || {
                            Msg::Settings(SettingsMsg::ResetSkinOverrides)
                        }),
                    ),
                    None,
                ),
            ],
        ),
    ))
}

pub(super) fn skins_advanced(ui: Ui) -> AnyView {
    section(
        ui,
        "skins-interface",
        vec![
            anchor_row(
                "skins-advanced-effects",
                toggle_row!(
                    ui,
                    "skins-advanced-effects",
                    skin.advanced_effects,
                    SettingsMsg::SetSkinAdvancedEffects
                ),
            ),
            toggle_row!(ui, "skins-motion", skin.motion, SettingsMsg::SetSkinMotion),
            row(
                ui,
                "skins-frame-rate",
                None,
                select(
                    ui,
                    select_keys(
                        ui,
                        &[("30", "skins-frame-rate-30"), ("60", "skins-frame-rate-60")],
                    ),
                    |s| s.skin.frame_rate.to_string(),
                    |v| {
                        SettingsMsg::SetSkinFrameRate(
                            v.parse::<u32>()
                                .ok()
                                .filter(|fps| nanatype_settings::SKIN_FRAME_RATES.contains(fps))
                                .unwrap_or(60),
                        )
                    },
                ),
            ),
            anchor_row(
                "skins-hot-reload",
                toggle_row!(
                    ui,
                    "skins-hot-reload",
                    skin.hot_reload,
                    SettingsMsg::SetSkinHotReload
                ),
            ),
        ],
    )
}

/// A labelled menu entry that closes its menu and sends `msg()`.
pub(super) fn menu_item(
    ui: Ui,
    open: Signal<bool>,
    key: &str,
    icon: nana_ui::runtime::Icon,
    msg: impl Fn() -> Msg + Send + 'static,
) -> AnyView {
    widget(ActionMenuItem::new(ui.now_t(key)).leading(icon))
        .on_cx(move |_, _: &Activate, cx| {
            open.set(false);
            cx.dispatch_program_all(msg());
        })
        .into_any()
}

/// Space between skin cards.
pub(super) const GRID_GAP: f32 = gap::GROUP;
/// Height of a card's thumbnail well.
pub(super) const THUMB_H: f32 = 76.0;

/// Whether skin `id` is the one previewed (the active one until another is
/// picked), tracked.
pub(super) fn previewed(
    ui: Ui,
    previewing: Signal<Option<String>>,
    id: String,
) -> impl Fn() -> bool + Clone + Send + 'static {
    move || {
        previewing.with(|p| match p {
            Some(p) => *p == id,
            None => ui.chrome.settings.with(|s| s.skin.id == id),
        })
    }
}

/// The solid Apply button that makes skin `id` the active one, shown while
/// `shown` holds.
pub(super) fn apply_button(
    ui: Ui,
    id: String,
    shown: impl Fn() -> bool + Send + 'static,
) -> AnyView {
    widget(
        Button::new(ui.now_t("common-apply"))
            .size(ControlSize::Small)
            .kind(ButtonKind::Primary),
    )
    .visible(shown)
    .on_cx(move |_, _: &Activate, cx| {
        let allowed = ui.media.skins.with_untracked(|rows| {
            rows.iter().find(|r| r.id == id).is_some_and(|r| {
                r.error.is_none()
                    && r.skin.as_ref().is_none_or(|sk| {
                        let (_, compat_err) = crate::ui::scene::check_global_skin_compat_for_ui(
                            *ui,
                            sk,
                            ui.chrome.locale.get_untracked(),
                        );
                        compat_err.is_none()
                    })
            })
        });
        if !allowed {
            return;
        }
        let id = id.clone();
        cx.dispatch_program_all(Msg::Settings(SettingsMsg::SetSkin(id)));
    })
    .into_any()
}

/// A skin's "⋯" menu: duplicate, export, open folder and, for a skin the
/// user added, delete (asked before it acts).
pub(super) fn skin_actions(ui: Ui, skin: &SkinRow, locale: Locale) -> AnyView {
    let (eid, did, rid) = (skin.id.clone(), skin.id.clone(), skin.id.clone());
    let folder = skin.folder.clone();
    let menu_open = signal(false);
    let menu = move |armed: Option<Signal<bool>>| {
        let mut items = vec![
            menu_item(ui, menu_open, "skins-duplicate", ti::COPY, {
                let id = did.clone();
                move || Msg::Skin(SkinMsg::Duplicate(id.clone()))
            }),
            menu_item(ui, menu_open, "skins-export", ti::FILE_EXPORT, {
                let id = eid.clone();
                move || Msg::Skin(SkinMsg::Export(id.clone()))
            }),
        ];
        if let Some(f) = folder.clone() {
            items.push(menu_item(
                ui,
                menu_open,
                "skins-open-folder",
                ti::FOLDER_OPEN,
                move || Msg::OpenFolder(f.clone()),
            ));
        }
        if let Some(armed) = armed {
            items.push(
                widget(
                    ActionMenuItem::new(ui.now_t("skins-delete"))
                        .leading(ti::TRASH)
                        .danger(true),
                )
                .on(move |_: &Activate| {
                    menu_open.set(false);
                    armed.set(true);
                })
                .into_any(),
            );
        }
        widget(
            ActionMenu::new()
                .trigger_icon(ti::DOTS, ui.now_t("skins-more"))
                .bare_trigger(true),
        )
        .bind(move |m: &mut ActionMenu| m.popover.open = menu_open.get())
        .on(move |e: &PopoverToggled| menu_open.set(e.open))
        .on(move |_: &PopoverClosed| menu_open.set(false))
        .children(items)
        .into_any()
    };
    if skin.builtin {
        menu(None)
    } else {
        confirm(
            *ui,
            I18N.tr_in(
                locale,
                "skins-delete-confirm",
                &[("name", skin.name.as_str().into())],
            ),
            ui.now_t("skins-delete"),
            move |armed| menu(Some(armed)),
            move || Msg::Skin(SkinMsg::Delete(rid.clone())),
        )
    }
}

/// One skin in the list view: swatches, name, badges and its detail line.
pub(super) fn skin_list_row(
    ui: Ui,
    skin: &SkinRow,
    selected: bool,
    previewing: Signal<Option<String>>,
    locale: Locale,
) -> AnyView {
    let swatch = |color: [f32; 4]| {
        widget(
            Stack::row(0.0)
                .width(LengthSpec::Px(SWATCH))
                .height(LengthSpec::Px(SWATCH))
                .radius(RadiusTier::Full)
                .border(SemanticColorRole::BorderStrong, crate::ui::kit::HAIRLINE)
                .with_layout(move |l| {
                    l.paint_colors.background = Some(nana_ui_core::PaintColor::srgb(color))
                }),
        )
        .into_any()
    };
    // The "Fallback font" badge sits with the tags; the detail line only
    // names the missing family, so it stays one line in every language.
    let fallback = uses_fallback_font(skin).then(|| {
        unshrinking(widget(
            StatusBadge::new(
                I18N.t_in(locale, "skins-fallback-font"),
                StatusTone::Warning,
            )
            .compact(true),
        ))
    });
    let (compat_short, compat_full) = skin.skin.as_ref().map_or((None, None), |sk| {
        crate::ui::scene::check_global_skin_compat_for_ui(*ui, sk, locale)
    });
    let incompat_badge = compat_full.as_ref().map(|_| {
        unshrinking(widget(
            StatusBadge::new(I18N.t_in(locale, "skins-incompatible"), StatusTone::Danger)
                .compact(true),
        ))
    });
    let mut detail = detail_line(ui, skin, locale);
    if let Some(reason) = compat_full.as_deref() {
        detail = format!("{detail} · {reason}");
    }
    let usable = skin.error.is_none() && compat_full.is_none();
    let _ = compat_short;
    let previewed = previewed(ui, previewing, skin.id.clone());
    let trailing = widget(
        Stack::row(0.0)
            .gap_step(gap::step::CONTROL)
            .align(AlignSpec::Center),
    )
    .children((
        selected.then(|| current_badge(ui)),
        (!selected && usable).then(|| apply_button(ui, skin.id.clone(), previewed.clone())),
        skin_actions(ui, skin, locale),
    ));
    // The current skin keeps a 3px accent bar; the row being previewed
    // takes the selected fill.
    widget(
        Stack::row(0.0)
            .width(LengthSpec::Fill)
            .with_layout(|l| l.position = PositionSpec::Relative),
    )
    .children((
        previewable(
            widget(
                ListItem::new(skin.name.clone())
                    .style({
                        let mut st = ListItem::new("").style;
                        let l = Arc::make_mut(&mut st.layout);
                        l.flex_grow = Some(1.0);
                        l.flex_shrink = Some(1.0);
                        l.min_width = Some(LengthSpec::Px(0.0));
                        l.padding_top = Some(LengthSpec::Px(inset::BAR_Y));
                        l.padding_bottom = Some(LengthSpec::Px(inset::BAR_Y));
                        st
                    })
                    .auto_height(true),
            ),
            previewing,
            skin,
            previewed,
        )
        .leading(
            widget(Stack::row(0.0).gap_step(gap::step::TIGHT)).children((
                swatch(skin.box_color),
                swatch(skin.text_color),
                swatch(skin.accent),
            )),
        )
        .content(
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::HAIR)
                    .grow(1.0)
                    .shrink(1.0)
                    .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0))),
            )
            .children((
                // A long name is cut before the tags and the badge are.
                widget(
                    Stack::row(0.0)
                        .gap_step(gap::step::TIGHT)
                        .align(AlignSpec::Center)
                        .width(LengthSpec::Fill)
                        .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0))),
                )
                .children((
                    widget(Text::new(skin.name.clone()).style({
                        let mut st = Type::Label.one_line();
                        Arc::make_mut(&mut st.layout).flex_grow = Some(0.0);
                        st
                    })),
                    badges(locale, skin)
                        .into_iter()
                        .map(unshrinking)
                        .collect::<Vec<_>>(),
                    incompat_badge,
                    fallback,
                )),
                hint(detail),
            )),
        )
        .trailing(trailing),
        widget({
            let bar = Stack::column(0.0)
                .width(LengthSpec::Px(ACCENT_BAR.0))
                .with_layout(accent_bar_layout);
            if selected {
                bar.surface(SemanticColorRole::Accent)
            } else {
                bar
            }
        }),
    ))
    .into_any()
}

/// The body family a skin asks for first, which this system lacks.
pub(super) fn missing_family(row: &SkinRow) -> Option<&str> {
    row.skin
        .as_ref()?
        .fonts
        .body
        .families
        .first()
        .map(String::as_str)
}

/// "Light · Classic": the skin's tone and tags on one line.
pub(super) fn tag_line(locale: Locale, row: &SkinRow) -> String {
    let tone = if row.dark { "dark" } else { "light" };
    std::iter::once(tone)
        .chain(row.tags.iter().map(String::as_str))
        .map(|t| tag_label(locale, t))
        .collect::<Vec<_>>()
        .join(" · ")
}

/// Whether `skin` loads but lacks its body font, so it is drawn in a
/// fallback font and says so.
pub(super) fn uses_fallback_font(skin: &SkinRow) -> bool {
    skin.error.is_none() && skin.fallback_font
}

/// The list row's detail line: why a skin is broken, else its description
/// or author and version; then the family a fallback-font skin lacks.
pub(super) fn detail_line(ui: Ui, skin: &SkinRow, locale: Locale) -> String {
    let detail = match &skin.error {
        Some(e) => format!("{} · {e}", ui.now_t("skins-broken")),
        None if !skin.description.is_empty() && skin.builtin => skin.description.clone(),
        None if skin.builtin => ui.now_t("skins-builtin"),
        None => format!(
            "{} · {}",
            I18N.tr_in(
                locale,
                "skins-by",
                &[("author", skin.author.as_str().into())]
            ),
            I18N.tr_in(
                locale,
                "skins-version",
                &[("version", skin.version.as_str().into())]
            )
        ),
    };
    match missing_family(skin).filter(|_| uses_fallback_font(skin)) {
        Some(family) => format!(
            "{detail} · {}",
            I18N.tr_in(
                locale,
                "skins-fallback-font-missing",
                &[("family", family.into())]
            )
        ),
        None => detail,
    }
}

/// The "Current" badge of the active skin.
pub(super) fn current_badge(ui: Ui) -> AnyView {
    widget(StatusBadge::new(ui.now_t("skins-active"), StatusTone::Success).compact(true)).into_any()
}

/// `view` at its own width: a row cuts its neighbours before it.
pub(super) fn unshrinking(view: impl IntoView) -> AnyView {
    widget(Stack::row(0.0).with_layout(|l| l.flex_shrink = Some(0.0)))
        .children(view)
        .into_any()
}

/// A skin's row or card `item`: selected while `previewed` holds, and
/// previewing the skin when activated.
pub(super) fn previewable(
    item: El<ListItem>,
    previewing: Signal<Option<String>>,
    skin: &SkinRow,
    previewed: impl Fn() -> bool + Send + 'static,
) -> El<ListItem> {
    let pick = skin.clone();
    item.bind(move |i: &mut ListItem| i.selected = previewed())
        .on(move |_: &Activate| crate::ui::settings::preview::select(previewing, &pick))
}

/// One skin in the grid: a thumbnail of its box over its name and tags.
/// The previewed card takes the selected fill; the current skin carries a
/// "Current" badge in its name row and a 3px accent bar.
pub(super) fn skin_card(
    ui: Ui,
    skin: &SkinRow,
    current: bool,
    previewing: Signal<Option<String>>,
    locale: Locale,
) -> AnyView {
    let (compat_short, compat_full) = skin.skin.as_ref().map_or((None, None), |sk| {
        crate::ui::scene::check_global_skin_compat_for_ui(*ui, sk, locale)
    });
    let usable = skin.error.is_none() && compat_full.is_none();
    let previewed = previewed(ui, previewing, skin.id.clone());
    let well = super::skin_grid::thumb_well(skin, THUMB_H, ui.chrome.chrome_dark.get_untracked());
    let (tags, tone) = match (&skin.error, &compat_short) {
        (Some(_), _) => (I18N.t_in(locale, "skins-broken"), SemanticColorRole::Danger),
        (None, Some(reason)) => (reason.clone(), SemanticColorRole::Danger),
        (None, None) => (tag_line(locale, skin), SemanticColorRole::Muted),
    };
    // "· Fallback font" never shrinks: when the line is too long for the
    // card (English, Japanese), the tags are cut, not the hint.
    let font_note = uses_fallback_font(skin).then(|| {
        let mut st = Type::Caption.style();
        let l = Arc::make_mut(&mut st.layout);
        l.white_space = nana_ui_core::WhiteSpaceSpec::Nowrap;
        l.flex_shrink = Some(0.0);
        widget(
            Text::new(format!(" · {}", I18N.t_in(locale, "skins-fallback-font")))
                .style(st)
                .color(SemanticColorRole::Muted),
        )
    });
    let tags_row = widget(
        Stack::row(0.0)
            .width(LengthSpec::Fill)
            .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0))),
    )
    .children((
        widget(
            Text::new(tags)
                .style({
                    // Shrinks with an ellipsis but does not grow, so the
                    // hint follows the tags rather than the card's edge.
                    let mut st = Type::Caption.one_line();
                    Arc::make_mut(&mut st.layout).flex_grow = Some(0.0);
                    st
                })
                .color(tone),
        ),
        font_note,
    ));
    let name_row = widget(
        Stack::row(0.0)
            .gap_step(gap::step::TIGHT)
            .align(AlignSpec::Center)
            .width(LengthSpec::Fill)
            .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0))),
    )
    .children((
        widget(Text::new(skin.name.clone()).style(Type::Label.one_line())),
        // The current skin's badge takes the Apply button's place, off the
        // thumbnail, so no box is covered.
        current.then(|| unshrinking(current_badge(ui))),
        (!current && !usable && compat_full.is_some()).then(|| {
            unshrinking(widget(
                StatusBadge::new(I18N.t_in(locale, "skins-incompatible"), StatusTone::Danger)
                    .compact(true),
            ))
        }),
        (!current && usable)
            .then(|| unshrinking(apply_button(ui, skin.id.clone(), previewed.clone()))),
        skin_actions(ui, skin, locale),
    ));
    let card = previewable(
        widget(
            ListItem::new(skin.name.clone())
                .style({
                    let mut st = ListItem::new("")
                        .style
                        .border(SemanticColorRole::BorderSoft, crate::ui::kit::HAIRLINE)
                        .radius(nana_ui_core::RadiusTier::Md);
                    st.set_control_padding_x(None);
                    let l = Arc::make_mut(&mut st.layout);
                    l.width = Some(LengthSpec::Fill);
                    l.padding_left = Some(LengthSpec::Px(inset::BAR_Y));
                    l.padding_right = Some(LengthSpec::Px(inset::BAR_Y));
                    l.padding_top = Some(LengthSpec::Px(inset::BAR_Y));
                    l.padding_bottom = Some(LengthSpec::Px(inset::BAR_Y));
                    st
                })
                .auto_height(true),
        ),
        previewing,
        skin,
        previewed,
    )
    .content(crate::ui::kit::skin_card_tile(
        well,
        widget(
            Stack::column(0.0)
                .gap_step(gap::step::HAIR)
                .width(LengthSpec::Fill)
                .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0))),
        )
        .children((name_row, tags_row))
        .into_any(),
        None,
        gap::step::CONTROL,
        inset::CHIP_Y,
    ));
    widget(Stack::column(0.0).with_layout(|l| {
        l.position = PositionSpec::Relative;
        // Three to a row; the half pixel keeps rounding from wrapping one.
        l.width = Some(crate::ui::surface::calc(
            100.0 / 3.0,
            -GRID_GAP * 2.0 / 3.0 - 0.5,
        ));
    }))
    .children((
        card,
        current.then(|| {
            widget(
                Stack::column(0.0)
                    .width(LengthSpec::Px(ACCENT_BAR.0))
                    .surface(SemanticColorRole::Accent)
                    .radius(nana_ui_core::RadiusTier::Xs)
                    .with_layout(|l| {
                        l.position = PositionSpec::Absolute;
                        l.offset_left = Some(LengthSpec::Px(0.0));
                        l.offset_top = Some(LengthSpec::Px(ACCENT_BAR.1));
                        l.offset_bottom = Some(LengthSpec::Px(ACCENT_BAR.1));
                    }),
            )
        }),
    ))
    .into_any()
}

/// Grid or list: a two-state toggle of two icons in one outlined pill, the
/// current view selected. Fixed width, so it never wraps.
pub(super) fn view_switch(ui: Ui, grid: Signal<bool>) -> AnyView {
    let item = |icon: nana_ui::runtime::Icon, key: &str, as_grid: bool| {
        widget(
            IconButton::new(icon, ui.now_t(key))
                .size(ControlSize::Small)
                .with_tooltip(ui.now_t(key)),
        )
        .bind(move |b: &mut IconButton| b.selected = grid.get() == as_grid)
        .on(move |_: &Activate| grid.set(as_grid))
        .into_any()
    };
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::HAIR)
            .align(AlignSpec::Center)
            .padding_step(inset::step::CHIP_Y, inset::step::CHIP_Y)
            .border(SemanticColorRole::BorderSoft, crate::ui::kit::HAIRLINE)
            .radius(nana_ui_core::RadiusTier::Md)
            .with_layout(|l| {
                l.flex_shrink = Some(0.0);
            }),
    )
    .children((
        item(ti::LAYOUT_GRID, "skins-view-grid", true),
        item(ti::LIST, "skins-view-list", false),
    ))
    .into_any()
}

/// `light`, `dark` or a tag from [`nanatype_skin::SKIN_TAGS`], localized.
pub(super) fn tag_label(locale: Locale, tag: &str) -> String {
    I18N.t_in(locale, &format!("skins-tag-{tag}"))
}

/// The light/dark badge and the tag badges of a skin that loads.
pub(super) fn badges(locale: Locale, row: &SkinRow) -> Vec<AnyView> {
    if row.error.is_some() {
        return Vec::new();
    }
    let tone = if row.dark { "dark" } else { "light" };
    std::iter::once(tone)
        .chain(row.tags.iter().map(String::as_str))
        .map(|t| {
            widget(StatusBadge::new(tag_label(locale, t), StatusTone::Neutral).compact(true))
                .into_any()
        })
        .collect()
}

/// Whether `row` passes the picker's filter (`light`, `dark` or a tag).
pub(super) fn matches_filter(row: &SkinRow, filter: Option<&str>) -> bool {
    match filter {
        None => true,
        Some("light") => !row.dark,
        Some("dark") => row.dark,
        Some(tag) => row.tags.iter().any(|t| t == tag),
    }
}

/// Chips that narrow the list: all, light, dark, then every tag in use;
/// then the grid/list switch.
pub(super) fn skin_filters(ui: Ui, filter: Signal<Option<String>>, grid: Signal<bool>) -> AnyView {
    dynamic(
        move || {
            (
                filter.get(),
                ui.media.skins.with(|s| Arc::as_ptr(s) as usize),
                ui.chrome.locale.get(),
            )
        },
        move |(current, _, locale)| {
            let rows = ui.media.skins.get_untracked();
            let mut keys: Vec<Option<String>> =
                vec![None, Some("light".into()), Some("dark".into())];
            for tag in nanatype_skin::SKIN_TAGS {
                if rows.iter().any(|r| r.tags.iter().any(|t| t == tag)) {
                    keys.push(Some((*tag).to_owned()));
                }
            }
            let chips: Vec<AnyView> = keys
                .into_iter()
                .map(|key| {
                    let text = match &key {
                        None => I18N.t_in(*locale, "skins-filter-all"),
                        Some(tag) => tag_label(*locale, tag),
                    };
                    let selected = *current == key;
                    widget(Chip::new(text).selected(selected).size(ControlSize::Small))
                        .on_cx(move |_, _: &Activate, _| filter.set(key.clone()))
                        .into_any()
                })
                .collect();
            // The chips wrap among themselves; the grid/list toggle keeps
            // the top right of the row, beside the first line, in every
            // language.
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::GROUP)
                    .align(AlignSpec::Start)
                    .width(LengthSpec::Fill),
            )
            .children((
                widget(
                    Stack::row(0.0)
                        .gap_step(gap::step::TIGHT)
                        .wrap(true)
                        .align(AlignSpec::Center)
                        .grow(1.0)
                        .shrink(1.0)
                        .with_layout(|l| {
                            l.min_width = Some(LengthSpec::Px(0.0));
                            // The switch is a chip tall plus its inset and
                            // outline; the first line of chips sits on its
                            // middle.
                            l.padding_top =
                                Some(LengthSpec::Px(inset::CHIP_Y + crate::ui::kit::HAIRLINE));
                            l.row_gap = Some(LengthSpec::Px(gap::TIGHT));
                        }),
                )
                .children(chips),
                view_switch(ui, grid),
            ))
            .into_any()
        },
    )
    .into_any()
}

/// A live sample of the previewed skin (the active one by default) with the
/// user's personalisation, scaled to fit the page.
pub(super) fn skin_preview(ui: Ui, previewing: Signal<Option<String>>) -> AnyView {
    crate::ui::settings::preview::view(ui, previewing)
}
