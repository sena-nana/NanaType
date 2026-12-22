//! Persistent 2-worker shader compilation & rest-frame blit pipelines.
use nana_ui::{GpuTextureFormat, wgpu};
use nanatype_wgsl::ShaderProgram;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use super::super::effects::{
    FULLSCREEN_QUAD_WGSL, compiler_pool, create_premultiplied_pipeline, linear_sampler,
    sampler_bgl_entry, texture_bgl_entry, uniform_bgl_entry,
};
use super::SLOT_BYTES;

pub(super) static COMPILED: AtomicU64 = AtomicU64::new(0);
/// Compiles turned away while both compiler slots were busy; the draw retries
/// on a later frame (see `warming`).
pub(super) static REFUSED: AtomicU64 = AtomicU64::new(0);

pub(super) struct Pipeline {
    pub uploaded: AtomicBool,
    pub pipeline: wgpu::RenderPipeline,
    pub layout: wgpu::BindGroupLayout,
    pub textures: [wgpu::Texture; 2],
    pub sampler: wgpu::Sampler,
}

pub(super) struct Pending {
    pub value: Arc<OnceLock<Result<Arc<Pipeline>, String>>>,
    pub texture_bytes: usize,
}

/// Copies rest frames into the destination.
pub(super) struct Blit {
    pub pipeline: wgpu::RenderPipeline,
    pub layout: wgpu::BindGroupLayout,
    pub sampler: wgpu::Sampler,
}

pub(super) fn active_compiles() -> usize {
    compiler_pool().active_slots()
}

/// Submit a shader compilation to the persistent 2-worker pool.
/// Returns `None` if both worker slots are currently busy (`REFUSED` incremented).
pub(super) fn try_compile_async(
    device: wgpu::Device,
    format: GpuTextureFormat,
    program: Arc<ShaderProgram>,
    texture_bytes: usize,
) -> Option<Pending> {
    let value = Arc::new(OnceLock::new());
    let result = Arc::clone(&value);
    let submitted = compiler_pool().try_submit(move || {
        let compiled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            compile(&device, format, &program).map(Arc::new)
        }))
        .unwrap_or_else(|_| Err("GPU shader compiler failed".into()));
        let _ = result.set(compiled);
    });
    if !submitted {
        REFUSED.fetch_add(1, Ordering::Relaxed);
        return None;
    }
    COMPILED.fetch_add(1, Ordering::Relaxed);
    Some(Pending {
        value,
        texture_bytes,
    })
}

fn compile(
    device: &wgpu::Device,
    format: GpuTextureFormat,
    program: &ShaderProgram,
) -> Result<Pipeline, String> {
    let oom = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
    let internal = device.push_error_scope(wgpu::ErrorFilter::Internal);
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let result = (|| {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("skin shader ABI 2"),
            entries: &[
                uniform_bgl_entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT, Some(192)),
                texture_bgl_entry(1, true),
                sampler_bgl_entry(2, true),
                texture_bgl_entry(3, true),
                texture_bgl_entry(4, true),
                uniform_bgl_entry(5, wgpu::ShaderStages::FRAGMENT, Some(SLOT_BYTES as u64)),
            ],
        });
        // `fx_mask` is uploaded as R8Unorm (1 byte/texel); `SHADER_WRAPPER` samples `.r`.
        let source = format!("{}\n{}", program.source(), nanatype_wgsl::SHADER_WRAPPER);
        let pipeline = create_premultiplied_pipeline(
            device,
            "validated skin shader",
            &layout,
            &source,
            "fx_vertex",
            "fx_fragment",
            &[],
            format.wgpu(),
        );
        let sampler = linear_sampler(device, "skin clamp sampler");
        let mut textures = vec![];
        for i in 0..2 {
            let size = program.textures().get(i).map_or([1, 1], |t| t.size());
            textures.push(device.create_texture(&wgpu::TextureDescriptor {
                label: Some("skin texture"),
                size: wgpu::Extent3d {
                    width: size[0],
                    height: size[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            }));
        }
        Ok(Pipeline {
            uploaded: AtomicBool::new(false),
            pipeline,
            layout,
            textures: textures.try_into().map_err(|_| "texture count")?,
            sampler,
        })
    })();
    let errors = [
        pollster::block_on(scope.pop()),
        pollster::block_on(internal.pop()),
        pollster::block_on(oom.pop()),
    ];
    if let Some(e) = errors.into_iter().flatten().next() {
        return Err(e.to_string());
    }
    result
}

pub(super) fn blit_pipeline(device: &wgpu::Device, format: GpuTextureFormat) -> Blit {
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("skin rest frame"),
        entries: &[
            uniform_bgl_entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT, Some(32)),
            texture_bgl_entry(1, false),
            sampler_bgl_entry(2, false),
        ],
    });
    let wgsl = format!(
        "{}\n{}",
        FULLSCREEN_QUAD_WGSL,
        include_str!("../shader_rest.wgsl")
    );
    let pipeline = create_premultiplied_pipeline(
        device,
        "skin rest frame",
        &layout,
        &wgsl,
        "rest_vertex",
        "rest_fragment",
        &[],
        format.wgpu(),
    );
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("skin rest frame"),
        ..Default::default()
    });
    Blit {
        pipeline,
        layout,
        sampler,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn shader_wrapper_samples_r_channel_from_r8_mask() {
        assert!(
            nanatype_wgsl::SHADER_WRAPPER
                .contains("textureSampleLevel(fx_mask, fx_sampler, uv, 0.).r"),
            "SHADER_WRAPPER must sample `.r` from R8Unorm fx_mask"
        );
        assert!(
            !nanatype_wgsl::SHADER_WRAPPER
                .contains("textureSampleLevel(fx_mask, fx_sampler, uv, 0.).a"),
            "SHADER_WRAPPER must not sample `.a` from R8Unorm fx_mask"
        );
    }
}
