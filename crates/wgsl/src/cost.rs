//! Trusted shader cost and identity primitives derived from validated programs.
//!
//! This module intentionally owns no part or scene policy. `nanatype-style`
//! decides which programs and ABI texture slots are resident, how many times
//! each pass draws, what limits apply, and which fallback is used.

use std::{fmt, num::TryFromIntError, sync::Arc};

use crate::ShaderTexture;

/// Error raised when trusted shader metrics or checked cost arithmetic
/// overflows its stable representation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShaderCostError {
    ConversionOverflow,
    ArithmeticOverflow,
}

impl fmt::Display for ShaderCostError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::ConversionOverflow => "shader value does not fit its stable integer type",
            Self::ArithmeticOverflow => "shader cost arithmetic overflowed u64",
        })
    }
}

impl std::error::Error for ShaderCostError {}

impl From<TryFromIntError> for ShaderCostError {
    fn from(_: TryFromIntError) -> Self {
        Self::ConversionOverflow
    }
}

/// Immutable compile metrics for one unique validated `ShaderProgram`.
///
/// The fields are private so callers cannot construct purported metrics that
/// did not come from validation. This type is not deserializable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ShaderCompileCost {
    ir_nodes: u32,
    expanded_cost: u32,
    expression_depth: u32,
}

impl ShaderCompileCost {
    pub(crate) fn try_from_ir_metrics(
        ir_nodes: usize,
        expanded_cost: usize,
        expression_depth: usize,
    ) -> Result<Self, ShaderCostError> {
        Ok(Self {
            ir_nodes: u32::try_from(ir_nodes)?,
            expanded_cost: u32::try_from(expanded_cost)?,
            expression_depth: u32::try_from(expression_depth)?,
        })
    }

    pub const fn ir_nodes(self) -> u32 {
        self.ir_nodes
    }

    pub const fn expanded_cost(self) -> u32 {
        self.expanded_cost
    }

    pub const fn expression_depth(self) -> u32 {
        self.expression_depth
    }

    /// Runtime draw cost for this program:
    /// `expanded_cost * covered_pixels * draw_count`.
    ///
    /// A zero draw count or zero covered area contributes zero without
    /// overflowing. Any non-zero overflow is returned as an error.
    pub fn runtime_draw_cost(
        self,
        covered_pixels: u64,
        draw_count: u64,
    ) -> Result<ShaderDrawCost, ShaderCostError> {
        if covered_pixels == 0 || draw_count == 0 || self.expanded_cost == 0 {
            return Ok(ShaderDrawCost::ZERO);
        }
        checked_mul_u64(
            checked_mul_u64(u64::from(self.expanded_cost), covered_pixels)?,
            draw_count,
        )
        .map(ShaderDrawCost)
    }
}

/// Checked runtime draw cost. This is separate from immutable compile metrics
/// and is meant to be accumulated per draw, not per program instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct ShaderDrawCost(u64);

impl ShaderDrawCost {
    pub const ZERO: Self = Self(0);

    pub const fn get(self) -> u64 {
        self.0
    }

    pub fn checked_add(self, rhs: Self) -> Result<Self, ShaderCostError> {
        checked_add_u64(self.0, rhs.0).map(Self)
    }

    /// Allocation-free checked sum over trusted draw costs.
    pub fn checked_sum(costs: impl IntoIterator<Item = Self>) -> Result<Self, ShaderCostError> {
        costs.into_iter().try_fold(Self::ZERO, Self::checked_add)
    }
}

/// Checked `u64` addition for budgets evaluated by `nanatype-style`.
pub fn checked_add_u64(lhs: u64, rhs: u64) -> Result<u64, ShaderCostError> {
    lhs.checked_add(rhs)
        .ok_or(ShaderCostError::ArithmeticOverflow)
}

/// Checked `u64` multiplication for budgets evaluated by `nanatype-style`.
pub fn checked_mul_u64(lhs: u64, rhs: u64) -> Result<u64, ShaderCostError> {
    lhs.checked_mul(rhs)
        .ok_or(ShaderCostError::ArithmeticOverflow)
}

/// Stable, opaque content identifier for a unique validated program.
///
/// It is derived from the program's existing BLAKE3 digest and is stable
/// across loads, processes, and platforms. Equality is the intended operation;
/// numeric ordering is exposed only for deterministic containers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct ShaderProgramId(u128);

impl ShaderProgramId {
    pub(crate) fn from_digest(digest: &blake3::Hash) -> Self {
        Self(digest_prefix_u128(digest))
    }

    pub const fn get(self) -> u128 {
        self.0
    }
}

/// Stable content identifier for one decoded shader texture resource.
///
/// Equal texture dimensions and bytes produce the same ID across programs.
/// This identifies source content only; GPU residency is accounted per ABI
/// texture slot because the renderer allocates one GPU texture per slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct ShaderResourceId(u128);

impl ShaderResourceId {
    pub const fn get(self) -> u128 {
        self.0
    }
}

/// Stable identifier for a program's host-wrapped fragment draw pass.
///
/// It is derived from the canonical program digest and pass domain rather than
/// an array index, so reordering attachments does not change pass identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct ShaderPassId(u128);

impl ShaderPassId {
    pub(crate) fn from_program_digest(digest: &blake3::Hash) -> Self {
        let mut hasher = blake3::Hasher::new();
        hasher.update(b"nanatype.wgsl.pass-id.v1\0fragment\0");
        hasher.update(digest.as_bytes());
        Self(hash_prefix_u128(&hasher))
    }

    pub const fn get(self) -> u128 {
        self.0
    }
}

impl ShaderTexture {
    /// Construct a texture and cache its content identity.
    pub fn new(size: [u32; 2], bytes: Arc<[u8]>) -> Self {
        let digest = compute_resource_digest(size, &bytes);
        let resource_id = ShaderResourceId(digest_prefix_u128(&digest));
        Self {
            size,
            bytes,
            resource_id,
            digest,
        }
    }

    pub const fn size(&self) -> [u32; 2] {
        self.size
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn bytes_arc(&self) -> &Arc<[u8]> {
        &self.bytes
    }

    /// Stable cached identity computed when the texture was constructed.
    pub const fn resource_id(&self) -> ShaderResourceId {
        self.resource_id
    }

    pub fn byte_len(&self) -> Result<u64, ShaderCostError> {
        u64::try_from(self.bytes.len()).map_err(|_| ShaderCostError::ConversionOverflow)
    }
}

fn compute_resource_digest(size: [u32; 2], bytes: &[u8]) -> blake3::Hash {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"nanatype.wgsl.texture-id.v1\0");
    hasher.update(&size[0].to_le_bytes());
    hasher.update(&size[1].to_le_bytes());
    hasher.update(bytes);
    hasher.finalize()
}

fn hash_prefix_u128(hasher: &blake3::Hasher) -> u128 {
    digest_prefix_u128(&hasher.finalize())
}

fn digest_prefix_u128(digest: &blake3::Hash) -> u128 {
    let mut prefix = [0u8; 16];
    prefix.copy_from_slice(&digest.as_bytes()[..16]);
    u128::from_le_bytes(prefix)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::{ShaderTexture, shader_cost, validate_shader};

    const SOURCE: &str = "fn effect(i: EffectInput) -> vec4<f32> { return vec4(i.accent.rgb, particles(i.uv, i.phase, i.seed)); }";

    #[test]
    fn compile_metrics_are_trusted_unique_and_separate_from_runtime_draw_cost() {
        let program = validate_shader(SOURCE).unwrap();
        let (ir_nodes, expanded_cost, expression_depth) = shader_cost(SOURCE).unwrap();
        let compile_cost = program.compile_cost();
        assert_eq!(compile_cost.ir_nodes() as usize, ir_nodes);
        assert_eq!(compile_cost.expanded_cost() as usize, expanded_cost);
        assert_eq!(compile_cost.expression_depth() as usize, expression_depth);
        assert_eq!(
            u64::from(compile_cost.expanded_cost()),
            u64::from(program.compile_cost().expanded_cost())
        );

        let draw = compile_cost.runtime_draw_cost(1920, 5).unwrap();
        assert_eq!(
            draw.get(),
            u64::from(compile_cost.expanded_cost()) * 1920 * 5
        );
        assert_eq!(
            compile_cost.runtime_draw_cost(u64::MAX, 0).unwrap(),
            ShaderDrawCost::ZERO
        );
        assert_eq!(
            compile_cost.runtime_draw_cost(0, u64::MAX).unwrap(),
            ShaderDrawCost::ZERO
        );
    }

    #[test]
    fn checked_draw_sums_and_overflow_return_errors() {
        let program = validate_shader(SOURCE).unwrap();
        let compile_cost = program.compile_cost();
        let first = compile_cost.runtime_draw_cost(100, 2).unwrap();
        let second = compile_cost.runtime_draw_cost(40, 3).unwrap();
        let total = ShaderDrawCost::checked_sum([first, second]).unwrap();
        assert_eq!(total.get(), first.get() + second.get());
        assert_eq!(
            ShaderDrawCost::checked_sum([]).unwrap(),
            ShaderDrawCost::ZERO
        );

        assert_eq!(
            compile_cost.runtime_draw_cost(u64::MAX, 2),
            Err(ShaderCostError::ArithmeticOverflow)
        );
        let wide = ShaderCompileCost::try_from_ir_metrics(0, u32::MAX as usize, 0).unwrap();
        let pixels = u64::MAX / u64::from(u32::MAX);
        assert_eq!(
            wide.runtime_draw_cost(pixels, 2),
            Err(ShaderCostError::ArithmeticOverflow)
        );
        assert_eq!(
            checked_add_u64(u64::MAX, 1),
            Err(ShaderCostError::ArithmeticOverflow)
        );
        assert_eq!(
            checked_mul_u64(u64::MAX, 2),
            Err(ShaderCostError::ArithmeticOverflow)
        );
        assert_eq!(
            ShaderDrawCost::checked_sum([ShaderDrawCost(u64::MAX), first]),
            Err(ShaderCostError::ArithmeticOverflow)
        );

        if let Some(too_large) = u64::from(u32::MAX)
            .checked_add(1)
            .and_then(|value| usize::try_from(value).ok())
        {
            assert_eq!(
                ShaderCompileCost::try_from_ir_metrics(too_large, 0, 0),
                Err(ShaderCostError::ConversionOverflow)
            );
        }
    }

    #[test]
    fn stable_ids_identify_programs_resources_and_passes_without_indexes() {
        let first = validate_shader(SOURCE).unwrap();
        let same = validate_shader(SOURCE).unwrap();
        let changed = validate_shader(&SOURCE.replace("accent", "base")).unwrap();

        assert_eq!(first.id(), same.id());
        assert_eq!(first.fragment_pass_id(), same.fragment_pass_id());
        assert_ne!(first.id(), changed.id());
        assert_ne!(first.fragment_pass_id(), changed.fragment_pass_id());
        assert_eq!(first.hash(), same.hash());
        assert_ne!(first.hash(), changed.hash());

        let files = nanatype_pkg::MemoryFiles::new(&[("shader.wgsl", SOURCE.as_bytes())]);
        let mut decoded_texture_bytes = 0;
        let loaded = crate::load_program_cached(
            crate::ProgramInput::Effect,
            "shader.wgsl",
            vec![],
            &files,
            &mut decoded_texture_bytes,
        )
        .unwrap();
        assert_eq!(first.id(), loaded.id());
        assert_eq!(first.fragment_pass_id(), loaded.fragment_pass_id());
        assert_eq!(first.hash(), loaded.hash());
        assert_eq!(first.compile_cost(), loaded.compile_cost());

        let bytes: Arc<[u8]> = vec![1, 2, 3, 4].into();
        let texture = ShaderTexture::new([1, 1], Arc::clone(&bytes));
        let texture_id = texture.resource_id();
        assert_eq!(texture_id, texture.resource_id());

        // Equal size and bytes identify the same resource regardless of allocation.
        let same_texture = ShaderTexture::new([1, 1], Arc::clone(&bytes));
        assert_eq!(same_texture.resource_id(), texture_id);
        let equal_bytes = ShaderTexture::new([1, 1], vec![1, 2, 3, 4].into());
        assert_eq!(equal_bytes.resource_id(), texture_id);

        let different_texture = ShaderTexture::new([1, 1], vec![1, 2, 3, 5].into());
        assert_ne!(texture_id, different_texture.resource_id());
        assert_ne!(
            texture_id,
            ShaderTexture::new([2, 1], Arc::clone(&bytes)).resource_id()
        );
        assert_eq!(texture.byte_len().unwrap(), 4);
        assert_eq!(texture.size(), [1, 1]);
        assert_eq!(texture.bytes(), &[1, 2, 3, 4]);
    }

    #[test]
    fn program_identity_uses_cached_texture_resources() {
        let first_texture = ShaderTexture::new([1, 1], Arc::from([1, 2, 3, 4]));
        let same_texture = ShaderTexture::new([1, 1], Arc::from([1, 2, 3, 4]));
        let changed_texture = ShaderTexture::new([1, 1], Arc::from([1, 2, 3, 5]));

        let first =
            crate::program_fingerprint(crate::ProgramInput::Effect, "source", &[first_texture]);
        let same =
            crate::program_fingerprint(crate::ProgramInput::Effect, "source", &[same_texture]);
        let changed =
            crate::program_fingerprint(crate::ProgramInput::Effect, "source", &[changed_texture]);

        assert_eq!(first, same);
        assert_ne!(first, changed);
        assert_ne!(
            ShaderProgramId::from_digest(&first),
            ShaderProgramId::from_digest(&changed)
        );
        assert_ne!(
            ShaderPassId::from_program_digest(&first),
            ShaderPassId::from_program_digest(&changed)
        );
    }
}
