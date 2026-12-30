// SPDX-License-Identifier: GPL-3.0-only

struct miuix_rt_Draw {
    uv: vec4f,
    options: vec4f,
}
@group(0) @binding(31) var<uniform> miuix_rt_draw: miuix_rt_Draw;

struct miuix_rt_Vertex {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn miuix_rt_vertex(@builtin(vertex_index) i: u32) -> miuix_rt_Vertex {
    let uv = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    let pos = vec4f(uv * vec2f(2, -2) + vec2f(-1, 1), 0, 1);
    return miuix_rt_Vertex(pos, miuix_rt_draw.uv.xy + uv * miuix_rt_draw.uv.zw);
}

@fragment
fn miuix_rt_fragment(v: miuix_rt_Vertex) -> @location(0) vec4f {
    let color = shade(v.uv) * miuix_rt_draw.options.x;
    if miuix_rt_draw.options.y > 0.5 {
        let high = pow((color.rgb + 0.055) / 1.055, vec3f(2.4));
        let linear = select(high, color.rgb / 12.92, color.rgb < vec3f(0.04045));
        return vec4f(linear, color.a);
    }
    return color;
}
