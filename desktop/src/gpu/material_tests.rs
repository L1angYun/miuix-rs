// SPDX-License-Identifier: GPL-3.0-only

//! Exercise the exact shader and uniform writer from the library example.

#[path = "../../../examples/material_wgsl.rs"]
mod example;

use super::{Gpu, Result};
use egui::vec2;
use miuix::{GlassShape, MATERIAL_WGSL};
use wgpu::{BufferUsages, util::DeviceExt};

const PROBE: &str = r#"
@group(0) @binding(1) var<storage, read_write> results: array<vec4f>;

@compute @workgroup_size(8, 8)
fn probe(@builtin(global_invocation_id) id: vec3u) {
    let p = vec2f(id.xy) + vec2f(0.5);
    let d = miuix_glass_sdf(p, profile);
    let g = miuix_glass_gradient(p, profile);
    results[id.y * u32(profile[0].x) + id.x] = vec4f(d, g, rim_at(p).a);
    if id.x == 0u && id.y == 0u {
        let size = profile[0].xy;
        let radii = vec4f(8.0, 0.0, 12.0, 4.0);
        results[u32(size.x * size.y)] = vec4f(
            miuix_silhouette_sdf(vec2f(0.0), size, radii, 0.5),
            miuix_silhouette_sdf(vec2f(size.x, 0.0), size, radii, 1.0),
            miuix_silhouette_sdf(size, size, radii, 1.0),
            miuix_silhouette_sdf(size * 0.5, size, radii, 1.0));
    }
    // A 1344 x 682 pt panel at 6x without allocating an 8K target. Probe
    // straight edges so the answer is independent of the SDF implementation.
    if id.x < 5u && id.y < 2u {
        var wide_profile = profile;
        wide_profile[0] = vec4f(8064.0, 4092.0, profile[0].zw);
        let gap = select((f32(id.x) - 1.0) * 16.0, 0.25, id.x == 4u);
        let top = id.y == 1u;
        let local = select(vec2f(8065.5 + gap, 2046.0), vec2f(4032.0, -3.5 - gap), top);
        let params = vec4f(1.5, -3.5, 32.0, select(0.5, 1.0, top));
        let base = u32(profile[0].x * profile[0].y) + 1u;
        results[base + id.y * 5u + id.x] = miuix_glass_shadow(
            local, wide_profile, params, vec4f(1.0, 0.5, 0.25, 0.5));
    }
}
"#;

fn probe_source() -> String {
    let mut source = example::shader_source();
    source.push_str(PROBE);
    source
}

#[test]
fn material_wgsl_needs_no_bindings_and_composes_with_both_hosts() {
    use wgpu::naga::{
        AddressSpace, ArraySize, Scalar, ShaderStage, TypeInner, VectorSize,
        front::wgsl,
        valid::{Capabilities, ValidationFlags, Validator},
    };

    let validate = |source: &str| {
        let module =
            wgsl::parse_str(source).unwrap_or_else(|e| panic!("{}", e.emit_to_string(source)));
        Validator::new(ValidationFlags::all(), Capabilities::empty())
            .validate(&module)
            .unwrap();
        module
    };
    let bare = validate(MATERIAL_WGSL);
    assert!(bare.global_variables.is_empty() && bare.entry_points.is_empty());
    let host = validate(&example::shader_source());
    assert_eq!(host.global_variables.len(), 1);
    assert_eq!(host.entry_points.len(), 2);
    for (stage, name) in [
        (ShaderStage::Vertex, "triangle"),
        (ShaderStage::Fragment, "swatch"),
    ] {
        assert!(
            host.entry_points
                .iter()
                .any(|e| e.stage == stage && e.name == name)
        );
    }
    let (_, profile) = host
        .global_variables
        .iter()
        .find(|(_, g)| g.name.as_deref() == Some("profile"))
        .unwrap();
    assert_eq!(profile.space, AddressSpace::Uniform);
    let binding = profile.binding.as_ref().unwrap();
    assert_eq!((binding.group, binding.binding), (0, 0));
    let TypeInner::Array {
        base,
        size: ArraySize::Constant(count),
        stride,
    } = &host.types[profile.ty].inner
    else {
        panic!("expected an array of profile rows");
    };
    assert_eq!(
        host.types[*base].inner,
        TypeInner::Vector {
            size: VectorSize::Quad,
            scalar: Scalar::F32
        }
    );
    let field = GlassShape::corners(8., 2., 0., 5.)
        .extension(1.4)
        .silhouette(vec2(56.5, 24.25), true, 1.75)
        .unwrap();
    let rows = field.shader_uniforms();
    let bytes = example::profile_bytes(&field);
    assert_eq!(count.get() as usize, rows.len());
    assert_eq!(*stride as usize, std::mem::size_of_val(&rows[0]));
    assert_eq!((*stride * count.get()) as usize, bytes.len());
    assert_eq!(rows[0], [98.875, 42.4375, 1., 0.]);
    assert_eq!(rows[1], [3.5, 14., 8.75, 0.]);
    for (value, packed) in rows.as_flattened().iter().zip(bytes.as_chunks::<4>().0) {
        assert_eq!(value.to_bits(), u32::from_le_bytes(*packed));
    }
    validate(&probe_source());
    // Composition is optional. The production blur still loads unchanged.
    validate(&[MATERIAL_WGSL, include_str!("../blur.wgsl")].concat());
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn material_wgsl_matches_software_across_corners_and_density() -> Result<()> {
    let gpu = pollster::block_on(Gpu::new(None))?;
    let device = &gpu.device;
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("Custom material host"),
        source: wgpu::ShaderSource::Wgsl(probe_source().into()),
    });
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: None,
        layout: None,
        module: &module,
        entry_point: Some("probe"),
        compilation_options: Default::default(),
        cache: None,
    });
    let size = (48 * 24 + 1 + 10) * 16;
    let buffer = |usage| {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size,
            usage,
            mapped_at_creation: false,
        })
    };
    let output = buffer(BufferUsages::STORAGE | BufferUsages::COPY_SRC);
    let read = buffer(BufferUsages::MAP_READ | BufferUsages::COPY_DST);
    let shape = GlassShape::corners(8., 2., 0., 5.).extension(1.4);
    for (shape, rtl, density) in [
        (shape, true, 1.5),
        (shape.extension(1.), false, 1.),
        (GlassShape::CAPSULE, false, 2.),
    ] {
        let field = shape
            .silhouette(vec2(48., 24.) / density, rtl, density)
            .unwrap();
        let bytes = example::profile_bytes(&field);
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: &bytes,
            usage: BufferUsages::UNIFORM,
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: output.as_entire_binding(),
                },
            ],
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(6, 3, 1);
        }
        encoder.copy_buffer_to_buffer(&output, 0, &read, 0, size);
        gpu.queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        let slice = read.slice(..);
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        device.poll(wgpu::PollType::Wait)?;
        rx.recv()??;
        {
            let mapped = slice.get_mapped_range();
            let (pixels, extra) = mapped.split_at(48 * 24 * 16);
            let (extra, shadows) = extra.split_at(16);
            // Original SDF at top left: the 12 px tile contributes 3.251624,
            // the rounded box contributes 8 * (sqrt(2) - 1). The other
            // samples exercise square, capsule and interior fallback paths.
            let expected = [3.282_666_2, 0., 12. * (std::f32::consts::SQRT_2 - 1.), -12.];
            for (bytes, value) in extra.as_chunks::<4>().0.iter().zip(expected) {
                let actual = f32::from_le_bytes(*bytes);
                assert!((actual - value).abs() < 0.002, "{actual} vs {value}");
            }
            // Inside, contour, halfway, cutoff and a quarter-pixel outside.
            // The right edge is quadratic and the top edge is linear.
            let near = 127.0 / 128.0;
            let falloffs = [1., 1., 0.25, 0., near * near, 1., 1., 0.5, 0., near];
            for (pixel, factor) in shadows.as_chunks::<16>().0.iter().zip(falloffs) {
                let expected = [0.5, 0.25, 0.125, 0.5].map(|v| v * factor);
                for (bytes, value) in pixel.as_chunks::<4>().0.iter().zip(expected) {
                    let actual = f32::from_le_bytes(*bytes);
                    assert!((actual - value).abs() < 1e-4, "shadow: {actual} vs {value}");
                }
            }
            for (i, pixel) in pixels.as_chunks::<16>().0.iter().enumerate() {
                let p = vec2((i % 48) as f32 + 0.5, (i / 48) as f32 + 0.5);
                let channel = |j: usize| f32::from_le_bytes(pixel[j..j + 4].try_into().unwrap());
                assert!(
                    (channel(0) - field.distance(p)).abs() < 0.002,
                    "distance at {p:?}"
                );
                assert!(
                    (vec2(channel(4), channel(8)) - field.gradient(p)).length() < 0.005,
                    "gradient at {p:?}"
                );
                let alpha = channel(12);
                assert!((0.0..=1.0).contains(&alpha));
                if i == 24 {
                    assert!(alpha > 0.);
                }
                if i == 12 * 48 + 24 {
                    assert_eq!(alpha, 0.);
                }
            }
        }
        read.unmap();
    }
    Ok(())
}

// Sample the production egui draw on black, without the
// separate material-shader example, a blur pass, or any rounded corners.
#[test]
#[ignore = "requires a wgpu adapter"]
fn glass_edge_straight_readback() -> Result<()> {
    use egui::{Color32, Id, Pos2, RawInput, Rect, Ui, UiBuilder, pos2};
    use miuix::{EdgeStroke, GlassStyles};
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    let ctx = egui::Context::default();
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(192., 128.));
    let output = ctx.run(
        RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ctx| {
            let ui = Ui::new(
                ctx.clone(),
                Id::new("edge"),
                UiBuilder::new().max_rect(screen),
            );
            ui.painter()
                .rect_filled(screen.expand(1.), 0, Color32::BLACK);
            let style = GlassStyles::COMMON_MEDIUM_REGULAR_DARK;
            let mut unshaded = style;
            unshaded.background.un_shade = 1.;
            for (top, height) in [(8., 4.), (20., 8.)] {
                GlassShape::RECTANGLE.draw_glass_edge(
                    &ui,
                    Rect::from_min_size(pos2(8., top), vec2(80., height)),
                    EdgeStroke::bloom_big(false),
                    unshaded,
                    Color32::BLACK,
                    1.,
                );
            }
            GlassShape::RECTANGLE.draw_glass_edge(
                &ui,
                Rect::from_min_size(pos2(8., 40.), vec2(160., 80.)),
                None,
                style,
                Color32::BLACK,
                1.,
            );
        },
    );
    let bytes = gpu.readback([192, 128], &ctx, output)?;
    for (x, y, reference) in [
        (48usize, 8usize, 58u8),
        (48, 9, 34),
        (48, 20, 58),
        (48, 21, 34),
        (88, 40, 26),
    ] {
        let i = (y * 192 + x) * 4;
        // Pixel-centre samples of the upstream straight-edge lighting equations.
        assert_eq!(
            &bytes[i..i + 4],
            &[reference, reference, reference, 255],
            "edge light at ({x},{y})"
        );
    }
    Ok(())
}
