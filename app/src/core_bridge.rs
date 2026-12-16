use nanatype_core::{Core, CoreConfig, DEFAULT_TYPING_VARIANTS, SkinCapabilities};
use nanatype_model::Entrance;
use nanatype_settings::Settings;
use nanatype_skin::PreparedSkin;

/// Brief post-lock glyph flash duration added to scramble entrances (`text_scramble.rs`).
const SCRAMBLE_FLASH_MS: u16 = 45;

pub fn skin_capabilities(skin: &PreparedSkin) -> SkinCapabilities {
    let mut typing_sound = skin.sounds.typing.rule(true);
    if skin.sounds.typing.files.is_empty() {
        typing_sound.variants = DEFAULT_TYPING_VARIANTS;
    }
    let r = &skin.dialogue.reveal;
    let exit_ms = r.scramble.as_ref().map(|s| s.exit_ms).or_else(|| {
        r.exit
            .as_ref()
            .filter(|e| e.ms > 0)
            .filter(|e| {
                e.material
                    .as_ref()
                    .is_some_and(|m| skin.material_programs.contains_key(m))
            })
            .map(|e| e.ms)
    });
    SkinCapabilities {
        pacing: skin.pacing(1.0, true, true),
        typing_sound,
        has_open_sound: skin.sounds.open.is_some(),
        has_advance_sound: skin.sounds.advance.is_some(),
        portrait_variants: skin.dialogue.portrait.variants.keys().cloned().collect(),
        overflow: skin.dialogue.overflow,
        overflow_auto_ms: skin.dialogue.overflow_auto_ms,
        default_entrance: Entrance {
            kind: r.entrance.kind,
            ms: r.entrance.ms,
        },
        exit_ms,
        scramble_intro_ms: r.scramble.as_ref().map(|s| s.entrance_ms),
        scramble_flash_ms: SCRAMBLE_FLASH_MS,
    }
}

pub fn core_from_settings(settings: &Settings, skin: &PreparedSkin) -> Core {
    Core::new(CoreConfig::from(settings), skin_capabilities(skin))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nanatype_core::Cmd;
    use nanatype_playback::WakeReason;
    use nanatype_skin::SkinRegistry;

    #[test]
    fn skin_capabilities_maps_scramble_flash_ms_and_core_builds() {
        let skin = SkinRegistry::new(None, env!("CARGO_PKG_VERSION"))
            .load("nanatype.machine_learning")
            .unwrap()
            .skin;
        let caps = skin_capabilities(&skin);
        assert_eq!(caps.scramble_flash_ms, SCRAMBLE_FLASH_MS);
        assert_eq!(caps.scramble_intro_ms, Some(140));
        assert_eq!(caps.exit_ms, Some(400));

        let mut core = core_from_settings(&Settings::default(), &skin);
        let fx = core.handle(Cmd::SendMarkup("A".into()), 1_000);
        let seg_end = fx
            .wakes
            .iter()
            .find(|w| w.reason == WakeReason::SegmentEnd)
            .expect("scramble schedules SegmentEnd wake");
        let fx2 = core.handle(
            Cmd::Wake {
                epoch: seg_end.epoch,
                reason: seg_end.reason,
            },
            seg_end.at_ms,
        );
        let settled = fx2
            .wakes
            .iter()
            .find(|w| w.reason == WakeReason::Settled)
            .expect("scramble entrance schedules Settled wake");
        assert_eq!(settled.at_ms, 1_000 + 185);
    }
}
