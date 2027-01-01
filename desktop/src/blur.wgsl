// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// WGSL adaptation of the Apache-2.0 GlassShader.kt, GlassMaterials.kt,
// BlurEffect.kt and Shaders.kt.

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var bilinear: sampler;
struct BlurParams {
    // xy: sample step, z: sigma, w: light/dark glass (0/1), raw (2),
    // progressive (3), isolated foreground (4), light/dark overlay glass (5/6),
    // precomposited docked or floating navigation (7).
    kernel: vec4f,
    // Original source region in normalized screen coordinates.
    region: vec4f,
    // Progressive: horizontal axis, full-strength pixel, signed inverse
    // span in physical pixels, exponent. Independent of the cropped output.
    // For glass, x selects thin (0), popup (1) or action (2).
    // y marks a dialog's premultiplied SrcAtop color in bounds.
    ramp: vec4f,
    // Brightness, contrast, saturation, dither coefficient.
    controls: vec4f,
    // BlurSection: blend preset, dark theme, DstIn (2 = opaque input), enabled.
    demo: vec4f,
    // First and last fully covered sample centers of the input recording.
    bounds: vec4f,
    // Glass layer or ordinary navigation tint in straight sRGB.
    // Fixed horizontal pass only: premultiplied dialog scrim.
    tint: vec4f,
}
@group(0) @binding(2) var<uniform> params: BlurParams;
@group(0) @binding(3) var coverage: texture_2d<f32>;
// Only the foreground entry point binds this extra uniform. Two symmetric
// pairs per vector; the last zw are the center weight and active pair count.
@group(0) @binding(4) var<uniform> folded: array<vec4f, 4>;
// The progressive resolve reads the bridge from binding 3 and the 1x band
// here. This entry point has no foreground weight buffer.
@group(0) @binding(5) var sharp_layer: texture_2d<f32>;

struct Vertex {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn fullscreen(@builtin(vertex_index) i: u32) -> Vertex {
    let uv = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return Vertex(vec4f(uv * vec2f(2, -2) + vec2f(-1, 1), 0, 1), uv);
}

struct SearchVertex {
    @builtin(position) position: vec4f,
    @location(0) @interpolate(flat) page: vec4u,
    @location(1) @interpolate(flat) surface: vec4u,
    @location(2) @interpolate(flat) premul: vec3u,
}

// The two animated layer weights fit in the direct draw's instance index.
// Derive the shield once per vertex, keeping the per-pixel resolve unchanged.
@vertex
fn search_vertex(@builtin(vertex_index) i: u32, @builtin(instance_index) weights: u32) -> SearchVertex {
    let uv = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    let page = vec4u(vec3u(params.kernel.rgb), (weights >> 8u) + 1u);
    let surface = vec4u(vec3u(params.region.rgb), weights & 255u);
    let premul = (surface.rgb * surface.a + vec3u(127u)) / vec3u(255u);
    return SearchVertex(vec4f(uv * vec2f(2, -2) + vec2f(-1, 1), 0, 1), page, surface, premul);
}

// GlassPage's Scaffold layer, the input shield's source-over drawRect,
// then GlassSearchOverlay's opaque results layer. Skia's 8-bit layer
// interpolation and premultiplied source-over truncate at different steps.
@fragment
fn search_fade(v: SearchVertex) -> @location(0) vec4f {
    let rgb = vec3u(round(textureLoad(source, vec2i(v.position.xy), 0).rgb * 255.0));
    let page = v.page.rgb;
    let page_weight = v.page.a;
    let surface = v.surface.rgb;
    let alpha = v.surface.a;
    let scaffold = (rgb * page_weight + page * (256u - page_weight)) >> vec3u(8u);
    let shield = ((scaffold * (256u - alpha)) >> vec3u(8u)) + v.premul;
    let body = (shield * (255u - alpha) + surface * (alpha + 1u)) >> vec3u(8u);
    return vec4f(vec3f(body) / 255.0, 1.0);
}

fn luminosity(d: vec3f, l: f32) -> vec3f {
    var c = d + (l - dot(d, vec3f(0.3, 0.59, 0.11)));
    let low = min(min(c.r, c.g), c.b);
    let high = max(max(c.r, c.g), c.b);
    if low < 0.0 { c = l + (c - l) * (l / (l - low)); }
    if high > 1.0 { c = l + (c - l) * ((1.0 - l) / (high - l)); }
    return c;
}

// GlassMaterials.kt applies ordered blends to straight, gamma-encoded channels.
fn material(rgb: vec3f, light: bool) -> vec3f {
    let preset = params.ramp.x;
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
        let x = mix(d, soft, 0.6);
        if params.tint.a > 0.0 { return mix(x, params.tint.rgb, params.tint.a); }
        return mix(x, vec3f(1), select(0.4, 0.6, popup));
    }

    // Plus darker, luminosity with gamut clipping, overlay.
    let d = max(rgb - 26.0 / 255.0, vec3f(0));
    let l = select(86.0, 108.0, popup) / 255.0;
    let x = mix(d, luminosity(d, l), select(0.4, 0.6, popup));
    if params.tint.a > 0.0 { return mix(x, params.tint.rgb, params.tint.a); }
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
    if params.kernel.w < 2.0 || params.demo.w != 0.0 {
        at = clamp(at, params.bounds.xy, params.bounds.zw);
    } else if params.kernel.w == 4.0 {
        // Foreground effects may not pull neighboring controls into the blur.
        let region = params.region;
        let inset = min(vec2f(0.5) / vec2f(textureDimensions(source, 0)), (region.zw - region.xy) * 0.5);
        at = clamp(at, region.xy + inset, region.zw - inset);
    }
    let color = textureSampleLevel(source, bilinear, at, 0.0);
    // BackdropEffects.kt chains colorControls before blur. Apply exactly once
    // in the horizontal pass so brightening a sharp edge cannot bleach it.
    if params.kernel.y == 0.0 && params.demo.w != 0.0 &&
       any(params.controls.xyz != vec3f(0, 1, 1)) {
        return adjust(color);
    }
    return color;
}

fn progressive(xy: vec2f) -> f32 {
    let ramp = params.ramp;
    let t = select(xy.y, xy.x, ramp.x != 0.0);
    let raw = saturate((t - ramp.y) * ramp.z);
    // ProgressiveBlur evaluates the user curve before easing the clear end.
    // The radius and the inline tint share this exact ramp.
    var curved = raw;
    if ramp.w == 0.5 { curved = sqrt(raw); }
    else if ramp.w == 0.25 { curved = sqrt(sqrt(raw)); }
    else if ramp.w != 1.0 && raw > 0.0 { curved = pow(raw, ramp.w); }
    return 1.0 - smoothstep(0.0, 1.0, curved);
}

// Shaders.kt's fractional loop. The host supplies a box-compensated radius
// for each reduced tier. At 1x the direct path uses physical pixel sigma.
fn progressive_kernel(uv: vec2f, strength: f32, max_radius: f32) -> vec4f {
    let kernel = params.kernel;
    let radius = max_radius * strength;
    var color = sample_scene(uv);
    if max_radius < 0.5 || radius <= 0.004 { return color; }
    let sigma = 0.5 * radius + 0.5;
    var step = exp2(-0.7213475 / (sigma * sigma));
    let ratio = step * step;
    var weight = 1.0;
    var total = 0.0;
    let adjust_first = kernel.y == 0.0 && params.demo.w != 0.0 &&
        any(params.controls.xyz != vec3f(0, 1, 1));
    for (var a = 1.0; a < radius + 1.0; a += 2.0) {
        let fraction = saturate(radius + 1.0 - a);
        if fraction <= 0.001 { break; }
        weight *= step;
        step *= ratio;
        let wa = fraction * weight;
        weight *= step;
        step *= ratio;
        let wb = saturate(radius - a) * weight;
        let pair = wa + wb;
        if adjust_first {
            // Nonlinear color controls must see the two original colors.
            let da = kernel.xy * a;
            let db = kernel.xy * (a + 1.0);
            color += (sample_scene(uv - da) + sample_scene(uv + da)) * wa;
            color += (sample_scene(uv - db) + sample_scene(uv + db)) * wb;
        } else {
            // A bilinear fetch at the weighted offset covers both taps.
            let delta = kernel.xy * (a + wb / pair);
            color += (sample_scene(uv - delta) + sample_scene(uv + delta)) * pair;
        }
        total += pair;
    }
    return color / (1.0 + 2.0 * total);
}

fn adjust(color: vec4f) -> vec4f {
    let controls = params.controls;
    if color.a <= 0.001 || all(controls.xyz == vec3f(0, 1, 1)) { return color; }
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
    return vec4f(saturate(c) * color.a, color.a);
}

// Logo Blend: remap only CIE Lab L*, preserving a* and b*. Moving all
// three normalized XYZ cube roots by the same amount leaves both intact.
fn logo_lab(c: vec3f, dark: bool) -> vec3f {
    let rgb = select(c / 12.92, pow((c + 0.055) / 1.055, vec3f(2.4)), c > vec3f(0.04045));
    let xyz = vec3f(dot(rgb, vec3f(0.4124, 0.3576, 0.1805)),
                    dot(rgb, vec3f(0.2126, 0.7152, 0.0722)),
                    dot(rgb, vec3f(0.0193, 0.1192, 0.9505)));
    let white = vec3f(0.95047, 1.0, 1.08883);
    let q = xyz / white;
    let f = select(7.787 * q + 16.0 / 116.0, pow(q, vec3f(1.0 / 3.0)), q > vec3f(0.008856));
    let lightness = 116.0 * f.y - 16.0;
    let mapped = mix(26.0, select(242.0, 245.0, dark), lightness / 100.0) * (100.0 / 255.0);
    let g = f + (mapped - lightness) / 116.0;
    let cube = g * g * g;
    let v = white * select((g - 16.0 / 116.0) / 7.787, cube, cube > vec3f(0.008856));
    let linear = saturate(vec3f(dot(v, vec3f(3.2406, -1.5372, -0.4986)),
                                dot(v, vec3f(-0.9689, 1.8758, 0.0415)),
                                dot(v, vec3f(0.0557, -0.2040, 1.0570))));
    return select(12.92 * linear, 1.055 * pow(linear, vec3f(1.0 / 2.4)) - 0.055, linear > vec3f(0.0031308));
}

// ColorBlendToken.kt on the opaque demo backdrop. Layer arguments keep
// the original byte values, including PlusDarker's alpha-aware subtraction.
fn overlay_color(c: vec3f, tint: vec3f, alpha: f32) -> vec3f {
    let s = tint / 255.0;
    let result = select(1.0 - 2.0 * (1.0 - s) * (1.0 - c), 2.0 * s * c, c <= vec3f(0.5));
    return mix(c, result, alpha / 255.0);
}

fn plus_darker(c: vec3f, tint: f32, alpha: f32) -> vec3f {
    let a = alpha / 255.0;
    return max(vec3f(0), c - (1.0 - tint / 255.0 * a) * a);
}

fn burn(c: vec3f, tint: f32, alpha: f32) -> vec3f {
    let result = max(vec3f(0), 1.0 - (1.0 - c) * (255.0 / tint));
    return mix(c, result, alpha / 255.0);
}

fn dodge(c: vec3f, tint: vec3f, alpha: f32) -> vec3f {
    return mix(c, min(vec3f(1), c / (1.0 - tint / 255.0)), alpha / 255.0);
}

fn demo_blend(c: vec3f) -> vec3f {
    let dark = params.demo.y > 0.0;
    switch i32(params.demo.x) {
        case 1, 2: { // Info Thin, Regular
            let thin = params.demo.x == 1.0;
            let a = select(179.0, 128.0, thin);
            let s = select(20.0, 30.0, thin);
            if dark { return plus_darker(c, s, a); }
            return saturate(c + s * a / (255.0 * 255.0));
        }
        case 3: { // Colored Thin
            if dark { return plus_darker(burn(c, 156.0, 26.0), 122.0, 51.0); }
            let d = overlay_color(c, vec3f(28), 153.0);
            return d - d * (1.0 - d) * ((1.0 - 86.0 / 255.0) * 128.0 / 255.0);
        }
        case 4: { // Colored Regular
            if dark { return overlay_color(c, vec3f(0), 112.0) * (235.0 / 255.0); }
            return saturate(overlay_color(c, vec3f(63), 128.0) + 28.0 * 230.0 / (255.0 * 255.0));
        }
        case 5: { // Colored Thick
            if dark {
                let d = overlay_color(burn(c, 122.0, 102.0), vec3f(116), 51.0);
                return mix(d, vec3f(43.0 / 255.0), 50.0 / 255.0);
            }
            let d = dodge(overlay_color(c, vec3f(189), 230.0), vec3f(43), 153.0);
            return mix(d, vec3f(156.0 / 255.0), 51.0 / 255.0);
        }
        case 6: { // Pured Regular
            if dark { return c * (138.0 / 255.0) * (173.0 / 255.0); }
            return mix(overlay_color(c, vec3f(0, 52, 249), 52.0), vec3f(1), 179.0 / 255.0);
        }
        case 7: { // Pured Thick
            if dark { return mix(c * (179.0 / 255.0), vec3f(3.0 / 255.0), 128.0 / 255.0); }
            return overlay_color(c, vec3f(0), 77.0) * (127.0 / 255.0);
        }
        case 8: { // Overlay Thin uses the same token in both themes
            let d = mix(c, luminosity(c, 169.0 / 255.0), 77.0 / 255.0);
            return plus_darker(d, 156.0, 26.0);
        }
        case 9: { // Overlay Thick
            let d = mix(c, luminosity(c, 168.0 / 255.0), select(168.0, 102.0, dark) / 255.0);
            if dark { return plus_darker(d, 156.0, 153.0); }
            return overlay_color(d, vec3f(154), 255.0);
        }
        case 10: { // Logo Blend: burn/dodge, linear light, Lab
            if dark {
                let d = dodge(c, vec3f(161), 230.0);
                return logo_lab(mix(d, saturate(d + 205.0 / 255.0), 77.0 / 255.0), true);
            }
            return logo_lab(saturate(burn(c, 74.0, 204.0) - 97.0 / 255.0), false);
        }
        case 11: { // Info Colored
            return saturate(dodge(c, vec3f(156, 39, 176), 255.0) + 15.0 / 255.0);
        }
        default: { return c; }
    }
}

// Same triangular scalar for all three channels, in premultiplied space.
fn hash_dither(color: vec4f, xy: vec2f, coeff: f32) -> vec4f {
    if coeff <= 0.0 || color.a <= 0.001 { return color; }
    var p = fract(xy.xyx * vec3f(0.1031, 0.1030, 0.0973));
    p = p + dot(p, p.yxz + 33.33);
    let h = fract((p.xx + p.yz) * p.zy);
    let grain = (h.x + h.y - 1.0) * coeff * color.a;
    return vec4f(clamp(color.rgb + grain, vec3f(0.0), vec3f(color.a)), color.a);
}

fn rgba8(color: vec4f) -> vec4f {
    return floor(saturate(color) * 255.0 + 0.5) / 255.0;
}

fn finish(color: vec4f, xy: vec2f, mask: f32, strength: f32) -> vec4f {
    var result = color;
    if params.demo.w == 0.0 { result = adjust(result); }
    if params.demo.x != 0.0 {
        let rgb = mix(result.rgb, demo_blend(result.rgb), strength);
        result = vec4f(rgb, result.a);
    }
    result = hash_dither(result, xy, params.controls.w);
    if params.demo.z != 0.0 {
        result *= mask;
    }
    return result;
}

fn sample_recording(uv: vec2f) -> vec4f {
    let at = clamp(uv, params.bounds.xy, params.bounds.zw);
    return textureSampleLevel(source, bilinear, at, 0.0);
}

fn reduce_scene(v: Vertex) -> vec4f {
    let kernel = params.kernel;
    let stage = kernel.w;
    if stage == 0.0 {
        // The first recording uses hardware bilinear filtering. Restrict it
        // to actual pixel centers so an odd edge cannot gather a neighbor.
        let at = params.ramp.xy + v.position.xy * kernel.xy;
        if kernel.z > 0.0 {
            // Mean of a 2x2 footprint. At a fractional origin the two
            // samples per axis integrate both partial edge pixels.
            let d = vec2f(0.5) / vec2f(textureDimensions(source, 0));
            let e = vec2f(d.x, -d.y);
            let a = params.bounds.xy;
            let b = params.bounds.zw;
            if kernel.z < 3.0 {
                let axis = select(vec2f(0.0, d.y), vec2f(d.x, 0.0), kernel.z == 1.0);
                let lo = textureSampleLevel(source, bilinear, clamp(at - axis, a, b), 0.0);
                let hi = textureSampleLevel(source, bilinear, clamp(at + axis, a, b), 0.0);
                return adjust(0.5 * (lo + hi));
            }
            let c = textureSampleLevel(source, bilinear, clamp(at - d, a, b), 0.0)
                  + textureSampleLevel(source, bilinear, clamp(at - e, a, b), 0.0)
                  + textureSampleLevel(source, bilinear, clamp(at + e, a, b), 0.0)
                  + textureSampleLevel(source, bilinear, clamp(at + d, a, b), 0.0);
            return adjust(0.25 * c);
        }
        return adjust(sample_recording(at));
    }
    // Shaders.kt DOWNSAMPLE_4X_SHADER uses ±1, DOWNSAMPLE_2X_SHADER
    // uses ±0.25. The latter also handles a fractional final reduction.
    let at = v.position.xy * kernel.xy;
    let extent = vec2f(textureDimensions(source, 0));
    if kernel.z == 0.25 {
        // The runtime effect operates on the source grid before Skia rescales
        // it. The two quarter-pixel reads give a [1,6,1]/8 tent. Fold that
        // tent and the following bilinear resample into two reads per axis.
        let uv = at * extent - 0.5;
        let t = fract(uv);
        let left = 7.0 - 6.0 * t;
        let right = 1.0 + 6.0 * t;
        let center = floor(uv) + 0.5;
        let lo = clamp((center - (1.0 - t) / left) / extent, params.bounds.xy, params.bounds.zw);
        let hi = clamp((center + 1.0 + t / right) / extent, params.bounds.xy, params.bounds.zw);
        let w = right * 0.125;
        let a = mix(textureSampleLevel(source, bilinear, lo, 0.0),
                    textureSampleLevel(source, bilinear, vec2f(hi.x, lo.y), 0.0), w.x);
        let b = mix(textureSampleLevel(source, bilinear, vec2f(lo.x, hi.y), 0.0),
                    textureSampleLevel(source, bilinear, hi, 0.0), w.x);
        return adjust(mix(a, b, w.y));
    }
    let delta = vec2f(kernel.z) / extent;
    let flip = vec2f(delta.x, -delta.y);
    let color = sample_recording(at - delta) + sample_recording(at + flip)
              + sample_recording(at - flip) + sample_recording(at + delta);
    // Only the last recording step has non-identity color controls.
    return adjust(color * 0.25);
}

// DrawBackdropModifier.kt reduces only the recorded scene. Never convolve
// or interpolate the sharp coverage together with those reduced images.
@fragment
fn foreground(v: Vertex) -> @location(0) vec4f {
    let kernel = params.kernel;
    let stage = kernel.w;
    if stage < 2.0 {
        let reduced = reduce_scene(v);
        // Repeated exact 2x recordings are read back as RGBA8 by the
        // next filter. Resolve halfway samples before UNORM conversion.
        let twice = vec2f(2.0) / vec2f(textureDimensions(source, 0));
        if stage == 1.0 && all(kernel.xy == twice) {
            return rgba8(reduced);
        }
        return reduced;
    }
    if stage == 2.0 || stage == 3.0 {
        // Every pair uses the weighted centroid of two adjacent texels,
        // including the single last tap of an odd-radius kernel.
        // Repeat the last complete convolution in a partial trailing cell.
        // Clamp the center first so even the inward taps have the right phase.
        let uv = v.position.xy / vec2f(textureDimensions(source, 0));
        let at = clamp(uv, params.bounds.xy, params.bounds.zw);
        var color = textureSampleLevel(source, bilinear, at, 0.0) * folded[3].z;
        for (var i = 0u; i < u32(folded[3].w); i++) {
            let packed = folded[i / 2u];
            let pair = select(packed.xy, packed.zw, (i & 1u) != 0u);
            let delta = kernel.xy * pair.x;
            color += (sample_recording(at + delta) + sample_recording(at - delta)) * pair.y;
        }
        if stage == 2.0 && params.tint.a > 0.0 {
            // Constant SrcAtop commutes with the linear reduction and blur.
            // Apply once before vertical alpha recovery and glass grading.
            let scrim = params.tint;
            color = vec4f(color.rgb * (1.0 - scrim.a) + scrim.rgb * color.a, color.a);
        }
        if stage == 3.0 {
            if color.a > 0.0039 && color.a < 0.996 {
                color = vec4f(color.rgb / color.a, 1.0);
            }
            if params.demo.w == 7.0 {
                // A single SrcOver tint is part of the vertical shader.
                let opacity = params.tint.a;
                color = vec4f(params.tint.rgb * opacity, opacity) + (1.0 - opacity) * color;
            } else if params.demo.w >= 5.0 && color.a > 0.0 {
                // The glass blend consumes a recorded pass. Its material
                // operations stay in one shader until the final output.
                color = rgba8(color);
                if color.a > 0.0 {
                    let rgb = material(color.rgb / color.a, params.demo.w == 5.0);
                    color = vec4f(rgb * color.a, color.a);
                    // The following upsample reads the recorded byte colour.
                    // With noise, keep full precision until after dithering.
                    if params.controls.w == 0.0 { color = rgba8(color); }
                }
            } else if params.demo.x != 0.0 {
                color = rgba8(color);
                color = rgba8(vec4f(demo_blend(color.rgb), color.a));
            }
            color = hash_dither(color, v.position.xy, params.controls.w);
        }
        return color;
    }
    // The original scale, not the ratio of rounded dimensions, sets the
    // upsample phase. Noise and DstIn stay at the full output resolution.
    let uv = mix(params.region.xy, params.region.zw, v.uv);
    // Ordinary navigation uses the fixed Gaussian without a coverage pass.
    var mask = 1.0;
    if params.demo.z != 0.0 {
        mask = textureSampleLevel(coverage, bilinear, uv, 0.0).a;
        if params.demo.z == 2.0 && mask == 0.0 { return vec4f(0.0); }
    }
    var color: vec4f;
    if stage == 4.0 || stage == 6.0 {
        var at = (uv - params.ramp.xy) * params.ramp.zw;
        // The final upscale clamps to the glass consumer's pixel centers.
        // Transparent padding belongs to the blur, not the upsample.
        if stage == 6.0 { at = clamp(at, params.bounds.xy, params.bounds.zw); }
        color = textureSampleLevel(source, bilinear, at, 0.0);
        if params.controls.w > 0.0 {
            // The noise layer gets the upscaled consumer via an RGBA8
            // graphics layer, so dither must see a quantized sample.
            color = rgba8(color);
        }
    } else {
        let at = clamp(uv, params.bounds.xy, params.bounds.zw);
        color = adjust(textureSampleLevel(source, bilinear, at, 0.0));
    }
    return finish(color, v.position.xy, mask, 1.0);
}

fn over_band(base: vec4f, layer: texture_2d<f32>, xy: vec2f, origin: vec2f, scale: f32) -> vec4f {
    if scale == 0.0 { return base; }
    let at = xy - origin;
    let extent = scale * vec2f(textureDimensions(layer, 0));
    if any(at < vec2f(0.0)) || any(at >= extent) { return base; }
    let over = textureSampleLevel(layer, bilinear, at / extent, 0.0);
    return base * (1.0 - over.a) + over;
}

// Exact 2x box on a texel-aligned RGBA8 recording. A hardware halfway
// sample followed by a UNORM store can round 127.5 down on one adapter and
// up on another. That bias then survives every level of the cascade. Recover
// the integer sum once and use the same nearest-byte rule as the scalar path.
fn progressive_box_2x(position: vec2f) -> vec4f {
    let size = textureDimensions(source, 0);
    let last = vec2i(size) - vec2i(1);
    let lo = clamp(vec2i(floor(params.bounds.xy * vec2f(size))), vec2i(0), last);
    let hi = clamp(vec2i(floor(params.bounds.zw * vec2f(size))), lo, last);
    let origin = vec2i(params.tint.xy) + vec2i(position) * 2;
    let a = clamp(origin, lo, hi);
    let b = clamp(origin + vec2i(1), lo, hi);
    let sum = textureLoad(source, a, 0)
            + textureLoad(source, vec2i(b.x, a.y), 0)
            + textureLoad(source, vec2i(a.x, b.y), 0)
            + textureLoad(source, b, 0);
    if any(params.controls.xyz != vec3f(0, 1, 1)) { return adjust(sum * 0.25); }
    return floor((round(sum * 255.0) + 2.0) * 0.25) / 255.0;
}

@fragment
fn progressive_level(v: Vertex) -> @location(0) vec4f {
    let stage = params.kernel.w;
    if stage < 2.0 {
        if params.tint.z == 2.0 { return progressive_box_2x(v.position.xy); }
        return reduce_scene(v);
    }
    let size = vec2f(textureDimensions(source, 0));
    if stage == 5.0 {
        // Upscale with the actual step, not a ratio of rounded extents.
        let xy = params.region.xy + v.position.xy;
        let uv = (xy - params.ramp.xy) / (params.ramp.z * size);
        var base = textureSampleLevel(source, bilinear, uv, 0.0);
        if params.controls.w > 0.0 {
            base = hash_dither(rgba8(base), v.position.xy, params.controls.w);
        }
        let bridge = over_band(base, coverage, xy, params.bounds.xy, params.tint.x);
        return over_band(bridge, sharp_layer, xy, params.bounds.zw, params.tint.y);
    }

    // Each band uses the same physical ramp. Its horizontal margin supplies
    // the vertical taps even where the final overlay is fully transparent.
    let region = params.region;
    let xy = region.xy + v.position.xy * region.z;
    let strength = progressive(xy);
    let threshold = region.w;
    var decay = strength;
    var opacity = 1.0;
    if threshold > 0.0 {
        let m = saturate((1.0 - strength - threshold) / (1.0 - threshold));
        decay = 1.0 - m;
        if stage >= 3.0 {
            let slope = select(1.5384615, 1.8181818, region.z == 2.0);
            opacity = smoothstep(0.0, 1.0, m * select(slope, 1.0, stage == 4.0));
            if opacity <= 0.004 { return vec4f(0.0); }
        }
    }
    // Keep the ramp in physical coordinates while starting both tap axes
    // from the last fully covered input center at a partial trailing edge.
    let uv = clamp((v.position.xy + params.tint.xy) / size, params.bounds.xy, params.bounds.zw);
    var color: vec4f;
    if stage == 4.0 {
        // A small 1x handoff uses a single sharp sample and an alpha ramp.
        color = sample_scene(uv);
    } else {
        color = progressive_kernel(uv, decay, params.kernel.z);
    }
    if stage == 2.0 { return color; }
    if color.a > 0.0039 && color.a < 0.996 {
        color = vec4f(color.rgb / color.a, 1.0);
    }
    if threshold > 0.0 { return color * opacity; }
    return finish(color, v.position.xy, 1.0, strength);
}

@fragment
fn gaussian(v: Vertex) -> @location(0) vec4f {
    let kernel = params.kernel;
    let region = params.region;
    if kernel.w == 3.0 {
        let size = vec2f(textureDimensions(source, 0));
        var xy = v.position.xy;
        // The horizontal pass covers the padded screen-space scratch.
        // Only the vertical target starts at the rounded crop origin.
        if kernel.y != 0.0 { xy += round(region.xy * size); }
        let strength = progressive(xy);
        let at = xy / size;
        let max_radius = 2.0 * kernel.z - 1.0;
        var color = progressive_kernel(at, strength, max_radius);
        if kernel.y == 0.0 || color.a == 0.0 { return color; }
        // Skiko skips alpha recovery when neither axis nor a ramp blend runs.
        // An active axis still recovers alpha at the clear end of its ramp.
        let recover = max_radius >= 0.5 || params.demo.x != 0.0;
        if recover && color.a > 0.0039 && color.a < 0.996 {
            color = vec4f(color.rgb / color.a, 1.0);
        }
        return finish(color, v.position.xy, 1.0, strength);
    }
    // Average each 2x2 source block with one bilinear fetch. Normalized
    // screen UVs would drift by half a texel at the center of odd extents.
    var uv = v.uv;
    if kernel.w < 2.0 {
        if kernel.y == 0.0 {
            uv = v.position.xy * (2.0 / vec2f(textureDimensions(source, 0)));
        }
        // Clamp the center before adding offsets in both shared passes.
        // At an odd edge the final cell repeats a complete convolution.
        uv = clamp(uv, params.bounds.xy, params.bounds.zw);
    }
    // The second pass for a non-glass effect writes a cropped output texture.
    if kernel.w >= 2.0 && kernel.y != 0.0 {
        uv = mix(region.xy, region.zw, uv);
    }
    var mask = 1.0;
    if kernel.y != 0.0 && params.demo.z != 0.0 {
        // DstIn samples the unmodified screen UV. Only skip an exactly empty
        // mask on an opaque capture: callbacks may emit additive RGB at A=0.
        mask = textureSampleLevel(coverage, bilinear, uv, 0.0).a;
        if params.demo.z == 2.0 && mask == 0.0 { return vec4f(0.0); }
    }
    let sigma = kernel.z;
    var sum = sample_scene(uv);
    if sigma >= 0.1 && kernel.w < 2.0 && kernel.y != 0.0 {
        // The shared glass scratch and destination have identical extents.
        // Fold adjacent vertical texels into a single linear sample at
        // their weighted centroid. The horizontal pass still samples the
        // original 2x2 source blocks, where adjacent taps are two pixels apart.
        let radius = i32(ceil(3.0 * sigma));
        let factor = -0.5 / (sigma * sigma);
        var total = 1.0;
        for (var i = 1; i <= radius; i += 2) {
            let d = vec2f(f32(i), f32(i + 1));
            let weights = exp(factor * d * d);
            let neighbor = select(0.0, weights.y, i < radius);
            let combined = weights.x + neighbor;
            let delta = kernel.xy * (d.x + neighbor / max(combined, 1e-30));
            sum += combined * (sample_scene(uv - delta) + sample_scene(uv + delta));
            total += 2.0 * combined;
        }
        sum /= total;
    } else if sigma >= 0.1 {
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
    if kernel.y == 0.0 && (kernel.w == 5.0 || kernel.w == 6.0) && params.ramp.y == 1.0 {
        // ScrimBackdrop.kt: constant SrcAtop commutes with the linear
        // horizontal convolution, including coverage on transparent edges.
        let scrim = params.bounds;
        sum = vec4f(sum.rgb * (1.0 - scrim.a) + scrim.rgb * sum.a, sum.a);
    }
    if kernel.y == 0.0 || sum.a == 0.0 { return sum; }
    if kernel.w >= 2.0 && kernel.w < 5.0 { return finish(sum, v.position.xy, mask, 1.0); }
    if sigma < 0.1 { return sum; }
    // Resolve to the same eight-bit grid as the Rgba8Unorm intermediate.
    // A surface close to a half step can otherwise round differently at
    // the render target boundary on different adapters.
    let light = kernel.w == 0.0 || kernel.w == 5.0;
    sum = rgba8(sum);
    if sum.a <= 0.0 { return sum; }
    let result = vec4f(material(sum.rgb / sum.a, light) * sum.a, sum.a);
    return floor(result * 255.0 + 0.5) / 255.0;
}
