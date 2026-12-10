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
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::HAIR)
                    .padding_step(
                        crate::ui::kit::inset::step::CARD,
                        crate::ui::kit::inset::step::COMPACT_ROW_Y,
                    ),
            )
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
                    &[("song", s.song.as_str().into()), ("user", s.user.as_str().into())],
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
                        widget(crate::ui::kit::grow_column_step(gap::step::HAIR)).children(
                            widget(
                                Text::new(format!("{}. {} — {}", i + 1, s.song, s.user))
                                    .style(crate::ui::kit::Type::Small.style()),
                            ),
                        ),
                        crate::ui::kit::button(I18N.t_in(*locale, "interact-song-remove"), move || {
                            Msg::Interact(InteractMsg::RemoveSong(seq))
                        }),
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
            row(ui, "interact-song-controls", None, controls),
            song_queue(ui),
        ],
    )
}

pub(super) fn interaction(ui: Ui) -> AnyView {
    crate::ui::kit::sections((vote_section(ui), song_section(ui)))
}
