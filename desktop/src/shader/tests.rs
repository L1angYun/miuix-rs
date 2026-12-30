// SPDX-License-Identifier: GPL-3.0-only

use super::*;

const SAMPLE: &str = "
    @group(0) @binding(2) var child: texture_2d<f32>;
    @group(0) @binding(4) var linear_sampler: sampler;
    fn shade(uv: vec2f) -> vec4f { return textureSample(child, linear_sampler, uv); }
";

#[test]
fn runtime_shader_preserves_offsets_types_and_previous_snapshots() {
    let mut shader = RuntimeShader::new(
        "
        struct Params {
            strength: f32, bias: vec3f, index: i32,
            rows: array<vec4f, 2>, tint: vec4f,
        }
        @group(0) @binding(7) var<uniform> p: Params;
        fn shade(uv: vec2f) -> vec4f { return p.tint; }
    ",
    )
    .unwrap();
    shader.set_float("strength", [0.25]).unwrap();
    shader.set_float("bias", [1., 2., 3.]).unwrap();
    shader.set_int("index", [-17777777]).unwrap();
    shader
        .set_float("rows", [4., 5., 6., 7., 8., 9., 10., 11.])
        .unwrap();
    let color = Color32::from_rgba_premultiplied(32, 64, 96, 128);
    shader.set_color("tint", color).unwrap();
    let first = shader.as_brush().unwrap();
    let word = |at: usize| f32::from_le_bytes(first.0.bytes[at..at + 4].try_into().unwrap());
    assert_eq!(word(0), 0.25);
    assert_eq!(word(4), 0.);
    assert_eq!(word(16), 1.);
    assert_eq!(word(24), 3.);
    assert_eq!(&first.0.bytes[28..32], &(-17777777i32).to_le_bytes());
    assert_eq!(word(48), 8.);
    assert_eq!(word(64), 32. / 255.);
    assert_eq!(word(76), 128. / 255.);
    assert!(shader.set_float("index", [1.]).is_err());
    assert!(shader.set_int("unknown", [1]).is_err());
    assert!(shader.set_float("bias", [1., 2.]).is_err());
    assert_eq!(shader.as_brush().unwrap().0.bytes, first.0.bytes);
    shader.set_float("strength", [0.75]).unwrap();
    assert_eq!(word(0), 0.25);
    assert_ne!(shader.as_brush().unwrap().0.bytes, first.0.bytes);
}

#[test]
fn runtime_shader_accepts_material_wgsl_and_separate_uniform_bindings() {
    let source = [
        miuix::MATERIAL_WGSL,
        "
        @group(0) @binding(0) var<uniform> profile: array<vec4f, 6>;
        @group(0) @binding(3) var<uniform> brush_extent: vec2f;
        fn shade(uv: vec2f) -> vec4f {
            return vec4f(saturate(0.5 - miuix_glass_sdf(uv * brush_extent, profile)));
        }
    ",
    ]
    .concat();
    let mut shader = RuntimeShader::new(&source).unwrap();
    let silhouette = miuix::GlassShape::CAPSULE
        .silhouette(egui::vec2(120., 48.), false, 1.5)
        .unwrap();
    shader
        .set_float("profile", silhouette.shader_uniforms().as_flattened())
        .unwrap();
    shader.set_float("brush_extent", [180., 72.]).unwrap();
    assert_eq!(shader.as_brush().unwrap().0.bytes.len(), 112);
}

#[test]
fn runtime_shader_color_does_not_overwrite_a_single_element_array() {
    let mut shader = RuntimeShader::new(
        "
        struct Style { tint: vec4f, palette: array<vec4f, 1> }
        @group(0) @binding(0) var<uniform> style: Style;
        fn shade(uv: vec2f) -> vec4f { return mix(style.tint, style.palette[0], uv.x); }
    ",
    )
    .unwrap();
    shader.set_color("tint", Color32::BLUE).unwrap();
    shader.set_float("palette", [0., 1., 0., 1.]).unwrap();
    let before = shader.as_brush().unwrap();
    assert!(matches!(
        shader.set_color("palette", Color32::RED),
        Err(ShaderError::Uniform(_))
    ));
    assert_eq!(shader.as_brush().unwrap().0.bytes, before.0.bytes);
}

#[test]
fn runtime_shader_rejects_bad_sources_before_paint() {
    for source in [
        "bad wgsl",
        "fn shade() -> f32 { return 1.; }",
        "@group(1) @binding(0) var color: texture_2d<f32>; fn shade(uv: vec2f) -> vec4f { return vec4f(1); }",
        "@group(0) @binding(0) var<storage> m: array<i32>; fn shade(uv: vec2f) -> vec4f { return vec4f(1); }",
        "@group(0) @binding(31) var img: texture_2d<f32>; fn shade(uv: vec2f) -> vec4f { return vec4f(1); }",
    ] {
        assert!(matches!(
            RuntimeShader::new(source),
            Err(ShaderError::Source(_))
        ));
    }
}

#[test]
fn runtime_shader_inputs_are_required_checked_and_immutable() {
    let mut shader = RuntimeShader::new(SAMPLE).unwrap();
    assert!(matches!(shader.as_brush(), Err(ShaderError::Input(_))));
    let image = Arc::new(ColorImage::filled([2, 2], Color32::BLUE));
    assert!(shader.set_image("unknown", image.clone()).is_err());
    let mut invalid = (*image).clone();
    invalid.pixels.clear();
    assert!(shader.set_image("child", invalid).is_err());
    shader.set_image("child", image.clone()).unwrap();
    let first = shader.as_brush().unwrap();
    assert!(shader.set_input_shader("child", &first, [0, 5]).is_err());
    shader.set_input_shader("child", &first, [2, 3]).unwrap();
    let next = shader.as_brush().unwrap();
    shader.set_input_shader("child", &next, [1, 1]).unwrap();
    let nested = shader.as_brush().unwrap();
    assert_eq!((nested.0.depth, nested.0.max_input_side), (2, 3));
    shader.set_image("child", image.clone()).unwrap();
    let replaced = shader.as_brush().unwrap();
    assert_eq!((replaced.0.depth, replaced.0.max_input_side), (0, 2));
    assert!(matches!(&first.0.inputs[0],Some(Input::Image(src)) if Arc::ptr_eq(src,&image)));
    assert!(
        matches!(&next.0.inputs[0],Some(Input::Brush(child,[2,3])) if Arc::ptr_eq(&child.0,&first.0))
    );
    let ctx = egui::Context::default();
    assert!(!RuntimeShader::is_supported(&ctx));
    let _ = ctx.run(Default::default(), |ctx| {
        let p = ctx.layer_painter(egui::LayerId::background());
        assert_eq!(
            first.paint(&p, ctx.screen_rect()),
            Err(ShaderError::Unavailable)
        );
    });
}
