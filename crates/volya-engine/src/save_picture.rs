// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! A save's picture file from the frame it captured
//! (docs/formats/save-picture.md 4, sav.md 13): the frame's colours
//! through the display's colour table (4.1, item 2), reduced to
//! 128 × 128 and compressed as DXT1 with one mip level (item 3), stored as
//! a `.dds` file (item 4).
//!
//! The original's filter weights, dithering and DXT1 encoder are
//! unestablished (section 8); ours are our choice, as item 3 describes
//! them: a triangle (tent) filter over each picture texel's source area,
//! no dithering, every block opaque, its two colours the ends of the
//! block's colours along their principal axis.

use volya_engine_formats::dds::{Format, dxt1_file};

/// The picture's width and height (item 3).
pub const SIZE: usize = 128;

/// The picture file of a `width` × `height` frame `rgba` (8-bit R, G, B,
/// A, rows top first) whose colours `table` corrects: each channel's
/// output is the high byte of its 16-bit entry, alpha opaque (item 2).
/// `None` when the frame is empty or its pixels don't fill it (item 5: no
/// file).
pub fn picture(width: u32, height: u32, rgba: &[u8], table: &[u16; 256]) -> Option<Vec<u8>> {
    let (w, h) = (width as usize, height as usize);
    if w == 0 || h == 0 || rgba.len() != w * h * 4 {
        return None;
    }
    let corrected: [f32; 256] = std::array::from_fn(|i| f32::from(table[i] >> 8));
    let reduced = reduce(w, h, rgba, &corrected);
    let mut blocks = Vec::with_capacity(SIZE * SIZE / 2);
    for by in 0..SIZE / 4 {
        for bx in 0..SIZE / 4 {
            let texels = std::array::from_fn(|i| reduced[(by * 4 + i / 4) * SIZE + bx * 4 + i % 4]);
            blocks.extend_from_slice(&dxt1_block(&texels));
        }
    }
    Some(dxt1_file(SIZE as u32, SIZE as u32, &blocks))
}

/// Each picture texel's source pixels and their weights along one axis of
/// `src` pixels: a tent centred on the texel's centre, as wide each side
/// as one texel's source extent (at least one pixel), normalised.
fn tent(src: usize) -> Vec<(usize, Vec<f32>)> {
    let scale = src as f32 / SIZE as f32;
    let radius = scale.max(1.0);
    (0..SIZE)
        .map(|i| {
            let centre = (i as f32 + 0.5) * scale;
            let first = ((centre - radius - 0.5).floor().max(0.0)) as usize;
            let last = ((centre + radius - 0.5).ceil() as usize).min(src - 1);
            let mut weights: Vec<f32> = (first..=last)
                .map(|j| (1.0 - ((j as f32 + 0.5) - centre).abs() / radius).max(0.0))
                .collect();
            let sum: f32 = weights.iter().sum();
            if sum > 0.0 {
                weights.iter_mut().for_each(|w| *w /= sum);
            } else {
                // A source of one pixel at most: the nearest.
                weights.iter_mut().for_each(|w| *w = 0.0);
                weights[0] = 1.0;
            }
            (first, weights)
        })
        .collect()
}

/// The frame's colour-corrected RGB reduced to `SIZE` × `SIZE` (rows top
/// first), the tent filter applied across, then down.
fn reduce(w: usize, h: usize, rgba: &[u8], corrected: &[f32; 256]) -> Vec<[u8; 3]> {
    let (across, down) = (tent(w), tent(h));
    let mut rows = vec![[0.0f32; 3]; h * SIZE];
    for y in 0..h {
        let row = &rgba[y * w * 4..(y + 1) * w * 4];
        for (x, (first, weights)) in across.iter().enumerate() {
            let mut sum = [0.0f32; 3];
            for (k, &wt) in weights.iter().enumerate() {
                let p = &row[(first + k) * 4..][..3];
                for c in 0..3 {
                    sum[c] += wt * corrected[usize::from(p[c])];
                }
            }
            rows[y * SIZE + x] = sum;
        }
    }
    let mut out = vec![[0u8; 3]; SIZE * SIZE];
    for (y, (first, weights)) in down.iter().enumerate() {
        for x in 0..SIZE {
            let mut sum = [0.0f32; 3];
            for (k, &wt) in weights.iter().enumerate() {
                let p = rows[(first + k) * SIZE + x];
                for c in 0..3 {
                    sum[c] += wt * p[c];
                }
            }
            out[y * SIZE + x] = sum.map(|v| v.round().clamp(0.0, 255.0) as u8);
        }
    }
    out
}

/// `rgb` as RGB 5:6:5, rounded.
fn rgb565(rgb: [f32; 3]) -> u16 {
    let q = |v: f32, max: f32| (v.clamp(0.0, 255.0) * max / 255.0).round() as u16;
    (q(rgb[0], 31.0) << 11) | (q(rgb[1], 63.0) << 5) | q(rgb[2], 31.0)
}

/// One opaque DXT1 block of `texels` (row order): its colours' principal
/// axis through their mean, the two end colours of their spread along it
/// as the block's colours (the first the greater, so the block has four
/// opaque colours), each texel the nearest of the four.
fn dxt1_block(texels: &[[u8; 3]; 16]) -> [u8; 8] {
    let f = texels.map(|t| t.map(f32::from));
    let mean = [0, 1, 2].map(|c| f.iter().map(|t| t[c]).sum::<f32>() / 16.0);
    let mut cov = [[0.0f32; 3]; 3];
    for t in &f {
        let d = [0, 1, 2].map(|c| t[c] - mean[c]);
        for i in 0..3 {
            for j in 0..3 {
                cov[i][j] += d[i] * d[j];
            }
        }
    }
    // The principal axis by power iteration, from the covariance's column
    // of the channel that varies most; none for one colour (the mean).
    let unit = |v: [f32; 3]| {
        let len = v.iter().map(|x| x * x).sum::<f32>().sqrt();
        (len > 1e-6).then(|| v.map(|x| x / len))
    };
    let widest = (0..3)
        .max_by(|&a, &b| cov[a][a].total_cmp(&cov[b][b]))
        .unwrap_or(0);
    let mut axis = unit([0, 1, 2].map(|i| cov[i][widest])).unwrap_or([0.0; 3]);
    for _ in 0..8 {
        let next = [0, 1, 2].map(|i| (0..3).map(|j| cov[i][j] * axis[j]).sum::<f32>());
        match unit(next) {
            Some(next) => axis = next,
            None => break,
        }
    }
    let along = |t: &[f32; 3]| (0..3).map(|c| (t[c] - mean[c]) * axis[c]).sum::<f32>();
    let (lo, hi) = f
        .iter()
        .map(along)
        .fold((0.0f32, 0.0f32), |(lo, hi), p| (lo.min(p), hi.max(p)));
    let end = |s: f32| [0, 1, 2].map(|c| mean[c] + s * axis[c]);
    let (mut c0, mut c1) = (rgb565(end(hi)), rgb565(end(lo)));
    if c0 < c1 {
        std::mem::swap(&mut c0, &mut c1);
    }
    let mut block = [0u8; 8];
    block[..2].copy_from_slice(&c0.to_le_bytes());
    block[2..4].copy_from_slice(&c1.to_le_bytes());
    // Equal colours give the three-colour mode: index 0 everywhere, opaque.
    if c0 == c1 {
        return block;
    }
    let (palette, _) = Format::Bc1.colour_block(&block).expect("a BC1 palette");
    let mut indices = 0u32;
    for (i, t) in texels.iter().enumerate() {
        let distance = |p: &[u8; 4]| {
            (0..3)
                .map(|c| (i32::from(p[c]) - i32::from(t[c])).pow(2))
                .sum::<i32>()
        };
        let best = (0..4).min_by_key(|&k| distance(&palette[k])).unwrap_or(0);
        indices |= (best as u32) << (2 * i);
    }
    block[4..].copy_from_slice(&indices.to_le_bytes());
    block
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::display::DisplayColour;
    use volya_engine_formats::dds::Dds;

    fn identity() -> [u16; 256] {
        DisplayColour::default().table()
    }

    fn decoded(file: &[u8]) -> Vec<u8> {
        let dds = Dds::parse(file).unwrap();
        dds.format.to_rgba8(dds.level(0, 0), dds.width, dds.height)
    }

    #[test]
    fn a_frame_gives_a_128_by_128_dxt1_file_of_one_level() {
        // save-picture.md 4.3, 4.4, 7.5: 8 192 bytes of blocks; with the
        // signature and header 8 320 bytes.
        let rgba = [10u8, 20, 30, 255].repeat(1024 * 768);
        let file = picture(1024, 768, &rgba, &identity()).unwrap();
        assert_eq!(file.len(), 8320);
        let dds = Dds::parse(&file).unwrap();
        assert_eq!((dds.width, dds.height, dds.mip_levels), (128, 128, 1));
        assert_eq!(dds.format, Format::Bc1);
        // One colour comes back as nearly itself, opaque.
        for p in decoded(&file).chunks(4) {
            assert!(p[3] == 255 && (0..3).all(|c| p[c].abs_diff([10, 20, 30][c]) <= 4));
        }
        // Empty or short frames give no file (4.5).
        assert!(picture(0, 768, &[], &identity()).is_none());
        assert!(picture(2, 2, &[0; 15], &identity()).is_none());
    }

    #[test]
    fn the_colour_table_corrects_the_frame() {
        // Section 4.1's vectors: gamma 1.5 maps 64 to 101, 128 to 161.
        let table = DisplayColour {
            gamma: 1.5,
            brightness: 1.0,
            contrast: 1.0,
        }
        .table();
        let rgba = [64u8, 128, 64, 0].repeat(256 * 256);
        let out = decoded(&picture(256, 256, &rgba, &table).unwrap());
        let p = &out[..4];
        assert!(p[0].abs_diff(101) <= 4 && p[1].abs_diff(161) <= 4, "{p:?}");
        assert_eq!(p[3], 255);
    }

    #[test]
    fn the_whole_frame_is_reduced_whatever_its_aspect() {
        // Left half red, right half blue, top to bottom; at 1280 × 720 the
        // picture's left texels are red and its right ones blue, the
        // middle columns mixed.
        let (w, h) = (1280, 720);
        let mut rgba = Vec::with_capacity(w * h * 4);
        for _ in 0..h {
            for x in 0..w {
                rgba.extend(if x < w / 2 {
                    [255, 0, 0, 255]
                } else {
                    [0, 0, 255, 255]
                });
            }
        }
        let out = decoded(&picture(w as u32, h as u32, &rgba, &identity()).unwrap());
        let at = |x: usize, y: usize| &out[(y * SIZE + x) * 4..][..3];
        for y in [0, 64, 127] {
            assert_eq!(at(0, y), [255, 0, 0]);
            assert_eq!(at(60, y), [255, 0, 0]);
            assert_eq!(at(67, y), [0, 0, 255]);
            assert_eq!(at(127, y), [0, 0, 255]);
        }
        // The two columns at the edge mix both, about 7 : 1.
        for x in [63, 64] {
            let m = at(x, 10);
            assert!(m[0] > 16 && m[2] > 16, "{x}: {m:?}");
        }
    }

    #[test]
    fn a_block_keeps_its_two_colours_and_their_mix() {
        let mut texels = [[200u8, 40, 0]; 16];
        texels[5] = [0, 40, 200];
        let block = dxt1_block(&texels);
        let raw0 = u16::from_le_bytes([block[0], block[1]]);
        let raw1 = u16::from_le_bytes([block[2], block[3]]);
        assert!(raw0 > raw1, "four opaque colours");
        assert!(!Format::Bc1.block_has_transparency(&block));
        let out = Format::Bc1.decode_block(&block);
        for (t, o) in texels.iter().zip(out) {
            assert!((0..3).all(|c| t[c].abs_diff(o[c]) <= 8), "{t:?} {o:?}");
        }
    }
}
