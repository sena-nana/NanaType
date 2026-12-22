//! Skins the unit tests write out, loaded like any package.

use std::collections::HashMap;
use std::sync::Arc;

use nanatype_pkg::{MemoryFiles, SkinOrigin};
use nanatype_skin::PreparedSkin;

use super::Stage;
use super::dialogue::{BoxCtx, Source};
use super::surface::Surface;

const PACKAGE: &str = r#"
format = 1
schema = 6
id = "test.unit"
version = "1.0.0"
capabilities = ["skin"]
"#;

/// A skin with `manifest` as its `skin.toml` and `css` as its `skin.ntcss`.
pub fn skin(manifest: &str, css: &str, files: &[(&'static str, &[u8])]) -> PreparedSkin {
    fn leak(bytes: &[u8]) -> &'static [u8] {
        Box::leak(bytes.to_vec().into_boxed_slice())
    }
    let mut all = vec![
        ("package.toml", leak(PACKAGE.as_bytes())),
        ("skin.toml", leak(manifest.as_bytes())),
        ("skin.ntcss", leak(css.as_bytes())),
    ];
    all.extend(files.iter().map(|(path, bytes)| (*path, leak(bytes))));
    let loaded = nanatype_skin::load(
        Arc::new(MemoryFiles::new(&all)),
        SkinOrigin::Builtin,
        &(),
        env!("CARGO_PKG_VERSION"),
    )
    .unwrap_or_else(|errors| panic!("test skin loads: {errors:?}"));
    (*loaded.skin).clone()
}

/// What the stylesheet draws for the dialogue box on `ui`.
pub fn box_surface(ui: Stage, skin: &Arc<PreparedSkin>) -> Surface {
    let url = |path: &str| (format!("skin:{path}"), format!("file:///{path}"));
    BoxCtx {
        skin: skin.clone(),
        urls: Arc::new(HashMap::from(
            [
                "still.png",
                "frame.png",
                "plate.png",
                "strip.png",
                "bubble.png",
            ]
            .map(url),
        )),
        source: Source::Display,
        preview_name: String::new(),
    }
    .surface(ui)
}

/// [`box_surface`] on a stage of its own at `size`.
pub fn box_surface_at(skin: &Arc<PreparedSkin>, size: [f32; 2]) -> Surface {
    let ui = Stage::new(
        Arc::new(Default::default()),
        skin.clone(),
        crate::i18n::Locale::ZhCn,
    );
    ui.display.size.set(size);
    box_surface(ui, skin)
}
