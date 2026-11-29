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
mod onboarding;
mod output;
mod platforms;
mod playback;
mod profiles;
mod skin_grid;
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
use crate::msg::{ChatMsg, FileTarget, GlobalAction, Msg, Shortcut};
use crate::services::hotkeys::HotkeyState;
use crate::ui::{I18N, LinkState, SkinRow, Ui};
use crate::windows::WindowKind;

pub fn page(ui: Ui, page: Page) -> AnyView {
    let body = match page {
        Page::General => general::general(ui),
        Page::Profiles => general::profiles_page(ui),
        // How lines are typed, who says them and the keys for both.
        Page::Input => widget(Stack::column(0.0).gap_step(gap::step::SECTION))
            .children((
                general::input_page(ui),
                text_match::text_match(ui),
                general::characters_page(ui),
                hotkeys::hotkeys(ui),
            ))
            .into_any(),
        Page::Assets => assets::assets(ui),
        Page::Speech => speech::settings(ui),
        Page::ChatPanel => chat_panel::chat_panel(ui),
        Page::Skins if ui.skins_library.get_untracked() => skins::library(ui),
        Page::Skins => skins::skins(ui),
        Page::Playback => playback::playback(ui),
        Page::Windows => windows::windows(ui),
        Page::History => history::history(ui),
        Page::Platforms => platforms::platforms(ui),
        Page::Output => output::output(ui),
        Page::Integrations => integrations::integrations(ui),
        Page::Packages => crate::ui::plugins::settings(ui),
        Page::About => about::about(ui),
    };
    widget(Stack::column(0.0).gap_step(gap::step::SECTION))
        .children(body)
        .into_any()
}

/// The open page's title key: the first-run guide's while it stands in for
/// General.
pub fn title_key(ui: Ui, page: Page) -> &'static str {
    if page == Page::General && !ui.settings.with_untracked(|s| s.general.onboarding_done) {
        "onboard-title"
    } else {
        page.label_key()
    }
}

/// The page under `page` that is open in its place, if one is: its title
/// key and its back button's label key.
pub fn subpage(ui: Ui, page: Page) -> Option<(&'static str, &'static str)> {
    (page == Page::Skins && ui.skins_library.get_untracked())
        .then_some(("skins-library", "skins-library-back"))
}

/// Back from the page under `page` to `page` itself.
pub fn close_subpage(ui: Ui, page: Page) {
    if page == Page::Skins {
        ui.skins_library.set(false);
    }
}

/// The open page's page-wide actions, shown in its header.
pub fn actions(ui: Ui, page: Page) -> Option<AnyView> {
    match page {
        Page::Skins if ui.skins_library.get_untracked() => {
            Some(tool(ui, ti::DOWNLOAD, "skins-import", || {
                Msg::PickFile(FileTarget::ImportSkin)
            }))
        }
        Page::Skins => Some(skins::library_button(ui)),
        Page::Packages => Some(crate::ui::plugins::actions(ui)),
        Page::Platforms => Some(platforms::tabs(ui)),
        Page::ChatPanel => Some(tool(ui, ti::MESSAGES, "chat-open-panel", || {
            Msg::Chat(ChatMsg::Show)
        })),
        Page::Output => Some(tool(ui, ti::PLAYER_PLAY, "output-sample", || {
            Msg::PlaySample
        })),
        Page::History => Some(
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::TIGHT)
                    .align(AlignSpec::Center),
            )
            .children((
                history::page_link(ui, Page::Windows),
                history::page_link(ui, Page::Output),
            ))
            .into_any(),
        ),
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

/// The active character's name field, bound to the setting.
fn speaker_field(ui: Ui) -> AnyView {
    widget(
        Stack::row(0.0)
            .width(LengthSpec::Px(field::MD))
            .with_layout(|l| {
                l.flex_shrink = Some(0.0);
            }),
    )
    .children(text(
        ui,
        String::new(),
        field::MD,
        |s| s.general.active_character().name,
        |s, v| {
            let i = s.general.character;
            if let Some(c) = s.general.characters.get_mut(i) {
                c.name = v;
            }
        },
    ))
    .into_any()
}

fn mirror(ui: Ui) -> bool {
    ui.settings
        .with(|s| matches!(s.general.input_mode, InputMode::Mirror))
}

/// `{key}-hint`, when that message exists.
fn hint_key(key: &str) -> Option<String> {
    let hint = format!("{key}-hint");
    I18N.has(&hint).then_some(hint)
}
