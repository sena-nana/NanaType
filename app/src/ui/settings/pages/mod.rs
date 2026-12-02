//! The settings pages, one module per page; [`page`] picks one.

/// A [`row`] with a [`switch`] bound to the `bool` at `$field` of the
/// settings (`toggle_row!(ui, "history-name", history.show_name)`). Its hint
/// is the `{key}-hint` message, when there is one.
macro_rules! toggle_row {
    ($ui:expr, $key:literal, $($field:ident).+) => {
        row(
            $ui,
            $key,
            hint_key($key).as_deref(),
            switch($ui, |s| s.$($field).+, |s, v| s.$($field).+ = v),
        )
    };
}

mod about;
mod assets;
mod chat_panel;
mod general;
mod history;
mod hotkeys;
mod integrations;
mod output;
mod platforms;
mod playback;
mod profiles;
pub(crate) mod skin_grid;
mod skins;
mod speech;
mod text_match;
mod windows;

pub use self::about::font_licence_panel;
pub use self::hotkeys::action_name;
pub use self::profiles::import_dialog;

use self::about::{controls, icon_action};

use std::collections::HashMap;
use std::sync::Arc;

use nana_ui::ButtonKind;
use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{AnyView, IntoView, Signal, dynamic, signal, widget};
use nana_ui::runtime::{
    ActionMenu, ActionMenuItem, Activate, Button, Chip, ColorChanged, ColorField, IconButton,
    IconGlyph, ListItem, PopoverClosed, PopoverToggled, ScrollAxes, ScrollView, Select,
    SelectChanged, SelectOption, Stack, StatusBadge, Switch, Text, TextChanged, ToggleChanged,
};
use nana_ui::theme::space;
use nana_ui_core::{
    AlignSpec, BackgroundImage, JustifySpec, LengthSpec, OverflowSpec, PositionSpec, RadiusTier,
    SemanticColorMix, SemanticColorRole,
};
use nana_ui_core::{ControlSize, StatusTone};
use nanatype_i18n::Locale;
use nanatype_model::{AfterLine, EntranceKind, Overflow, Rgba8, VtsReset};
use nanatype_playback::QueuePolicy;
use nanatype_settings::{
    CaptureBackground, ChromeMode, ContrastMode, HideLatest, HistoryDirection, HistorySync,
    InputKey, InputMode, InputPresence, KeystrokeScheme, Lock, NameSide, QuickPhrase, Refusal,
    Settings,
};

use super::Page;
use super::controls::*;
use crate::msg::{ChatMsg, FileTarget, GlobalAction, Msg, Shortcut, WindowMsg};
use crate::services::hotkeys::HotkeyState;
use crate::ui::{I18N, LinkState, SkinRow, Ui};
use crate::windows::WindowKind;

fn subtabs_bar(ui: Ui, page: Page, tab_keys: &[&'static str]) -> AnyView {
    use nana_ui::runtime::view::segmented_option;
    use nana_ui::runtime::{SegmentedControl, SegmentedOptionChosen};
    let opts: Vec<AnyView> = tab_keys
        .iter()
        .enumerate()
        .map(|(idx, &key)| {
            segmented_option(ui.now_t(key))
                .selected(move || ui.settings_subtab.get() == idx)
                .on_cx(move |_, _: &SegmentedOptionChosen, cx| {
                    ui.settings_subtab.set(idx);
                    ui.settings_advanced_open.set(false);
                    ui.skins_library.set_if_changed(false);
                    cx.dispatch_program_all(Msg::Window(WindowMsg::SettingsTarget {
                        page,
                        subtab: idx,
                        advanced: false,
                    }));
                })
                .into_any()
        })
        .collect();
    widget(
        SegmentedControl::new()
            .size(ControlSize::Small)
            .label(ui.now_t(page.label_key())),
    )
    .key("settings-subtabs")
    .children(opts)
    .into_any()
}

pub fn page(ui: Ui, page: Page) -> AnyView {
    let sub = ui.settings_subtab.get_untracked();
    let body: AnyView = match page {
        Page::General => general::general(ui),
        Page::RolesProfiles => general::roles_profiles_page(ui),
        Page::TypingHotkeys => {
            let content = if sub == 1 {
                hotkeys::hotkeys(ui)
            } else {
                widget(Stack::column(0.0).gap_step(gap::step::SECTION))
                    .children((
                        general::input_page(ui),
                        text_match::text_match(ui),
                        collapsible_advanced(
                            ui,
                            "settings-advanced-title",
                            section(
                                ui,
                                "",
                                vec![
                                    general::mirror_stagger_row(ui),
                                    text_match::skip_symbols_row(ui),
                                ],
                            ),
                        ),
                    ))
                    .into_any()
            };
            widget(Stack::column(0.0).gap_step(gap::step::SECTION))
                .children((
                    subtabs_bar(ui, Page::TypingHotkeys, Page::TypingHotkeys.subtabs()),
                    content,
                ))
                .into_any()
        }
        Page::LookPlayback => {
            if sub == 0 && ui.skins_library.get_untracked() {
                skins::library(ui)
            } else {
                let content = match sub {
                    1 => playback::playback(ui),
                    2 => widget(Stack::column(0.0).gap_step(gap::step::SECTION))
                        .children((
                            windows::windows(ui),
                            collapsible_advanced(
                                ui,
                                "settings-advanced-title",
                                windows::windows_advanced(ui),
                            ),
                        ))
                        .into_any(),
                    _ => widget(Stack::column(0.0).gap_step(gap::step::SECTION))
                        .children((
                            skins::skins(ui),
                            collapsible_advanced(
                                ui,
                                "settings-advanced-title",
                                skins::skins_advanced(ui),
                            ),
                        ))
                        .into_any(),
                };
                widget(Stack::column(0.0).gap_step(gap::step::SECTION))
                    .children((
                        subtabs_bar(ui, Page::LookPlayback, Page::LookPlayback.subtabs()),
                        content,
                    ))
                    .into_any()
            }
        }
        Page::AssetsVoice => {
            let content = if sub == 1 {
                widget(Stack::column(0.0).gap_step(gap::step::SECTION))
                    .children((
                        speech::settings(ui),
                        collapsible_advanced(ui, "settings-advanced-title", speech::advanced(ui)),
                    ))
                    .into_any()
            } else {
                widget(Stack::column(0.0).gap_step(gap::step::SECTION))
                    .children((
                        assets::assets(ui),
                        collapsible_advanced(
                            ui,
                            "settings-advanced-title",
                            assets::assets_advanced(ui),
                        ),
                    ))
                    .into_any()
            };
            widget(Stack::column(0.0).gap_step(gap::step::SECTION))
                .children((
                    subtabs_bar(ui, Page::AssetsVoice, Page::AssetsVoice.subtabs()),
                    content,
                ))
                .into_any()
        }
        Page::DanmakuHistory => {
            let content = match sub {
                1 => chat_panel::chat_panel(ui),
                2 => widget(Stack::column(0.0).gap_step(gap::step::SECTION))
                    .children((
                        history::history(ui),
                        collapsible_advanced(
                            ui,
                            "settings-advanced-title",
                            history::history_advanced(ui),
                        ),
                    ))
                    .into_any(),
                _ => platforms::platforms(ui),
            };
            widget(Stack::column(0.0).gap_step(gap::step::SECTION))
                .children((
                    subtabs_bar(ui, Page::DanmakuHistory, Page::DanmakuHistory.subtabs()),
                    content,
                ))
                .into_any()
        }
        Page::StreamExtend => {
            let content = match sub {
                1 => widget(Stack::column(0.0).gap_step(gap::step::SECTION))
                    .children((
                        integrations::integrations(ui),
                        collapsible_advanced(
                            ui,
                            "settings-advanced-title",
                            integrations::integrations_advanced(ui),
                        ),
                    ))
                    .into_any(),
                2 => crate::ui::plugins::settings(ui),
                _ => widget(Stack::column(0.0).gap_step(gap::step::SECTION))
                    .children((
                        output::output(ui),
                        collapsible_advanced(
                            ui,
                            "settings-advanced-title",
                            output::output_advanced(ui),
                        ),
                    ))
                    .into_any(),
            };
            widget(Stack::column(0.0).gap_step(gap::step::SECTION))
                .children((
                    subtabs_bar(ui, Page::StreamExtend, Page::StreamExtend.subtabs()),
                    content,
                ))
                .into_any()
        }
        Page::About => about::about(ui),
    };
    widget(Stack::column(0.0).gap_step(gap::step::SECTION))
        .children(body)
        .into_any()
}

/// The open page's title key.
pub fn title_key(_ui: Ui, page: Page) -> &'static str {
    page.label_key()
}

/// The page under `page` that is open in its place, if one is: its title
/// key and its back button's label key.
pub fn subpage(ui: Ui, page: Page) -> Option<(&'static str, &'static str)> {
    (page == Page::LookPlayback
        && ui.settings_subtab.get_untracked() == 0
        && ui.skins_library.get_untracked())
    .then_some(("skins-library", "skins-library-back"))
}

/// Back from the page under `page` to `page` itself.
pub fn close_subpage(ui: Ui, page: Page) {
    if page == Page::LookPlayback {
        ui.skins_library.set(false);
    }
}

/// The open page's page-wide actions, shown in its header.
pub fn actions(ui: Ui, page: Page) -> Option<AnyView> {
    let sub = ui.settings_subtab.get_untracked();
    match page {
        Page::LookPlayback if sub == 0 && ui.skins_library.get_untracked() => {
            Some(tool(ui, ti::DOWNLOAD, "skins-import", || {
                Msg::PickFile(FileTarget::ImportSkin)
            }))
        }
        Page::LookPlayback if sub == 0 => Some(skins::library_button(ui)),
        Page::DanmakuHistory if sub == 1 => Some(tool(ui, ti::MESSAGES, "chat-open-panel", || {
            Msg::Chat(ChatMsg::Show)
        })),
        Page::DanmakuHistory if sub == 2 => Some(
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::TIGHT)
                    .align(AlignSpec::Center),
            )
            .children((
                history::page_link(ui, Page::LookPlayback, 2, "settings-subtab-windows"),
                history::page_link(ui, Page::StreamExtend, 0, "settings-subtab-output"),
            ))
            .into_any(),
        ),
        Page::StreamExtend if sub == 0 => Some(tool(ui, ti::PLAYER_PLAY, "output-sample", || {
            Msg::PlaySample
        })),
        Page::StreamExtend if sub == 2 => Some(crate::ui::plugins::actions(ui)),
        _ => None,
    }
}

/// "Follow system" and every language by its own name.
fn language_options(ui: Ui) -> Vec<(String, String)> {
    let mut langs = vec![("system".to_owned(), ui.now_t("general-language-system"))];
    langs.extend(
        Locale::ALL
            .iter()
            .map(|l| (l.tag().to_owned(), l.native_name().to_owned())),
    );
    langs
}

/// The language select, bound to the setting.
fn language_select(ui: Ui) -> AnyView {
    select(
        ui,
        language_options(ui),
        |s| s.general.locale.clone().unwrap_or_else(|| "system".into()),
        |s, v| s.general.locale = (v != "system").then(|| v.to_owned()),
    )
}

/// `{key}-hint`, when that message exists.
fn hint_key(key: &str) -> Option<String> {
    let hint = format!("{key}-hint");
    I18N.has(&hint).then_some(hint)
}
