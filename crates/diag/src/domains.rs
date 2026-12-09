//! Event domains. NanaUI keeps `0x0000..=0x00FF`; applications start at
//! `0x0100`. An event's name starts with its domain's prefix.

use nana_diagnostics::Domain;

pub const APP: Domain = Domain(0x0100);
pub const SETTINGS: Domain = Domain(0x0101);
/// Spout, Syphon, OBS and VTube Studio.
pub const OUTPUT: Domain = Domain(0x0102);
pub const CHAT: Domain = Domain(0x0103);
/// Twitch live chat. The numeric id remains stable for existing logs.
pub const TWITCH: Domain = Domain(0x0107);
pub const PLUGINS: Domain = Domain(0x0109);
/// What plugins write with `nana.log`.
pub const PLUGIN_LOG: Domain = Domain(0x010A);
pub const UPDATE: Domain = Domain(0x010B);
// 0x0108 (`p2p.`), 0x010C (`steam.`) and 0x0110 (`editor.`) are reserved.
pub const STICKERS: Domain = Domain(0x010D);
pub const SKIN: Domain = Domain(0x010E);
pub const AUDIO: Domain = Domain(0x010F);
pub const SPEECH: Domain = Domain(0x0111);
pub const BLIVE: Domain = Domain(0x0112);
pub const OBS: Domain = Domain(0x0113);
pub const BRIDGE: Domain = Domain(0x0114);
pub const TTS: Domain = Domain(0x0115);
pub const LYRICS: Domain = Domain(0x0116);
/// Dependencies' `log` / `tracing` output.
pub const EXTERNAL: Domain = Domain(0x01F0);

/// Every domain with the name prefix of its events.
pub const ALL: &[(Domain, &str)] = &[
    (APP, "app."),
    (SETTINGS, "settings."),
    (OUTPUT, "output."),
    (CHAT, "chat."),
    (TWITCH, "twitch."),
    (PLUGINS, "plugins."),
    (PLUGIN_LOG, "plugin_log."),
    (UPDATE, "update."),
    (STICKERS, "stickers."),
    (SKIN, "skin."),
    (AUDIO, "audio."),
    (SPEECH, "speech."),
    (BLIVE, "blive."),
    (OBS, "obs."),
    (BRIDGE, "bridge."),
    (TTS, "tts."),
    (LYRICS, "lyrics."),
    (EXTERNAL, "external."),
];

/// The name prefix of `domain`'s events, if it is one of NanaType's.
pub fn prefix(domain: Domain) -> Option<&'static str> {
    ALL.iter().find(|(d, _)| *d == domain).map(|(_, p)| *p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn domains_are_application_range_and_unique() {
        for (i, (domain, prefix)) in ALL.iter().enumerate() {
            assert!(domain.0 >= Domain::APPLICATION_MIN, "{prefix}");
            assert!(prefix.ends_with('.'), "{prefix}");
            for (other, other_prefix) in &ALL[i + 1..] {
                assert_ne!(domain, other, "{prefix} / {other_prefix}");
                assert_ne!(prefix, other_prefix);
            }
        }
    }
}
