// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

// The display's gamma ramp (docs/behavior/display-gamma.md section 2): every
// channel of the presented picture, as an 8-bit value i, is shown at
// entry[i] / 65535. The frame is drawn over the whole target, scaled into
// `rect` (target pixels: left, top, right, bottom), black around it; the ramp
// acts on the entire screen, the black too.

struct Ramp {
    rect: vec4<f32>,
    uv_scale: vec4<f32>,
    // Entry i / 65535 at entries[i / 4][i % 4].
    entries: array<vec4<f32>, 64>,
}

@group(0) @binding(0) var<uniform> ramp: Ramp;
@group(0) @binding(1) var frame: texture_2d<f32>;
@group(0) @binding(2) var frame_sampler: sampler;

// A triangle covering the target.
@vertex
fn vs_screen(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    return vec4(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
}

fn entry(v: f32) -> f32 {
    let i = u32(round(clamp(v, 0.0, 1.0) * 255.0));
    return ramp.entries[i / 4u][i % 4u];
}

@fragment
fn fs_ramp(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    let r = ramp.rect;
    var c = vec3(0.0);
    if all(p.xy >= r.xy) && all(p.xy < r.zw) {
        let uv = (p.xy - r.xy) / (r.zw - r.xy) * ramp.uv_scale.xy;
        c = textureSampleLevel(frame, frame_sampler, uv, 0.0).rgb;
    }
    return vec4(entry(c.r), entry(c.g), entry(c.b), 1.0);
}

// Translucent premultiplied UI target (`render_xr` over a live stereo world):
// keeps `a == 0` pixels strictly `[0, 0, 0, 0]` even when `entry(0) > 0`, and
// unpremultiplies `0 < a <= 1` pixels before mapping through `ramp` and
// re-premultiplying.
@fragment
fn fs_ramp_premultiplied(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    let r = ramp.rect;
    if all(p.xy >= r.xy) && all(p.xy < r.zw) {
        let uv = (p.xy - r.xy) / (r.zw - r.xy) * ramp.uv_scale.xy;
        let s = textureSampleLevel(frame, frame_sampler, uv, 0.0);
        if s.a > (1.0 / 512.0) {
            let straight = clamp(s.rgb / s.a, vec3(0.0), vec3(1.0));
            let mapped = vec3(entry(straight.r), entry(straight.g), entry(straight.b));
            return vec4(mapped * s.a, s.a);
        }
    }
    return vec4(0.0);
}

// Direct presentation into an OpenGL bottom-up framebuffer viewport
// (`Destination::Canvas` and `Destination::Framebuffer`), flipping `v` so
// `frame`'s row 0 (picture top) lands at the viewport's top.
@fragment
fn fs_ramp_flipped(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    let r = ramp.rect;
    var c = vec3(0.0);
    if p.x >= r.x && p.x < r.z && p.y > r.y && p.y <= r.w {
        let t = (p.xy - r.xy) / (r.zw - r.xy);
        let uv = vec2(t.x, 1.0 - t.y) * ramp.uv_scale.xy;
        c = textureSampleLevel(frame, frame_sampler, uv, 0.0).rgb;
    }
    return vec4(entry(c.r), entry(c.g), entry(c.b), 1.0);
}

@fragment
fn fs_copy_flipped(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    let r = ramp.rect;
    if p.x >= r.x && p.x < r.z && p.y > r.y && p.y <= r.w {
        let t = (p.xy - r.xy) / (r.zw - r.xy);
        let uv = vec2(t.x, 1.0 - t.y) * ramp.uv_scale.xy;
        return vec4(textureSampleLevel(frame, frame_sampler, uv, 0.0).rgb, 1.0);
    }
    return vec4(0.0, 0.0, 0.0, 1.0);
}

// Single-pass multiview presentation from a 2-layer `TEXTURE_2D_ARRAY` into an
// external `XRProjectionLayer` swapchain (`docs/architecture/vr.md`).
@group(0) @binding(1) var frame_array: texture_2d_array<f32>;

struct RampArrayOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) @interpolate(flat) layer: i32,
}

@vertex
fn vs_screen_mv(
    @builtin(vertex_index) i: u32,
    @builtin(view_index) view_id: u32,
) -> RampArrayOut {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    var out: RampArrayOut;
    out.clip = vec4(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    out.layer = i32(view_id);
    return out;
}

@fragment
fn fs_ramp_flipped_array(in: RampArrayOut) -> @location(0) vec4<f32> {
    let r = ramp.rect;
    var c = vec3(0.0);
    if in.clip.x >= r.x && in.clip.x < r.z && in.clip.y > r.y && in.clip.y <= r.w {
        let t = (in.clip.xy - r.xy) / (r.zw - r.xy);
        let uv = vec2(t.x, 1.0 - t.y) * ramp.uv_scale.xy;
        c = textureSampleLevel(frame_array, frame_sampler, uv, in.layer, 0.0).rgb;
    }
    return vec4(entry(c.r), entry(c.g), entry(c.b), 1.0);
}

@fragment
fn fs_copy_flipped_array(in: RampArrayOut) -> @location(0) vec4<f32> {
    let r = ramp.rect;
    if in.clip.x >= r.x && in.clip.x < r.z && in.clip.y > r.y && in.clip.y <= r.w {
        let t = (in.clip.xy - r.xy) / (r.zw - r.xy);
        let uv = vec2(t.x, 1.0 - t.y) * ramp.uv_scale.xy;
        return vec4(textureSampleLevel(frame_array, frame_sampler, uv, in.layer, 0.0).rgb, 1.0);
    }
    return vec4(0.0, 0.0, 0.0, 1.0);
}
