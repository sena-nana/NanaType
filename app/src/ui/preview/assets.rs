//! Preview font registration, background skin preparation, and catalogue handoff.
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, Weak};

use nanatype_skin::PreparedSkin;

use super::super::{EditShared, SkinRow, Ui, materials, retire_skin_urls, shader_effects};

/// A font registered for the skin previews. Previews that use the same font
/// share its registration; dropping the last one withdraws it.
pub struct PreviewFont {
    _scope: nana_ui::HostFontScope,
    pub family: Option<String>,
}

/// Preview fonts still held, by what they were registered from: a
/// `builtin:` reference, or a skin's font file with a hash of its bytes.
type FontKey = (String, u64);
static PREVIEW_FONTS: LazyLock<Mutex<HashMap<FontKey, Weak<PreviewFont>>>> =
    LazyLock::new(Default::default);

/// The registration of `key`, registering `bytes` only when no preview holds
/// it: every registration restarts the text layout of every window.
pub fn preview_font(
    key: FontKey,
    bytes: impl FnOnce() -> Option<Vec<u8>>,
) -> Option<Arc<PreviewFont>> {
    let mut fonts = PREVIEW_FONTS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(font) = fonts.get(&key).and_then(Weak::upgrade) {
        return Some(font);
    }
    let mut scope = nana_ui::HostFontScope::new();
    let family = scope.add_bytes(bytes()?).ok()?.families().first().cloned();
    let font = Arc::new(PreviewFont {
        _scope: scope,
        family,
    });
    fonts.retain(|_, f| f.strong_count() > 0);
    fonts.insert(key, Arc::downgrade(&font));
    Some(font)
}

/// What a skin preview needs before it can draw: the skin with its own fonts
/// registered and its font roles resolved. Building it reads and registers
/// font files, so callers build it off the UI thread.
pub struct StageAssets {
    pub base: Arc<PreparedSkin>,
    fonts: Vec<Arc<PreviewFont>>,
    /// Built-in fonts a draft named by family, registered when first named.
    picked: Mutex<Vec<Arc<PreviewFont>>>,
}

impl StageAssets {
    /// `raw` with its fonts registered, read with `read_font` unless built
    /// in, and prepared for the UI `language`.
    pub fn prepare(
        mut raw: PreparedSkin,
        read_font: impl Fn(&str) -> Option<Vec<u8>>,
        language: &str,
    ) -> Self {
        let mut fonts = Vec::new();
        let mut register = |role: &nanatype_skin::FontSpec| {
            let file = role.file.as_deref()?;
            let font = if nanatype_skin::is_builtin_font(file) {
                preview_font((file.to_owned(), 0), || {
                    nanatype_skin::builtin_font(file).map(<[u8]>::to_vec)
                })
            } else {
                let bytes = read_font(file)?;
                let mut hash = std::hash::DefaultHasher::new();
                std::hash::Hash::hash(&bytes, &mut hash);
                let key = (file.to_owned(), std::hash::Hasher::finish(&hash));
                preview_font(key, move || Some(bytes))
            }?;
            let family = font.family.clone();
            fonts.push(font);
            family
        };
        let families = [&raw.fonts.body, &raw.fonts.name, &raw.fonts.accent].map(&mut register);
        if let Some(role) = &mut raw.fonts.latin
            && let Some(family) = register(role)
        {
            role.families.insert(0, family);
        }
        let base = Arc::new(crate::skin_theme::prepare(
            &raw,
            &Default::default(),
            &families,
            language,
        ));
        Self {
            base,
            fonts,
            picked: Mutex::default(),
        }
    }

    /// Register the built-in font whose family `family` names, so a draft
    /// that picks it shows it. Other families are the system's.
    pub fn pick_family(&self, family: &str) {
        self.pick_families(&[family]);
    }

    pub fn pick_families(&self, families: &[&str]) {
        let mut picked = self.picked.lock().unwrap_or_else(|e| e.into_inner());
        for family in families {
            let family = family.trim();
            let named = |f: &Arc<PreviewFont>| {
                f.family
                    .as_deref()
                    .is_some_and(|g| g.eq_ignore_ascii_case(family))
            };
            if family.is_empty() || self.fonts.iter().chain(picked.iter()).any(named) {
                continue;
            }
            let Some(font) = builtin_font_by_family(family) else {
                continue;
            };
            let bytes = font.bytes;
            if let Some(font) = preview_font((format!("builtin:{}", font.path), 0), || {
                Some(bytes.to_vec())
            }) {
                picked.push(font);
            }
        }
    }
}

pub(crate) fn builtin_font_by_family(family: &str) -> Option<&'static nanatype_skin::BuiltinFont> {
    nanatype_skin::BuiltinFonts::shipped().resolve_by_family(family)
}

/// Prepare only the playing preview, preserving the active skin and the
/// other catalogue models. A row change rebuilds this one preview once.
/// The skin preview's prepared stage, and what it was prepared from: a
/// newer catalogue model or another language asks for a new one.
pub struct SkinPreview {
    pub id: String,
    pub source: Arc<PreparedSkin>,
    pub language: String,
    pub assets: Arc<StageAssets>,
}

impl SkinPreview {
    /// Whether this is the stage of `row` in `language`.
    pub fn shows(&self, row: &SkinRow, language: &str) -> bool {
        self.id == row.id
            && self.language == language
            && row
                .skin
                .as_ref()
                .is_some_and(|s| Arc::ptr_eq(s, &self.source))
    }
}

/// A skin preview to prepare: what the UI thread knows, for the loading,
/// font registration and theming [`PreviewJob::run`] does on any thread.
pub struct PreviewJob {
    id: String,
    play: bool,
    effects: bool,
    materials: bool,
    row: Option<SkinRow>,
    language: String,
}

/// The fully loaded skin, with its preview images when not built in.
type LoadedPreview = (Arc<PreparedSkin>, Option<HashMap<String, String>>);

/// A prepared skin preview, for [`apply_skin_preview`] on the UI thread.
pub struct PreparedPreview {
    id: String,
    animate: bool,
    loaded: Option<LoadedPreview>,
    errors: Vec<nanatype_pkg::SkinDiagnostic>,
    preview: Option<SkinPreview>,
}

impl PreviewJob {
    pub fn new(ui: Ui, id: &str, play: bool) -> Self {
        Self {
            id: id.to_owned(),
            play,
            effects: shader_effects::enabled(*ui),
            materials: materials::enabled(*ui),
            row: ui
                .media
                .skins
                .with_untracked(|rows| rows.iter().find(|r| r.id == id).cloned()),
            language: ui.chrome.locale.get_untracked().tag().to_owned(),
        }
    }

    pub fn run(self, registry: &nanatype_skin::SkinRegistry) -> PreparedPreview {
        let id = self.id.as_str();
        let catalogued = registry.entry(id).and_then(|e| e.skin.as_ref());
        // Only effects, static shader fallbacks and materials need the
        // fully loaded skin; everything else draws from the catalogue.
        let load = self.effects
            || catalogued.is_some_and(|s| s.shaders.values().any(|s| s.static_fallback))
            || (self.materials && catalogued.is_some_and(|s| !s.materials.is_empty()));
        let row_skin = self.row.as_ref().and_then(|r| r.skin.clone());
        let builtin = self.row.as_ref().is_none_or(|r| r.builtin);
        let (loaded, errors, animate) = match load.then(|| registry.load(id)) {
            None => (None, Vec::new(), false),
            Some(Err(errors)) => (None, errors, false),
            Some(Ok(loaded)) => {
                let skin = &loaded.skin;
                let animate = self.play
                    && self.effects
                    && (skin
                        .dialogue
                        .shader_effects
                        .iter()
                        .any(|e| skin.shaders.get(&e.shader).is_some_and(|s| s.animated))
                        || skin.dialogue.reveal.light.is_some()
                        || skin.entrance_needs_text_layout()
                        || skin.dialogue.reveal.scramble.is_some()
                        || skin.dialogue.decor.iter().any(|d| d.shader.is_some()));
                let urls =
                    (!builtin).then(|| crate::assets::skin_preview_urls(skin, &*loaded.files));
                (Some((loaded.skin.clone(), urls)), Vec::new(), animate)
            }
        };
        let source = loaded.as_ref().map(|(s, _)| s.clone()).or(row_skin);
        let folder = self.row.and_then(|r| r.folder);
        let preview = source.map(|source| SkinPreview {
            assets: Arc::new(StageAssets::prepare(
                (*source).clone(),
                |file| {
                    folder
                        .as_ref()
                        .and_then(|dir| std::fs::read(dir.join(file)).ok())
                },
                &self.language,
            )),
            id: self.id.clone(),
            source,
            language: self.language,
        });
        PreparedPreview {
            id: self.id,
            animate,
            loaded,
            errors,
            preview,
        }
    }
}

impl PreparedPreview {
    /// Let go of a preview that was asked for again before it was ready.
    pub fn discard(self, ui: Ui) {
        if let Some((_, Some(urls))) = self.loaded {
            retire_skin_urls(ui, urls.into_values());
        }
    }
}

/// Show `prepared`: the loaded skin in its catalogue row, its stage, and
/// whether its effects play. Returns the errors loading it reported.
pub fn apply_skin_preview(
    ui: Ui,
    prepared: PreparedPreview,
) -> Result<(), Vec<nanatype_pkg::SkinDiagnostic>> {
    let id = prepared.id.as_str();
    if let Some((skin, urls)) = prepared.loaded {
        // A built-in skin loads to the same model each time: leave the
        // catalogue, and the library drawn from it, alone.
        let changed = urls.is_some()
            || ui.media.skins.with_untracked(|rows| {
                rows.iter()
                    .find(|r| r.id == id)
                    .is_some_and(|r| !r.skin.as_ref().is_some_and(|s| Arc::ptr_eq(s, &skin)))
            });
        if changed {
            let previous = ui.media.skins.with_untracked(|rows| {
                rows.iter()
                    .find(|r| r.id == id)
                    .map(|r| r.image_urls.values().cloned().collect::<Vec<_>>())
                    .unwrap_or_default()
            });
            ui.media.skins.edit(|rows| {
                if let Some(row) = rows.iter_mut().find(|r| r.id == id) {
                    if let Some(urls) = urls {
                        row.image_urls = Arc::new(urls);
                    }
                    row.skin = Some(skin);
                }
            });
            retire_skin_urls(ui, previous);
        }
    }
    ui.chrome.shader_preview.set(prepared.animate);
    if let Some(preview) = prepared.preview {
        // Keep the stage on screen when it already shows this skin.
        let current = ui.media.skin_preview.with_untracked(|p| {
            p.as_ref().is_some_and(|p| {
                p.id == preview.id
                    && p.language == preview.language
                    && Arc::ptr_eq(&p.source, &preview.source)
            })
        });
        if !current {
            ui.media.skin_preview.set(Some(Arc::new(preview)));
        }
    }
    if prepared.errors.is_empty() {
        Ok(())
    } else {
        Err(prepared.errors)
    }
}

/// Prepare skin `id`'s preview on this thread; see [`PreviewJob`].
pub fn prepare_skin_preview(
    ui: Ui,
    registry: &nanatype_skin::SkinRegistry,
    id: &str,
    play: bool,
) -> Result<(), Vec<nanatype_pkg::SkinDiagnostic>> {
    apply_skin_preview(ui, PreviewJob::new(ui, id, play).run(registry))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skin(id: &str) -> PreparedSkin {
        let registry = nanatype_skin::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        (*registry.load(id).unwrap().skin).clone()
    }

    #[test]
    fn previews_register_only_the_fonts_they_use_once_and_share_them() {
        let mut halo = skin("nanatype.halo");
        for role in halo.fonts.roles_mut() {
            role.file = Some("fonts/body.ttf".into());
        }
        let read =
            |file: &str| (file == "fonts/body.ttf").then(|| nana_ui::UI_FONT_REGULAR.to_vec());
        let a = StageAssets::prepare(halo.clone(), read, "zh-CN");
        let b = StageAssets::prepare(halo, read, "zh-CN");
        // Body, name and accent name the same file: one registration, which
        // a second preview of the skin reuses.
        assert_eq!(a.fonts.len(), 3);
        assert!(a.fonts.iter().all(|f| Arc::ptr_eq(f, &a.fonts[0])));
        assert!(Arc::ptr_eq(&a.fonts[0], &b.fonts[0]));
        let own = a.fonts[0].family.clone().unwrap();
        assert_eq!(a.base.fonts.body.families.first(), Some(&own));
        // Nothing else registers until a draft names a built-in family.
        a.pick_family(&own);
        a.pick_family("Arial");
        assert!(a.picked.lock().unwrap().is_empty());
        if let Some(other) = nanatype_skin::BuiltinFonts::shipped()
            .families()
            .into_iter()
            .find(|f| !f.eq_ignore_ascii_case(&own))
        {
            a.pick_family(&other);
            a.pick_family(&other.to_uppercase());
            assert_eq!(a.picked.lock().unwrap().len(), 1);
        }
    }
}
