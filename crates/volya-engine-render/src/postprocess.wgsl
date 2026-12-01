// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

// The presentation quad (docs/behavior/frame-presentation.md 3.2 – 3.4): the
// off-screen target reduced to the screen through the programs `postprocess`
// and `postprocess_d`.

struct Post {
    // Per corner (left top, right top, left bottom, right bottom): its
    // Direct3D 9 screen position and tc0, then tc1 and tc2.
    corners: array<vec4<f32>, 8>,
    // Colour 0 and 1 (bytes / 255), c_brightness.
    c0: vec4<f32>,
    c1: vec4<f32>,
    add: vec4<f32>,
    // The screen's width and height in pixels.
    screen: vec4<f32>,
}

@group(0) @binding(0) var<uniform> post: Post;
@group(0) @binding(1) var t_scene: texture_2d<f32>;
@group(0) @binding(2) var s_scene: sampler;
@group(0) @binding(3) var t_noise: texture_2d<f32>;
@group(0) @binding(4) var s_noise: sampler;
@group(0) @binding(5) var t_distort: texture_2d<f32>;

struct Quad {
    @builtin(position) clip: vec4<f32>,
    @location(0) tc0: vec2<f32>,
    @location(1) tc1: vec2<f32>,
    @location(2) tc2: vec2<f32>,
}

// A strip of the four corners. Direct3D 9 puts pixel (i, j)'s centre at
// (i, j), the target here at (i + 0.5, j + 0.5): positions move by half a
// pixel, so every pixel samples where it does there.
@vertex
fn vs_quad(@builtin(vertex_index) i: u32) -> Quad {
    let a = post.corners[i * 2u];
    let b = post.corners[i * 2u + 1u];
    let p = (a.xy + vec2(0.5)) / post.screen.xy;
    var out: Quad;
    out.clip = vec4(p.x * 2.0 - 1.0, 1.0 - p.y * 2.0, 0.0, 1.0);
    out.tc0 = a.zw;
    out.tc1 = b.xy;
    out.tc2 = b.zw;
    return out;
}

// Direct presentation into an external OpenGL bottom-up framebuffer viewport
// (`Destination::Framebuffer`, docs/architecture/vr.md §Stereo rendering):
// corners span `[0, screen]` edge-to-edge (`clip.xy` in `[-1, +1]²`), and
// `clip.y` is negated relative to `vs_quad` so naga's `ADJUST_COORDINATE_SPACE`
// places row 0 (`tc.y = 0`, picture top) at the top of the eye's viewport.
@vertex
fn vs_quad_flipped(@builtin(vertex_index) i: u32) -> Quad {
    let a = post.corners[i * 2u];
    let b = post.corners[i * 2u + 1u];
    let p = a.xy / post.screen.xy;
    var out: Quad;
    out.clip = vec4(p.x * 2.0 - 1.0, p.y * 2.0 - 1.0, 0.0, 1.0);
    out.tc0 = a.zw;
    out.tc1 = b.xy;
    out.tc2 = b.zw;
    return out;
}

// 3.4: the two scene look-ups averaged, gray, noise, base and add.
fn present(t0: vec3<f32>, t1: vec3<f32>, tc2: vec2<f32>) -> vec4<f32> {
    let n = textureSampleLevel(t_noise, s_noise, tc2, 0.0).rgb;
    var image = (t0 + t1) * 0.5;
    let g = dot(image, post.c1.rgb);
    image = vec3(g) + (image - vec3(g)) * post.c1.a;
    image = image + (image * n * 2.0 - image) * (1.0 - post.c0.a);
    return vec4(clamp((image * post.c0.rgb + post.add.rgb) * 2.0, vec3(0.0), vec3(1.0)), 1.0);
}

@fragment
fn fs_postprocess(in: Quad) -> @location(0) vec4<f32> {
    let t0 = textureSampleLevel(t_scene, s_scene, in.tc0, 0.0).rgb;
    let t1 = textureSampleLevel(t_scene, s_scene, in.tc1, 0.0).rgb;
    return present(t0, t1, in.tc2);
}

// postprocess_d: both look-ups moved by the distortion offset
// (particle-drawing.md 6.3), D sampled at tc0.
@fragment
fn fs_postprocess_d(in: Quad) -> @location(0) vec4<f32> {
    let d = textureSampleLevel(t_distort, s_scene, in.tc0, 0.0);
    let o = (d.rg - vec2(0.5)) * 0.05;
    let t0 = textureSampleLevel(t_scene, s_scene, in.tc0 + o, 0.0).rgb;
    let t1 = textureSampleLevel(t_scene, s_scene, in.tc1 + o, 0.0).rgb;
    return present(t0, t1, in.tc2);
}

// 2-layer `TEXTURE_2D_ARRAY` presentation for offscreen multiview stereo
// (`docs/architecture/vr.md` §Stereo rendering): `vs_quad_array` /
// `vs_quad_flipped_array` read `i32(post.screen.z)` for per-viewport
// presentation (`XRWebGLLayer`), and `vs_quad_mv` / `vs_quad_flipped_mv` read
// `@builtin(view_index)` for single-pass presentation (`XRProjectionLayer`).
@group(0) @binding(1) var t_scene_array: texture_2d_array<f32>;
@group(0) @binding(5) var t_distort_array: texture_2d_array<f32>;

struct QuadArray {
    @builtin(position) clip: vec4<f32>,
    @location(0) tc0: vec2<f32>,
    @location(1) tc1: vec2<f32>,
    @location(2) tc2: vec2<f32>,
    @location(3) @interpolate(flat) layer: i32,
}

fn quad_array_vert(i: u32, layer: i32, flipped: bool) -> QuadArray {
    let a = post.corners[i * 2u];
    let b = post.corners[i * 2u + 1u];
    var out: QuadArray;
    if flipped {
        let p = a.xy / post.screen.xy;
        out.clip = vec4(p.x * 2.0 - 1.0, p.y * 2.0 - 1.0, 0.0, 1.0);
    } else {
        let p = (a.xy + vec2(0.5)) / post.screen.xy;
        out.clip = vec4(p.x * 2.0 - 1.0, 1.0 - p.y * 2.0, 0.0, 1.0);
    }
    out.tc0 = a.zw;
    out.tc1 = b.xy;
    out.tc2 = b.zw;
    out.layer = layer;
    return out;
}

@vertex
fn vs_quad_array(@builtin(vertex_index) i: u32) -> QuadArray {
    return quad_array_vert(i, i32(post.screen.z), false);
}

@vertex
fn vs_quad_flipped_array(@builtin(vertex_index) i: u32) -> QuadArray {
    return quad_array_vert(i, i32(post.screen.z), true);
}

@vertex
fn vs_quad_mv(@builtin(vertex_index) i: u32, @builtin(view_index) view_id: u32) -> QuadArray {
    return quad_array_vert(i, i32(view_id), false);
}

@vertex
fn vs_quad_flipped_mv(
    @builtin(vertex_index) i: u32,
    @builtin(view_index) view_id: u32,
) -> QuadArray {
    return quad_array_vert(i, i32(view_id), true);
}

@fragment
fn fs_postprocess_array(in: QuadArray) -> @location(0) vec4<f32> {
    let t0 = textureSampleLevel(t_scene_array, s_scene, in.tc0, in.layer, 0.0).rgb;
    let t1 = textureSampleLevel(t_scene_array, s_scene, in.tc1, in.layer, 0.0).rgb;
    return present(t0, t1, in.tc2);
}

@fragment
fn fs_postprocess_d_array(in: QuadArray) -> @location(0) vec4<f32> {
    let d = textureSampleLevel(t_distort_array, s_scene, in.tc0, in.layer, 0.0);
    let o = (d.rg - vec2(0.5)) * 0.05;
    let t0 = textureSampleLevel(t_scene_array, s_scene, in.tc0 + o, in.layer, 0.0).rgb;
    let t1 = textureSampleLevel(t_scene_array, s_scene, in.tc1 + o, in.layer, 0.0).rgb;
    return present(t0, t1, in.tc2);
}
