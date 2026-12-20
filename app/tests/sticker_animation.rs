//! Exercise the same cached-frame GPU path used by windows and shared outputs.

mod common;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, atomic::AtomicBool};

use nana_ui::runtime::view::widget;
use nana_ui::runtime::{ControlSize, RichTextView, Stack, Thumbnail};
use nana_ui_core::{LengthSpec, RichObjectContent};
use nana_ui_devtools::offscreen::{OffscreenSnapshots, Size, write_painter_png};
use nanatype::i18n::Locale;
use nanatype::stickers::{cache, playback::Playback};
use nanatype::ui::{dialogue::Base, rich};
use nanatype::windows::AppWindow;

static CACHE_LOCK: Mutex<()> = Mutex::new(());

#[test]
fn collab_presets_sit_with_packages_and_local_folders_stay_in_assets() {
    use nanatype::stickers::{Manager, PackRow, Phase};
    use nanatype::ui::{Ui, settings};
    let out = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../target/sticker-animation-acceptance");
    std::fs::create_dir_all(&out).unwrap();
    let manager = Manager::new(&out, |_| {});
    assert!(
        manager
            .rows
            .iter()
            .all(|r| r.preset.is_some() && r.phase == Phase::NotDownloaded),
        "collab presets start out not downloaded"
    );
    let presets = ["绵羊的像素头像（静态）", "绵羊的动态表情包"];
    for dark in [false, true] {
        let skin = common::skin("nanatype.vanilla");
        let ui = Ui::new(Arc::new(Default::default()), skin, Locale::ZhCn);
        let mut rows = manager.rows.clone();
        rows[1].phase = Phase::Processing(7, 20);
        rows.push(PackRow {
            root: out.join("my-emotes"),
            title: "我的表情包".into(),
            author: "".into(),
            license: "".into(),
            count: 12,
            preset: None,
            repository: None,
            phase: Phase::Ready,
        });
        ui.media.sticker_packs.set(Arc::new(rows));
        for (label, route) in [
            (
                "StreamExtend",
                settings::SettingsRoute::StreamExtend(settings::StreamExtendTab::Packages),
            ),
            (
                "AssetsVoice",
                settings::SettingsRoute::AssetsVoice(settings::AssetsVoiceTab::Stickers),
            ),
        ] {
            ui.settings_ui.route.set(route);
            let mut session = common::session()
                .themed(dark)
                .mount(1040, 800, move || settings::settings_window(ui));
            session
                .screenshot_png(out.join(format!(
                    "settings-{label}-{}.png",
                    if dark { "dark" } else { "light" }
                )))
                .unwrap();
            let nodes = session.accessibility_dump();
            let has = |label: &str| nodes.iter().any(|n| n.label.as_deref() == Some(label));
            if matches!(route, settings::SettingsRoute::StreamExtend(_)) {
                for label in presets.into_iter().chain(["联动", "表情包", "下载"]) {
                    assert!(has(label), "missing {label}");
                }
                assert!(!has("我的表情包"), "local folders stay in Assets");
            } else {
                assert!(has("我的表情包"));
                for label in presets {
                    assert!(!has(label), "{label} moved to Packages");
                }
            }
            for node in nodes.iter().filter(|n| {
                n.role == "button" && matches!(n.label.as_deref(), Some("下载" | "GitHub 仓库"))
            }) {
                assert!(
                    node.bounds.x >= 0.0 && node.bounds.x + node.bounds.width <= 1040.0,
                    "action must fit: {node:?}"
                );
            }
        }
    }
}

#[test]
fn cached_animation_changes_pixels_without_relayout_and_respects_motion_and_visibility() {
    let _guard = CACHE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let out = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../target/sticker-animation-acceptance");
    std::fs::create_dir_all(&out).unwrap();
    let source = out.join("animation.gif");
    let mut writer = image::codecs::gif::GifEncoder::new(std::fs::File::create(&source).unwrap());
    writer
        .set_repeat(image::codecs::gif::Repeat::Finite(1))
        .unwrap();
    // The second frame's mid-level green paints back as the same sRGB byte only
    // when the frame is sampled as linear light.
    for color in [[255, 0, 0, 255], [0, 119, 0, 255]] {
        writer
            .encode_frame(image::Frame::from_parts(
                image::RgbaImage::from_pixel(32, 32, image::Rgba(color)),
                0,
                0,
                image::Delay::from_numer_denom_ms(40, 1),
            ))
            .unwrap();
    }
    drop(writer);
    let cached = cache::prepare(&source, &out.join("cache"), &AtomicBool::new(false)).unwrap();
    assert_eq!(cached.cycles, Some(2));
    cache::publish([cached.clone()].into_iter());
    let skin = common::skin("nanatype.vanilla");
    let base = Base::editor(&skin);
    let look = base.look();
    let doc = nanatype_markup::parse("[sticker=sprel/laugh h=4]").doc;
    let urls = HashMap::from([("lib:sprel/laugh".into(), cached.url())]);
    let value = rich::to_rich(
        &doc,
        &rich::Env {
            look: &look,
            urls: &urls,
            editor: true,
            locale: Locale::ZhCn,
        },
    );
    assert!(matches!(
        value.objects()[0].1.content,
        RichObjectContent::HostTexture { .. }
    ));
    assert_eq!(rich::from_rich(&value, &look), doc);

    let session = common::session().mount(220, 180, move || {
        widget(Stack::column(0.0).width(LengthSpec::Fill))
            .children(widget(RichTextView::new(value).style(base.node_style())))
    });
    let scene = session.document().scene().clone();
    let layout = session.document().context().world().layout_generation();
    let mut painter = OffscreenSnapshots::new().unwrap();
    let renderers = painter.default_gpu_renderers();
    let size = Size {
        width: 220,
        height: 180,
    };
    let window = AppWindow::DISPLAY_ID;
    let mut playback = Playback::default();
    playback.prepare(window, &painter.gpu, 1000, false);
    let registry = playback.registry(window).unwrap();
    painter
        .paint(&scene, size, [0.0; 4], Some(&registry), Some(&renderers))
        .unwrap();
    assert_eq!(playback.next_at(window, 1000, false), Some(1000));
    playback.prepare(window, &painter.gpu, 1000, false);
    let red = painter
        .paint(&scene, size, [0.0; 4], Some(&registry), Some(&renderers))
        .unwrap();
    write_painter_png(&out.join("frame-red.png"), size, &red).unwrap();
    assert!(
        red.as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[0] > 240 && p[1] < 10 && p[3] > 240)
            .count()
            > 1000
    );
    assert_eq!(playback.next_at(window, 1000, false), Some(1040));
    playback.prepare(window, &painter.gpu, 1040, false);
    let green = painter
        .paint(&scene, size, [0.0; 4], Some(&registry), Some(&renderers))
        .unwrap();
    write_painter_png(&out.join("frame-green.png"), size, &green).unwrap();
    assert!(
        green
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[1].abs_diff(119) <= 2 && p[0] < 10 && p[3] > 240)
            .count()
            > 1000
    );
    assert_ne!(red, green);
    // A window that does not paint the sticker (a Spout output reusing its
    // frame while the editor that shows it is hidden) must not advance it:
    // each advance queues an upload that only the painting window submits.
    let other = AppWindow::HISTORY_ID;
    playback.prepare(other, &painter.gpu, 1000, false);
    let held = painter
        .paint(&scene, size, [0.0; 4], Some(&registry), Some(&renderers))
        .unwrap();
    assert_eq!(held, green, "only the painting window advances the frame");
    playback.discard(other);
    assert_eq!(
        session.document().context().world().layout_generation(),
        layout
    );
    playback.prepare(window, &painter.gpu, 1041, true);
    let reduced = painter
        .paint(&scene, size, [0.0; 4], Some(&registry), Some(&renderers))
        .unwrap();
    assert_eq!(red, reduced);
    assert_eq!(playback.next_at(window, 1041, true), None);
    playback.prepare(window, &painter.gpu, 1160, false);
    painter
        .paint(&scene, size, [0.0; 4], Some(&registry), Some(&renderers))
        .unwrap();
    assert_eq!(playback.next_at(window, 1160, false), None);

    let empty = common::session().mount(220, 180, || widget(Stack::column(0.0)));
    painter
        .paint(
            empty.document().scene(),
            size,
            [0.0; 4],
            Some(&registry),
            Some(&renderers),
        )
        .unwrap();
    assert_eq!(
        playback.next_at(window, 1001, false),
        None,
        "a hidden animation does not request frames"
    );
    cache::publish(std::iter::empty::<Arc<cache::CachedImage>>());
}

fn write_test_gif(path: &std::path::Path, colors: [[u8; 4]; 2]) {
    let mut writer = image::codecs::gif::GifEncoder::new(std::fs::File::create(path).unwrap());
    writer
        .set_repeat(image::codecs::gif::Repeat::Infinite)
        .unwrap();
    for color in colors {
        writer
            .encode_frame(image::Frame::from_parts(
                image::RgbaImage::from_pixel(32, 32, image::Rgba(color)),
                0,
                0,
                image::Delay::from_numer_denom_ms(40, 1),
            ))
            .unwrap();
    }
}

#[test]
fn catalog_publish_registers_slots_for_all_existing_windows() {
    let _guard = CACHE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    cache::publish(std::iter::empty::<Arc<cache::CachedImage>>());

    let base = std::env::temp_dir().join(format!(
        "nanatype-sticker-multiwindow-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();

    let mut painter = OffscreenSnapshots::new().unwrap();
    let renderers = painter.default_gpu_renderers();
    let size = Size {
        width: 120,
        height: 120,
    };

    let mut playback = Playback::default();
    let input = AppWindow::INPUT_ID;
    let display = AppWindow::DISPLAY_ID;
    playback.prepare(input, &painter.gpu, 1000, false);
    playback.prepare(display, &painter.gpu, 1000, false);

    let gif1 = base.join("one.gif");
    write_test_gif(&gif1, [[255, 0, 0, 255], [0, 255, 0, 255]]);
    let cached1 = cache::prepare(&gif1, &base.join("cache"), &AtomicBool::new(false)).unwrap();
    cache::publish([cached1.clone()].into_iter());

    // Another window prepares first after background catalog publication.
    playback.prepare(display, &painter.gpu, 1010, false);

    let input_registry = playback.registry(input).unwrap();
    assert!(
        input_registry.get(cached1.slot()).is_some(),
        "already-open Input window must receive newly published sticker slots"
    );

    playback.prepare(input, &painter.gpu, 1010, false);
    let slot = cached1.slot();
    let session = common::session().mount(120, 120, move || {
        widget(Stack::column(0.0).width(LengthSpec::Fill))
            .children(widget(Thumbnail::new(slot).size(ControlSize::Large)))
    });
    let pixels = painter
        .paint(
            session.document().scene(),
            size,
            [0.0; 4],
            Some(&input_registry),
            Some(&renderers),
        )
        .unwrap();
    assert!(
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[0] > 200 && p[1] < 20 && p[3] > 200),
        "Thumbnail on Input window must render frame 0 pixels"
    );

    let gif2 = base.join("two.gif");
    write_test_gif(&gif2, [[0, 0, 255, 255], [255, 255, 0, 255]]);
    let cached2 = cache::prepare(&gif2, &base.join("cache"), &AtomicBool::new(false)).unwrap();
    cache::publish([cached1, cached2.clone()].into_iter());

    playback.sync_catalog(&painter.gpu, false);
    assert!(
        playback
            .registry(input)
            .unwrap()
            .get(cached2.slot())
            .is_some()
    );
    assert!(
        playback
            .registry(display)
            .unwrap()
            .get(cached2.slot())
            .is_some()
    );

    cache::publish(std::iter::empty::<Arc<cache::CachedImage>>());
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn prepare_reports_gpu_uploads_only_when_painted_frames_advance() {
    let _guard = CACHE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    cache::publish(std::iter::empty::<Arc<cache::CachedImage>>());

    let base = std::env::temp_dir().join(format!(
        "nanatype-sticker-upload-flag-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();

    let gif = base.join("anim.gif");
    write_test_gif(&gif, [[255, 0, 0, 255], [0, 255, 0, 255]]);
    let cached = cache::prepare(&gif, &base.join("cache"), &AtomicBool::new(false)).unwrap();
    let slot = cached.slot();
    cache::publish([cached].into_iter());

    let mut painter = OffscreenSnapshots::new().unwrap();
    let renderers = painter.default_gpu_renderers();
    let size = Size {
        width: 120,
        height: 120,
    };

    let mut playback = Playback::default();
    let display = AppWindow::DISPLAY_ID;
    playback.ensure_window(display, &painter.gpu, false);
    let registry = playback.registry(display).unwrap();
    assert!(registry.get(&slot).is_some());

    // Nothing painted yet: prepare must not upload any frame.
    assert!(!playback.prepare(display, &painter.gpu, 1000, false));

    let slot_name = slot.clone();
    let session = common::session().mount(120, 120, move || {
        widget(Stack::column(0.0).width(LengthSpec::Fill))
            .children(widget(Thumbnail::new(slot_name).size(ControlSize::Large)))
    });
    painter
        .paint(
            session.document().scene(),
            size,
            [0.0; 4],
            Some(&registry),
            Some(&renderers),
        )
        .unwrap();

    // Frame 0 is already resident from sync_catalog, so t=1000 does not upload.
    assert!(!playback.prepare(display, &painter.gpu, 1000, false));
    // Advancing to frame 1 uploads new pixels and returns true.
    assert!(playback.prepare(display, &painter.gpu, 1040, false));
    // Calling prepare again at the same frame timestamp does not re-upload.
    assert!(!playback.prepare(display, &painter.gpu, 1040, false));
    // ensure_window syncs the window/catalog without advancing painted frames.
    playback.ensure_window(display, &painter.gpu, false);
    assert_eq!(playback.next_at(display, 1040, false), Some(1080));

    cache::publish(std::iter::empty::<Arc<cache::CachedImage>>());
    let _ = std::fs::remove_dir_all(&base);
}
