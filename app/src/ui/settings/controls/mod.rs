//! Settings building blocks: a section, a labelled row, and controls bound to
//! one settings field each via typed [`crate::msg::SettingsMsg`] updates.

mod fields;
mod layout;
mod status;

use std::sync::LazyLock;

pub static ICON_PNG_B64: LazyLock<String> =
    LazyLock::new(|| crate::assets::base64(include_bytes!("../../../../assets/tray-64.png")));

pub use crate::ui::kit::{
    Row, Shown, Type, block, confirm, confirm_icon, field, gap, hint, icon, inset, lazy_shown_if,
    row_text, rows, shown_if,
};

pub use fields::{
    address, chat_filter_chips, code_text, color, dismissible_term_chips, live_select, number,
    number_unit, percent, percent_range, port, segmented, select, select_keys, select_width,
    slider, split_terms, switch, term_add_field, text,
};
pub use layout::{
    anchor, anchor_row, button, collapsible_advanced, empty_row, heading, info_tip, primary, row,
    row_live_hint, row_live_notice, row_status, row_status_text, row_tip, section, section_tools,
    section_with, subheading, toggled_section, tool, when_on,
};
pub use status::{
    bilibili_badge, comet_badge, describe_link_state, link_badge, links_pulsing, output_badge,
};
