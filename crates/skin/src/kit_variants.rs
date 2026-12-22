//! The host's baseline look for the Skin Kit's `variant` prop.
//!
//! Templates may pass `variant="accent"` to any skin, so every skin needs an
//! answer. [`kit_variants`] is an ordinary unlayered sheet that comes before
//! the package closure: its selectors carry one attribute more than a skin's
//! plain part rules and so refine them, while a skin that writes its own
//! `[data-variant="accent"]` rule wins by order.

use std::fmt::Write as _;
use std::sync::Arc;

use nanatype_style::StyleSourceFile;
use nanatype_template::KitComponent;

/// Diagnostic file name of the generated sheet. It carries no resources.
const KIT_VARIANTS_FILE: &str = "kit-variants.ntcss";

/// The baseline for the components `sources` style. The others stay without
/// rules, since having one is what makes a skin provide a component.
pub(crate) fn kit_variants(sources: &[StyleSourceFile]) -> Option<StyleSourceFile> {
    let authored: Vec<String> = sources.iter().map(|s| without_comments(&s.css)).collect();
    let styled: Vec<KitComponent> = KitComponent::ALL
        .into_iter()
        // A meter's fill already is the accent.
        .filter(|component| *component != KitComponent::NanaProgress)
        .filter(|component| {
            authored
                .iter()
                .any(|css| names_tag(css, component.css_tag_name()))
        })
        .collect();
    let badge: Vec<_> = styled
        .iter()
        .copied()
        .filter(|component| *component == KitComponent::NanaBadge)
        .collect();
    let plates: Vec<_> = styled
        .iter()
        .copied()
        .filter(|component| *component != KitComponent::NanaBadge)
        .collect();
    let mut css = String::new();
    let mut rule = |components: &[KitComponent], variant: &str, text: Text, body: &str| {
        let selectors: Vec<String> = components
            .iter()
            .flat_map(|component| {
                parts(*component, text).iter().map(|part| {
                    let tag = component.css_tag_name();
                    format!("{tag}[data-variant=\"{variant}\"][part=\"{part}\"]")
                })
            })
            .collect();
        if !selectors.is_empty() {
            let _ = writeln!(css, "{} {{ {body} }}", selectors.join(", "));
        }
    };

    let subtle = "background-color: var(--surface-subtle); background-image: none;";
    rule(&styled, "muted", Text::Surface, subtle);
    rule(&styled, "muted", Text::All, "color: var(--text-muted);");
    rule(
        &styled,
        "subtle",
        Text::Surface,
        &format!("{subtle} border-width: 0px;"),
    );
    rule(&styled, "subtle", Text::All, "opacity: 0.92;");
    for (variant, ink) in [
        ("accent", "--text-on-accent"),
        ("warning", "--surface"),
        ("danger", "--surface"),
    ] {
        rule(
            &badge,
            variant,
            Text::Surface,
            &format!(
                "background-color: var(--{variant}); background-image: none; border-color: var(--{variant});"
            ),
        );
        rule(&badge, variant, Text::All, &format!("color: var({ink});"));
        rule(
            &plates,
            variant,
            Text::Surface,
            &format!("border-color: var(--{variant}); border-width: 1.5px; border-style: solid;"),
        );
        if variant != "accent" {
            rule(
                &plates,
                variant,
                Text::Surface,
                "background-color: var(--surface-alt); background-image: none;",
            );
            rule(
                &plates,
                variant,
                Text::Heading,
                &format!("color: var(--{variant});"),
            );
        }
    }
    (!css.is_empty()).then(|| StyleSourceFile {
        file: Arc::from(KIT_VARIANTS_FILE),
        css: Arc::from(css),
    })
}

#[derive(Clone, Copy, PartialEq)]
enum Text {
    Surface,
    Heading,
    All,
}

fn parts(component: KitComponent, text: Text) -> &'static [&'static str] {
    use KitComponent::*;
    match (text, component) {
        (Text::Surface, _) => &["surface"],
        (Text::Heading, NanaPanel | NanaCard | NanaHeader | NanaListItem | NanaAlert) => &["title"],
        (Text::Heading, NanaStat) => &["value"],
        (Text::Heading, NanaAvatar) => &["fallback"],
        (Text::Heading, _) => &[],
        (Text::All, NanaFrame) => &["content"],
        (Text::All, NanaPanel | NanaCard | NanaAlert) => &["title", "body"],
        (Text::All, NanaBadge) => &["label"],
        (Text::All, NanaAvatar) => &["fallback"],
        (Text::All, NanaHeader | NanaListItem) => &["title", "subtitle", "body"],
        (Text::All, NanaStat) => &["value", "label", "delta", "body"],
        (Text::All, _) => &[],
    }
}

fn names_tag(css: &str, tag: &str) -> bool {
    css.match_indices(tag).any(|(at, _)| {
        !css[at + tag.len()..]
            .starts_with(|next: char| next.is_ascii_alphanumeric() || matches!(next, '-' | '_'))
    })
}

fn without_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        rest = rest[start + 2..]
            .find("*/")
            .map_or("", |end| &rest[start + 2 + end + 2..]);
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::part_style::{host_part_states, resolve_host_part_style};
    use crate::tests::{load_dir, write_skin};

    fn fill(skin: &crate::PreparedSkin, variant: &str) -> String {
        let size = [200.0, 40.0];
        let states = host_part_states(size, false, [("variant", variant)]);
        resolve_host_part_style(skin, "nana-badge", "surface", states, size, false)
            .fill()
            .map(|color| crate::part_style::rgba8(color).to_hex())
            .unwrap_or_default()
    }

    #[test]
    fn every_styled_component_answers_the_variants_and_the_skin_can_refine_them() {
        let tmp = tempfile::tempdir().unwrap();
        write_skin(
            tmp.path(),
            "[meta]\nid='variants'\n",
            &[(
                "skin.ntcss",
                b":root { --accent: #102030; --danger: #405060; }
                /* nana-stat is only mentioned */
                nana-badge[data-variant=\"danger\"][part=\"surface\"] { background-color: #abcdef; }
                nana-badge[part=\"surface\"] { background-color: #ffffff; }"
                    .to_vec(),
            )],
        );
        let skin = load_dir(tmp.path()).unwrap().skin;
        assert_eq!(fill(&skin, "default"), "#ffffff");
        assert_eq!(fill(&skin, "accent"), "#102030");
        assert_eq!(fill(&skin, "danger"), "#abcdef");
        assert_eq!(
            crate::skin_kit::provided_components(&skin),
            [KitComponent::NanaBadge]
        );
    }
}
