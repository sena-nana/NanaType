//! Auto-match: regular expressions whose matches take a look when sent, or
//! are pointed out while typing (`nanatype_markup::rules`).

use nanatype_markup::rules::{RuleError, RuleSpec, Rules};
use nanatype_settings::MatchRule;

use super::*;
use crate::msg::MatchRuleEdit;
use crate::ui::kit::{self, Type, gap, inset};
use nana_ui::runtime::{FocusWithinChanged, TextInput};

/// The Auto-match sub-tab: the master switch, then the rules.
pub(super) fn page(ui: Ui) -> AnyView {
    crate::ui::kit::sections((
        anchor(
            "auto-match",
            section(
                ui,
                "auto-match",
                vec![
                    toggle_row!(
                        ui,
                        "auto-match-enabled",
                        text_match.enabled,
                        SettingsMsg::SetAutoMatchEnabled
                    ),
                    block(hint(ui.now_t("auto-match-syntax"))),
                ],
            ),
        ),
        anchor(
            "auto-match-rules",
            section_tools(
                ui,
                "auto-match-rules",
                vec![tool(ui, ti::PLUS, "auto-match-add", || {
                    Msg::Settings(SettingsMsg::AddMatchRule)
                })],
                vec![(Row::inset(rules(ui)), None)],
            ),
        ),
    ))
}

/// Every rule, rebuilt when one is added or removed. Fields keep what is
/// typed in them; edits go to settings as they happen.
fn rules(ui: Ui) -> AnyView {
    dynamic(
        move || ui.chrome.settings.with(|s| s.text_match.rules.len()),
        move |n| {
            if *n == 0 {
                return block(hint(ui.now_t("auto-match-empty")));
            }
            let rows: Vec<Row> = (0..*n).map(|i| Row::inset(rule(ui, i))).collect();
            Row::inset(widget(Stack::column(0.0)).children(kit::rows(rows)))
        },
    )
    .into_any()
}

fn read(ui: Ui, i: usize, get: impl Fn(&MatchRule) -> bool + Send + 'static) -> bool {
    ui.chrome
        .settings
        .with(|s| s.text_match.rules.get(i).is_some_and(&get))
}

fn edit(i: usize, edit: MatchRuleEdit) -> Msg {
    Msg::Settings(SettingsMsg::EditMatchRule { index: i, edit })
}

/// A labelled small switch for one of a rule's flags.
fn flag(
    ui: Ui,
    i: usize,
    key: &'static str,
    get: fn(&MatchRule) -> bool,
    set: fn(bool) -> MatchRuleEdit,
) -> AnyView {
    let checked = ui
        .chrome
        .settings
        .with_untracked(|s| s.text_match.rules.get(i).is_some_and(get));
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::TIGHT)
            .align(AlignSpec::Center),
    )
    .children((
        widget(kit::compact_switch(checked).accessible_name(ui.now_t(key)))
            .bind(move |w: &mut Switch| w.checked = read(ui, i, get))
            .on_cx(move |_, e: &ToggleChanged, cx| {
                cx.dispatch_program_all(edit(i, set(e.checked)))
            }),
        widget(
            Text::new(ui.now_t(key))
                .style(Type::Small.style())
                .color(SemanticColorRole::Muted),
        ),
    ))
    .into_any()
}

/// A text field in the mono role for a rule's pattern or look.
fn code_field(
    ui: Ui,
    value: String,
    placeholder: &str,
    get: fn(&MatchRule) -> &str,
    set: fn(String) -> MatchRuleEdit,
    i: usize,
) -> AnyView {
    let focused = signal(false);
    let mut input = kit::text_input(value)
        .size(ControlSize::Small)
        .placeholder(ui.now_t(placeholder));
    crate::ui::mono(Arc::make_mut(&mut input.style.layout));
    widget(Stack::row(0.0).width(LengthSpec::Fill).shrink(1.0))
        .children(
            widget(input)
                .on(move |e: &FocusWithinChanged| {
                    focused.set_if_changed(e.focused);
                })
                .bind(move |input: &mut TextInput| {
                    let want = ui.chrome.settings.with(|s| {
                        s.text_match
                            .rules
                            .get(i)
                            .map(|r| get(r).to_owned())
                            .unwrap_or_default()
                    });
                    if !focused.get() && input.state.value.as_ref() != want.as_str() {
                        input.state.replace_value(want);
                    }
                })
                .on_cx(move |_, e: &TextChanged, cx| {
                    cx.dispatch_program_all(edit(i, set(e.value.to_string())))
                }),
        )
        .into_any()
}

/// One rule: switch, pattern and remove; the look; its flags; and what is
/// wrong with it, if anything.
fn rule(ui: Ui, i: usize) -> AnyView {
    let r = ui
        .chrome
        .settings
        .with_untracked(|s| s.text_match.rules[i].clone());
    let first = widget(
        Stack::row(0.0)
            .gap_step(gap::step::CONTROL)
            .align(AlignSpec::Center)
            .width(LengthSpec::Fill),
    )
    .children((
        widget(kit::compact_switch(r.enabled).accessible_name(ui.now_t("auto-match-rule-enabled")))
            .bind(move |w: &mut Switch| w.checked = read(ui, i, |r| r.enabled))
            .on_cx(move |_, e: &ToggleChanged, cx| {
                cx.dispatch_program_all(edit(i, MatchRuleEdit::Enabled(e.checked)))
            }),
        code_field(
            ui,
            r.pattern.clone(),
            "auto-match-pattern-placeholder",
            |r| &r.pattern,
            MatchRuleEdit::Pattern,
            i,
        ),
        confirm_icon(
            *ui,
            ti::TRASH,
            ui.now_t("auto-match-remove"),
            ui.now_t("auto-match-remove-confirm"),
            ui.now_t("auto-match-remove"),
            move || Msg::Settings(SettingsMsg::RemoveMatchRule(i)),
        ),
    ));
    let look = code_field(
        ui,
        r.look.clone(),
        "auto-match-look-placeholder",
        |r| &r.look,
        MatchRuleEdit::Look,
        i,
    );
    let flags = widget(
        Stack::row(0.0)
            .gap_step(gap::step::CONTROL)
            .align(AlignSpec::Center)
            .wrap(true),
    )
    .children((
        flag(
            ui,
            i,
            "auto-match-ignore-case",
            |r| r.ignore_case,
            MatchRuleEdit::IgnoreCase,
        ),
        flag(ui, i, "auto-match-alert", |r| r.alert, MatchRuleEdit::Alert),
    ));
    let problem = dynamic(
        move || {
            ui.chrome.settings.with(|s| {
                s.text_match
                    .rules
                    .get(i)
                    .map(|r| (r.pattern.clone(), r.ignore_case, r.look.clone()))
            })
        },
        move |r| {
            let error = r.as_ref().and_then(|(pattern, ignore_case, look)| {
                let rules = Rules::new([RuleSpec {
                    pattern,
                    ignore_case: *ignore_case,
                    look,
                    alert: false,
                }]);
                rules.errors().next().flatten().cloned()
            });
            let Some(error) = error else {
                return widget(Stack::row(0.0)).into_any();
            };
            let locale = ui.chrome.locale.get_untracked();
            let text = match error {
                RuleError::Pattern(detail) => I18N.tr_in(
                    locale,
                    "auto-match-error-pattern",
                    &[("detail", first_line(&detail).into())],
                ),
                RuleError::Tag(tag) => {
                    I18N.tr_in(locale, "auto-match-error-tag", &[("tag", tag.into())])
                }
                RuleError::NotOnlyTags => ui.now_t("auto-match-error-not-tags"),
            };
            widget(
                Text::new(text)
                    .style(Type::Small.style())
                    .color(SemanticColorRole::Danger),
            )
            .into_any()
        },
    );
    widget(
        Stack::column(0.0)
            .gap_step(gap::step::TIGHT)
            .padding_step(inset::step::CARD, inset::step::ROW_Y),
    )
    .children((first, look, flags, problem))
    .into_any()
}

/// The regex engine's messages draw the pattern over several lines; the
/// last line says what is wrong.
fn first_line(detail: &str) -> String {
    detail
        .lines()
        .rev()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or(detail)
        .trim_start_matches("error: ")
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::first_line;

    use nanatype_markup::rules::{RuleError, RuleSpec, Rules};

    #[test]
    fn regex_errors_show_what_is_wrong() {
        let rules = Rules::new([RuleSpec {
            pattern: "(",
            ignore_case: false,
            look: "",
            alert: false,
        }]);
        let Some(RuleError::Pattern(detail)) = rules.errors().next().flatten() else {
            panic!("a bad pattern reports");
        };
        assert_eq!(first_line(detail), "unclosed group");
    }
}
