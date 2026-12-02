//! The settings window: a sidebar of pages and a scrolling page body.
//! Every control reads the settings signal and writes back through
//! [`Msg::Edit`], so the program stays the only owner of state.

pub(crate) mod controls;
mod pages;
pub mod preview;
mod search;
mod skin_params;
mod telegram;

pub use controls::{base64, links_pulsing};
pub use pages::{action_name, font_licence_panel};
pub(crate) use pages::skin_grid;

use std::sync::Arc;

use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{AnyView, IntoView, dynamic, widget};
use nana_ui::runtime::{
    Activate, Button, IconButton, ListItem, ScrollAxes, ScrollView, Stack, TextChanged, TextInput,
};
use nana_ui_core::ControlSize;
use nana_ui_core::{LengthSpec, SemanticColorRole};

use super::Ui;
use crate::msg::{Msg, WindowMsg};
use crate::ui::kit::{PAGE_HEADER_H, PAGE_MAX_W, SIDEBAR_W, Type, gap, icon, inset};

/// The panel and settings page use the same persisted style control.
pub(crate) fn chat_panel_style(ui: Ui) -> AnyView {
    use controls::{segmented, select_keys};
    use nanatype_settings::ChatPanelStyle;
    segmented(
        ui,
        select_keys(
            ui,
            &[
                ("compact", "chat-style-compact"),
                ("history", "chat-style-history"),
            ],
        ),
        |s| match s.integrations.chat.panel_style {
            ChatPanelStyle::Compact => "compact".into(),
            ChatPanelStyle::History => "history".into(),
        },
        |s, v| {
            s.integrations.chat.panel_style = match v {
                "history" => ChatPanelStyle::History,
                _ => ChatPanelStyle::Compact,
            }
        },
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Page {
    General,
    RolesProfiles,
    TypingHotkeys,
    LookPlayback,
    AssetsVoice,
    DanmakuHistory,
    StreamExtend,
    About,
}

impl Page {
    /// The 7 primary pages shown in the main sidebar list.
    pub const MAIN: [Self; 7] = [
        Self::General,
        Self::RolesProfiles,
        Self::TypingHotkeys,
        Self::LookPlayback,
        Self::AssetsVoice,
        Self::DanmakuHistory,
        Self::StreamExtend,
    ];

    /// Every page, in sidebar order (including pinned About).
    pub const ALL: [Self; 8] = [
        Self::General,
        Self::RolesProfiles,
        Self::TypingHotkeys,
        Self::LookPlayback,
        Self::AssetsVoice,
        Self::DanmakuHistory,
        Self::StreamExtend,
        Self::About,
    ];

    pub fn label_key(self) -> &'static str {
        match self {
            Self::General => "settings-general",
            Self::RolesProfiles => "settings-roles-profiles",
            Self::TypingHotkeys => "settings-typing-hotkeys",
            Self::LookPlayback => "settings-look-playback",
            Self::AssetsVoice => "settings-assets-voice",
            Self::DanmakuHistory => "settings-danmaku-history",
            Self::StreamExtend => "settings-stream-extend",
            Self::About => "settings-about",
        }
    }

    pub fn listed(self) -> bool {
        true
    }

    /// Sub-tab label keys shown at the top of `self` (empty when single-tabbed).
    pub const fn subtabs(self) -> &'static [&'static str] {
        match self {
            Self::TypingHotkeys => &["settings-subtab-typing", "settings-subtab-hotkeys"],
            Self::LookPlayback => &[
                "settings-subtab-skins",
                "settings-subtab-playback",
                "settings-subtab-windows",
            ],
            Self::AssetsVoice => &["settings-subtab-assets", "settings-subtab-voice"],
            Self::DanmakuHistory => &[
                "settings-subtab-platforms",
                "settings-subtab-chat-panel",
                "settings-subtab-history",
            ],
            Self::StreamExtend => &[
                "settings-subtab-output",
                "settings-subtab-integrations",
                "settings-subtab-packages",
            ],
            Self::General | Self::RolesProfiles | Self::About => &[],
        }
    }

    pub(crate) fn icon(self) -> nana_ui::runtime::Icon {
        match self {
            Self::General => ti::ADJUSTMENTS,
            Self::RolesProfiles => ti::BOOKMARKS,
            Self::TypingHotkeys => ti::KEYBOARD,
            Self::LookPlayback => ti::PALETTE,
            Self::AssetsVoice => ti::STICKER,
            Self::DanmakuHistory => ti::MESSAGES,
            Self::StreamExtend => ti::BROADCAST,
            Self::About => ti::INFO_CIRCLE,
        }
    }
}

/// One page's row: an icon (muted, accent when selected) and its name, on
/// the selected fill when it is the open page.
fn nav_row(ui: Ui, page: Page) -> AnyView {
    let selected = move || {
        !ui.playbook_open.get()
            && ui.settings_search.with(|q| q.trim().is_empty())
            && ui.page.get() == page
    };
    let mut item = ListItem::new("").size(nana_ui_core::ControlSize::Small);
    crate::ui::kit::accent_nav_item(&mut item);
    if page == Page::About {
        let layout = Arc::make_mut(&mut item.style.layout);
        layout.flex_grow = Some(1.0);
        layout.min_width = Some(LengthSpec::Px(0.0));
    }
    let row = widget(item)
        .bind(move |item: &mut ListItem| {
            let label = super::I18N.t_in(ui.locale.get(), page.label_key());
            if item.label != label {
                item.label = label;
            }
            item.selected = selected();
        })
        .leading(
            widget(nana_ui::runtime::IconGlyph::new(page.icon()).size(icon::MD)).bind(
                move |g: &mut nana_ui::runtime::IconGlyph| {
                    g.style.foreground = Some(if selected() {
                        SemanticColorRole::AccentText
                    } else {
                        SemanticColorRole::Muted
                    });
                },
            ),
        )
        .on_cx(move |_, _: &Activate, cx| {
            ui.playbook_open.set(false);
            ui.settings_search.set(String::new());
            ui.settings_advanced_open.set(false);
            ui.settings_subtab.set(0);
            ui.skins_library.set(false);
            cx.dispatch_program_all(Msg::Window(WindowMsg::SettingsPage(page)));
        });
    if page == Page::About {
        widget(
            Stack::row(0.0)
                .gap_step(gap::step::TIGHT)
                .width(LengthSpec::Fill)
                .align(nana_ui_core::AlignSpec::Center),
        )
        .children((row, theme_toggle(ui)))
        .into_any()
    } else {
        row.into_any()
    }
}

fn search_box(ui: Ui) -> AnyView {
    let mut input = crate::ui::kit::search_input("")
        .placeholder(ui.now_t("settings-search-placeholder"))
        .label(ui.now_t("settings-search-placeholder"))
        .size(ControlSize::Small);
    {
        let l = Arc::make_mut(&mut input.style.layout);
        l.flex_grow = Some(1.0);
        l.flex_shrink = Some(1.0);
        l.min_width = Some(LengthSpec::Px(0.0));
    }
    let field = widget(input)
        .key("settings-search-input")
        .bind(move |t: &mut TextInput| {
            let label = super::I18N.t_in(ui.locale.get(), "settings-search-placeholder");
            let label_arc: Arc<str> = label.as_str().into();
            if t.placeholder.as_ref() != label.as_str() {
                t.placeholder = Arc::clone(&label_arc);
            }
            if t.label.as_ref() != Some(&label_arc) {
                t.label = Some(label_arc);
            }
            let want = ui.settings_search.get();
            if t.state.value.as_ref() != want.as_str() {
                t.state.replace_value(want);
            }
        })
        .on(move |e: &TextChanged| ui.settings_search.set(e.value.to_string()));
    let clear = widget(
        IconButton::new(ti::X, ui.now_t("settings-search-clear"))
            .kind(nana_ui::ButtonKind::Subtle)
            .size(ControlSize::Small)
            .with_tooltip(ui.now_t("settings-search-clear")),
    )
    .key("settings-search-clear")
    .visible(move || !ui.settings_search.with(|q| q.is_empty()))
    .on(move |_: &Activate| ui.settings_search.set(String::new()));
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::HAIR)
            .width(LengthSpec::Fill)
            .align(nana_ui_core::AlignSpec::Center),
    )
    .children((field, clear))
    .into_any()
}

fn nav_playbook(ui: Ui) -> AnyView {
    let selected =
        move || ui.playbook_open.get() && ui.settings_search.with(|q| q.trim().is_empty());
    let mut item = ListItem::new("").size(ControlSize::Small);
    crate::ui::kit::accent_nav_item(&mut item);
    widget(item)
        .key("settings-nav-playbook")
        .bind(move |item: &mut ListItem| {
            let label = super::I18N.t_in(ui.locale.get(), "playbook-title");
            if item.label != label {
                item.label = label;
            }
            item.selected = selected();
        })
        .leading(
            widget(nana_ui::runtime::IconGlyph::new(ti::COMPASS).size(icon::MD)).bind(
                move |g: &mut nana_ui::runtime::IconGlyph| {
                    g.style.foreground = Some(if selected() {
                        SemanticColorRole::AccentText
                    } else {
                        SemanticColorRole::Muted
                    });
                },
            ),
        )
        .on(move |_: &Activate| {
            ui.playbook_open.set(true);
            ui.settings_search.set(String::new());
            ui.skins_library.set(false);
        })
        .into_any()
}

/// A square icon action that switches the application chrome between light and
/// dark. It follows the resolved appearance, so clicking while in system mode
/// chooses the opposite explicit mode in one step.
fn theme_toggle(ui: Ui) -> AnyView {
    let dark = ui.chrome_dark.get_untracked();
    let key = if dark {
        "settings-theme-switch-light"
    } else {
        "settings-theme-switch-dark"
    };
    widget(
        IconButton::new(if dark { ti::SUN } else { ti::MOON }, ui.now_t(key))
            .kind(nana_ui::ButtonKind::Subtle)
            .size(ControlSize::Small)
            .with_tooltip(ui.now_t(key)),
    )
    .bind(move |button: &mut IconButton| {
        let dark = ui.chrome_dark.get();
        let key = if dark {
            "settings-theme-switch-light"
        } else {
            "settings-theme-switch-dark"
        };
        let label: Arc<str> = ui.now_t(key).into();
        button.icon = if dark { ti::SUN } else { ti::MOON };
        button.label = Arc::clone(&label);
        if let Some(tooltip) = &mut button.tooltip {
            tooltip.label = label;
        }
    })
    .on_cx(move |_, _: &Activate, cx| {
        let dark = ui.chrome_dark.get_untracked();
        cx.dispatch_program_all(controls::edit(move |s| {
            s.accessibility.chrome = if dark {
                nanatype_settings::ChromeMode::Light
            } else {
                nanatype_settings::ChromeMode::Dark
            };
        }));
    })
    .into_any()
}

/// The app's logo at `size` px.
pub(crate) fn logo(size: f32) -> AnyView {
    widget(
        Stack::row(0.0)
            .width(LengthSpec::Px(size))
            .height(LengthSpec::Px(size))
            .with_layout(|l| {
                l.flex_shrink = Some(0.0);
                l.paint.background_layers = vec![nana_ui_core::BackgroundImage::url_with_fit(
                    format!("data:image/png;base64,{}", controls::ICON_PNG_B64.as_str()),
                    nana_ui_core::BackgroundImageFit::Contain,
                )];
            }),
    )
    .into_any()
}

fn sidebar(ui: Ui) -> AnyView {
    let items: Vec<AnyView> = Page::MAIN
        .into_iter()
        .filter(|page| page.listed())
        .map(|page| nav_row(ui, page))
        .collect();
    widget(
        Stack::row(0.0)
            .width(LengthSpec::Px(SIDEBAR_W))
            .surface(SemanticColorRole::Subtle)
            .align(nana_ui_core::AlignSpec::Stretch)
            .with_layout(|l| {
                l.height = Some(LengthSpec::Fill);
                l.flex_shrink = Some(0.0);
            }),
    )
    .children((
        widget(
            Stack::fill_column(0.0)
                .gap_step(gap::step::TIGHT)
                .padding_step(inset::step::BAR_X, inset::step::BAR_Y)
                .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0))),
        )
        .children((
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::CONTROL)
                    .height(LengthSpec::Px(PAGE_HEADER_H - inset::BAR_Y))
                    .padding_xy(inset::CHIP_X, 0.0)
                    .align(nana_ui_core::AlignSpec::Center)
                    .with_layout(|l| l.flex_shrink = Some(0.0)),
            )
            .children((logo(icon::LG + gap::TIGHT), Type::Brand.view("NanaType"))),
            search_box(ui),
            nav_playbook(ui),
            crate::ui::kit::rule(),
            // Run the scrollbar out into the sidebar's own padding, so it sits
            // beside the rows instead of over them.
            widget(scroll_view().gutter_theme(nana_ui_core::ThemeToken::Space(inset::step::BAR_X)))
                .children(widget(Stack::column(0.0).gap_step(gap::step::HAIR)).children(items)),
            // Keep About reachable while the navigation above scrolls on short screens.
            widget(Stack::column(0.0).with_layout(|l| l.flex_shrink = Some(0.0)))
                .children(nav_row(ui, Page::About)),
        )),
        // The hairline between the sidebar and the page.
        widget(
            Stack::column(0.0)
                .width(LengthSpec::Px(crate::ui::kit::HAIRLINE))
                .surface(SemanticColorRole::BorderSoft)
                .with_layout(|l| {
                    l.height = Some(LengthSpec::Fill);
                    l.flex_shrink = Some(0.0);
                }),
        ),
    ))
    .into_any()
}

fn simple_header(ui: Ui, title_key: &str, right: Option<AnyView>) -> AnyView {
    widget(
        Stack::column(0.0)
            .surface(SemanticColorRole::Surface)
            .with_layout(|l| l.flex_shrink = Some(0.0)),
    )
    .children((
        widget(
            Stack::row(0.0)
                .gap_step(gap::step::GROUP)
                .width(LengthSpec::Fill)
                .padding_step(inset::step::PAGE, inset::step::CARD)
                .align(nana_ui_core::AlignSpec::Center)
                .with_layout(|l| l.min_height = Some(LengthSpec::Px(PAGE_HEADER_H))),
        )
        .children((
            widget(crate::ui::kit::grow_column(gap::HAIR))
                .children(controls::heading(ui, title_key)),
            right,
        )),
        crate::ui::kit::rule(),
    ))
    .into_any()
}

/// A page's fixed header: its title, its page-wide actions on the right, a
/// hairline under it. A page under another (the skin library) leads with a
/// back button to it.
fn page_header(ui: Ui, page: Page) -> AnyView {
    let sub = pages::subpage(ui, page);
    let title = sub.map_or_else(|| pages::title_key(ui, page), |(title, _)| title);
    let back = sub.map(|(_, back)| {
        let label = ui.now_t(back);
        widget(
            IconButton::new(ti::ARROW_LEFT, label.clone())
                .kind(nana_ui::ButtonKind::Subtle)
                .size(ControlSize::Small)
                .with_tooltip(label),
        )
        .on(move |_: &Activate| pages::close_subpage(ui, page))
    });
    widget(
        Stack::column(0.0)
            .surface(SemanticColorRole::Surface)
            .with_layout(|l| l.flex_shrink = Some(0.0)),
    )
        .children((
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::GROUP)
                    .width(LengthSpec::Fill)
                    .padding_step(inset::step::PAGE, inset::step::CARD)
                    .align(nana_ui_core::AlignSpec::Center)
                    .with_layout(|l| l.min_height = Some(LengthSpec::Px(PAGE_HEADER_H))),
            )
            .children((
                back,
                widget(crate::ui::kit::grow_column(gap::HAIR))
                    .children(controls::heading(ui, title)),
                pages::actions(ui, page),
            )),
            crate::ui::kit::rule(),
        ))
        .into_any()
}

fn scroll_view() -> ScrollView {
    // Size the viewport from the window, rather than its overflowing content.
    ScrollView::new(ScrollAxes::Vertical).with_layout(|l| {
        l.flex_grow = Some(1.0);
        l.flex_shrink = Some(1.0);
        l.height = Some(LengthSpec::Px(0.0));
        l.min_height = Some(LengthSpec::Px(0.0));
    })
}

pub fn settings_window(ui: Ui) -> impl IntoView {
    let body = widget(
        Stack::row(0.0)
            .width(LengthSpec::Fill)
            .height(LengthSpec::Fill)
            .surface(SemanticColorRole::Background)
            .align(nana_ui_core::AlignSpec::Stretch),
    )
    .children((
        sidebar(ui),
        widget(Stack::fill_column(0.0)).children(
            dynamic(
                // A newly opened page starts at its top, regardless of how far
                // the previous page was scrolled.
                move || {
                    (
                        ui.page.get(),
                        ui.settings_subtab.get(),
                        ui.locale.get(),
                        ui.skins_library.get(),
                        ui.playbook_open.get(),
                        ui.settings_search.get(),
                    )
                },
                move |(page, _, _, _, playbook, query)| {
                    let trimmed = query.trim();
                    let (header, content) = if !trimmed.is_empty() {
                        let clear = widget(
                            Button::new(ui.now_t("settings-search-clear"))
                                .kind(nana_ui::ButtonKind::Subtle)
                                .size(ControlSize::Small),
                        )
                        .on(move |_: &Activate| ui.settings_search.set(String::new()))
                        .into_any();
                        (
                            simple_header(ui, "settings-search-results", Some(clear)),
                            search::results_page(ui, trimmed),
                        )
                    } else if *playbook {
                        (
                            simple_header(ui, "playbook-title", None),
                            crate::ui::playbook::settings_view(ui),
                        )
                    } else {
                        (page_header(ui, *page), pages::page(ui, *page))
                    };
                    widget(Stack::fill_column(0.0))
                        .children((
                            header,
                            widget(scroll_view()).children(
                                widget(
                                    Stack::column(0.0)
                                        .width(LengthSpec::Fill)
                                        .align(nana_ui_core::AlignSpec::Center)
                                        .padding_step(inset::step::PAGE, inset::step::PAGE),
                                )
                                .children(
                                    widget(
                                        Stack::column(0.0)
                                            .max_width(PAGE_MAX_W)
                                            .width(LengthSpec::Fill),
                                    )
                                    .children(content),
                                ),
                            ),
                        ))
                        .into_any()
                },
            )
            // The switch's own container must fill too, or the scroll view collapses.
            .grow(),
        ),
    ));
    widget(
        Stack::column(0.0)
            .width(LengthSpec::Fill)
            .height(LengthSpec::Fill)
            .with_layout(|l| l.position = nana_ui_core::PositionSpec::Relative),
    )
    .children((
        body,
        widget(nana_ui::runtime::OverlayHost::new())
            .css(nana_ui::runtime::view::css! {position: absolute; inset: 0;})
            .children((super::twitch::confirm_dialog(ui), pages::import_dialog(ui))),
    ))
}
