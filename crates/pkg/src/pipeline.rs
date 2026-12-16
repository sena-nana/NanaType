//! Declarative host processing. Registered processors turn declared data and
//! explicit render context into material textures and uniforms; there are no
//! expressions, dynamic parsers or scripts, and nothing here starts scripts.
use crate::DataFormat;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const MAX_PIPELINES: usize = 8;
/// Longest chain of processors feeding one material.
pub const MAX_PIPELINE_DEPTH: usize = 4;
/// `vec4` slots shared by static params and pipeline uniforms.
pub const MAX_MATERIAL_VEC4: usize = 4;
/// Largest texture side a processor may produce.
pub const MAX_PIPELINE_TEXTURE_SIDE: u32 = 2048;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortType {
    Data { format: DataFormat, version: u32 },
    Texture,
    Vec4,
}

#[derive(Debug)]
pub struct ParamSig {
    pub name: &'static str,
    pub min: f32,
    pub max: f32,
}

/// A host processor's typed contract. The host implements each one natively.
#[derive(Debug, Clone, Copy)]
pub struct ProcessorSignature {
    pub name: &'static str,
    pub version: u32,
    pub inputs: &'static [(&'static str, PortType)],
    pub outputs: &'static [(&'static str, PortType)],
    pub params: &'static [ParamSig],
    /// Reads the target's text layout, which only the dialogue entrance has.
    pub text_layout: bool,
}
impl ProcessorSignature {
    pub fn output(&self, name: &str) -> Option<(&'static str, PortType)> {
        self.outputs.iter().copied().find(|(n, _)| *n == name)
    }
}

pub const PROCESSORS: &[ProcessorSignature] = &[ProcessorSignature {
    // Per-texel writing time from stroke medians, laid over the shaped text.
    name: "text.stroke_time_map",
    version: 1,
    inputs: &[(
        "strokes",
        PortType::Data {
            format: DataFormat::Nthz,
            version: 1,
        },
    )],
    outputs: &[("time", PortType::Texture), ("extent", PortType::Vec4)],
    params: &[],
    text_layout: true,
}];

pub fn processor(name: &str, version: u32) -> Option<&'static ProcessorSignature> {
    PROCESSORS
        .iter()
        .find(|p| p.name == name && p.version == version)
}

/// `[pipelines.<name>]` in `skin.toml`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PipelineSpec {
    pub processor: String,
    pub version: u32,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub inputs: BTreeMap<String, PortSource>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, f32>,
}

/// Either `{ data = "<reference>" }` or `{ pipeline = "<name>", output = "<port>" }`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PortSource {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pipeline: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PipelineOutput {
    pub pipeline: String,
    pub output: String,
}

/// A material texture slot: an image file or a pipeline output.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum TextureSource {
    Image(String),
    Pipeline(PipelineOutput),
}
impl From<&str> for TextureSource {
    fn from(path: &str) -> Self {
        Self::Image(path.into())
    }
}
impl TextureSource {
    pub fn image(&self) -> Option<&str> {
        match self {
            Self::Image(path) => Some(path),
            Self::Pipeline(_) => None,
        }
    }
}
