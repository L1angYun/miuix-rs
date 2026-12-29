// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// WGSL adaptation of the Apache-2.0 OS2BgFrag.kt / OS3BgFrag.kt.
// Render into an Rgba8Unorm texture at the panel's physical size.

struct Params {
    // xy = uResolution, z = uAnimTime, w = uAlphaMulti (1).
    frame: vec4f,
    // uBound, measured in normalized coordinates with bottom-left origin.
    bound: vec4f,
    // uNoiseScale, uPointRadiusMulti, uSaturateOffset, uLightOffset.
    controls: vec4f,
    // xy = uPointsAnim[i], z = uPoints[i].z, w = 0.
    points: array<vec4f, 4>,
    // uColors, straight sRGB with independent alpha.
    colors: array<vec4f, 4>,
    // Opaque page surface, or transparent when drawn as a separate layer.
    surface: vec4f,
}
@group(0) @binding(0) var<uniform> params: Params;

@vertex
fn fullscreen(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let uv = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4f(uv * vec2f(2, -2) + vec2f(-1, 1), 0, 1);
}

fn hash2(p: vec2f) -> f32 {
    var t = fract(p.xyx * 0.13);
    t += vec3f(dot(t, t.yzx + vec3f(3.333)));
    return fract((t.x + t.y) * t.z);
}

fn field_noise(x: vec2f) -> f32 {
    let i = floor(x);
    let f = fract(x);
    let u = f * f * (vec2f(3.0) - 2.0 * f);
    let a = hash2(i);
    let b = hash2(i + vec2f(1.0, 0.0));
    let c = hash2(i + vec2f(0.0, 1.0));
    let d = hash2(i + vec2f(1.0, 1.0));
    let n = mix(a, b, u.x) + (c - a) * u.y * (1.0 - u.x) + (d - b) * u.x * u.y;
    return smoothstep(0.0, 1.0, n);
}

fn grain(px: vec2f) -> f32 {
    let n = fract(52.9829189 * fract(dot(px, vec2f(0.06711056, 0.00583715))));
    return (10.0 / 255.0) * n - (5.0 / 255.0);
}

@fragment
fn about(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    // Fragment positions are pixel centers. The origin must be local to this texture.
    let uv = vec2f(pos.x / params.frame.x, 1.0 - pos.y / params.frame.y);
    // uTranslateY = 0 in BgEffectPainter.
    let at = (uv - params.bound.xy) / params.bound.zw;
    let noise = field_noise(uv * params.controls.x - vec2f(params.frame.z));
    var color = vec4f(0.0);
    for (var i = 0u; i < 4u; i++) {
        let point = params.points[i];
        let src = params.colors[i];
        let radius = point.z * params.controls.y;
        // Equivalent to the source's descending smoothstep, with ordered edges.
        let influence = smoothstep(0.0, 1.0, 1.0 - distance(at, point.xy) / radius);
        color = mix(color, vec4f(src.rgb * src.a, src.a), influence);
    }
    // Some half-height presets have no coverage below their last lobe.
    if (color.a <= 0.0) { return params.surface; }
    let rgb = color.rgb / color.a;
    // HSV desaturation at constant hue and value is a mix toward V.
    let value = max(rgb.r, max(rgb.g, rgb.b));
    let adjusted = mix(rgb, vec3f(value), noise * params.controls.z)
                 + vec3f(noise * params.controls.w);
    // Upstream adds the same noise to *all four* channels before premultiplying.
    let d = grain(pos.xy);
    let opacity = clamp(color.a, 0.0, 1.0) * params.frame.w + d;
    // BgEffectModifier draws the shader over Surface in the same pass.
    // Grain can take opacity above one. Blend before the UNORM conversion
    // so its clamp and independent alpha rounding do not brighten the field.
    let source = vec4f((adjusted + vec3f(d)) * opacity, opacity);
    return source + params.surface * (1.0 - opacity);
}
