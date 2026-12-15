//! Managed local speech model catalog and on-disk layout under `<data_dir>/speech/models/`.

use std::path::{Path, PathBuf};

use nanatype_settings::SpeechModelPreset;

use crate::{Error, Result};

pub const SILERO_VAD_FILENAME: &str = "silero_vad.onnx";
pub const SILERO_VAD_URL: &str =
    "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/silero_vad.onnx";
pub const SILERO_VAD_HF_MIRROR_URL: &str =
    "https://hf-mirror.com/csukuangfj/sherpa-onnx-models/resolve/main/silero_vad.onnx";
/// Verified from `https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/checksum.txt`.
pub const SILERO_VAD_SHA256: &str =
    "9e2449e1087496d8d4caba907f23e0bd3f78d91fa552479bb9c23ac09cbb1fd6";

pub const SENSE_VOICE_ARCHIVE: &str =
    "sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17.tar.bz2";
pub const SENSE_VOICE_URL: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17.tar.bz2";
pub const SENSE_VOICE_MODELSCOPE_URL: &str = "https://modelscope.cn/models/zhaochaoqun/sherpa-onnx-asr-models/resolve/master/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17.tar.bz2";
pub const SENSE_VOICE_SHA256: &str =
    "7d1efa2138a65b0b488df37f8b89e3d91a60676e416f515b952358d83dfd347e";

pub const WHISPER_BASE_ARCHIVE: &str = "sherpa-onnx-whisper-base.tar.bz2";
pub const WHISPER_BASE_URL: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-whisper-base.tar.bz2";
pub const WHISPER_BASE_SHA256: &str =
    "911b2083efd7c0dca2ac3b358b75222660dc09fb716d64fbfc417ba6c99ff3de";

pub const QWEN3_ASR_ARCHIVE: &str = "sherpa-onnx-qwen3-asr-0.6B-int8-2026-03-25.tar.bz2";
pub const QWEN3_ASR_URL: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-qwen3-asr-0.6B-int8-2026-03-25.tar.bz2";
pub const QWEN3_ASR_SHA256: &str =
    "393f8a14e2f5fb96746aaab342997a40641001fbd5bf9592a080a8329178ee96";

pub const GITHUB_MIRRORS: &[(&str, &str)] = nanatype_net::mirror::BUILTIN_GITHUB_MIRRORS;

pub const SILERO_VAD_ESTIMATED_BYTES: u64 = 643_854;
pub const SENSE_VOICE_ESTIMATED_BYTES: u64 = 163_002_883;
pub const WHISPER_BASE_ESTIMATED_BYTES: u64 = 207_557_382;
pub const QWEN3_ASR_ESTIMATED_BYTES: u64 = 878_702_423;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AssetMirrors {
    pub github_url: &'static str,
    pub direct_china_mirrors: &'static [(&'static str, &'static str)],
}

pub fn silero_vad_mirrors() -> AssetMirrors {
    AssetMirrors {
        github_url: SILERO_VAD_URL,
        direct_china_mirrors: &[("hf-mirror.com", SILERO_VAD_HF_MIRROR_URL)],
    }
}

pub fn preset_mirrors(preset: SpeechModelPreset) -> AssetMirrors {
    match preset {
        SpeechModelPreset::SenseVoiceInt8 => AssetMirrors {
            github_url: SENSE_VOICE_URL,
            direct_china_mirrors: &[("modelscope.cn", SENSE_VOICE_MODELSCOPE_URL)],
        },
        SpeechModelPreset::WhisperBaseInt8 => AssetMirrors {
            github_url: WHISPER_BASE_URL,
            direct_china_mirrors: &[],
        },
        SpeechModelPreset::Qwen3AsrInt8 => AssetMirrors {
            github_url: QWEN3_ASR_URL,
            direct_china_mirrors: &[],
        },
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelPaths {
    SenseVoice {
        model: PathBuf,
        tokens: PathBuf,
    },
    Whisper {
        encoder: PathBuf,
        decoder: PathBuf,
        tokens: PathBuf,
    },
    Qwen3Asr {
        conv_frontend: PathBuf,
        encoder: PathBuf,
        decoder: PathBuf,
        tokenizer: PathBuf,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelStatus {
    Missing,
    Ready(ModelPaths),
}

pub fn models_root(data_dir: &Path) -> PathBuf {
    data_dir.join("speech").join("models")
}

pub fn silero_vad_path(data_dir: &Path) -> PathBuf {
    models_root(data_dir)
        .join("silero-vad")
        .join(SILERO_VAD_FILENAME)
}

pub fn silero_vad_ready(data_dir: &Path) -> bool {
    let p = silero_vad_path(data_dir);
    p.is_file() && p.metadata().is_ok_and(|m| m.len() > 100_000)
}

pub fn preset_slug(preset: SpeechModelPreset) -> &'static str {
    match preset {
        SpeechModelPreset::SenseVoiceInt8 => "sense-voice-int8",
        SpeechModelPreset::WhisperBaseInt8 => "whisper-base-int8",
        SpeechModelPreset::Qwen3AsrInt8 => "qwen3-asr-0.6b-int8",
    }
}

pub fn preset_dir(data_dir: &Path, preset: SpeechModelPreset) -> PathBuf {
    models_root(data_dir).join(preset_slug(preset))
}

pub fn preset_url(preset: SpeechModelPreset) -> &'static str {
    preset_mirrors(preset).github_url
}

pub fn preset_estimated_bytes(preset: SpeechModelPreset) -> u64 {
    match preset {
        SpeechModelPreset::SenseVoiceInt8 => SENSE_VOICE_ESTIMATED_BYTES,
        SpeechModelPreset::WhisperBaseInt8 => WHISPER_BASE_ESTIMATED_BYTES,
        SpeechModelPreset::Qwen3AsrInt8 => QWEN3_ASR_ESTIMATED_BYTES,
    }
}

pub fn preset_sha256(preset: SpeechModelPreset) -> &'static str {
    match preset {
        SpeechModelPreset::SenseVoiceInt8 => SENSE_VOICE_SHA256,
        SpeechModelPreset::WhisperBaseInt8 => WHISPER_BASE_SHA256,
        SpeechModelPreset::Qwen3AsrInt8 => QWEN3_ASR_SHA256,
    }
}

pub fn validate_preset_dir(dir: &Path, preset: SpeechModelPreset) -> Option<ModelPaths> {
    match preset {
        SpeechModelPreset::SenseVoiceInt8 => {
            let model = dir.join("model.int8.onnx");
            let tokens = dir.join("tokens.txt");
            if model.is_file() && tokens.is_file() {
                Some(ModelPaths::SenseVoice { model, tokens })
            } else {
                None
            }
        }
        SpeechModelPreset::WhisperBaseInt8 => {
            let encoder = dir.join("base-encoder.int8.onnx");
            let decoder = dir.join("base-decoder.int8.onnx");
            let tokens = dir.join("base-tokens.txt");
            if encoder.is_file() && decoder.is_file() && tokens.is_file() {
                Some(ModelPaths::Whisper {
                    encoder,
                    decoder,
                    tokens,
                })
            } else {
                None
            }
        }
        SpeechModelPreset::Qwen3AsrInt8 => {
            let conv_frontend = dir.join("conv_frontend.onnx");
            let encoder = dir.join("encoder.int8.onnx");
            let decoder = dir.join("decoder.int8.onnx");
            let tokenizer = dir.join("tokenizer");
            let has_tok = tokenizer.is_dir()
                && std::fs::read_dir(&tokenizer)
                    .ok()
                    .is_some_and(|mut it| it.next().is_some());
            if conv_frontend.is_file() && encoder.is_file() && decoder.is_file() && has_tok {
                Some(ModelPaths::Qwen3Asr {
                    conv_frontend,
                    encoder,
                    decoder,
                    tokenizer,
                })
            } else {
                None
            }
        }
    }
}

pub fn preset_status(data_dir: &Path, preset: SpeechModelPreset) -> ModelStatus {
    let dir = preset_dir(data_dir, preset);
    match validate_preset_dir(&dir, preset) {
        Some(paths) => ModelStatus::Ready(paths),
        None => ModelStatus::Missing,
    }
}

pub fn preset_disk_bytes(data_dir: &Path, preset: SpeechModelPreset) -> u64 {
    dir_size(&preset_dir(data_dir, preset))
}

fn dir_size(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            total = total.saturating_add(dir_size(&path));
        } else if let Ok(meta) = entry.metadata() {
            total = total.saturating_add(meta.len());
        }
    }
    total
}

pub fn delete_preset(data_dir: &Path, preset: SpeechModelPreset) -> Result<()> {
    let dir = preset_dir(data_dir, preset);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(|e| Error::detail("speech-system-error", e))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_sense_voice_and_qwen3_layouts() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();

        assert_eq!(
            preset_status(d, SpeechModelPreset::SenseVoiceInt8),
            ModelStatus::Missing
        );
        let sv = preset_dir(d, SpeechModelPreset::SenseVoiceInt8);
        std::fs::create_dir_all(&sv).unwrap();
        std::fs::write(sv.join("model.int8.onnx"), b"onnx").unwrap();
        assert_eq!(
            preset_status(d, SpeechModelPreset::SenseVoiceInt8),
            ModelStatus::Missing
        );
        std::fs::write(sv.join("tokens.txt"), b"tokens").unwrap();
        assert!(matches!(
            preset_status(d, SpeechModelPreset::SenseVoiceInt8),
            ModelStatus::Ready(ModelPaths::SenseVoice { .. })
        ));
        assert_eq!(preset_disk_bytes(d, SpeechModelPreset::SenseVoiceInt8), 10);

        let wb = preset_dir(d, SpeechModelPreset::WhisperBaseInt8);
        std::fs::create_dir_all(&wb).unwrap();
        std::fs::write(wb.join("base-encoder.int8.onnx"), b"enc").unwrap();
        std::fs::write(wb.join("base-decoder.int8.onnx"), b"dec").unwrap();
        assert_eq!(
            preset_status(d, SpeechModelPreset::WhisperBaseInt8),
            ModelStatus::Missing
        );
        std::fs::write(wb.join("base-tokens.txt"), b"tok").unwrap();
        assert!(matches!(
            preset_status(d, SpeechModelPreset::WhisperBaseInt8),
            ModelStatus::Ready(ModelPaths::Whisper { .. })
        ));

        let qw = preset_dir(d, SpeechModelPreset::Qwen3AsrInt8);
        std::fs::create_dir_all(qw.join("tokenizer")).unwrap();
        std::fs::write(qw.join("conv_frontend.onnx"), b"a").unwrap();
        std::fs::write(qw.join("encoder.int8.onnx"), b"b").unwrap();
        std::fs::write(qw.join("decoder.int8.onnx"), b"c").unwrap();
        assert_eq!(
            preset_status(d, SpeechModelPreset::Qwen3AsrInt8),
            ModelStatus::Missing
        );
        std::fs::write(qw.join("tokenizer").join("vocab.json"), b"{}").unwrap();
        assert!(matches!(
            preset_status(d, SpeechModelPreset::Qwen3AsrInt8),
            ModelStatus::Ready(ModelPaths::Qwen3Asr { .. })
        ));

        delete_preset(d, SpeechModelPreset::SenseVoiceInt8).unwrap();
        assert_eq!(
            preset_status(d, SpeechModelPreset::SenseVoiceInt8),
            ModelStatus::Missing
        );
    }
}
