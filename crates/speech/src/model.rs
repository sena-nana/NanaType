//! Offline recognition loads a model the user already has, in whisper.cpp's
//! GGML format: any Whisper size or quantization, and models of the same
//! family converted to it (distil-whisper, turbo, fine-tunes). Nothing is
//! downloaded; English-only (`.en`) models recognize English alone.
use std::io::Read;
use std::path::{Path, PathBuf};

/// The file earlier versions downloaded into the speech folder.
pub const LEGACY_NAME: &str = "ggml-base-q5_1.bin";
/// whisper.cpp's `GGML_FILE_MAGIC`, as it is stored.
const MAGIC: [u8; 4] = 0x6767_6d6c_u32.to_le_bytes();

pub fn legacy(directory: &Path) -> PathBuf {
    directory.join(LEGACY_NAME)
}

/// A cheap look at the header before handing the file to whisper.cpp, which
/// can take seconds on a large model and asserts on malformed dimensions.
pub fn check(file: &Path) -> Result<(), &'static str> {
    let mut header = [0u8; 56];
    let mut f = std::fs::File::open(file).map_err(|_| "speech-model-not-found")?;
    let file_len = f.metadata().map_err(|_| "speech-model-not-found")?.len();
    if f.read_exact(&mut header).is_err() || header[..4] != MAGIC {
        return Err("speech-model-invalid");
    }
    let field = |index: usize| -> i32 {
        let start = 4 + index * 4;
        i32::from_le_bytes(header[start..start + 4].try_into().unwrap())
    };
    let n_vocab = field(0);
    let n_audio_ctx = field(1);
    let n_audio_state = field(2);
    let n_audio_head = field(3);
    let n_audio_layer = field(4);
    let n_text_ctx = field(5);
    let n_text_state = field(6);
    let n_text_head = field(7);
    let n_text_layer = field(8);
    let n_mels = field(9);
    let ftype = field(10);
    let filters_n_mel = field(11);
    let filters_n_fft = field(12);

    let valid_dims = (1..=200_000).contains(&n_vocab)
        && (1..=16_384).contains(&n_audio_ctx)
        && (1..=16_384).contains(&n_audio_state)
        && (1..=256).contains(&n_audio_head)
        && (1..=128).contains(&n_audio_layer)
        && (1..=16_384).contains(&n_text_ctx)
        && n_text_state == n_audio_state
        && (1..=256).contains(&n_text_head)
        && (1..=128).contains(&n_text_layer)
        && (1..=512).contains(&n_mels)
        && ftype >= 0
        && filters_n_mel == n_mels
        && (1..=16_384).contains(&filters_n_fft);
    if !valid_dims {
        return Err("speech-model-invalid");
    }
    let mel_bytes = (filters_n_mel as u64)
        .checked_mul(filters_n_fft as u64)
        .and_then(|n| n.checked_mul(4))
        .and_then(|n| n.checked_add(56));
    if mel_bytes.is_none_or(|min_len| file_len < min_len) {
        return Err("speech-model-invalid");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minimal_whisper_ggml(n_audio_state: i32, n_text_state: i32, truncate_mel: bool) -> Vec<u8> {
        let n_mels = 80;
        let n_fft = 201;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&MAGIC);
        for v in [
            51_864,        // n_vocab
            1_500,         // n_audio_ctx
            n_audio_state, // n_audio_state
            6,             // n_audio_head
            4,             // n_audio_layer
            448,           // n_text_ctx
            n_text_state,  // n_text_state
            6,             // n_text_head
            4,             // n_text_layer
            n_mels,        // n_mels
            1,             // ftype
            n_mels,        // filters_n_mel
            n_fft,         // filters_n_fft
        ] {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        let mel_len = (n_mels as usize) * (n_fft as usize) * 4;
        bytes.resize(56 + if truncate_mel { mel_len - 4 } else { mel_len }, 0);
        bytes
    }

    #[test]
    fn only_ggml_files_pass() {
        let d = tempfile::tempdir().unwrap();
        let good = d.path().join("ggml-tiny.en.bin");
        std::fs::write(&good, minimal_whisper_ggml(384, 384, false)).unwrap();
        assert_eq!(check(&good), Ok(()));

        let zeroed = d.path().join("zeroed.bin");
        std::fs::write(&zeroed, [MAGIC.as_slice(), &[0; 64]].concat()).unwrap();
        assert_eq!(check(&zeroed), Err("speech-model-invalid"));

        let mismatch = d.path().join("mismatch.bin");
        std::fs::write(&mismatch, minimal_whisper_ggml(384, 512, false)).unwrap();
        assert_eq!(check(&mismatch), Err("speech-model-invalid"));

        let truncated = d.path().join("truncated.bin");
        std::fs::write(&truncated, minimal_whisper_ggml(384, 384, true)).unwrap();
        assert_eq!(check(&truncated), Err("speech-model-invalid"));

        let gguf = d.path().join("model.gguf");
        std::fs::write(&gguf, b"GGUF\0\0\0\0").unwrap();
        assert_eq!(check(&gguf), Err("speech-model-invalid"));

        let short = d.path().join("short.bin");
        std::fs::write(&short, b"lm").unwrap();
        assert_eq!(check(&short), Err("speech-model-invalid"));

        assert_eq!(
            check(&d.path().join("missing.bin")),
            Err("speech-model-not-found")
        );
    }
}
