//! The chat panel: how it reads, whichever platforms feed it — its style,
//! which kinds of message it lists, and quoting the replied-to message on
//! the box. (The settings are shared by all chat sources.)

use super::*;

pub(super) fn chat_panel(ui: Ui) -> AnyView {
    anchor(
        "chat-panel",
        section(
            ui,
            "chat-panel-display",
            vec![
                row(
                    ui,
                    "chat-panel-style",
                    None,
                    crate::ui::settings::chat_panel_style(ui),
                ),
                row(
                    ui,
                    "chat-filter-kinds",
                    None,
                    chat_filter_chips(
                        ui,
                        |s| &s.integrations.chat.panel,
                        crate::msg::ChatFilterTarget::Panel,
                    ),
                ),
                toggle_row!(
                    ui,
                    "int-chat-quote-display",
                    integrations.chat.quote_on_display,
                    SettingsMsg::SetChatQuoteOnDisplay
                ),
            ],
        ),
    )
}
