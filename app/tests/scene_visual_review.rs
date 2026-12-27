//! Offscreen GPU visual review harness for refactored Schema 4 scenes, presets,
//! plugin components, custom scene overlays, settings pages, and consent dialogs.
//!
//! When `NANATYPE_SCENE_REVIEW_DIR` is set, writes 2x PNG captures for inspection.

mod common;

use nana_ui::runtime::view::{signal, widget};
use nana_ui::runtime::{OverlayHost, Stack};
use nana_ui_core::PositionSpec;
use nana_ui_devtools::agent::{AgentSession, RuntimeAgentSession};
use nanatype::assets;
use nanatype::i18n::Locale;
use nanatype::media::{decode_cover_shader_texture, extract_dominant_accent};
use nanatype::plugins::{Activation, review};
use nanatype::skin_fonts::{BuiltinFontSet, register_with_nana_ui};
use nanatype::ui::scene::{
    BindingValue, LyricLineItem, LyricsSceneState, MediaSceneState, SceneInput, render_scene,
};
use nanatype::ui::{self, Ui, effects::sweep, settings};
use nanatype_core::{DisplayView, Reveal, SegmentReveal};
use nanatype_lyrics::PlaybackState;
use nanatype_model::{Document, Entrance, EntranceKind, Rgba8, Speaker};
use nanatype_plugins::{CanvasBuffer, DrawCommand};
use nanatype_settings::{CaptureBackground, SceneOverlayConfig};
use nanatype_skin::{PreparedSkin, SkinRegistry, resolve_template};
use nanatype_template::{
    Anchor, AxisAlign, BindingPath, JustifyContent, KitComponent, KitPropValue, NodeLayout,
    PositionMode, RevealBindingMode, SizeSpec, SurfaceRole, TEMPLATE_CAPTIONS, TEMPLATE_CLOCK,
    TEMPLATE_COUNTDOWN, TEMPLATE_COUNTER, TEMPLATE_DIALOGUE, TEMPLATE_GIFT_ALERT,
    TEMPLATE_GOAL_BAR, TEMPLATE_LYRICS, TEMPLATE_NOW_PLAYING, TEMPLATE_SONG_QUEUE,
    TEMPLATE_SUBTITLE_LINE, TEMPLATE_SUPERCHAT_BOARD, TEMPLATE_SUPPORTERS, TEMPLATE_TICKER,
    TEMPLATE_TODO, TEMPLATE_VOTE, TemplateNode, TemplateNodeKind, TemplateSpec, TextAlign,
    TextRole, TextTemplate, ThemeColor,
};
use std::collections::{BTreeMap, HashMap};
use std::io::Cursor;
use std::path::Path;
use std::sync::Arc;

const CAPTURE_ENV: &str = "NANATYPE_SCENE_REVIEW_DIR";
const SCALE: f32 = 2.0;
/// When set, the all-skins test writes `<skin>__<template>.png` here.
const GALLERY_ENV: &str = "NANATYPE_SKIN_GALLERY_DIR";
/// Comma-separated skin id suffixes to restrict the all-skins test to.
const GALLERY_ONLY_ENV: &str = "NANATYPE_SKIN_GALLERY_ONLY";
/// Window size relative to each template's natural size (default 1).
const GALLERY_SCALE_ENV: &str = "NANATYPE_SKIN_GALLERY_SCALE";

fn generate_cover_png(dir: &Path) -> (String, Vec<u8>) {
    let side = 256u32;
    let mut img = image::RgbaImage::new(side, side);
    let cx = (side as f32 - 1.0) * 0.5;
    let cy = (side as f32 - 1.0) * 0.5;
    for y in 0..side {
        for x in 0..side {
            let u = x as f32 / side as f32;
            let v = y as f32 / side as f32;
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            let r = (dx * dx + dy * dy).sqrt() / (side as f32 * 0.5);

            // Warm dusk-to-violet gradient backdrop with stylized sunset orb & vinyl rings
            let mut red = (32.0 + 195.0 * (1.0 - v * 0.72) + 42.0 * u).clamp(0.0, 255.0);
            let mut green = (24.0 + 96.0 * (1.0 - v) + 52.0 * (1.0 - u)).clamp(0.0, 255.0);
            let mut blue = (64.0 + 158.0 * v + 48.0 * (1.0 - u)).clamp(0.0, 255.0);

            // Glowing horizon sun/orb slightly above center
            let sx = (x as f32 - side as f32 * 0.50) / (side as f32 * 0.28);
            let sy = (y as f32 - side as f32 * 0.42) / (side as f32 * 0.28);
            let sr = (sx * sx + sy * sy).sqrt();
            if sr < 1.0 {
                let glow = (1.0 - sr).powf(0.6);
                red = (red * (1.0 - glow) + 255.0 * glow).min(255.0);
                green =
                    (green * (1.0 - glow) + (176.0 + 60.0 * (1.0 - sy.max(0.0))) * glow).min(255.0);
                blue = (blue * (1.0 - glow) + 128.0 * glow).min(255.0);
            }

            // Geometric horizon silhouette bars at bottom third
            if v > 0.62 && (((u * 12.0 + v * 4.0).sin() > 0.35) || v > 0.76) {
                red *= 0.28;
                green *= 0.26;
                blue *= 0.42;
            }

            // Crisp ring accent
            if (r - 0.82).abs() < 0.012 {
                red = (red + 70.0).min(255.0);
                green = (green + 70.0).min(255.0);
                blue = (blue + 90.0).min(255.0);
            }

            img.put_pixel(x, y, image::Rgba([red as u8, green as u8, blue as u8, 255]));
        }
    }

    let path = dir.join("cover.png");
    let mut bytes = Vec::new();
    img.write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
        .unwrap();
    std::fs::write(&path, &bytes).unwrap();
    let url = nanatype::media::url(&path, None).expect("mirrored cover URL under media base");
    (url, bytes)
}

fn ensure_builtin_fonts() {
    static BUILTIN_FONTS: std::sync::OnceLock<
        std::sync::Mutex<BuiltinFontSet<nana_ui::HostFontScope>>,
    > = std::sync::OnceLock::new();
    let _ = BUILTIN_FONTS.get_or_init(|| {
        let registry = common::registry();
        let mut wanted = Vec::new();
        for entry in registry.entries() {
            let loaded = registry.load(&entry.id).unwrap();
            let skin = &loaded.skin;
            for spec in [&skin.fonts.body, &skin.fonts.name, &skin.fonts.accent]
                .into_iter()
                .chain(skin.fonts.latin.as_ref())
            {
                if let Some(file) = &spec.file
                    && nanatype_skin::is_builtin_font(file)
                {
                    wanted.push(file.clone());
                }
            }
        }
        let mut set = BuiltinFontSet::default();
        let errs = set.sync(
            wanted.iter().map(String::as_str),
            nanatype_skin::builtin_font,
            register_with_nana_ui,
        );
        assert!(errs.is_empty(), "builtin font errors: {errs:?}");
        std::sync::Mutex::new(set)
    });
}

/// The skin with its fonts resolved to registered families, as the app draws it.
fn with_app_fonts(skin: &PreparedSkin) -> PreparedSkin {
    let family = |spec: &nanatype_skin::FontSpec| {
        nanatype_skin::font_family(nanatype_skin::builtin_font(spec.file.as_deref()?)?)
    };
    let fonts = &skin.fonts;
    let families = [&fonts.body, &fonts.name, &fonts.accent].map(family);
    nanatype::skin_theme::prepare(skin, &Default::default(), &families, Locale::ZhCn.tag())
}

fn realistic_media(cover_url: String, cover_bytes: &[u8]) -> MediaSceneState {
    MediaSceneState {
        has_track: true,
        title: "夜に駆ける (Into The Night)".to_owned(),
        artist: "YOASOBI".to_owned(),
        album: "THE BOOK".to_owned(),
        app_name: "Spotify".to_owned(),
        status: PlaybackState::Playing,
        playing: true,
        paused: false,
        position_ms: 108_000,
        duration_ms: 261_000,
        progress: 108_000.0 / 261_000.0,
        has_cover: true,
        cover_url: Some(cover_url),
        cover_hash: Some("review-cover-v1".to_owned()),
        cover_accent: extract_dominant_accent(cover_bytes),
        cover_texture: decode_cover_shader_texture(cover_bytes, 256),
        track_changed_ms: 1_000,
    }
}

fn realistic_lyrics() -> LyricsSceneState {
    LyricsSceneState {
        has_lyrics: true,
        has_synced: true,
        has_secondary: true,
        is_interlude: false,
        current: "騒がしい日々に笑えない君に".to_owned(),
        secondary: "对着在喧嚣日常中无法展露笑容的你".to_owned(),
        next: "思い付く限り眩しい明日を".to_owned(),
        lines: Arc::new(vec![
            LyricLineItem {
                text: "沈むように溶けてゆくように".to_owned(),
                secondary: "宛如沉没般 宛如融化般".to_owned(),
                active: false,
                past: true,
                index: 0,
            },
            LyricLineItem {
                text: "二人だけの空が広がる夜に".to_owned(),
                secondary: "在只属于两人的夜空展开之时".to_owned(),
                active: false,
                past: true,
                index: 1,
            },
            LyricLineItem {
                text: "騒がしい日々に笑えない君に".to_owned(),
                secondary: "对着在喧嚣日常中无法展露笑容的你".to_owned(),
                active: true,
                past: false,
                index: 2,
            },
            LyricLineItem {
                text: "思い付く限り眩しい明日を".to_owned(),
                secondary: "献上能想到的最耀眼的明天".to_owned(),
                active: false,
                past: false,
                index: 3,
            },
            LyricLineItem {
                text: "明けない夜に落ちてゆく前に".to_owned(),
                secondary: "在坠入漫漫长夜之前".to_owned(),
                active: false,
                past: false,
                index: 4,
            },
        ]),
    }
}

fn template_bounds(spec: &TemplateSpec) -> (u32, u32) {
    let pad = spec.overscan * 2.0;
    (
        (spec.default_size[0] + pad).ceil().max(1.0) as u32,
        (spec.default_size[1] + pad).ceil().max(1.0) as u32,
    )
}

fn capture_frame(
    session: &mut RuntimeAgentSession,
    ui: Ui,
    now: u64,
    elapsed: u64,
    name: &str,
    clear: [f32; 4],
) {
    session.set_gpu_renderers(sweep::renderers());
    session.set_clear(Some(clear));
    common::settle_shaders(|| {
        session.flush().unwrap();
        let _ = common::frame(session, ui, now, elapsed, name, CAPTURE_ENV);
    });
    common::settle(session);
    let last = common::frame(session, ui, now, elapsed, name, CAPTURE_ENV);
    let unique_colors = last
        .as_chunks::<4>()
        .0
        .iter()
        .step_by(97)
        .map(|px| [px[0], px[1], px[2]])
        .collect::<std::collections::HashSet<_>>();
    assert!(
        unique_colors.len() > 4,
        "{name}: captured frame appears blank/uniform"
    );
}

fn run_capture(name: &str, f: impl FnOnce()) {
    f();
    println!("[OK] captured {name}");
}

fn setup_lyrics_ui(
    skin: Arc<PreparedSkin>,
    urls: HashMap<String, String>,
    media: MediaSceneState,
    lyrics: LyricsSceneState,
    tmpl_id: &str,
    preset: &str,
    single_line: bool,
) -> (Ui, u32, u32) {
    let mut s = common::compact_settings();
    s.overlays.lyrics.template = Some(tmpl_id.to_owned());
    let resolved =
        resolve_template(tmpl_id, &skin, None).expect("resolved lyrics/now_playing template");
    let (w, h) = template_bounds(resolved.spec);
    if resolved.spec.params.contains_key("mode") {
        s.overlays.lyrics.template_params.insert(
            "mode".to_owned(),
            nanatype_model::ParamValue::Text(if single_line { "single" } else { "scroll" }.into()),
        );
    }
    if let Some(preset) = resolved.spec.presets.get(preset) {
        s.overlays
            .lyrics
            .template_params
            .extend(preset.values.clone());
    }

    let ui = Ui::new(Arc::new(s), skin.clone(), Locale::ZhCn);
    ui.display.asset_urls.set(Arc::new(urls.clone()));
    ui.lyrics.skin.set(skin);
    ui.lyrics.urls.set(Arc::new(urls));
    ui.lyrics.size.set([w as f32, h as f32]);
    ui.scene.media_scene.set(Arc::new(media));
    ui.scene.lyrics_scene.set(Arc::new(lyrics));
    (ui, w, h)
}

#[test]
fn render_all_scenes_for_visual_review() {
    let _turn = common::render_turn();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../target/scene-visual-review")
        .join(std::process::id().to_string());
    let _ = nanatype::media::init(&root.join("data"));
    let art_dir = root.join("art");
    std::fs::create_dir_all(&art_dir).unwrap();
    let (cover_url, cover_bytes) = generate_cover_png(&art_dir);

    let registry = common::registry();
    let halo_loaded = registry.load("nanatype.halo").unwrap();
    let night_loaded = registry.load("nanatype.night").unwrap();
    let parchment_loaded = registry.load("nanatype.parchment").unwrap();

    let halo_urls = assets::skin_image_urls(&*halo_loaded.files, halo_loaded.files.list());
    let night_urls = assets::skin_image_urls(&*night_loaded.files, night_loaded.files.list());
    let parchment_urls =
        assets::skin_image_urls(&*parchment_loaded.files, parchment_loaded.files.list());

    ensure_builtin_fonts();

    let avatar_url = cover_url.clone();
    let media = realistic_media(cover_url, &cover_bytes);
    let lyrics = realistic_lyrics();

    let studio_dark = [0.11, 0.13, 0.17, 1.0];
    let studio_mid = [0.20, 0.22, 0.28, 1.0];

    // 1. Halo NowPlaying: card, compact, vinyl
    for (fname, preset) in [
        ("01_now_playing_halo_card", "card"),
        ("02_now_playing_halo_compact", "compact"),
        ("03_now_playing_halo_vinyl", "vinyl"),
    ] {
        let (ui, w, h) = setup_lyrics_ui(
            halo_loaded.skin.clone(),
            halo_urls.clone(),
            media.clone(),
            lyrics.clone(),
            TEMPLATE_NOW_PLAYING,
            preset,
            false,
        );
        let mut session =
            common::session()
                .scale(SCALE)
                .locale(Locale::ZhCn)
                .mount(w, h, move || nanatype::ui::scene::lyrics_window(ui));
        capture_frame(&mut session, ui, 2_000, 2_000, fname, studio_dark);
    }

    // 2. Night NowPlaying: card, vinyl
    for (fname, preset) in [
        ("04_now_playing_night_card", "card"),
        ("05_now_playing_night_vinyl", "vinyl"),
    ] {
        let (ui, w, h) = setup_lyrics_ui(
            night_loaded.skin.clone(),
            night_urls.clone(),
            media.clone(),
            lyrics.clone(),
            TEMPLATE_NOW_PLAYING,
            preset,
            false,
        );
        let mut session =
            common::session()
                .scale(SCALE)
                .locale(Locale::ZhCn)
                .mount(w, h, move || nanatype::ui::scene::lyrics_window(ui));
        capture_frame(&mut session, ui, 2_000, 2_000, fname, studio_mid);
    }

    // 3. Parchment NowPlaying: card
    {
        let (ui, w, h) = setup_lyrics_ui(
            parchment_loaded.skin.clone(),
            parchment_urls.clone(),
            media.clone(),
            lyrics.clone(),
            TEMPLATE_NOW_PLAYING,
            "card",
            false,
        );
        let mut session =
            common::session()
                .scale(SCALE)
                .locale(Locale::ZhCn)
                .mount(w, h, move || nanatype::ui::scene::lyrics_window(ui));
        capture_frame(
            &mut session,
            ui,
            2_000,
            2_000,
            "06_now_playing_parchment_card",
            studio_dark,
        );
    }

    // 4. Lyrics list mode (halo + night) & single-line mode (parchment)
    run_capture("07_lyrics_list_halo", || {
        let (ui, w, h) = setup_lyrics_ui(
            halo_loaded.skin.clone(),
            halo_urls.clone(),
            media.clone(),
            lyrics.clone(),
            TEMPLATE_LYRICS,
            "card",
            false,
        );
        let mut session =
            common::session()
                .scale(SCALE)
                .locale(Locale::ZhCn)
                .mount(w, h, move || nanatype::ui::scene::lyrics_window(ui));
        capture_frame(
            &mut session,
            ui,
            2_000,
            2_000,
            "07_lyrics_list_halo",
            studio_dark,
        );
    });
    run_capture("08_lyrics_list_night", || {
        let (ui, w, h) = setup_lyrics_ui(
            night_loaded.skin.clone(),
            night_urls.clone(),
            media.clone(),
            lyrics.clone(),
            TEMPLATE_LYRICS,
            "card",
            false,
        );
        let mut session =
            common::session()
                .scale(SCALE)
                .locale(Locale::ZhCn)
                .mount(w, h, move || nanatype::ui::scene::lyrics_window(ui));
        capture_frame(
            &mut session,
            ui,
            2_000,
            2_000,
            "08_lyrics_list_night",
            studio_mid,
        );
    });
    run_capture("09_lyrics_single_parchment", || {
        let (ui, w, h) = setup_lyrics_ui(
            parchment_loaded.skin.clone(),
            parchment_urls.clone(),
            media.clone(),
            lyrics.clone(),
            TEMPLATE_LYRICS,
            "card",
            true,
        );
        let mut session =
            common::session()
                .scale(SCALE)
                .locale(Locale::ZhCn)
                .mount(w, h, move || nanatype::ui::scene::lyrics_window(ui));
        capture_frame(
            &mut session,
            ui,
            2_000,
            2_000,
            "09_lyrics_single_parchment",
            studio_dark,
        );
    });

    // 5. Plugin Component + Speaker + Anchor + Vector Canvas Scene
    run_capture("10_plugin_and_speaker_scene", || {
        let ui = Ui::new(
            Arc::new(common::compact_settings()),
            night_loaded.skin.clone(),
            Locale::ZhCn,
        );
        ui.display.asset_urls.set(Arc::new(night_urls.clone()));
        ui.scene.media_scene.set(Arc::new(media.clone()));
        ui.display.display.update(|d| {
            let d = Arc::make_mut(d);
            d.revision += 1;
            d.empty = false;
            d.doc = Arc::new(Document::plain("这首副歌的鼓点太棒了，大家一起打 Call！"));
            d.reveal.shown = 22;
            d.speaker = Speaker {
                name: "Kagura · Co-Host".to_owned(),
                color: Some(Rgba8::rgb(120, 210, 255)),
                avatar: None,
                portrait: None,
            };
        });
        ui.set_plugin_state("studio.eq", "peak", BindingValue::Number(0.72));
        ui.set_plugin_canvas(
            "studio.eq",
            CanvasBuffer {
                id: "eq-bars".to_owned(),
                width: 396.0,
                height: 34.0,
                commands: vec![
                    DrawCommand::RoundRect {
                        rect: [0.0, 14.0, 24.0, 18.0],
                        radius: 4.0,
                        color: [110, 215, 255, 255],
                    },
                    DrawCommand::RoundRect {
                        rect: [32.0, 6.0, 24.0, 26.0],
                        radius: 4.0,
                        color: [140, 230, 255, 255],
                    },
                    DrawCommand::RoundRect {
                        rect: [64.0, 10.0, 24.0, 22.0],
                        radius: 4.0,
                        color: [175, 165, 255, 255],
                    },
                    DrawCommand::RoundRect {
                        rect: [96.0, 3.0, 24.0, 29.0],
                        radius: 4.0,
                        color: [255, 140, 210, 255],
                    },
                    DrawCommand::RoundRect {
                        rect: [128.0, 11.0, 24.0, 21.0],
                        radius: 4.0,
                        color: [255, 185, 130, 255],
                    },
                    DrawCommand::RoundRect {
                        rect: [198.0, 8.0, 18.0, 18.0],
                        radius: 9.0,
                        color: [110, 240, 190, 255],
                    },
                    DrawCommand::Polyline {
                        points: vec![
                            [240.0, 24.0],
                            [268.0, 8.0],
                            [296.0, 22.0],
                            [330.0, 5.0],
                            [364.0, 19.0],
                            [392.0, 12.0],
                        ],
                        color: [120, 220, 255, 255],
                        closed: false,
                        width: 2.5,
                    },
                ],
            },
        );
        let eq_widget = TemplateSpec {
            default_size: [420.0, 110.0],
            root: TemplateNode {
                id: Some("eq-root".to_owned()),
                when: None,
                layout: NodeLayout::default(),
                kind: TemplateNodeKind::Column {
                    gap: 8.0,
                    align: AxisAlign::Start,
                    justify: JustifyContent::Start,
                    children: vec![
                        TemplateNode {
                            id: Some("eq-head".to_owned()),
                            when: None,
                            layout: NodeLayout::default(),
                            kind: TemplateNodeKind::Row {
                                gap: 8.0,
                                align: AxisAlign::Center,
                                justify: JustifyContent::Start,
                                wrap: false,
                                children: vec![
                                    TemplateNode {
                                        id: Some("eq-title".to_owned()),
                                        when: None,
                                        layout: NodeLayout::default(),
                                        kind: TemplateNodeKind::Text {
                                            text: TextTemplate::from(
                                                "LIVE ANALYZER · {media.app_name}",
                                            ),
                                            role: TextRole::Heading,
                                            color: None,
                                            size: None,
                                            align: None,
                                            max_lines: None,
                                            ellipsis: false,
                                            light: false,
                                        },
                                    },
                                    TemplateNode {
                                        id: Some("eq-bpm-pill".to_owned()),
                                        when: None,
                                        layout: NodeLayout::default(),
                                        kind: TemplateNodeKind::KitComponent {
                                            component: KitComponent::NanaBadge,
                                            variant: None,
                                            density: None,
                                            props: BTreeMap::from([(
                                                "text".to_owned(),
                                                KitPropValue::Text(TextTemplate::from("128 BPM")),
                                            )]),
                                            slots: BTreeMap::new(),
                                            actions: BTreeMap::new(),
                                        },
                                    },
                                ],
                            },
                        },
                        TemplateNode {
                            id: Some("eq-peak".to_owned()),
                            when: None,
                            layout: NodeLayout {
                                width: Some(SizeSpec::Px(396.0)),
                                height: Some(SizeSpec::Px(8.0)),
                                ..NodeLayout::default()
                            },
                            kind: TemplateNodeKind::KitComponent {
                                component: KitComponent::NanaProgress,
                                variant: None,
                                density: None,
                                props: BTreeMap::from([(
                                    "value".to_owned(),
                                    KitPropValue::Number(0.72),
                                )]),
                                slots: BTreeMap::new(),
                                actions: BTreeMap::new(),
                            },
                        },
                        TemplateNode {
                            id: Some("eq-bars".to_owned()),
                            when: None,
                            layout: NodeLayout {
                                width: Some(SizeSpec::Px(396.0)),
                                height: Some(SizeSpec::Px(34.0)),
                                ..NodeLayout::default()
                            },
                            kind: TemplateNodeKind::KitComponent {
                                component: KitComponent::NanaCanvas,
                                variant: None,
                                density: None,
                                props: BTreeMap::new(),
                                slots: BTreeMap::new(),
                                actions: BTreeMap::new(),
                            },
                        },
                    ],
                },
            },
            ..TemplateSpec::default()
        };
        let eq_root = eq_widget.root.clone();
        ui.scene.external_templates.set(Arc::new(BTreeMap::from([(
            "studio.eq/eq_widget".to_owned(),
            eq_widget,
        )])));

        let template = Arc::new(TemplateSpec {
            default_size: [460.0, 256.0],
            root: TemplateNode {
                id: Some("root".to_owned()),
                when: None,
                layout: NodeLayout {
                    width: Some(SizeSpec::Fill),
                    height: Some(SizeSpec::Fill),
                    padding: nanatype_template::Edges::all(16.0).into(),
                    ..NodeLayout::default()
                },
                kind: TemplateNodeKind::Box {
                    surface: SurfaceRole::Primary,
                    children: vec![
                        TemplateNode {
                            id: None,
                            when: None,
                            layout: NodeLayout {
                                width: Some(SizeSpec::Fill),
                                height: Some(SizeSpec::Fill),
                                ..NodeLayout::default()
                            },
                            kind: TemplateNodeKind::Column {
                                gap: 10.0,
                                align: AxisAlign::Stretch,
                                justify: JustifyContent::Start,
                                children: vec![
                                    TemplateNode {
                                        id: None,
                                        when: None,
                                        layout: NodeLayout {
                                            width: Some(SizeSpec::Fill),
                                            height: Some(SizeSpec::Auto),
                                            padding: nanatype_template::Edges::vh(12.0, 8.0).into(),
                                            ..NodeLayout::default()
                                        },
                                        kind: TemplateNodeKind::Box {
                                            surface: SurfaceRole::Panel,
                                            children: vec![TemplateNode {
                                                id: None,
                                                when: None,
                                                layout: NodeLayout {
                                                    width: Some(SizeSpec::Fill),
                                                    ..NodeLayout::default()
                                                },
                                                kind: TemplateNodeKind::Column {
                                                    gap: 2.0,
                                                    align: AxisAlign::Start,
                                                    justify: JustifyContent::Start,
                                                    children: vec![
                                                        TemplateNode {
                                                            id: None,
                                                            when: None,
                                                            layout: NodeLayout::default(),
                                                            kind: TemplateNodeKind::Text {
                                                                text: TextTemplate::from(
                                                                    "{dialogue.speaker.name}",
                                                                ),
                                                                role: TextRole::Heading,
                                                                color: Some(ThemeColor::Accent),
                                                                size: Some(14.0),
                                                                align: Some(TextAlign::Start),
                                                                max_lines: Some(1),
                                                                ellipsis: true,
                                                                light: false,
                                                            },
                                                        },
                                                        TemplateNode {
                                                            id: None,
                                                            when: None,
                                                            layout: NodeLayout::default(),
                                                            kind: TemplateNodeKind::Text {
                                                                text: TextTemplate::from(
                                                                    "{dialogue.text}",
                                                                ),
                                                                role: TextRole::Body,
                                                                color: Some(ThemeColor::Text),
                                                                size: Some(13.0),
                                                                align: Some(TextAlign::Start),
                                                                max_lines: Some(1),
                                                                ellipsis: true,
                                                                light: false,
                                                            },
                                                        },
                                                    ],
                                                },
                                            }],
                                        },
                                    },
                                    eq_root,
                                    TemplateNode {
                                        id: None,
                                        when: None,
                                        layout: NodeLayout {
                                            width: Some(SizeSpec::Fill),
                                            height: Some(SizeSpec::Px(6.0)),
                                            ..NodeLayout::default()
                                        },
                                        kind: TemplateNodeKind::KitComponent {
                                            component: KitComponent::NanaProgress,
                                            variant: None,
                                            density: None,
                                            props: BTreeMap::from([(
                                                "value".to_owned(),
                                                KitPropValue::Bind(
                                                    BindingPath::parse("state.peak").unwrap(),
                                                ),
                                            )]),
                                            slots: BTreeMap::new(),
                                            actions: BTreeMap::new(),
                                        },
                                    },
                                ],
                            },
                        },
                        TemplateNode {
                            id: Some("live-badge".to_owned()),
                            when: None,
                            layout: NodeLayout {
                                position: PositionMode::Absolute,
                                anchor: Some(Anchor::BottomRight),
                                offset: Some([-12.0, -12.0]),
                                z_index: 5,
                                ..NodeLayout::default()
                            },
                            kind: TemplateNodeKind::KitComponent {
                                component: KitComponent::NanaBadge,
                                variant: None,
                                density: None,
                                props: BTreeMap::from([(
                                    "text".to_owned(),
                                    KitPropValue::Text(TextTemplate::from("PLUGIN + SPEAKER")),
                                )]),
                                slots: BTreeMap::new(),
                                actions: BTreeMap::new(),
                            },
                        },
                    ],
                },
            },
            ..TemplateSpec::default()
        });

        let size_sig = signal([460.0, 256.0]);
        let scene_skin = night_loaded.skin.clone();
        let scene_urls = Arc::new(night_urls.clone());
        let mut session =
            common::session()
                .scale(SCALE)
                .locale(Locale::ZhCn)
                .mount(460, 256, move || {
                    render_scene(SceneInput {
                        stage: *ui,
                        skin: scene_skin,
                        template,
                        params: Arc::new(BTreeMap::new()),
                        urls: scene_urls,
                        media: ui.scene.media_scene,
                        lyrics: ui.scene.lyrics_scene,
                        display: ui.display.display,
                        history: ui.history.rows,
                        size: size_sig,
                        single_line: signal(false),
                        is_vertical: signal(false),
                        dialogue_source: nanatype::ui::dialogue::Source::Display,
                        script_package: Some("studio.eq".to_owned()),
                        force_universal: false,
                    })
                });
        capture_frame(
            &mut session,
            ui,
            2_000,
            2_000,
            "10_plugin_and_speaker_scene",
            studio_mid,
        );
        let dump = session.accessibility_dump();
        assert!(
            dump.iter()
                .any(|n| n.label.as_deref() == Some("Kagura · Co-Host")),
            "dialogue.speaker.name missing from accessibility tree"
        );
        if let Some(pill) = dump.iter().find(|n| {
            n.agent_path
                .as_deref()
                .is_some_and(|p| p.ends_with("eq-bpm-pill"))
        }) {
            assert!(
                pill.bounds.x + pill.bounds.width <= 444.0,
                "eq-bpm-pill overflowed card edge: {:?}",
                pill.bounds
            );
        }
    });

    // 6a. Custom Overlay Window with Chroma Key background + skin override
    run_capture("11a_custom_overlay_chroma", || {
        let mut s = common::compact_settings();
        let mut overlay_cfg = SceneOverlayConfig {
            id: "np-studio".to_owned(),
            label: "OBS NowPlaying".to_owned(),
            overlay: nanatype_settings::OverlaySettings {
                template: Some(TEMPLATE_NOW_PLAYING.to_owned()),
                ..Default::default()
            },
        };
        overlay_cfg.overlay.visible = true;
        overlay_cfg.overlay.background = CaptureBackground::Chroma {
            color: Rgba8::rgb(0, 177, 64),
        };
        s.overlays.custom.push(overlay_cfg);
        let ui = Ui::new(Arc::new(s), halo_loaded.skin.clone(), Locale::ZhCn);
        ui.scene.overlay_skins.set(Arc::new(HashMap::from([(
            nanatype::windows::OverlayId::Custom("np-studio".to_owned()),
            (night_loaded.skin.clone(), Arc::new(night_urls.clone())),
        )])));
        ui.scene.media_scene.set(Arc::new(media));
        ui.scene.lyrics_scene.set(Arc::new(lyrics));
        let resolved = resolve_template(TEMPLATE_NOW_PLAYING, &night_loaded.skin, None).unwrap();
        let (w, h) = template_bounds(resolved.spec);
        let mut session =
            common::session()
                .scale(SCALE)
                .locale(Locale::ZhCn)
                .mount(w, h, move || {
                    nanatype::ui::scene::custom_overlay_window(ui, "np-studio".to_owned())
                });
        capture_frame(
            &mut session,
            ui,
            2_000,
            2_000,
            "11a_custom_overlay_chroma",
            [0.0, 0.0, 0.0, 1.0],
        );
    });

    // 6c. Built-in Super Chat board on live chat data, in two skins.
    for (name, skin, urls) in [
        (
            "11c_superchat_board_night",
            night_loaded.skin.clone(),
            night_urls.clone(),
        ),
        (
            "11d_superchat_board_halo",
            halo_loaded.skin.clone(),
            halo_urls.clone(),
        ),
    ] {
        run_capture(name, || {
            use nanatype::domain::live::{
                ChatItemKind, ChatSceneItem, ChatSceneState, ClockSceneState, superchat_tier,
            };
            let mut s = common::compact_settings();
            let mut overlay_cfg = SceneOverlayConfig {
                id: "sc".to_owned(),
                label: "SC".to_owned(),
                overlay: nanatype_settings::OverlaySettings {
                    template: Some(TEMPLATE_SUPERCHAT_BOARD.to_owned()),
                    ..Default::default()
                },
            };
            overlay_cfg.overlay.visible = true;
            s.overlays.custom.push(overlay_cfg);
            let ui = Ui::new(Arc::new(s), skin.clone(), Locale::ZhCn);
            ui.scene.overlay_skins.set(Arc::new(HashMap::from([(
                nanatype::windows::OverlayId::Custom("sc".to_owned()),
                (skin.clone(), Arc::new(urls.clone())),
            )])));
            let now = 1_796_907_909_000_u64;
            let sc = |seq: u64, user: &str, price: u64, text: &str, age_ms: u64| {
                let (tier, pin) = superchat_tier(price);
                ChatSceneItem {
                    seq,
                    id: seq.to_string(),
                    kind: ChatItemKind::SuperChat,
                    platform: "blivechat",
                    user: user.to_owned(),
                    avatar: None,
                    text: text.to_owned(),
                    amount: format!("¥{price}"),
                    gift: String::new(),
                    num: 1,
                    price: price as f64,
                    tier,
                    guard: 0,
                    at_ms: now - age_ms,
                    expires_ms: Some(now - age_ms + pin),
                    ..ChatSceneItem::default()
                }
            };
            let superchats = vec![
                sc(
                    4,
                    "星野ミナ",
                    1000,
                    "生日快乐！一直陪你直播到最后一刻～",
                    600_000,
                ),
                sc(3, "夜猫子", 100, "今天的歌好好听，能再唱一遍吗", 120_000),
                sc(2, "路过的旅人", 50, "加油！", 30_000),
                sc(1, "momo", 30, "第一次打 SC，主播晚上好", 15_000),
            ];
            let total = superchats.iter().map(|s| s.price).sum::<f64>();
            ui.scene.chat_scene.set(Arc::new(ChatSceneState {
                superchat_count: superchats.len() as u64,
                superchat_total: total,
                last_superchat: superchats.first().cloned(),
                superchats: Arc::new(superchats),
                ..ChatSceneState::default()
            }));
            ui.scene.clock_scene.set(ClockSceneState {
                unix_ms: now,
                session_ms: 0,
                offset_secs: 8 * 3600,
            });
            let resolved = resolve_template(TEMPLATE_SUPERCHAT_BOARD, &skin, None).unwrap();
            let (w, h) = template_bounds(resolved.spec);
            let mut session =
                common::session()
                    .scale(SCALE)
                    .locale(Locale::ZhCn)
                    .mount(w, h, move || {
                        nanatype::ui::scene::custom_overlay_window(ui, "sc".to_owned())
                    });
            capture_frame(&mut session, ui, 2_000, 2_000, name, studio_dark);
            let dump = session.accessibility_dump();
            for label in ["星野ミナ", "¥1000", "今天的歌好好听，能再唱一遍吗", "¥1180"]
            {
                assert!(
                    dump.iter().any(|n| n.label.as_deref() == Some(label)),
                    "{name}: `{label}` missing from the board"
                );
            }
        });
    }

    // 6d. Thank-you alert and goal bar on a live session digest.
    for (name, template, skin, urls, params) in [
        (
            "11e_gift_alert_night",
            TEMPLATE_GIFT_ALERT,
            night_loaded.skin.clone(),
            night_urls.clone(),
            vec![],
        ),
        (
            "11f_gift_alert_halo",
            TEMPLATE_GIFT_ALERT,
            halo_loaded.skin.clone(),
            halo_urls.clone(),
            vec![],
        ),
        (
            "11g_goal_bar_night",
            TEMPLATE_GOAL_BAR,
            night_loaded.skin.clone(),
            night_urls.clone(),
            vec![
                (
                    "title",
                    nanatype_model::ParamValue::Text("新衣装目标".into()),
                ),
                ("goal", nanatype_model::ParamValue::Number(2000.0)),
            ],
        ),
        (
            "11h_goal_bar_halo_members",
            TEMPLATE_GOAL_BAR,
            halo_loaded.skin.clone(),
            halo_urls.clone(),
            vec![
                ("metric", nanatype_model::ParamValue::Text("members".into())),
                ("goal", nanatype_model::ParamValue::Number(10.0)),
            ],
        ),
    ] {
        run_capture(name, || {
            use nanatype::domain::live::{
                ChatItemKind, ChatSceneItem, ChatSceneState, ClockSceneState,
            };
            let mut s = common::compact_settings();
            let mut overlay_cfg = SceneOverlayConfig {
                id: "live".to_owned(),
                label: "live".to_owned(),
                overlay: nanatype_settings::OverlaySettings {
                    template: Some(template.to_owned()),
                    ..Default::default()
                },
            };
            overlay_cfg.overlay.visible = true;
            for (k, v) in params {
                overlay_cfg.overlay.template_params.insert(k.to_owned(), v);
            }
            s.overlays.custom.push(overlay_cfg);
            let ui = Ui::new(Arc::new(s), skin.clone(), Locale::ZhCn);
            ui.scene.overlay_skins.set(Arc::new(HashMap::from([(
                nanatype::windows::OverlayId::Custom("live".to_owned()),
                (skin.clone(), Arc::new(urls.clone())),
            )])));
            let now = 1_796_907_909_000_u64;
            let member = ChatSceneItem {
                seq: 12,
                id: "m".into(),
                kind: ChatItemKind::Member,
                platform: "blivechat",
                user: "星野ミナ".into(),
                avatar: Some(avatar_url.clone()),
                text: String::new(),
                amount: "舰长".into(),
                gift: String::new(),
                num: 1,
                price: 198.0,
                tier: 0,
                guard: 3,
                at_ms: now - 2_000,
                expires_ms: None,
                ..ChatSceneItem::default()
            };
            ui.scene.chat_scene.set(Arc::new(ChatSceneState {
                last_member: Some(member.clone()),
                last_supporter: Some(member),
                superchat_total: 1180.0,
                gift_total: 86.0,
                member_total: 198.0,
                member_count: 7,
                message_count: 3421,
                ..ChatSceneState::default()
            }));
            ui.scene.clock_scene.set(ClockSceneState {
                unix_ms: now,
                session_ms: 0,
                offset_secs: 8 * 3600,
            });
            let resolved = resolve_template(template, &skin, None).unwrap();
            let (w, h) = template_bounds(resolved.spec);
            let mut session =
                common::session()
                    .scale(SCALE)
                    .locale(Locale::ZhCn)
                    .mount(w, h, move || {
                        nanatype::ui::scene::custom_overlay_window(ui, "live".to_owned())
                    });
            capture_frame(&mut session, ui, 2_000, 2_000, name, studio_dark);
            let dump = session.accessibility_dump();
            let expect: &[&str] = match name {
                n if n.starts_with("11e") || n.starts_with("11f") => {
                    &["星野ミナ", "舰长", "THANK YOU!"]
                }
                "11g_goal_bar_night" => &["新衣装目标", "¥1464 / ¥2000"],
                _ => &["GOAL", "7 / 10"],
            };
            for label in expect {
                assert!(
                    dump.iter().any(|n| n.label.as_deref() == Some(*label)),
                    "{name}: `{label}` missing"
                );
            }
        });
    }

    // 6e. Danmaku vote and song request queue.
    let interaction_state = |open: bool| {
        use nanatype::domain::interact::{SongRequest, VoteScene};
        use nanatype::domain::live::ChatSceneState;
        let now = 1_796_907_909_000_u64;
        let song = |seq: u64, song: &str, user: &str| SongRequest {
            seq,
            song: song.to_owned(),
            user: user.to_owned(),
            avatar: None,
            at_ms: now,
            user_key: user.to_owned(),
        };
        ChatSceneState {
            vote: Some(Arc::new(VoteScene {
                title: "今晚吃什么？".to_owned(),
                options: vec!["火锅".to_owned(), "烧烤".to_owned(), "寿司".to_owned()],
                counts: vec![12, 30, 8],
                open,
                ends_ms: open.then_some(now + 83_000),
            })),
            now_song: Some(song(1, "晴天", "夜猫子")),
            songs: Arc::new(vec![
                song(2, "稻香", "momo"),
                song(3, "Lemon", "星野ミナ"),
                song(4, "夜に駆ける", "路过的旅人"),
                song(5, "小幸运", "Mio"),
            ]),
            ..ChatSceneState::default()
        }
    };
    for (name, template, skin, urls, open) in [
        (
            "11i_vote_night_open",
            TEMPLATE_VOTE,
            night_loaded.skin.clone(),
            night_urls.clone(),
            true,
        ),
        (
            "11j_vote_halo_closed",
            TEMPLATE_VOTE,
            halo_loaded.skin.clone(),
            halo_urls.clone(),
            false,
        ),
        (
            "11k_song_queue_night",
            TEMPLATE_SONG_QUEUE,
            night_loaded.skin.clone(),
            night_urls.clone(),
            true,
        ),
        (
            "11l_song_queue_halo",
            TEMPLATE_SONG_QUEUE,
            halo_loaded.skin.clone(),
            halo_urls.clone(),
            true,
        ),
    ] {
        run_capture(name, || {
            use nanatype::domain::live::ClockSceneState;
            let mut s = common::compact_settings();
            let mut overlay_cfg = SceneOverlayConfig {
                id: "live".to_owned(),
                label: "live".to_owned(),
                overlay: nanatype_settings::OverlaySettings {
                    template: Some(template.to_owned()),
                    ..Default::default()
                },
            };
            overlay_cfg.overlay.visible = true;
            s.overlays.custom.push(overlay_cfg);
            let ui = Ui::new(Arc::new(s), skin.clone(), Locale::ZhCn);
            ui.scene.overlay_skins.set(Arc::new(HashMap::from([(
                nanatype::windows::OverlayId::Custom("live".to_owned()),
                (skin.clone(), Arc::new(urls.clone())),
            )])));
            ui.scene.chat_scene.set(Arc::new(interaction_state(open)));
            ui.scene.clock_scene.set(ClockSceneState {
                unix_ms: 1_796_907_909_000,
                session_ms: 0,
                offset_secs: 8 * 3600,
            });
            let resolved = resolve_template(template, &skin, None).unwrap();
            let (w, h) = template_bounds(resolved.spec);
            let mut session =
                common::session()
                    .scale(SCALE)
                    .locale(Locale::ZhCn)
                    .mount(w, h, move || {
                        nanatype::ui::scene::custom_overlay_window(ui, "live".to_owned())
                    });
            capture_frame(&mut session, ui, 2_000, 2_000, name, studio_dark);
            let dump = session.accessibility_dump();
            let expect: &[&str] = match name {
                "11i_vote_night_open" => &[
                    "今晚吃什么？",
                    "2. 烧烤",
                    "30 · 60%",
                    "1:23",
                    "发送序号参与投票",
                ],
                "11j_vote_halo_closed" => &["★ 胜出", "50票"],
                _ => &["正在播放", "晴天", "稻香", "4"],
            };
            for label in expect {
                assert!(
                    dump.iter().any(|n| n.label.as_deref() == Some(*label)),
                    "{name}: `{label}` missing"
                );
            }
        });
    }

    // 6g. Counter, countdown, clock, to-do list, captions and supporters.
    let stream_state = || {
        use nanatype::domain::live::{ChatItemKind, ChatSceneItem, ChatSceneState, KeywordCount};
        use nanatype::domain::stream::{Countdown, StreamState, TodoScene};
        let now = 1_796_907_909_000_u64;
        let todo = |text: &str, done: bool| TodoScene {
            text: text.to_owned(),
            done,
        };
        let sup = |seq: u64, kind: ChatItemKind, user: &str, amount: &str| ChatSceneItem {
            seq,
            kind,
            user: user.to_owned(),
            amount: amount.to_owned(),
            ..ChatSceneItem::default()
        };
        let mut base = interaction_state(true);
        base.keywords = Arc::new(vec![
            KeywordCount {
                word: "草".into(),
                count: 128,
            },
            KeywordCount {
                word: "666".into(),
                count: 64,
            },
            KeywordCount {
                word: "晚安".into(),
                count: 12,
            },
        ]);
        base.supporters = Arc::new(vec![
            sup(1, ChatItemKind::SuperChat, "夜猫子", "¥50"),
            sup(2, ChatItemKind::Gift, "momo", "小花花 ×10"),
            sup(3, ChatItemKind::Member, "星野ミナ", "舰长 ×1月"),
            sup(4, ChatItemKind::Gift, "路过的旅人", "牛哇 ×3"),
        ]);
        base.superchat_total = 50.0;
        base.gift_total = 13.0;
        base.member_total = 138.0;
        base.stream = Arc::new(StreamState {
            counter_label: "死亡次数".into(),
            counter: 23,
            countdown: Countdown {
                label: "休息结束".into(),
                total_ms: 300_000,
                ends_ms: Some(now + 187_000),
                left_ms: 0,
                started: true,
            },
            todos: Arc::new(vec![
                todo("通关第三章", true),
                todo("收集全部星星", false),
                todo("挑战隐藏 Boss", false),
            ]),
            caption: "大家晚上好，今天我们来打第三章".into(),
            caption_partial: false,
            obs_connected: true,
            obs_scene: "游戏".into(),
        });
        ChatSceneState { ..base }
    };
    for (name, template, skin, urls, expect) in [
        (
            "11m_counter_night",
            TEMPLATE_COUNTER,
            night_loaded.skin.clone(),
            night_urls.clone(),
            &["死亡次数", "23", "草", "128"][..],
        ),
        (
            "11n_countdown_halo",
            TEMPLATE_COUNTDOWN,
            halo_loaded.skin.clone(),
            halo_urls.clone(),
            &["休息结束", "3:07"][..],
        ),
        (
            "11o_clock_night",
            TEMPLATE_CLOCK,
            night_loaded.skin.clone(),
            night_urls.clone(),
            &["2026-12-10", "已直播 1:00:00"][..],
        ),
        (
            "11p_todo_halo",
            TEMPLATE_TODO,
            halo_loaded.skin.clone(),
            halo_urls.clone(),
            &["今日目标", "1/3", "收集全部星星"][..],
        ),
        (
            "11q_captions_night",
            TEMPLATE_CAPTIONS,
            night_loaded.skin.clone(),
            night_urls.clone(),
            &["大家晚上好，今天我们来打第三章"][..],
        ),
        (
            "11r_supporters_halo",
            TEMPLATE_SUPPORTERS,
            halo_loaded.skin.clone(),
            halo_urls.clone(),
            &["感谢支持", "¥201", "舰长 ×1月"][..],
        ),
    ] {
        run_capture(name, || {
            use nanatype::domain::live::ClockSceneState;
            let mut s = common::compact_settings();
            let mut overlay_cfg = SceneOverlayConfig {
                id: "live".to_owned(),
                label: "live".to_owned(),
                overlay: nanatype_settings::OverlaySettings {
                    template: Some(template.to_owned()),
                    ..Default::default()
                },
            };
            overlay_cfg.overlay.visible = true;
            s.overlays.custom.push(overlay_cfg);
            let ui = Ui::new(Arc::new(s), skin.clone(), Locale::ZhCn);
            ui.scene.overlay_skins.set(Arc::new(HashMap::from([(
                nanatype::windows::OverlayId::Custom("live".to_owned()),
                (skin.clone(), Arc::new(urls.clone())),
            )])));
            ui.scene.chat_scene.set(Arc::new(stream_state()));
            ui.scene.clock_scene.set(ClockSceneState {
                unix_ms: 1_796_907_909_000,
                session_ms: 3_600_000,
                offset_secs: 8 * 3600,
            });
            let resolved = resolve_template(template, &skin, None).unwrap();
            let (w, h) = template_bounds(resolved.spec);
            let mut session =
                common::session()
                    .scale(SCALE)
                    .locale(Locale::ZhCn)
                    .mount(w, h, move || {
                        nanatype::ui::scene::custom_overlay_window(ui, "live".to_owned())
                    });
            capture_frame(&mut session, ui, 2_000, 2_000, name, studio_dark);
            let dump = session.accessibility_dump();
            for label in expect {
                assert!(
                    dump.iter().any(|n| n.label.as_deref() == Some(*label)),
                    "{name}: `{label}` missing"
                );
            }
        });
    }

    // 6h. A scrolling supporter ticker, and captions whose size the user set
    // through a `{ param = "size" }` field.
    for (name, template, skin, urls, params, now, expect) in [
        (
            "11s_ticker_night",
            TEMPLATE_TICKER,
            night_loaded.skin.clone(),
            night_urls.clone(),
            vec![],
            2_000_u64,
            &["感谢支持", "夜猫子"][..],
        ),
        (
            // Most of a turn on: the line's start follows its end.
            "11u_ticker_seam_night",
            TEMPLATE_TICKER,
            night_loaded.skin.clone(),
            night_urls.clone(),
            vec![],
            13_000,
            &["感谢支持"][..],
        ),
        (
            "11t_captions_size_halo",
            TEMPLATE_CAPTIONS,
            halo_loaded.skin.clone(),
            halo_urls.clone(),
            vec![("size", nanatype_model::ParamValue::Number(48.0))],
            2_000,
            &["大家晚上好，今天我们来打第三章"][..],
        ),
    ] {
        run_capture(name, || {
            use nanatype::domain::live::{ChatItemKind, ChatSceneItem, ClockSceneState};
            let mut s = common::compact_settings();
            let mut overlay_cfg = SceneOverlayConfig {
                id: "live".to_owned(),
                label: "live".to_owned(),
                overlay: nanatype_settings::OverlaySettings {
                    template: Some(template.to_owned()),
                    ..Default::default()
                },
            };
            overlay_cfg.overlay.visible = true;
            for (k, v) in &params {
                overlay_cfg
                    .overlay
                    .template_params
                    .insert((*k).to_owned(), v.clone());
            }
            s.overlays.custom.push(overlay_cfg);
            let ui = Ui::new(Arc::new(s), skin.clone(), Locale::ZhCn);
            ui.scene.overlay_skins.set(Arc::new(HashMap::from([(
                nanatype::windows::OverlayId::Custom("live".to_owned()),
                (skin.clone(), Arc::new(urls.clone())),
            )])));
            let mut state = stream_state();
            let names = [
                "夜猫子",
                "momo",
                "星野ミナ",
                "路过的旅人",
                "Mio",
                "小鱼干",
                "白桃乌龙",
            ];
            state.supporters = Arc::new(
                names
                    .iter()
                    .enumerate()
                    .map(|(i, n)| ChatSceneItem {
                        seq: i as u64 + 1,
                        kind: ChatItemKind::Gift,
                        user: (*n).to_owned(),
                        amount: format!("小花花 ×{}", i + 1),
                        ..ChatSceneItem::default()
                    })
                    .collect(),
            );
            ui.scene.chat_scene.set(Arc::new(state));
            ui.scene.clock_scene.set(ClockSceneState {
                unix_ms: 1_796_907_909_000,
                session_ms: 0,
                offset_secs: 8 * 3600,
            });
            let resolved = resolve_template(template, &skin, None).unwrap();
            let (w, h) = template_bounds(resolved.spec);
            let mut session =
                common::session()
                    .scale(SCALE)
                    .locale(Locale::ZhCn)
                    .mount(w, h, move || {
                        nanatype::ui::scene::custom_overlay_window(ui, "live".to_owned())
                    });
            capture_frame(&mut session, ui, now, now, name, studio_dark);
            let dump = session.accessibility_dump();
            for label in expect {
                assert!(
                    dump.iter().any(|n| n.label.as_deref() == Some(*label)),
                    "{name}: `{label}` missing"
                );
            }
        });
    }

    // 6f. Settings → Danmaku & History → Interaction, with a vote running.
    run_capture("12e_settings_interaction", || {
        let mut s = common::compact_settings();
        s.interaction.vote_title = "今晚吃什么？".to_owned();
        s.interaction.vote_options = "火锅 / 烧烤 / 寿司".to_owned();
        s.interaction.vote_secs = 90;
        s.interaction.songs_enabled = true;
        s.interaction.keywords = "草 / 666 / 晚安".to_owned();
        s.interaction.counter_value = 23;
        s.interaction.countdown_label = "休息结束".to_owned();
        s.interaction.todos = vec![
            nanatype_settings::TodoItem {
                text: "通关第三章".into(),
                done: true,
            },
            nanatype_settings::TodoItem {
                text: "收集全部星星".into(),
                done: false,
            },
        ];
        let ui = Ui::new(Arc::new(s), halo_loaded.skin.clone(), Locale::ZhCn);
        ui.scene.chat_scene.set(Arc::new(stream_state()));
        ui.scene
            .clock_scene
            .set(nanatype::domain::live::ClockSceneState {
                unix_ms: 1_796_907_909_000,
                session_ms: 0,
                offset_secs: 8 * 3600,
            });
        ui.settings_ui
            .route
            .set(settings::SettingsRoute::DanmakuHistory(
                settings::DanmakuHistoryTab::Interaction,
            ));
        let mut session =
            common::session()
                .scale(SCALE)
                .locale(Locale::ZhCn)
                .mount(920, 2900, move || settings::settings_window(ui));
        capture_frame(
            &mut session,
            ui,
            2_000,
            2_000,
            "12e_settings_interaction",
            [0.95, 0.96, 0.98, 1.0],
        );
        let dump = session.accessibility_dump();
        for label in [
            "开始投票",
            "播放下一首",
            "正在播放：晴天 — 夜猫子",
            "1. 稻香 — momo",
            "进行中 · 剩余 03:07",
            "✓ 通关第三章",
            "草 · 128   666 · 64   晚安 · 12",
        ] {
            assert!(
                dump.iter().any(|n| n.label.as_deref() == Some(label)),
                "settings interaction: `{label}` missing"
            );
        }
    });

    // 6g. Settings → Look → Components → a custom scene's page: its template
    // params, and flipping one writes it to that scene's settings.
    run_capture("12f_settings_overlay_params", || {
        let mut s = common::compact_settings();
        let mut cfg = SceneOverlayConfig {
            id: "ticker".to_owned(),
            label: "支持者跑马灯".to_owned(),
            overlay: nanatype_settings::OverlaySettings {
                template: Some(TEMPLATE_TICKER.to_owned()),
                ..Default::default()
            },
        };
        cfg.overlay.visible = true;
        cfg.overlay.template_params.insert(
            "speed".to_owned(),
            nanatype_model::ParamValue::Number(120.0),
        );
        s.overlays.custom.push(cfg);
        let ui = Ui::new(Arc::new(s), halo_loaded.skin.clone(), Locale::ZhCn);
        ui.settings_ui
            .route
            .set(settings::SettingsRoute::LookPlayback(
                settings::LookPlaybackTab::Components,
            ));
        ui.settings_ui
            .component
            .set(Some(nanatype::windows::OverlayId::Custom("ticker".into())));
        let mut session =
            common::session()
                .scale(SCALE)
                .locale(Locale::ZhCn)
                .mount(920, 3400, move || settings::settings_window(ui));
        capture_frame(
            &mut session,
            ui,
            2_000,
            2_000,
            "12f_settings_overlay_params",
            [0.95, 0.96, 0.98, 1.0],
        );
        let dump = session.accessibility_dump();
        for label in ["滚动速度", "向右滚动", "显示头像", "120 px/s"] {
            assert!(
                dump.iter().any(|n| n.label.as_deref() == Some(label)),
                "overlay params: `{label}` missing"
            );
        }
        let switch = common::maybe_keyed(&session, "overlay-param-rightward")
            .or_else(|| {
                dump.iter()
                    .filter(|n| n.role == "switch")
                    .find(|n| {
                        n.agent_path
                            .as_deref()
                            .is_some_and(|p| p.contains("overlay-params-custom.ticker"))
                    })
                    .cloned()
            })
            .expect("a switch in the overlay's params");
        let panel_before = common::maybe_keyed(&session, "overlay-params-custom.ticker")
            .expect("params panel")
            .id;
        let b = switch.bounds;
        session
            .click_xy(b.x + b.width / 2.0, b.y + b.height / 2.0)
            .unwrap();
        session.flush().unwrap();
        // The change waits in the preview; what is saved stays as it was.
        let saved = ui
            .chrome
            .settings
            .with_untracked(|s| s.overlays.custom[0].overlay.template_params.clone());
        assert_eq!(saved.len(), 1, "{saved:?}");
        let params = nanatype::ui::preview::staged(*ui).overlays.custom[0]
            .overlay
            .template_params
            .clone();
        assert_eq!(
            params.get("speed"),
            Some(&nanatype_model::ParamValue::Number(120.0))
        );
        assert_eq!(params.len(), 2, "one switch flipped: {params:?}");
        // The panel stays mounted while its values change.
        assert_eq!(
            common::maybe_keyed(&session, "overlay-params-custom.ticker").map(|n| n.id),
            Some(panel_before)
        );
    });

    // 6b. Schema 4 explicit `[templates."nanatype.dialogue"]` override in display_window
    run_capture("11b_schema4_dialogue_override", || {
        let mut skin = (*night_loaded.skin).clone();
        skin.templates.insert(
            TEMPLATE_DIALOGUE.to_owned(),
            TemplateSpec {
                default_size: [540.0, 152.0],
                root: TemplateNode {
                    id: Some("dlg-root".to_owned()),
                    when: None,
                    layout: NodeLayout {
                        width: Some(SizeSpec::Fill),
                        height: Some(SizeSpec::Fill),
                        padding: nanatype_template::Edges::vh(20.0, 16.0).into(),
                        ..NodeLayout::default()
                    },
                    kind: TemplateNodeKind::Box {
                        surface: SurfaceRole::Primary,
                        children: vec![TemplateNode {
                            id: None,
                            when: None,
                            layout: NodeLayout {
                                width: Some(SizeSpec::Fill),
                                height: Some(SizeSpec::Fill),
                                ..NodeLayout::default()
                            },
                            kind: TemplateNodeKind::Column {
                                gap: 8.0,
                                align: AxisAlign::Start,
                                justify: JustifyContent::Start,
                                children: vec![
                                    TemplateNode {
                                        id: None,
                                        when: None,
                                        layout: NodeLayout::default(),
                                        kind: TemplateNodeKind::KitComponent {
                                            component: KitComponent::NanaBadge,
                                            variant: None,
                                            density: None,
                                            props: BTreeMap::from([(
                                                "text".to_owned(),
                                                KitPropValue::Text(TextTemplate::from(
                                                    "{dialogue.speaker.name}",
                                                )),
                                            )]),
                                            slots: BTreeMap::new(),
                                            actions: BTreeMap::new(),
                                        },
                                    },
                                    TemplateNode {
                                        id: None,
                                        when: None,
                                        layout: NodeLayout {
                                            width: Some(SizeSpec::Fill),
                                            ..NodeLayout::default()
                                        },
                                        kind: TemplateNodeKind::RichText {
                                            bind: BindingPath::parse("dialogue.document").unwrap(),
                                            role: TextRole::Body,
                                            reveal_mode: RevealBindingMode::Dialogue,
                                            vertical_capable: false,
                                            max_lines: Some(3),
                                        },
                                    },
                                ],
                            },
                        }],
                    },
                },
                ..TemplateSpec::default()
            },
        );
        let skin = Arc::new(skin);
        let ui = Ui::new(Arc::new(common::compact_settings()), skin, Locale::ZhCn);
        ui.display.asset_urls.set(Arc::new(night_urls));
        ui.display.size.set([540.0, 152.0]);

        let text = "这里是 Schema 4 声明式对话模板，支持逐字揭示与主题系统设计令牌！";
        let doc = Arc::new(Document::plain(text));
        let units = doc.units().len() as u32;
        let entrance = Entrance {
            kind: EntranceKind::Fade,
            ms: 240,
        };
        let mut view = DisplayView::empty(entrance);
        view.revision = 1;
        view.doc = doc;
        view.speaker = Speaker {
            name: "娜娜 · Nana".to_owned(),
            ..Speaker::default()
        };
        view.reveal = Reveal {
            visible_from: 0,
            shown: 18,
            segment: Some(SegmentReveal {
                origin_ms: 1_000,
                start: 18,
                reveal_ms: (0..units.saturating_sub(18))
                    .map(|i| i * 35)
                    .collect::<Vec<_>>()
                    .into(),
            }),
            unit_times: None,
            hidden_from: units,
        };
        view.empty = false;
        ui.display.display.set(Arc::new(view));

        let mut session =
            common::session()
                .scale(SCALE)
                .locale(Locale::ZhCn)
                .mount(540, 152, move || nanatype::ui::scene::display_window(ui));
        capture_frame(
            &mut session,
            ui,
            1_400,
            1_400,
            "11b_schema4_dialogue_override",
            studio_mid,
        );
    });

    // 7a & 7b. Settings -> Lyrics page (Light & Dark)
    for (fname, dark) in [
        ("12a_settings_lyrics_light", false),
        ("12b_settings_lyrics_dark", true),
    ] {
        run_capture(fname, || {
            let mut s = common::compact_settings();
            s.overlays.lyrics.template = Some(TEMPLATE_NOW_PLAYING.to_owned());
            let ui = Ui::new(Arc::new(s), halo_loaded.skin.clone(), Locale::ZhCn);
            ui.media
                .skins
                .set(Arc::new(ui::skin_rows(&registry, Locale::ZhCn)));
            ui.settings_ui
                .route
                .set(settings::SettingsRoute::Stream(settings::StreamTab::Lyrics));
            let mut session = common::session()
                .themed(dark)
                .scale(SCALE)
                .locale(Locale::ZhCn)
                .mount(920, 960, move || settings::settings_window(ui));
            capture_frame(
                &mut session,
                ui,
                2_000,
                2_000,
                fname,
                if dark {
                    [0.08, 0.09, 0.11, 1.0]
                } else {
                    [0.95, 0.96, 0.98, 1.0]
                },
            );
        });
    }

    // 7c. Settings -> Components page with 2 custom scenes
    run_capture("12c_settings_windows_custom", || {
        let mut s = common::compact_settings();
        let mut c1 = SceneOverlayConfig {
            id: "np-obs".to_owned(),
            label: "主舞台正在播放".to_owned(),
            overlay: nanatype_settings::OverlaySettings {
                template: Some(TEMPLATE_NOW_PLAYING.to_owned()),
                ..Default::default()
            },
        };
        c1.overlay.visible = true;
        c1.overlay.always_on_top = true;
        c1.overlay.skin = Some("nanatype.night".to_owned());
        let mut c2 = SceneOverlayConfig {
            id: "lyric-sub".to_owned(),
            label: "副屏竖排歌词".to_owned(),
            overlay: nanatype_settings::OverlaySettings {
                template: Some(TEMPLATE_LYRICS.to_owned()),
                ..Default::default()
            },
        };
        c2.overlay.visible = false;
        c2.overlay.background = CaptureBackground::Chroma {
            color: Rgba8::rgb(0, 177, 64),
        };
        s.overlays.custom = vec![c1, c2];

        let ui = Ui::new(Arc::new(s), halo_loaded.skin.clone(), Locale::ZhCn);
        ui.media
            .skins
            .set(Arc::new(ui::skin_rows(&registry, Locale::ZhCn)));
        ui.settings_ui
            .route
            .set(settings::SettingsRoute::LookPlayback(
                settings::LookPlaybackTab::Components,
            ));
        let mut session = common::session()
            .themed(true)
            .scale(SCALE)
            .locale(Locale::ZhCn)
            .mount(920, 1520, move || settings::settings_window(ui));
        capture_frame(
            &mut session,
            ui,
            2_000,
            2_000,
            "12c_settings_windows_custom",
            [0.08, 0.09, 0.11, 1.0],
        );
    });

    // 7d. Plugin Activation Consent Dialog disclosing components & bindings
    run_capture("12d_plugin_consent_exports", || {
        let pkg_root = root.join("pkgs");
        let pkg_dir = pkg_root.join("studio.eq");
        std::fs::create_dir_all(pkg_dir.join("templates")).unwrap();
        std::fs::write(
            pkg_dir.join("package.toml"),
            concat!(
                "format = 1\n",
                "schema = 6\n",
                "id = 'studio.eq'\n",
                "version = '1.2.0'\n",
                "capabilities = ['template', 'script']\n",
                "author = 'Studio Nana'\n",
                "created_at = '2026-12-09'\n",
                "licensed_to = 'Streamer Workspace'\n",
                "license = 'MIT'\n",
                "[name]\n",
                "zh-CN = '音频频谱组件扩展'\n",
                "en-US = 'Studio Audio EQ'\n",
                "[script]\n",
                "memory_mb = 8\n",
            ),
        )
        .unwrap();
        std::fs::write(
            pkg_dir.join("templates/eq.vue"),
            concat!(
                "<script setup>\n",
                "const state = reactive({ peak: 0.72, bpm: 128 });\n",
                "defineCommand('reset_peak', () => { state.peak = 0; }, 'Reset Peak');\n",
                "</script>\n",
                "<template><NanaPanel id=\"eq\"><NanaCanvas id=\"eq-bars\" /></NanaPanel></template>\n",
            ),
        )
        .unwrap();

        let pkg_registry = SkinRegistry::new(Some(pkg_root), env!("CARGO_PKG_VERSION"));
        let rev = Arc::new(review(&pkg_registry, "studio.eq").expect("plugin activation review"));
        let ui = Ui::new(
            Arc::new(common::compact_settings()),
            halo_loaded.skin.clone(),
            Locale::ZhCn,
        );
        let mut act = Activation::default();
        let ticket = act.request("studio.eq".to_owned(), ui);
        act.complete(ticket, Ok(rev), ui).unwrap();

        let mut session = common::session()
            .themed(true)
            .scale(SCALE)
            .locale(Locale::ZhCn)
            .mount(680, 740, move || {
                widget(Stack::column(0.0).with_layout(|l| {
                    l.position = PositionSpec::Relative;
                }))
                .css(nana_ui::runtime::view::css! { width: 100%; height: 100%; })
                .children(
                    widget(OverlayHost::new())
                        .css(nana_ui::runtime::view::css! { position: absolute; inset: 0; })
                        .children(ui::plugins::activation_dialog(ui)),
                )
            });
        capture_frame(
            &mut session,
            ui,
            2_000,
            2_000,
            "12d_plugin_consent_exports",
            [0.08, 0.09, 0.11, 1.0],
        );
    });
}

/// Scene state shared by the all-skins render checks.
struct AllSkinsFixture {
    media: MediaSceneState,
    lyrics: LyricsSceneState,
    chat: nanatype::domain::live::ChatSceneState,
    hist_row: Arc<nanatype_core::HistoryRow>,
    now: u64,
}

fn all_skins_fixture(cover_url: &str, cover_bytes: &[u8]) -> AllSkinsFixture {
    use nanatype::domain::interact::{SongRequest, VoteScene};
    use nanatype::domain::live::{
        ChatItemKind, ChatSceneItem, ChatSceneState, KeywordCount, superchat_tier,
    };
    use nanatype::domain::stream::{Countdown, StreamState, TodoScene};
    use nanatype_core::HistoryRow;
    use nanatype_model::{HistoryItem, SourceId, SourceKind};

    let cover_url = cover_url.to_owned();
    let media = realistic_media(cover_url.clone(), cover_bytes);
    let lyrics = realistic_lyrics();
    let now = 1_796_907_909_000_u64;
    let (tier, pin) = superchat_tier(100);
    let sc = ChatSceneItem {
        seq: 1,
        id: "sc-1".to_owned(),
        kind: ChatItemKind::SuperChat,
        platform: "blivechat",
        user: "星野ミナ".to_owned(),
        avatar: Some(cover_url.clone()),
        text: "Schema 4 + Skin Kit v1 Render Check".to_owned(),
        amount: "¥100".to_owned(),
        gift: String::new(),
        num: 1,
        price: 100.0,
        tier,
        guard: 0,
        at_ms: now - 10_000,
        expires_ms: Some(now - 10_000 + pin),
        ..ChatSceneItem::default()
    };
    let gift = ChatSceneItem {
        seq: 2,
        id: "gift-1".to_owned(),
        kind: ChatItemKind::Gift,
        platform: "blivechat",
        user: "月见".to_owned(),
        avatar: Some(cover_url.clone()),
        text: "小心心 ×10".to_owned(),
        amount: "¥52".to_owned(),
        gift: "小心心".to_owned(),
        num: 10,
        price: 52.0,
        tier: 2,
        guard: 0,
        at_ms: now - 2_000,
        expires_ms: Some(now + 120_000),
        ..ChatSceneItem::default()
    };
    let danmaku_msg = ChatSceneItem {
        seq: 3,
        id: "msg-1".to_owned(),
        kind: ChatItemKind::Message,
        platform: "blivechat",
        user: "阿澄".to_owned(),
        avatar: Some(cover_url.clone()),
        text: "今晚的星星很亮".to_owned(),
        amount: String::new(),
        gift: String::new(),
        num: 1,
        price: 0.0,
        tier: 0,
        guard: 0,
        at_ms: now - 2_000,
        expires_ms: None,
        ..ChatSceneItem::default()
    };
    let song = |seq: u64, title: &str, user: &str| SongRequest {
        seq,
        song: title.to_owned(),
        user: user.to_owned(),
        avatar: Some(cover_url.clone()),
        at_ms: now - 1_000,
        user_key: user.to_owned(),
    };
    let chat = ChatSceneState {
        superchat_count: 1,
        superchat_total: 100.0,
        last_superchat: Some(sc.clone()),
        superchats: Arc::new(vec![sc]),
        last_gift: Some(gift.clone()),
        last_member: Some(gift.clone()),
        last_supporter: Some(gift.clone()),
        supporters: Arc::new(vec![gift]),
        gift_count: 1,
        gift_total: 52.0,
        member_count: 3,
        member_total: 138.0,
        message_count: 1,
        messages: Arc::new(vec![danmaku_msg]),
        vote: Some(Arc::new(VoteScene {
            title: "今晚吃什么？".to_owned(),
            options: vec!["火锅".to_owned(), "烧烤".to_owned()],
            counts: vec![12, 30],
            open: true,
            ends_ms: Some(now + 83_000),
        })),
        now_song: Some(song(1, "晴天", "夜猫子")),
        songs: Arc::new(vec![song(2, "稻香", "momo")]),
        keywords: Arc::new(vec![KeywordCount {
            word: "666".into(),
            count: 64,
        }]),
        stream: Arc::new(StreamState {
            counter_label: "计数".into(),
            counter: 7,
            countdown: Countdown {
                label: "倒计时".into(),
                total_ms: 300_000,
                ends_ms: Some(now + 120_000),
                left_ms: 0,
                started: true,
            },
            todos: Arc::new(vec![TodoScene {
                text: "完成验证".into(),
                done: true,
            }]),
            caption: "实时字幕检查".into(),
            caption_partial: false,
            obs_connected: true,
            obs_scene: "主场景".into(),
        }),
    };
    let hist_row = Arc::new(HistoryRow {
        key: 1,
        item: HistoryItem {
            source: SourceId("typewriter".into()),
            kind: SourceKind::Typewriter,
            line: None,
            author: "七七".into(),
            avatar: None,
            doc: Document::plain("今晚一起看星星吧"),
            at: now,
            uid: None,
            reply: None,
            event: None,
        },
        reveal: None,
    });

    AllSkinsFixture {
        media,
        lyrics,
        chat,
        hist_row,
        now,
    }
}

/// Mount `spec` for `skin` at its natural size times `scale`, settle it, and
/// return the frame with the accessibility tree laid out in it.
fn render_skin_template(
    skin: &Arc<PreparedSkin>,
    urls: &Arc<HashMap<String, String>>,
    tmpl_id: &str,
    spec: &TemplateSpec,
    fx: &AllSkinsFixture,
    scale: f32,
) -> (
    (u32, u32),
    Vec<u8>,
    Vec<nana_ui_devtools::agent::AccessibilityDumpNode>,
) {
    render_skin_template_scaled(skin, urls, tmpl_id, spec, fx, scale, scale)
}

fn render_skin_template_scaled(
    skin: &Arc<PreparedSkin>,
    urls: &Arc<HashMap<String, String>>,
    tmpl_id: &str,
    spec: &TemplateSpec,
    fx: &AllSkinsFixture,
    scale_x: f32,
    scale_y: f32,
) -> (
    (u32, u32),
    Vec<u8>,
    Vec<nana_ui_devtools::agent::AccessibilityDumpNode>,
) {
    use nanatype::domain::live::ClockSceneState;
    let AllSkinsFixture {
        media,
        lyrics,
        chat,
        hist_row,
        now,
    } = fx;
    let now = *now;
    let skin = skin.clone();
    let urls = urls.clone();
    let ui = Ui::new(
        Arc::new(common::compact_settings()),
        skin.clone(),
        Locale::ZhCn,
    );
    ui.display.asset_urls.set(urls.clone());
    ui.scene.media_scene.set(Arc::new(media.clone()));
    ui.scene.lyrics_scene.set(Arc::new(lyrics.clone()));
    ui.scene.chat_scene.set(Arc::new(chat.clone()));
    ui.scene.clock_scene.set(ClockSceneState {
        unix_ms: now,
        session_ms: 125_000,
        offset_secs: 8 * 3600,
    });
    ui.display.display.update(|d| {
        let d = Arc::make_mut(d);
        d.revision += 1;
        d.empty = false;
        d.doc = Arc::new(Document::plain("今晚的星星很亮"));
        d.reveal.shown = 7;
        d.speaker = Speaker {
            name: "七七".to_owned(),
            color: Some(Rgba8::rgb(255, 160, 210)),
            avatar: None,
            portrait: None,
        };
    });
    ui.history.rows_raw.set(Arc::new(vec![hist_row.clone()]));
    ui.danmaku.rows_raw.set(Arc::new(vec![hist_row.clone()]));
    ui.set_plugin_canvas(
        "kit.audit",
        CanvasBuffer {
            id: "audit_canvas".into(),
            width: 180.0,
            height: 24.0,
            commands: vec![
                DrawCommand::RoundRect {
                    rect: [0.0, 4.0, 140.0, 16.0],
                    radius: 4.0,
                    color: [80, 170, 240, 255],
                },
                DrawCommand::Circle {
                    center: [160.0, 12.0],
                    radius: 6.0,
                    color: [240, 120, 160, 255],
                },
            ],
        },
    );

    let mut params = BTreeMap::new();
    for (k, p) in &spec.params {
        if let Some(def) = &p.default {
            params.insert(k.clone(), def.clone());
        }
    }
    params
        .entry("title".to_owned())
        .or_insert_with(|| nanatype_model::ParamValue::Text("Audit Preview".into()));
    let (w, h) = if tmpl_id == TEMPLATE_DIALOGUE {
        let d = &skin.dialogue;
        let pad = d.overscan * 2.0;
        (
            (d.region[0] + pad).ceil().max(1.0) as u32,
            (d.region[1] + pad).ceil().max(1.0) as u32,
        )
    } else if matches!(
        tmpl_id,
        nanatype_template::TEMPLATE_HISTORY | nanatype_template::TEMPLATE_DANMAKU
    ) {
        (
            skin.history.width.ceil().max(1.0) as u32,
            skin.history.height.ceil().max(1.0) as u32,
        )
    } else {
        template_bounds(spec)
    };
    let (w, h) = (
        ((w as f32) * scale_x).round().max(1.0) as u32,
        ((h as f32) * scale_y).round().max(1.0) as u32,
    );
    let input = SceneInput {
        stage: *ui,
        skin: skin.clone(),
        template: Arc::new(spec.clone()),
        params: Arc::new(params),
        urls: urls.clone(),
        media: ui.scene.media_scene,
        lyrics: ui.scene.lyrics_scene,
        display: ui.display.display,
        history: ui.history.rows,
        size: signal([w as f32, h as f32]),
        single_line: signal(false),
        is_vertical: signal(false),
        dialogue_source: nanatype::ui::dialogue::Source::Display,
        script_package: Some("kit.audit".into()),
        force_universal: false,
    };
    let mut session = common::session()
        .themed(false)
        .mount(w, h, move || render_scene(input.clone()));
    session.set_gpu_renderers(sweep::renderers());
    session.set_clear(Some([0.0; 4]));
    common::settle_shaders(|| {
        session.flush().unwrap();
        let _ = session.screenshot_rgba().unwrap();
    });
    common::settle(&mut session);
    let (size, rgba) = session.screenshot_rgba().unwrap();
    let nodes = session.accessibility_dump();
    ((size.width, size.height), rgba, nodes)
}

/// Skins that set the line straight on the stream.
const BOXLESS_SKINS: [&str; 3] = ["nanatype.echo_void", "nanatype.sonnet", "nanatype.subtitle"];

#[test]
fn every_builtin_skin_renders_compatible_vue_templates_across_all_kit_components() {
    use nanatype_pkg::SKIN_SCHEMA;
    use nanatype_skin::check_skin_template_compat;
    use nanatype_template::builtin_templates;

    let _turn = common::render_turn();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../target/scene-all-28-skins")
        .join(std::process::id().to_string());
    let _ = nanatype::media::init(&root.join("data"));
    let art_dir = root.join("art");
    std::fs::create_dir_all(&art_dir).unwrap();
    let (cover_url, cover_bytes) = generate_cover_png(&art_dir);

    let registry = common::registry();
    let entries = registry.entries();
    assert_eq!(entries.len(), 28, "expected all 28 built-in skins");

    let builtins = builtin_templates();
    assert_eq!(
        builtins.len(),
        18,
        "expected all 18 built-in .vue templates"
    );

    ensure_builtin_fonts();
    let fx = all_skins_fixture(&cover_url, &cover_bytes);
    let mut rendered_pairs = 0usize;

    let only = std::env::var(GALLERY_ONLY_ENV).ok();
    let gallery_scale = std::env::var(GALLERY_SCALE_ENV)
        .ok()
        .and_then(|v| v.parse::<f32>().ok())
        .filter(|v| *v > 0.0)
        .unwrap_or(1.0);
    for entry in entries {
        if let Some(only) = &only
            && !only.split(',').any(|s| entry.id.ends_with(s.trim()))
        {
            rendered_pairs += 17;
            continue;
        }
        let loaded = registry.load(&entry.id).unwrap();
        let skin = Arc::new(with_app_fonts(&loaded.skin));
        assert_eq!(
            skin.meta.schema, SKIN_SCHEMA,
            "{}: expected schema 6",
            entry.id
        );
        assert!(
            skin.has_explicit_design_system(),
            "{}: missing [design_system]",
            entry.id
        );

        let urls = Arc::new(assets::skin_image_urls(&*loaded.files, loaded.files.list()));

        let mut compatible_count = 0usize;
        for tmpl_id in builtins.keys() {
            let resolved = resolve_template(tmpl_id, &skin, None)
                .unwrap_or_else(|| panic!("{}: failed to resolve {tmpl_id}", entry.id));
            let compat = check_skin_template_compat(&skin, &resolved.spec.used_components);
            if !compat.compatible {
                continue;
            }
            compatible_count += 1;
            rendered_pairs += 1;

            // The text alone would pass for a picture with its box missing.
            let boxed = [TEMPLATE_DIALOGUE, TEMPLATE_SUBTITLE_LINE].contains(&tmpl_id.as_str())
                && !BOXLESS_SKINS.contains(&entry.id.as_str());
            // Artwork decodes off the UI thread and may miss the first picture.
            let deadline = std::time::Instant::now() + common::RENDER_DEADLINE;
            let (size, rgba) = loop {
                let (size, rgba, _) =
                    render_skin_template(&skin, &urls, tmpl_id, resolved.spec, &fx, gallery_scale);
                let pixels = rgba.as_chunks::<4>().0;
                let solid = pixels.iter().filter(|px| px[3] > 100).count();
                if !boxed || solid * 5 > pixels.len() * 2 {
                    break (size, rgba);
                }
                assert!(
                    std::time::Instant::now() < deadline,
                    "{} / {tmpl_id} lost its box: {solid} of {} pixels are painted",
                    entry.id,
                    pixels.len()
                );
                std::thread::sleep(std::time::Duration::from_millis(50));
            };
            if let Ok(dir) = std::env::var(GALLERY_ENV) {
                let dir = std::path::Path::new(&dir);
                std::fs::create_dir_all(dir).unwrap();
                let short = entry.id.trim_start_matches("nanatype.");
                let tshort = tmpl_id.trim_start_matches("nanatype.");
                image::save_buffer(
                    dir.join(format!("{short}__{tshort}.png")),
                    &rgba,
                    size.0,
                    size.1,
                    image::ColorType::Rgba8,
                )
                .unwrap();
            }
            assert!(
                rgba.as_chunks::<4>().0.iter().any(|px| px[3] > 0),
                "{} / {tmpl_id} produced blank RGBA output",
                entry.id
            );
        }
        assert!(
            compatible_count >= 1,
            "{}: must be compatible with at least one built-in template",
            entry.id
        );
    }

    // 24 general skins * 17 templates + adv(4) + echo_void(1) + livechat(14) + subtitle(1)
    assert!(
        rendered_pairs >= 24 * 17 + 4,
        "unexpectedly few compatible skin/template renders: {rendered_pairs}"
    );
}

/// Whether `d` is a watermark meant to sit behind content (faint, below).
fn is_backdrop_decor(d: &nanatype_template::DecorSpec) -> bool {
    d.layer == nanatype_template::DecorLayer::Below && d.opacity < 0.5
}

/// `skin` with its foreground decorations (everything but faint backdrops)
/// painted invisible but kept in place, so layout is unchanged and a pixel
/// diff against the real skin finds exactly what they paint.
fn without_foreground_decor(skin: &PreparedSkin) -> PreparedSkin {
    let mut s = skin.clone();
    let clear = ThemeColor::Rgba(Rgba8::TRANSPARENT);
    let ghost = |d: &mut nanatype_template::DecorSpec| {
        if is_backdrop_decor(d) {
            return;
        }
        d.image = None;
        d.color = Some(clear);
        d.border_color = Some(clear);
        d.text_color = clear;
        d.shape.gradient = None;
        d.shape.shadows.clear();
    };
    let keep = |v: &mut Vec<nanatype_template::DecorSpec>| v.iter_mut().for_each(ghost);
    if s.has_explicit_design_system() {
        let ds = s.design_system_mut();
        for surf in [
            &mut ds.surfaces.primary,
            &mut ds.surfaces.panel,
            &mut ds.surfaces.card,
            &mut ds.surfaces.pill,
            &mut ds.surfaces.track,
            &mut ds.surfaces.fill,
        ] {
            keep(&mut surf.decor);
        }
    }
    let transparent = nana_ui_core::PaintColor::srgb([0.0; 4]);
    s.style.compiled = Arc::new(s.style.compiled.transform_decor_overlays(|spec| {
        if spec.layer == nanatype_style::DecorLayerStyle::Below && spec.opacity.unwrap_or(1.0) < 0.5
        {
            return spec.clone();
        }
        let mut ghost = spec.clone();
        ghost.resource = None;
        ghost.color = Some(transparent);
        ghost.border_color = Some(transparent);
        ghost.text_color = Some(transparent);
        ghost.gradient = None;
        ghost.shadows.clear();
        ghost
    }));
    s
}

/// `skin` without the shader effects of its shared surfaces and components,
/// which animate and are not decor.
fn without_surface_shaders(skin: &PreparedSkin) -> PreparedSkin {
    let mut s = skin.clone();
    if s.has_explicit_design_system() {
        let ds = s.design_system_mut();
        for surf in [
            &mut ds.surfaces.primary,
            &mut ds.surfaces.panel,
            &mut ds.surfaces.card,
            &mut ds.surfaces.pill,
            &mut ds.surfaces.track,
            &mut ds.surfaces.fill,
        ] {
            surf.shader_effects.clear();
        }
    }
    s.style.compiled = Arc::new(s.style.compiled.without_shader_overlays());
    s
}

/// Content that a decoration paints over, per skin, template and window
/// scale: renders each window with and without its foreground decor and
/// counts the differing pixels inside every laid-out leaf node (text,
/// progress bars, pictures). Faint backdrops
/// (below the content, opacity < 0.5) are allowed behind text.
///
/// Windows are checked at 0.8x, 1x and 1.4x their natural size. Content that
/// spills past the frame (OVERFLOW) and overlaps in windows smaller than the
/// template's natural size (CRAMPED) are listed apart from decor overlaps;
/// all of them fail. Fixed compositions declare `fit: "scale"` so they
/// shrink with the window instead.
///
/// `NANATYPE_SKIN_GALLERY_ONLY` limits the skins; `NANATYPE_DECOR_OVERLAP_DIR`
/// writes each offending frame with the overlap marked in red.
#[test]
fn skin_decor_never_paints_over_template_text() {
    use nanatype_skin::check_skin_template_compat;
    use nanatype_template::{TEMPLATE_DANMAKU, TEMPLATE_HISTORY, builtin_templates};

    let _turn = common::render_turn();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../target/scene-decor-overlap")
        .join(std::process::id().to_string());
    let _ = nanatype::media::init(&root.join("data"));
    let art_dir = root.join("art");
    std::fs::create_dir_all(&art_dir).unwrap();
    let (cover_url, cover_bytes) = generate_cover_png(&art_dir);
    let fx = all_skins_fixture(&cover_url, &cover_bytes);
    let out_dir = std::env::var("NANATYPE_DECOR_OVERLAP_DIR").ok();
    let only = std::env::var(GALLERY_ONLY_ENV).ok();

    ensure_builtin_fonts();
    let registry = common::registry();
    let builtins = builtin_templates();
    let mut findings = Vec::new();
    let mut overflows = Vec::new();
    let mut cramped = Vec::new();
    for entry in registry.entries() {
        if let Some(only) = &only
            && !only.split(',').any(|s| entry.id.ends_with(s.trim()))
        {
            continue;
        }
        let loaded = registry.load(&entry.id).unwrap();
        // Animated surface shaders would differ between the two passes.
        let skin = Arc::new(without_surface_shaders(&with_app_fonts(&loaded.skin)));
        let bare = Arc::new(without_foreground_decor(&skin));
        let urls = Arc::new(assets::skin_image_urls(&*loaded.files, loaded.files.list()));
        for tmpl_id in builtins.keys() {
            // The dialogue box (whole or as the single-line bar) owns its
            // decor around the text; it is checked on its own.
            if tmpl_id == TEMPLATE_DIALOGUE || tmpl_id == TEMPLATE_SUBTITLE_LINE {
                continue;
            }
            let resolved = resolve_template(tmpl_id, &skin, None).unwrap();
            if !check_skin_template_compat(&skin, &resolved.spec.used_components).compatible {
                continue;
            }
            let scales: &[(f32, f32)] =
                if matches!(tmpl_id.as_str(), TEMPLATE_HISTORY | TEMPLATE_DANMAKU) {
                    &[(1.0, 1.0)]
                } else if resolved.spec.fit == nanatype_template::TemplateFit::Scale {
                    &[(0.8, 0.8), (1.0, 1.0), (1.4, 1.4), (0.7, 1.0)]
                } else {
                    &[(0.8, 0.8), (1.0, 1.0), (1.4, 1.4)]
                };
            for &(scale_x, scale_y) in scales {
                let scale = scale_x.min(scale_y);
                let scale_label = if (scale_x - scale_y).abs() < f32::EPSILON {
                    format!("x{scale_x}")
                } else {
                    format!("x{scale_x}x{scale_y}")
                };
                let ((w, h), with, nodes) = render_skin_template_scaled(
                    &skin,
                    &urls,
                    tmpl_id,
                    resolved.spec,
                    &fx,
                    scale_x,
                    scale_y,
                );
                let (_, without, _) = render_skin_template_scaled(
                    &bare,
                    &urls,
                    tmpl_id,
                    resolved.spec,
                    &fx,
                    scale_x,
                    scale_y,
                );
                let logical_w = nodes
                    .iter()
                    .filter(|n| n.parent.is_none())
                    .map(|n| n.bounds.width)
                    .fold(0.0_f32, f32::max)
                    .max(1.0);
                let k = w as f32 / logical_w;
                let differs = |x: u32, y: u32| {
                    let i = ((y * w + x) * 4) as usize;
                    (0..4)
                        .map(|c| (i32::from(with[i + c]) - i32::from(without[i + c])).abs())
                        .sum::<i32>()
                        > 40
                };
                let logical_h = h as f32 / k;
                let os = resolved.spec.overscan;
                let mut marked = with.clone();
                let mut hit_any = false;
                for n in &nodes {
                    if n.parent.is_none()
                        || !n.children.is_empty()
                        || n.bounds.width < 2.0
                        || n.role == "generic"
                        // Leaf buttons are icon-only controls with mostly
                        // transparent bounds. Their glyph is placed after the
                        // panel decor by the host; pixels that differ inside
                        // the box are the ornamental background showing
                        // through those transparent pixels, not paint over
                        // the icon. Text buttons expose a child Text node,
                        // which remains checked above.
                        || n.role == "button"
                    {
                        continue;
                    }
                    let label = n
                        .label
                        .as_deref()
                        .filter(|l| !l.trim().is_empty())
                        .unwrap_or(n.role.as_str());
                    let b = &n.bounds;
                    // Layers that fill the window or span it (shader art)
                    // are backdrop; covers and avatars are a fraction of it.
                    if b.width * b.height > 0.4 * logical_w * logical_h
                        || (n.role == "image" && b.width > 0.6 * logical_w)
                    {
                        continue;
                    }
                    // Content the window is too small for spills over the
                    // frame whatever its decor: reported, not counted.
                    if b.x < os - 1.0
                        || b.y < os - 1.0
                        || b.x + b.width > logical_w - os + 1.0
                        || b.y + b.height > logical_h - os + 1.0
                    {
                        overflows.push(format!(
                            "{} {} {scale_label}: \"{label}\"",
                            entry.id.trim_start_matches("nanatype."),
                            tmpl_id.trim_start_matches("nanatype."),
                        ));
                        continue;
                    }
                    // Text boxes carry line-height above and below the glyphs.
                    let pad_y = if n.label.is_some() {
                        b.height * 0.12
                    } else {
                        1.0
                    };
                    let x0 = ((b.x + 1.0) * k).max(0.0) as u32;
                    let y0 = ((b.y + pad_y) * k).max(0.0) as u32;
                    let x1 = (((b.x + b.width - 1.0) * k) as u32).min(w);
                    let y1 = (((b.y + b.height - pad_y) * k) as u32).min(h);
                    let mut count = 0usize;
                    for y in y0..y1 {
                        for x in x0..x1 {
                            if differs(x, y) {
                                count += 1;
                                let i = ((y * w + x) * 4) as usize;
                                marked[i..i + 4].copy_from_slice(&[255, 0, 0, 255]);
                            }
                        }
                    }
                    if count as f32 > 6.0 * k * k {
                        hit_any = true;
                        // Below the natural size, fixed-size content (cover
                        // art, avatars) can outgrow the window; that is the
                        // template's sizing, reported apart from decor.
                        let sink = if scale < 1.0 {
                            &mut cramped
                        } else {
                            &mut findings
                        };
                        sink.push(format!(
                            "{} {} {scale_label}: \"{label}\" covered by {:.0} px",
                            entry.id.trim_start_matches("nanatype."),
                            tmpl_id.trim_start_matches("nanatype."),
                            count as f32 / (k * k),
                        ));
                    }
                }
                if hit_any && let Some(dir) = &out_dir {
                    let dir = std::path::Path::new(dir);
                    std::fs::create_dir_all(dir).unwrap();
                    image::save_buffer(
                        dir.join(format!(
                            "{}__{}__{scale_label}.png",
                            entry.id.trim_start_matches("nanatype."),
                            tmpl_id.trim_start_matches("nanatype.")
                        )),
                        &marked,
                        w,
                        h,
                        image::ColorType::Rgba8,
                    )
                    .unwrap();
                }
            }
        }
    }
    for f in &overflows {
        println!("OVERFLOW {f}");
    }
    for f in &cramped {
        println!("CRAMPED {f}");
    }
    for f in &findings {
        println!("OVERLAP {f}");
    }
    assert!(
        findings.is_empty() && cramped.is_empty() && overflows.is_empty(),
        "{} decor overlaps, {} in shrunk windows, {} content overflows",
        findings.len(),
        cramped.len(),
        overflows.len()
    );
}

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn composite_rgb(fg: Rgba8, bg: [f32; 3]) -> [f32; 3] {
    let a = f32::from(fg.a) / 255.0;
    [
        f32::from(fg.r) * a + bg[0] * (1.0 - a),
        f32::from(fg.g) * a + bg[1] * (1.0 - a),
        f32::from(fg.b) * a + bg[2] * (1.0 - a),
    ]
}

fn rel_luminance(rgb: [f32; 3]) -> f32 {
    let r = srgb_to_linear(rgb[0] / 255.0);
    let g = srgb_to_linear(rgb[1] / 255.0);
    let b = srgb_to_linear(rgb[2] / 255.0);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

fn contrast_ratio(a: [f32; 3], b: [f32; 3]) -> f32 {
    let l1 = rel_luminance(a);
    let l2 = rel_luminance(b);
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
}

/// The fill and label colour the stylesheet gives an unmodified badge.
fn badge_colors(skin: &PreparedSkin) -> (Rgba8, Rgba8) {
    use nanatype_style::{PartId, PartNode, PartTree, StyleResolveEnv};
    let contract = skin
        .part_registry
        .contract_id_by_tag(KitComponent::NanaBadge.css_tag_name())
        .unwrap();
    let part = |name: &str| PartNode::new(PartId::new(contract.clone(), name));
    let mut surface = part("surface");
    surface.push_child(part("label"));
    let mut root = part("root");
    root.push_child(surface);
    let tree = PartTree::new(root);
    let layout = |path: &[usize]| {
        skin.compiled_style()
            .resolve_path(&tree, path, &StyleResolveEnv::default())
            .unwrap()
            .unwrap()
            .layout
    };
    let rgba = |color: Option<nana_ui_core::PaintColor>, fallback: Rgba8| {
        color.map_or(fallback, |color| {
            let [r, g, b, a] = color.to_srgb().map(|v| (v * 255.0).round() as u8);
            Rgba8::rgba(r, g, b, a)
        })
    };
    let ds = skin.effective_design_system();
    (
        rgba(layout(&[0]).paint_colors.background, Rgba8::TRANSPARENT),
        rgba(
            layout(&[0, 0]).paint_colors.color,
            ds.resolve_color(ds.typography.caption.color),
        ),
    )
}

#[test]
fn all_14_kit_components_render_cleanly_across_all_28_skins() {
    use nanatype_template::{Appearance, TEMPLATE_DANMAKU, TEMPLATE_HISTORY, compile_sfc};

    let _turn = common::render_turn();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../target/scene-all-14-kit")
        .join(std::process::id().to_string());
    let _ = nanatype::media::init(&root.join("data"));
    let art_dir = root.join("art");
    std::fs::create_dir_all(&art_dir).unwrap();
    let (cover_url, cover_bytes) = generate_cover_png(&art_dir);
    let fx = all_skins_fixture(&cover_url, &cover_bytes);

    let registry = common::registry();
    ensure_builtin_fonts();
    let entries = registry.entries();
    assert_eq!(entries.len(), 28);
    let mut contrast_errors = Vec::new();
    let mut render_errors = Vec::new();

    for entry in entries {
        let loaded = registry.load(&entry.id).unwrap();
        let skin = Arc::new(without_surface_shaders(&loaded.skin));
        let bare = Arc::new(without_foreground_decor(&skin));
        let urls = Arc::new(assets::skin_image_urls(&*loaded.files, loaded.files.list()));
        let ds = skin.effective_design_system();

        let obs_bg = match ds.palette.appearance {
            Appearance::Dark => [14.0, 16.0, 20.0],
            Appearance::Light => [246.0, 244.0, 240.0],
        };
        let surface_bg = composite_rgb(ds.palette.surface, obs_bg);
        let surface_alt_bg = composite_rgb(ds.palette.surface_alt, surface_bg);

        // 1. WCAG contrast checks on DesignSystem semantic roles & default NanaBadge
        let accent_bg = composite_rgb(ds.palette.accent, surface_bg);
        let accent_fg = composite_rgb(ds.palette.text_on_accent, accent_bg);
        let accent_c = contrast_ratio(accent_fg, accent_bg);
        if accent_c < 4.5 {
            contrast_errors.push(format!(
                "{}: text_on_accent vs accent = {accent_c:.2}",
                entry.id
            ));
        }

        for (role_name, role) in [
            ("success", ThemeColor::Success),
            ("warning", ThemeColor::Warning),
            ("danger", ThemeColor::Danger),
        ] {
            let fg = composite_rgb(ds.resolve_color(role), surface_alt_bg);
            let c = contrast_ratio(fg, surface_alt_bg);
            if c < 4.5 {
                contrast_errors.push(format!("{}: {role_name} vs surface_alt = {c:.2}", entry.id));
            }
        }

        let primary_bg = composite_rgb(ds.resolve_color(ds.surfaces.primary.color), obs_bg);
        let track_bg = composite_rgb(ds.resolve_color(ds.surfaces.track.color), primary_bg);
        let track_c = contrast_ratio(track_bg, primary_bg);
        if track_c < 1.35 {
            contrast_errors.push(format!("{}: track vs primary = {track_c:.2}", entry.id));
        }

        let provided = nanatype_skin::provided_components(&skin);
        if provided.contains(&KitComponent::NanaBadge) {
            let (badge_fill, badge_text) = badge_colors(&skin);
            let badge_bg = composite_rgb(badge_fill, surface_bg);
            let badge_c = contrast_ratio(composite_rgb(badge_text, badge_bg), badge_bg);
            if badge_c < 4.5 {
                contrast_errors.push(format!(
                    "{}: NanaBadge default contrast = {badge_c:.2}",
                    entry.id
                ));
            }
        }

        // 2. Render every provided non-window Skin Kit widget without CSS padding overrides
        let has = |c: KitComponent| provided.contains(&c);
        let mut left_col = String::new();
        let mut right_col = String::new();
        if has(KitComponent::NanaHeader) {
            left_col.push_str(
                r#"<NanaHeader title="Kit Header" subtitle="No CSS padding override" />"#,
            );
        }
        if has(KitComponent::NanaCard) {
            left_col.push_str(
                r#"
      <Row gap="10" width="fill">
        <NanaCard flex-grow="1" title="Default Card"><Text role="body">Card body text</Text></NanaCard>
        <NanaCard flex-grow="1" variant="accent" title="Accent Card"><Text role="body">Accent variant</Text></NanaCard>
      </Row>"#,
            );
        }
        if has(KitComponent::NanaListItem) {
            left_col.push_str(
                r#"<NanaListItem title="List Item" subtitle="Secondary subtitle"><NanaBadge v-if="media.has_track" text="LIVE" /></NanaListItem>"#,
            );
        }
        if has(KitComponent::NanaStat) {
            left_col.push_str(r#"<NanaStat label="Total" value="128" delta="+12" />"#);
        }
        if has(KitComponent::NanaCanvas) {
            left_col.push_str(r#"<NanaCanvas id="audit_canvas" width="180" height="24" />"#);
        }
        if has(KitComponent::NanaBadge) {
            right_col.push_str(
                r#"
      <Row gap="8">
        <NanaBadge text="Default" />
        <NanaBadge variant="accent" text="Accent" />
        <NanaBadge variant="warning" text="Warning" />
        <NanaBadge variant="danger" text="Danger" />
      </Row>"#,
            );
        }
        if has(KitComponent::NanaProgress) {
            right_col.push_str(
                r#"
      <Col gap="6" width="fill">
        <NanaProgress :value="0.65" />
        <NanaProgress variant="accent" :value="65" :max="100" />
      </Col>"#,
            );
        }
        if has(KitComponent::NanaAlert) {
            right_col.push_str(
                r#"
      <Col gap="6" width="fill">
        <NanaAlert title="Default Notice" text="Steady state message" />
        <NanaAlert variant="warning" title="Warn Notice" text="Check signal level" />
        <NanaAlert variant="danger" title="Danger Notice" text="Connection interrupted" />
      </Col>"#,
            );
        }
        if has(KitComponent::NanaDivider) {
            right_col.push_str(
                r#"
      <Col gap="6" width="fill">
        <NanaDivider width="fill" />
        <Row gap="8" height="24"><Text role="caption">Left</Text><NanaDivider vertical height="fill" /><Text role="caption">Right</Text></Row>
      </Col>"#,
            );
        }
        if has(KitComponent::NanaAvatar) {
            right_col.push_str(r#"<NanaAvatar name="七七" :size="36" />"#);
        }

        if !left_col.is_empty() || !right_col.is_empty() {
            let mut root_tpl = match (left_col.is_empty(), right_col.is_empty()) {
                (false, false) => format!(
                    "<Row gap=\"12\" width=\"fill\" align=\"start\"><Col flex-grow=\"1\" gap=\"10\">{left_col}</Col><Col flex-grow=\"1\" gap=\"10\">{right_col}</Col></Row>"
                ),
                (false, true) => format!("<Col gap=\"10\" width=\"fill\">{left_col}</Col>"),
                (true, false) => format!("<Col gap=\"10\" width=\"fill\">{right_col}</Col>"),
                (true, true) => unreachable!(),
            };
            if has(KitComponent::NanaPanel) {
                root_tpl =
                    format!("<NanaPanel width=\"fill\" height=\"fill\">{root_tpl}</NanaPanel>");
            }
            if has(KitComponent::NanaFrame) {
                root_tpl =
                    format!("<NanaFrame width=\"fill\" height=\"fill\">{root_tpl}</NanaFrame>");
            }
            let sfc = format!(
                "<script setup>\ndefineMeta({{ name: \"Kit Audit\", default_size: [880, 640] }});\n</script>\n<template>\n{root_tpl}\n</template>"
            );
            let spec = compile_sfc("kit_audit.vue", &sfc)
                .unwrap_or_else(|e| panic!("{}: failed to compile kit_audit.vue: {e:?}", entry.id))
                .spec;
            let ((w, h), with, nodes) =
                render_skin_template(&skin, &urls, "kit.audit", &spec, &fx, 1.0);
            let (_, without, _) = render_skin_template(&bare, &urls, "kit.audit", &spec, &fx, 1.0);
            if !with.as_chunks::<4>().0.iter().any(|px| px[3] > 0) {
                render_errors.push(format!("{}: blank RGBA output for kit_audit", entry.id));
            }
            let logical_w = nodes
                .iter()
                .filter(|n| n.parent.is_none())
                .map(|n| n.bounds.width)
                .fold(0.0_f32, f32::max)
                .max(1.0);
            let k = w as f32 / logical_w;
            let logical_h = h as f32 / k;
            let differs = |x: u32, y: u32| {
                let i = ((y * w + x) * 4) as usize;
                (0..4)
                    .map(|c| (i32::from(with[i + c]) - i32::from(without[i + c])).abs())
                    .sum::<i32>()
                    > 40
            };
            for n in &nodes {
                if n.parent.is_none()
                    || !n.children.is_empty()
                    || n.bounds.width < 2.0
                    || n.role == "generic"
                {
                    continue;
                }
                let b = &n.bounds;
                if b.width * b.height > 0.4 * logical_w * logical_h {
                    continue;
                }
                if b.x < -1.0
                    || b.y < -1.0
                    || b.x + b.width > logical_w + 1.0
                    || b.y + b.height > logical_h + 1.0
                {
                    render_errors.push(format!(
                        "{}: kit_audit overflow {:?} ({:?})",
                        entry.id, n.label, b
                    ));
                    continue;
                }
                let pad_y = if n.label.is_some() {
                    b.height * 0.12
                } else {
                    1.0
                };
                let x0 = ((b.x + 1.0) * k).max(0.0) as u32;
                let y0 = ((b.y + pad_y) * k).max(0.0) as u32;
                let x1 = (((b.x + b.width - 1.0) * k) as u32).min(w);
                let y1 = (((b.y + b.height - pad_y) * k) as u32).min(h);
                let mut count = 0usize;
                for y in y0..y1 {
                    for x in x0..x1 {
                        if differs(x, y) {
                            count += 1;
                        }
                    }
                }
                if count as f32 > 6.0 * k * k {
                    render_errors.push(format!(
                        "{}: kit_audit decor overlap on {:?} ({:.0} px)",
                        entry.id,
                        n.label.as_deref().unwrap_or(&n.role),
                        count as f32 / (k * k)
                    ));
                }
            }
        }

        // 3. Dedicated check for built-in host stage templates (dialogue, history, danmaku)
        for tmpl_id in [TEMPLATE_DIALOGUE, TEMPLATE_HISTORY, TEMPLATE_DANMAKU] {
            let resolved = resolve_template(tmpl_id, &skin, None).unwrap();
            let (_, rgba, _) = render_skin_template(&skin, &urls, tmpl_id, resolved.spec, &fx, 1.0);
            if !rgba.as_chunks::<4>().0.iter().any(|px| px[3] > 0) {
                render_errors.push(format!("{}: blank {tmpl_id}", entry.id));
            }
        }
    }
    assert!(
        contrast_errors.is_empty() && render_errors.is_empty(),
        "WCAG errors: {contrast_errors:#?}\nRender errors: {render_errors:#?}"
    );
}
