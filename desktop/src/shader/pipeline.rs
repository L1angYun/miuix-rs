// SPDX-License-Identifier: GPL-3.0-only

use super::{ShaderError, program::Program};
use wgpu::*;

// Native wgpu 25 resolves pop_error_scope synchronously. Scope creation
// errors here so a rejected module is never inserted into the pipeline cache.
pub(super) fn checked<T>(device: &Device, make: impl FnOnce() -> T) -> Result<T, ShaderError> {
    device.push_error_scope(ErrorFilter::OutOfMemory);
    device.push_error_scope(ErrorFilter::Internal);
    device.push_error_scope(ErrorFilter::Validation);
    let result = make();
    let mut error = None;
    for _ in 0..3 {
        error = error.or(pollster::block_on(device.pop_error_scope()));
    }
    match error {
        Some(e) => Err(ShaderError::Backend(e.to_string())),
        None => Ok(result),
    }
}

pub(super) fn compile(
    device: &Device,
    program: &Program,
    format: TextureFormat,
) -> Result<RenderPipeline, ShaderError> {
    // Explicit layouts preserve declarations even if a shader ignores a field
    // or a texture. Only the built-in draw parameters reach the vertex stage.
    let uniform = BindingType::Buffer {
        ty: BufferBindingType::Uniform,
        has_dynamic_offset: false,
        min_binding_size: None,
    };
    let mut entries = vec![BindGroupLayoutEntry {
        binding: 31,
        ty: uniform,
        visibility: ShaderStages::VERTEX_FRAGMENT,
        count: None,
    }];
    let mut add = |binding, ty| {
        entries.push(BindGroupLayoutEntry {
            binding,
            ty,
            visibility: ShaderStages::FRAGMENT,
            count: None,
        })
    };
    for (binding, _) in &program.uniforms {
        add(*binding, uniform);
    }
    if let Some(binding) = program.sampler {
        add(binding, BindingType::Sampler(SamplerBindingType::Filtering));
    }
    for &(_, binding) in &program.textures {
        add(
            binding,
            BindingType::Texture {
                sample_type: TextureSampleType::Float { filterable: true },
                view_dimension: TextureViewDimension::D2,
                multisampled: false,
            },
        );
    }
    let module = checked(device, || {
        device.create_shader_module(ShaderModuleDescriptor {
            label: Some("Miuix brush"),
            source: ShaderSource::Wgsl(program.source.as_ref().into()),
        })
    })?;
    checked(device, || {
        let group = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: None,
            entries: &entries,
        });
        let layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[&group],
            push_constant_ranges: &[],
        });
        device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("Miuix brush"),
            layout: Some(&layout),
            vertex: VertexState {
                module: &module,
                entry_point: Some("miuix_rt_vertex"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(FragmentState {
                module: &module,
                entry_point: Some("miuix_rt_fragment"),
                targets: &[Some(ColorTargetState {
                    format,
                    blend: Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview: None,
            cache: None,
        })
    })
}
