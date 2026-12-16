//! Host-owned package, plugin consent, and review views rendered with NanaUI widgets.
mod consent;
mod list;
mod provenance;

pub use consent::{activation, activation_dialog};
pub(crate) use list::sticker_status;
pub use list::{PackageFilter, actions, settings};
pub use provenance::{Provenance, fingerprint, integrity_label, provenance_label};

use crate::msg::Msg;
use crate::ui::ChromeStage;
use crate::ui::kit::{self, Type};
use nana_ui::runtime::Text;
use nana_ui::runtime::view::AnyView;
use nana_ui_core::SemanticColorRole;

/// A row's icon action: `glyph`, named and tipped by `key`.
pub(super) fn icon_action(
    chrome: ChromeStage,
    key: &str,
    glyph: nana_ui::runtime::Icon,
    msg: impl Fn() -> Msg + Send + 'static,
) -> AnyView {
    kit::icon_action(glyph, chrome.now_t(key), true, msg)
}

/// [`readable`] in the caption role.
pub(super) fn caption(value: impl Into<String>) -> Text {
    readable(value)
        .style({
            let mut st = Type::Caption.style();
            kit::wrap_anywhere(&mut st);
            st
        })
        .color(SemanticColorRole::Muted)
}

pub(super) fn provided(chrome: ChromeStage, text: &str) -> String {
    if text.is_empty() {
        chrome.now_t("package-unspecified")
    } else {
        text.into()
    }
}

pub(super) fn readable(value: impl Into<String>) -> Text {
    let mut text = Type::Body.text(value);
    kit::wrap_anywhere(&mut text.style);
    text
}
