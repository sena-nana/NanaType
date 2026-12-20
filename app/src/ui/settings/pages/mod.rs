//! The settings pages, one module per page; [`page`] picks one.

/// A [`row`] with a [`switch`] bound to the `bool` at `$field` of the
/// settings (`toggle_row!(ui, "history-name", history.show_name, SettingsMsg::SetHistoryName)`). Its hint
/// is the `{key}-hint` message, when there is one.
macro_rules! toggle_row {
    ($ui:expr, $key:literal, $($field:ident).+, $msg:expr) => {
        row(
            $ui,
            $key,
            hint_key($key).as_deref(),
            switch($ui, |s| s.$($field).+, $msg),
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
mod interaction;
mod lyrics;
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
pub(crate) use self::output::{spout_plugin, spout_plugin_with};
pub use self::profiles::import_dialog;
pub(crate) use self::windows::scene_template_select;

use self::about::controls;

fn active_circle_button(
    ui: Ui,
    active: bool,
    active_key: &str,
    inactive_key: &str,
    on_activate: impl Fn() -> Msg + Send + 'static,
) -> AnyView {
    let key = if active { active_key } else { inactive_key };
    let glyph = if active { ti::CIRCLE_CHECK } else { ti::CIRCLE };
    widget(
        IconButton::new(glyph, ui.now_t(key))
            .size(ControlSize::Small)
            .selected(active)
            .with_tooltip(ui.now_t(key)),
    )
    .on_cx(move |_, _: &Activate, cx| {
        if !active {
            cx.dispatch_program_all(on_activate());
        }
    })
    .into_any()
}

fn icon_action(
    ui: Ui,
    key: &str,
    glyph: nana_ui::runtime::Icon,
    msg: impl Fn() -> Msg + Send + 'static,
) -> AnyView {
    crate::ui::kit::icon_action(glyph, ui.now_t(key), true, msg)
}

use std::collections::HashMap;
use std::sync::Arc;

use crate::i18n::Locale;
use nana_ui::ButtonKind;
use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{AnyView, IntoView, Signal, dynamic, signal, widget};
use nana_ui::runtime::{
    ActionMenu, ActionMenuItem, Activate, Button, Chip, ColorChanged, IconButton, IconGlyph,
    ListItem, PopoverClosed, PopoverToggled, ScrollAxes, ScrollView, Select, SelectChanged,
    SelectOption, Stack, StatusBadge, Switch, Text, TextChanged, ToggleChanged,
};
use nana_ui_core::{
    AlignSpec, JustifySpec, LengthSpec, PositionSpec, RadiusTier, SemanticColorRole,
};
use nana_ui_core::{ControlSize, StatusTone};
use nanatype_model::{AfterLine, EntranceKind, Overflow, Rgba8, VtsReset};
use nanatype_playback::QueuePolicy;
use nanatype_settings::{
    CaptureBackground, ChromeMode, ContrastMode, HideLatest, HistoryDirection, HistorySync,
    InputKey, InputMode, InputPresence, Lock, NameSide, Refusal, Settings,
};

use super::controls::*;
use super::{
    AssetsVoiceTab, DanmakuHistoryTab, LookPlaybackTab, Page, SettingsRoute, StreamExtendTab,
    TypingHotkeysTab,
};
use crate::msg::SettingsMsg;
use crate::msg::{ChatMsg, FileTarget, GlobalAction, Msg, Shortcut, WindowMsg};
use crate::services::hotkeys::HotkeyState;
use crate::ui::{I18N, LinkState, SkinRow, Ui};

fn subtabs_bar(ui: Ui, page: Page) -> AnyView {
    use nana_ui::runtime::view::segmented_option;
    use nana_ui::runtime::{SegmentedControl, SegmentedOptionChosen};
    let opts: Vec<AnyView> = page
        .subtab_routes()
        .iter()
        .copied()
        .map(|route| {
            let key = route.subtab_key().expect("subtab route has label key");
            segmented_option(ui.now_t(key))
                .selected(move || ui.settings_ui.route.get() == route)
                .on_cx(move |_, _: &SegmentedOptionChosen, cx| {
                    cx.dispatch_program_all(Msg::Window(WindowMsg::SettingsTarget {
                        route,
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

pub fn page(ui: Ui, route: SettingsRoute) -> AnyView {
    let body: AnyView = match route {
        SettingsRoute::General => general::general(ui),
        SettingsRoute::RolesProfiles => general::roles_profiles_page(ui),
        SettingsRoute::TypingHotkeys(tab) => {
            let content = match tab {
                TypingHotkeysTab::Typing => crate::ui::kit::sections((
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
                )),
                TypingHotkeysTab::Hotkeys => hotkeys::hotkeys(ui),
            };
            crate::ui::kit::sections((subtabs_bar(ui, Page::TypingHotkeys), content))
        }
        SettingsRoute::LookPlayback(tab) => {
            if tab == LookPlaybackTab::Skins && ui.settings_ui.skins_library.get_untracked() {
                skins::library(ui)
            } else {
                let content = match tab {
                    LookPlaybackTab::Skins => crate::ui::kit::sections((
                        skins::skins(ui),
                        collapsible_advanced(
                            ui,
                            "settings-advanced-title",
                            skins::skins_advanced(ui),
                        ),
                    )),
                    LookPlaybackTab::Playback => playback::playback(ui),
                    LookPlaybackTab::Sound => playback::sound(ui),
                    LookPlaybackTab::Windows => crate::ui::kit::sections((
                        windows::windows(ui),
                        collapsible_advanced(
                            ui,
                            "settings-advanced-title",
                            windows::windows_advanced(ui),
                        ),
                    )),
                };
                crate::ui::kit::sections((subtabs_bar(ui, Page::LookPlayback), content))
            }
        }
        SettingsRoute::AssetsVoice(tab) => {
            // The speech page keeps its model and download options inline.
            let content = match tab {
                AssetsVoiceTab::Assets => crate::ui::kit::sections((
                    assets::assets(ui),
                    collapsible_advanced(
                        ui,
                        "settings-advanced-title",
                        assets::assets_advanced(ui),
                    ),
                )),
                AssetsVoiceTab::Voice => speech::settings(ui),
            };
            crate::ui::kit::sections((subtabs_bar(ui, Page::AssetsVoice), content))
        }
        SettingsRoute::DanmakuHistory(tab) => {
            let content = match tab {
                DanmakuHistoryTab::Platforms => platforms::platforms(ui),
                DanmakuHistoryTab::ChatPanel => chat_panel::chat_panel(ui),
                DanmakuHistoryTab::History => crate::ui::kit::sections((
                    history::history(ui),
                    collapsible_advanced(
                        ui,
                        "settings-advanced-title",
                        history::history_advanced(ui),
                    ),
                )),
                DanmakuHistoryTab::Interaction => interaction::interaction(ui),
            };
            crate::ui::kit::sections((subtabs_bar(ui, Page::DanmakuHistory), content))
        }
        SettingsRoute::StreamExtend(tab) => {
            let content = match tab {
                StreamExtendTab::Output => crate::ui::kit::sections((
                    output::output(ui),
                    collapsible_advanced(
                        ui,
                        "settings-advanced-title",
                        output::output_advanced(ui),
                    ),
                )),
                StreamExtendTab::Integrations => crate::ui::kit::sections((
                    integrations::integrations(ui),
                    collapsible_advanced(
                        ui,
                        "settings-advanced-title",
                        integrations::integrations_advanced(ui),
                    ),
                )),
                StreamExtendTab::Packages => anchor("packages", crate::ui::plugins::settings(ui)),
                StreamExtendTab::Lyrics => lyrics::lyrics(ui),
            };
            crate::ui::kit::sections((subtabs_bar(ui, Page::StreamExtend), content))
        }
        SettingsRoute::About => about::about(ui),
    };
    body
}

/// The open route's title key.
pub fn title_key(_ui: Ui, route: SettingsRoute) -> &'static str {
    route.page().label_key()
}

/// The page under `route` that is open in its place, if one is: its title
/// key and its back button's label key.
pub fn subpage(ui: Ui, route: SettingsRoute) -> Option<(&'static str, &'static str)> {
    (route == SettingsRoute::LookPlayback(LookPlaybackTab::Skins)
        && ui.settings_ui.skins_library.get_untracked())
    .then_some(("skins-library", "skins-library-back"))
}

/// Back from the page under `route` to `route` itself.
pub fn close_subpage(ui: Ui, route: SettingsRoute) {
    if route.page() == Page::LookPlayback {
        ui.settings_ui.skins_library.set(false);
    }
}

/// The open route's page-wide actions, shown in its header.
pub fn actions(ui: Ui, route: SettingsRoute) -> Option<AnyView> {
    match route {
        SettingsRoute::LookPlayback(LookPlaybackTab::Skins)
            if ui.settings_ui.skins_library.get_untracked() =>
        {
            Some(tool(ui, ti::DOWNLOAD, "skins-import", || {
                Msg::PickFile(FileTarget::ImportSkin)
            }))
        }
        SettingsRoute::LookPlayback(LookPlaybackTab::Skins) => Some(skins::library_button(ui)),
        SettingsRoute::DanmakuHistory(DanmakuHistoryTab::ChatPanel) => {
            Some(tool(ui, ti::MESSAGES, "chat-open-panel", || {
                Msg::Chat(ChatMsg::Show)
            }))
        }
        SettingsRoute::DanmakuHistory(DanmakuHistoryTab::History) => {
            Some(crate::ui::kit::hstack((
                history::page_link(
                    ui,
                    SettingsRoute::LookPlayback(LookPlaybackTab::Windows),
                    "settings-subtab-windows",
                ),
                history::page_link(
                    ui,
                    SettingsRoute::StreamExtend(StreamExtendTab::Output),
                    "settings-subtab-output",
                ),
            )))
        }
        SettingsRoute::StreamExtend(StreamExtendTab::Output) => {
            Some(tool(ui, ti::PLAYER_PLAY, "output-sample", || {
                Msg::PlaySample
            }))
        }
        SettingsRoute::StreamExtend(StreamExtendTab::Packages) => {
            Some(crate::ui::plugins::actions(ui))
        }
        _ => None,
    }
}

/// "Follow system" and every language by its own name.
pub(crate) fn language_options(ui: Ui) -> Vec<(String, String)> {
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
        |v| SettingsMsg::SetLocale((v != "system").then(|| v.to_owned())),
    )
}

/// `{key}-hint`, when that message exists.
fn hint_key(key: &str) -> Option<String> {
    let hint = format!("{key}-hint");
    I18N.has(&hint).then_some(hint)
}
