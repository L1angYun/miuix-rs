// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// WGSL adaptation of MaterialAgsl.kt and GlassShaderCore.kt (Apache-2.0).

fn miuix_radius(local: vec2f, extent: vec2f, radii: vec4f) -> f32 {
    let top = select(radii.y, radii.x, local.x < extent.x);
    let bottom = select(radii.z, radii.w, local.x < extent.x);
    return clamp(select(bottom, top, local.y < extent.y), 0.0, min(extent.x, extent.y));
}

fn miuix_rounded_box(edge: vec2f, radius: f32) -> f32 {
    let q = vec2f(radius) - edge;
    return min(max(q.x, q.y), 0.0) + length(max(q, vec2f(0.0))) - radius;
}

// Original MaterialAgsl.SilhouetteSdf, distinct from the glass profile.
fn miuix_silhouette_sdf(local: vec2f, size: vec2f, radii: vec4f, smoothing: f32) -> f32 {
    let extent = size * 0.5;
    let radius = miuix_radius(local, extent, radii);
    let edge = extent - abs(local - extent);
    let box_distance = miuix_rounded_box(edge, radius);
    let limit = min(extent.x, extent.y);
    if smoothing <= 0.001 || radius < 0.5 || limit - radius <= 1.0 {
        return box_distance;
    }
    let tile = min(1.5286649465560913 * radius, limit);
    let offset = vec2f(tile) - edge;
    let q = max(vec2f(0.0), offset / tile);
    let hi = max(q.x, q.y);
    var t = 0.0;
    if hi > 0.0 { t = saturate(min(q.x, q.y) / hi); }
    let fit = (((-0.7391197269 * t + 2.4034927648) * t - 2.4907319173) * t
                + 0.4768708960) * t + 0.4747847594;
    let len = length(q);
    let base = (len + 1.0) - 1.0 / (1.0 - t * t * saturate(len) * fit);
    let curved = min(max(offset.x, offset.y), 0.0) + tile * (base - 1.0);
    return mix(box_distance, curved, saturate(smoothing));
}

// The six rows come directly from GlassSilhouette::shader_uniforms.
fn miuix_glass_sdf(local: vec2f, profile: array<vec4f, 6>) -> f32 {
    let size = profile[0].xy;
    let extent = size * 0.5;
    let edge = min(local, size - local);
    if profile[0].z == 0.0 {
        return miuix_rounded_box(edge, miuix_radius(local, extent, profile[1]));
    }
    let left = local.x < extent.x;
    let top = select(profile[3], profile[2], left);
    let bottom = select(profile[4], profile[5], left);
    let corner = select(bottom, top, local.y < extent.y);
    var bounds = -min(edge.x, edge.y);
    if edge.x >= corner.x || edge.y >= corner.y { return bounds; }
    if max(edge.x, edge.y) < 0.0 { bounds = length(edge); }
    if corner.x <= 0.0 || corner.y <= 0.0 { return bounds; }
    let q = vec2f(1.0) - max(edge, vec2f(0.0)) / corner.xy;
    let excess = corner.zw * 0.5;
    let power = pow(max(q, vec2f(1e-10)), excess);
    let slope = ((vec2f(1.0) + excess) * power) / corner.xy;
    let terms = q * power + max(-edge, vec2f(0.0)) * slope;
    let radial = length(terms);
    if radial == 0.0 { return bounds; }
    return max((radial - 1.0) / length((terms / radial) * slope), bounds);
}

// GlassShaderCore.GLASS_SHADOW_SHADER. local is relative to the original
// component, even when the host draws an expanded, offscreen shadow quad.
fn miuix_glass_shadow(local: vec2f, profile: array<vec4f, 6>,
                      shadow_params: vec4f, color: vec4f) -> vec4f {
    let d = miuix_glass_sdf(local - shadow_params.xy, profile);
    let reach = max(shadow_params.z, 0.5);
    if d >= reach { return vec4f(0.0); }
    var alpha = color.a;
    if d > 0.0 {
        alpha *= pow(1.0 - d / reach, 1.0 / max(shadow_params.w, 0.05));
    }
    return vec4f(color.rgb * alpha, alpha);
}

fn miuix_glass_gradient(local: vec2f, profile: array<vec4f, 6>) -> vec2f {
    let x = vec2f(0.5, 0.0);
    let y = vec2f(0.0, 0.5);
    let dx = miuix_glass_sdf(local + x, profile) - miuix_glass_sdf(local - x, profile);
    let dy = miuix_glass_sdf(local + y, profile) - miuix_glass_sdf(local - y, profile);
    let g = vec2f(dx, dy);
    let len = length(g);
    if len < 1e-4 { return vec2f(0.0); }
    return g / len;
}

fn miuix_smooth5(t: f32) -> f32 {
    let u = saturate(0.5 + t * 0.5);
    return (u * u * u * (u * (u * 6.0 - 15.0) + 10.0) - 0.5) * 2.0;
}

fn miuix_edge_curve(depth: f32, power: f32) -> f32 {
    if depth >= 0.85 { return 1.0; }
    return 1.0 - pow(1.0 - miuix_smooth5(sqrt(saturate(depth))), power);
}

fn miuix_edge_slope(depth: f32, power: f32) -> f32 {
    if depth >= 0.85 { return 0.0; }
    let t = sqrt(clamp(depth, 1e-6, 1.0));
    let u = 0.5 + 0.5 * t;
    let slope = 15.0 * u * u * (u - 1.0) * (u - 1.0) / t;
    return power * pow(max(1.0 - miuix_smooth5(t), 0.0), power - 1.0) * slope;
}

fn miuix_falloff(normal: vec3f, direction: vec3f, intensity: f32, radians: f32) -> f32 {
    let dp = dot(normal, direction);
    if dp <= 0.0 { return 0.0; }
    let u = 1.0 - saturate(dp);
    let angle = sqrt(u) * (u * (u * 0.04587603 + 0.10884186) + 1.41502593);
    return dp * max(intensity * (1.0 - angle / max(radians, 0.0001)), 0.0);
}

// Same premultiplied output as the standalone GlassShaderCore rim pass.
fn miuix_glass_rim(local: vec2f, profile: array<vec4f, 6>, edge: vec3f,
                   light: vec4f, intensities: vec2f, surface: vec3f) -> vec4f {
    let d = miuix_glass_sdf(local, profile);
    let width = min(max(edge.x, 1.0), min(profile[0].x, profile[0].y) * 0.5);
    let band = max(width * 0.33, 1.0);
    if edge.z <= 0.0 || d > 0.5 || -d >= band * 0.85 { return vec4f(0.0); }
    let gradient = miuix_glass_gradient(local, profile);
    if length(gradient) < 0.5 { return vec4f(0.0); }
    let slope = min(miuix_edge_slope(saturate(-d / band), max(edge.y, 0.01)), 1.7);
    let n = normalize(vec3f(gradient.x * slope, -gradient.y * slope, 1.0));
    let primary = miuix_falloff(n, light.xyz, intensities.x, light.w);
    let opposite = miuix_falloff(n, vec3f(-light.xy, light.z), intensities.y, light.w);
    let luma = dot(surface, vec3f(0.2126, 0.7152, 0.0722));
    let white = smoothstep(0.2, 1.0, distance(vec3f(1.0), surface));
    let gain = mix(0.8, mix(0.2, 1.0, white), luma);
    let energy = saturate(primary + opposite + 0.24 * saturate(length(n.xy)));
    let raw = pow(saturate(energy * gain), 0.85);
    let w = smoothstep(0.0, 0.5, luma);
    let amount = raw / (raw + mix(1.0, 0.7, w));
    let pivot = vec3f(mix(1.0 - luma, luma, w));
    let lift = 1.0 + smoothstep(0.0, 1.0, amount) * mix(0.75, 0.4, w);
    let added = max((surface + pivot) * lift - pivot - surface, vec3f(0.0));
    let rgb = added * (edge.z * saturate(0.5 - d));
    return vec4f(rgb, saturate(max(max(rgb.r, rgb.g), rgb.b)));
}
