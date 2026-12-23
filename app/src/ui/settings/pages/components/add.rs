//! "Add component", a page in place of the list: the built-in components
//! and a scene per template, grouped by what they are for.

use super::*;
use nanatype_template as t;

/// The groups, each with the scene templates it holds in order. Danmaku and
/// lyrics, which are windows of their own, lead the group they belong to.
const GROUPS: [(&str, &[&str]); 4] = [
    (
        "components-group-chat",
        &[t::TEMPLATE_SUPERCHAT_BOARD, t::TEMPLATE_VOTE],
    ),
    (
        "components-group-support",
        &[
            t::TEMPLATE_GIFT_ALERT,
            t::TEMPLATE_GOAL_BAR,
            t::TEMPLATE_SUPPORTERS,
            t::TEMPLATE_TICKER,
        ],
    ),
    (
        "components-group-music",
        &[t::TEMPLATE_NOW_PLAYING, t::TEMPLATE_SONG_QUEUE],
    ),
    (
        "components-group-stream",
        &[
            t::TEMPLATE_CLOCK,
            t::TEMPLATE_COUNTDOWN,
            t::TEMPLATE_COUNTER,
            t::TEMPLATE_TODO,
            t::TEMPLATE_CAPTIONS,
        ],
    ),
];

/// One thing that can be added.
struct Offer {
    key: String,
    name: String,
    description: String,
    /// Why it cannot be added.
    refused: Option<String>,
    msg: Box<dyn Fn() -> Msg + Send + Sync>,
    /// The component this adds; a scene has no id until it is there, and
    /// the application selects it then.
    adds: Option<OverlayId>,
}

/// Height of a name over two lines of description, which every card keeps
/// so the rows are alike.
const TEXT_H: f32 = 52.0;

fn card(ui: Ui, offer: Offer) -> AnyView {
    let mut item = ListItem::new(offer.name.clone()).auto_height(true);
    item.disabled = offer.refused.is_some();
    item.style = item
        .style
        .border(SemanticColorRole::BorderSoft, crate::ui::kit::HAIRLINE)
        .radius(RadiusTier::Md);
    item.style.set_control_padding_x(None);
    let l = Arc::make_mut(&mut item.style.layout);
    in_grid(l);
    // Names line up along a row, however long the descriptions are.
    l.align_items = AlignSpec::Start;
    l.padding_left = Some(LengthSpec::Px(inset::CARD));
    l.padding_right = Some(LengthSpec::Px(inset::CARD));
    l.padding_top = Some(LengthSpec::Px(inset::BAR_Y));
    l.padding_bottom = Some(LengthSpec::Px(inset::BAR_Y));
    let (msg, adds) = (offer.msg, offer.adds);
    widget(item)
        .key(offer.key)
        .content(
            widget(
                crate::ui::kit::grow_column_step(gap::step::HAIR)
                    .with_layout(|l| l.min_height = Some(LengthSpec::Px(TEXT_H))),
            )
            .children((
                // Why it is refused goes beside the name: a line of its
                // own would make this card taller than its neighbours.
                widget(
                    Stack::row(0.0)
                        .gap_step(gap::step::CONTROL)
                        .align(AlignSpec::Center)
                        .justify(JustifySpec::SpaceBetween)
                        .width(LengthSpec::Fill),
                )
                .children((
                    widget(Text::new(offer.name).style(Type::Label.one_line())),
                    offer.refused.map(|reason| {
                        widget(Type::Caption.text(reason).color(SemanticColorRole::Warning))
                    }),
                )),
                hint(offer.description),
            )),
        )
        .on_cx(move |_, _: &Activate, cx| {
            cx.dispatch_program_all(msg());
            if let Some(id) = &adds {
                ui.settings_ui.component_add.set(false);
                list::select(ui, Some(id.clone()));
            }
        })
        .into_any()
}

/// Two to a row, one where they would get too narrow to read. The cards are
/// the row's own items, which it stretches to one height.
fn in_grid(l: &mut nana_ui_core::LayoutStyle) {
    l.flex_grow = Some(1.0);
    l.flex_shrink = Some(1.0);
    l.flex_basis = Some(LengthSpec::Px(field::MD));
}

fn group(ui: Ui, title_key: &str, offers: Vec<Offer>) -> Option<AnyView> {
    if offers.is_empty() {
        return None;
    }
    let mut cards: Vec<AnyView> = offers.into_iter().map(|o| card(ui, o)).collect();
    if cards.len() % 2 == 1 {
        // The last one keeps to its half of the row.
        cards.push(widget(Stack::column(0.0).with_layout(in_grid)).into_any());
    }
    Some(section(
        ui,
        title_key,
        vec![block(
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::GROUP)
                    .wrap(true)
                    .align(AlignSpec::Stretch)
                    .width(LengthSpec::Fill)
                    .with_layout(|l| l.row_gap = Some(LengthSpec::Px(gap::GROUP))),
            )
            .children(cards),
        )],
    ))
}

pub(crate) fn page(ui: Ui) -> AnyView {
    dynamic(
        move || {
            let (lyrics, danmaku, full) = ui.chrome.settings.with(|s| {
                (
                    s.lyrics.enabled,
                    s.history.chat.separate,
                    s.overlays.custom.len() >= nanatype_settings::MAX_CUSTOM_OVERLAYS,
                )
            });
            (
                ui.chrome.locale.get(),
                (lyrics, danmaku, full),
                crate::ui::preview::staged(*ui).skin.id.clone(),
                ui.media.skins.with(|rows| Arc::as_ptr(rows) as usize),
                ui.scene
                    .external_templates
                    .with(|e| Arc::as_ptr(e) as usize),
            )
        },
        move |(locale, (lyrics, danmaku, full), skin, _, _)| {
            let added = |yes: bool| yes.then(|| ui.now_t("components-added"));
            // A new scene follows the main skin, so that skin decides which
            // templates it can draw.
            let skin =
                nana_ui::runtime::view::untrack(|| crate::ui::preview::catalogue_skin(ui, skin));
            let mut scenes: Vec<Offer> = choices::scene_templates(ui, &skin, false, *locale)
                .into_iter()
                .map(|t| Offer {
                    key: format!("component-add-scene-{}", t.id),
                    name: t.name,
                    description: t.description,
                    refused: if *full {
                        Some(ui.tr(
                            "components-full",
                            &[(
                                "max",
                                (nanatype_settings::MAX_CUSTOM_OVERLAYS as i64).into(),
                            )],
                        ))
                    } else {
                        t.unusable
                    },
                    msg: {
                        let template = t.id;
                        Box::new(move || {
                            Msg::Settings(SettingsMsg::AddCustomOverlay {
                                template: template.clone(),
                            })
                        })
                    },
                    adds: None,
                })
                .collect();
            let mut take = |id: &str| {
                let key = format!("component-add-scene-{id}");
                scenes
                    .iter()
                    .position(|o| o.key == key)
                    .map(|i| scenes.remove(i))
            };
            let mut groups: Vec<Option<AnyView>> = Vec::new();
            for (title, ids) in GROUPS {
                let mut offers: Vec<Offer> = Vec::new();
                if title == "components-group-chat" {
                    offers.push(Offer {
                        key: "component-add-danmaku".into(),
                        name: ui.now_t("windows-danmaku"),
                        description: ui.now_t("components-danmaku-desc"),
                        refused: added(*danmaku),
                        msg: Box::new(|| {
                            Msg::Settings(SettingsMsg::SetDanmakuSeparateAndVisible(true))
                        }),
                        adds: Some(OverlayId::Danmaku),
                    });
                }
                if title == "components-group-music" {
                    offers.push(Offer {
                        key: "component-add-lyrics".into(),
                        name: ui.now_t("windows-lyrics"),
                        description: ui.now_t("components-lyrics-desc"),
                        refused: added(*lyrics),
                        msg: Box::new(|| Msg::Lyrics(crate::msg::LyricsMsg::ToggleEnabled)),
                        adds: Some(OverlayId::Lyrics),
                    });
                }
                offers.extend(ids.iter().filter_map(|id| take(id)));
                groups.push(group(ui, title, offers));
            }
            let (basic, packages): (Vec<_>, Vec<_>) = scenes
                .into_iter()
                .partition(|o| o.key.starts_with("component-add-scene-nanatype."));
            groups.push(group(ui, "components-group-packages", packages));
            groups.push(group(ui, "components-group-basic", basic));
            crate::ui::kit::sections(groups)
        },
    )
    .into_any()
}
