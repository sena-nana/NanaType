//! Catalogue refreshes reuse static artwork without preparing GPU effects.

mod common;

use nanatype::i18n::Locale;
use nanatype::{assets, ui};
use nanatype_pkg::Localized;
use nanatype_pkg::TomlTable;
use nanatype_skin::SkinRegistry;
use std::sync::{Arc, Mutex};

// These cases intentionally inspect the process-wide immutable image cache.
static PICKER_CACHE: Mutex<()> = Mutex::new(());

fn init_media() {
    static MEDIA_ROOT: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let dir = MEDIA_ROOT.get_or_init(|| tempfile::tempdir().unwrap());
    nanatype::media::init(&dir.path().join("media")).unwrap();
}

#[test]
fn picker_reuses_embedded_urls_and_resolves_only_static_preview_images() {
    let _cache = PICKER_CACHE.lock().unwrap();
    init_media();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut registry = SkinRegistry::new(Some(root.join("skins")), env!("CARGO_PKG_VERSION"));
    let first = ui::skin_rows(&registry, Locale::ZhCn);
    assert_eq!(first.len(), registry.entries().len());
    for (entry, row) in registry.entries().iter().zip(&first) {
        let skin = entry.skin.as_ref().unwrap();
        assert!(skin.shader_programs.is_empty());
        assert!(skin.material_programs.is_empty());
        assert_eq!(
            *row.image_urls,
            assets::skin_preview_urls(skin, entry.files().unwrap())
        );
        let static_paths: std::collections::HashSet<_> = skin
            .referenced_files()
            .into_iter()
            .filter(|(field, _, kind)| {
                !matches!(*field, "shaders.textures" | "materials.textures")
                    && matches!(
                        kind,
                        nanatype_template::FileKind::Image
                            | nanatype_template::FileKind::NineSlice(_)
                    )
            })
            .map(|(_, path, _)| path)
            .collect();
        for texture in skin
            .shaders
            .values()
            .flat_map(|s| s.textures.iter().map(String::as_str))
            .chain(
                skin.materials
                    .values()
                    .flat_map(|s| s.textures.iter().filter_map(|t| t.image())),
            )
        {
            if !static_paths.contains(texture) {
                assert!(
                    !row.image_urls.contains_key(&format!("skin:{texture}")),
                    "{}: GPU-only texture {texture}",
                    entry.id
                );
            }
        }
    }
    registry.rescan();
    let second = ui::skin_rows(&registry, Locale::EnUs);
    for (a, b) in first.iter().zip(&second) {
        assert!(Arc::ptr_eq(&a.image_urls, &b.image_urls));
    }
    let active = registry.load("nanatype.halo").unwrap().skin;
    let ui = ui::Ui::new(Arc::new(Default::default()), active.clone(), Locale::ZhCn);
    ui.media.skins.set(Arc::new(second));
    ui::prepare_skin_preview(ui, &registry, "nanatype.forest", true).unwrap();
    assert!(ui.chrome.shader_preview.get_untracked());
    assert!(Arc::ptr_eq(&ui.display.skin.get_untracked(), &active));
    assert_eq!(
        ui.media.skins.with_untracked(|rows| rows
            .iter()
            .filter(|r| !r.skin.as_ref().unwrap().shader_programs.is_empty())
            .count()),
        1
    );
    // Refresh/rescan must retain the currently playing embedded preview.
    registry.rescan();
    let refreshed = ui::skin_rows(&registry, Locale::ZhCn);
    assert!(
        !refreshed
            .iter()
            .find(|r| r.id == "nanatype.forest")
            .unwrap()
            .skin
            .as_ref()
            .unwrap()
            .shader_programs
            .is_empty()
    );
    ui.chrome.reduced_motion.set(true);
    ui::prepare_skin_preview(ui, &registry, "nanatype.tidal", true).unwrap();
    assert!(!ui.chrome.shader_preview.get_untracked());
    assert!(
        registry
            .entry("nanatype.tidal")
            .unwrap()
            .prepared_skin()
            .is_some_and(|skin| skin.shaders["artwork"].static_fallback)
    );
    ui::prepare_skin_preview(ui, &registry, "nanatype.crayon", true).unwrap();
    assert_eq!(
        registry
            .entry("nanatype.crayon")
            .unwrap()
            .prepared_skin()
            .unwrap()
            .material_programs
            .len(),
        6
    );
    assert!(!ui::shader_effects::preview_animating(*ui));
    assert!(
        !ui.chrome.shader_preview.get_untracked(),
        "static materials enabled the animation switch"
    );
    registry
        .duplicate(
            "nanatype.forest",
            "user.forest",
            &Localized::new(),
            &TomlTable::new(),
            &Default::default(),
        )
        .unwrap();
    std::fs::write(
        root.join("skins/user.forest/unlisted.png"),
        include_bytes!("../../crates/skin/builtin/crayon/still.png"),
    )
    .unwrap();
    let rows = ui::skin_rows(&registry, Locale::ZhCn);
    let parent = rows.iter().find(|r| r.id == "nanatype.forest").unwrap();
    let child = rows.iter().find(|r| r.id == "user.forest").unwrap();
    for (key, url) in &*parent.image_urls {
        let path = key.strip_prefix("skin:").unwrap();
        assert_eq!(
            child
                .image_urls
                .get(&format!("skin:pkg:nanatype.forest/{path}")),
            Some(url)
        );
    }
    // Document images still have access to every packaged image, including
    // files absent from the static thumbnail's manifest references.
    let loaded = registry.load_scanned("user.forest").unwrap();
    let active = assets::skin_image_urls(&*loaded.files, loaded.files.list());
    assert!(active.len() > child.image_urls.len());
    assert!(active.contains_key("skin:pkg:nanatype.forest/ornament.png"));
    let library = assets::AssetLibrary::new(root.join("blobs"));
    assert!(
        library
            .url(
                &nanatype_model::AssetRef::Skin("unlisted.png".into()),
                Some(&loaded)
            )
            .is_some(),
        "unlisted document images must still resolve lazily from skin files"
    );
    ui.media.skins.set(Arc::new(rows));
    let path = root.join("skins/user.forest/skin.toml");
    let mut text = std::fs::read_to_string(&path).unwrap();
    text.push_str("\n[dialogue]\nregion = [900, 260]\n");
    std::fs::write(path, text).unwrap();
    ui.chrome.reduced_motion.set(false);
    ui::prepare_skin_preview(ui, &registry, "user.forest", true).unwrap();
    assert_eq!(
        ui.media.skins.with_untracked(|rows| rows
            .iter()
            .find(|r| r.id == "user.forest")
            .unwrap()
            .skin
            .as_ref()
            .unwrap()
            .dialogue
            .region),
        [900., 260.]
    );
    // Saving a local image in place must give the painter a new immutable URL;
    // repeated loads of the same bytes must still reuse the existing URL.
    // An inherited resource keeps its owner. A local replacement is authored
    // explicitly instead of shadowing the parent's filename.
    let mut local_skin = (*loaded.skin).clone();
    local_skin.meta.preview = Some("local.png".into());
    let frame_path = root.join("skins/user.forest/local.png");
    std::fs::create_dir_all(frame_path.parent().unwrap()).unwrap();
    let frame = |pixel| image::RgbaImage::from_pixel(2, 2, image::Rgba(pixel));
    frame([10, 20, 30, 40]).save(&frame_path).unwrap();
    let before = assets::skin_preview_urls(&local_skin, &*loaded.files);
    assert_eq!(
        before,
        assets::skin_preview_urls(&local_skin, &*loaded.files)
    );
    frame([40, 30, 20, 10]).save(&frame_path).unwrap();
    let after = assets::skin_preview_urls(&local_skin, &*loaded.files);
    assert_ne!(before["skin:local.png"], after["skin:local.png"]);
}

#[test]
fn material_input_textures_are_not_loaded_by_static_previews() {
    init_media();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let png = include_bytes!("../../crates/skin/builtin/crayon/still.png");
    std::fs::write(root.join("fallback.png"), png).unwrap();
    std::fs::write(root.join("input.png"), png).unwrap();
    let mut skin = nanatype_skin::PreparedSkin::default();
    skin.meta.preview = Some("fallback.png".into());
    skin.materials.insert(
        "test".into(),
        nanatype_wgsl::MaterialSpec {
            source: "input.wgsl".into(),
            textures: vec!["input.png".into()],
            ..Default::default()
        },
    );
    let urls = assets::skin_preview_urls(&skin, &nanatype_pkg::DirFiles::new(root.to_path_buf()));
    assert!(urls.contains_key("skin:fallback.png"));
    assert!(!urls.contains_key("skin:input.png"));
}

#[test]
fn selecting_static_artwork_prepares_only_the_preview_and_keeps_motion_off() {
    let _cache = PICKER_CACHE.lock().unwrap();
    let registry = common::registry();
    let active = registry.load("nanatype.halo").unwrap().skin;
    let ui = ui::Ui::new(Arc::new(Default::default()), active.clone(), Locale::ZhCn);
    ui.media
        .skins
        .set(Arc::new(ui::skin_rows(&registry, Locale::ZhCn)));
    for id in ["nanatype.parchment", "nanatype.sakura", "nanatype.ink"] {
        ui::prepare_skin_preview(ui, &registry, id, false).unwrap();
        assert!(
            !ui.chrome.shader_preview.get_untracked(),
            "{id}: selection started motion"
        );
        assert!(registry.entry(id).unwrap().prepared_skin().is_some());
        let preview = ui.media.skins.with_untracked(|rows| {
            rows.iter()
                .find(|r| r.id == id)
                .unwrap()
                .skin
                .clone()
                .unwrap()
        });
        let artwork = preview.dialogue_artwork_shaders();
        assert!(!artwork.is_empty(), "{id}");
        assert!(
            artwork
                .iter()
                .all(|shader| preview.shader_programs.contains_key(shader)),
            "{id}: {artwork:?}"
        );
        assert!(Arc::ptr_eq(&ui.display.skin.get_untracked(), &active));
    }
    ui::prepare_skin_preview(ui, &registry, "nanatype.sakura", true).unwrap();
    assert!(ui.chrome.shader_preview.get_untracked());
    ui::prepare_skin_preview(ui, &registry, "nanatype.sakura", false).unwrap();
    assert!(!ui.chrome.shader_preview.get_untracked());
}
