use super::panels::caption;
use super::*;

/// The kind's stripe on a marker chip in the cheat sheet.
const CHIP_STRIPE: f32 = 3.0;
/// The cheat sheet's lead column: a marker chip, or a chord of keycaps.
const SHEET_MARKERS_W: f32 = 116.0;
const SHEET_MARKERS_COL_W: f32 = 248.0;
const SHEET_KEYS_W: f32 = 184.0;
const SHEET_MEANING_MIN_W: f32 = 80.0;

/// A marker as the editor shows it, for the cheat sheet: the kind's stripe
/// and glyph, then its markup, on the editor's chip fill.
pub(super) fn marker_chip(
    look: &MarkerLook,
    kind: ChipKind,
    icon: nana_ui::runtime::Icon,
    markup: &str,
) -> AnyView {
    let ink = c(look.text);
    let mut glyph = IconGlyph::new(icon).size(icon::SM).decorative();
    glyph.style.foreground = None;
    Arc::make_mut(&mut glyph.style.layout).paint_colors.color =
        Some(nana_ui_core::PaintColor::srgb(ink));
    let mut st = Type::Overline.style();
    {
        let l = Arc::make_mut(&mut st.layout);
        l.paint_colors.color = Some(nana_ui_core::PaintColor::srgb(ink));
        l.white_space = nana_ui_core::WhiteSpaceSpec::Nowrap;
    }
    let fill = c(look.fill);
    let hue = c(kind.hue());
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::TIGHT)
            .align(AlignSpec::Center)
            .radius(nana_ui_core::RadiusTier::Xs)
            .with_layout(move |l| {
                l.min_height = Some(LengthSpec::Px(crate::ui::kit::keycap::H));
                l.flex_shrink = Some(0.0);
                l.paint_colors.background = Some(nana_ui_core::PaintColor::srgb(fill));
                l.padding_right = Some(LengthSpec::Px(inset::CHIP_X));
                l.overflow_x = nana_ui_core::OverflowSpec::Hidden;
            }),
    )
    .children((
        widget(Stack::row(0.0).with_layout(move |l| {
            l.width = Some(LengthSpec::Px(CHIP_STRIPE));
            l.min_height = Some(LengthSpec::Px(crate::ui::kit::keycap::H));
            l.align_self = Some(AlignSpec::Stretch);
            l.flex_shrink = Some(0.0);
            l.paint_colors.background = Some(nana_ui_core::PaintColor::srgb(hue));
        })),
        widget(glyph),
        widget(Text::new(markup).decorative().style(st)),
    ))
    .into_any()
}

/// One line of the cheat sheet: a fixed-width lead (a chip or keycaps) and
/// what it does.
fn sheet_row(lead: AnyView, lead_w: f32, meaning: String) -> AnyView {
    let mut st = Type::Caption.style();
    {
        let l = Arc::make_mut(&mut st.layout);
        l.width = Some(LengthSpec::Px(0.0));
        l.flex_grow = Some(1.0);
        l.flex_shrink = Some(1.0);
        l.min_width = Some(LengthSpec::Px(0.0));
    }
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::CONTROL)
            .align(AlignSpec::Center)
            .width(LengthSpec::Fill)
            .with_layout(|l| {
                l.min_height = Some(LengthSpec::Px(crate::ui::kit::keycap::H));
            }),
    )
    .children((
        widget(
            Stack::row(0.0)
                .align(AlignSpec::Center)
                .with_layout(move |l| {
                    l.width = Some(LengthSpec::Px(lead_w));
                    l.min_width = Some(LengthSpec::Px(lead_w));
                    l.flex_shrink = Some(0.0);
                }),
        )
        .children(lead),
        widget(Text::new(meaning).style(st).color(SemanticColorRole::Muted)),
    ))
    .into_any()
}

/// The `?` sheet: the markers the editor shows as chips with what each does,
/// and the input window's own keys.
pub fn cheat_sheet(ui: Ui) -> AnyView {
    let look = super::super::rich::MentionLook::for_ui(ui.chrome_untracked()).markers;
    let t = |k: &str| ui.now_t(k);
    let markers: Vec<AnyView> = [
        (ChipKind::Wait, ti::CLOCK, "/wait 500", "cheat-wait"),
        (
            ChipKind::Continue,
            ti::PLAYER_PLAY,
            "/pause",
            "cheat-pause",
        ),
        (ChipKind::Page, ti::PAGE_BREAK, "/page", "cheat-page"),
        (
            ChipKind::Expression,
            ti::MOOD_SMILE,
            "/expr …",
            "cheat-expr",
        ),
        (ChipKind::Sound, ti::MUSIC, "/se …", "cheat-se"),
        (
            ChipKind::Picture,
            ti::STICKER,
            "[sticker=…]",
            "cheat-sticker",
        ),
        (ChipKind::Mention, ti::AT, "@…", "cheat-at"),
    ]
    .into_iter()
    .map(|(kind, icon, markup, key)| {
        sheet_row(
            marker_chip(&look, kind, icon, markup),
            SHEET_MARKERS_W,
            t(key),
        )
    })
    .collect();
    // The keys as bound in Settings › Hotkeys; unbound ones are left out.
    let input = ui.settings.with_untracked(|s| s.hotkeys.input.clone());
    let bound = |k: InputKey| k.get(&input).map(|h| h.label(super::super::META_LABEL));
    let row = |k: InputKey, meaning: &str| {
        bound(k).map(|h| {
            sheet_row(
                super::super::kit::keycap::chord(&h),
                SHEET_KEYS_W,
                t(meaning),
            )
        })
    };
    // Two keys that step one way and the other: "A / B".
    let pair = |prev: InputKey, next: InputKey, meaning: &str| {
        match (bound(prev), bound(next)) {
            (Some(prev), Some(next)) => Some(
                widget(
                    Stack::row(0.0)
                        .gap_step(gap::step::TIGHT)
                        .align(AlignSpec::Center)
                        .wrap(true)
                        .width(LengthSpec::Fill),
                )
                .children((
                    widget(
                        Stack::row(0.0)
                            .gap_step(gap::step::TIGHT)
                            .align(AlignSpec::Center),
                    )
                    .children((
                        super::super::kit::keycap::chord(&prev),
                        widget(
                            Text::new("/")
                                .decorative()
                                .style(Type::Small.style())
                                .color(SemanticColorRole::Muted),
                        ),
                    )),
                    super::super::kit::keycap::chord(&next),
                ))
                .into_any(),
            ),
            (one, other) => one.or(other).map(|h| super::super::kit::keycap::chord(&h)),
        }
        .map(|lead| sheet_row(lead, SHEET_KEYS_W, t(meaning)))
    };
    let keys: Vec<AnyView> = [
        row(InputKey::Send, "tb-send"),
        row(InputKey::Newline, "cheat-newline"),
        row(InputKey::Bold, "tb-bold"),
        row(InputKey::Italic, "tb-italic"),
        row(InputKey::Underline, "tb-underline"),
        pair(InputKey::RecallPrev, InputKey::RecallNext, "cheat-recall"),
        pair(InputKey::ChatPrev, InputKey::ChatNext, "cheat-chat-select"),
        row(InputKey::Reply, "hotkeys-reply"),
        row(InputKey::Mention, "hotkeys-mention"),
        pair(InputKey::ScriptPrev, InputKey::ScriptNext, "cheat-script"),
        row(InputKey::Hide, "cheat-hide"),
        // The `@` / `/` list's own keys; not rebindable.
        Some(sheet_row(
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::HAIR)
                    .align(AlignSpec::Center),
            )
            .children((
                super::super::kit::keycap::chord("Tab"),
                widget(Text::new("/").style(Type::Micro.style())),
                super::super::kit::keycap::chord("Enter"),
            ))
            .into_any(),
            SHEET_KEYS_W,
            t("cheat-complete"),
        )),
    ]
    .into_iter()
    .flatten()
    .collect();
    let global_keys: Vec<AnyView> = ui.settings.with_untracked(|s| {
        [
            crate::msg::GlobalAction::Summon,
            crate::msg::GlobalAction::QuickInput,
            crate::msg::GlobalAction::Continue,
            crate::msg::GlobalAction::Skip,
            crate::msg::GlobalAction::ToggleLock,
        ]
        .into_iter()
        .filter_map(|action| {
            action.get(s).map(|hk| {
                let chord = hk.label(super::super::META_LABEL);
                sheet_row(
                    super::super::kit::keycap::chord(&chord),
                    SHEET_KEYS_W,
                    t(action.label_key()),
                )
            })
        })
        .collect()
    });
    let markers_col = widget(
        Stack::column(0.0)
            .gap_step(gap::step::TIGHT)
            .with_layout(|l| {
                l.width = Some(LengthSpec::Px(0.0));
                l.min_width = Some(LengthSpec::Px(SHEET_MARKERS_COL_W));
                l.flex_grow = Some(1.0);
                l.flex_shrink = Some(1.0);
            }),
    )
    .children((caption(t("cheat-markers")), markers));
    let keys_col = widget(
        Stack::column(0.0)
            .gap_step(gap::step::TIGHT)
            .with_layout(|l| {
                l.width = Some(LengthSpec::Px(0.0));
                l.flex_grow = Some(1.0);
                l.flex_shrink = Some(1.0);
                l.min_width = Some(LengthSpec::Px(SHEET_KEYS_W + SHEET_MEANING_MIN_W));
            }),
    )
    .children((
        caption(t("cheat-shortcuts")),
        keys,
        (!global_keys.is_empty()).then(|| caption(t("hotkeys-global"))),
        global_keys,
    ));
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::GROUP)
            .align(AlignSpec::Start)
            .wrap(true)
            .width(LengthSpec::Fill),
    )
    .children((markers_col, keys_col))
    .into_any()
}
