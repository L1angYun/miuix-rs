// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// WGSL adaptation of the Apache-2.0 GlassShader.kt and GlassMaterials.kt.

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var bilinear: sampler;
// xy: one reduced texel along the blur axis, z: sigma in texels, w: dark mode.
@group(0) @binding(2) var<uniform> kernel: vec4f;

struct Vertex {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn fullscreen(@builtin(vertex_index) i: u32) -> Vertex {
    let uv = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return Vertex(vec4f(uv * vec2f(2, -2) + vec2f(-1, 1), 0, 1), uv);
}

// PuredThinGlass is defined on straight, gamma-encoded channels.
fn material(rgb: vec3f) -> vec3f {
    if kernel.w == 0.0 {
        // Plus darker, white soft light, white hard light.
        let d = max(rgb - 5.0 / 255.0, vec3f(0));
        let soft = select(sqrt(d), ((16.0 * d - 12.0) * d + 4.0) * d, d <= vec3f(0.25));
        return mix(mix(d, soft, 0.6), vec3f(1), 0.4);
    }

    // Plus darker, luminosity with gamut clipping, overlay.
    let d = max(rgb - 26.0 / 255.0, vec3f(0));
    let l = 86.0 / 255.0;
    var c = d + (l - dot(d, vec3f(0.3, 0.59, 0.11)));
    let low = min(min(c.r, c.g), c.b);
    let high = max(max(c.r, c.g), c.b);
    if low < 0.0 { c = l + (c - l) * (l / (l - low)); }
    if high > 1.0 { c = l + (c - l) * ((1.0 - l) / (high - l)); }
    let x = mix(d, c, 0.4);
    let overlay = select(1.0 - 2.0 * (1.0 - x) * (192.0 / 255.0),
                         2.0 * x * (63.0 / 255.0), x <= vec3f(0.5));
    return mix(x, overlay, 0.6);
}

@fragment
fn gaussian(v: Vertex) -> @location(0) vec4f {
    // A bilinear fetch on the first pass also averages a 2x2 pixel block.
    var sum = textureSampleLevel(source, bilinear, v.uv, 0.0);
    var total = 1.0;
    let radius = i32(ceil(3.0 * kernel.z));
    for (var i = 1; i <= radius; i++) {
        let x = f32(i) / kernel.z;
        let weight = exp(-0.5 * x * x);
        let delta = kernel.xy * f32(i);
        sum += weight * (textureSampleLevel(source, bilinear, v.uv - delta, 0.0)
                       + textureSampleLevel(source, bilinear, v.uv + delta, 0.0));
        total += 2.0 * weight;
    }
    let color = sum / total;
    if kernel.y == 0.0 || color.a == 0.0 { return color; }
    return vec4f(material(color.rgb / color.a) * color.a, color.a);
}
