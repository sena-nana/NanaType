//! The host's baseline for the Skin Kit: the structure of every component and
//! the look of its `variant` prop.
//!
//! [`kit_variants`] is an ordinary unlayered sheet that comes before the
//! package closure. `kit_base.ntcss` gives spacing, type roles and line
//! heights, so a skin only writes what sets it apart: its plain part rules
//! have the same specificity and win by order. Templates may also pass
//! `variant="accent"` to any skin, so every skin needs an answer: those
//! selectors carry one attribute more than a skin's plain part rules and so
//! refine them, while a skin that writes its own `[data-variant="accent"]`
//! rule wins by order.

use std::fmt::Write as _;
use std::sync::Arc;

use nanatype_style::StyleSourceFile;
use nanatype_template::KitComponent;

/// Diagnostic file name of the generated sheet. It carries no resources.
const KIT_VARIANTS_FILE: &str = "kit-variants.ntcss";

/// One rule per component part, each naming a single tag.
const KIT_BASE: &str = include_str!("kit_base.ntcss");

/// The baseline for the components `sources` style. The others stay without
/// rules, since having one is what makes a skin provide a component.
pub(crate) fn kit_variants(sources: &[StyleSourceFile]) -> Option<StyleSourceFile> {
    let authored: Vec<String> = sources.iter().map(|s| without_comments(&s.css)).collect();
    let mut styled: Vec<KitComponent> = KitComponent::ALL
        .into_iter()
        .filter(|component| {
            authored
                .iter()
                .any(|css| names_tag(css, component.css_tag_name()))
        })
        .collect();
    let mut css = base_rules(&styled);
    // A meter's fill already is the accent.
    styled.retain(|component| *component != KitComponent::NanaProgress);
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

/// The rules of [`KIT_BASE`] for the components in `styled`.
fn base_rules(styled: &[KitComponent]) -> String {
    without_comments(KIT_BASE)
        .split_inclusive('}')
        .filter(|rule| {
            styled
                .iter()
                .any(|component| names_tag(rule, component.css_tag_name()))
        })
        .collect()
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
    fn the_base_reaches_only_styled_components_and_yields_to_the_skin() {
        let rules = base_rules(&[KitComponent::NanaCard]);
        assert!(rules.contains("nana-card[part=\"title\"]"));
        assert!(!rules.contains("nana-badge"));
        assert_eq!(
            base_rules(&KitComponent::ALL).matches('{').count(),
            KIT_BASE.matches('{').count(),
            "every base rule names a component"
        );

        let tmp = tempfile::tempdir().unwrap();
        write_skin(
            tmp.path(),
            "[meta]\nid='base'\n",
            &[(
                "skin.ntcss",
                b"nana-card { padding: 1px; } nana-badge[part=\"surface\"] { color: #fff; }"
                    .to_vec(),
            )],
        );
        let skin = load_dir(tmp.path()).unwrap().skin;
        let padding = |tag: &str| {
            let size = [200.0, 40.0];
            let states = host_part_states(size, false, []);
            resolve_host_part_style(&skin, tag, "root", states, size, false)
                .padding()
                .map(|edges| edges.to_ltrb())
        };
        assert_eq!(padding("nana-card"), Some([1.0; 4]));
        assert_eq!(padding("nana-badge"), Some([8.0, 3.0, 8.0, 3.0]));
        assert_eq!(padding("nana-stat"), None);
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
