//! Static skin materials. The framework owns their geometry and GPU resources.
use super::Stage;
use nana_ui_core::{MaterialInstance, MaterialProgram, MaterialRef, MaterialTexture};
use nanatype_skin::PreparedSkin;
use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex, Weak},
};

static INSTANCES: LazyLock<Mutex<HashMap<blake3::Hash, Weak<MaterialInstance>>>> =
    LazyLock::new(Default::default);
pub fn enabled(ui: Stage) -> bool {
    ui.chrome.settings.with(|s| s.skin.advanced_effects)
}
pub fn resolve(skin: &PreparedSkin, name: Option<&str>) -> Option<MaterialRef> {
    resolve_with_admission(skin, name, true)
}

/// Resolve a host-functional material that is not attached to a public CSS
/// part, such as a playback transition mask. The scene shader plan governs
/// part presentation; the global material guard still owns crash, loss, and
/// aggregate GPU-cost protection for this instance.
pub fn resolve_host(skin: &PreparedSkin, name: Option<&str>) -> Option<MaterialRef> {
    resolve_with_admission(skin, name, false)
}

fn resolve_with_admission(
    skin: &PreparedSkin,
    name: Option<&str>,
    admitted: bool,
) -> Option<MaterialRef> {
    let name = name?;
    if admitted && !super::shader_effects::admission_allows_material(skin, name) {
        return None;
    }
    let spec = skin.materials.get(name)?;
    let program = skin.material_programs.get(name)?;
    let mut hash = blake3::Hasher::new();
    hash.update(program.hash().as_bytes());
    for parameter in &spec.params {
        hash.update(&parameter.to_le_bytes());
    }
    let key = hash.finalize();
    let mut instances = INSTANCES.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(material) = instances.get(&key).and_then(MaterialRef::upgrade) {
        return Some(material);
    }
    let mut params = [[0.; 4]; 2];
    for (index, value) in spec.params.iter().enumerate() {
        params[index / 4][index % 4] = *value;
    }
    let textures: Arc<[MaterialTexture]> = program
        .textures()
        .iter()
        .map(|t| MaterialTexture {
            size: t.size(),
            rgba: t.bytes_arc().clone(),
        })
        .collect();
    let material = MaterialRef::new(MaterialProgram::new(program.source_arc()))
        .with_parameters(Arc::from(params))
        .with_textures(textures);
    super::shader_effects::guard_material(material.program().key(), program);
    instances.retain(|_, m| m.strong_count() > 0);
    instances.insert(key, material.downgrade());
    Some(material)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn static_materials_share_instances_and_survive_reduced_motion() {
        let registry = nanatype_skin::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let skin = registry.load("nanatype.crayon").unwrap().skin;
        let ui = Stage::new(
            Arc::new(Default::default()),
            skin.clone(),
            crate::i18n::Locale::ZhCn,
        );
        let a = resolve(&skin, Some("pencil")).unwrap();
        let b = resolve(&skin, Some("pencil")).unwrap();
        assert_eq!(a.key(), b.key());
        ui.display
            .display
            .update(|d| Arc::make_mut(d).empty = false);
        assert!(!super::super::shader_effects::animating(ui));
        ui.chrome.reduced_motion.set(true);
        assert!(enabled(ui));
        assert!(
            super::super::test_skin::box_surface(ui, &skin)
                .material
                .is_some()
        );
        assert!(
            super::super::dialogue::Base::editor(&skin)
                .material
                .is_none()
        );
        ui.chrome
            .settings
            .update(|s| Arc::make_mut(s).skin.advanced_effects = false);
        assert!(!enabled(ui));
        assert!(
            super::super::test_skin::box_surface(ui, &skin)
                .material
                .is_none()
        );
    }
}
