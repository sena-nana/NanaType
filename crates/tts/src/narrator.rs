//! Narration and typing-pacing policy over any [`Speak`] engine.

use crate::{Event, Speak, speakable, speakable_units};
use nanatype_model::{Document, Line, LineId};
use std::collections::{HashMap, HashSet};

/// Narrow voice configuration independent of application settings crates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VoiceConfig<'a> {
    pub enabled: bool,
    pub voice: Option<&'a str>,
    pub rate: f32,
    pub volume: f32,
    pub chat: bool,
    pub pace_typing: bool,
}

impl Default for VoiceConfig<'_> {
    fn default() -> Self {
        Self {
            enabled: false,
            voice: None,
            rate: 1.0,
            volume: 1.0,
            chat: false,
            pace_typing: false,
        }
    }
}

/// Action requested from the playback engine as speech advances or finishes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PacingAction {
    Reached { line: LineId, through: u32 },
    Ended(LineId),
}

/// What is said and when it stops, over any [`Speak`] engine.
pub struct Narrator<S: Speak> {
    pub engine: S,
    /// Utterances started and not finished.
    talking: HashSet<u64>,
    /// What each utterance says, while it is said (word sizes for the mouth).
    texts: HashMap<u64, String>,
    /// The line whose typing follows its voice.
    paced: Option<Paced>,
}

/// A line typed along with its utterance.
struct Paced {
    id: u64,
    line: LineId,
    /// The reveal unit of each byte of the spoken text.
    units: Vec<u32>,
}

impl<S: Speak> Narrator<S> {
    pub fn new(engine: S) -> Self {
        Self {
            engine,
            talking: HashSet::new(),
            texts: HashMap::new(),
            paced: None,
        }
    }

    /// A line began on the display (sent, from the queue or replayed): it
    /// cuts off what is being said and is read in its character's voice,
    /// preferring `active_index` when multiple `(name, voice)` pairs share the
    /// same speaker name.
    pub fn line_started_for(
        &mut self,
        config: &VoiceConfig<'_>,
        characters: &[(&str, Option<&str>)],
        active_index: Option<usize>,
        line: &Line,
    ) -> Option<u64> {
        if !config.enabled {
            return None;
        }
        self.engine.stop();
        self.paced = None;
        let (text, units) = speakable_units(&line.doc)?;
        let active_voice = active_index
            .and_then(|i| characters.get(i))
            .filter(|(name, _)| *name == line.speaker.name)
            .and_then(|(_, voice)| *voice);
        let voice = active_voice
            .or_else(|| {
                characters
                    .iter()
                    .find(|(name, _)| *name == line.speaker.name)
                    .and_then(|(_, voice)| *voice)
            })
            .or(config.voice);
        let id = self.engine.speak(&text, voice, config.rate, config.volume);
        self.texts.insert(id, text);
        if config.pace_typing {
            self.paced = Some(Paced {
                id,
                line: line.id,
                units,
            });
        }
        Some(id)
    }

    /// The line whose typing follows its voice, when that is `line`.
    pub fn paces(&self, line: LineId) -> bool {
        self.paced.as_ref().is_some_and(|p| p.line == line)
    }

    /// What the typewriter does about an engine event: type up to a spoken
    /// word, or on its own once the voice is over.
    pub fn pace(&mut self, event: &Event) -> Option<PacingAction> {
        let p = self.paced.as_ref()?;
        match *event {
            Event::Word { id, start, len } if id == p.id => {
                let end = (start + len.max(1)).min(p.units.len());
                let through = p.units.get(start..end)?.iter().max()? + 1;
                Some(PacingAction::Reached {
                    line: p.line,
                    through,
                })
            }
            Event::Finished(id) | Event::Error { id, .. } if id == p.id => {
                let line = p.line;
                self.paced = None;
                Some(PacingAction::Ended(line))
            }
            _ => None,
        }
    }

    /// How many characters a spoken word has, for the mouth.
    pub fn word_chars(&self, event: &Event) -> Option<usize> {
        let Event::Word { id, start, len } = *event else {
            return None;
        };
        let word = self.texts.get(&id)?.get(start..start + len)?;
        Some(word.chars().filter(|c| c.is_alphanumeric()).count().max(1))
    }

    /// Skip, clear or switching off: silence everything, returning any
    /// interrupted paced line so callers can release Core's speech wait.
    pub fn silence(&mut self) -> Option<LineId> {
        let line = self.paced.take().map(|p| p.line);
        self.engine.stop();
        line
    }

    /// A viewer's message reached the history; read after what is said.
    pub fn chat(&mut self, config: &VoiceConfig<'_>, doc: &Document) -> Option<u64> {
        if !(config.enabled && config.chat) {
            return None;
        }
        let text = speakable(doc)?;
        let id = self
            .engine
            .speak(&text, config.voice, config.rate, config.volume);
        self.texts.insert(id, text);
        Some(id)
    }

    /// Whether a voice is talking.
    pub fn speaking(&self) -> bool {
        !self.talking.is_empty()
    }

    /// An engine event. Returns the new talking state when it changed.
    pub fn event(&mut self, event: &Event) -> Option<bool> {
        let before = self.speaking();
        match event {
            Event::Started(id) => {
                self.talking.insert(*id);
            }
            Event::Finished(id) | Event::Error { id, .. } => {
                self.talking.remove(id);
                self.texts.remove(id);
            }
            Event::Word { .. } | Event::Voices(_) => {}
        }
        (self.speaking() != before).then_some(self.speaking())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nanatype_model::Speaker;

    #[derive(Debug, Clone, PartialEq)]
    enum Call {
        Speak(String, Option<String>),
        Stop,
    }

    #[derive(Default)]
    struct Fake {
        calls: Vec<Call>,
        next: u64,
    }

    impl Speak for Fake {
        fn speak(&mut self, text: &str, voice: Option<&str>, _: f32, _: f32) -> u64 {
            self.calls
                .push(Call::Speak(text.into(), voice.map(str::to_owned)));
            self.next += 1;
            self.next
        }

        fn stop(&mut self) {
            self.calls.push(Call::Stop);
        }
    }

    fn on() -> VoiceConfig<'static> {
        VoiceConfig {
            enabled: true,
            voice: Some("default"),
            ..VoiceConfig::default()
        }
    }

    fn characters() -> [(&'static str, Option<&'static str>); 2] {
        [("Nana", Some("kyoko")), ("Guest", None)]
    }

    fn line(speaker: &str, text: &str) -> Line {
        Line::new(
            Document::plain(text),
            Speaker {
                name: speaker.into(),
                ..Default::default()
            },
        )
    }

    fn speak(text: &str, voice: &str) -> Call {
        Call::Speak(text.into(), Some(voice.into()))
    }

    #[test]
    fn a_line_cuts_off_the_last_and_uses_its_characters_voice() {
        let mut n = Narrator::new(Fake::default());
        let chars = characters();
        n.line_started_for(&on(), &chars, None, &line("Nana", "こんにちは"));
        n.line_started_for(&on(), &chars, None, &line("Guest", "hello"));
        assert_eq!(
            n.engine.calls,
            [
                Call::Stop,
                speak("こんにちは", "kyoko"),
                Call::Stop,
                speak("hello", "default"),
            ]
        );
    }

    #[test]
    fn active_character_index_disambiguates_duplicate_speaker_names() {
        let mut n = Narrator::new(Fake::default());
        let chars = [("Twin", Some("voice-a")), ("Twin", Some("voice-b"))];
        n.line_started_for(&on(), &chars, Some(1), &line("Twin", "hi"));
        assert_eq!(n.engine.calls, [Call::Stop, speak("hi", "voice-b")]);
    }

    #[test]
    fn nothing_is_said_while_off_or_for_a_sticker() {
        let mut n = Narrator::new(Fake::default());
        let chars = characters();
        assert_eq!(
            n.line_started_for(&VoiceConfig::default(), &chars, None, &line("Nana", "hi")),
            None
        );
        assert!(n.engine.calls.is_empty());
        assert_eq!(
            n.line_started_for(&on(), &chars, None, &line("Nana", "……")),
            None
        );
        // The old line still stops: the display moved on.
        assert_eq!(n.engine.calls, [Call::Stop]);
    }

    #[test]
    fn skip_stops_and_replay_speaks_again() {
        let mut n = Narrator::new(Fake::default());
        let chars = characters();
        let first = line("Nana", "again");
        n.line_started_for(&on(), &chars, None, &first);
        n.silence();
        // A replay starts a new line with the same words.
        let replay = Line {
            id: LineId::next(),
            ..first
        };
        n.line_started_for(&on(), &chars, None, &replay);
        assert_eq!(
            n.engine.calls,
            [
                Call::Stop,
                speak("again", "kyoko"),
                Call::Stop,
                Call::Stop,
                speak("again", "kyoko"),
            ]
        );
    }

    #[test]
    fn chat_queues_only_when_asked() {
        let mut n = Narrator::new(Fake::default());
        let doc = Document::plain("gg");
        assert_eq!(n.chat(&on(), &doc), None);
        let all = VoiceConfig { chat: true, ..on() };
        assert!(n.chat(&all, &doc).is_some());
        assert_eq!(n.engine.calls, [speak("gg", "default")]);
    }

    #[test]
    fn paced_typing_follows_the_line_s_words_until_its_voice_ends() {
        let mut n = Narrator::new(Fake::default());
        let chars = characters();
        let paced = VoiceConfig {
            pace_typing: true,
            ..on()
        };
        // Units: 你 好 ， space w o r l d.
        let l = line("Nana", "你好， world");
        let id = n.line_started_for(&paced, &chars, None, &l).unwrap();
        assert!(n.paces(l.id));
        // "你好" is six bytes of "你好， world": through unit 2.
        let word = Event::Word {
            id,
            start: 0,
            len: 6,
        };
        assert_eq!(
            n.pace(&word),
            Some(PacingAction::Reached {
                line: l.id,
                through: 2
            })
        );
        assert_eq!(n.word_chars(&word), Some(2));
        let world = Event::Word {
            id,
            start: 10,
            len: 5,
        };
        assert!(matches!(
            n.pace(&world),
            Some(PacingAction::Reached { through: 9, .. })
        ));
        // Another utterance's words are not this line's.
        assert_eq!(
            n.pace(&Event::Word {
                id: id + 1,
                start: 0,
                len: 1
            }),
            None
        );
        assert_eq!(
            n.pace(&Event::Finished(id)),
            Some(PacingAction::Ended(l.id))
        );
        assert!(!n.paces(l.id));
        // Off, nothing is paced.
        let id = n.line_started_for(&on(), &chars, None, &l).unwrap();
        assert_eq!(
            n.pace(&Event::Word {
                id,
                start: 0,
                len: 6
            }),
            None
        );
    }

    #[test]
    fn talking_follows_started_and_finished() {
        let mut n = Narrator::new(Fake::default());
        assert_eq!(n.event(&Event::Started(1)), Some(true));
        assert_eq!(n.event(&Event::Started(2)), None);
        assert_eq!(n.event(&Event::Finished(1)), None);
        assert_eq!(
            n.event(&Event::Word {
                id: 2,
                start: 0,
                len: 1
            }),
            None
        );
        assert_eq!(n.event(&Event::Finished(2)), Some(false));
        assert!(!n.speaking());
    }

    #[test]
    fn silence_returns_interrupted_paced_line_and_clears_pacing() {
        let mut n = Narrator::new(Fake::default());
        let chars = characters();
        let paced = VoiceConfig {
            pace_typing: true,
            ..on()
        };
        let l = line("Nana", "hello world");
        let id = n.line_started_for(&paced, &chars, None, &l).unwrap();
        assert_eq!(n.silence(), Some(l.id));
        assert!(!n.paces(l.id));
        assert_eq!(n.pace(&Event::Finished(id)), None);
        assert_eq!(n.silence(), None);
    }
}
