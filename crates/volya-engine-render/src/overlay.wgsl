// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

// Full-canvas 2D overlay in device pixels (origin top-left, +y down), outputting
// premultiplied RGBA for `Blend::PREMULTIPLIED_ALPHA` over the presented canvas
// frame (#1327):
//   0: analytical anti-aliased gunmetal disc (backing + tiled `frame` + active
//      tint + inner circular rim)
//   1: analytical anti-aliased rounded rectangle (fill + inner border)
//   2: bilinearly sampled atlas sprite (straight RGBA multiplied by `color0`)
//   3: bilinearly sampled HUD glyph tinted with `color0.rgb` and scanlined
//      every 3rd device-pixel row (`PERIOD = 3`, `DIM = 0.2`)

struct OverlayUniforms {
    // `(2.0 / canvas_width, 2.0 / canvas_height, 1.0 / frame_width, 1.0 / frame_height)`
    scales: vec4<f32>,
    // `(y_sign, y_bias, 0.0, 0.0)`: `(1.0, 0.0)` for top-down offscreen targets,
    // `(-1.0, canvas_height)` for the bottom-up canvas default framebuffer.
    flip: vec4<f32>,
}

@group(0) @binding(0) var<uniform> overlay: OverlayUniforms;
@group(0) @binding(1) var frame_tex: texture_2d<f32>;
@group(0) @binding(2) var frame_sampler: sampler;
@group(0) @binding(3) var atlas_tex: texture_2d<f32>;
@group(0) @binding(4) var atlas_sampler: sampler;

struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) geom: vec4<f32>,
    @location(2) params: vec4<f32>,
    @location(3) color0: vec4<f32>,
    @location(4) color1: vec4<f32>,
    @location(5) color2: vec4<f32>,
    @location(6) extra: vec2<f32>,
}

@vertex
fn vs_overlay(
    @location(0) pos: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) geom: vec4<f32>,
    @location(3) params: vec4<f32>,
    @location(4) color0: vec4<f32>,
    @location(5) color1: vec4<f32>,
    @location(6) color2: vec4<f32>,
    @location(7) extra: vec2<f32>,
) -> VertexOut {
    let ndc = vec2<f32>(
        pos.x * overlay.scales.x - 1.0,
        (1.0 - pos.y * overlay.scales.y) * overlay.flip.x,
    );
    var out: VertexOut;
    out.position = vec4<f32>(ndc, 0.0, 1.0);
    out.uv = uv;
    out.geom = geom;
    out.params = params;
    out.color0 = color0;
    out.color1 = color1;
    out.color2 = color2;
    out.extra = extra;
    return out;
}

fn sd_round_box(p: vec2<f32>, half_extents: vec2<f32>, radius: f32) -> f32 {
    let r = clamp(radius, 0.0, min(half_extents.x, half_extents.y));
    let q = abs(p) - (half_extents - vec2<f32>(r));
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

@fragment
fn fs_overlay(in: VertexOut) -> @location(0) vec4<f32> {
    let kind = i32(round(in.extra.y));
    let opacity = in.extra.x;
    let p = vec2<f32>(
        in.position.x,
        overlay.flip.y + overlay.flip.x * in.position.y,
    );

    if kind == 0 {
        // Disc: geom = (cx, cy, radius, rim_width)
        // params = (frame_texel_px, frame_opacity, disc_alpha, 0)
        // color0 = backing, color1 = active_fill, color2 = rim_color
        let centre = in.geom.xy;
        let radius = in.geom.z;
        let rim_width = in.geom.w;
        let dist = distance(p, centre) - radius;
        let outer_cov = 1.0 - smoothstep(-0.5, 0.5, dist);
        if outer_cov <= 0.0 || opacity <= 0.0 {
            return vec4<f32>(0.0);
        }

        var pm = vec4<f32>(in.color0.rgb * in.color0.a, in.color0.a);
        let frame_texel_px = in.params.x;
        let frame_opacity = in.params.y;
        if frame_opacity > 0.0 && frame_texel_px > 0.0 {
            let local_px = p - (centre - vec2<f32>(radius));
            let fuv = (local_px / frame_texel_px) * overlay.scales.zw;
            let f = textureSampleLevel(frame_tex, frame_sampler, fuv, 0.0);
            let fa = f.a * frame_opacity;
            pm = vec4<f32>(f.rgb * fa, fa) + pm * (1.0 - fa);
        }
        pm = pm * in.params.z;

        let aa = in.color1.a;
        if aa > 0.0 {
            pm = vec4<f32>(in.color1.rgb * aa, aa) + pm * (1.0 - aa);
        }

        var combined = pm;
        if rim_width > 0.0 && in.color2.a > 0.0 {
            let rim_cov = smoothstep(-0.5, 0.5, dist + rim_width);
            let ra = in.color2.a * rim_cov;
            combined = vec4<f32>(in.color2.rgb * ra, ra) + combined * (1.0 - ra);
        }
        return combined * (outer_cov * opacity);
    }

    if kind == 1 {
        // RoundedBox: geom = (cx, cy, half_w, half_h)
        // params = (corner_radius, border_width, 0, 0)
        // color0 = fill_color, color1 = border_color
        let local = p - in.geom.xy;
        let half_ext = in.geom.zw;
        let corner_r = in.params.x;
        let border_w = in.params.y;
        let d_outer = sd_round_box(local, half_ext, corner_r);
        let outer_cov = 1.0 - smoothstep(-0.5, 0.5, d_outer);
        if outer_cov <= 0.0 || opacity <= 0.0 {
            return vec4<f32>(0.0);
        }

        var combined = vec4<f32>(in.color0.rgb * in.color0.a, in.color0.a);
        if border_w > 0.0 && in.color1.a > 0.0 {
            let inner_half = max(half_ext - vec2<f32>(border_w), vec2<f32>(0.0));
            let inner_r = max(corner_r - border_w, 0.0);
            let d_inner = sd_round_box(local, inner_half, inner_r);
            let border_cov = smoothstep(-0.5, 0.5, d_inner);
            let ba = in.color1.a * border_cov;
            combined = vec4<f32>(in.color1.rgb * ba, ba) + combined * (1.0 - ba);
        }
        return combined * (outer_cov * opacity);
    }

    if kind == 2 {
        // Sprite: straight RGBA sample multiplied by `color0`
        let s = textureSampleLevel(atlas_tex, atlas_sampler, in.uv, 0.0);
        let c = s * in.color0;
        let a = c.a * opacity;
        return vec4<f32>(c.rgb * a, a);
    }

    // kind == 3: ScanlinedGlyph (`PERIOD = 3`, `DIM = 0.2`)
    let s = textureSampleLevel(atlas_tex, atlas_sampler, in.uv, 0.0);
    let scanline = select(1.0, 0.2, (u32(p.y) % 3u) == 2u);
    let a = s.a * in.color0.a * opacity * scanline;
    return vec4<f32>(in.color0.rgb * a, a);
}
