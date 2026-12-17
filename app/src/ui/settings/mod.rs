//! The settings window: a sidebar of pages and a scrolling page body.
//! Every control reads the settings signal and writes back through
//! [`SettingsMsg`], so the program stays the only owner of state.

pub(crate) mod controls;
mod pages;
pub mod preview;
mod search;
mod telegram;

pub use controls::links_pulsing;
pub use pages::{action_name, font_licence_panel};
pub(crate) use pages::{language_options, skin_grid, spout_plugin};
pub use search::{open_result as open_search_result, result_ids as search_result_ids};

use std::sync::Arc;

use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{AnyView, IntoView, dynamic, widget};
use nana_ui::runtime::{Activate, Button, IconButton, ListItem, ScrollAxes, ScrollView, Stack};
use nana_ui_core::ControlSize;
use nana_ui_core::{LengthSpec, SemanticColorRole};

use super::Ui;
use crate::msg::{Msg, SettingsMsg, WindowMsg};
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
        |v| {
            SettingsMsg::SetChatPanelStyle(match v {
                "history" => ChatPanelStyle::History,
                _ => ChatPanelStyle::Compact,
            })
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
                "settings-subtab-sound",
                "settings-subtab-windows",
            ],
            Self::AssetsVoice => &["settings-subtab-assets", "settings-subtab-voice"],
            Self::DanmakuHistory => &[
                "settings-subtab-platforms",
                "settings-subtab-chat-panel",
                "settings-subtab-history",
                "settings-subtab-interaction",
            ],
            Self::StreamExtend => &[
                "settings-subtab-output",
                "settings-subtab-integrations",
                "settings-subtab-packages",
                "settings-subtab-lyrics",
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

fn nav_item(
    ui: Ui,
    glyph: nana_ui::runtime::Icon,
    label_key: &'static str,
    fill_row: bool,
    selected: impl Fn() -> bool + Send + Sync + Copy + 'static,
) -> nana_ui::runtime::view::El<ListItem> {
    let mut item = ListItem::new("").size(ControlSize::Small);
    crate::ui::kit::accent_nav_item(&mut item);
    if fill_row {
        let layout = Arc::make_mut(&mut item.style.layout);
        layout.flex_grow = Some(1.0);
        layout.min_width = Some(LengthSpec::Px(0.0));
    }
    widget(item)
        .bind(move |item: &mut ListItem| {
            let label = super::I18N.t_in(ui.chrome.locale.get(), label_key);
            if item.label != label {
                item.label = label;
            }
            item.selected = selected();
        })
        .leading(
            widget(nana_ui::runtime::IconGlyph::new(glyph).size(icon::MD)).bind(
                move |g: &mut nana_ui::runtime::IconGlyph| {
                    g.style.foreground = Some(if selected() {
                        SemanticColorRole::AccentText
                    } else {
                        SemanticColorRole::Muted
                    });
                },
            ),
        )
}

/// One page's row: an icon (muted, accent when selected) and its name, on
/// the selected fill when it is the open page.
fn nav_row(ui: Ui, page: Page) -> AnyView {
    let selected = move || {
        !ui.input.playbook_open.get()
            && ui.settings_ui.search.with(|q| q.trim().is_empty())
            && ui.settings_ui.page.get() == page
    };
    let row = nav_item(
        ui,
        page.icon(),
        page.label_key(),
        page == Page::About,
        selected,
    )
    .on_cx(move |_, _: &Activate, cx| {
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
    let text = move |key: &'static str| {
        move || -> Arc<str> { super::I18N.t_in(ui.chrome.locale.get(), key).into() }
    };
    crate::ui::kit::search_input(ui.settings_ui.search)
        .placeholder(text("settings-search-placeholder"))
        .accessible_name(text("settings-search-placeholder"))
        .clear_label(text("settings-search-clear"))
        .size(ControlSize::Small)
        .input_key("settings-search-input")
        .clear_key("settings-search-clear")
        .into_any()
}

fn nav_playbook(ui: Ui) -> AnyView {
    let selected =
        move || ui.input.playbook_open.get() && ui.settings_ui.search.with(|q| q.trim().is_empty());
    nav_item(ui, ti::COMPASS, "playbook-title", false, selected)
        .key("settings-nav-playbook")
        .on(move |_: &Activate| {
            ui.input.playbook_open.set(true);
            ui.settings_ui.search.set(String::new());
            ui.settings_ui.skins_library.set(false);
        })
        .into_any()
}

/// A square icon action that switches the application chrome between light and
/// dark. It follows the resolved appearance, so clicking while in system mode
/// chooses the opposite explicit mode in one step.
fn theme_toggle(ui: Ui) -> AnyView {
    let dark = ui.chrome.chrome_dark.get_untracked();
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
        let dark = ui.chrome.chrome_dark.get();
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
        let dark = ui.chrome.chrome_dark.get_untracked();
        cx.dispatch_program_all(Msg::Settings(SettingsMsg::SetChromeMode(if dark {
            nanatype_settings::ChromeMode::Light
        } else {
            nanatype_settings::ChromeMode::Dark
        })));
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

fn header_bar(ui: Ui, back: Option<AnyView>, title_key: &str, right: Option<AnyView>) -> AnyView {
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
                .children(controls::heading(ui, title_key)),
            right,
        )),
        crate::ui::kit::rule(),
    ))
    .into_any()
}

fn simple_header(ui: Ui, title_key: &str, right: Option<AnyView>) -> AnyView {
    header_bar(ui, None, title_key, right)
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
        .into_any()
    });
    header_bar(ui, back, title, pages::actions(ui, page))
}

/// A setting another view can open Settings at: its page, then scrolled so
/// the row or group titled `title_key` is in view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingsAnchor {
    pub page: Page,
    pub subtab: usize,
    /// Open the page's advanced options too (the setting lives there).
    pub advanced: bool,
    /// The i18n key of the row or group title to bring into view.
    pub title_key: &'static str,
}

/// How long a reveal waits for its page to lay out (and an advanced section
/// to finish opening) before it is dropped.
const REVEAL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2);
/// Most room left above a revealed setting, so its group's title shows too.
const REVEAL_LEAD: f32 = 96.0;

impl SettingsAnchor {
    /// Appearance & Playback → Windows → custom scene overlays.
    pub const CUSTOM_OVERLAYS: Self = Self {
        page: Page::LookPlayback,
        subtab: 3,
        advanced: false,
        title_key: "windows-custom-section",
    };
    /// Appearance & Playback → Windows → advanced: each overlay's capture background.
    pub const WINDOW_CAPTURE: Self = Self {
        page: Page::LookPlayback,
        subtab: 3,
        advanced: true,
        title_key: "windows-background",
    };

    /// Open Settings at this setting: its page, then scrolled to it.
    pub fn open(self, ui: Ui) -> Msg {
        ui.settings_ui
            .reveal
            .set(Some((self, std::time::Instant::now())));
        Msg::Window(WindowMsg::SettingsTarget {
            page: self.page,
            subtab: self.subtab,
            advanced: self.advanced,
        })
    }
}

/// Scroll the Settings page to a pending [`SettingsAnchor`] once its title has
/// laid out. Dropped if the user has left its page, is searching, or it never
/// appears.
pub fn sync_reveal(ui: Ui, doc: &mut nana_ui::runtime::RuntimeDocument) {
    let Some((anchor, since)) = ui.settings_ui.reveal.get_untracked() else {
        return;
    };
    let here = (
        ui.settings_ui.page.get_untracked(),
        ui.settings_ui.subtab.get_untracked(),
    );
    let searching = !ui
        .settings_ui
        .search
        .with_untracked(|q| q.trim().is_empty());
    if here != (anchor.page, anchor.subtab) || searching || since.elapsed() > REVEAL_TIMEOUT {
        ui.settings_ui.reveal.set(None);
        return;
    }
    // A layout from before the jump (the search results, say) may hold the
    // same title: read only one made for the page as it now is.
    if crate::needs_redraw(doc) {
        return;
    }
    let Some(scroll) = ui.settings_ui.scroll.get_untracked() else {
        return;
    };
    let label = super::I18N.t_in(ui.chrome.locale.get_untracked(), anchor.title_key);
    let world = doc.context().world();
    let Some(view) = world.layout_box(scroll).filter(|b| b.height > 0.0) else {
        return;
    };
    let inside = |mut id| {
        while let Some(parent) = world.parent_id(id) {
            if parent == scroll {
                return true;
            }
            id = parent;
        }
        false
    };
    // The first node titled so, in reading order: a group's heading or a row's label.
    let Some(target) = world
        .project_accessibility_in_viewport(doc.document())
        .into_iter()
        .filter(|n| n.label.as_deref() == Some(label.as_str()) && inside(n.id))
        .find_map(|n| world.layout_box(n.id).filter(|b| b.height > 0.0))
    else {
        return;
    };
    // Layout boxes are content positions; the scroll offset is applied on top.
    let top = target.y - view.y;
    let current = world.scroll_offset(scroll).unwrap_or_default().y;
    if top >= current && top + target.height <= current + view.height {
        ui.settings_ui.reveal.set(None);
        return;
    }
    let want = (top - (view.height * 0.2).min(REVEAL_LEAD)).max(0.0);
    let entity = nana_ui::runtime::Entity::<ScrollView>::from_stable_id(scroll);
    let _ = doc
        .context_mut()
        .scroll_to(entity, nana_ui::runtime::ScrollOffset { x: 0.0, y: want });
    // An advanced section still opening has not made its full scroll range
    // yet: keep trying until the offset lands, within the timeout.
    let reached = doc
        .context()
        .world()
        .scroll_offset(scroll)
        .is_some_and(|o| (o.y - want).abs() < 1.0);
    if reached {
        ui.settings_ui.reveal.set(None);
    }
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
                        ui.settings_ui.page.get(),
                        ui.settings_ui.subtab.get(),
                        ui.chrome.locale.get(),
                        ui.settings_ui.skins_library.get(),
                        ui.input.playbook_open.get(),
                        ui.settings_ui.search.get(),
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
                        .on(move |_: &Activate| ui.settings_ui.search.set(String::new()))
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
                    let readonly_banner = ui.settings_ui.readonly.get().then(|| {
                        widget(
                            Stack::row(0.0)
                                .padding_step(inset::step::PAGE, inset::step::ROW_Y)
                                .width(LengthSpec::Fill),
                        )
                        .key("settings-readonly-banner")
                        .children(crate::ui::kit::callout(
                            crate::ui::kit::Tone::Warning,
                            ui.now_t("settings-readonly-banner"),
                        ))
                    });
                    widget(Stack::fill_column(0.0))
                        .children((
                            header,
                            readonly_banner,
                            widget(scroll_view())
                                .node_ref(ui.settings_ui.scroll)
                                .children(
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
                                        .key("settings-page-column")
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
            .children((
                super::twitch::confirm_dialog(ui),
                pages::import_dialog(ui),
                super::plugins::activation_dialog(ui),
            )),
    ))
}
