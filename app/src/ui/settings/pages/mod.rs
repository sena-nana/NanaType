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
mod auto_match;
mod backup;
mod characters;
mod chat_panel;
mod components;
mod general;
mod history;
mod hotkeys;
mod integrations;
mod interaction;
mod look;
mod lyrics;
mod output;
mod platforms;
mod playback;
pub(crate) mod skin_grid;
mod skins;
mod speech;

pub use self::about::font_licence_panel;
pub use self::backup::import_dialog;
pub use self::characters::open as open_characters;
pub(crate) use self::components::component_name;
pub use self::hotkeys::action_name;
pub(crate) use self::output::{spout_plugin, spout_plugin_with};

use self::about::controls;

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
use nanatype_model::{AfterLine, EntranceKind, Rgba8, VtsReset};
use nanatype_playback::QueuePolicy;
use nanatype_settings::{
    CaptureBackground, ChromeMode, ContrastMode, HideLatest, HistoryDirection, HistorySync,
    InputKey, InputMode, InputPresence, Lock, NameSide, Refusal, Settings,
};

use super::controls::*;
use super::{
    AssetsVoiceTab, DanmakuHistoryTab, LookPlaybackTab, Page, SettingsRoute, StreamTab,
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
        SettingsRoute::TypingHotkeys(tab) => {
            let content = match tab {
                TypingHotkeysTab::Typing => crate::ui::kit::sections((
                    general::input_page(ui),
                    collapsible_advanced(
                        ui,
                        "settings-advanced-title",
                        section(ui, "", vec![general::mirror_stagger_row(ui)]),
                    ),
                )),
                TypingHotkeysTab::AutoMatch => auto_match::page(ui),
                TypingHotkeysTab::Hotkeys => hotkeys::hotkeys(ui),
            };
            crate::ui::kit::sections((subtabs_bar(ui, Page::TypingHotkeys), content))
        }
        SettingsRoute::LookPlayback(tab) => {
            if tab == LookPlaybackTab::Components && ui.settings_ui.skins_library.get_untracked() {
                skins::library(ui)
            } else if tab == LookPlaybackTab::Components
                && ui.settings_ui.skin_settings.get_untracked()
            {
                crate::ui::kit::sections((
                    skins::skins(ui),
                    collapsible_advanced(ui, "settings-advanced-title", skins::skins_advanced(ui)),
                ))
            } else if let Some(id) =
                open_component(ui).filter(|_| tab == LookPlaybackTab::Components)
            {
                components::detail(ui, id)
            } else {
                let content = match tab {
                    LookPlaybackTab::Playback => playback::playback(ui),
                    LookPlaybackTab::Sound => playback::sound(ui),
                    LookPlaybackTab::Components => crate::ui::kit::sections((
                        components::components(ui),
                        collapsible_advanced(
                            ui,
                            "settings-advanced-title",
                            components::components_advanced(ui),
                        ),
                    )),
                };
                crate::ui::kit::sections((look::look_bar(ui), look::look_notice(ui), content))
            }
        }
        SettingsRoute::AssetsVoice(tab) => {
            // The speech page keeps its model and download options inline.
            let content = match tab {
                AssetsVoiceTab::Stickers => assets::stickers(ui),
                AssetsVoiceTab::Phrases => assets::phrases(ui),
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
        SettingsRoute::Stream(tab) => {
            let content = match tab {
                StreamTab::Output => crate::ui::kit::sections((
                    output::output(ui),
                    collapsible_advanced(
                        ui,
                        "settings-advanced-title",
                        output::output_advanced(ui),
                    ),
                )),
                StreamTab::Integrations => crate::ui::kit::sections((
                    integrations::integrations(ui),
                    collapsible_advanced(
                        ui,
                        "settings-advanced-title",
                        integrations::integrations_advanced(ui),
                    ),
                )),
                StreamTab::Lyrics => lyrics::lyrics(ui),
            };
            crate::ui::kit::sections((subtabs_bar(ui, Page::Stream), content))
        }
        SettingsRoute::Packages => anchor("packages", crate::ui::plugins::settings(ui)),
        SettingsRoute::About => about::about(ui),
    };
    body
}

/// The open route's title key.
pub fn title_key(_ui: Ui, route: SettingsRoute) -> &'static str {
    route.page().label_key()
}

/// The component whose page is open in place of the Components list, while
/// it is still in use.
pub fn open_component(ui: Ui) -> Option<crate::windows::OverlayId> {
    if ui.settings_ui.skin_settings.get() {
        return None;
    }
    ui.settings_ui
        .component
        .get()
        .filter(|id| ui.chrome.settings.with(|s| components::in_use_now(s, id)))
}

/// The page under `route` that is open in its place, if one is: its title
/// and its back button's label key.
pub fn subpage(ui: Ui, route: SettingsRoute) -> Option<(String, &'static str)> {
    match route {
        SettingsRoute::LookPlayback(LookPlaybackTab::Components) => {
            if ui.settings_ui.skins_library.get_untracked() {
                return Some((ui.now_t("skins-library"), "skins-library-back"));
            }
            if ui.settings_ui.skin_settings.get_untracked() {
                return Some((skins::current_name(ui), "components-back"));
            }
            nana_ui::runtime::view::untrack(|| open_component(ui))
                .map(|id| (component_name(ui, &id), "components-back"))
        }
        _ => None,
    }
}

/// Back from the page under `route` to `route` itself.
pub fn close_subpage(ui: Ui, route: SettingsRoute) {
    if route.page() == Page::LookPlayback {
        ui.settings_ui.skins_library.set(false);
        ui.settings_ui.skin_settings.set(false);
        ui.settings_ui.component.set(None);
    }
}

/// The open route's page-wide actions, shown in its header.
pub fn actions(ui: Ui, route: SettingsRoute) -> Option<AnyView> {
    match route {
        SettingsRoute::LookPlayback(LookPlaybackTab::Components) => {
            if ui.settings_ui.skins_library.get_untracked() {
                return Some(tool(ui, ti::DOWNLOAD, "skins-import", || {
                    Msg::PickFile(FileTarget::ImportSkin)
                }));
            }
            if ui.settings_ui.skin_settings.get_untracked() {
                return None;
            }
            let open = nana_ui::runtime::view::untrack(|| open_component(ui));
            open.is_none().then(|| {
                crate::ui::kit::hstack((skins::library_button(ui), components::add_menu(ui)))
            })
        }
        SettingsRoute::DanmakuHistory(DanmakuHistoryTab::ChatPanel) => {
            Some(tool(ui, ti::MESSAGES, "chat-open-panel", || {
                Msg::Chat(ChatMsg::Show)
            }))
        }
        SettingsRoute::DanmakuHistory(DanmakuHistoryTab::History) => {
            Some(crate::ui::kit::hstack((
                history::page_link(
                    ui,
                    SettingsRoute::LookPlayback(LookPlaybackTab::Components),
                    "settings-subtab-components",
                ),
                history::page_link(
                    ui,
                    SettingsRoute::Stream(StreamTab::Output),
                    "settings-subtab-output",
                ),
            )))
        }
        SettingsRoute::Stream(StreamTab::Output) => {
            Some(tool(ui, ti::PLAYER_PLAY, "output-sample", || {
                Msg::PlaySample
            }))
        }
        SettingsRoute::Packages => Some(crate::ui::plugins::actions(ui)),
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
