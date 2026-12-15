//! The real-time part. `Mixer::render` runs inside the device callback, so it
//! never allocates after warm-up, never locks and never blocks.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use crate::Pcm;

pub const MAX_VOICES: usize = 32;

/// Opaque sound name chosen by the host (`"skin:sounds/type-1.ogg"`).
pub type SoundId = Arc<str>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Bus {
    Typing,
    Effects,
    Ui,
    /// Keystrokes in the input window.
    Keys,
    /// A voice reading lines aloud: its volume is its own, not the master's.
    Speech,
}

impl Bus {
    fn index(self) -> usize {
        match self {
            Self::Typing => 0,
            Self::Effects => 1,
            Self::Ui => 2,
            Self::Keys => 3,
            Self::Speech => 4,
        }
    }
}

/// Per-bus polyphony cap with soft fade-out ("choking") of older voices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BusLimit {
    /// Maximum concurrently active (non-fading) voices on the bus; `0` = unlimited.
    pub max_voices: u8,
    /// Fade-out duration in milliseconds when an older voice is choked.
    pub fade_ms: u16,
}

#[derive(Debug, Clone)]
pub struct Voice {
    pub sound: SoundId,
    pub bus: Bus,
    pub gain: f32,
    /// Playback-rate multiplier; 1.0 is the original pitch.
    pub pitch: f32,
}

#[derive(Debug, Clone)]
pub struct Scheduled {
    pub at: Instant,
    pub voice: Voice,
}

struct Playing {
    pcm: Arc<Pcm>,
    pos: f64,
    step: f64,
    gain: f32,
    bus: usize,
    /// Frames of silence before the voice starts, inside the current buffer.
    delay: usize,
    fade_gain: f32,
    fade_step: f32,
    fade_delay: usize,
    seq: u64,
}

pub(crate) enum Command {
    Load(SoundId, Arc<Pcm>),
    Unload(SoundId),
    /// Stop `id` where it plays (and drop it from the schedule), then unload it.
    Silence(SoundId),
    Play(Voice),
    Schedule {
        epoch: u64,
        items: Vec<Scheduled>,
    },
    Cancel {
        epoch: u64,
    },
    Master(f32),
    BusGain(Bus, f32),
    BusLimit(Bus, BusLimit),
}

pub(crate) struct Mixer {
    rate: u32,
    sounds: HashMap<SoundId, Arc<Pcm>>,
    voices: Vec<Playing>,
    /// Kept sorted descending by `Scheduled::at` (earliest item at the back)
    /// so `render` pops due items in O(1) without scanning or allocating.
    pending: Vec<(u64, u64, Scheduled)>,
    master: f32,
    buses: [f32; 5],
    bus_limits: [BusLimit; 5],
    next_seq: u64,
    next_pending_seq: u64,
}

impl Mixer {
    pub fn new(rate: u32) -> Self {
        Self {
            rate,
            sounds: HashMap::new(),
            voices: Vec::with_capacity(MAX_VOICES),
            pending: Vec::with_capacity(256),
            master: 0.8,
            buses: [1.0; 5],
            bus_limits: [BusLimit::default(); 5],
            next_seq: 0,
            next_pending_seq: 0,
        }
    }

    pub fn apply(&mut self, command: Command) {
        match command {
            Command::Load(id, pcm) => {
                self.sounds.insert(id, pcm);
            }
            Command::Unload(id) => {
                self.sounds.remove(&id);
            }
            Command::Silence(id) => {
                if let Some(pcm) = self.sounds.remove(&id) {
                    self.voices.retain(|v| !Arc::ptr_eq(&v.pcm, &pcm));
                }
                self.pending.retain(|(_, _, s)| s.voice.sound != id);
            }
            Command::Play(voice) => self.start(&voice, 0),
            Command::Schedule { epoch, items } => {
                for s in items {
                    let seq = self.next_pending_seq;
                    self.next_pending_seq = self.next_pending_seq.wrapping_add(1);
                    self.pending.push((seq, epoch, s));
                }
                self.pending
                    .sort_unstable_by(|a, b| b.2.at.cmp(&a.2.at).then_with(|| b.0.cmp(&a.0)));
            }
            Command::Cancel { epoch } => self.pending.retain(|(_, e, _)| *e != epoch),
            Command::Master(g) => self.master = g.clamp(0.0, 1.0),
            Command::BusGain(bus, g) => self.buses[bus.index()] = g.clamp(0.0, 1.0),
            Command::BusLimit(bus, limit) => self.bus_limits[bus.index()] = limit,
        }
    }

    fn start(&mut self, voice: &Voice, delay: usize) {
        let Some(pcm) = self.sounds.get(&voice.sound).cloned() else {
            return;
        };
        let bus_idx = voice.bus.index();
        let limit = self.bus_limits[bus_idx];
        if limit.max_voices > 0 {
            let fade_frames = ((f64::from(self.rate.max(1)) * f64::from(limit.fade_ms)) / 1000.0)
                .round() as usize;
            let fade_step = if fade_frames <= 1 {
                1.0
            } else {
                1.0 / fade_frames as f32
            };
            let max_active = usize::from(limit.max_voices);
            while self
                .voices
                .iter()
                .filter(|v| v.bus == bus_idx && v.fade_step == 0.0)
                .count()
                >= max_active
            {
                let Some(oldest) = self
                    .voices
                    .iter_mut()
                    .filter(|v| v.bus == bus_idx && v.fade_step == 0.0)
                    .min_by_key(|v| v.seq)
                else {
                    break;
                };
                oldest.fade_step = fade_step;
                oldest.fade_delay = delay.max(oldest.delay);
            }
        }
        if self.voices.len() >= MAX_VOICES {
            // Prefer stealing an already-fading voice; otherwise the one closest to its end.
            let victim = self
                .voices
                .iter()
                .enumerate()
                .filter(|(_, v)| v.fade_step > 0.0)
                .min_by(|a, b| a.1.fade_gain.total_cmp(&b.1.fade_gain))
                .map(|(i, _)| i)
                .or_else(|| {
                    self.voices
                        .iter()
                        .enumerate()
                        .max_by(|a, b| {
                            let ra = a.1.pos / a.1.pcm.frames().max(1) as f64;
                            let rb = b.1.pos / b.1.pcm.frames().max(1) as f64;
                            ra.total_cmp(&rb)
                        })
                        .map(|(i, _)| i)
                });
            if let Some(i) = victim {
                self.voices.swap_remove(i);
            }
        }
        let step = f64::from(pcm.rate) / f64::from(self.rate.max(1))
            * f64::from(voice.pitch.clamp(0.25, 4.0));
        let seq = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1);
        self.voices.push(Playing {
            pcm,
            pos: 0.0,
            step,
            gain: voice.gain.max(0.0),
            bus: bus_idx,
            delay,
            fade_gain: 1.0,
            fade_step: 0.0,
            fade_delay: 0,
            seq,
        });
    }

    /// Mix into interleaved `out` with `channels` channels. `now` is when the
    /// first frame of `out` reaches the speaker (approximately).
    pub fn render(&mut self, out: &mut [f32], channels: usize, now: Instant) {
        out.fill(0.0);
        let frames = out.len() / channels.max(1);
        let buffer_s = frames as f64 / f64::from(self.rate.max(1));
        // Start scheduled voices due within this buffer in chronological order.
        let max_delay = frames.saturating_sub(1);
        while let Some((_, _, s)) = self.pending.last() {
            let offset_s = s.at.saturating_duration_since(now).as_secs_f64();
            if offset_s >= buffer_s {
                break;
            }
            let delay = ((offset_s * f64::from(self.rate)) as usize).min(max_delay);
            let (_, _, s) = self.pending.pop().expect("checked last");
            self.start(&s.voice, delay);
        }
        let buses = self.buses;
        let master = self.master;
        self.voices.retain_mut(|v| {
            let master = if v.bus == Bus::Speech.index() {
                1.0
            } else {
                master
            };
            let gain = v.gain * buses[v.bus] * master;
            let len = v.pcm.frames() as f64;
            let start = v.delay.min(frames);
            v.delay = v.delay.saturating_sub(frames);
            let mut alive = true;
            for f in start..frames {
                if v.pos >= len - 1.0 {
                    alive = false;
                    break;
                }
                if v.fade_step > 0.0 && f >= v.fade_delay {
                    v.fade_gain -= v.fade_step;
                    if v.fade_gain <= 0.0 {
                        alive = false;
                        break;
                    }
                }
                let g = gain * v.fade_gain;
                let l = v.pcm.sample(v.pos, 0) * g;
                let r = v.pcm.sample(v.pos, 1) * g;
                let base = f * channels;
                match channels {
                    1 => out[base] += (l + r) * 0.5,
                    _ => {
                        out[base] += l;
                        out[base + 1] += r;
                    }
                }
                v.pos += v.step;
            }
            v.fade_delay = v.fade_delay.saturating_sub(frames);
            alive && v.pos < len - 1.0 && v.fade_gain > 0.0
        });
        // Soft limiter: transparent below ~0.6, saturating smoothly above.
        for s in out.iter_mut() {
            let x = *s;
            *s = if x.abs() < 0.6 {
                x
            } else {
                x.signum() * (0.6 + 0.4 * ((x.abs() - 0.6) / 0.4).tanh())
            };
        }
    }

    #[cfg(test)]
    pub fn voices(&self) -> usize {
        self.voices.len()
    }

    #[cfg(test)]
    pub fn pending(&self) -> usize {
        self.pending.len()
    }
}
