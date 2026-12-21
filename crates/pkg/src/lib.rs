//! Package containers, manifests, cryptographic sealing, declared data,
//! stroke containers, sound packs, and pure pipeline/shader metadata.

pub mod data;
pub mod diagnostics;
pub mod files;
pub mod handwriting;
pub mod meta;
pub mod package;
pub mod pipeline;
pub mod project;
pub mod shader_spec;
pub mod shipped;
pub mod sound_pack;
pub mod sounds;

pub use data::{
    DataAccess, DataDisclosure, DataFormat, DataQuery, DataSpec, DataValue, JsonConstraints,
    JsonType, LoadedData, TextData, load_data, parse_data, resolve_data, resolve_manifest,
    split_reference, valid_data_id,
};
pub use diagnostics::{
    DiagnosticTarget, LayeredFiles, MANIFEST, Severity, SkinDiagnostic, SkinOrigin, deep_merge,
    read_manifest, read_package_meta, read_skin_table,
};
pub use files::{
    DirFiles, FileError, MAX_FILE_BYTES, MAX_PACKAGE_BYTES, MemoryFiles, SkinFiles, ZipFiles,
    bundled_path, clean_path,
};
pub use handwriting::{StrokeCommand, StrokeData, StrokeGlyph};
pub use meta::{Localized, Meta, SKIN_SCHEMA, localized};
pub use package::{
    NamespaceFiles, PACKAGE_FORMAT, PACKAGE_MANIFEST, PackageCapability, PackageFiles,
    PackageManifest, PrefixFiles, ScriptSpec, clean_resource_path, exact_version,
    qualify_resources, valid_id, version_tuple,
};
pub use pipeline::{
    MAX_MATERIAL_VEC4, MAX_PIPELINE_DEPTH, MAX_PIPELINE_TEXTURE_SIDE, MAX_PIPELINES, PROCESSORS,
    ParamSig, PipelineOutput, PipelineSpec, PortSource, PortType, ProcessorSignature,
    TextureSource, processor,
};
pub use project::{
    INTEGRITY_FILE, PackageProject, PackageSeal, SealIdentity, SealStatus, verify_integrity,
    write_zip_atomic,
};
pub use shader_spec::{ShaderEffect, ShaderTarget};
pub use sound_pack::{
    LoadedSoundPack, SOUNDS_MANIFEST, SoundPackEntry, layer, read_sounds, supplies_keys,
    supplies_typing,
};
pub use sounds::{EffectDefaults, KeystrokeSounds, Sounds, TypingSound};
pub use toml::Table as TomlTable;
