// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The zoom's part of the item's interface as sprites: the binoculars'
//! target frames' corner pictures (docs/behavior/hud-binocular-frames.md
//! 3, 5) and the zoom picture over them (docs/behavior/hud-zoom.md 3), each
//! a picture of docs/formats/ui-layout.md 5.3 drawn with `hud\default`
//! (texel × vertex colour, alpha blending: the sprites' own drawing).

use std::io;

use crate::core::weapons::binocular_frames::{CORNER, TEXTURE, UI_HEIGHT, UI_WIDTH};
use crate::draw::Ctx;
use crate::level::ZoomHud;
use crate::scene::{Scene, Sprite};
use volya_engine_formats::ui::Color;
use volya_engine_formats::ui::layout::Rect;
use volya_engine_formats::ui::picture::PicturePlacement;

/// The corner pictures' layer.
pub const FRAMES: &str = "binocular frame";
/// The zoom picture's layer.
pub const PICTURE: &str = "zoom picture";

fn color(argb: u32) -> Color {
    let [a, r, g, b] = argb.to_be_bytes();
    Color::rgba(r, g, b, a)
}

/// Adds `hud`'s sprites to `scene`: every corner picture, 16 × 16 units
/// without stretch at its position with its texture rectangle and colour,
/// then the zoom picture with `stretch` on at the element's size 1024 ×
/// 768 from (0, 0), the whole texture, white. A texture that cannot be
/// read is an error.
pub fn draw(ctx: &mut Ctx<'_>, scene: &mut Scene, hud: &ZoomHud) -> io::Result<()> {
    let scale = ctx.scale();
    if !hud.corners.is_empty() {
        let frame = ctx
            .assets
            .texture(ctx.tree, ctx.data, TEXTURE, ctx.clock_ms)?;
        let (tw, th) = frame.size();
        let id = frame.id(0, false);
        for c in &hud.corners {
            let placement = PicturePlacement {
                position: c.position,
                size: (CORNER, CORNER),
                texture_rect: Rect::new(c.texture_rect.0, c.texture_rect.1, CORNER, CORNER),
                texture_size: (tw as f32, th as f32),
                color: color(c.color),
            };
            scene
                .sprites
                .push(Sprite::picture(FRAMES, id.clone(), &placement.quad(scale)));
        }
    }
    if let Some(path) = &hud.picture {
        let picture = ctx.assets.texture(ctx.tree, ctx.data, path, ctx.clock_ms)?;
        let (tw, th) = picture.size();
        let (tw, th) = (tw as f32, th as f32);
        let placement = PicturePlacement {
            position: (0.0, 0.0),
            size: (UI_WIDTH, UI_HEIGHT),
            texture_rect: Rect::new(0.0, 0.0, tw, th),
            texture_size: (tw, th),
            color: Color::WHITE,
        };
        let id = picture.id(0, false);
        (scene.sprites).push(Sprite::picture(PICTURE, id, &placement.quad(scale)));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::weapons::binocular_frames::Corner;
    use crate::data::ResolvedTexture;
    use crate::fixture;
    use volya_engine_formats::ui::Resolution;

    fn image(path: &str, size: (u32, u32)) -> ResolvedTexture {
        ResolvedTexture::Image {
            path: path.into(),
            size,
        }
    }

    fn sprites(resolution: Resolution, hud: &ZoomHud) -> Vec<Sprite> {
        let tree = fixture::tree();
        let data = fixture::data(&tree);
        let mut assets = fixture::assets();
        assets.insert(TEXTURE, image("frame.dds", (32, 32)));
        assets.insert("wpn\\scope", image("scope.dds", (1024, 1024)));
        let mut ctx = Ctx {
            tree: &tree,
            data: &data,
            assets: &mut assets,
            resolution,
            surface: crate::draw::Surface::screen(resolution),
            clock_ms: 0,
        };
        let mut scene = Scene::new(resolution);
        draw(&mut ctx, &mut scene, hud).unwrap();
        scene.sprites
    }

    /// hud-zoom.md 5: the whole screen at any size, the whole texture,
    /// white.
    #[test]
    fn the_zoom_picture_covers_the_screen() {
        let hud = ZoomHud {
            corners: Vec::new(),
            picture: Some("wpn\\scope".into()),
        };
        for (w, h) in [(1920, 1080), (1024, 768), (1280, 1024)] {
            let s = sprites(Resolution::new(w, h), &hud);
            assert_eq!(s.len(), 1);
            let p = &s[0];
            assert_eq!(p.layer, PICTURE);
            let (w, h) = (w as f32, h as f32);
            assert_eq!(p.corners[0], [-0.5, -0.5]);
            assert_eq!(p.corners[2], [w - 0.5, h - 0.5]);
            assert_eq!((p.uv_min, p.uv_max), ([0.0, 0.0], [1.0, 1.0]));
            assert_eq!(p.color, Color::WHITE);
        }
    }

    /// hud-binocular-frames.md 3, 5, 6: corner pictures of 16 × 16 units,
    /// their quarter of the texture, their colour; the picture last.
    #[test]
    fn the_corners_come_first_in_their_colour() {
        let corner = |position, texture_rect| Corner {
            position,
            texture_rect,
            color: 0x80B2_B2B2,
        };
        let hud = ZoomHud {
            corners: vec![
                corner((482.0, 302.0), (0.0, 0.0)),
                corner((530.0, 446.0), (16.0, 16.0)),
            ],
            picture: Some("wpn\\scope".into()),
        };
        let s = sprites(Resolution::new(1024, 768), &hud);
        let layers: Vec<_> = s.iter().map(|s| s.layer.as_str()).collect();
        assert_eq!(layers, [FRAMES, FRAMES, PICTURE]);
        assert_eq!(s[0].corners[0], [481.5, 301.5]);
        assert_eq!(s[0].corners[2], [497.5, 317.5]);
        assert_eq!((s[0].uv_min, s[0].uv_max), ([0.0, 0.0], [0.5, 0.5]));
        assert_eq!((s[1].uv_min, s[1].uv_max), ([0.5, 0.5], [1.0, 1.0]));
        assert_eq!(s[0].color, Color::rgba(0xB2, 0xB2, 0xB2, 0x80));
        // At 1920 × 1080 the top-left is floored, the size scaled.
        let s = sprites(Resolution::new(1920, 1080), &hud);
        assert_eq!(s[0].corners[0], [902.5, 423.5]);
        assert_eq!(s[0].corners[2], [932.5, 446.0]);
    }
}
