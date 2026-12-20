//! The sidebar's control palette: pacing, staging and text effects as a
//! grouped list, one control per row. Markers that go in at the caret are drawn as the chip the
//! editor shows for them; effects that wrap the selection say so in their
//! group's heading. Hovering a tile names what it does and its markup.
//! Each heading folds its group; the sidebar layout keeps which are folded.
use super::cheat_sheet::marker_chip;
use super::*;
use crate::ui::kit::{Type, gap, inset};
use nana_ui::runtime::PointerHoverChanged;
use nana_ui::runtime::view::{computed, each_virtual};

/// A row's height: one chip, one small control.
const TILE_H: f32 = 28.0;

/// What a tile shows: the editor's chip for a marker, or a glyph and label.
#[derive(Clone)]
enum Face {
    Chip(ChipKind, nana_ui::runtime::Icon),
    Plain(nana_ui::runtime::Icon),
}

#[derive(Clone)]
struct Tile {
    face: Face,
    label: String,
    /// Its markup, for the hint line.
    markup: String,
    /// What it does, for the hint line.
    meaning: String,
    /// Pre-lowercased concatenation of label, markup, and meaning for search.
    search_haystack: String,
    tool: Tool,
}

impl Tile {
    fn new(
        face: Face,
        label: String,
        markup: impl Into<String>,
        meaning: String,
        tool: Tool,
    ) -> Self {
        let markup = markup.into();
        let search_haystack = format!("{label}\0{markup}\0{meaning}").to_lowercase();
        Self {
            face,
            label,
            markup,
            meaning,
            search_haystack,
            tool,
        }
    }

    /// Search by label, markup or meaning, given a pre-trimmed, lowercased query.
    fn matches_normalized(&self, lower_query: &str) -> bool {
        lower_query.is_empty() || self.search_haystack.contains(lower_query)
    }

    /// Search by label, markup or meaning, normalizing `query`.
    #[cfg(test)]
    fn matches(&self, query: &str) -> bool {
        self.matches_normalized(&query.trim().to_lowercase())
    }
}

/// A heading and its tiles. `wraps` groups apply to the selection.
struct Group {
    title: String,
    wraps: bool,
    tiles: Vec<Tile>,
}

/// Stable catalogue positions let filtering and folding reuse visible rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum ControlRow {
    Heading(usize),
    Tile(usize, usize),
}

fn visible_rows(groups: &[Group], query: &str, folded: u8) -> Vec<ControlRow> {
    let mut rows = Vec::new();
    for (index, group) in groups.iter().enumerate() {
        let matches: Vec<_> = group
            .tiles
            .iter()
            .enumerate()
            .filter(|(_, tile)| tile.matches_normalized(query))
            .map(|(tile, _)| ControlRow::Tile(index, tile))
            .collect();
        if matches.is_empty() {
            continue;
        }
        rows.push(ControlRow::Heading(index));
        if !query.is_empty()
            || !nanatype_settings::InputWindowSettings::is_control_group_folded(folded, index as u8)
        {
            rows.extend(matches);
        }
    }
    rows
}

fn groups(ui: Ui) -> Vec<Group> {
    use super::catalog::{
        CHEAT_MARKERS, EFFECT_TAGS, ENTRANCE_TAGS, PACE_TAGS, RHYTHM_MARKERS, WAIT_PRESETS_MS,
        WrapTagKind, WrapTagSpec, marker_tool,
    };
    let t = |k: &str| ui.now_t(k);
    let skin = ui.display.skin.get_untracked();
    let chip = Face::Chip;
    let wait_spec = CHEAT_MARKERS[0];
    let expr_spec = CHEAT_MARKERS[3];
    let sound_spec = CHEAT_MARKERS[4];
    let mut rhythm: Vec<Tile> = WAIT_PRESETS_MS
        .into_iter()
        .map(|ms| {
            let label = if ms < 1000 {
                format!("{ms}ms")
            } else {
                format!("{}s", ms as f32 / 1000.0)
            };
            Tile::new(
                chip(wait_spec.kind, wait_spec.icon),
                label,
                format!("[wait={ms}]"),
                t(wait_spec.meaning_key),
                marker_tool(Marker::Wait { ms }),
            )
        })
        .collect();
    rhythm.extend(RHYTHM_MARKERS.into_iter().map(|spec| {
        Tile::new(
            chip(spec.kind, spec.icon),
            t(spec.label_key),
            spec.markup,
            t(spec.meaning_key),
            marker_tool((spec.marker)()),
        )
    }));
    let shake = skin.effects.screen_shake_px;
    let mut stage = vec![Tile::new(
        chip(ChipKind::Shake, ti::WAVE_SINE),
        t("tb-screenshake"),
        format!("[screenshake={shake},300]"),
        t("tb-screenshake"),
        marker_tool(Marker::ScreenShake {
            amp: shake,
            ms: 300,
        }),
    )];
    stage.extend(skin.dialogue.portrait.variants.keys().map(|name| {
        Tile::new(
            chip(expr_spec.kind, expr_spec.icon),
            name.clone(),
            format!("[expr={name}]"),
            t(expr_spec.meaning_key),
            marker_tool(Marker::Expression {
                name: name.clone(),
                intensity: None,
            }),
        )
    }));
    stage.extend(skin.sounds.se.keys().map(|name| {
        Tile::new(
            chip(sound_spec.kind, sound_spec.icon),
            name.clone(),
            format!("[se={name}]"),
            t(sound_spec.meaning_key),
            marker_tool(Marker::Sound {
                sound: name.clone(),
                gain: 1.0,
            }),
        )
    }));
    let wrap_tile = |spec: WrapTagSpec| {
        let tool = match spec.kind {
            WrapTagKind::Continuous(kind) => Tool::Effect(Continuous::new(kind)),
            WrapTagKind::Emphasis => Tool::Emphasis(Emphasis::default()),
            WrapTagKind::Entrance(kind) => Tool::Entrance(kind, None),
        };
        Tile::new(
            Face::Plain(spec.icon),
            t(spec.label_key),
            format!("[{}]…[/{}]", spec.tag, spec.tag),
            t(spec.label_key),
            tool,
        )
    };
    let effects: Vec<Tile> = EFFECT_TAGS.into_iter().map(wrap_tile).collect();
    let mut entrances: Vec<Tile> = ENTRANCE_TAGS.into_iter().map(wrap_tile).collect();
    entrances.push(Tile::new(
        Face::Plain(ti::REFRESH),
        t("tb-entrance-reset"),
        "",
        t("tb-entrance-reset"),
        Tool::ClearEntrance,
    ));
    let speed: Vec<Tile> = PACE_TAGS
        .into_iter()
        .map(|spec| {
            Tile::new(
                Face::Plain(spec.icon),
                t(spec.label_key),
                spec.markup,
                t(spec.label_key),
                Tool::Pace(spec.pace),
            )
        })
        .collect();
    vec![
        Group {
            title: t("dock-group-rhythm"),
            wraps: false,
            tiles: rhythm,
        },
        Group {
            title: t("dock-group-stage"),
            wraps: false,
            tiles: stage,
        },
        Group {
            title: t("dock-group-effects"),
            wraps: true,
            tiles: effects,
        },
        Group {
            title: t("dock-group-entrance"),
            wraps: true,
            tiles: entrances,
        },
        Group {
            title: t("dock-group-speed"),
            wraps: true,
            tiles: speed,
        },
    ]
}

/// A tile as a full-width flat row: the face at the start (a marker's is the
/// editor's chip), its markup faint at the end.
fn tile_view(ui: Ui, tile: Tile, hint: Signal<Option<String>>) -> AnyView {
    let look = super::super::rich::MentionLook::for_ui(ui.chrome_untracked()).markers;
    let face = match tile.face {
        Face::Chip(kind, icon) => marker_chip(&look, kind, icon, &tile.label),
        Face::Plain(icon) => {
            let mut label = Type::Small.style();
            Arc::make_mut(&mut label.layout).white_space = nana_ui_core::WhiteSpaceSpec::Nowrap;
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::TIGHT)
                    .align(AlignSpec::Center)
                    .with_layout(|l| {
                        l.padding_left = Some(LengthSpec::Px(inset::CHIP_X));
                        l.padding_right = Some(LengthSpec::Px(inset::CHIP_X));
                    }),
            )
            .children((
                widget(IconGlyph::new(icon).size(icon::SM).decorative()),
                widget(Text::new(tile.label.clone()).decorative().style(label)),
            ))
            .into_any()
        }
    };
    // The markup gives way to the face: at its natural width a long one
    // ran past the tile's edge. It keeps to the end, the spacer taking the
    // room left over.
    let markup = (!tile.markup.is_empty()).then(|| {
        let mut style = Type::Micro.one_line();
        Arc::make_mut(&mut style.layout).flex_grow = Some(0.0);
        widget(
            Text::new(tile.markup.clone())
                .decorative()
                .style(style)
                .color(SemanticColorRole::Faint)
                .truncating(),
        )
    });
    let face = widget(Stack::row(0.0).with_layout(|l| l.flex_shrink = Some(0.0))).children(face);
    let row = widget(
        Stack::row(0.0)
            .gap_step(gap::step::TIGHT)
            .align(AlignSpec::Center)
            .width(LengthSpec::Fill)
            .with_layout(|l| l.padding_right = Some(LengthSpec::Px(inset::CHIP_X))),
    )
    .children((face, widget(Stack::spacer()), markup));
    let line = if tile.markup.is_empty() {
        tile.meaning.clone()
    } else {
        format!("{} · {}", tile.meaning, tile.markup)
    };
    let tool = tile.tool;
    let mut st = NodeStyle::default();
    {
        let l = Arc::make_mut(&mut st.layout);
        l.min_height = Some(LengthSpec::Px(TILE_H));
        // The face carries its own inset, so the frame hugs it evenly.
        l.padding_left = Some(LengthSpec::Px(inset::CHIP_Y));
        l.padding_right = Some(LengthSpec::Px(inset::CHIP_Y));
        l.border_width = Some(kit::HAIRLINE);
        l.border_style = Some(nana_ui_core::BorderStyle::Solid);
        l.width = Some(LengthSpec::Fill);
        l.min_width = Some(LengthSpec::Px(0.0));
        l.flex_shrink = Some(0.0);
    }
    st.set_radius(Some(nana_ui_core::RadiusTier::Md));
    st.set_border(Some(SemanticColorRole::BorderSoft));
    st.set_background(Some(SemanticColorRole::Surface));
    st.interaction.hovered.border = Some(SemanticColorRole::BorderStrong);
    widget(
        Button::new("")
            .accessible_name(tile.label)
            .kind(ButtonKind::Ghost)
            .size(ControlSize::Small)
            .style(st),
    )
    .children(row)
    .on(move |e: &PointerHoverChanged| {
        if e.hovered {
            hint.set(Some(line.clone()));
        } else if hint.with_untracked(|h| h.as_deref() == Some(line.as_str())) {
            hint.set(None);
        }
    })
    .on_cx(move |_, _: &Activate, cx| cx.dispatch_program_all(act(tool.clone())))
    .into_any()
}

/// A group's heading: NanaUI's disclosure header (it tells assistive
/// technology whether the group is open, and turns its chevron), with a
/// bracket mark where the group wraps the selection rather than going in at
/// the caret. A search shows the matching tiles of folded groups too.
fn heading(ui: Ui, group: &Group, index: u8, query: Signal<String>) -> AnyView {
    use nana_ui::runtime::view::{disclosure_toggle, keyed};
    let mode = if group.wraps {
        "dock-mode-wrap"
    } else {
        "dock-mode-caret"
    };
    let open = move || {
        query.with(|q| !q.is_empty())
            || !ui.input.dock.with(|&folded| {
                nanatype_settings::InputWindowSettings::is_control_group_folded(folded, index)
            })
    };
    let how = widget(
        Stack::row(0.0)
            .gap_step(gap::step::TIGHT)
            .align(AlignSpec::Center),
    )
    .children((
        group.wraps.then(|| {
            let mut glyph = IconGlyph::new(ti::BRACKETS).size(icon::SM).decorative();
            glyph.style.set_foreground(Some(SemanticColorRole::Faint));
            widget(glyph)
        }),
        caption(ui.now_t(mode)),
    ));
    keyed(
        format!("input-controls-group-{index}"),
        disclosure_toggle(group.title.clone(), open)
            .label_style(|text| {
                // A caption like the tiles' own, still taking the row's
                // spare width so the mark sits at its end.
                let mut text = text
                    .style(Type::Overline.style())
                    .color(SemanticColorRole::Muted);
                let l = Arc::make_mut(&mut text.style.layout);
                l.flex_grow = Some(1.0);
                l.min_width = Some(LengthSpec::Px(0.0));
                text
            })
            .trailing(how)
            .on_toggle_cx(move |_, cx| {
                let folded = nanatype_settings::InputWindowSettings::toggled_control_group(
                    ui.input.dock.get_untracked(),
                    index,
                );
                cx.dispatch_program_all(super::workspace::dock_to(ui, folded));
            }),
    )
    .into_any()
}

/// The control palette: search, the groups, and the hint line.
pub(super) fn panel(ui: Ui) -> AnyView {
    let query = signal(String::new());
    let hint = signal(None::<String>);
    // What is typed; `query` is it trimmed and lowercased, as the tiles match.
    let typed = signal(String::new());
    let search = kit::search_input(typed)
        .placeholder(ui.now_t("dock-controls-search"))
        .accessible_name(ui.now_t("dock-controls-search"))
        .input_key("input-controls-search")
        .on_change(move |text| query.set(text.trim().to_lowercase()));
    let body = dynamic(
        move || {
            (
                ui.chrome.locale.get(),
                ui.chrome.chrome_dark.get(),
                ui.chrome.chrome_accent.get(),
                ui.chrome.chrome_contrast.get(),
                ui.display.skin.with(|s| Arc::as_ptr(s) as usize),
            )
        },
        move |_| {
            let groups = Arc::new(groups(ui));
            let catalogue = groups.clone();
            let rows =
                computed(move || query.with(|q| visible_rows(&catalogue, q, ui.input.dock.get())));
            widget(
                Stack::column(0.0)
                    .width(LengthSpec::Fill)
                    .padding_step(inset::step::CHIP_Y, inset::step::TIGHT),
            )
            .children(
                // Clipping a ScrollView does not avoid mounting or laying out
                // off-screen controls. Keep only its visible rows and a small
                // overscan, including when the catalogue grows with skin sounds.
                each_virtual(
                    rows,
                    |row: &ControlRow| *row,
                    TILE_H,
                    move |row| match row {
                        ControlRow::Heading(index) => {
                            widget(Stack::column(0.0).width(LengthSpec::Fill).with_layout(
                                move |l| {
                                    if index > 0 {
                                        l.padding_top = Some(LengthSpec::Px(inset::PANEL));
                                    }
                                    l.padding_bottom = Some(LengthSpec::Px(inset::TIGHT));
                                },
                            ))
                            .children(heading(ui, &groups[index], index as u8, query))
                            .into_any()
                        }
                        ControlRow::Tile(group, tile) => {
                            tile_view(ui, groups[group].tiles[tile].clone(), hint)
                        }
                    },
                )
                .measured()
                .gap_step(gap::step::HAIR)
                .overscan(TILE_H)
                .within_nearest_scroll(),
            )
            .into_any()
        },
    );
    widget(
        Stack::column(0.0)
            .width(LengthSpec::Fill)
            .gap_step(gap::step::CONTROL)
            .with_layout(|l| {
                l.min_height = Some(LengthSpec::Px(0.0));
                l.min_width = Some(LengthSpec::Px(0.0));
                l.flex_shrink = Some(1.0);
            }),
    )
    .key("input-controls")
    .children((
        search,
        widget(ScrollView::new(ScrollAxes::Vertical).with_layout(|l| {
            l.width = Some(LengthSpec::Fill);
            l.min_height = Some(LengthSpec::Px(0.0));
            l.flex_shrink = Some(1.0);
        }))
        .key("input-controls-scroll")
        .children(body),
        widget(
            Text::new("")
                .style({
                    let mut st = Type::Caption.style();
                    Arc::make_mut(&mut st.layout).min_width = Some(LengthSpec::Px(0.0));
                    st
                })
                .color(SemanticColorRole::Muted)
                .truncating(),
        )
        .key("input-controls-hint")
        .bind(move |text: &mut Text| {
            let v = hint.get().unwrap_or_else(|| ui.now_t("dock-controls-hint"));
            if text.value != v {
                text.value = v;
            }
        }),
    ))
    .into_any()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Locale;
    use nanatype_model::ContinuousKind;
    use nanatype_settings::Settings;

    fn ui() -> Ui {
        let skin = nanatype_skin::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"))
            .load("nanatype.halo")
            .unwrap()
            .skin;
        Ui::new(Arc::new(Settings::default()), skin, Locale::ZhCn)
    }

    #[test]
    fn markers_go_in_at_the_caret_and_effects_wrap_the_selection() {
        let groups = groups(ui());
        let all: Vec<&Tile> = groups.iter().flat_map(|g| &g.tiles).collect();
        let find = |markup: &str| {
            all.iter()
                .find(|t| t.markup == markup)
                .unwrap_or_else(|| panic!("no tile for {markup}"))
        };
        assert!(matches!(
            find("[wait=500]").tool,
            Tool::Insert(Inline::Marker(Marker::Wait { ms: 500 }))
        ));
        assert!(matches!(
            find("[page]").tool,
            Tool::Insert(Inline::Marker(Marker::Page))
        ));
        assert!(matches!(
            find("[rainbow]…[/rainbow]").tool,
            Tool::Effect(Continuous {
                kind: ContinuousKind::Rainbow,
                ..
            })
        ));
        for group in &groups {
            let point = group.tiles.iter().all(|t| matches!(t.face, Face::Chip(..)));
            assert_eq!(
                point,
                !group.wraps || group.tiles.is_empty(),
                "{}",
                group.title
            );
        }
    }

    #[test]
    fn search_matches_label_markup_and_meaning() {
        let groups = groups(ui());
        let tiles: Vec<&Tile> = groups.iter().flat_map(|g| &g.tiles).collect();
        let hits = |q: &str| tiles.iter().filter(|t| t.matches(q)).count();
        assert_eq!(hits(""), tiles.len());
        assert_eq!(hits("  "), tiles.len());
        assert!(hits("WAIT") >= 3);
        assert_eq!(hits("[rainbow]"), 1);
        assert_eq!(hits("no such control"), 0);
    }

    #[test]
    fn folded_groups_have_no_tile_rows_and_search_reveals_only_matches() {
        let groups = groups(ui());
        let folded = visible_rows(&groups, "", u8::MAX);
        assert_eq!(folded.len(), groups.len());
        assert!(
            folded
                .iter()
                .all(|row| matches!(row, ControlRow::Heading(_)))
        );

        let all = visible_rows(&groups, "", 0);
        assert_eq!(
            all.len(),
            groups.len() + groups.iter().map(|g| g.tiles.len()).sum::<usize>()
        );
        let matches = visible_rows(&groups, "[rainbow]", u8::MAX);
        assert_eq!(matches.len(), 2);
        let ControlRow::Tile(group, tile) = matches[1] else {
            panic!("search must include the matching tile");
        };
        assert_eq!(matches[0], ControlRow::Heading(group));
        assert!(groups[group].tiles[tile].matches("[rainbow]"));
        assert!(visible_rows(&groups, "no such control", 0).is_empty());
    }
}
