//! Declarative dialogue layout. Resolution never changes text, history or playback.
use crate::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DialogueLayout {
    pub nameplate: Option<NameplateSpec>,
    pub portrait: Option<PortraitSpec>,
    #[serde(rename = "continue")]
    pub continue_: Option<ContinueSpec>,
}
impl DialogueLayout {
    pub(crate) fn apply_to(&self, d: &mut Dialogue) {
        macro_rules! set { ($($field:ident),*) => { $(if let Some(v) = &self.$field { d.$field = v.clone(); })* }; }
        set!(nameplate, portrait, continue_);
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

/// Lightweight resolved dialogue layout without cloning the full
/// [`Skin`] or its GPU assets.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedDialogue {
    pub dialogue: Dialogue,
    pub portrait: bool,
}

pub fn dialogue_is_portrait(skin: &Skin, [w, h]: [f32; 2]) -> bool {
    skin.dialogue.responsive.is_some() && w > 0.0 && h > w
}

impl Skin {
    /// The manifest's layout for a window of `size`; its look is
    /// [`PreparedSkin::resolve_dialogue`]'s.
    pub(crate) fn dialogue_layout(&self, (w, h): (f32, f32)) -> ResolvedDialogue {
        let single_line = self.dialogue.overflow.unwrapped();
        let portrait = dialogue_is_portrait(self, [w, h]);
        let mut d = self.dialogue.clone();
        if single_line {
            d.nameplate.visible = false;
            d.portrait.visible = false;
            d.reply.visible = false;
        }
        let Some(spec) = &self.dialogue.responsive else {
            return ResolvedDialogue {
                dialogue: d,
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
        ResolvedDialogue {
            dialogue: d,
            portrait,
        }
    }
}

/// Resolve which ornaments show on one concrete canvas, and their geometry
/// there: sizes in pixels, fitted insets, and the user's `decor_scale`.
pub fn resolve_decor_list(
    decor: &mut Vec<DecorSpec>,
    (w, h): (f32, f32),
    decor_scale: Option<f32>,
    single_line: bool,
) {
    let user_scale = decor_scale.unwrap_or(1.0);
    decor.retain(|v| {
        (!single_line || v.when != DecorWhen::Speaker)
            && v.min_window.is_none_or(|[mw, mh]| w >= mw && h >= mh)
    });
    for dec in decor {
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
        if let Some(ins) = fitted_inset {
            dw = (w - ins.left - ins.right).max(0.0);
            dh = (h - ins.top - ins.bottom).max(0.0);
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
        if let Some(ins) = fitted_inset {
            dec.anchor = Anchor::TopLeft;
            dec.offset = [
                ins.left + ((w - ins.left - ins.right) - dw) * 0.5,
                ins.top + ((h - ins.top - ins.bottom) - dh) * 0.5,
            ];
            dec.inset = None;
        }
    }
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
                let resolved = skin.resolve_dialogue((size[0], size[1]));
                assert_eq!(resolved.dialogue.text, skin.dialogue.text);
                if size == [160., 96.] || size == [1200., 120.] {
                    assert_eq!(
                        resolved.dialogue.box_.margin,
                        Edges::ZERO,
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
                    d.box_.frame.as_ref().is_none_or(|f| !f.fill),
                    "{} {size:?}: single-line kept filled frame",
                    entry.id
                );
                assert_eq!(
                    d.box_.margin,
                    Edges::ZERO,
                    "{} {size:?}: single-line kept outer box margin",
                    entry.id
                );
                assert!(
                    d.padding.top <= 24.0
                        && d.padding.bottom <= 24.0
                        && d.padding.left <= 48.0
                        && d.padding.right <= 56.0,
                    "{} {size:?}: padding not compact single-line: {:?}",
                    entry.id,
                    d.padding
                );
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
            let mut dialogue_hasher = blake3::Hasher::new();
            for size in probe_sizes(&skin) {
                let mut dialogue = skin.resolve_dialogue((size[0], size[1])).dialogue;
                dialogue.responsive = None;
                dialogue_hasher.update(format!("{size:?}\n").as_bytes());
                dialogue_hasher.update(toml::to_string(&dialogue).unwrap().as_bytes());
            }
            let dialogue_hash = dialogue_hasher.finalize().to_hex();
            let history_hash =
                blake3::hash(toml::to_string(&skin.history).unwrap().as_bytes()).to_hex();
            let ds_hash = blake3::hash(
                toml::to_string(skin.effective_design_system())
                    .unwrap()
                    .as_bytes(),
            )
            .to_hex();
            actual.push_str(&format!(
                "{} {} {} {}\n",
                entry.id,
                &dialogue_hash[..16],
                &history_hash[..16],
                &ds_hash[..16],
            ));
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
    fn a_skin_without_layouts_is_unchanged_and_layout_rules_are_ordered() {
        let moved = |offset: [f32; 2]| DialogueLayout {
            nameplate: Some(NameplateSpec {
                offset,
                ..Default::default()
            }),
            ..Default::default()
        };
        let mut skin = Skin::default();
        assert_eq!(skin.dialogue_layout((160., 1200.)).dialogue, skin.dialogue);
        assert!(!dialogue_is_portrait(&skin, [160., 1200.]));
        skin.dialogue.responsive = Some(ResponsiveDialogue {
            portrait: moved([24., 0.]),
            rules: vec![DialogueLayoutRule {
                max_width: 200.,
                layout: moved([8., 0.]),
                ..Default::default()
            }],
            ..Default::default()
        });
        let offset = |size| skin.dialogue_layout(size).dialogue.nameplate.offset;
        assert_eq!(offset((300., 1200.)), [24., 0.]);
        assert_eq!(offset((160., 1200.)), [8., 0.]);
    }

    #[test]
    fn single_line_hides_the_speaker_without_a_responsive_table() {
        let mut skin = Skin::default();
        skin.dialogue.overflow = nanatype_model::Overflow::Ticker;
        skin.dialogue.nameplate.visible = true;
        skin.dialogue.portrait.visible = true;
        skin.dialogue.reply.visible = true;
        let d = skin.dialogue_layout((920., 230.)).dialogue;
        assert!(!d.nameplate.visible && !d.portrait.visible && !d.reply.visible);
    }

    #[test]
    fn ornaments_are_kept_scaled_and_fitted_for_the_canvas() {
        let speaker = DecorSpec {
            when: DecorWhen::Speaker,
            ..Default::default()
        };
        let wide_only = DecorSpec {
            min_window: Some([600., 100.]),
            ..Default::default()
        };
        let sized = DecorSpec {
            size: [Len::Percent(50.), Len::Px(400.)],
            aspect_ratio: Some(2.),
            max_fraction: Some([0.25, 1.]),
            ..Default::default()
        };
        let all = vec![speaker, wide_only, sized];
        let mut line = all.clone();
        resolve_decor_list(&mut line, (400., 200.), None, true);
        assert_eq!(line.len(), 1, "no speaker, no window wide enough");
        assert_eq!(line[0].size, [Len::Px(100.), Len::Px(50.)]);
        let mut wide = all;
        resolve_decor_list(&mut wide, (800., 200.), None, false);
        assert_eq!(wide.len(), 3);
        let mut fitted = vec![DecorSpec {
            inset: Some(Edges::all(10.)),
            aspect_ratio: Some(1.),
            ..Default::default()
        }];
        resolve_decor_list(&mut fitted, (400., 120.), Some(0.5), false);
        assert_eq!(fitted[0].size, [Len::Px(50.), Len::Px(50.)]);
        assert_eq!(fitted[0].offset, [175., 35.]);
    }

    #[test]
    fn resolve_dialogue_tracks_portrait() {
        let registry = SkinRegistry::new(None, env!("CARGO_PKG_VERSION"));
        for entry in registry.entries() {
            let skin = registry.load(&entry.id).unwrap().skin;
            for size in [[920., 220.], [300., 1200.], [160., 96.]] {
                let resolved = skin.resolve_dialogue((size[0], size[1]));
                assert_eq!(
                    resolved.portrait,
                    size[1] > size[0],
                    "{} {size:?}",
                    entry.id
                );
            }
        }
    }
}
