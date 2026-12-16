//! Pure shader target and effect spec types shared across WGSL, design systems, and skins.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShaderTarget {
    #[default]
    Background,
    Border,
    /// Complete, skin-owned artwork inside the dialogue canvas. Unlike an
    /// overlay, its silhouette is defined by the shader rather than the frame.
    Artwork,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShaderEffect {
    pub shader: String,
    #[serde(default)]
    pub target: ShaderTarget,
}
