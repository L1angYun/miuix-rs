// SPDX-License-Identifier: GPL-3.0-only

//! A 180 x 72 pixel glass swatch. Run `cargo run --example material_wgsl`
//! to emit WGSL, or append `-- --profile` and redirect the 96 uniform bytes.
//! Use `-- --shadow` for the 32 shadow bytes described in docs/MATERIALS.md.
//! In a WebGPU host bind the profile at group 0, binding 0. Draw three
//! vertices with `triangle` and `swatch` into a non-sRGB RGBA8 target.

use miuix::{GlassSilhouette, MATERIAL_WGSL};

const HOST: &str = r#"
@group(0) @binding(0) var<uniform> profile: array<vec4f, 6>;

@vertex
fn triangle(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4f(corner * 2.0 - vec2f(1.0), 0.0, 1.0);
}

const surface_rgb = vec3f(0.42, 0.62, 0.95);

fn rim_at(p: vec2f) -> vec4f {
    // A 12 pixel band, power 4, opaque surface. The angular range is 1.4 pi.
    return miuix_glass_rim(p, profile, vec3f(12.0, 4.0, 1.0),
        vec4f(-0.4, 0.6, -0.8, 1.4f * 3.14159265f), vec2f(1.4, 0.8), surface_rgb);
}

@fragment
fn swatch(@builtin(position) p: vec4f) -> @location(0) vec4f {
    let d = miuix_glass_sdf(p.xy, profile);
    let coverage = saturate(0.5 - d);
    let depth = miuix_edge_curve(saturate(-d / 12.0), 4.0);
    let tint = surface_rgb * (0.85 + 0.15 * depth);
    // The rim already includes its coverage. Preserve the mask's alpha.
    return vec4f(min(vec3f(coverage), tint * coverage + rim_at(p.xy).rgb), coverage);
}
"#;

pub fn shader_source() -> String {
    [MATERIAL_WGSL, HOST].concat()
}

pub fn profile_bytes(field: &GlassSilhouette) -> [u8; 96] {
    let rows = field.shader_uniforms().map(|row| row.map(f32::to_le_bytes));
    let mut bytes = [0; 96];
    bytes.copy_from_slice(rows.as_flattened().as_flattened());
    bytes
}

#[cfg(not(test))]
fn main() -> std::io::Result<()> {
    use miuix::{GlassShadow, GlassShape, egui::vec2};
    use std::io::{IsTerminal, Write};

    let mut output = std::io::stdout().lock();
    if let Some(mode) = std::env::args_os().nth(1)
        && (mode == "--profile" || mode == "--shadow")
    {
        if output.is_terminal() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "Redirect the binary uniforms to a file or pipe",
            ));
        }
        let density = 1.5;
        if mode == "--shadow" {
            let rows = GlassShadow::REGULAR.shader_uniforms(density, 1.).unwrap();
            let bytes = rows.map(|row| row.map(f32::to_le_bytes));
            return output.write_all(bytes.as_flattened().as_flattened());
        }
        let field = GlassShape::corners(18., 10., 18., 10.)
            .silhouette(vec2(120., 48.), false, density)
            .unwrap();
        output.write_all(&profile_bytes(&field))
    } else {
        output.write_all(shader_source().as_bytes())
    }
}
