//! The card stack floating above the composer, at the bottom right of the
//! chat feed: one capsule per feature in use (lyrics, script, each custom
//! scene) that shows its state at a glance and opens its full card, under a
//! "+" that adds another.

mod scene;
mod script;

use nana_ui::runtime::{PopoverAlignment, PopoverPlacement, SizeChanged};
use nana_ui_core::RadiusTier;
use nanatype_lyrics::{MediaControl, PlaybackState};

use super::*;
use crate::msg::{LyricsMsg, SettingsMsg};
use crate::ui::InputPopupPanel;
use crate::ui::kit::{FramePaint, Tone};

pub(super) use scene::scene_card;
pub(super) use script::script_card;

/// Height of a labeled card capsule.
const CAPSULE_H: f32 = 28.0;
/// Diameter of an icon-only card capsule and of the "+" button.
const ICON_CAPSULE: f32 = 26.0;
/// Share of the window's width a labeled capsule may take: the feed keeps
/// the band the stack stands in clear, so a wider capsule covers no chat,
/// and a track or line is read whole rather than cut short.
const CAPSULE_SHARE: f32 = 0.75;
/// A labeled capsule may always grow this wide, however narrow the window.
const CAPSULE_MIN_CAP: f32 = 260.0;
/// Gap between the stack and the composer card below it.
const STACK_BOTTOM: f32 = 6.0;
/// Below this window width capsules show their glyph only.
const LABELS_BELOW: f32 = 360.0;

/// The stack over the chat feed, or inside the composer while the feed is
/// folded away (`inside`), where it keeps to glyphs so it covers less text.
/// It keeps to glyphs during the tour as well: labeled capsules ran over the
/// coach's copy and its buttons in a short window.
pub(super) fn stack(ui: Ui, inside: bool) -> AnyView {
    let body = dynamic(
        move || {
            (
                ui.chrome.locale.get(),
                inside
                    || ui.input.width.get() < LABELS_BELOW
                    || super::onboarding::active_target(ui).is_some(),
            )
        },
        move |(_, compact)| {
            let compact = *compact;
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::TIGHT)
                    .with_layout(|l| {
                        l.align_items = AlignSpec::End;
                        l.min_width = Some(LengthSpec::Px(0.0));
                        l.max_width = Some(LengthSpec::Fill);
                    }),
            )
            .children((
                add_button(ui),
                lyrics_capsule(ui, compact),
                script::capsule(ui, compact),
                scene::capsules(ui, compact),
            ))
            .into_any()
        },
    );
    widget(Stack::column(0.0).width(LengthSpec::Fill).with_layout(|l| {
        l.position = PositionSpec::Absolute;
        l.offset_bottom = Some(LengthSpec::Px(STACK_BOTTOM));
        l.offset_left = Some(LengthSpec::Px(inset::BAR_Y));
        l.offset_right = Some(LengthSpec::Px(inset::BAR_Y));
        l.align_items = AlignSpec::End;
        l.pointer_events = Some(PointerEventsSpec::None);
    }))
    .key(if inside {
        "input-card-stack-inside"
    } else {
        "input-card-stack"
    })
    .on(move |e: &SizeChanged| {
        // Only the stack over the feed takes room from it.
        let h = if inside { 0.0 } else { e.height + STACK_BOTTOM };
        if (ui.input.card_stack_h.get_untracked() - h).abs() > 0.5 {
            ui.input.card_stack_h.set(h);
        }
    })
    .children(body)
    .into_any()
}

/// What the "+" menu can still add.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Addable {
    lyrics: bool,
    script: bool,
    scene: bool,
}

impl Addable {
    fn read(ui: Ui) -> Self {
        ui.chrome.settings.with(|s| Self {
            lyrics: !s.lyrics.enabled,
            script: !s.general.script,
            scene: s.overlays.custom.len() < nanatype_settings::MAX_CUSTOM_OVERLAYS,
        })
    }

    fn any(self) -> bool {
        self.lyrics || self.script || self.scene
    }
}

/// The "+" on top of the stack: a menu of the cards not yet shown, with a
/// scene card per template, each opening on that template's own params.
fn add_button(ui: Ui) -> AnyView {
    let open = signal(false);
    let menu = dynamic(
        move || {
            (
                ui.chrome.locale.get(),
                Addable::read(ui),
                // The templates a scene can show come from the skin and the
                // installed packages.
                ui.display.skin.with(|sk| Arc::as_ptr(sk) as usize),
                ui.scene
                    .external_templates
                    .with(|e| Arc::as_ptr(e) as usize),
            )
        },
        move |&(locale, can, _, _)| {
            let label = ui.now_t("cards-add");
            let mut items: Vec<AnyView> = Vec::new();
            let mut item = |key: String,
                            glyph: nana_ui::runtime::Icon,
                            text: String,
                            unusable: Option<String>,
                            m: Box<dyn Fn() -> Msg + Send + Sync>| {
                let mut entry = ActionMenuItem::new(text).leading(glyph);
                if let Some(reason) = unusable {
                    entry = entry.hint(reason);
                    entry.disabled = true;
                }
                items.push(
                    widget(entry)
                        .key(key)
                        .on_cx(move |_, _: &Activate, cx| {
                            open.set(false);
                            cx.dispatch_program_all(m());
                        })
                        .into_any(),
                );
            };
            if can.lyrics {
                item(
                    "input-card-add-lyrics".into(),
                    ti::MUSIC,
                    ui.now_t("cards-add-lyrics"),
                    None,
                    Box::new(|| Msg::Lyrics(LyricsMsg::ToggleEnabled)),
                );
            }
            if can.script {
                item(
                    "input-card-add-script".into(),
                    ti::FILE_TEXT,
                    ui.now_t("cards-add-script"),
                    None,
                    Box::new(|| Msg::Settings(SettingsMsg::SetScript(true))),
                );
            }
            if can.scene {
                // A new scene follows the main skin, so that skin decides
                // which templates it can draw.
                let skin = ui.display.skin.get_untracked();
                for t in crate::ui::settings::scene_templates(ui, &skin, false, locale) {
                    item(
                        format!("input-card-add-scene-{}", t.id),
                        ti::LAYOUT_BOARD,
                        ui.tr("cards-add-scene-template", &[("name", t.name.into())]),
                        t.unusable,
                        Box::new(move || {
                            Msg::Settings(SettingsMsg::AddCustomOverlay {
                                template: t.id.clone(),
                            })
                        }),
                    );
                }
            }

            let mut b =
                kit::capsule_icon_button(ti::PLUS, label.clone(), ICON_CAPSULE).colors_from_style();
            b.disabled = !can.any();
            FramePaint::CAPSULE.apply(&mut b.style);
            let base = b.style.clone();
            let trigger = widget(b)
                .key("input-card-add")
                .bind(move |b: &mut IconButton| {
                    let coach =
                        super::onboarding::is_target(ui, super::onboarding::CoachTarget::Cards);
                    let style = if coach {
                        let mut st = base.clone();
                        super::popup::apply_active_frame(&mut st);
                        st.ring(SemanticColorRole::Accent, super::onboarding::COACH_RING)
                    } else {
                        base.clone()
                    };
                    if b.style != style {
                        b.style = style;
                    }
                    let on = open.get();
                    if b.expanded != Some(on) {
                        b.expanded = Some(on);
                    }
                })
                .on(move |_: &Activate| open.set(!open.get_untracked()));

            let mut menu = ActionMenu::new().trigger(label).bare_trigger(true);
            menu.popover.compact_trigger = true;
            menu.popover.placement = PopoverPlacement::Top;
            menu.popover.alignment = PopoverAlignment::End;
            widget(menu)
                .trigger(trigger)
                .bind(move |m: &mut ActionMenu| m.popover.open = open.get())
                .on(move |e: &PopoverToggled| open.set(e.open))
                .on(move |_: &PopoverClosed| open.set(false))
                .children(items)
                .into_any()
        },
    );
    widget(Stack::row(0.0).with_layout(|l| {
        l.flex_shrink = Some(0.0);
        l.pointer_events = Some(PointerEventsSpec::Auto);
    }))
    .node_ref(ui.onboarding.anchor_cards)
    .children(menu)
    .into_any()
}

/// The look of a card capsule: its glyph, the state dot's tone and the line
/// it shows.
pub(super) struct Face {
    pub(super) glyph: nana_ui::runtime::Icon,
    pub(super) tone: Tone,
    pub(super) text: String,
}

/// One card's capsule: a dot, a glyph and a line (or the glyph alone when
/// `compact`), pressing it sends `press`; `trailing` sits after the line.
/// How wide a labeled capsule may grow in this window.
fn capsule_cap(ui: Ui) -> f32 {
    (ui.input.width.get() * CAPSULE_SHARE).max(CAPSULE_MIN_CAP)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn capsule(
    ui: Ui,
    key: String,
    accessible: String,
    compact: bool,
    face: impl Fn() -> Face + Send + Sync + Copy + 'static,
    active: impl Fn() -> bool + Send + Sync + Copy + 'static,
    trailing: Option<AnyView>,
    press: impl Fn() -> Vec<Msg> + Send + 'static,
) -> AnyView {
    let dot = widget(kit::dot_frame().with_layout(|l| {
        l.pointer_events = Some(PointerEventsSpec::None);
    }))
    .bind(move |s: &mut Stack| {
        *s = kit::dot_frame().surface(face().tone.role());
        s.layout_mut().pointer_events = Some(PointerEventsSpec::None);
    });

    if compact {
        let mut b =
            kit::capsule_icon_button(face().glyph, accessible, ICON_CAPSULE).colors_from_style();
        FramePaint::CAPSULE.apply(&mut b.style);
        let base = b.style.clone();
        let btn = widget(b)
            .key(key)
            .bind(move |b: &mut IconButton| {
                let f = face();
                if b.icon != f.glyph {
                    b.icon = f.glyph;
                }
                let on = active();
                if b.expanded != Some(on) {
                    b.expanded = Some(on);
                }
                let mut style = base.clone();
                if on {
                    super::popup::apply_active_frame(&mut style);
                }
                if b.style != style {
                    b.style = style;
                }
            })
            .on_cx(move |_, _: &Activate, cx| {
                for m in press() {
                    cx.dispatch_program_all(m);
                }
            });
        let badge = widget(Stack::row(0.0).with_layout(|l| {
            l.position = PositionSpec::Absolute;
            l.offset_right = Some(LengthSpec::Px(inset::CHIP_Y));
            l.offset_top = Some(LengthSpec::Px(inset::CHIP_Y));
            l.pointer_events = Some(PointerEventsSpec::None);
        }))
        .children(dot);
        return widget(Stack::row(0.0).with_layout(|l| {
            l.position = PositionSpec::Relative;
            l.flex_shrink = Some(0.0);
            l.pointer_events = Some(PointerEventsSpec::Auto);
        }))
        .children((btn, badge))
        .into_any();
    }

    let glyph = widget(IconGlyph::new(face().glyph).size(icon::SM).decorative()).bind(
        move |g: &mut IconGlyph| {
            let next = face().glyph;
            if g.icon != next {
                g.icon = next;
            }
            let role = if active() {
                SemanticColorRole::AccentOnSoft
            } else {
                SemanticColorRole::Muted
            };
            if g.style.foreground_role() != Some(role) {
                g.style.set_foreground(Some(role));
            }
        },
    );
    let text = widget(
        Text::new(face().text)
            .style({
                let mut st = Type::Small.style();
                let l = Arc::make_mut(&mut st.layout);
                l.min_width = Some(LengthSpec::Px(0.0));
                l.flex_shrink = Some(1.0);
                st
            })
            .truncating(),
    )
    .key(format!("{key}-text"))
    .bind(move |t: &mut Text| {
        let next = face().text;
        if t.value != next {
            t.value = next;
        }
    });
    let row = widget(
        Stack::row(0.0)
            .gap_step(gap::step::TIGHT)
            .align(AlignSpec::Center)
            .with_layout(|l| {
                l.min_width = Some(LengthSpec::Px(0.0));
                l.flex_shrink = Some(1.0);
                l.pointer_events = Some(PointerEventsSpec::None);
            }),
    )
    .children((dot, glyph, text));
    let b = Button::new("")
        .accessible_name(accessible)
        .kind(ButtonKind::Ghost)
        .size(ControlSize::Small);
    let mut base = b.style.clone();
    // The small size's floor is a theme step (28 in the default theme) that
    // every theme install writes back over a literal `min_height`: left on,
    // it outgrew the height below and the hover fill ran over the border.
    base.set_control_height(None);
    {
        let l = Arc::make_mut(&mut base.layout);
        l.padding_left = Some(LengthSpec::Px(inset::CHIP_X));
        l.padding_right = Some(LengthSpec::Px(inset::CHIP_X));
        // Inside the capsule's hairline.
        l.height = Some(LengthSpec::Px(CAPSULE_H - 2.0 * kit::HAIRLINE));
        l.min_width = Some(LengthSpec::Px(0.0));
        l.flex_shrink = Some(1.0);
        // A button stacks its children in a column, where the row inside
        // keeps its natural width and a long label runs past the pill. As a
        // row it gives way, and the label is cut with an ellipsis.
        l.direction = Some(nana_ui_core::FlexDirection::Row);
        base.set_radius(Some(RadiusTier::Full));
    }
    let main = widget(b.style(base.clone()))
        .key(key)
        .bind(move |b: &mut Button| {
            let on = active();
            if b.expanded != Some(on) {
                b.expanded = Some(on);
            }
            let mut style = base.clone();
            if on {
                super::popup::apply_active_frame(&mut style);
            }
            if b.style != style {
                b.style = style;
            }
        })
        .children(row)
        .on_cx(move |_, _: &Activate, cx| {
            for m in press() {
                cx.dispatch_program_all(m);
            }
        });
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::HAIR)
            .align(AlignSpec::Center)
            .surface(SemanticColorRole::Surface)
            .border(SemanticColorRole::BorderStrong, kit::HAIRLINE)
            .radius(RadiusTier::Full)
            .with_layout(|l| {
                l.height = Some(LengthSpec::Px(CAPSULE_H));
                l.max_width = Some(LengthSpec::Px(CAPSULE_MIN_CAP));
                l.min_width = Some(LengthSpec::Px(0.0));
                l.flex_shrink = Some(1.0);
                l.padding_right = Some(LengthSpec::Px(if trailing.is_some() {
                    inset::CHIP_Y
                } else {
                    0.0
                }));
                l.pointer_events = Some(PointerEventsSpec::Auto);
            }),
    )
    // The cap is the capsule's own, in pixels: a `Fill` cap left the
    // capsule at its natural width, and one with buttons ran past the
    // column's right edge instead of cutting its label.
    .bind(move |s: &mut Stack| {
        let next = Some(LengthSpec::Px(capsule_cap(ui)));
        if s.node_style().layout.max_width != next {
            s.layout_mut().max_width = next;
        }
    })
    .children((main, trailing))
    .into_any()
}

/// Whether `panel` is a card's full panel, shown by [`card_popover`].
fn is_card_panel(panel: InputPopupPanel) -> bool {
    matches!(
        panel,
        InputPopupPanel::Lyrics | InputPopupPanel::Script | InputPopupPanel::Scene
    )
}

/// The one popover every card opens in, hung from the right end of the
/// title bar's rule and dropping down over the window. Opened above its
/// capsule, a card only had the room left over the stack, which in a short
/// window was a few rows: the capsules set which panel shows, and this
/// shows it.
pub(super) fn card_popover(ui: Ui) -> AnyView {
    let anchor = widget(Stack::row(0.0).with_layout(|l| {
        l.width = Some(LengthSpec::Px(0.0));
        l.height = Some(LengthSpec::Px(0.0));
        l.pointer_events = Some(PointerEventsSpec::None);
    }))
    .key("input-card-anchor");
    let popover = super::popup::anchored_popover(
        ui,
        InputPopupPanel::Lyrics,
        ui.now_t("cards-panel"),
        PopoverPlacement::Bottom,
        PopoverAlignment::End,
        anchor.into_any(),
        |cur| is_card_panel(cur).then_some(cur),
    );
    widget(Stack::row(0.0).width(LengthSpec::Fill).with_layout(|l| {
        l.position = PositionSpec::Relative;
        l.height = Some(LengthSpec::Px(0.0));
        l.flex_shrink = Some(0.0);
        l.justify_content = JustifySpec::End;
        l.padding_right = Some(LengthSpec::Px(inset::BAR_Y));
        // No height to block anything; `None` here would carry down to the
        // card and leave it unclickable.
    }))
    .key("input-card-popover")
    .children(popover)
    .into_any()
}

/// The lyrics card: the track playing and how lyrics fare, opening the
/// lyrics panel.
fn lyrics_capsule(ui: Ui, compact: bool) -> AnyView {
    let label = ui.now_t("wb-lyrics-tooltip");
    let face = move || Face {
        glyph: ti::MUSIC,
        tone: super::top_bar::lyrics_tone(ui),
        text: ui.media.lyrics.with(|st| {
            if st.track_label.is_empty() {
                ui.now_t("wb-lyrics")
            } else {
                st.track_label.clone()
            }
        }),
    };
    let active = move || super::popup::is_panel_active(ui, InputPopupPanel::Lyrics);
    let controls = (!compact && nanatype_lyrics::MEDIA_CONTROL_SUPPORTED).then(|| {
        widget(
            Stack::row(0.0)
                .align(AlignSpec::Center)
                .with_layout(|l| l.flex_shrink = Some(0.0)),
        )
        // Only while a player is followed: there is nothing to control
        // otherwise.
        .visible(move || ui.media.lyrics.with(|st| st.app_id.is_some()))
        .children((
            media_button(ui, "input-card-lyrics-prev", MediaControl::Previous),
            media_button(ui, "input-card-lyrics-play", MediaControl::TogglePlayPause),
            media_button(ui, "input-card-lyrics-next", MediaControl::Next),
        ))
        .into_any()
    });
    let trigger = capsule(
        ui,
        "input-card-lyrics".into(),
        label.clone(),
        compact,
        face,
        active,
        controls,
        move || vec![InputPopupPanel::Lyrics.toggled(ui).show_msg()],
    );
    widget(Stack::row(0.0).with_layout(|l| {
        l.min_width = Some(LengthSpec::Px(0.0));
        l.max_width = Some(LengthSpec::Fill);
        l.pointer_events = Some(PointerEventsSpec::Auto);
    }))
    .visible(move || ui.chrome.settings.with(|s| s.lyrics.enabled))
    .children(trigger)
    .into_any()
}

/// A transport button on the lyrics card's capsule; play and pause share
/// one, which shows what pressing it does.
fn media_button(ui: Ui, key: &'static str, action: MediaControl) -> AnyView {
    let face = move || -> (nana_ui::runtime::Icon, &'static str) {
        match action {
            MediaControl::Previous => (ti::PLAYER_TRACK_PREV, "cards-lyrics-prev"),
            MediaControl::Next => (ti::PLAYER_TRACK_NEXT, "cards-lyrics-next"),
            MediaControl::TogglePlayPause => {
                if ui
                    .media
                    .lyrics
                    .with(|st| st.status == PlaybackState::Playing)
                {
                    (ti::PLAYER_PAUSE, "cards-lyrics-pause")
                } else {
                    (ti::PLAYER_PLAY, "cards-lyrics-play")
                }
            }
        }
    };
    let (glyph, label_key) = face();
    let label = ui.now_t(label_key);
    let b = IconButton::new(glyph, label.clone())
        .compact(true)
        .kind(ButtonKind::Ghost)
        .with_tooltip(label);
    widget(b)
        .key(key)
        .bind(move |b: &mut IconButton| {
            let (glyph, label_key) = face();
            if b.icon != glyph {
                b.icon = glyph;
                let label = ui.now_t(label_key);
                b.label = label.clone().into();
                b.tooltip = Some(nana_ui::runtime::IconButtonTooltip {
                    label: label.into(),
                    config: Default::default(),
                });
            }
        })
        .on_cx(move |_, _: &Activate, cx| {
            cx.dispatch_program_all(Msg::Lyrics(LyricsMsg::Control(action)));
        })
        .into_any()
}
