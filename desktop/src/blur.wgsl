// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// WGSL adaptation of the Apache-2.0 GlassShader.kt, GlassMaterials.kt,
// BlurEffect.kt and Shaders.kt.

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var bilinear: sampler;
struct BlurParams {
    // xy: sample step, z: sigma, w: light/dark glass (0/1), raw (2),
    // progressive (3), isolated foreground (4), light/dark overlay glass (5/6).
    kernel: vec4f,
    // Original source region in normalized screen coordinates.
    region: vec4f,
    // Top / Bottom / Left / Right, start, end, falloff exponent.
    // For glass, x instead selects thin (0), popup (1) or action (2).
    ramp: vec4f,
    // Brightness, contrast, saturation, dither coefficient.
    controls: vec4f,
}
@group(0) @binding(2) var<uniform> params: BlurParams;

struct Vertex {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn fullscreen(@builtin(vertex_index) i: u32) -> Vertex {
    let uv = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return Vertex(vec4f(uv * vec2f(2, -2) + vec2f(-1, 1), 0, 1), uv);
}

// GlassMaterials.kt applies ordered blends to straight, gamma-encoded channels.
fn material(rgb: vec3f) -> vec3f {
    let preset = params.ramp.x;
    let light = params.kernel.w == 0.0 || params.kernel.w == 5.0;
    if preset == 2.0 {
        if light {
            // Overlay #33f9f9f9 then hard light #b3ffffff.
            let overlay = select(1.0 - 2.0 * (1.0 - rgb) * (6.0 / 255.0),
                                 2.0 * rgb * (249.0 / 255.0), rgb <= vec3f(0.5));
            return mix(mix(rgb, overlay, 0.2), vec3f(1), 179.0 / 255.0);
        }
        // Color burn #75000000 then source-over #52000000.
        let burn = 1.0 - min(vec3f(1), (1.0 - rgb) / 0.0001);
        return mix(rgb, burn, 117.0 / 255.0) * (173.0 / 255.0);
    }
    let popup = preset == 1.0;
    if light {
        // Plus darker, white soft light, white hard light.
        let d = max(rgb - 5.0 / 255.0, vec3f(0));
        let soft = select(sqrt(d), ((16.0 * d - 12.0) * d + 4.0) * d, d <= vec3f(0.25));
        return mix(mix(d, soft, 0.6), vec3f(1), select(0.4, 0.6, popup));
    }

    // Plus darker, luminosity with gamut clipping, overlay.
    let d = max(rgb - 26.0 / 255.0, vec3f(0));
    let l = select(86.0, 108.0, popup) / 255.0;
    var c = d + (l - dot(d, vec3f(0.3, 0.59, 0.11)));
    let low = min(min(c.r, c.g), c.b);
    let high = max(max(c.r, c.g), c.b);
    if low < 0.0 { c = l + (c - l) * (l / (l - low)); }
    if high > 1.0 { c = l + (c - l) * ((1.0 - l) / (high - l)); }
    let x = mix(d, c, select(0.4, 0.6, popup));
    if popup {
        // Soft light #99060606.
        let soft = x - (1.0 - 12.0 / 255.0) * x * (1.0 - x);
        return mix(x, soft, 0.6);
    }
    let overlay = select(1.0 - 2.0 * (1.0 - x) * (192.0 / 255.0),
                         2.0 * x * (63.0 / 255.0), x <= vec3f(0.5));
    return mix(x, overlay, 0.6);
}

fn sample_scene(uv: vec2f) -> vec4f {
    var at = uv;
    if params.kernel.w == 4.0 {
        // Foreground effects may not pull neighboring controls into the blur.
        let region = params.region;
        let inset = min(vec2f(0.5) / vec2f(textureDimensions(source, 0)), (region.zw - region.xy) * 0.5);
        at = clamp(at, region.xy + inset, region.zw - inset);
    }
    return textureSampleLevel(source, bilinear, at, 0.0);
}

// Measure from the strongest edge. The endpoints can be reversed.
fn progressive(uv: vec2f) -> f32 {
    let region = params.region;
    let local = (uv - region.xy) / (region.zw - region.xy);
    let ramp = params.ramp;
    var t = select(local.y, local.x, ramp.x >= 2.0);
    if ramp.x == 1.0 || ramp.x == 3.0 { t = 1.0 - t; }
    let span = ramp.z - ramp.y;
    let raw = clamp((t - ramp.y) / select(span, 1e-6, abs(span) < 1e-6), 0.0, 1.0);
    if ramp.w == 1.0 { return 1.0 - raw; }
    return 1.0 - pow(raw, ramp.w);
}

fn adjust(color: vec4f, xy: vec2f) -> vec4f {
    let controls = params.controls;
    if color.a <= 0.001 || all(controls == vec4f(0, 1, 1, 0)) { return color; }
    var c = color.rgb / color.a;
    if controls.x != 0.0 {
        // Approximate linear brightness, then contrast and saturation in sRGB.
        c = sqrt(mix(c * c, vec3f(select(0.0, 1.0, controls.x > 0.0)), abs(controls.x)));
    }
    if controls.y != 1.0 { c = (c - 0.5) * controls.y + 0.5; }
    if controls.z != 1.0 {
        let lum = dot(c, vec3f(0.2126, 0.7152, 0.0722));
        c = mix(vec3f(lum), c, controls.z);
    }
    c = clamp(c, vec3f(0), vec3f(1));
    if controls.w > 0.0 {
        // Deterministic three-channel dither in output pixel coordinates.
        var p = fract(xy.xyx * vec3f(0.1031, 0.1030, 0.0973));
        p = p + dot(p, p.yxz + 33.33);
        let n = (fract((p.xxy + p.yzz) * p.zyx) - 0.5) * controls.w;
        c = clamp(c + n.xxy + n.yzz, vec3f(0), vec3f(1));
    }
    return vec4f(c * color.a, color.a);
}

@fragment
fn gaussian(v: Vertex) -> @location(0) vec4f {
    let kernel = params.kernel;
    let region = params.region;
    // The second pass for a non-glass effect writes a cropped output texture.
    var uv = v.uv;
    if kernel.w >= 2.0 && kernel.y != 0.0 {
        uv = mix(region.xy, region.zw, uv);
    }
    var sigma = kernel.z;
    if kernel.w == 3.0 {
        // Vary the kernel itself in both passes to avoid a ghost of the sharp image.
        sigma *= progressive(uv);
    }
    var sum = sample_scene(uv);
    if sigma >= 0.1 {
        // For wide non-glass kernels keep the same support but bound tap count.
        let radius = i32(ceil(3.0 * sigma));
        let taps = select(radius, min(radius, 54), kernel.w >= 2.0);
        let spacing = f32(radius) / f32(taps);
        var total = 1.0;
        for (var i = 1; i <= taps; i++) {
            let dist = f32(i) * spacing;
            let x = dist / sigma;
            let weight = exp(-0.5 * x * x);
            let delta = kernel.xy * dist;
            sum += weight * (sample_scene(uv - delta) + sample_scene(uv + delta));
            total += 2.0 * weight;
        }
        sum = sum / total;
    }
    if kernel.y == 0.0 || sum.a == 0.0 { return sum; }
    if kernel.w >= 2.0 && kernel.w < 5.0 { return adjust(sum, v.position.xy); }
    if sigma < 0.1 { return sum; }
    return vec4f(material(sum.rgb / sum.a) * sum.a, sum.a);
}
