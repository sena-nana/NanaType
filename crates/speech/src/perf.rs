//! Gaming-safe CPU load, OS thread priority controls, and resource footprint estimates.

use nanatype_settings::{SpeechLoadProfile, SpeechModelPreset};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResourceEstimate {
    pub disk_mb: u32,
    pub ram_mb_min: u32,
    pub ram_mb_max: u32,
    pub vram_mb: u32,
    pub threads: i32,
}

/// Lower the calling thread's OS scheduling priority and enable EcoQoS on
/// Windows so background ASR stays responsive without starving foreground games or OBS.
pub fn lower_current_thread_priority() {
    #[cfg(windows)]
    {
        use windows::Win32::System::Threading::{
            GetCurrentThread, SetThreadInformation, SetThreadPriority,
            THREAD_POWER_THROTTLING_CURRENT_VERSION, THREAD_POWER_THROTTLING_EXECUTION_SPEED,
            THREAD_POWER_THROTTLING_STATE, THREAD_PRIORITY_BELOW_NORMAL, ThreadPowerThrottling,
        };
        unsafe {
            let thread = GetCurrentThread();
            let _ = SetThreadPriority(thread, THREAD_PRIORITY_BELOW_NORMAL);
            let mut state = THREAD_POWER_THROTTLING_STATE {
                Version: THREAD_POWER_THROTTLING_CURRENT_VERSION,
                ControlMask: THREAD_POWER_THROTTLING_EXECUTION_SPEED,
                StateMask: THREAD_POWER_THROTTLING_EXECUTION_SPEED,
            };
            let _ = SetThreadInformation(
                thread,
                ThreadPowerThrottling,
                (&raw mut state).cast(),
                std::mem::size_of::<THREAD_POWER_THROTTLING_STATE>() as u32,
            );
        }
    }
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" {
            fn nt_lower_thread_priority();
        }
        unsafe {
            nt_lower_thread_priority();
        }
    }
}

/// Keep pure CPU inference fast while leaving dedicated headroom for games and render threads.
pub fn inference_threads(_preset: SpeechModelPreset) -> i32 {
    let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
    (cores / 2).clamp(2, 4).min(cores.saturating_sub(1).max(1)) as i32
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProvisionalPolicy {
    pub min_audio_ms: u64,
    pub interval_ms: u64,
    pub max_audio_ms: u64,
}

/// Live mid-utterance provisional decoding policy.
///
/// `Eco` disables mid-utterance full-buffer re-decoding (avoiding O(N^2) CPU work)
/// and decodes cleanly once at VAD finalization. `Balanced` only decodes
/// mid-utterance for longer utterances within `[min_audio_ms, max_audio_ms]`.
pub fn provisional_policy(
    _preset: SpeechModelPreset,
    profile: SpeechLoadProfile,
) -> Option<ProvisionalPolicy> {
    match profile {
        SpeechLoadProfile::Eco => None,
        SpeechLoadProfile::Balanced => Some(ProvisionalPolicy {
            min_audio_ms: 3000,
            interval_ms: 3500,
            max_audio_ms: 12000,
        }),
    }
}

/// Legacy interval in milliseconds for live mid-utterance provisional decoding.
pub fn provisional_interval_ms(preset: SpeechModelPreset) -> u64 {
    match preset {
        SpeechModelPreset::SenseVoiceInt8 => 2000,
        SpeechModelPreset::WhisperBaseInt8 => 2500,
        SpeechModelPreset::Qwen3AsrInt8 => 3000,
    }
}

/// Estimated footprint shown in Settings so users know the exact CPU/RAM/disk cost up front.
pub fn estimate_footprint(preset: SpeechModelPreset) -> ResourceEstimate {
    let threads = inference_threads(preset);
    match preset {
        SpeechModelPreset::SenseVoiceInt8 => ResourceEstimate {
            disk_mb: 230,
            ram_mb_min: 350,
            ram_mb_max: 450,
            vram_mb: 0,
            threads,
        },
        SpeechModelPreset::WhisperBaseInt8 => ResourceEstimate {
            disk_mb: 140,
            ram_mb_min: 240,
            ram_mb_max: 320,
            vram_mb: 0,
            threads,
        },
        SpeechModelPreset::Qwen3AsrInt8 => ResourceEstimate {
            disk_mb: 990,
            ram_mb_min: 1100,
            ram_mb_max: 1400,
            vram_mb: 0,
            threads,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_inference_keeps_headroom_without_degrading_provisional_updates() {
        let threads = inference_threads(SpeechModelPreset::SenseVoiceInt8);
        assert!((1..=4).contains(&threads));
        assert_eq!(
            provisional_policy(SpeechModelPreset::SenseVoiceInt8, SpeechLoadProfile::Eco),
            None
        );
        assert_eq!(
            provisional_policy(SpeechModelPreset::Qwen3AsrInt8, SpeechLoadProfile::Eco),
            None
        );
        assert_eq!(
            provisional_policy(
                SpeechModelPreset::SenseVoiceInt8,
                SpeechLoadProfile::Balanced
            ),
            Some(ProvisionalPolicy {
                min_audio_ms: 3000,
                interval_ms: 3500,
                max_audio_ms: 12000,
            })
        );
        assert_eq!(
            provisional_interval_ms(SpeechModelPreset::SenseVoiceInt8),
            2000
        );
        assert_eq!(
            provisional_interval_ms(SpeechModelPreset::WhisperBaseInt8),
            2500
        );
        assert_eq!(
            provisional_interval_ms(SpeechModelPreset::Qwen3AsrInt8),
            3000
        );

        let sv = estimate_footprint(SpeechModelPreset::SenseVoiceInt8);
        assert_eq!(sv.disk_mb, 230);
        assert_eq!(sv.vram_mb, 0);
        assert!(sv.ram_mb_min <= sv.ram_mb_max);

        let wb = estimate_footprint(SpeechModelPreset::WhisperBaseInt8);
        assert_eq!(wb.disk_mb, 140);
        assert_eq!(wb.ram_mb_min, 240);
        assert_eq!(wb.ram_mb_max, 320);
        assert_eq!(wb.vram_mb, 0);

        let qw = estimate_footprint(SpeechModelPreset::Qwen3AsrInt8);
        assert_eq!(qw.disk_mb, 990);
        assert_eq!(qw.vram_mb, 0);
        assert!(qw.ram_mb_min > sv.ram_mb_min);
    }
}
