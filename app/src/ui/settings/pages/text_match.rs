//! The sensitive words the input box points out while typing
//! (`nanatype_model::textmatch`).

use nana_ui::runtime::{ChipDismissed, TextInput, TextSubmitted};

use super::*;

/// The alert's card: the switch and the list.
pub(super) fn text_match(ui: Ui) -> AnyView {
    toggled_section(
        ui,
        "text-match",
        toggle_row!(ui, "text-match-alert", text_match.alert),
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
    )
}

pub(super) fn skip_symbols_row(ui: Ui) -> Row {
    toggle_row!(ui, "text-match-skip-symbols", text_match.skip_symbols)
}

/// Split what was typed into words: one per line, or separated by commas
/// or the ideographic comma.
fn split_words(text: &str) -> impl Iterator<Item = &str> {
    text.split(['\n', ',', '，', '、'])
        .map(str::trim)
        .filter(|w| !w.is_empty())
}

/// A field that adds what is typed (several words at once, separated by
/// commas or pasted one per line) when Enter or the button is pressed.
fn add_field(ui: Ui) -> AnyView {
    let draft = signal(String::new());
    let add = move || {
        let text = draft.get_untracked();
        draft.set(String::new());
        edit(move |s| {
            s.text_match.add_words(split_words(&text));
        })
    };
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::CONTROL)
            .wrap(true)
            .justify(JustifySpec::End)
            .shrink(1.0)
            .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0)))
            .align(AlignSpec::Center),
    )
    .children((
        widget(
            Stack::row(0.0)
                .width(LengthSpec::Px(field::MD))
                .shrink(1.0)
                .with_layout(|l| l.min_width = Some(LengthSpec::Px(field::SM))),
        )
        .children(
            widget(
                crate::ui::kit::text_input("")
                    .placeholder(ui.now_t("text-match-add-placeholder"))
                    .size(ControlSize::Small),
            )
            .bind(move |input: &mut TextInput| {
                let text = draft.get();
                if input.state.value.as_ref() != text.as_str() {
                    input.state.replace_value(text);
                }
            })
            .on(move |e: &TextChanged| draft.set(e.value.chars().take(4096).collect()))
            .on_cx(move |_, _: &TextSubmitted, cx| cx.dispatch_program_all(add())),
        ),
        button(ui, "text-match-add-button", add),
    ))
    .into_any()
}

/// Chips drawn at most; an imported list of thousands is only counted past
/// this.
const SHOWN_WORDS: usize = 300;

/// The list as removable chips, newest last, with a way to empty it (asked
/// twice, as an imported list is not typed again in a hurry).
fn words(ui: Ui) -> Row {
    block(dynamic(
        move || ui.settings.with(|s| s.text_match.alert_words.clone()),
        move |list| {
            if list.is_empty() {
                return hint(ui.now_t("text-match-empty"));
            }
            let remove = ui.now_t("text-match-remove");
            let chips: Vec<AnyView> = list
                .iter()
                .take(SHOWN_WORDS)
                .map(|word| {
                    let gone = word.clone();
                    widget(
                        Chip::new(word.as_str())
                            .dismissible(true)
                            .close_label(remove.clone())
                            .size(ControlSize::Small),
                    )
                    .on_cx(move |_, _: &ChipDismissed, cx| {
                        let gone = gone.clone();
                        cx.dispatch_program_all(edit(move |s| {
                            s.text_match.alert_words.retain(|w| *w != gone);
                        }))
                    })
                    .into_any()
                })
                .collect();
            widget(Stack::column(0.0).gap_step(gap::step::CONTROL))
                .children((
                    widget(
                        Stack::row(0.0)
                            .gap_step(gap::step::TIGHT)
                            .wrap(true)
                            .width(LengthSpec::Fill),
                    )
                    .children(chips),
                    widget(
                        Stack::row(0.0)
                            .gap_step(gap::step::CONTROL)
                            .wrap(true)
                            .align(AlignSpec::Center),
                    )
                    .children((
                        hint(I18N.tr_in(
                            ui.locale.get_untracked(),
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
                            || edit(|s| s.text_match.alert_words.clear()),
                        ),
                    )),
                ))
                .into_any()
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::split_words;

    #[test]
    fn typed_lists_split_on_lines_and_commas() {
        let words: Vec<&str> = split_words(" 甲 ,乙，丙、丁\n戊\n\n").collect();
        assert_eq!(words, ["甲", "乙", "丙", "丁", "戊"]);
    }
}
