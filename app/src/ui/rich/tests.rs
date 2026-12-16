use super::convert::*;
use super::render::*;
use super::*;

#[test]
fn object_ids_dedupe_without_evicting_editor_inlines() {
    let mut objects = Objects::default();
    let a = objects.intern(&Inline::text("a"));
    assert_eq!(objects.intern(&Inline::text("a")), a);
    for n in 0..4104 {
        objects.intern(&Inline::text(format!("object-{n}")));
    }
    assert!(objects.by_id.contains_key(&a));
    assert_eq!(objects.by_id[&a].as_ref(), &Inline::text("a"));
}

#[test]
fn local_effect_palette_scopes_indices_per_document() {
    let look = look();
    let urls = HashMap::new();
    let env = Env {
        look: &look,
        urls: &urls,
        editor: false,
        locale: Locale::ZhCn,
    };
    let doc =
        nanatype_markup::parse("[wave]波浪[/wave]普通[shake]抖动[/shake][wave]再波[/wave]").doc;
    let before_editor_attrs = attr_version();
    let (rich, palette) = to_rich_with_palette(&doc, &env);
    assert_eq!(attr_version(), before_editor_attrs);
    assert_eq!(palette.len(), 2);
    assert_eq!(from_rich_with_palette(&rich, &look, &palette), doc);
    let chains = palette.chains(&EffectDefaults::default(), false);
    assert_eq!(chains.len(), 2);
    assert_eq!(
        palette.chains(&EffectDefaults::default(), true)[0].0.len(),
        0
    );
}

#[test]
fn latin_defaults_preserve_words_explicit_fonts_and_editor_roundtrip() {
    let mut look = look();
    look.latin = Some(("Tangerine".into(), 700));
    let urls = HashMap::new();
    let doc = nanatype_markup::parse("中文 Sonnet café [b]Bold[/b] [font=Consolas]Code[/font]").doc;
    let rich = to_rich(
        &doc,
        &Env {
            look: &look,
            urls: &urls,
            editor: true,
            locale: Locale::ZhCn,
        },
    );
    assert_eq!(from_rich(&rich, &look), doc);
    let sonnet = rich.text().find("Sonnet").unwrap();
    assert_eq!(
        rich.style_at(sonnet).unwrap().shape.family.as_deref(),
        Some("Tangerine")
    );
    assert_eq!(
        rich.style_at(sonnet).unwrap().shape.weight,
        None,
        "default script must not become an authored bold attribute"
    );
    let code = rich.text().find("Code").unwrap();
    assert_eq!(
        rich.style_at(code).unwrap().shape.family.as_deref(),
        Some("Consolas")
    );
    assert!(
        rich.spans()
            .iter()
            .any(|(range, _)| range.contains(&sonnet) && range.end >= sonnet + 6),
        "cursive words must stay in one span"
    );
}

#[test]
fn personalized_body_font_disables_default_latin_face_per_surface() {
    let mut skin = (*nanatype_skin::SkinRegistry::new(None, "1.0.0")
        .load("nanatype.sonnet")
        .unwrap()
        .skin)
        .clone();
    skin.dialogue.text.font_family = Some("Consolas".into());
    let entrance = Entrance {
        kind: EntranceKind::None,
        ms: 0,
    };
    assert!(
        super::super::dialogue::Base::dialogue(&skin, entrance, false)
            .look()
            .latin
            .is_none()
    );
    assert!(
        super::super::dialogue::Base::history(&skin, entrance, false)
            .look()
            .latin
            .is_some()
    );
    skin.history.text.font_family = Some("Consolas".into());
    assert!(
        super::super::dialogue::Base::history(&skin, entrance, false)
            .look()
            .latin
            .is_none()
    );
}

#[test]
fn scaled_glyphs_get_a_transform_that_resamples_them() {
    use nana_ui_core::GlyphPresentation;
    let defaults = EffectDefaults::default();
    let look = look();
    let urls = HashMap::new();
    let env = Env {
        look: &look,
        urls: &urls,
        editor: false,
        locale: Locale::ZhCn,
    };
    let chains = |doc: &Document, reduced: bool| {
        let (_, palette) = to_rich_with_palette(doc, &env);
        GlyphPresentation::chains(palette.chains(&defaults, reduced), None)
    };
    let pulse = nanatype_markup::parse("[pulse]脉动 Pulse[/pulse]").doc;
    let wave = nanatype_markup::parse("[wave]波浪 Wave[/wave]").doc;
    let t = glyph_resampling(&pulse, &chains(&pulse, false)).expect("pulse scales glyphs");
    // Not a translation, which is what earns bilinear sampling, yet within
    // a hundredth of a pixel of the identity across a 4K-wide box.
    assert!(t.a != 1.0 && t.d != 1.0 && t.b == 0.0 && t.c == 0.0);
    assert!((1.0 - t.a) * 4096.0 < 0.01 && t.e == 0.0 && t.f == 0.0);
    // Moving and recolouring glyphs keep their exact texels.
    assert_eq!(glyph_resampling(&wave, &chains(&wave, false)), None);
    // Reduced motion and a zero amount leave nothing to resample.
    assert_eq!(glyph_resampling(&pulse, &chains(&pulse, true)), None);
    let still = EffectDefaults {
        pulse_amount: 0.0,
        ..EffectDefaults::default()
    };
    let (_, palette) = to_rich_with_palette(&pulse, &env);
    let none = GlyphPresentation::chains(palette.chains(&still, false), None);
    assert_eq!(glyph_resampling(&pulse, &none), None);
    // A pop entrance grows each glyph from half its size.
    let plain = nanatype_markup::parse("出现 Appear").doc;
    let rich = to_rich(&plain, &env);
    let reveal = nanatype_core::Reveal::full(0);
    let plan = |kind| {
        RevealPlan::new(&rich, &reveal, Entrance { kind, ms: 200 }).schedule(
            Duration::ZERO,
            0,
            false,
        )
    };
    let pop = GlyphPresentation::chains(Arc::from([]), Some(plan(EntranceKind::Pop)));
    assert_eq!(glyph_resampling(&plain, &pop), Some(t));
    let fade = GlyphPresentation::chains(Arc::from([]), Some(plan(EntranceKind::Fade)));
    assert_eq!(glyph_resampling(&plain, &fade), None);
}

fn look() -> Look {
    Look {
        size: 28.0,
        color: Rgba8::BLACK,
        weight: 500,
        line_height: 1.4,
        sticker_scale: 1.0,
        body: None,
        name: Some("Name Font".into()),
        accent: Some("Accent Font".into()),
        latin: None,
        mention: MentionLook::default(),
        ink: None,
    }
}

#[test]
fn stickers_take_the_user_size_in_line_heights_and_pictures_their_own() {
    let doc = nanatype_markup::parse("[sticker=cats/hello h=4][img=blob:x h=2]").doc;
    let urls: HashMap<String, String> = doc.paragraphs[0]
        .inlines
        .iter()
        .filter_map(|i| match i {
            Inline::Atom(a) => Some((a.asset.to_string(), "file:///missing.png".to_owned())),
            _ => None,
        })
        .collect();
    let heights = |scale: f32| {
        let look = Look {
            sticker_scale: scale,
            ..look()
        };
        let env = Env {
            look: &look,
            urls: &urls,
            editor: false,
            locale: Locale::ZhCn,
        };
        to_rich(&doc, &env)
            .objects()
            .iter()
            .map(|(_, o)| o.height_px)
            .collect::<Vec<_>>()
    };
    // 28 px text at a 1.4 line height: a 39.2 px line.
    assert_eq!(heights(1.0), vec![28.0 * 1.4, 56.0]);
    assert_eq!(heights(2.0), vec![28.0 * 1.4 * 2.0, 56.0]);
}

fn round_trip(markup: &str) {
    let doc = nanatype_markup::parse(markup).doc;
    let urls = HashMap::new();
    let look = look();
    let env = Env {
        look: &look,
        urls: &urls,
        editor: true,
        locale: Locale::ZhCn,
    };
    let rich = to_rich(&doc, &env);
    let back = from_rich(&rich, &look);
    assert_eq!(
        nanatype_markup::serialize(&back),
        nanatype_markup::serialize(&doc),
        "{markup}"
    );
}

#[test]
fn changing_skins_preserves_fixed_sizes_and_authored_font_roles() {
    let doc = nanatype_markup::parse(
        "[size=32px][font=name]固定[/font][/size][size=1.5][font=\"Name Font\"]相对[/font][/size]",
    )
    .doc;
    let urls = HashMap::new();
    let mut next = look();
    next.size = 40.0;
    next.name = Some("New Name Font".into());
    for look in [look(), next] {
        let rich = to_rich(
            &doc,
            &Env {
                look: &look,
                urls: &urls,
                editor: true,
                locale: Locale::ZhCn,
            },
        );
        assert_eq!(from_rich(&rich, &look), doc);
        assert_eq!(
            rich.style_at(0).unwrap().shape.family.as_deref(),
            look.name.as_deref()
        );
        let last = rich.spans().iter().last().unwrap().1;
        assert_eq!(last.shape.family.as_deref(), Some("Name Font"));
        assert_eq!(last.shape.size_em, Some(1.5));
    }
}

#[test]
fn emphasis_draws_bold_and_spaced_and_survives_the_editor() {
    round_trip("前[em]重要[/em][em=250][b=0]轻[/b][/em][em][i]斜[/i][/em]后");
    let doc = nanatype_markup::parse("[em]强调[/em]").doc;
    let urls = HashMap::new();
    let look = look();
    let rich = to_rich(
        &doc,
        &Env {
            look: &look,
            urls: &urls,
            editor: true,
            locale: Locale::ZhCn,
        },
    );
    let style = rich.style_at(0).unwrap();
    assert_eq!(style.shape.weight, Some(bold_weight(&look)));
    assert_eq!(
        style.shape.letter_spacing_px,
        Some(look.size * EMPHASIS_TRACKING_EM)
    );
    assert_eq!(from_rich(&rich, &look), doc);
}

#[test]
fn documents_survive_the_editor() {
    round_trip("你好[b]粗[/b][i]斜[/i][u]下[/u][s]删[/s]");
    round_trip(
        "[align=center][size=32px][font=body]固定[/font][/size][/align]\n[align=end][/align]",
    );
    round_trip("[size=1]倍率[/size][font=name]槽[/font][font=\"Name Font\"]同名字体[/font]");
    round_trip("[color=#e86a92]红[/color][size=1.5]大[/size][font=accent]装[/font]");
    round_trip("[stroke=#ffffff,2]描[/stroke][shadow=#000000aa,2,2,4]影[/shadow]");
    round_trip("[shake]抖[/shake][wave amp=2]波[/wave][speed=0.5]慢[/speed][instant]快[/instant]");
    round_trip("[ruby=かんじ]漢字[/ruby]と[b][ruby=よ]読[/ruby][/b]");
    round_trip("一[wait=500]二[pause]三[page]四[se=coin][expr=smile][screenshake=4,200]");
    round_trip("第一段\n第二段\n\n第四段");
    round_trip(
        "你好[at=42 name=观众 avatar=blob:blive-face-42]！[wave][at name=\"无 uid\"][/wave]",
    );
}

#[test]
fn mention_labels_read_on_every_builtin_skin() {
    let reg = nanatype_skin::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
    for e in reg.entries() {
        let skin = reg.load(&e.id).unwrap().skin;
        let (fill, text) = mention_colors(&skin);
        let r = crate::skin_theme::contrast(text.with_alpha(255), fill.with_alpha(255));
        assert!(r >= MENTION_MIN, "{}: @ label {r:.2}:1", e.id);
    }
}

#[test]
fn a_mention_keeps_the_skins_ink_and_deepens_a_light_fill() {
    let reg = nanatype_skin::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
    for id in ["nanatype.rpg", "nanatype.night", "nanatype.pixel"] {
        let skin = reg.load(id).unwrap().skin;
        let (fill, text) = mention_colors(&skin);
        // White on the accent, as the skin says; never dark ink, which
        // the line's drop shadow smears.
        assert_eq!(
            text,
            skin.color(skin.mention.text_color).with_alpha(255),
            "{id}"
        );
        assert!(crate::skin_theme::contrast(text, fill.with_alpha(255)) >= MENTION_MIN);
    }
    // A fill that already reads is kept exactly as the skin authored it.
    let pixel = reg.load("nanatype.pixel").unwrap().skin;
    assert_eq!(mention_colors(&pixel).0, pixel.color(pixel.mention.fill));
}

#[test]
fn vertical_inline_badges_keep_one_playback_unit_and_images_keep_physical_aspect() {
    let mut builder = RichText::builder();
    builder.object(RichObject::image(10, "file:///wide.png", 80., 40.));
    builder.object(RichObject::label(
        20,
        "@奈奈 & <friend>",
        RichLabelStyle::default(),
    ));
    let mut rich = builder.build();
    let before = rich.text().to_owned();
    let offsets: Vec<_> = rich.objects().iter().map(|(at, o)| (*at, o.id)).collect();
    vertical_objects(&mut rich, &look(), 400.);
    assert_eq!(rich.text(), before);
    assert_eq!(
        rich.objects()
            .iter()
            .map(|(at, o)| (*at, o.id))
            .collect::<Vec<_>>(),
        offsets
    );
    assert_eq!(rich.objects()[0].1.width_px, 40.);
    assert_eq!(rich.objects()[0].1.height_px, 80.);
    let object = &rich.objects()[1].1;
    assert!(object.width_px > object.height_px);
    let RichObjectContent::Image { source } = &object.content else {
        panic!("vertical label image");
    };
    assert!(source.starts_with("data:image/svg+xml;base64,"));
    let mut again = RichText::builder();
    again.object(RichObject::label(
        50,
        "@奈奈 & <friend>",
        RichLabelStyle::default(),
    ));
    let mut again = again.build();
    vertical_objects(&mut again, &look(), 400.);
    assert_eq!(
        again.objects()[0].1.id,
        50,
        "cached pictures must not replace object identities"
    );
}

#[test]
fn a_mention_is_one_label_object_with_its_avatar() {
    let doc = nanatype_markup::parse("[at=42 name=观众 avatar=blob:blive-face-42]").doc;
    let mut urls = HashMap::new();
    urls.insert(
        "blob:blive-face-42".to_owned(),
        "file:///f/42.png".to_owned(),
    );
    let look = look();
    let env = Env {
        look: &look,
        urls: &urls,
        editor: false,
        locale: Locale::ZhCn,
    };
    let rich = to_rich(&doc, &env);
    let (_, object) = &rich.objects()[0];
    assert_eq!(
        object.tag_label().map(|l| l.to_string()),
        Some("@观众".into())
    );
    let style = object.label_style().expect("a styled label");
    assert_eq!(style.icon.as_deref(), Some("file:///f/42.png"));
}

#[test]
fn editor_markers_are_readable_chips_with_a_glyph() {
    let reg = nanatype_skin::SkinRegistry::new(None, "test");
    for e in reg.entries() {
        let skin = reg.load(&e.id).expect("skin loads").skin;
        let m = MarkerLook::from_skin(&skin);
        let r = crate::skin_theme::contrast(m.text, m.fill);
        assert!(r >= 4.5, "{}: marker chip ink {r:.2}:1", e.id);
    }
    let doc = nanatype_markup::parse("[wait=500][se=coin]").doc;
    let urls = HashMap::new();
    let look = look();
    let env = Env {
        look: &look,
        urls: &urls,
        editor: true,
        locale: Locale::ZhCn,
    };
    let rich = to_rich(&doc, &env);
    let icons: Vec<String> = rich
        .objects()
        .iter()
        .map(|(_, o)| {
            let icon = o.label_style().and_then(|s| s.icon.clone());
            icon.expect("a glyph").to_string()
        })
        .collect();
    assert_eq!(icons.len(), 2);
    assert!(icons.iter().all(|i| i.starts_with("data:image/svg+xml,")));
    assert_ne!(icons[0], icons[1], "each kind has its own glyph");
}

#[test]
fn reveal_plans_follow_units_across_paragraphs() {
    let doc = Document::plain("ab\ncd");
    let urls = HashMap::new();
    let look = look();
    let env = Env {
        look: &look,
        urls: &urls,
        editor: false,
        locale: Locale::ZhCn,
    };
    let rich = to_rich(&doc, &env);
    let reveal = Reveal {
        visible_from: 0,
        shown: 1,
        segment: Some(nanatype_core::SegmentReveal {
            origin_ms: 1000,
            start: 1,
            reveal_ms: vec![0, 100, 200].into(),
        }),
        unit_times: None,
        hidden_from: 4,
    };
    let plan = RevealPlan::new(
        &rich,
        &reveal,
        Entrance {
            kind: EntranceKind::Fade,
            ms: 100,
        },
    );
    assert_eq!(
        plan.at_ms,
        vec![Some(0), Some(1000), Some(1000), Some(1100), Some(1200)]
    );
}

#[test]
fn reveal_offsets_follow_the_frame_anchor_not_a_later_sample() {
    let origin = 5_000u64;
    let plan = RevealPlan {
        at_ms: vec![Some(origin), Some(origin + 65), Some(origin + 130)],
        intro: Entrance {
            kind: EntranceKind::None,
            ms: 0,
        },
    };
    let anchored = plan.schedule(Duration::ZERO, origin, false);
    let expect: Vec<f32> = [0u64, 65, 130]
        .into_iter()
        .map(|delay| delay as f32 / 1000.)
        .collect();
    assert_eq!(anchored.at_s.as_ref(), expect.as_slice());
    let late = plan.schedule(Duration::ZERO, origin + 120, false);
    assert!(
        late.at_s[0] < 0.,
        "a later sample shows the first glyph before its effect: {}",
        late.at_s[0]
    );
}

fn builtin(id: &str) -> nanatype_skin::PreparedSkin {
    let reg = nanatype_skin::SkinRegistry::new(None, "test");
    (*reg
        .load(&format!("nanatype.{id}"))
        .expect("builtin skin loads")
        .skin)
        .clone()
}

fn display_spans(skin: &nanatype_skin::PreparedSkin, markup: &str) -> Vec<RichSpanStyle> {
    let base = super::super::dialogue::Base::dialogue(
        skin,
        Entrance {
            kind: EntranceKind::None,
            ms: 0,
        },
        false,
    );
    let look = base.look();
    let doc = nanatype_markup::parse(markup).doc;
    let urls = HashMap::new();
    let env = Env {
        look: &look,
        urls: &urls,
        editor: false,
        locale: Locale::ZhCn,
    };
    to_rich(&doc, &env)
        .spans()
        .iter()
        .map(|(_, s)| s.clone())
        .collect()
}

#[test]
fn low_contrast_runs_get_the_guard_outline_in_the_darkest_ink() {
    let pixel = builtin("pixel");
    assert_eq!(pixel.effects.contrast_guard, 3.0);
    let spans = display_spans(&pixel, "[color=#e8f0a0]淡[/color][color=#0f380f]深[/color]");
    let pale = spans[0].paint.stroke.expect("pale run is outlined");
    assert_eq!(pale.width_px, GUARD_STROKE);
    assert_eq!(pale.color, color(Rgba8::rgb(15, 56, 15)));
    assert!(spans.iter().skip(1).all(|s| s.paint.stroke.is_none()));
    // Skins without the guard leave runs alone.
    let night = builtin("night");
    let spans = display_spans(&night, "[color=#101830]暗[/color]");
    assert!(spans[0].paint.stroke.is_none());
}

#[test]
fn the_editor_never_gets_display_only_effects() {
    let pixel = builtin("pixel");
    let look = super::super::dialogue::Base::editor(&pixel).look();
    assert!(look.ink.is_none());
}

#[test]
fn a_tinted_skin_glow_follows_the_runs_own_colour() {
    let terminal = builtin("terminal");
    let spans = display_spans(&terminal, "[color=#ff5050]红[/color]");
    let shadows = spans[0].paint.shadows.as_deref().expect("own shadow");
    assert_eq!(shadows[0].color, color(Rgba8::rgba(255, 80, 80, 0x8c)));
}

#[test]
fn a_glow_on_a_light_box_is_soft() {
    let halo = builtin("halo");
    let spans = display_spans(&halo, "[shadow=#0876d0,0,0,8]光[/shadow]");
    let sh = spans[0].paint.shadows.as_deref().unwrap()[0];
    assert_eq!(sh.blur_px, 10.0);
    assert_eq!(sh.color, color(Rgba8::rgba(8, 118, 208, 140)));
}

#[cfg(test)]
mod effect_cache_tests {
    use super::*;
    #[test]
    fn paused_and_already_shown_reveals_do_not_schedule_hidden_glyphs() {
        let plan = RevealPlan {
            at_ms: vec![Some(100), None, None],
            intro: Entrance {
                kind: EntranceKind::Fade,
                ms: 200,
            },
        };
        let schedule = plan.schedule(Duration::ZERO, 0, false);
        assert_eq!(schedule.limit, Some(1));
        assert!(schedule.end() < Duration::from_secs(1));
        let plan = RevealPlan {
            at_ms: vec![None],
            ..plan
        };
        assert_eq!(
            plan.schedule(Duration::ZERO, 0, false).end(),
            Duration::ZERO
        );
    }
    #[test]
    fn empty_pacing_and_reduced_effects_are_static_and_tables_are_cached() {
        let pacing = attr_index(&Effects::default(), Pace::FixedMs(33)).unwrap() as usize;
        let defaults = EffectDefaults::default();
        let table = effect_table(&defaults, false);
        assert!(table[pacing].0.is_empty());
        let version = attr_version();
        let cached = effect_table(&defaults, false);
        if version == attr_version() && table.len() == version {
            assert!(Arc::ptr_eq(&table, &cached));
        }
        let effects = Effects {
            continuous: vec![
                nanatype_model::Continuous::new(ContinuousKind::Wave),
                nanatype_model::Continuous::new(ContinuousKind::Rainbow),
            ],
            entrance: None,
            emphasis: None,
        };
        let index = attr_index(&effects, Pace::Inherit).unwrap() as usize;
        let table = effect_table(&defaults, false);
        assert_eq!(table[index].0.len(), 2);
        assert!(effect_table(&defaults, true)[index].0.is_empty());
    }

    /// Every look of `chain` over a few glyphs and a couple of seconds, in
    /// text set in `mode`.
    fn looks(
        chain: &[nana_ui_core::GlyphEffect],
        reveal: Option<&nana_ui_core::RevealSchedule>,
        mode: nana_ui_core::WritingModeSpec,
    ) -> Vec<nana_ui_core::GlyphSample> {
        (0..4u32)
            .flat_map(|ordinal| {
                (0..48u64).map(move |i| {
                    nana_ui_core::evaluate_glyph_chain_in(
                        chain,
                        reveal,
                        ordinal,
                        Duration::from_millis(i * 37),
                        mode,
                    )
                })
            })
            .collect()
    }

    fn moves(looks: &[nana_ui_core::GlyphSample], axis: usize) -> bool {
        looks.iter().any(|look| look.offset[axis].abs() > 1e-3)
    }

    /// Wave and jump move a glyph across its line: over it in horizontal
    /// text, sideways in vertical text, never along the column. The table is
    /// the same for both; NanaUI turns the motion with the text's writing
    /// mode. Nothing swells a glyph in their place.
    #[test]
    fn wave_and_jump_move_vertical_glyphs_across_their_column() {
        use nana_ui_core::WritingModeSpec;
        let defaults = EffectDefaults::default();
        for kind in [ContinuousKind::Wave, ContinuousKind::Jump] {
            let effects = Effects {
                continuous: vec![nanatype_model::Continuous::new(kind)],
                entrance: None,
                emphasis: None,
            };
            let index = attr_index(&effects, Pace::Inherit).unwrap() as usize;
            let chain = effect_table(&defaults, false)[index].clone();
            let across = looks(&chain.0, None, WritingModeSpec::HorizontalTb);
            assert!(moves(&across, 1) && !moves(&across, 0), "{kind:?}");
            for mode in [WritingModeSpec::VerticalRl, WritingModeSpec::VerticalLr] {
                let down = looks(&chain.0, None, mode);
                assert!(moves(&down, 0), "{kind:?} moves across a {mode:?} column");
                assert!(
                    down.iter().all(|look| look.offset[1] == 0.0),
                    "{kind:?} never moves along a {mode:?} column"
                );
                assert!(down.iter().all(|look| look.scale == 1.0), "{kind:?}");
            }
        }
    }

    #[test]
    fn a_slide_up_entrance_rises_across_a_vertical_column() {
        use nana_ui_core::WritingModeSpec;
        let plan = RevealPlan {
            at_ms: vec![Some(100), Some(200)],
            intro: Entrance {
                kind: EntranceKind::SlideUp,
                ms: 200,
            },
        };
        let schedule = plan.schedule(Duration::ZERO, 0, false);
        assert!(schedule.intro.rise_px > 0.);
        let across = looks(&[], Some(&schedule), WritingModeSpec::HorizontalTb);
        assert!(moves(&across, 1) && !moves(&across, 0));
        let down = looks(&[], Some(&schedule), WritingModeSpec::VerticalRl);
        assert!(moves(&down, 0));
        assert!(down.iter().all(|look| look.offset[1] == 0.0));
    }
}
