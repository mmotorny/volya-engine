// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

// World-space WebXR theatre quad and 3D controller ray (docs/architecture/vr.md).
// Drawn straight into `XRWebGLLayer.framebuffer` (standard OpenGL bottom-up
// viewport): `clip.y` is negated here so naga's `ADJUST_COORDINATE_SPACE`
// leaves `+y` at the top of each eye's viewport.

struct XrUniforms {
    view_projection: mat4x4<f32>,
    view_projection_right: mat4x4<f32>,
}

@group(0) @binding(0) var<uniform> xr: XrUniforms;
@group(0) @binding(1) var image: texture_2d<f32>;
@group(0) @binding(2) var image_sampler: sampler;

struct XrOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
}

fn xr_vert(vp: mat4x4<f32>, position: vec3<f32>, uv: vec2<f32>, color: vec4<f32>) -> XrOut {
    let c = vp * vec4<f32>(position, 1.0);
    var out: XrOut;
    out.clip = vec4<f32>(c.x, -c.y, c.z, c.w);
    out.uv = uv;
    out.color = color;
    return out;
}

@vertex
fn vs_xr(
    @location(0) position: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
) -> XrOut {
    return xr_vert(xr.view_projection, position, uv, color);
}

@vertex
fn vs_xr_mv(
    @builtin(view_index) view_id: u32,
    @location(0) position: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
) -> XrOut {
    if view_id != 0u {
        return xr_vert(xr.view_projection_right, position, uv, color);
    }
    return xr_vert(xr.view_projection, position, uv, color);
}

@fragment
fn fs_xr(in: XrOut) -> @location(0) vec4<f32> {
    return textureSample(image, image_sampler, in.uv) * in.color;
}
