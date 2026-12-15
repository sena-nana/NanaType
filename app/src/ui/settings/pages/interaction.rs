//! Danmaku votes and song requests: what the next vote asks, how song
//! requests are taken, and the live controls for both.

use super::*;
use crate::msg::InteractMsg;
use crate::ui::scene::ChatSceneState;

fn send(msg: InteractMsg) -> impl Fn() -> Msg + Send + 'static {
    move || Msg::Interact(msg)
}

fn muted(text: String) -> AnyView {
    widget(
        Text::new(text)
            .style(crate::ui::kit::Type::Small.style())
            .color(SemanticColorRole::Muted),
    )
    .into_any()
}

/// Where the vote stands, then its options and their counts.
fn vote_status(ui: Ui, chat: &ChatSceneState) -> Vec<String> {
    let Some(v) = chat.vote.as_deref() else {
        return vec![ui.now_t("interact-vote-idle")];
    };
    let counts = v
        .options
        .iter()
        .zip(&v.counts)
        .enumerate()
        .map(|(i, (o, c))| format!("{}. {o} · {c}", i + 1))
        .collect::<Vec<_>>()
        .join("   ");
    let key = if v.open {
        "interact-vote-running"
    } else {
        "interact-vote-ended"
    };
    let head = ui.tr(
        key,
        &[
            ("title", v.title.as_str().into()),
            ("total", f64::from(v.total()).into()),
        ],
    );
    vec![head, counts]
}

fn vote_section(ui: Ui) -> AnyView {
    let status = Row::inset(dynamic(
        move || ui.chat_scene.with(|c| vote_status(ui, c)),
        |lines| {
            widget(Stack::column(0.0).gap_step(gap::step::HAIR).padding_step(
                crate::ui::kit::inset::step::CARD,
                crate::ui::kit::inset::step::COMPACT_ROW_Y,
            ))
            .children(lines.iter().cloned().map(muted).collect::<Vec<_>>())
            .into_any()
        },
    ));
    let controls = widget(
        Stack::row(0.0)
            .gap_step(gap::step::CONTROL)
            .align(AlignSpec::Center),
    )
    .children((
        primary(ui, "interact-vote-start", send(InteractMsg::StartVote)),
        button(ui, "interact-vote-end", send(InteractMsg::EndVote)),
        button(ui, "interact-vote-clear", send(InteractMsg::ClearVote)),
    ))
    .into_any();
    section(
        ui,
        "interact-vote-section",
        vec![
            row(
                ui,
                "interact-vote-title",
                None,
                text(
                    ui,
                    ui.now_t("interact-vote-title-placeholder"),
                    crate::ui::kit::field::MD,
                    |s| s.interaction.vote_title.clone(),
                    |s, v| s.interaction.vote_title = v,
                ),
            ),
            row(
                ui,
                "interact-vote-options",
                Some("interact-vote-options-hint"),
                text(
                    ui,
                    ui.now_t("interact-vote-options-placeholder"),
                    crate::ui::kit::field::MD,
                    |s| s.interaction.vote_options.clone(),
                    |s, v| s.interaction.vote_options = v,
                ),
            ),
            row(
                ui,
                "interact-vote-secs",
                Some("interact-vote-secs-hint"),
                number_unit(
                    ui,
                    (0.0, 86_400.0),
                    "unit-seconds",
                    |s| f64::from(s.interaction.vote_secs),
                    |s, v| s.interaction.vote_secs = v.round() as u32,
                ),
            ),
            row(ui, "interact-vote-controls", None, controls),
            status,
        ],
    )
}

fn song_queue(ui: Ui) -> Row {
    Row::inset(dynamic(
        move || {
            ui.chat_scene
                .with(|c| (c.now_song.clone(), c.songs.clone(), ui.locale.get()))
        },
        move |(now, songs, locale)| {
            let mut lines: Vec<AnyView> = Vec::new();
            let now_text = match now {
                Some(s) => I18N.tr_in(
                    *locale,
                    "interact-song-now",
                    &[
                        ("song", s.song.as_str().into()),
                        ("user", s.user.as_str().into()),
                    ],
                ),
                None => I18N.t_in(*locale, "interact-song-none"),
            };
            lines.push(muted(now_text));
            if songs.is_empty() {
                lines.push(muted(I18N.t_in(*locale, "interact-song-empty")));
            }
            for (i, s) in songs.iter().enumerate() {
                let seq = s.seq;
                lines.push(
                    widget(
                        Stack::row(0.0)
                            .gap_step(gap::step::CONTROL)
                            .align(AlignSpec::Center)
                            .width(LengthSpec::Fill),
                    )
                    .children((
                        widget(crate::ui::kit::grow_column_step(gap::step::HAIR)).children(widget(
                            Text::new(format!("{}. {} — {}", i + 1, s.song, s.user))
                                .style(crate::ui::kit::Type::Small.style()),
                        )),
                        crate::ui::kit::button(
                            I18N.t_in(*locale, "interact-song-remove"),
                            move || Msg::Interact(InteractMsg::RemoveSong(seq)),
                        ),
                    ))
                    .into_any(),
                );
            }
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::TIGHT)
                    .padding_step(
                        crate::ui::kit::inset::step::CARD,
                        crate::ui::kit::inset::step::COMPACT_ROW_Y,
                    )
                    .width(LengthSpec::Fill),
            )
            .children(lines)
            .into_any()
        },
    ))
}

fn song_section(ui: Ui) -> AnyView {
    let controls = widget(
        Stack::row(0.0)
            .gap_step(gap::step::CONTROL)
            .align(AlignSpec::Center),
    )
    .children((
        primary(ui, "interact-song-next", send(InteractMsg::NextSong)),
        button(ui, "interact-song-clear", send(InteractMsg::ClearSongs)),
    ))
    .into_any();
    section(
        ui,
        "interact-song-section",
        vec![
            toggle_row!(ui, "interact-songs-enabled", interaction.songs_enabled),
            row(
                ui,
                "interact-song-keyword",
                Some("interact-song-keyword-hint"),
                text(
                    ui,
                    "点歌".to_owned(),
                    crate::ui::kit::field::SM,
                    |s| s.interaction.song_keyword.clone(),
                    |s, v| s.interaction.song_keyword = v,
                ),
            ),
            row(
                ui,
                "interact-song-per-user",
                Some("interact-song-per-user-hint"),
                number(
                    ui,
                    (0.0, f64::from(nanatype_settings::MAX_SONG_QUEUE)),
                    |s| f64::from(s.interaction.song_per_user),
                    |s, v| s.interaction.song_per_user = v.round() as u32,
                ),
            ),
            row(
                ui,
                "interact-song-cap",
                None,
                number(
                    ui,
                    (1.0, f64::from(nanatype_settings::MAX_SONG_QUEUE)),
                    |s| f64::from(s.interaction.song_cap),
                    |s, v| s.interaction.song_cap = v.round() as u32,
                ),
            ),
            row(
                ui,
                "interact-song-cancel",
                Some("interact-song-cancel-hint"),
                text(
                    ui,
                    "取消点歌".to_owned(),
                    crate::ui::kit::field::SM,
                    |s| s.interaction.song_cancel_keyword.clone(),
                    |s, v| s.interaction.song_cancel_keyword = v,
                ),
            ),
            row(ui, "interact-song-controls", None, controls),
            song_queue(ui),
        ],
    )
}

fn edit_msg(f: fn(&mut nanatype_settings::Settings)) -> impl Fn() -> Msg + Send + 'static {
    move || edit(f)
}

fn row_of(children: Vec<AnyView>) -> AnyView {
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::CONTROL)
            .align(AlignSpec::Center),
    )
    .children(children)
    .into_any()
}

/// A muted live line under a section's rows.
fn live_line(read: impl Fn() -> String + Send + Sync + 'static) -> Row {
    Row::inset(dynamic(read, |text| {
        widget(Stack::column(0.0).padding_step(
            crate::ui::kit::inset::step::CARD,
            crate::ui::kit::inset::step::COMPACT_ROW_Y,
        ))
        .children(muted(text.clone()))
        .into_any()
    }))
}

fn counter_section(ui: Ui) -> AnyView {
    let controls = row_of(vec![
        primary(
            ui,
            "interact-counter-up",
            edit_msg(|s| s.interaction.bump_counter(1)),
        ),
        button(
            ui,
            "interact-counter-down",
            edit_msg(|s| s.interaction.bump_counter(-1)),
        ),
        button(
            ui,
            "interact-counter-reset",
            edit_msg(|s| s.interaction.counter_value = 0),
        ),
    ]);
    section(
        ui,
        "interact-counter-section",
        vec![
            row(
                ui,
                "interact-counter-label",
                None,
                text(
                    ui,
                    ui.now_t("interact-counter-label-placeholder"),
                    crate::ui::kit::field::MD,
                    |s| s.interaction.counter_label.clone(),
                    |s, v| s.interaction.counter_label = v,
                ),
            ),
            row(
                ui,
                "interact-counter-value",
                Some("interact-counter-value-hint"),
                number(
                    ui,
                    (-999_999.0, 999_999.0),
                    |s| s.interaction.counter_value as f64,
                    |s, v| s.interaction.counter_value = v.round() as i64,
                ),
            ),
            row(ui, "interact-counter-controls", None, controls),
        ],
    )
}

fn keyword_section(ui: Ui) -> AnyView {
    section(
        ui,
        "interact-keyword-section",
        vec![
            row(
                ui,
                "interact-keywords",
                Some("interact-keywords-hint"),
                text(
                    ui,
                    ui.now_t("interact-keywords-placeholder"),
                    crate::ui::kit::field::MD,
                    |s| s.interaction.keywords.clone(),
                    |s, v| s.interaction.keywords = v,
                ),
            ),
            live_line(move || {
                ui.chat_scene.with(|c| {
                    if c.keywords.is_empty() {
                        return ui.now_t("interact-keywords-none");
                    }
                    c.keywords
                        .iter()
                        .map(|k| format!("{} · {}", k.word, k.count))
                        .collect::<Vec<_>>()
                        .join("   ")
                })
            }),
        ],
    )
}

fn countdown_status(ui: Ui) -> String {
    let now = ui.clock_scene.with(|c| c.unix_ms);
    ui.chat_scene.with(|c| {
        let cd = &c.stream.countdown;
        let left = cd.remaining_ms(now).div_ceil(1000);
        let clock = if left >= 3600 {
            format!("{}:{:02}:{:02}", left / 3600, left % 3600 / 60, left % 60)
        } else {
            format!("{:02}:{:02}", left / 60, left % 60)
        };
        let key = if cd.done(now) {
            "interact-countdown-done"
        } else if cd.running(now) {
            "interact-countdown-running"
        } else if cd.started {
            "interact-countdown-paused"
        } else {
            "interact-countdown-idle"
        };
        ui.tr(key, &[("time", clock.into())])
    })
}

fn countdown_section(ui: Ui) -> AnyView {
    let controls = row_of(vec![
        primary(
            ui,
            "interact-countdown-toggle",
            send(InteractMsg::ToggleCountdown),
        ),
        button(
            ui,
            "interact-countdown-reset",
            send(InteractMsg::ResetCountdown),
        ),
    ]);
    section(
        ui,
        "interact-countdown-section",
        vec![
            row(
                ui,
                "interact-countdown-label",
                None,
                text(
                    ui,
                    ui.now_t("interact-countdown-label-placeholder"),
                    crate::ui::kit::field::MD,
                    |s| s.interaction.countdown_label.clone(),
                    |s, v| s.interaction.countdown_label = v,
                ),
            ),
            row(
                ui,
                "interact-countdown-secs",
                Some("interact-countdown-secs-hint"),
                number_unit(
                    ui,
                    (1.0, f64::from(nanatype_settings::MAX_COUNTDOWN_SECS)),
                    "unit-seconds",
                    |s| f64::from(s.interaction.countdown_secs),
                    |s, v| s.interaction.countdown_secs = v.round().max(1.0) as u32,
                ),
            ),
            row(ui, "interact-countdown-controls", None, controls),
            live_line(move || countdown_status(ui)),
        ],
    )
}

fn todo_list(ui: Ui) -> Row {
    Row::inset(dynamic(
        move || {
            ui.settings
                .with(|s| (s.interaction.todos.clone(), ui.locale.get()))
        },
        move |(todos, locale)| {
            let mut lines: Vec<AnyView> = Vec::new();
            if todos.is_empty() {
                lines.push(muted(I18N.t_in(*locale, "interact-todo-empty")));
            }
            for (i, t) in todos.iter().enumerate() {
                let mark = if t.done { "✓" } else { "○" };
                let toggle_key = if t.done {
                    "interact-todo-undo"
                } else {
                    "interact-todo-done"
                };
                lines.push(
                    widget(
                        Stack::row(0.0)
                            .gap_step(gap::step::CONTROL)
                            .align(AlignSpec::Center)
                            .width(LengthSpec::Fill),
                    )
                    .children((
                        widget(crate::ui::kit::grow_column_step(gap::step::HAIR)).children(widget(
                            Text::new(format!("{mark} {}", t.text))
                                .style(crate::ui::kit::Type::Small.style()),
                        )),
                        crate::ui::kit::button(I18N.t_in(*locale, toggle_key), move || {
                            edit(move |s| {
                                if let Some(t) = s.interaction.todos.get_mut(i) {
                                    t.done = !t.done;
                                }
                            })
                        }),
                        crate::ui::kit::button(
                            I18N.t_in(*locale, "interact-song-remove"),
                            move || {
                                edit(move |s| {
                                    if i < s.interaction.todos.len() {
                                        s.interaction.todos.remove(i);
                                    }
                                })
                            },
                        ),
                    ))
                    .into_any(),
                );
            }
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::TIGHT)
                    .padding_step(
                        crate::ui::kit::inset::step::CARD,
                        crate::ui::kit::inset::step::COMPACT_ROW_Y,
                    )
                    .width(LengthSpec::Fill),
            )
            .children(lines)
            .into_any()
        },
    ))
}

fn todo_section(ui: Ui) -> AnyView {
    let add = term_add_field(
        ui,
        "interact-todo-placeholder",
        nanatype_settings::MAX_LABEL,
        true,
        |text| {
            edit(move |s| {
                let text = text.trim();
                if !text.is_empty() && s.interaction.todos.len() < nanatype_settings::MAX_TODOS {
                    s.interaction.todos.push(nanatype_settings::TodoItem {
                        text: text.to_owned(),
                        done: false,
                    });
                }
            })
        },
    );
    let controls = row_of(vec![button(
        ui,
        "interact-todo-clear-done",
        edit_msg(|s| s.interaction.todos.retain(|t| !t.done)),
    )]);
    section(
        ui,
        "interact-todo-section",
        vec![
            row(ui, "interact-todo-add", Some("interact-todo-add-hint"), add),
            todo_list(ui),
            row(ui, "interact-todo-controls", None, controls),
        ],
    )
}

fn caption_section(ui: Ui) -> AnyView {
    section(
        ui,
        "interact-caption-section",
        vec![row(
            ui,
            "interact-caption-secs",
            Some("interact-caption-secs-hint"),
            number_unit(
                ui,
                (1.0, 60.0),
                "unit-seconds",
                |s| f64::from(s.interaction.caption_secs),
                |s, v| s.interaction.caption_secs = v.round().max(1.0) as u32,
            ),
        )],
    )
}

pub(super) fn interaction(ui: Ui) -> AnyView {
    crate::ui::kit::sections((
        vote_section(ui),
        song_section(ui),
        counter_section(ui),
        keyword_section(ui),
        countdown_section(ui),
        todo_section(ui),
        caption_section(ui),
    ))
}
