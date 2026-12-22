//! Which Skin Kit components a skin provides, and whether a template can use it.

use crate::prepared::PreparedSkin;
use nanatype_template::{KitComponent, SkinTemplateCompat};

/// The Skin Kit components the skin's stylesheet, or an ancestor's, has a rule
/// for.
pub fn provided_components(skin: &PreparedSkin) -> Vec<KitComponent> {
    let compiled = skin.compiled_style();
    KitComponent::ALL
        .into_iter()
        .filter(|component| {
            skin.part_registry
                .contract_id_by_tag(component.css_tag_name())
                .is_some_and(|contract| compiled.has_rules_for_contract(contract))
        })
        .collect()
}

/// Strictly verify whether `skin` satisfies all Skin Kit components used by a template.
///
/// A used component without a rule in the skin's stylesheet makes the pair
/// incompatible.
pub fn check_skin_template_compat(
    skin: &PreparedSkin,
    used_components: &[KitComponent],
) -> SkinTemplateCompat {
    let provided = provided_components(skin);
    let mut compat = SkinTemplateCompat {
        compatible: true,
        ..SkinTemplateCompat::default()
    };
    for &component in used_components {
        if !provided.contains(&component) && !compat.missing_components.contains(&component) {
            compat.compatible = false;
            compat.missing_components.push(component);
        }
    }
    if !compat.missing_components.is_empty() {
        compat.reasons.push(format!(
            "stylesheet does not declare component(s): {}",
            compat
                .missing_components
                .iter()
                .map(|component| component.css_tag_name())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    compat
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{load_dir, write_skin};

    #[test]
    fn a_skin_provides_what_its_stylesheet_and_its_ancestors_style() {
        let tmp = tempfile::tempdir().unwrap();
        let css = |text: &str| [("skin.ntcss", text.as_bytes().to_vec())];
        write_skin(
            tmp.path(),
            "[meta]\nid='card-only'\n",
            &css("nana-card[part=\"surface\"] { background: #123456; }"),
        );
        let skin = load_dir(tmp.path()).unwrap().skin;
        assert_eq!(provided_components(&skin), [KitComponent::NanaCard]);
        let compat =
            check_skin_template_compat(&skin, &[KitComponent::NanaCard, KitComponent::NanaBadge]);
        assert!(!compat.compatible);
        assert_eq!(compat.missing_components, [KitComponent::NanaBadge]);

        let parent = crate::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"))
            .load("nanatype.subtitle")
            .unwrap()
            .skin;
        let mut expected = provided_components(&parent);
        let added = KitComponent::ALL
            .into_iter()
            .find(|component| !expected.contains(component))
            .expect("subtitle styles only some components");
        write_skin(
            tmp.path(),
            "[meta]\nid='child'\nbase='nanatype.subtitle'\n",
            &css(&format!(
                "{}[part=\"root\"] {{ opacity: 0.5; }}",
                added.css_tag_name()
            )),
        );
        let child = load_dir(tmp.path()).unwrap().skin;
        expected.push(added);
        expected.sort();
        let mut provided = provided_components(&child);
        provided.sort();
        assert_eq!(provided, expected);
    }
}
