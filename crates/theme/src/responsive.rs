//! Declarative dialogue layout. Resolution never changes text, history or playback.
use crate::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DialogueLayout {
    pub padding: Option<[f32; 4]>,
    #[serde(rename = "box")]
    pub box_: Option<BoxSpec>,
    pub nameplate: Option<NameplateSpec>,
    pub portrait: Option<PortraitSpec>,
    #[serde(rename = "continue")]
    pub continue_: Option<ContinueSpec>,
    pub decor: Option<Vec<DecorSpec>>,
    pub shader_effects: Option<Vec<ShaderEffect>>,
}
impl DialogueLayout {
    pub(crate) fn apply_to(&self, d: &mut Dialogue) {
        macro_rules! set { ($($field:ident),*) => { $(if let Some(v) = &self.$field { d.$field = v.clone(); })* }; }
        set!(
            padding,
            box_,
            nameplate,
            portrait,
            continue_,
            decor,
            shader_effects
        );
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DialogueLayoutRule {
    pub max_width: f32,
    pub max_height: f32,
    /// None matches either orientation. Both size conditions must match.
    pub portrait: Option<bool>,
    pub layout: DialogueLayout,
}
impl Default for DialogueLayoutRule {
    fn default() -> Self {
        Self {
            max_width: 8192.0,
            max_height: 8192.0,
            portrait: None,
            layout: Default::default(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ResponsiveDialogue {
    pub landscape: DialogueLayout,
    pub portrait: DialogueLayout,
    #[serde(default)]
    pub single_line: DialogueLayout,
    /// Applied in declaration order after the orientation variant.
    pub rules: Vec<DialogueLayoutRule>,
}
impl ResponsiveDialogue {
    pub fn layouts_mut(&mut self) -> impl Iterator<Item = &mut DialogueLayout> {
        [
            &mut self.landscape,
            &mut self.portrait,
            &mut self.single_line,
        ]
        .into_iter()
        .chain(self.rules.iter_mut().map(|r| &mut r.layout))
    }
    pub fn layouts(&self) -> impl Iterator<Item = &DialogueLayout> {
        [&self.landscape, &self.portrait, &self.single_line]
            .into_iter()
            .chain(self.rules.iter().map(|r| &r.layout))
    }
}

/// Lightweight resolved dialogue and ornament layout without cloning the full
/// [`Skin`] or its GPU assets.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedDialogue {
    pub dialogue: Dialogue,
    /// Original declaration indices after responsive visibility filtering.
    pub decor_indices: Vec<usize>,
    pub portrait: bool,
}

impl ResolvedDialogue {
    /// Full authored dialogue artwork, either a static plate or a live effect.
    pub fn has_dialogue_artwork(&self) -> bool {
        self.dialogue
            .box_
            .frame
            .as_ref()
            .is_some_and(|f| !f.layout_inset)
            || self.has_shader_artwork()
    }

    /// Whether a `ShaderTarget::Artwork` layer owns the dialogue box canvas.
    pub fn has_shader_artwork(&self) -> bool {
        self.dialogue
            .shader_effects
            .iter()
            .any(|e| e.target == crate::ShaderTarget::Artwork)
    }
}

pub fn dialogue_is_portrait(skin: &Skin, [w, h]: [f32; 2]) -> bool {
    skin.dialogue.responsive.is_some() && w > 0.0 && h > w
}

impl Skin {
    /// Resolve dialogue layout and responsive ornaments for `size` without
    /// cloning the full [`Skin`], [`History`], or GPU shader/material payloads.
    pub fn resolve_dialogue(&self, (w, h): (f32, f32)) -> ResolvedDialogue {
        let single_line = self.dialogue.overflow.unwrapped();
        let portrait = dialogue_is_portrait(self, [w, h]);
        let mut d = self.dialogue.clone();
        if single_line {
            d.nameplate.visible = false;
            d.portrait.visible = false;
            d.reply.visible = false;
        }
        let Some(spec) = &self.dialogue.responsive else {
            let decor_indices = if single_line {
                let mut indices = Vec::with_capacity(d.decor.len());
                let mut idx = 0;
                d.decor.retain(|v| {
                    let keep = v.when != DecorWhen::Speaker;
                    if keep {
                        indices.push(idx);
                    }
                    idx += 1;
                    keep
                });
                indices
            } else {
                (0..d.decor.len()).collect()
            };
            return ResolvedDialogue {
                dialogue: d,
                decor_indices,
                portrait: false,
            };
        };
        if single_line {
            spec.single_line.apply_to(&mut d);
            d.nameplate.visible = false;
            d.portrait.visible = false;
            d.reply.visible = false;
        } else {
            if portrait {
                spec.portrait.apply_to(&mut d);
            } else {
                spec.landscape.apply_to(&mut d);
            }
            for rule in &spec.rules {
                if w <= rule.max_width
                    && h <= rule.max_height
                    && rule.portrait.is_none_or(|v| v == portrait)
                {
                    rule.layout.apply_to(&mut d);
                }
            }
        }
        let user_scale = self.decor_scale.unwrap_or(1.0);
        let retain_decor = |v: &DecorSpec| {
            (!single_line || v.when != DecorWhen::Speaker)
                && v.min_window.is_none_or(|[mw, mh]| w >= mw && h >= mh)
        };
        let decor_indices = d
            .decor
            .iter()
            .enumerate()
            .filter(|(_, v)| retain_decor(v))
            .map(|(i, _)| i)
            .collect();
        // Nine-slice corners shrink uniformly only when their opposing cuts cannot fit.
        if let Some(frame) = &mut d.box_.frame {
            let [t, r, b, l] = frame.slice.map(|v| v as f32);
            let scale = (w / (r + l).max(1.0))
                .min(h / (t + b).max(1.0))
                .min(frame.scale);
            frame.scale = scale.max(0.001);
        }
        d.decor.retain(retain_decor);
        for dec in &mut d.decor {
            let fitted_inset = dec.inset.filter(|_| dec.fitted_inset());
            // A sized ornament arrives already scaled, so its cap grows with it;
            // one fitted to the window is scaled after the fit.
            let (cap_scale, fit_scale) = if fitted_inset.is_some() {
                (1.0, user_scale)
            } else {
                (user_scale, 1.0)
            };
            let [mut dw, mut dh] = std::array::from_fn(|i| match dec.size[i] {
                Len::Px(v) => v,
                Len::Percent(v) => v * 0.01 * [w, h][i],
            });
            if let Some([t, r, b, l]) = fitted_inset {
                dw = (w - l - r).max(0.0);
                dh = (h - t - b).max(0.0);
            }
            if let Some(ratio) = dec.aspect_ratio {
                if dw / dh.max(0.001) > ratio {
                    dw = dh * ratio;
                } else {
                    dh = dw / ratio;
                }
            }
            if let Some([fw, fh]) = dec.max_fraction {
                let factor = (w * fw * cap_scale / dw.max(0.001))
                    .min(h * fh * cap_scale / dh.max(0.001))
                    .min(1.0);
                dw *= factor;
                dh *= factor;
            }
            dw *= fit_scale;
            dh *= fit_scale;
            dec.size = [Len::Px(dw), Len::Px(dh)];
            if let Some([t, r, b, l]) = fitted_inset {
                dec.anchor = Anchor::TopLeft;
                dec.offset = [l + ((w - l - r) - dw) * 0.5, t + ((h - t - b) - dh) * 0.5];
                dec.inset = None;
            }
        }
        ResolvedDialogue {
            dialogue: d,
            decor_indices,
            portrait,
        }
    }
}

/// Size is the actual client area, before the settings preview's paint transform.
pub fn layout_dialogue(skin: &Skin, [w, h]: [f32; 2]) -> Skin {
    let mut result = skin.clone();
    let single_line = skin.dialogue.overflow.unwrapped();
    let d = &mut result.dialogue;
    if let Some(spec) = &skin.dialogue.responsive {
        if single_line {
            spec.single_line.apply_to(d);
        } else {
            let portrait = dialogue_is_portrait(skin, [w, h]);
            if portrait {
                spec.portrait.apply_to(d);
            } else {
                spec.landscape.apply_to(d);
            }
            for rule in &spec.rules {
                if w <= rule.max_width
                    && h <= rule.max_height
                    && rule.portrait.is_none_or(|v| v == portrait)
                {
                    rule.layout.apply_to(d);
                }
            }
        }
    }
    if single_line {
        d.nameplate.visible = false;
        d.portrait.visible = false;
        d.reply.visible = false;
        d.decor.retain(|v| v.when != DecorWhen::Speaker);
    }
    result
}

pub fn responsive_dialogue(skin: &Skin, [w, h]: [f32; 2]) -> Skin {
    let mut result = skin.clone();
    if skin.dialogue.responsive.is_none() && !skin.dialogue.overflow.unwrapped() {
        return result;
    }
    let resolved = skin.resolve_dialogue((w, h));
    result.dialogue = resolved.dialogue;
    result.decor_indices = resolved.decor_indices;
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_builtin_has_independent_portrait_and_compact_compositions() {
        let registry = SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        assert!(registry.entries().len() >= 25);
        for entry in registry.entries() {
            let loaded = registry.load(&entry.id).unwrap();
            let skin = &loaded.skin;
            assert!(skin.dialogue.responsive.is_some(), "{}", entry.id);
            for size in [
                [920., 220.],
                [300., 1200.],
                [800., 2400.],
                [160., 96.],
                [8192., 8192.],
                [1200., 120.],
            ] {
                let resolved = responsive_dialogue(skin, size);
                assert_eq!(resolved.history, skin.history);
                assert_eq!(resolved.dialogue.text, skin.dialogue.text);
                if size == [160., 96.] || size == [1200., 120.] {
                    assert_eq!(
                        resolved.dialogue.box_.margin, [0.; 4],
                        "compact outer margins consume the text area: {}",
                        entry.id
                    );
                }
                if size[1] > size[0] {
                    assert!(
                        resolved
                            .dialogue
                            .box_
                            .frame
                            .as_ref()
                            .is_none_or(|f| !f.fill),
                        "portrait stretched plate: {}",
                        entry.id
                    );
                    if resolved.dialogue.nameplate.visible {
                        assert_eq!(
                            resolved.dialogue.nameplate.anchor,
                            Anchor::TopRight,
                            "{} {size:?}",
                            entry.id
                        );
                    }
                }
                for d in &resolved.dialogue.decor {
                    if let Some(ratio) = d.aspect_ratio {
                        let [Len::Px(w), Len::Px(h)] = d.size else {
                            panic!("unresolved ornament")
                        };
                        assert!((w / h.max(0.001) - ratio).abs() < 0.001, "{}", entry.id);
                    }
                }
            }
            assert!(!dialogue_is_portrait(skin, [400., 400.]));
            assert!(dialogue_is_portrait(skin, [400., 401.]));
        }
    }
    #[test]
    fn every_builtin_has_single_line_composition() {
        let registry = SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        for entry in registry.entries() {
            let mut skin = registry.load(&entry.id).unwrap().skin;
            std::sync::Arc::make_mut(&mut skin).dialogue.overflow =
                nanatype_model::Overflow::Ticker;
            for size in [[1200., 62.], [920., 230.], [300., 240.], [160., 96.]] {
                let resolved = skin.resolve_dialogue((size[0], size[1]));
                let d = &resolved.dialogue;
                assert!(
                    !d.nameplate.visible,
                    "{} {size:?}: nameplate visible",
                    entry.id
                );
                assert!(
                    !d.portrait.visible,
                    "{} {size:?}: portrait visible",
                    entry.id
                );
                assert!(!d.reply.visible, "{} {size:?}: reply visible", entry.id);
                assert!(
                    d.decor.iter().all(|dec| dec.when != DecorWhen::Speaker),
                    "{} {size:?}: speaker decor remained",
                    entry.id
                );
                assert!(
                    d.box_.frame.as_ref().is_none_or(|f| !f.fill),
                    "{} {size:?}: single-line kept filled frame",
                    entry.id
                );
                assert_eq!(
                    d.box_.margin, [0.; 4],
                    "{} {size:?}: single-line kept outer box margin",
                    entry.id
                );
                assert!(
                    d.padding[1] <= 24.0
                        && d.padding[3] <= 24.0
                        && d.padding[0] <= 48.0
                        && d.padding[2] <= 56.0,
                    "{} {size:?}: padding not compact single-line: {:?}",
                    entry.id,
                    d.padding
                );
                if skin.has_dialogue_artwork() {
                    let has_static_artwork = d.shader_effects.iter().any(|e| {
                        e.target == ShaderTarget::Artwork
                            && skin
                                .shaders
                                .get(&e.shader)
                                .is_some_and(|s| s.static_fallback)
                            && skin.shader_programs.contains_key(&e.shader)
                    });
                    let has_box_material = d.box_.shape.material.is_some();
                    assert!(
                        has_static_artwork || has_box_material,
                        "{} {size:?}: single-line dropped authored frame without static artwork or box material",
                        entry.id
                    );
                }
            }
        }
    }

    #[test]
    fn single_line_enforces_invariants_without_responsive_and_syncs_decor_indices() {
        let mut skin = Skin::default();
        skin.dialogue.overflow = nanatype_model::Overflow::Ticker;
        skin.dialogue.nameplate.visible = true;
        skin.dialogue.portrait.visible = true;
        skin.dialogue.reply.visible = true;
        skin.dialogue.decor = vec![
            DecorSpec {
                when: DecorWhen::Speaker,
                ..Default::default()
            },
            DecorSpec {
                when: DecorWhen::Always,
                ..Default::default()
            },
            DecorSpec {
                when: DecorWhen::Speaker,
                ..Default::default()
            },
            DecorSpec {
                when: DecorWhen::Display,
                ..Default::default()
            },
        ];
        let resolved = skin.resolve_dialogue((920., 230.));
        assert!(!resolved.dialogue.nameplate.visible);
        assert!(!resolved.dialogue.portrait.visible);
        assert!(!resolved.dialogue.reply.visible);
        assert_eq!(resolved.dialogue.decor.len(), 2);
        assert_eq!(resolved.decor_indices, vec![1, 3]);
        assert!(
            resolved
                .dialogue
                .decor
                .iter()
                .all(|d| d.when != DecorWhen::Speaker)
        );

        let laid_out = layout_dialogue(&skin, [920., 230.]);
        assert!(!laid_out.dialogue.nameplate.visible);
        assert!(!laid_out.dialogue.portrait.visible);
        assert!(!laid_out.dialogue.reply.visible);
        assert_eq!(laid_out.dialogue.decor.len(), 2);
    }

    #[test]
    fn portrait_and_narrow_keep_authored_prints_without_inventing_replacement_motifs() {
        let registry = SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        for entry in registry.entries() {
            let skin = registry.load(&entry.id).unwrap().skin;
            for size in [[300., 1200.], [300., 240.], [160., 96.]] {
                let resolved = responsive_dialogue(&skin, size);
                if skin.has_dialogue_artwork() {
                    assert!(
                        resolved.dialogue.shader_effects.iter().any(|e| {
                            e.target == ShaderTarget::Artwork
                                && resolved.shaders[&e.shader].static_fallback
                                && resolved.shader_programs.contains_key(&e.shader)
                        }),
                        "{} {size:?}: authored material was replaced by a plain surface",
                        entry.id
                    );
                }
                for decor in &resolved.dialogue.decor {
                    if let Some(motif) = decor.motif {
                        assert!(
                            skin.dialogue.decor.iter().any(|d| d.motif == Some(motif)),
                            "{} {size:?}: invented generic replacement motif",
                            entry.id
                        );
                    }
                }
            }
        }
    }

    /// The sizes that exercise every rule of `skin`: common shapes plus each
    /// rule's boundary and the first size past it on either axis.
    fn probe_sizes(skin: &Skin) -> Vec<[f32; 2]> {
        let mut sizes = vec![
            [1920., 1080.],
            [920., 220.],
            [600., 600.],
            [400., 400.],
            [400., 401.],
            [240., 700.],
            [300., 1200.],
            [800., 2400.],
            [160., 96.],
            [1200., 120.],
            [8192., 8192.],
        ];
        for rule in skin.dialogue.responsive.iter().flat_map(|r| &r.rules) {
            let [w, h] = [rule.max_width, rule.max_height];
            for size in [[w, h], [w + 1., h], [w, h + 1.], [w, w + 1.], [h + 1., h]] {
                let size = size.map(|v| v.clamp(1., 8192.));
                if !sizes.contains(&size) {
                    sizes.push(size);
                }
            }
        }
        sizes
    }

    /// Guards the manifest format, not the designs: regenerating or reformatting
    /// the built-in skins must not change what any of them resolves to. After an
    /// intentional design change run with `NANATYPE_BLESS=1` to rewrite it.
    #[test]
    fn builtin_responsive_layouts_resolve_to_the_recorded_dialogues() {
        let fixture = concat!(env!("CARGO_MANIFEST_DIR"), "/src/responsive_baseline.txt");
        let registry = SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        let mut actual = String::new();
        for entry in registry.entries() {
            let skin = registry.load(&entry.id).unwrap().skin;
            let mut hasher = blake3::Hasher::new();
            for size in probe_sizes(&skin) {
                let mut dialogue = responsive_dialogue(&skin, size).dialogue;
                dialogue.responsive = None;
                hasher.update(format!("{size:?}\n").as_bytes());
                hasher.update(toml::to_string(&dialogue).unwrap().as_bytes());
            }
            let hash = hasher.finalize().to_hex();
            actual.push_str(&format!("{} {}\n", entry.id, &hash[..16]));
        }
        if std::env::var_os("NANATYPE_BLESS").is_some() {
            std::fs::write(fixture, &actual).unwrap();
        }
        // Git may check this text fixture out with CRLF on Windows; hashes
        // still compare verbatim, independently of the checkout's line endings.
        let expected = std::fs::read_to_string(fixture)
            .unwrap_or_default()
            .replace("\r\n", "\n");
        assert_eq!(
            actual, expected,
            "a built-in skin resolves differently; NANATYPE_BLESS=1 after a deliberate change"
        );
    }

    #[test]
    fn legacy_skins_are_unchanged_and_layout_rules_are_ordered() {
        let mut skin = Skin::default();
        assert_eq!(responsive_dialogue(&skin, [160., 1200.]), skin);
        assert!(!dialogue_is_portrait(&skin, [160., 1200.]));
        skin.dialogue.responsive = Some(ResponsiveDialogue {
            portrait: DialogueLayout {
                padding: Some([24.; 4]),
                ..Default::default()
            },
            rules: vec![DialogueLayoutRule {
                max_width: 200.,
                layout: DialogueLayout {
                    padding: Some([8.; 4]),
                    ..Default::default()
                },
                ..Default::default()
            }],
            ..Default::default()
        });
        assert_eq!(
            responsive_dialogue(&skin, [300., 1200.]).dialogue.padding,
            [24.; 4]
        );
        assert_eq!(
            responsive_dialogue(&skin, [160., 1200.]).dialogue.padding,
            [8.; 4]
        );
    }

    #[test]
    fn resolve_dialogue_matches_full_clone_helper_and_tracks_decor_indices() {
        let registry = SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        for entry in registry.entries() {
            let skin = registry.load(&entry.id).unwrap().skin;
            for size in [[920., 220.], [300., 1200.], [160., 96.]] {
                let resolved = skin.resolve_dialogue((size[0], size[1]));
                let cloned = responsive_dialogue(&skin, size);
                assert_eq!(resolved.dialogue, cloned.dialogue, "{} {size:?}", entry.id);
                assert_eq!(
                    resolved.portrait,
                    size[1] > size[0],
                    "{} {size:?}",
                    entry.id
                );
                assert_eq!(resolved.decor_indices.len(), resolved.dialogue.decor.len());
                assert!(
                    resolved.decor_indices.windows(2).all(|w| w[0] < w[1]),
                    "{} {size:?}",
                    entry.id
                );
            }
        }
    }
}
