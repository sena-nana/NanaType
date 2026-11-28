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
/// can take seconds on a large model.
pub fn check(file: &Path) -> Result<(), &'static str> {
    let mut header = [0; 4];
    let mut f = std::fs::File::open(file).map_err(|_| "speech-model-not-found")?;
    if f.read_exact(&mut header).is_err() || header != MAGIC {
        return Err("speech-model-invalid");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_ggml_files_pass() {
        let d = tempfile::tempdir().unwrap();
        let good = d.path().join("ggml-tiny.en.bin");
        std::fs::write(&good, [MAGIC.as_slice(), &[0; 16]].concat()).unwrap();
        assert_eq!(check(&good), Ok(()));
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
