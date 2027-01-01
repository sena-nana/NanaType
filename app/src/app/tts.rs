//! Reading lines aloud: thin application adapter connecting [`Narrator`] and
//! lazy OS speech synthesis to application settings, commands, and notices.

use super::App;
use crate::msg::{Msg, TtsMsg};
use nanatype_core::Cmd;
use nanatype_model::{Document, Line};
use nanatype_settings::TtsSettings;
use nanatype_tts::{Event, PacingAction, Speak, Tts, VoiceConfig};
use std::sync::Arc;

pub use nanatype_tts::Narrator;

fn voice_config(tts: &TtsSettings) -> VoiceConfig<'_> {
    VoiceConfig {
        enabled: tts.enabled,
        voice: tts.voice.as_deref(),
        rate: tts.rate,
        volume: tts.volume,
        chat: tts.chat,
        pace_typing: tts.pace_typing,
    }
}

fn pacing_cmd(action: PacingAction) -> Cmd {
    match action {
        PacingAction::Reached { line, through } => Cmd::SpeechReached { line, through },
        PacingAction::Ended(line) => Cmd::SpeechEnded(line),
    }
}

/// The system engine, started the first time something is said. Voices it
/// synthesizes to sound play through the app's own output.
pub struct Lazy {
    tts: Option<Tts>,
    post: Arc<dyn Fn(Msg) + Send + Sync>,
    audio: nanatype_audio::AudioHandle,
}

impl Lazy {
    pub fn new(
        post: impl Fn(Msg) + Send + Sync + 'static,
        audio: nanatype_audio::AudioHandle,
    ) -> Self {
        Self {
            tts: None,
            post: Arc::new(post),
            audio,
        }
    }

    fn get(&mut self) -> &mut Tts {
        self.tts.get_or_insert_with(|| {
            let post = self.post.clone();
            Tts::with_audio(
                move |e| post(Msg::Tts(TtsMsg::Event(e))),
                self.audio.clone(),
            )
        })
    }

    pub fn request_voices(&mut self) {
        self.get().request_voices();
    }
}

impl Speak for Lazy {
    fn speak(&mut self, text: &str, voice: Option<&str>, rate: f32, volume: f32) -> u64 {
        self.get().speak(text, voice, rate, volume)
    }

    fn stop(&mut self) {
        if let Some(tts) = &mut self.tts {
            tts.stop();
        }
    }
}

impl App {
    pub(super) fn silence_tts(&mut self) {
        if let Some(line) = self.session.tts.silence() {
            self.run(Cmd::SpeechEnded(line));
        }
    }

    /// The display started `line`.
    pub(super) fn tts_line(&mut self, line: &Line) {
        let s = &self.settings;
        let config = voice_config(&s.tts);
        let characters: Vec<(&str, Option<&str>)> = s
            .general
            .characters
            .iter()
            .map(|c| (c.name.as_str(), c.voice.as_deref()))
            .collect();
        self.session
            .tts
            .line_started_for(&config, &characters, Some(s.general.character), line);
        if nanatype_tts::Tts::available() && self.session.tts.paces(line.id) {
            self.run(Cmd::SpeechPaced(line.id));
        }
    }

    pub(super) fn tts_chat(&mut self, doc: &Document) {
        let config = voice_config(&self.settings.tts);
        self.session.tts.chat(&config, doc);
    }

    pub(super) fn tts_msg(&mut self, msg: TtsMsg) {
        match msg {
            TtsMsg::Event(Event::Voices(voices)) => self.ui.media.tts_voices.set(Arc::new(voices)),
            TtsMsg::Event(event) => {
                if let Event::Error { message, .. } = &event {
                    let msg = self
                        .ui
                        .tr("tts-error", &[("message", message.as_str().into())]);
                    self.notice(msg, true);
                }
                if let Some(action) = self.session.tts.pace(&event) {
                    self.run(pacing_cmd(action));
                }
                if self.settings.tts.enabled
                    && let Some(chars) = self.session.tts.word_chars(&event)
                {
                    self.integrations.bridge.word(chars);
                }
                // Switched off mid-line, the mouth still closes.
                if let Some(speaking) = self.session.tts.event(&event)
                    && (self.settings.tts.enabled || !speaking)
                {
                    self.bridge_speaking(speaking);
                }
            }
            TtsMsg::Refresh => self.session.tts.engine.request_voices(),
            TtsMsg::Test(character) => {
                let s = &self.settings;
                let voice = character
                    .and_then(|i| s.general.characters.get(i))
                    .and_then(|c| c.voice.clone())
                    .or_else(|| s.tts.voice.clone());
                let text = self.ui.now_t("tts-sample");
                let (rate, volume) = (s.tts.rate, s.tts.volume);
                self.silence_tts();
                self.session
                    .tts
                    .engine
                    .speak(&text, voice.as_deref(), rate, volume);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nanatype_model::LineId;
    use nanatype_settings::Character;

    #[test]
    fn settings_and_pacing_actions_adapt_to_core_cmds() {
        let settings = TtsSettings {
            enabled: true,
            voice: Some("default".into()),
            rate: 1.25,
            volume: 0.8,
            chat: true,
            pace_typing: true,
        };
        let cfg = voice_config(&settings);
        assert!(cfg.enabled);
        assert_eq!(cfg.voice, Some("default"));
        assert_eq!(cfg.rate, 1.25);
        assert_eq!(cfg.volume, 0.8);
        assert!(cfg.chat);
        assert!(cfg.pace_typing);

        let chars = [Character {
            name: "Nana".into(),
            voice: Some("kyoko".into()),
            ..Default::default()
        }];
        let pairs: Vec<_> = chars
            .iter()
            .map(|c| (c.name.as_str(), c.voice.as_deref()))
            .collect();
        assert_eq!(pairs, [("Nana", Some("kyoko"))]);

        let id = LineId::next();
        assert_eq!(
            pacing_cmd(PacingAction::Reached {
                line: id,
                through: 3
            }),
            Cmd::SpeechReached {
                line: id,
                through: 3
            }
        );
        assert_eq!(pacing_cmd(PacingAction::Ended(id)), Cmd::SpeechEnded(id));
    }
}
