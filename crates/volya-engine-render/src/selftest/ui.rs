// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The UI layer's scenes: quads, textures by every path, the gamma ramp,
//! the scaled fit, GPU timing and video frames.

use volya_engine_formats::dds::Dds;
use volya_engine_formats::dds::build::{PixelFormat, file};
use volya_engine_formats::video::{Chroma, Frame, Plane};

use super::{
    Make, Outcome, Problem, capture, capture_scaled, capture_scaled_with_overlay, ensure,
    ensure_eq, ensure_near, now_ms, pixel,
};
use crate::gl::Owner;
use crate::{
    CanvasOverlay, Color, Destination, DrawList, OverlayDisc, OverlayGlyph, OverlayPrimitive,
    OverlayRoundedBox, OverlaySprite, PictureZoom, Quad, Rect, Renderer, TexturePath,
};

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const WHITE: [u8; 4] = [255; 4];
const OPAQUE_BLACK: [u8; 4] = [0, 0, 0, 255];

/// An `n` × `n` RGBA image whose four quadrants are `colors` (top-left,
/// top-right, bottom-left, bottom-right).
fn quadrants(n: u32, colors: [[u8; 4]; 4]) -> Vec<u8> {
    let mut out = Vec::new();
    for y in 0..n {
        for x in 0..n {
            let i = usize::from(x >= n / 2) + 2 * usize::from(y >= n / 2);
            out.extend_from_slice(&colors[i]);
        }
    }
    out
}

fn dds(bytes: &[u8]) -> Result<Dds<'_>, Problem> {
    Dds::parse(bytes).map_err(|e| Problem::Fail(format!("DDS: {e}")))
}

fn texture(renderer: &Renderer, bytes: &[u8]) -> Result<crate::Texture, Problem> {
    renderer
        .create_texture("", &dds(bytes)?)
        .map_err(|e| Problem::Fail(format!("texture: {e}")))
}

pub async fn empty_list_clears(make: Make<'_>) -> Outcome {
    let mut renderer = make();
    let image = capture(&mut renderer, &DrawList::default(), 8, 6).await?;
    ensure!(
        image.chunks(4).all(|p| p == OPAQUE_BLACK),
        "not black: {:?}",
        &image[..8]
    );
    Ok(String::new())
}

pub async fn texels_map_one_to_one_and_sub_rectangles_select(make: Make<'_>) -> Outcome {
    let mut renderer = make();
    let texture = renderer.create_rgba_texture(8, 8, &quadrants(8, [RED, GREEN, BLUE, WHITE]));
    // Output 128 × 96: one pixel per 8 UI units on both axes.
    let mut list = DrawList::default();
    list.quads
        .push(Quad::new(Rect::new(0.0, 0.0, 64.0, 64.0), &texture));
    // The top-right quadrant only, stretched to 4 × 4 → 16 × 16 pixels.
    let mut sub = Quad::new(Rect::new(512.0, 384.0, 128.0, 128.0), &texture);
    sub.source = Rect::new(4.0, 0.0, 4.0, 4.0);
    list.quads.push(sub);
    let image = capture(&mut renderer, &list, 128, 96).await?;
    for (x, y, expected) in [(0, 0, RED), (7, 0, GREEN), (0, 7, BLUE), (7, 7, WHITE)] {
        ensure_eq!(pixel(&image, 128, x, y), expected, "texel ({x}, {y})");
    }
    ensure_eq!(pixel(&image, 128, 8, 8), OPAQUE_BLACK, "outside");
    // Bilinear magnification blends in the neighbouring texels at the
    // region's edge; the interior is the region's colour.
    for (x, y) in [(66, 50), (77, 50), (66, 61), (77, 61), (71, 55)] {
        ensure_eq!(
            pixel(&image, 128, x, y),
            GREEN,
            "sub-rectangle at ({x}, {y})"
        );
    }
    ensure_eq!(pixel(&image, 128, 80, 64), OPAQUE_BLACK, "beyond it");
    Ok(String::new())
}

pub async fn corners_place_a_rotated_quad(make: Make<'_>) -> Outcome {
    let mut renderer = make();
    let texture = renderer.create_rgba_texture(2, 2, &quadrants(2, [RED, GREEN, BLUE, WHITE]));
    // A quarter turn counter-clockwise: the texture's top-left lands at the
    // bottom-left, its top-right at the top-left.
    let mut quad = Quad::new(Rect::SCREEN, &texture);
    quad.corners = Some([[0.0, 768.0], [0.0, 0.0], [1024.0, 0.0], [1024.0, 768.0]]);
    let mut list = DrawList::default();
    list.quads.push(quad);
    let image = capture(&mut renderer, &list, 16, 16).await?;
    for (x, y, expected) in [(1, 14, RED), (1, 1, GREEN), (14, 14, BLUE), (14, 1, WHITE)] {
        ensure_eq!(pixel(&image, 16, x, y), expected, "({x}, {y})");
    }
    Ok(String::new())
}

pub async fn axes_scale_independently(make: Make<'_>) -> Outcome {
    let mut renderer = make();
    let texture = renderer.create_rgba_texture(1, 1, &RED);
    let mut list = DrawList::default();
    list.quads
        .push(Quad::new(Rect::new(512.0, 384.0, 512.0, 384.0), &texture));
    // 4× wider than tall: the UI space stretches, no letterboxing.
    let (w, h) = (256, 48);
    let image = capture(&mut renderer, &list, w, h).await?;
    for y in 0..h {
        for x in 0..w {
            let inside = x >= 128 && y >= 24;
            let expected = if inside { RED } else { OPAQUE_BLACK };
            ensure_eq!(pixel(&image, w, x, y), expected, "({x}, {y})");
        }
    }
    Ok(String::new())
}

pub async fn a_smaller_frame_fits_the_target_with_its_aspect_kept(make: Make<'_>) -> Outcome {
    let mut renderer = make();
    let texture = renderer.create_rgba_texture(1, 1, &RED);
    let mut list = DrawList::default();
    list.quads.push(Quad::new(Rect::SCREEN, &texture));
    // A 4:3 frame of 32 × 24 in a 64 × 24 target: black bars of 16 at the
    // sides (#49).
    let (w, h) = (64, 24);
    let image = capture_scaled(&mut renderer, &list, (32, 24), w, h).await?;
    for y in 0..h {
        for x in 0..w {
            let expected = if (16..48).contains(&x) {
                RED
            } else {
                OPAQUE_BLACK
            };
            ensure_eq!(pixel(&image, w, x, y), expected, "({x}, {y})");
        }
    }
    // At the target's own size it draws straight into it.
    let image = capture_scaled(&mut renderer, &list, (w, h), w, h).await?;
    ensure!(image.chunks(4).all(|p| p == RED), "at its own size");
    Ok(String::new())
}

pub async fn the_gamma_ramp_maps_every_channel_of_the_whole_screen(make: Make<'_>) -> Outcome {
    // display-gamma.md 2.1: brightness 1.5 lifts 0 to 8192, 128 to 41088
    // (entries / 65535 shown on an 8-bit target: 32 and 160); 255 stays.
    // At gamma and contrast 1.0 the table is 257 i + 8192, clamped.
    let table: [u16; 256] = std::array::from_fn(|i| (257 * i as u32 + 8192).min(65535) as u16);
    let mut renderer = make();
    let texture = renderer.create_rgba_texture(2, 1, &[128, 0, 255, 255, 0, 64, 192, 255]);
    let mut list = DrawList {
        ramp: Some(table),
        ..Default::default()
    };
    list.quads.push(Quad::new(Rect::SCREEN, &texture));
    let shown = |v: u8| (f32::from(table[usize::from(v)]) / 65535.0 * 255.0).round() as u8;
    let left = [shown(128), shown(0), shown(255), 255];
    let right = [shown(0), shown(64), shown(192), 255];
    ensure_eq!(left, [160, 32, 255, 255], "the table");
    let image = capture(&mut renderer, &list, 8, 4).await?;
    ensure_eq!(pixel(&image, 8, 0, 0), left, "left");
    ensure_eq!(pixel(&image, 8, 7, 3), right, "right");
    // Scaled to fit, the black bars are shown through the ramp too: the
    // ramp acts on the entire screen (section 2).
    let image = capture_scaled(&mut renderer, &list, (8, 4), 16, 4).await?;
    ensure_eq!(pixel(&image, 16, 0, 0), [32, 32, 32, 255], "a bar");
    ensure_eq!(pixel(&image, 16, 4, 0), left, "scaled left");
    ensure_eq!(pixel(&image, 16, 11, 3), right, "scaled right");
    Ok(String::new())
}

pub async fn frames_are_timed_on_the_gpu_while_timing_is_on(make: Make<'_>) -> Outcome {
    let mut renderer = make();
    if !renderer.can_time_gpu() {
        return Err(Problem::Skip("the renderer can't time the GPU here".into()));
    }
    let texture = renderer.create_rgba_texture(1, 1, &RED);
    let mut list = DrawList::default();
    list.quads.push(Quad::new(Rect::SCREEN, &texture));
    async fn frames(renderer: &mut Renderer, list: &DrawList) -> Result<Vec<f64>, Problem> {
        for _ in 0..8 {
            capture_scaled(renderer, list, (32, 24), 64, 48).await?;
        }
        // Read back once more: the GPU is done with the frames.
        capture(renderer, &DrawList::default(), 1, 1).await?;
        Ok(renderer.take_gpu_times())
    }
    ensure!(
        frames(&mut renderer, &list).await?.is_empty(),
        "off by default"
    );
    renderer.set_gpu_timing(true);
    // Not every frame: a GPU may leave some frames' last timestamp zero
    // (measured on Metal), and those are left out.
    let times = frames(&mut renderer, &list).await?;
    ensure!(
        !times.is_empty() && times.len() <= 9,
        "frames timed: {times:?}"
    );
    ensure!(times.iter().all(|&ms| ms > 0.0 && ms < 1000.0), "{times:?}");
    // A frame's time is its passes' (#441).
    let passes: f64 = renderer.take_gpu_pass_times().iter().map(|p| p.1).sum();
    let total: f64 = times.iter().sum();
    ensure!((total - passes).abs() < 1e-9, "{total} {passes}");
    renderer.set_gpu_timing(false);
    ensure!(frames(&mut renderer, &list).await?.is_empty(), "off again");
    Ok(format!("{} frames timed", times.len()))
}

pub async fn draws_in_order_with_tint_and_alpha(make: Make<'_>) -> Outcome {
    let mut renderer = make();
    let red = renderer.create_rgba_texture(1, 1, &RED);
    let white = renderer.create_rgba_texture(1, 1, &[255, 255, 255, 128]);
    let mut list = DrawList::default();
    list.quads.push(Quad::new(Rect::SCREEN, &red));
    // Half-transparent texel, tinted blue at full alpha: 50 % blue over red.
    let mut blue = Quad::new(Rect::new(0.0, 0.0, 512.0, 768.0), &white);
    blue.color = [0, 0, 255, 255];
    list.quads.push(blue);
    // Opaque white, with the tint's alpha at 25 %.
    let mut faint = Quad::new(Rect::new(512.0, 0.0, 512.0, 768.0), &red);
    faint.color = [255, 255, 255, 64];
    list.quads.push(faint);
    let mut green = Quad::new(Rect::new(512.0, 0.0, 512.0, 768.0), &white);
    green.color = [0, 255, 0, 64];
    list.quads.push(green);
    let image = capture(&mut renderer, &list, 4, 4).await?;
    ensure_near!(
        pixel(&image, 4, 0, 0),
        [127, 0, 128, 255],
        1,
        "blue over red"
    );
    // Red at 25 % over red stays red; then green at 25 % × 50 % over it.
    ensure_near!(
        pixel(&image, 4, 3, 3),
        [223, 32, 0, 255],
        1,
        "faint green over red"
    );
    Ok(String::new())
}

/// The zoom's part of the HUD as the engine hands it over
/// (hud-binocular-frames.md 3, 5; hud-zoom.md 3): the target frames' corner
/// pictures, each a quarter of a 32 × 32 texture at 16 × 16 units in
/// half-transparent grey, then the zoom picture stretched over the whole
/// target, which covers them where opaque and shows them where clear.
pub async fn the_zoom_picture_covers_the_target_frames(make: Make<'_>) -> Outcome {
    const RING: [u8; 4] = [0, 0, 64, 255];
    let mut renderer = make();
    let frame = renderer.create_rgba_texture(32, 32, &quadrants(32, [RED, GREEN, BLUE, WHITE]));
    // 4 × 4: an opaque ring around a clear 2 × 2 centre.
    let mut scope = Vec::new();
    for y in 0..4 {
        for x in 0..4 {
            let ring = x == 0 || x == 3 || y == 0 || y == 3;
            scope.extend_from_slice(if ring { &RING } else { &[0; 4] });
        }
    }
    let scope = renderer.create_rgba_texture(4, 4, &scope);
    let grey = [0xB2, 0xB2, 0xB2, 0x80];
    let mut list = DrawList::default();
    // The four corners of a frame (384, 288)–(640, 480), and one at the
    // screen's top-left, under the ring.
    let corners = [
        ((386.0, 290.0), (0.0, 0.0)),
        ((386.0, 466.0), (0.0, 16.0)),
        ((626.0, 290.0), (16.0, 0.0)),
        ((626.0, 466.0), (16.0, 16.0)),
        ((0.0, 0.0), (0.0, 0.0)),
    ];
    for ((x, y), (u, v)) in corners {
        let mut q = Quad::new(Rect::new(x, y, 16.0, 16.0), &frame);
        q.source = Rect::new(u, v, 16.0, 16.0);
        q.color = grey;
        list.quads.push(q);
    }
    list.quads.push(Quad::new(Rect::SCREEN, &scope));
    // 128 × 96: 8 UI units a pixel, each corner 2 × 2 pixels.
    let image = capture(&mut renderer, &list, 128, 96).await?;
    // Each quadrant × 0.698 at half alpha over black.
    let half = |c: [u8; 4]| c.map(|v| ((u32::from(v) * 0xB2 / 255) * 0x80 / 255) as u8);
    for ((x, y), expected) in [
        ((49, 37), RED),
        ((49, 59), BLUE),
        ((79, 37), GREEN),
        ((79, 59), WHITE),
    ] {
        let mut expected = half(expected);
        expected[3] = 255;
        ensure_near!(
            pixel(&image, 128, x, y),
            expected,
            2,
            "corner at ({x}, {y})"
        );
    }
    ensure_eq!(pixel(&image, 128, 64, 48), OPAQUE_BLACK, "the clear centre");
    ensure_eq!(pixel(&image, 128, 1, 1), RING, "the ring over a corner");
    Ok(String::new())
}

/// A 4 × 4 BC1 block of one colour (RGB565 `color0`, every index 0).
fn bc1_block(color: u16) -> [u8; 8] {
    let [a, b] = color.to_le_bytes();
    [a, b, 0, 0, 0, 0, 0, 0]
}

/// BC textures by each path (#113): as stored where the device has BC,
/// transcoded to ETC2 where it has that, decoded to RGBA8 everywhere;
/// the same colours (exact, or within ETC2's error). A path the device
/// lacks is left out.
pub async fn bc_textures_by_every_path(make: Make<'_>) -> Outcome {
    let mut drawn = Vec::new();
    for (path, formats, tolerance) in [
        (TexturePath::Bc, ["bc1", "bc2", "bc3"], 0),
        (
            TexturePath::Etc2,
            ["etc2-rgb8", "etc2-rgba8", "etc2-rgba8"],
            4,
        ),
        (TexturePath::Rgba8, ["rgba8"; 3], 0),
    ] {
        let mut renderer = make();
        if !renderer.set_texture_path(path) {
            continue;
        }
        check_bc_formats(&mut renderer, formats, tolerance)
            .await
            .map_err(|e| match e {
                Problem::Fail(m) => Problem::Fail(format!("{}: {m}", path.name())),
                skip => skip,
            })?;
        drawn.push(path.name());
    }
    Ok(drawn.join(", "))
}

async fn check_bc_formats(
    renderer: &mut Renderer,
    formats: [&str; 3],
    tolerance: u8,
) -> Result<(), Problem> {
    // BC1: 8 × 8, 2 × 2 blocks: red, green / blue, white.
    let blocks: Vec<u8> = [0xf800, 0x07e0, 0x001f, 0xffff]
        .into_iter()
        .flat_map(bc1_block)
        .collect();
    let bc1 = file(8, 8, 0, false, PixelFormat::FourCc(b"DXT1"), &blocks);
    // BC2: explicit alpha 4 bits per texel (0x8 → 136), colour block red.
    let mut bc2 = vec![0x88; 8];
    bc2.extend_from_slice(&bc1_block(0xf800));
    let bc2 = file(4, 4, 0, false, PixelFormat::FourCc(b"DXT3"), &bc2);
    // BC3: alpha endpoints 64 and 0, every index 0 → 64; colour green.
    let mut bc3 = vec![64, 0, 0, 0, 0, 0, 0, 0];
    bc3.extend_from_slice(&bc1_block(0x07e0));
    let bc3 = file(4, 4, 0, false, PixelFormat::FourCc(b"DXT5"), &bc3);

    let mut list = DrawList::default();
    let rects = [
        Rect::new(0.0, 0.0, 512.0, 768.0),
        Rect::new(512.0, 0.0, 256.0, 768.0),
        Rect::new(768.0, 0.0, 256.0, 768.0),
    ];
    for ((bytes, format), rect) in [bc1, bc2, bc3].iter().zip(formats).zip(rects) {
        let texture = texture(renderer, bytes)?;
        ensure_eq!(texture.format_name(), format, "format");
        list.quads.push(Quad::new(rect, &texture));
    }
    let image = capture(renderer, &list, 16, 8).await?;
    for (x, y, expected) in [(0, 0, RED), (7, 0, GREEN), (0, 7, BLUE), (7, 7, WHITE)] {
        ensure_near!(
            pixel(&image, 16, x, y),
            expected,
            tolerance,
            "BC1 ({x}, {y})"
        );
    }
    ensure_near!(
        pixel(&image, 16, 9, 3),
        [136, 0, 0, 255],
        1 + tolerance,
        "BC2 red at 136/255"
    );
    ensure_near!(
        pixel(&image, 16, 13, 3),
        [0, 64, 0, 255],
        1 + tolerance,
        "BC3 green at 64/255"
    );
    Ok(())
}

/// A level larger than an upload piece is written in bands of rows (#357):
/// each band lands where it belongs.
pub async fn a_large_level_is_written_in_bands(make: Make<'_>) -> Outcome {
    let mut renderer = make();
    // BC1, 4096 × 4096 (8 MiB): four horizontal stripes of 1024 rows.
    let colours = [0xf800, 0x07e0, 0x001f, 0xffff];
    let mut blocks = Vec::with_capacity(4096 * 4096 / 2);
    for row in 0..1024 {
        for _ in 0..1024 {
            blocks.extend_from_slice(&bc1_block(colours[row / 256]));
        }
    }
    let bc1 = file(4096, 4096, 0, false, PixelFormat::FourCc(b"DXT1"), &blocks);
    let texture = texture(&renderer, &bc1)?;
    let mut list = DrawList::default();
    list.quads
        .push(Quad::new(Rect::new(0.0, 0.0, 1024.0, 768.0), &texture));
    let image = capture(&mut renderer, &list, 16, 16).await?;
    for (y, expected) in [(2, RED), (6, GREEN), (10, BLUE), (14, WHITE)] {
        ensure_eq!(pixel(&image, 16, 8, y), expected, "row {y}");
    }
    Ok(renderer.texture_path().name().into())
}

pub async fn converts_uncompressed_formats_and_uploads_mips_and_cube_faces(
    make: Make<'_>,
) -> Outcome {
    let mut renderer = make();
    // RGB565, 2 × 2, mip 1 (1 × 1) a different colour; drawn at half size the
    // sampler picks mip 1.
    let mut data: Vec<u8> = [0xf800u16; 4]
        .iter()
        .flat_map(|t| t.to_le_bytes())
        .collect();
    data.extend_from_slice(&0x001fu16.to_le_bytes());
    let mips = file(2, 2, 2, false, PixelFormat::RGB565, &data);
    let mips = texture(&renderer, &mips)?;
    ensure_eq!(mips.mip_levels(), 2, "mip levels");
    // A8: alpha only, over the white background → grey.
    let a8 = file(1, 1, 0, false, PixelFormat::A8, &[128]);
    let a8 = texture(&renderer, &a8)?;
    // Cube map, BGRA8 1 × 1 per face: six layers. The game samples cube
    // maps only as such (every one is a sky or environment map, #492), so
    // their faces' texels are checked by world.rs's environment check.
    let faces: Vec<u8> = (0..6).flat_map(|i| [0, 0, 200 - 30 * i, 255]).collect();
    let cube = file(1, 1, 0, true, PixelFormat::BGRA8, &faces);
    let cube = texture(&renderer, &cube)?;
    ensure_eq!(cube.layers(), 6, "cube faces");
    let white = renderer.create_rgba_texture(1, 1, &WHITE);

    let mut list = DrawList::default();
    // 2 × 2 texels magnified into 4 × 4 pixels, and minified into 1 pixel.
    list.quads
        .push(Quad::new(Rect::new(0.0, 0.0, 256.0, 384.0), &mips));
    list.quads
        .push(Quad::new(Rect::new(256.0, 0.0, 64.0, 96.0), &mips));
    list.quads
        .push(Quad::new(Rect::new(512.0, 0.0, 256.0, 384.0), &white));
    list.quads
        .push(Quad::new(Rect::new(512.0, 0.0, 256.0, 384.0), &a8));
    let image = capture(&mut renderer, &list, 16, 8).await?;
    ensure_eq!(pixel(&image, 16, 1, 1), RED, "RGB565 mip 0");
    ensure_eq!(pixel(&image, 16, 4, 0), BLUE, "RGB565 mip 1");
    ensure_near!(
        pixel(&image, 16, 9, 1),
        [127, 127, 127, 255],
        1,
        "A8 over white"
    );
    Ok(String::new())
}

/// Reference conversion: the pixel-shader path of docs/behavior/startup.md
/// 6.6 (BT.601, limited range), on 0…1 values.
fn yuv_to_rgb(y: u8, cb: u8, cr: u8) -> [u8; 4] {
    yuv_to_rgb_f([y, cb, cr].map(|c| f32::from(c) / 255.0))
}

/// [`yuv_to_rgb`] of filtered values; only the result is clamped.
fn yuv_to_rgb_f([y, u, v]: [f32; 3]) -> [u8; 4] {
    let channel = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u8;
    [
        channel(1.16406 * y + 1.59765 * v - 0.86961),
        channel(1.16406 * y - 0.390625 * u - 0.8125 * v + 0.53076),
        channel(1.16406 * y + 2.01562 * u - 1.0786),
        255,
    ]
}

/// A synthetic 4:2:0 coded frame larger than its picture, with the
/// picture offset in the header pointing away from the top-left corner.
struct SyntheticFrame {
    width: usize,
    height: usize,
    planes: [Vec<u8>; 3],
}

impl SyntheticFrame {
    /// Extra coded columns and rows beyond the picture.
    const PAD: usize = 5;

    fn coded(&self) -> (usize, usize) {
        (self.width + Self::PAD, self.height + Self::PAD)
    }

    fn new(width: usize, height: usize, seed: u8) -> Self {
        let (fw, fh) = (width + Self::PAD, height + Self::PAD);
        let (cw, ch) = (fw.div_ceil(2), fh.div_ceil(2));
        let plane = |w: usize, h: usize, k: u8| -> Vec<u8> {
            (0..w * h)
                .map(|i| ((i % w) * 37 + (i / w) * 11) as u8 ^ k ^ seed)
                .collect()
        };
        Self {
            width,
            height,
            planes: [plane(fw, fh, 0), plane(cw, ch, 0x55), plane(cw, ch, 0xaa)],
        }
    }

    fn frame(&self) -> Frame<'_> {
        let (fw, fh) = self.coded();
        let (cw, ch) = (fw.div_ceil(2), fh.div_ceil(2));
        let sizes = [(fw, fh), (cw, ch), (cw, ch)];
        let coded = [0, 1, 2].map(|i| Plane {
            width: sizes[i].0,
            height: sizes[i].1,
            stride: sizes[i].0,
            data: &self.planes[i],
        });
        Frame {
            number: 0,
            coded,
            chroma: Chroma::Yuv420,
            width: self.width as u32,
            height: self.height as u32,
            pic_x: 2,
            pic_y: 4,
        }
    }

    /// Texel (x, y): coded luma (x, y), chroma (⌊x / 2⌋, ⌊y / 2⌋).
    fn expected(&self, x: usize, y: usize) -> [u8; 4] {
        let [l, b, r] = self.texel(x, y);
        yuv_to_rgb(l, b, r)
    }

    /// Texel (x, y) unconverted: Y', Cb, Cr.
    fn texel(&self, x: usize, y: usize) -> [u8; 3] {
        let f = self.frame();
        let at = |p: &Plane, x: usize, y: usize| p.data[y * p.stride + x];
        [
            at(&f.coded[0], x, y),
            at(&f.coded[1], x / 2, y / 2),
            at(&f.coded[2], x / 2, y / 2),
        ]
    }
}

pub async fn video_frames_map_to_the_top_left_of_a_power_of_two_texture(make: Make<'_>) -> Outcome {
    let mut renderer = make();
    let (w, h) = (6, 3);
    let mut video = renderer.create_video_texture(w as u32, h as u32);
    ensure_eq!(video.texture().size(), (8, 4), "texture size");
    ensure_eq!(
        video.frame_rect(),
        Rect::new(0.0, 0.0, 6.0, 3.0),
        "frame rectangle"
    );
    for seed in [0, 1] {
        let synthetic = SyntheticFrame::new(w, h, seed);
        renderer.update_video(&mut video, &synthetic.frame());
        // The whole texture onto an 8 × 4 target: one pixel per texel.
        let mut list = DrawList::default();
        list.quads.push(Quad::new(Rect::SCREEN, video.texture()));
        let image = capture(&mut renderer, &list, 8, 4).await?;
        for y in 0..4 {
            for x in 0..8 {
                let expected = if x < w && y < h {
                    synthetic.expected(x, y)
                } else {
                    // Never written: zero (title-menu-video-edge.md 2.3).
                    yuv_to_rgb(0, 0, 0)
                };
                let actual = pixel(&image, 8, x as u32, y as u32);
                ensure_near!(actual, expected, 1, "frame {seed} ({x}, {y})");
            }
        }
        // The quad's colour and alpha are not applied (startup.md 6.6).
        list.quads[0].color = [0, 0, 0, 0];
        ensure!(
            capture(&mut renderer, &list, 8, 4).await? == image,
            "frame {seed} tinted"
        );
        // Magnified 2×: wrap addressing and linear filtering blend the
        // never-written texels across the texture's edges, and conversion
        // follows filtering (title-menu-video-edge.md 2.1, 2.3).
        let image = capture(&mut renderer, &list, 16, 8).await?;
        let texel = |x: usize, y: usize| -> [f32; 3] {
            if x < w && y < h {
                synthetic.texel(x, y).map(f32::from)
            } else {
                [0.0; 3]
            }
        };
        for y in 0..8 {
            for x in 0..8 {
                let at = |i: usize, n: usize| {
                    let t = (i as f32 + 0.5) / 2.0 - 0.5;
                    let lo = t.floor();
                    let wrap = |k: f32| (k as isize).rem_euclid(n as isize) as usize;
                    (wrap(lo), wrap(lo + 1.0), t - lo)
                };
                let ((x0, x1, fx), (y0, y1, fy)) = (at(x, 8), at(y, 4));
                let mut yuv = [0.0; 3];
                for (tx, ty, k) in [
                    (x0, y0, (1.0 - fx) * (1.0 - fy)),
                    (x1, y0, fx * (1.0 - fy)),
                    (x0, y1, (1.0 - fx) * fy),
                    (x1, y1, fx * fy),
                ] {
                    for (c, v) in yuv.iter_mut().zip(texel(tx, ty)) {
                        *c += k * v;
                    }
                }
                let expected = yuv_to_rgb_f(yuv.map(|c| c / 255.0));
                let actual = pixel(&image, 16, x as u32, y as u32);
                ensure_near!(actual, expected, 2, "frame {seed} magnified ({x}, {y})");
            }
        }
    }
    Ok(String::new())
}

/// Cost of one title-menu-sized frame (876 × 400): GPU upload and
/// conversion against converting on the CPU, reported.
pub async fn video_conversion_cost(make: Make<'_>) -> Outcome {
    let mut renderer = make();
    let synthetic = SyntheticFrame::new(876, 400, 7);
    let frame = synthetic.frame();
    let mut video = renderer.create_video_texture(876, 400);
    renderer.update_video(&mut video, &frame);
    // A readback waits until the GPU is done.
    capture(&mut renderer, &DrawList::default(), 1, 1).await?;
    const N: u32 = 20;
    let start = now_ms();
    for _ in 0..N {
        renderer.update_video(&mut video, &frame);
    }
    let submit = (now_ms() - start) / f64::from(N);
    capture(&mut renderer, &DrawList::default(), 1, 1).await?;
    let gpu = (now_ms() - start) / f64::from(N);
    let start = now_ms();
    let mut rgba = vec![0; 876 * 400 * 4];
    for _ in 0..N {
        let [luma, cb, cr] = &frame.texture_planes();
        for (y, out) in rgba.as_chunks_mut::<{ 876 * 4 }>().0.iter_mut().enumerate() {
            let (l, b, r) = (luma.row(y), cb.row(y / 2), cr.row(y / 2));
            for (x, pixel) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                pixel.copy_from_slice(&yuv_to_rgb(l[x], b[x / 2], r[x / 2]));
            }
        }
    }
    std::hint::black_box(&rgba);
    let cpu = (now_ms() - start) / f64::from(N);
    Ok(format!(
        "876×400 frame: GPU path {submit:.2} ms ({gpu:.2} ms with the GPU's wait), CPU conversion {cpu:.2} ms"
    ))
}

pub async fn canvas_overlay_draws_discs_scanlines_lift_and_key_strip(make: Make<'_>) -> Outcome {
    let mut renderer = make();
    // renderer-owned overlay pass adds 0 bytes to `Owner::Level`.
    let level_live = renderer.gpu_live_of(Owner::Level);
    ensure_eq!(level_live.buffers, 0, "overlay buffers on Owner::Level");
    ensure_eq!(level_live.textures, 0, "overlay textures on Owner::Level");

    let red = renderer.owning(Owner::Images, || renderer.create_rgba_texture(1, 1, &RED));
    let mut list = DrawList::default();
    list.quads.push(Quad::new(Rect::SCREEN, &red));

    // Zero extra GL calls when `overlay` is empty and `console_lift_px == 0`.
    let empty_overlay = CanvasOverlay::default();
    renderer.render_scaled_with_overlay(
        &Destination::Canvas((64, 24)),
        &list,
        Color::BLACK,
        (32, 24),
        None,
    );
    renderer.take_gl_counts();
    renderer.render_scaled_with_overlay(
        &Destination::Canvas((64, 24)),
        &list,
        Color::BLACK,
        (32, 24),
        None,
    );
    let none_calls = renderer.take_gl_counts();
    renderer.render_scaled_with_overlay(
        &Destination::Canvas((64, 24)),
        &list,
        Color::BLACK,
        (32, 24),
        Some(&empty_overlay),
    );
    let empty_calls = renderer.take_gl_counts();
    ensure_eq!(
        empty_calls,
        none_calls,
        "empty overlay emitted extra GL calls"
    );

    // 1. `console_lift_px` shifts a letterboxed 4:3 picture (`32 × 24` in `64 × 24`)
    //    upward by 6 px, leaving black `[0, 0, 0, 255]` in rows `18..24`.
    let lifted = CanvasOverlay {
        console_lift_px: 6.0,
        ..Default::default()
    };
    let img = capture_scaled_with_overlay(
        &mut renderer,
        &list,
        Color::BLACK,
        (32, 24),
        (64, 24),
        Some(&lifted),
    )
    .await?;
    ensure_eq!(pixel(&img, 64, 32, 0), RED, "lifted top stays red");
    ensure_eq!(pixel(&img, 64, 32, 17), RED, "last lifted row is red");
    ensure_eq!(
        pixel(&img, 64, 32, 18),
        OPAQUE_BLACK,
        "first row below lifted picture is black"
    );
    ensure_eq!(
        pixel(&img, 64, 32, 23),
        OPAQUE_BLACK,
        "bottom row below lifted picture is black"
    );
    ensure_eq!(
        pixel(&img, 64, 8, 10),
        OPAQUE_BLACK,
        "left letterbox bar stays black"
    );

    // Also works when `render_size == canvas_size` (`32 × 24` in `32 × 24`).
    let img_same = capture_scaled_with_overlay(
        &mut renderer,
        &list,
        Color::BLACK,
        (32, 24),
        (32, 24),
        Some(&lifted),
    )
    .await?;
    ensure_eq!(pixel(&img_same, 32, 16, 17), RED, "same-size lifted row 17");
    ensure_eq!(
        pixel(&img_same, 32, 16, 18),
        OPAQUE_BLACK,
        "same-size lifted row 18 black"
    );

    // The pinch's magnification (#1360): twice about the picture's right
    // edge's middle, so its right half (green) fills the letterboxed
    // picture's place, its left quarter the left bar's, and the right bar,
    // past the picture's edge, stays black.
    let green = renderer.owning(Owner::Images, || renderer.create_rgba_texture(1, 1, &GREEN));
    let mut halves = DrawList::default();
    halves.quads.push(Quad::new(Rect::SCREEN, &red));
    halves
        .quads
        .push(Quad::new(Rect::new(512.0, 0.0, 512.0, 768.0), &green));
    let zoomed = CanvasOverlay {
        zoom: Some(PictureZoom {
            scale: 2.0,
            focus: [1.0, 0.5],
        }),
        ..Default::default()
    };
    let img = capture_scaled_with_overlay(
        &mut renderer,
        &halves,
        Color::BLACK,
        (32, 24),
        (64, 24),
        Some(&zoomed),
    )
    .await?;
    ensure_eq!(
        pixel(&img, 64, 8, 12),
        RED,
        "zoomed left quarter over the bar"
    );
    ensure_eq!(pixel(&img, 64, 20, 0), GREEN, "zoomed right half, top");
    ensure_eq!(pixel(&img, 64, 44, 23), GREEN, "zoomed right half, bottom");
    ensure_eq!(
        pixel(&img, 64, 56, 12),
        OPAQUE_BLACK,
        "right bar stays black"
    );

    // 2. Analytical SDF `Disc`, `ScanlinedGlyph` (`PERIOD = 3`, `DIM = 0.2`),
    //    `RoundedBox`, and rotated `-90°` CCW `Sprite`.
    let frame_tex = renderer.owning(Owner::Images, || {
        renderer.create_rgba_texture(
            2,
            2,
            &[
                120, 125, 130, 200, 140, 145, 150, 200, 140, 145, 150, 200, 120, 125, 130, 200,
            ],
        )
    });
    // 16 × 16 atlas:
    // - `[2..6, 2..6]` solid white opaque (for `ScanlinedGlyph`)
    // - `[10..14, 2..6]` 4 quadrants (RED, GREEN / BLUE, WHITE) for rotated `Sprite`
    let mut atlas_px = vec![0u8; 16 * 16 * 4];
    for y in 2..6usize {
        for x in 2..6usize {
            let i = (y * 16 + x) * 4;
            atlas_px[i..i + 4].copy_from_slice(&[255, 255, 255, 255]);
        }
        for x in 10..14usize {
            let c = match (x >= 12, y >= 4) {
                (false, false) => RED,
                (true, false) => GREEN,
                (false, true) => BLUE,
                (true, true) => WHITE,
            };
            let i = (y * 16 + x) * 4;
            atlas_px[i..i + 4].copy_from_slice(&c);
        }
    }
    let atlas_tex = renderer.owning(Owner::Images, || {
        renderer.create_rgba_texture(16, 16, &atlas_px)
    });

    let overlay = CanvasOverlay {
        console_lift_px: 0.0,
        zoom: None,
        frame: Some(frame_tex),
        atlas: Some(atlas_tex),
        primitives: vec![
            // Gunmetal disc at `(24, 24)`, radius `16`, 3 px white rim.
            OverlayPrimitive::Disc(OverlayDisc {
                centre: [24.0, 24.0],
                radius: 16.0,
                backing: [10.0 / 255.0, 12.0 / 255.0, 16.0 / 255.0, 0.4],
                frame_texel_px: 1.5,
                frame_opacity: 0.85,
                disc_alpha: 1.0,
                active_fill: [0.0; 4],
                rim_width: 3.0,
                rim_color: [1.0, 1.0, 1.0, 1.0],
                opacity: 1.0,
            }),
            // Scanlined glyph at `[52, 6, 12, 12]` over black, pure teal `[36, 178, 162]`.
            OverlayPrimitive::ScanlinedGlyph(OverlayGlyph {
                rect: [52.0, 6.0, 12.0, 12.0],
                source: [3.0, 3.0, 2.0, 2.0],
                color: [36.0 / 255.0, 178.0 / 255.0, 162.0 / 255.0, 1.0],
                opacity: 1.0,
            }),
            // Horizontal console keycap at `[8, 48, 36, 12]`.
            OverlayPrimitive::RoundedBox(OverlayRoundedBox {
                rect: [8.0, 48.0, 36.0, 12.0],
                corner_radius: 4.0,
                border_width: 2.0,
                fill_color: [40.0 / 255.0, 44.0 / 255.0, 50.0 / 255.0, 0.95],
                border_color: [1.0, 1.0, 1.0, 1.0],
                opacity: 1.0,
            }),
            // Portrait `-90°` CCW keycap + rotated sprite at `[52, 26, 20, 34]`.
            OverlayPrimitive::RoundedBox(OverlayRoundedBox {
                rect: [52.0, 26.0, 20.0, 34.0],
                corner_radius: 4.0,
                border_width: 2.0,
                fill_color: [36.0 / 255.0, 178.0 / 255.0, 162.0 / 255.0, 0.3],
                border_color: [1.0, 1.0, 1.0, 1.0],
                opacity: 1.0,
            }),
            // `-90°` CCW sprite inside `[54, 35, 16, 16]`: top-left of `[10..14, 2..6]` (RED)
            // lands at bottom-left, top-right (GREEN) lands at top-left.
            OverlayPrimitive::Sprite(OverlaySprite {
                corners: [[54.0, 51.0], [54.0, 35.0], [70.0, 35.0], [70.0, 51.0]],
                source: [10.0, 2.0, 4.0, 4.0],
                color: [1.0, 1.0, 1.0, 1.0],
                opacity: 1.0,
            }),
        ],
    };

    let empty_draw = DrawList::default();
    let out = capture_scaled_with_overlay(
        &mut renderer,
        &empty_draw,
        Color::BLACK,
        (80, 64),
        (80, 64),
        Some(&overlay),
    )
    .await?;

    // Disc: outside corner `(9, 9)` (dist = `hypot(14.5, 14.5) = 20.5 > 16`) is pure black;
    // rim pixel `(24, 9)` (dist = `14.5`, within `13..16`) is bright white;
    // centre `(24, 24)` is gunmetal grey (~105..125).
    ensure_eq!(
        pixel(&out, 80, 9, 9),
        OPAQUE_BLACK,
        "disc outside corner transparent"
    );
    ensure_near!(pixel(&out, 80, 24, 9), WHITE, 4, "disc circular white rim");
    let center_px = pixel(&out, 80, 24, 24);
    ensure!(
        center_px[0] > 80 && center_px[0] < 150 && center_px[3] == 255,
        "disc gunmetal interior: {center_px:?}"
    );

    // Scanlined glyph: rows `y = 6, 7` (`y % 3 != 2`) are full teal `[36, 178, 162]`,
    // row `y = 8` (`8 % 3 == 2`) is dimmed to `0.2×` (`[7, 36, 32]`),
    // rows `y = 9, 10` full again, row `y = 11` dimmed!
    for y in 6..18u32 {
        let p = pixel(&out, 80, 58, y);
        if y % 3 == 2 {
            ensure_near!(p, [7, 36, 32, 255], 2, "scanline dimmed row {y}");
        } else {
            ensure_near!(p, [36, 178, 162, 255], 2, "scanline full row {y}");
        }
    }

    // Horizontal keycap: white border at `(26, 48)`, dark keycap fill at `(26, 54)`,
    // outside rounded corner `(8, 48)` is not pure white.
    ensure_near!(
        pixel(&out, 80, 26, 48),
        WHITE,
        4,
        "horizontal keycap top border"
    );
    ensure_near!(
        pixel(&out, 80, 26, 54),
        [38, 42, 48, 255],
        4,
        "horizontal keycap fill"
    );
    ensure!(
        pixel(&out, 80, 8, 48)[0] < 128,
        "rounded keycap corner anti-aliased"
    );

    // Portrait `-90°` CCW rotated sprite inside vertical keycap:
    ensure_eq!(
        pixel(&out, 80, 58, 47),
        RED,
        "CCW sprite bottom-left is RED"
    );
    ensure_eq!(
        pixel(&out, 80, 58, 39),
        GREEN,
        "CCW sprite top-left is GREEN"
    );
    ensure_eq!(
        pixel(&out, 80, 66, 47),
        BLUE,
        "CCW sprite bottom-right is BLUE"
    );
    ensure_eq!(
        pixel(&out, 80, 66, 39),
        WHITE,
        "CCW sprite top-right is WHITE"
    );

    ensure_eq!(
        renderer.gpu_live_of(Owner::Level).texture_bytes,
        0,
        "Owner::Level texture_bytes stayed 0"
    );
    ensure_eq!(
        renderer.gpu_live_of(Owner::Level).buffer_bytes,
        0,
        "Owner::Level buffer_bytes stayed 0"
    );
    Ok(String::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The older-hardware integer path of startup.md 6.6, which the spec
    /// calls equivalent: the reference must agree with it.
    fn yuv_to_rgb_integer(y: u8, cb: u8, cr: u8) -> [u8; 4] {
        let c = 298 * (i32::from(y) - 16);
        let (d, e) = (i32::from(cb) - 128, i32::from(cr) - 128);
        let channel = |v: i32| (v >> 8).clamp(0, 255) as u8;
        [
            channel(c + 409 * e + 128),
            channel(c - 100 * d - 208 * e + 128),
            channel(c + 516 * d + 128),
            255,
        ]
    }

    #[test]
    fn conversion_paths_agree_and_zero_is_green() {
        for y in (0..=255).step_by(5) {
            for cb in (0..=255).step_by(15) {
                for cr in (0..=255).step_by(15) {
                    let (a, b) = (yuv_to_rgb(y, cb, cr), yuv_to_rgb_integer(y, cb, cr));
                    assert!(super::super::near(a, b, 2), "({y}, {cb}, {cr})");
                }
            }
        }
        assert_eq!(yuv_to_rgb_integer(0, 0, 0), [0, 135, 0, 255]);
        assert_eq!(yuv_to_rgb(0, 0, 0), [0, 135, 0, 255]);
    }
}
