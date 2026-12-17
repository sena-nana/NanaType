//! The sensitive words the input box points out while typing
//! (`nanatype_model::textmatch`).

use super::*;

/// The alert's card: the switch and the list.
pub(super) fn text_match(ui: Ui) -> AnyView {
    anchor(
        "text-match",
        toggled_section(
            ui,
            "text-match",
            toggle_row!(
                ui,
                "text-match-alert",
                text_match.alert,
                SettingsMsg::SetTextMatchAlert
            ),
            |s| s.text_match.alert,
            vec![
                row(
                    ui,
                    "text-match-add",
                    Some("text-match-add-hint"),
                    add_field(ui),
                ),
                words(ui),
            ],
        ),
    )
}

pub(super) fn skip_symbols_row(ui: Ui) -> Row {
    anchor_row(
        "text-match-skip-symbols",
        toggle_row!(
            ui,
            "text-match-skip-symbols",
            text_match.skip_symbols,
            SettingsMsg::SetTextMatchSkipSymbols
        ),
    )
}

/// A field that adds what is typed (several words at once, separated by
/// commas or pasted one per line) when Enter or the button is pressed.
fn add_field(ui: Ui) -> AnyView {
    term_add_field(ui, "text-match-add-placeholder", 4096, true, |text| {
        Msg::Settings(SettingsMsg::AddAlertWords(text))
    })
}

/// Chips drawn at most; an imported list of thousands is only counted past
/// this.
const SHOWN_WORDS: usize = 300;

/// The list as removable chips, newest last, with a way to empty it (asked
/// twice, as an imported list is not typed again in a hurry).
fn words(ui: Ui) -> Row {
    block(dynamic(
        move || {
            ui.chrome
                .settings
                .with(|s| s.text_match.alert_words.clone())
        },
        move |list| {
            if list.is_empty() {
                return hint(ui.now_t("text-match-empty"));
            }
            widget(Stack::column(0.0).gap_step(gap::step::CONTROL))
                .children((
                    dismissible_term_chips(ui, &list, Some(SHOWN_WORDS), |gone| {
                        SettingsMsg::RemoveAlertWord(gone)
                    }),
                    widget(
                        Stack::row(0.0)
                            .gap_step(gap::step::CONTROL)
                            .wrap(true)
                            .align(AlignSpec::Center),
                    )
                    .children((
                        hint(I18N.tr_in(
                            ui.chrome.locale.get_untracked(),
                            "text-match-count",
                            &[("count", list.len().into())],
                        )),
                        confirm(
                            *ui,
                            ui.now_t("text-match-clear-confirm"),
                            ui.now_t("text-match-clear"),
                            move |armed| {
                                widget(
                                    Button::new(ui.now_t("text-match-clear"))
                                        .kind(ButtonKind::Subtle)
                                        .size(ControlSize::Small),
                                )
                                .on(move |_: &Activate| armed.set(true))
                                .into_any()
                            },
                            || Msg::Settings(SettingsMsg::ClearAlertWords),
                        ),
                    )),
                ))
                .into_any()
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::split_terms;

    #[test]
    fn typed_lists_split_on_lines_and_commas() {
        let words: Vec<&str> = split_terms(" 甲 ,乙，丙、丁\n戊\n\n").collect();
        assert_eq!(words, ["甲", "乙", "丙", "丁", "戊"]);
    }
}
