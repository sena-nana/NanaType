//! Every settings row leaves its copy room to read and stays in its card.
//! A control slot that takes the row (a switching block's full-width
//! column, a confirmation's question on one line) or a wide control beside
//! a long hint squeezed the label and hint into a column a character or two
//! wide; a header sized to its content ran past the card's edge.
mod common;
use nanatype::ui::{Ui, settings};
use nanatype_i18n::Locale;
use nanatype_settings::Settings;
use std::sync::Arc;

/// Narrower than this, a text of a few characters reads as a column.
const MIN_TEXT_W: f32 = 120.0;

fn check_pages(pages: &[(settings::Page, usize)], configure: impl Fn(&mut Settings)) {
    let mut bad = Vec::new();
    for locale in Locale::ALL {
        // The window's narrowest, and a roomier one.
        for width in [720u32, 920] {
            for &(page, subtab) in pages {
                for advanced in [false, true] {
                    let mut s = Settings::default();
                    s.general.onboarding_done = true;
                    configure(&mut s);
                    let ui = Ui::new(Arc::new(s), common::skin("nanatype.halo"), locale);
                    ui.page.set(page);
                    ui.settings_subtab.set(subtab);
                    ui.settings_advanced_open.set(advanced);
                    let mut session =
                        common::session()
                            .themed(false)
                            .locale(locale)
                            .mount(width, 3000, move || settings::settings_window(ui));
                    for _ in 0..4 {
                        session.flush().unwrap();
                    }
                    let nodes = session.accessibility_dump();
                    let shown = nodes
                        .iter()
                        .filter(|n| n.bounds.width > 0.0 && n.bounds.height > 0.0);
                    // The cards' inner right edge, where their dividers end.
                    let right = shown
                        .clone()
                        .filter(|n| n.role == "separator")
                        .map(|n| n.bounds.x + n.bounds.width)
                        .fold(0.0f32, f32::max);
                    for n in shown {
                        let b = &n.bounds;
                        let chars = n.label.as_deref().map_or(0, |l| l.chars().count());
                        if n.role == "text" && chars >= 3 && b.height > 40.0 && b.width < MIN_TEXT_W {
                            bad.push(format!(
                                "{locale:?} {width} {page:?}[{subtab} adv={advanced}]: {:?} squeezed to {}px",
                                n.label, b.width
                            ));
                        }
                        if n.role != "generic" && right > 0.0 && b.x + b.width > right + 0.5 {
                            bad.push(format!(
                                "{locale:?} {width} {page:?}[{subtab} adv={advanced}]: {} {:?} ends at {}, past the card at {right}",
                                n.role,
                                n.label,
                                b.x + b.width
                            ));
                        }
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn settings_rows_leave_their_copy_room() {
    let targets: Vec<_> = settings::Page::ALL
        .into_iter()
        .flat_map(|p| (0..p.subtabs().len().max(1)).map(move |sub| (p, sub)))
        .collect();
    check_pages(&targets, |_| {});
}

#[test]
fn separate_danmaku_settings_rows_leave_their_copy_room() {
    check_pages(
        &[
            (settings::Page::DanmakuHistory, 2),
            (settings::Page::LookPlayback, 3),
            (settings::Page::StreamExtend, 0),
        ],
        |s| {
            s.history.chat.separate = true;
            s.output.danmaku.enabled = true;
        },
    );
}

#[test]
fn about_logs_card_places_hint_above_wide_button() {
    for locale in Locale::ALL {
        let ui = Ui::new(
            Arc::new(Settings::default()),
            common::skin("nanatype.halo"),
            locale,
        );
        ui.page.set(settings::Page::About);
        let mut session =
            common::session()
                .themed(false)
                .locale(locale)
                .mount(920, 3000, move || settings::settings_window(ui));
        for _ in 0..4 {
            session.flush().unwrap();
        }
        let nodes = session.accessibility_dump();
        let data_label = ui.now_t("about-data");
        let logs_label = ui.now_t("about-logs");
        let data_node = nodes
            .iter()
            .find(|n| n.role == "button" && n.label.as_deref() == Some(data_label.as_str()))
            .unwrap_or_else(|| panic!("{locale:?}: missing about-data button"));
        let logs_node = nodes
            .iter()
            .find(|n| n.role == "button" && n.label.as_deref() == Some(logs_label.as_str()))
            .unwrap_or_else(|| panic!("{locale:?}: missing about-logs button"));
        let right = nodes
            .iter()
            .filter(|n| n.role == "separator" && n.bounds.width > 0.0)
            .map(|n| n.bounds.x + n.bounds.width)
            .fold(0.0f32, f32::max);
        assert!(
            data_node.bounds.width > 0.0 && logs_node.bounds.width > 0.0,
            "{locale:?}: folder buttons must have positive width"
        );
        assert!(
            (data_node.bounds.y - logs_node.bounds.y).abs() <= 4.0,
            "{locale:?}: folder buttons should share one row: data={:?}, logs={:?}",
            data_node.bounds,
            logs_node.bounds
        );
        assert!(
            data_node.bounds.x + data_node.bounds.width <= logs_node.bounds.x + 0.5,
            "{locale:?}: folder buttons overlap: data={:?}, logs={:?}",
            data_node.bounds,
            logs_node.bounds
        );
        assert!(
            right == 0.0 || logs_node.bounds.x + logs_node.bounds.width <= right + 0.5,
            "{locale:?}: logs button ({:?}) outside card bounds (right={right})",
            logs_node.bounds
        );
    }
}
