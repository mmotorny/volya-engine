// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! HUD touch-controls art loader, procedural glyph rasterizer, atlas builder,
//! and [`TouchOverlayDraw`] -> [`CanvasOverlay`] converter (`#1327`).
//!
//! The art:
//! - Game UI textures decoded through [`crate::ui_image`] (`ui\ui_hud_frame_back`
//!   gunmetal disc tiling, posture silhouettes `ui_hud_soldier_crouch`/`_creep`/
//!   `_sprint`, segmented sprint ring `ui_hud_grenadetarget_d`, map spot ring
//!   from `ui\ui_common`, engraved `device_torch` night-vision headset, and
//!   `ui_hud_icon_PDA`), with close vector approximations standing in for any
//!   missing texture or when no game data is present.
//! - Palette derived from the crouch icon's mean texel colour (`teal`) and
//!   `[hud_cursor] cross_color` (`grey`).
//! - Crisp supersampled procedural vector glyphs, chevrons, and console key
//!   strip labels packed with a 4-texel transparent gutter into a single RGBA8
//!   atlas texture owned under [`Owner::Images`].

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use crate::core::vfs::Vfs;
use crate::data::GameData;
use crate::render::gl::Owner;
use crate::render::{
    CanvasOverlay, OverlayDisc, OverlayGlyph, OverlayPrimitive, OverlayRoundedBox, OverlaySprite,
    PictureZoom, Renderer, Texture,
};
use crate::touch_controls::{
    ButtonDraw, ButtonGlyph, ButtonRim, CONSOLE_STRIP_KEYS, ConsoleStripDraw, EdgeChevron,
    GlyphColor, SprintLockDraw, StickBaseRim, StickDraw, StripOrientation, TouchOverlayDraw,
};
use crate::ui_image::{self, Source};
use volya_engine_formats::pe::Rgba;

/// CSS pixels per texel of the tiled gunmetal backing.
pub const BUTTON_TEXEL_CSS: f32 = 0.75;
/// CSS pixels per texel of the stick knob's tiled gunmetal.
pub const KNOB_TEXEL_CSS: f32 = 0.6;
/// HUD rim stroke width in CSS pixels.
pub const RIM_WIDTH_CSS: f32 = 1.5;

/// Approximate palette when no game data is loaded.
pub const APPROXIMATE_TEAL: [u8; 3] = [36, 178, 162];
pub const APPROXIMATE_GREY: [u8; 3] = [178, 178, 178];

const TRIM_THRESHOLD: u8 = 8;
const ATLAS_GUTTER: u32 = 4;
const VECTOR_GLYPH_PX: u32 = 96;
const LABEL_SCALE: f32 = 4.0;
const LABEL_EM_CSS: f32 = 14.0;
const SUPERSAMPLE: u32 = 4;

/// Shared HUD instrument colour palette.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TouchPalette {
    pub teal: [u8; 3],
    pub teal_hi: [u8; 3],
    pub pale: [u8; 3],
    pub grey: [u8; 3],
}

impl TouchPalette {
    pub fn new(teal: [u8; 3], grey: [u8; 3]) -> Self {
        Self {
            teal,
            teal_hi: lift_color(teal, 0.35),
            pale: lift_color(teal, 0.85),
            grey,
        }
    }

    pub fn approximate() -> Self {
        Self::new(APPROXIMATE_TEAL, APPROXIMATE_GREY)
    }
}

fn lift_color(color: [u8; 3], amount: f32) -> [u8; 3] {
    color.map(|c| (f32::from(c) + (255.0 - f32::from(c)) * amount).round() as u8)
}

fn rgba_f32([r, g, b]: [u8; 3], alpha: f32) -> [f32; 4] {
    [
        f32::from(r) / 255.0,
        f32::from(g) / 255.0,
        f32::from(b) / 255.0,
        alpha,
    ]
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct AtlasRects {
    pub crouch: [f32; 4],
    pub creep: [f32; 4],
    pub sprint: [f32; 4],
    pub segments: [f32; 4],
    pub spot: [f32; 4],
    pub torch_icon: [f32; 4],
    pub pda: [f32; 4],
    pub menu: [f32; 4],
    pub console: [f32; 4],
    pub inventory: [f32; 4],
    pub torch_beam: [f32; 4],
    pub use_door: [f32; 4],
    pub jump: [f32; 4],
    pub sprint_hint: [f32; 4],
    pub edge_chevron: [f32; 4],
    pub strip_labels: [[f32; 4]; 7],
    /// The slot buttons' numbers 1 … 6.
    pub slot_labels: [[f32; 4]; 6],
    pub medkit: [f32; 4],
    pub bandage: [f32; 4],
    pub fire: [f32; 4],
    pub fire_mode: [f32; 4],
    pub reload: [f32; 4],
    pub ammo_type: [f32; 4],
    pub throw: [f32; 4],
    pub aim: [f32; 4],
    pub zoom_in: [f32; 4],
    pub zoom_out: [f32; 4],
    pub grenade_type: [f32; 4],
    pub second_attack: [f32; 4],
}

impl AtlasRects {
    fn glyph(&self, glyph: ButtonGlyph) -> [f32; 4] {
        match glyph {
            ButtonGlyph::Menu => self.menu,
            ButtonGlyph::Console => self.console,
            ButtonGlyph::Inventory => self.inventory,
            ButtonGlyph::Pda => self.pda,
            ButtonGlyph::TorchOff | ButtonGlyph::TorchOn => self.torch_beam,
            ButtonGlyph::NightOff | ButtonGlyph::NightOn => self.torch_icon,
            ButtonGlyph::Use => self.use_door,
            ButtonGlyph::Jump => self.jump,
            ButtonGlyph::CrouchNormal | ButtonGlyph::CrouchOn => self.crouch,
            ButtonGlyph::CrouchLow => self.creep,
            ButtonGlyph::Slot(n) | ButtonGlyph::SlotOn(n) => {
                self.slot_labels[usize::from(n.clamp(1, 6) - 1)]
            }
            ButtonGlyph::Medkit => self.medkit,
            ButtonGlyph::Bandage => self.bandage,
            ButtonGlyph::Fire => self.fire,
            ButtonGlyph::FireMode => self.fire_mode,
            ButtonGlyph::Reload => self.reload,
            ButtonGlyph::AmmoType => self.ammo_type,
            ButtonGlyph::Throw => self.throw,
            ButtonGlyph::Aim => self.aim,
            ButtonGlyph::ZoomIn => self.zoom_in,
            ButtonGlyph::ZoomOut => self.zoom_out,
            ButtonGlyph::GrenadeType => self.grenade_type,
            ButtonGlyph::SecondAttack => self.second_attack,
        }
    }
}

pub(crate) struct BuiltArt {
    pub game: bool,
    pub missing: Vec<&'static str>,
    pub palette: TouchPalette,
    pub frame: Rgba,
    pub atlas: Rgba,
    pub rects: AtlasRects,
}

/// GPU textures and layout tables for rendering [`TouchOverlayDraw`] onto the
/// canvas (`Owner::Images`).
#[derive(Clone, Debug)]
pub struct TouchArt {
    game: bool,
    missing: Vec<&'static str>,
    palette: TouchPalette,
    frame: Texture,
    atlas: Texture,
    rects: AtlasRects,
}

impl TouchArt {
    /// Decodes the game's UI textures from `tree` and `data`, falling back per
    /// image to its vector approximation if any piece is missing, and uploads
    /// the gunmetal `frame` texture and glyph/sprite `atlas` under
    /// [`Owner::Images`].
    pub fn from_game(renderer: &Renderer, tree: &dyn Vfs, data: &GameData) -> Self {
        let built = build_game_art_cpu(tree, data);
        Self::upload(renderer, built)
    }

    /// Builds the procedural stand-in HUD art without game archives, uploaded
    /// under [`Owner::Images`].
    pub fn approximate(renderer: &Renderer) -> Self {
        let built = build_approximate_art_cpu();
        Self::upload(renderer, built)
    }

    fn upload(renderer: &Renderer, built: BuiltArt) -> Self {
        let (frame, atlas) = renderer.owning(Owner::Images, || {
            let f = renderer.create_rgba_texture(
                built.frame.width,
                built.frame.height,
                &built.frame.pixels,
            );
            let a = renderer.create_rgba_texture(
                built.atlas.width,
                built.atlas.height,
                &built.atlas.pixels,
            );
            (f, a)
        });
        Self {
            game: built.game,
            missing: built.missing,
            palette: built.palette,
            frame,
            atlas,
            rects: built.rects,
        }
    }

    /// `true` when constructed via [`TouchArt::from_game`].
    pub fn is_game_art(&self) -> bool {
        self.game
    }

    /// Names of any game art pieces that failed to load and fell back to
    /// approximations (empty when all 8 pieces loaded from game data).
    pub fn missing(&self) -> &[&'static str] {
        &self.missing
    }

    /// Active HUD instrument palette.
    pub fn palette(&self) -> TouchPalette {
        self.palette
    }

    /// Converts `draw` into a renderer-ready [`CanvasOverlay`].
    pub fn build_overlay(&self, draw: &TouchOverlayDraw) -> CanvasOverlay {
        let mut primitives = Vec::new();
        emit_primitives(&mut primitives, &self.palette, &self.rects, draw);
        let lift = if draw.console_lift > 0.0 {
            draw.console_lift * draw.dpr
        } else {
            0.0
        };
        let zoom = (draw.zoom > 1.0).then_some(PictureZoom {
            scale: draw.zoom,
            focus: draw.zoom_focus,
        });
        if primitives.is_empty() && lift == 0.0 && zoom.is_none() {
            return CanvasOverlay::default();
        }
        CanvasOverlay {
            console_lift_px: lift,
            zoom,
            frame: (!primitives.is_empty()).then(|| self.frame.clone()),
            atlas: (!primitives.is_empty()).then(|| self.atlas.clone()),
            primitives,
        }
    }
}

pub(crate) fn build_game_art_cpu(tree: &dyn Vfs, data: &GameData) -> BuiltArt {
    let mut missing = Vec::new();
    let load = |source: Source, region: Option<[u32; 4]>| {
        ui_image::load(
            tree,
            &data.aliases,
            &data.descriptions,
            &data.system,
            &source,
            region,
        )
    };

    let frame = match load(Source::Path("ui\\ui_hud_frame_back".into()), None) {
        Ok(img) if img.width > 0 && img.height > 0 => img,
        _ => {
            missing.push("frame");
            approximate_frame()
        }
    };

    let mut crouch_mean = None;
    let crouch = match load(Source::Id("ui_hud_soldier_crouch".into()), None) {
        Ok(img) if img.width > 0 && img.height > 0 => {
            let (sil, mean) = ui_image::silhouette(&img);
            crouch_mean = mean;
            white_mask(&trim_rgba(&sil, TRIM_THRESHOLD))
        }
        _ => {
            missing.push("crouch");
            approximate_figure(FigureKind::Crouch)
        }
    };

    let creep = match load(Source::Id("ui_hud_soldier_creep".into()), None) {
        Ok(img) if img.width > 0 && img.height > 0 => {
            let (sil, _) = ui_image::silhouette(&img);
            white_mask(&trim_rgba(&sil, TRIM_THRESHOLD))
        }
        _ => {
            missing.push("creep");
            approximate_figure(FigureKind::Creep)
        }
    };

    let sprint = match load(Source::Id("ui_hud_soldier_sprint".into()), None) {
        Ok(img) if img.width > 0 && img.height > 0 => {
            let (sil, _) = ui_image::silhouette(&img);
            white_mask(&trim_rgba(&sil, TRIM_THRESHOLD))
        }
        _ => {
            missing.push("sprint");
            approximate_figure(FigureKind::Sprint)
        }
    };

    let segments = match load(Source::Id("ui_hud_grenadetarget_d".into()), None) {
        Ok(img) if img.width > 0 && img.height > 0 => white_mask(&img),
        _ => {
            missing.push("segments");
            approximate_segments()
        }
    };

    let spot = match load(
        Source::Path("ui\\ui_common".into()),
        Some([728, 577, 50, 50]),
    ) {
        Ok(img) if img.width > 0 && img.height > 0 => bleed_transparent_rgb(&img),
        _ => {
            missing.push("spot");
            bleed_transparent_rgb(&approximate_spot())
        }
    };

    let torch_icon = match load(Source::Item("device_torch".into()), None) {
        Ok(img) if img.width > 0 && img.height > 0 => {
            let eng = ui_image::engraving(&img);
            white_mask(&trim_rgba(&eng, TRIM_THRESHOLD))
        }
        _ => {
            missing.push("torchIcon");
            approximate_torch_icon()
        }
    };

    let pda = match load(Source::Id("ui_hud_icon_PDA".into()), None) {
        Ok(img) if img.width > 0 && img.height > 0 => {
            let (sil, _) = ui_image::silhouette(&img);
            white_mask(&trim_rgba(&sil, TRIM_THRESHOLD))
        }
        _ => {
            missing.push("pda");
            approximate_pda_icon()
        }
    };

    let teal = crouch_mean.unwrap_or(APPROXIMATE_TEAL);
    let grey = ui_image::cross_color(&data.system)
        .map(|[r, g, b, _]| [r, g, b].map(|c| (c * 255.0).round() as u8))
        .unwrap_or(APPROXIMATE_GREY);
    let palette = TouchPalette::new(teal, grey);
    let (atlas, rects) = pack_atlas(crouch, creep, sprint, segments, spot, torch_icon, pda);

    BuiltArt {
        game: true,
        missing,
        palette,
        frame,
        atlas,
        rects,
    }
}

pub(crate) fn build_approximate_art_cpu() -> BuiltArt {
    let frame = approximate_frame();
    let crouch = approximate_figure(FigureKind::Crouch);
    let creep = approximate_figure(FigureKind::Creep);
    let sprint = approximate_figure(FigureKind::Sprint);
    let segments = approximate_segments();
    let spot = bleed_transparent_rgb(&approximate_spot());
    let torch_icon = approximate_torch_icon();
    let pda = approximate_pda_icon();
    let (atlas, rects) = pack_atlas(crouch, creep, sprint, segments, spot, torch_icon, pda);

    BuiltArt {
        game: false,
        missing: Vec::new(),
        palette: TouchPalette::approximate(),
        frame,
        atlas,
        rects,
    }
}

/// Trims transparent margins whose alpha is `<= threshold`.
pub(crate) fn trim_rgba(image: &Rgba, threshold: u8) -> Rgba {
    let (w, h) = (image.width, image.height);
    let mut x0 = w;
    let mut y0 = h;
    let mut x1 = 0u32;
    let mut y1 = 0u32;
    let mut any = false;
    for y in 0..h {
        for x in 0..w {
            let a = image.pixels[((y * w + x) * 4 + 3) as usize];
            if a > threshold {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
                any = true;
            }
        }
    }
    if !any {
        image.clone()
    } else {
        ui_image::crop(image, [x0, y0, x1 - x0 + 1, y1 - y0 + 1])
    }
}

/// Sets every texel's RGB to `[255, 255, 255]` while keeping its exact alpha,
/// matching `recolour` (`source-in`) without bilinear dark fringes.
fn white_mask(image: &Rgba) -> Rgba {
    let mut pixels = image.pixels.clone();
    for p in pixels.as_chunks_mut::<4>().0 {
        p[0] = 255;
        p[1] = 255;
        p[2] = 255;
    }
    Rgba {
        width: image.width,
        height: image.height,
        pixels,
    }
}

/// Propagates RGB of non-transparent texels into neighbouring `alpha == 0`
/// texels (keeping `alpha == 0`) so linear filtering never interpolates toward
/// black at transparent sprite boundaries.
fn bleed_transparent_rgb(image: &Rgba) -> Rgba {
    let (w, h) = (image.width as usize, image.height as usize);
    let mut cur = image.pixels.clone();
    let mut seeded = vec![false; w * h];
    for (i, p) in cur.as_chunks::<4>().0.iter().enumerate() {
        seeded[i] = p[3] > 0;
    }
    for _ in 0..4 {
        let prev = cur.clone();
        let prev_seeded = seeded.clone();
        for y in 0..h {
            for x in 0..w {
                let idx = y * w + x;
                if prev_seeded[idx] {
                    continue;
                }
                let mut sum = [0u32; 3];
                let mut count = 0u32;
                for dy in -1isize..=1 {
                    for dx in -1isize..=1 {
                        let nx = x as isize + dx;
                        let ny = y as isize + dy;
                        if nx >= 0 && (nx as usize) < w && ny >= 0 && (ny as usize) < h {
                            let nidx = ny as usize * w + nx as usize;
                            if prev_seeded[nidx] {
                                let p = &prev[nidx * 4..nidx * 4 + 3];
                                sum[0] += u32::from(p[0]);
                                sum[1] += u32::from(p[1]);
                                sum[2] += u32::from(p[2]);
                                count += 1;
                            }
                        }
                    }
                }
                if let Some(half) = (count > 0).then_some(count / 2) {
                    let avg = |s: u32| s.saturating_add(half).checked_div(count).unwrap_or(0) as u8;
                    cur[idx * 4] = avg(sum[0]);
                    cur[idx * 4 + 1] = avg(sum[1]);
                    cur[idx * 4 + 2] = avg(sum[2]);
                    seeded[idx] = true;
                }
            }
        }
    }
    Rgba {
        width: image.width,
        height: image.height,
        pixels: cur,
    }
}

struct AtlasPacker {
    max_width: u32,
    cursor_x: u32,
    cursor_y: u32,
    row_height: u32,
    used_width: u32,
    entries: Vec<(u32, u32, Rgba, bool)>,
}

impl AtlasPacker {
    fn new(max_width: u32) -> Self {
        Self {
            max_width,
            cursor_x: ATLAS_GUTTER,
            cursor_y: ATLAS_GUTTER,
            row_height: 0,
            used_width: 0,
            entries: Vec::new(),
        }
    }

    fn push(&mut self, img: Rgba, white_gutter: bool) -> [f32; 4] {
        let w = img.width.max(1);
        let h = img.height.max(1);
        if self.cursor_x + w + ATLAS_GUTTER > self.max_width && self.cursor_x > ATLAS_GUTTER {
            self.cursor_x = ATLAS_GUTTER;
            self.cursor_y += self.row_height + ATLAS_GUTTER * 2;
            self.row_height = 0;
        }
        let x = self.cursor_x;
        let y = self.cursor_y;
        self.cursor_x += w + ATLAS_GUTTER * 2;
        self.row_height = self.row_height.max(h);
        self.used_width = self.used_width.max(x + w + ATLAS_GUTTER);
        let rect = [x as f32, y as f32, w as f32, h as f32];
        self.entries.push((x, y, img, white_gutter));
        rect
    }

    fn finish(self) -> Rgba {
        let width = self.used_width.max(1).next_power_of_two();
        let height = (self.cursor_y + self.row_height + ATLAS_GUTTER)
            .max(1)
            .next_power_of_two();
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        for (ox, oy, img, white_gutter) in self.entries {
            if white_gutter {
                let gx0 = ox.saturating_sub(ATLAS_GUTTER);
                let gy0 = oy.saturating_sub(ATLAS_GUTTER);
                let gx1 = (ox + img.width + ATLAS_GUTTER).min(width);
                let gy1 = (oy + img.height + ATLAS_GUTTER).min(height);
                for y in gy0..gy1 {
                    for x in gx0..gx1 {
                        let dst = ((y * width + x) * 4) as usize;
                        pixels[dst] = 255;
                        pixels[dst + 1] = 255;
                        pixels[dst + 2] = 255;
                    }
                }
            } else if img.width > 0 && img.height > 0 {
                let gx0 = ox.saturating_sub(ATLAS_GUTTER);
                let gy0 = oy.saturating_sub(ATLAS_GUTTER);
                let gx1 = (ox + img.width + ATLAS_GUTTER).min(width);
                let gy1 = (oy + img.height + ATLAS_GUTTER).min(height);
                for y in gy0..gy1 {
                    let sy = y.clamp(oy, oy + img.height - 1) - oy;
                    for x in gx0..gx1 {
                        let sx = x.clamp(ox, ox + img.width - 1) - ox;
                        let src = ((sy * img.width + sx) * 4) as usize;
                        let dst = ((y * width + x) * 4) as usize;
                        pixels[dst..dst + 3].copy_from_slice(&img.pixels[src..src + 3]);
                    }
                }
            }
            for y in 0..img.height {
                let src_row = (y * img.width * 4) as usize;
                let dst_row = (((oy + y) * width + ox) * 4) as usize;
                let row_bytes = (img.width * 4) as usize;
                pixels[dst_row..dst_row + row_bytes]
                    .copy_from_slice(&img.pixels[src_row..src_row + row_bytes]);
            }
        }
        Rgba {
            width,
            height,
            pixels,
        }
    }
}

fn pack_atlas(
    crouch: Rgba,
    creep: Rgba,
    sprint: Rgba,
    segments: Rgba,
    spot: Rgba,
    torch_icon: Rgba,
    pda: Rgba,
) -> (Rgba, AtlasRects) {
    let mut p = AtlasPacker::new(1024);
    let crouch = p.push(crouch, true);
    let creep = p.push(creep, true);
    let sprint = p.push(sprint, true);
    let segments = p.push(segments, true);
    let spot = p.push(spot, false);
    let torch_icon = p.push(torch_icon, true);
    let pda = p.push(pda, true);

    let menu = p.push(rasterize_vector_glyph(VectorGlyph::Menu), true);
    let console = p.push(rasterize_vector_glyph(VectorGlyph::Console), true);
    let inventory = p.push(rasterize_vector_glyph(VectorGlyph::Inventory), true);
    let torch_beam = p.push(rasterize_vector_glyph(VectorGlyph::Torch), true);
    let use_door = p.push(rasterize_vector_glyph(VectorGlyph::Use), true);
    let jump = p.push(rasterize_vector_glyph(VectorGlyph::Jump), true);
    let sprint_hint = p.push(rasterize_sprint_hint(), true);
    let edge_chevron = p.push(rasterize_edge_chevron(), true);

    let strip_labels = std::array::from_fn(|i| {
        let label = CONSOLE_STRIP_KEYS[i].label;
        p.push(rasterize_strip_label(label), true)
    });
    let slot_labels = std::array::from_fn(|i| {
        let label = SLOT_LABELS[i];
        p.push(rasterize_strip_label(label), true)
    });
    let medkit = p.push(rasterize_vector_glyph(VectorGlyph::Medkit), true);
    let bandage = p.push(rasterize_vector_glyph(VectorGlyph::Bandage), true);
    let fire = p.push(rasterize_vector_glyph(VectorGlyph::Fire), true);
    let fire_mode = p.push(rasterize_vector_glyph(VectorGlyph::FireMode), true);
    let reload = p.push(rasterize_vector_glyph(VectorGlyph::Reload), true);
    let ammo_type = p.push(rasterize_vector_glyph(VectorGlyph::AmmoType), true);
    let throw = p.push(rasterize_vector_glyph(VectorGlyph::Throw), true);
    let aim = p.push(rasterize_vector_glyph(VectorGlyph::Aim), true);
    let zoom_in = p.push(rasterize_vector_glyph(VectorGlyph::ZoomIn), true);
    let zoom_out = p.push(rasterize_vector_glyph(VectorGlyph::ZoomOut), true);
    let grenade_type = p.push(rasterize_vector_glyph(VectorGlyph::GrenadeType), true);
    let second_attack = p.push(rasterize_vector_glyph(VectorGlyph::SecondAttack), true);

    let atlas = p.finish();
    (
        atlas,
        AtlasRects {
            crouch,
            creep,
            sprint,
            segments,
            spot,
            torch_icon,
            pda,
            menu,
            console,
            inventory,
            torch_beam,
            use_door,
            jump,
            sprint_hint,
            edge_chevron,
            strip_labels,
            slot_labels,
            medkit,
            bandage,
            fire,
            fire_mode,
            reload,
            ammo_type,
            throw,
            aim,
            zoom_in,
            zoom_out,
            grenade_type,
            second_attack,
        },
    )
}

// ---------------------------------------------------------------------------
//Supersampled 2D Vector & Approximation Rasterizers
// ---------------------------------------------------------------------------

fn supersample_alpha(width: u32, height: u32, sample_alpha: impl Fn(f32, f32) -> f32) -> Rgba {
    let n = SUPERSAMPLE;
    let inv_n = 1.0 / n as f32;
    let total = (n * n) as f32;
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let mut sum = 0.0f32;
            for sy in 0..n {
                let py = y as f32 + (sy as f32 + 0.5) * inv_n;
                for sx in 0..n {
                    let px = x as f32 + (sx as f32 + 0.5) * inv_n;
                    sum += sample_alpha(px, py).clamp(0.0, 1.0);
                }
            }
            let a = ((sum / total) * 255.0).round() as u8;
            pixels.extend_from_slice(&[255, 255, 255, a]);
        }
    }
    Rgba {
        width,
        height,
        pixels,
    }
}

fn sd_round_rect(p: [f32; 2], [x, y, w, h]: [f32; 4], radius: f32) -> f32 {
    let hw = w * 0.5;
    let hh = h * 0.5;
    let r = radius.clamp(0.0, hw.min(hh));
    let qx = (p[0] - (x + hw)).abs() - (hw - r);
    let qy = (p[1] - (y + hh)).abs() - (hh - r);
    let out_len = qx.max(0.0).hypot(qy.max(0.0));
    out_len + qx.max(qy).min(0.0) - r
}

fn in_rect(p: [f32; 2], [x, y, w, h]: [f32; 4]) -> bool {
    p[0] >= x && p[0] <= x + w && p[1] >= y && p[1] <= y + h
}

fn in_round_rect(p: [f32; 2], [x, y, w, h, r]: [f32; 5]) -> bool {
    sd_round_rect(p, [x, y, w, h], r) <= 0.0
}

fn dist_segment(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let len_sq = dx * dx + dy * dy;
    if len_sq <= 1e-8 {
        return (p[0] - a[0]).hypot(p[1] - a[1]);
    }
    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len_sq).clamp(0.0, 1.0);
    (p[0] - (a[0] + t * dx)).hypot(p[1] - (a[1] + t * dy))
}

fn in_polyline_round(p: [f32; 2], pts: &[[f32; 2]], width: f32) -> bool {
    let hw = width * 0.5;
    pts.windows(2)
        .any(|seg| dist_segment(p, seg[0], seg[1]) <= hw)
}

fn in_polygon(p: [f32; 2], poly: &[[f32; 2]]) -> bool {
    let mut inside = false;
    let n = poly.len();
    if n < 3 {
        return false;
    }
    let mut j = n - 1;
    for i in 0..n {
        let [xi, yi] = poly[i];
        let [xj, yj] = poly[j];
        if ((yi > p[1]) != (yj > p[1])) && (p[0] < (xj - xi) * (p[1] - yi) / (yj - yi) + xi) {
            inside = !inside;
        }
        j = i;
    }
    inside
}

#[derive(Clone, Copy)]
enum VectorGlyph {
    Menu,
    Console,
    Inventory,
    Torch,
    Use,
    Jump,
    Medkit,
    Bandage,
    Fire,
    FireMode,
    Reload,
    AmmoType,
    Throw,
    GrenadeType,
    Aim,
    ZoomIn,
    ZoomOut,
    SecondAttack,
}

/// The slot buttons' labels: the numbers of the keys `wpn_1` … `wpn_6`.
const SLOT_LABELS: [&str; 6] = ["1", "2", "3", "4", "5", "6"];

/// Rasterizes a vector glyph, drawn in a `24 × 24` box, at `96 × 96` with
/// 4×4 supersampling.
fn rasterize_vector_glyph(glyph: VectorGlyph) -> Rgba {
    const JUMP_POLY: [[f32; 2]; 7] = [
        [12.0, 2.5],
        [20.5, 11.0],
        [15.5, 11.0],
        [15.5, 18.0],
        [8.5, 18.0],
        [8.5, 11.0],
        [3.5, 11.0],
    ];
    const DOOR_AJAR: [[f32; 2]; 4] = [[5.0, 3.0], [13.0, 6.0], [13.0, 23.0], [5.0, 21.0]];
    const PROMPT: [[f32; 2]; 3] = [[4.5, 6.0], [10.5, 12.0], [4.5, 18.0]];
    const RAYS: [[[f32; 2]; 2]; 3] = [
        [[14.0, 8.6], [21.5, 5.4]],
        [[14.0, 12.0], [22.0, 12.0]],
        [[14.0, 15.4], [21.5, 18.6]],
    ];

    let inv_scale = 24.0 / VECTOR_GLYPH_PX as f32;
    supersample_alpha(VECTOR_GLYPH_PX, VECTOR_GLYPH_PX, |px, py| {
        let p = [px * inv_scale, py * inv_scale];
        let hit = match glyph {
            VectorGlyph::Menu => {
                in_rect(p, [7.5, 5.5, 3.0, 13.0]) || in_rect(p, [13.5, 5.5, 3.0, 13.0])
            }
            VectorGlyph::Console => {
                in_polyline_round(p, &PROMPT, 2.4) || in_rect(p, [12.5, 16.9, 8.0, 2.2])
            }
            VectorGlyph::Jump => in_polygon(p, &JUMP_POLY) || in_rect(p, [4.0, 20.4, 16.0, 2.2]),
            VectorGlyph::Use => {
                let d_frame = sd_round_rect(p, [5.0, 3.0, 14.0, 18.0], 0.0);
                ((-1.0..=1.0).contains(&d_frame)) || in_polygon(p, &DOOR_AJAR)
            }
            VectorGlyph::Torch => {
                in_round_rect(p, [2.0, 7.5, 7.5, 9.0, 2.2])
                    || in_round_rect(p, [9.0, 5.5, 2.6, 13.0, 0.8])
                    || RAYS.iter().any(|r| in_polyline_round(p, r, 2.2))
            }
            VectorGlyph::Inventory => {
                let loop_ring = in_round_rect(p, [8.5, 1.5, 7.0, 5.5, 2.0])
                    && !in_round_rect(p, [10.3, 3.2, 3.4, 3.8, 1.0]);
                let bag = in_round_rect(p, [4.5, 5.5, 15.0, 16.5, 3.5])
                    && !in_rect(p, [4.5, 11.0, 15.0, 1.6])
                    && !in_round_rect(p, [8.0, 14.4, 8.0, 5.2, 1.4]);
                let inside = in_round_rect(p, [9.5, 15.9, 5.0, 2.2, 0.6]);
                loop_ring || bag || inside
            }
            // A case with a handle and a cross.
            VectorGlyph::Medkit => {
                let case = (-1.0..=1.0).contains(&sd_round_rect(p, [3.0, 6.0, 18.0, 14.5], 2.5));
                let handle =
                    in_polyline_round(p, &[[9.0, 6.0], [9.0, 3.5], [15.0, 3.5], [15.0, 6.0]], 1.8);
                let cross = in_rect(p, [10.6, 8.9, 2.8, 8.6]) || in_rect(p, [7.7, 11.8, 8.6, 2.8]);
                case || handle || cross
            }
            // A roll with its free end.
            VectorGlyph::Bandage => {
                let d = (p[0] - 9.5).hypot(p[1] - 10.5);
                let ring = (d - 6.0).abs() <= 1.1;
                let core = d <= 2.0;
                let end = in_rect(p, [9.5, 15.4, 11.5, 2.2]);
                ring || core || end
            }
            // A sight: a ring, its four ticks and a centre dot.
            VectorGlyph::Fire => {
                let d = (p[0] - 12.0).hypot(p[1] - 12.0);
                let ring = (d - 6.5).abs() <= 1.1;
                let ticks = in_rect(p, [11.0, 1.5, 2.0, 6.0])
                    || in_rect(p, [11.0, 16.5, 2.0, 6.0])
                    || in_rect(p, [1.5, 11.0, 6.0, 2.0])
                    || in_rect(p, [16.5, 11.0, 6.0, 2.0]);
                ring || ticks || d <= 1.6
            }
            // Three rounds side by side.
            VectorGlyph::FireMode => [4.0, 10.0, 16.0].iter().any(|&x| {
                in_round_rect(p, [x, 9.0, 4.0, 11.0, 0.8])
                    || in_polygon(p, &[[x, 9.0], [x + 2.0, 4.0], [x + 4.0, 9.0]])
            }),
            // A circular arrow: a ring open at the top right, its head
            // pointing up there.
            VectorGlyph::Reload => {
                let (dx, dy) = (p[0] - 12.0, p[1] - 12.0);
                let d = dx.hypot(dy);
                let open = dx > 0.0 && dy < 0.0 && dy.abs() > dx * 0.3;
                let ring = (d - 7.0).abs() <= 1.2 && !open;
                ring || in_polygon(p, &[[14.5, 1.5], [21.0, 5.5], [14.5, 9.5]])
            }
            // A round and a chevron to the next type.
            VectorGlyph::AmmoType => {
                in_round_rect(p, [5.0, 10.0, 5.0, 11.0, 0.8])
                    || in_polygon(p, &[[5.0, 10.0], [7.5, 4.0], [10.0, 10.0]])
                    || in_polygon(
                        p,
                        &[
                            [13.0, 7.0],
                            [15.0, 7.0],
                            [20.0, 13.0],
                            [15.0, 19.0],
                            [13.0, 19.0],
                            [18.0, 13.0],
                        ],
                    )
            }
            // A throw: a ball with an arc rising behind it.
            VectorGlyph::Throw => {
                let ball = (p[0] - 16.5).hypot(p[1] - 8.5) <= 3.6;
                let d = (p[0] - 16.0).hypot(p[1] - 22.0);
                let arc = (d - 11.5).abs() <= 1.1 && p[0] < 13.0 && p[1] < 19.0;
                ball || arc
            }
            // A scope's view: a ring with a cross inside it.
            VectorGlyph::Aim => {
                let d = (p[0] - 12.0).hypot(p[1] - 12.0);
                let ring = (d - 8.5).abs() <= 1.1;
                let cross = d <= 7.4
                    && (in_rect(p, [11.2, 0.0, 1.6, 24.0]) || in_rect(p, [0.0, 11.2, 24.0, 1.6]));
                ring || cross
            }
            // A knife pointing up and right: a blade, a guard and a grip.
            VectorGlyph::SecondAttack => {
                let blade = in_polygon(p, &[[21.0, 3.0], [16.5, 13.0], [11.0, 13.0]]);
                let blade = blade || in_polygon(p, &[[21.0, 3.0], [11.0, 13.0], [11.0, 7.5]]);
                let guard = in_polyline_round(p, &[[8.0, 11.0], [13.0, 16.0]], 2.2);
                let grip = in_polyline_round(p, &[[10.0, 14.0], [4.0, 20.0]], 3.0);
                blade || guard || grip
            }
            // A magnifier with a plus, and with a minus.
            VectorGlyph::ZoomIn | VectorGlyph::ZoomOut => {
                let d = (p[0] - 10.0).hypot(p[1] - 10.0);
                let lens = (d - 6.5).abs() <= 1.1;
                let handle = in_polyline_round(p, &[[15.0, 15.0], [20.5, 20.5]], 2.6);
                let minus = in_rect(p, [6.5, 9.0, 7.0, 2.0]);
                let plus = matches!(glyph, VectorGlyph::ZoomIn) && in_rect(p, [9.0, 6.5, 2.0, 7.0]);
                lens || handle || minus || plus
            }
            // Two chevrons: the next type.
            VectorGlyph::GrenadeType => [5.0, 12.0].iter().any(|&x| {
                in_polygon(
                    p,
                    &[
                        [x, 5.0],
                        [x + 7.0, 12.0],
                        [x, 19.0],
                        [x + 2.5, 19.0],
                        [x + 9.5, 12.0],
                        [x + 2.5, 5.0],
                    ],
                )
            }),
        };
        if hit { 1.0 } else { 0.0 }
    })
}

/// Sprint ahead double chevron (`M7 13l5-5 5 5`,
/// `M7 19l5-5 5 5` in `24 × 24`, stroke width `1.5`, round caps & joins).
fn rasterize_sprint_hint() -> Rgba {
    const TOP: [[f32; 2]; 3] = [[7.0, 13.0], [12.0, 8.0], [17.0, 13.0]];
    const BOT: [[f32; 2]; 3] = [[7.0, 19.0], [12.0, 14.0], [17.0, 19.0]];
    let inv_scale = 24.0 / VECTOR_GLYPH_PX as f32;
    supersample_alpha(VECTOR_GLYPH_PX, VECTOR_GLYPH_PX, |px, py| {
        let p = [px * inv_scale, py * inv_scale];
        if in_polyline_round(p, &TOP, 1.5) || in_polyline_round(p, &BOT, 1.5) {
            1.0
        } else {
            0.0
        }
    })
}

/// Left edge chevron (`M11 42 4 50l7 8` inside
/// `[0..16, 38..62]` of the `100 × 100` button frame, stroke width `2.5`).
fn rasterize_edge_chevron() -> Rgba {
    const CHEVRON: [[f32; 2]; 3] = [[11.0, 4.0], [4.0, 12.0], [11.0, 20.0]];
    let w = 64;
    let h = 96;
    let inv_scale = 16.0 / w as f32;
    supersample_alpha(w, h, |px, py| {
        let p = [px * inv_scale, py * inv_scale];
        if in_polyline_round(p, &CHEVRON, 2.5) {
            1.0
        } else {
            0.0
        }
    })
}

// ---------------------------------------------------------------------------
// Approximate Stand-in Art
// ---------------------------------------------------------------------------

fn approximate_frame() -> Rgba {
    let mut s = 105u32;
    let mut next = || {
        s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (s as f64 / 4_294_967_296.0) as f32
    };
    let mut pixels = Vec::with_capacity(64 * 64 * 4);
    for _ in 0..(64 * 64) {
        let v = (128.0 + (next() - 0.5) * 50.0).round().clamp(0.0, 255.0) as u8;
        let a = (70.0 + next() * 45.0).round().clamp(0.0, 255.0) as u8;
        pixels.extend_from_slice(&[v, v, v, a]);
    }
    Rgba {
        width: 64,
        height: 64,
        pixels,
    }
}

#[derive(Clone, Copy)]
enum FigureKind {
    Crouch,
    Creep,
    Sprint,
}

fn approximate_figure(kind: FigureKind) -> Rgba {
    let scale = 4u32;
    let w = 65 * scale;
    let h = 75 * scale;
    let inv = 1.0 / scale as f32;
    let raw = supersample_alpha(w, h, |px, py| {
        let p = [px * inv, py * inv];
        let hit = match kind {
            FigureKind::Crouch => {
                (p[0] - 40.0).hypot(p[1] - 10.0) <= 7.0
                    || in_polyline_round(p, &[[38.0, 18.0], [34.0, 40.0]], 14.0)
                    || in_polyline_round(p, &[[38.0, 21.0], [62.0, 19.0]], 5.0)
                    || in_polyline_round(p, &[[40.0, 24.0], [52.0, 27.0]], 7.0)
                    || in_polyline_round(p, &[[34.0, 40.0], [46.0, 50.0]], 12.0)
                    || in_polyline_round(p, &[[46.0, 50.0], [44.0, 69.0]], 10.0)
                    || in_polyline_round(p, &[[32.0, 42.0], [24.0, 56.0]], 12.0)
                    || in_polyline_round(p, &[[24.0, 56.0], [28.0, 70.0]], 10.0)
                    || in_polyline_round(p, &[[44.0, 71.0], [51.0, 72.0]], 6.0)
                    || in_polyline_round(p, &[[28.0, 72.0], [20.0, 72.0]], 6.0)
            }
            FigureKind::Creep => {
                (p[0] - 34.0).hypot(p[1] - 28.0) <= 7.0
                    || in_polyline_round(p, &[[32.0, 36.0], [28.0, 54.0]], 14.0)
                    || in_polyline_round(p, &[[34.0, 39.0], [62.0, 37.0]], 5.0)
                    || in_polyline_round(p, &[[36.0, 42.0], [50.0, 44.0]], 7.0)
                    || in_polyline_round(p, &[[28.0, 54.0], [44.0, 56.0]], 12.0)
                    || in_polyline_round(p, &[[44.0, 56.0], [44.0, 71.0]], 10.0)
                    || in_polyline_round(p, &[[28.0, 56.0], [20.0, 70.0]], 12.0)
                    || in_polyline_round(p, &[[20.0, 70.0], [6.0, 72.0]], 9.0)
            }
            FigureKind::Sprint => {
                (p[0] - 38.0).hypot(p[1] - 9.0) <= 7.0
                    || in_polyline_round(p, &[[37.0, 17.0], [32.0, 40.0]], 13.0)
                    || in_polyline_round(p, &[[36.0, 21.0], [46.0, 30.0], [50.0, 22.0]], 7.0)
                    || in_polyline_round(p, &[[35.0, 21.0], [26.0, 31.0]], 7.0)
                    || in_polyline_round(p, &[[32.0, 40.0], [44.0, 52.0], [40.0, 70.0]], 11.0)
                    || in_polyline_round(p, &[[32.0, 40.0], [24.0, 56.0], [12.0, 64.0]], 11.0)
            }
        };
        if hit { 1.0 } else { 0.0 }
    });
    trim_rgba(&raw, TRIM_THRESHOLD)
}

fn rasterize_arc_segments(
    size: u32,
    count: u32,
    gap: f32,
    width: f32,
    rgb: [u8; 3],
    alpha_scale: f32,
    offset: f32,
) -> Rgba {
    let centre = size as f32 * 0.5;
    let r = centre - width * 0.5;
    let hw = width * 0.5;
    let step = TAU / count as f32;
    let arc_span = step - gap;
    let mut img = supersample_alpha(size, size, |px, py| {
        let dx = px - centre;
        let dy = py - centre;
        let dist = dx.hypot(dy);
        if (dist - r).abs() > hw {
            return 0.0;
        }
        let ang = (dy.atan2(dx) - (offset + gap * 0.5)).rem_euclid(TAU);
        let local = ang % step;
        if local <= arc_span { alpha_scale } else { 0.0 }
    });
    for p in img.pixels.as_chunks_mut::<4>().0 {
        p[0] = rgb[0];
        p[1] = rgb[1];
        p[2] = rgb[2];
    }
    img
}

fn approximate_segments() -> Rgba {
    rasterize_arc_segments(
        184,
        12,
        0.16,
        26.0,
        [255, 255, 255],
        0.5,
        -FRAC_PI_2 - PI / 12.0,
    )
}

fn approximate_spot() -> Rgba {
    rasterize_arc_segments(100, 4, 0.34, 16.0, [167, 255, 255], 1.0, 0.0)
}

fn approximate_torch_icon() -> Rgba {
    const HOUSING: [[f32; 2]; 8] = [
        [12.0, 22.0],
        [30.0, 9.0],
        [56.0, 11.0],
        [95.0, 14.0],
        [94.0, 31.0],
        [58.0, 40.0],
        [42.0, 47.0],
        [12.0, 45.0],
    ];
    let scale = 4u32;
    let inv = 1.0 / scale as f32;
    let raw = supersample_alpha(100 * scale, 50 * scale, |px, py| {
        let p = [px * inv, py * inv];
        let mut a = if in_polygon(p, &HOUSING) { 0.4 } else { 0.0 };
        for (cx, cy, r) in [(17.0f32, 36.0f32, 8.0f32), (40.0, 38.0, 9.5)] {
            let d = (p[0] - cx).hypot(p[1] - cy);
            if d <= r {
                a = a + 0.25 * (1.0 - a);
            }
            if (d - r).abs() <= 1.5 {
                a = 1.0;
            }
        }
        a
    });
    trim_rgba(&raw, TRIM_THRESHOLD)
}

fn approximate_pda_icon() -> Rgba {
    let scale = 4u32;
    let inv = 1.0 / scale as f32;
    let raw = supersample_alpha(48 * scale, 24 * scale, |px, py| {
        let p = [px * inv, py * inv];
        let body = in_round_rect(p, [4.0, 2.0, 40.0, 20.0, 4.0])
            && !in_round_rect(p, [10.0, 5.0, 24.0, 14.0, 1.0]);
        let btn = (p[0] - 39.0).hypot(p[1] - 12.0) <= 2.2;
        if body || btn { 1.0 } else { 0.0 }
    });
    trim_rgba(&raw, TRIM_THRESHOLD)
}

// ---------------------------------------------------------------------------
// Crisp Geometric Sans-Serif Vector Labels (600 weight, 14 px)
// ---------------------------------------------------------------------------

fn dist_ellipse_arc(
    p: [f32; 2],
    [cx, cy]: [f32; 2],
    [rx, ry]: [f32; 2],
    a_start: f32,
    a_sweep: f32,
) -> f32 {
    const STEPS: usize = 20;
    let mut best = f32::INFINITY;
    let mut prev = [cx + rx * a_start.cos(), cy + ry * a_start.sin()];
    for i in 1..=STEPS {
        let t = a_start + a_sweep * (i as f32 / STEPS as f32);
        let next = [cx + rx * t.cos(), cy + ry * t.sin()];
        best = best.min(dist_segment(p, prev, next));
        prev = next;
    }
    best
}

fn glyph_advance(ch: char) -> f32 {
    match ch {
        'E' => 7.4,
        'T' => 7.4,
        'P' => 7.6,
        'U' => 8.0,
        'D' => 8.4,
        's' => 6.2,
        'c' => 6.2,
        'a' => 6.8,
        'b' => 7.0,
        'g' => 7.0,
        'n' => 6.8,
        't' => 4.8,
        'e' => 6.6,
        '↑' | '↓' => 9.0,
        '1'..='6' => 7.0,
        _ => 6.0,
    }
}

fn glyph_hit(ch: char, p: [f32; 2]) -> bool {
    const W: f32 = 1.65;
    let hw = W * 0.5;
    let seg = |a: [f32; 2], b: [f32; 2]| dist_segment(p, a, b) <= hw;
    let arc =
        |c: [f32; 2], r: [f32; 2], a0: f32, sweep: f32| dist_ellipse_arc(p, c, r, a0, sweep) <= hw;

    match ch {
        'E' => {
            seg([1.3, 2.2], [1.3, 11.2])
                || seg([1.3, 2.2], [6.1, 2.2])
                || seg([1.3, 6.6], [5.4, 6.6])
                || seg([1.3, 11.2], [6.2, 11.2])
        }
        'T' => seg([0.7, 2.2], [6.7, 2.2]) || seg([3.7, 2.2], [3.7, 11.2]),
        'P' => {
            seg([1.3, 2.2], [1.3, 11.2])
                || seg([1.3, 2.2], [4.1, 2.2])
                || seg([1.3, 6.8], [4.1, 6.8])
                || arc([4.1, 4.5], [2.3, 2.3], -FRAC_PI_2, PI)
        }
        'U' => {
            seg([1.3, 2.2], [1.3, 8.3])
                || seg([6.7, 2.2], [6.7, 8.3])
                || arc([4.0, 8.3], [2.7, 2.9], 0.0, PI)
        }
        'D' => {
            seg([1.3, 2.2], [1.3, 11.2])
                || seg([1.3, 2.2], [3.6, 2.2])
                || seg([1.3, 11.2], [3.6, 11.2])
                || arc([3.6, 6.7], [3.5, 4.5], -FRAC_PI_2, PI)
        }
        's' => {
            arc([3.1, 6.3], [2.0, 1.5], PI * 0.85, PI * 1.25)
                || seg([2.2, 7.6], [4.0, 8.3])
                || arc([3.1, 9.7], [2.1, 1.5], -PI * 0.15, PI * 1.25)
        }
        'c' => arc([3.5, 8.0], [2.3, 3.2], 0.65, TAU - 1.3),
        'a' => {
            arc([3.3, 6.3], [2.1, 1.5], PI * 1.05, PI * 0.95)
                || seg([5.4, 6.3], [5.4, 11.2])
                || arc([3.3, 9.6], [2.1, 1.6], 0.0, TAU)
        }
        'b' => seg([1.3, 1.8], [1.3, 11.2]) || arc([3.6, 8.0], [2.3, 3.2], 0.0, TAU),
        'g' => {
            arc([3.4, 7.9], [2.2, 3.1], 0.0, TAU)
                || seg([5.6, 4.8], [5.6, 11.3])
                || arc([3.4, 11.3], [2.2, 1.9], 0.0, PI * 0.9)
        }
        'n' => {
            seg([1.3, 4.8], [1.3, 11.2])
                || arc([3.5, 7.0], [2.2, 2.2], PI, PI)
                || seg([5.7, 7.0], [5.7, 11.2])
        }
        't' => {
            seg([2.4, 2.8], [2.4, 9.9])
                || seg([0.8, 4.8], [4.2, 4.8])
                || arc([3.5, 9.9], [1.1, 1.3], PI * 0.5, PI * 0.5)
        }
        'e' => arc([3.4, 8.0], [2.3, 3.2], 0.45, TAU - 0.45) || seg([1.2, 7.9], [5.7, 7.9]),
        '↑' => {
            seg([4.5, 2.2], [4.5, 11.6])
                || in_polyline_round(p, &[[1.6, 5.4], [4.5, 2.2], [7.4, 5.4]], W)
        }
        '↓' => {
            seg([4.5, 1.8], [4.5, 11.2])
                || in_polyline_round(p, &[[1.6, 8.0], [4.5, 11.2], [7.4, 8.0]], W)
        }
        '1' => seg([1.6, 3.8], [4.0, 2.2]) || seg([4.0, 2.2], [4.0, 11.2]),
        '2' => {
            arc([3.6, 4.6], [2.4, 2.4], PI, PI * 1.25)
                || seg([5.3, 6.3], [1.2, 11.2])
                || seg([1.2, 11.2], [6.2, 11.2])
        }
        '3' => {
            arc([3.4, 4.5], [2.3, 2.3], PI, PI * 1.5)
                || arc([3.4, 8.7], [2.5, 2.5], -FRAC_PI_2, PI * 1.5)
        }
        '4' => {
            seg([4.8, 2.2], [1.0, 8.4])
                || seg([1.0, 8.4], [6.4, 8.4])
                || seg([4.8, 2.2], [4.8, 11.2])
        }
        '5' => {
            seg([5.8, 2.2], [1.9, 2.2])
                || seg([1.9, 2.2], [1.5, 6.3])
                || arc([3.5, 8.3], [2.5, 2.9], PI * 1.25, PI * 1.5)
        }
        '6' => seg([5.2, 2.2], [1.5, 7.6]) || arc([3.6, 8.6], [2.3, 2.6], 0.0, TAU),
        _ => false,
    }
}

fn rasterize_strip_label(label: &str) -> Rgba {
    const TRACKING: f32 = 0.35;
    let chars: Vec<char> = label.chars().collect();
    let mut offsets = Vec::with_capacity(chars.len());
    let mut x = 0.8f32;
    for (i, &ch) in chars.iter().enumerate() {
        offsets.push((ch, x));
        x += glyph_advance(ch);
        if i + 1 < chars.len() {
            x += TRACKING;
        }
    }
    let total_w_css = (x + 0.8).ceil();
    let w_px = (total_w_css * LABEL_SCALE).round() as u32;
    let h_px = (LABEL_EM_CSS * LABEL_SCALE).round() as u32;
    let inv = 1.0 / LABEL_SCALE;

    supersample_alpha(w_px.max(1), h_px.max(1), |px, py| {
        let cx = px * inv;
        let cy = py * inv;
        let hit = offsets
            .iter()
            .any(|&(ch, ox)| cx >= ox - 1.2 && cx <= ox + 9.5 && glyph_hit(ch, [cx - ox, cy]));
        if hit { 1.0 } else { 0.0 }
    })
}

// ---------------------------------------------------------------------------
// Converting `TouchOverlayDraw` -> `Vec<OverlayPrimitive>`
// ---------------------------------------------------------------------------

fn aspect_fit_rect(centre: [f32; 2], [box_w, box_h]: [f32; 2], src: [f32; 4]) -> [f32; 4] {
    let sw = src[2].max(1.0);
    let sh = src[3].max(1.0);
    let scale = (box_w / sw).min(box_h / sh).max(0.0);
    let w = sw * scale;
    let h = sh * scale;
    [centre[0] - w * 0.5, centre[1] - h * 0.5, w, h]
}

fn rotated_square_corners(centre: [f32; 2], size: f32, angle_rad: f32) -> [[f32; 2]; 4] {
    let h = size * 0.5;
    let (sin_a, cos_a) = angle_rad.sin_cos();
    let rot = |[dx, dy]: [f32; 2]| {
        [
            centre[0] + dx * cos_a - dy * sin_a,
            centre[1] + dx * sin_a + dy * cos_a,
        ]
    };
    [rot([-h, -h]), rot([h, -h]), rot([h, h]), rot([-h, h])]
}

fn axis_aligned_corners(centre: [f32; 2], size: f32) -> [[f32; 2]; 4] {
    let h = size * 0.5;
    let [cx, cy] = centre;
    [
        [cx - h, cy - h],
        [cx + h, cy - h],
        [cx + h, cy + h],
        [cx - h, cy + h],
    ]
}

fn button_rim_rgba(rim: ButtonRim, palette: &TouchPalette, grey_alpha: f32) -> [f32; 4] {
    match rim {
        ButtonRim::Grey => rgba_f32(palette.grey, grey_alpha),
        ButtonRim::TealHi => rgba_f32(palette.teal_hi, 1.0),
        ButtonRim::White => [1.0, 1.0, 1.0, 1.0],
    }
}

pub(crate) fn emit_primitives(
    out: &mut Vec<OverlayPrimitive>,
    palette: &TouchPalette,
    rects: &AtlasRects,
    draw: &TouchOverlayDraw,
) {
    let k = draw.dpr.max(0.0);
    if k <= 0.0 {
        return;
    }

    if let Some(stick) = &draw.stick {
        emit_stick(out, palette, rects, stick, k);
    }

    for button in &draw.buttons {
        emit_button(out, palette, rects, button, k);
    }

    if let Some(strip) = &draw.console_strip {
        emit_console_strip(out, rects, strip, k);
    }
}

fn emit_stick(
    out: &mut Vec<OverlayPrimitive>,
    palette: &TouchPalette,
    rects: &AtlasRects,
    stick: &StickDraw,
    k: f32,
) {
    let centre = [stick.centre[0] * k, stick.centre[1] * k];
    let base_rim_color = match stick.base_rim {
        StickBaseRim::Grey => rgba_f32(palette.grey, 0.7),
        StickBaseRim::TealHi => rgba_f32(palette.teal_hi, 1.0),
        StickBaseRim::Hidden => [0.0; 4],
    };

    // 1. Stick base disc + rim (`paintDisc(..., 2 * RADIUS, { backing: 0.3, opacity: 0.75 })`).
    out.push(OverlayPrimitive::Disc(OverlayDisc {
        centre,
        radius: stick.radius * k,
        backing: [10.0 / 255.0, 12.0 / 255.0, 16.0 / 255.0, 0.3],
        frame_texel_px: BUTTON_TEXEL_CSS * k,
        frame_opacity: 0.75,
        disc_alpha: if stick.held { 0.75 } else { 1.0 },
        active_fill: [0.0; 4],
        rim_width: RIM_WIDTH_CSS * k,
        rim_color: base_rim_color,
        opacity: stick.opacity,
    }));

    // 2. Segmented sprint ring (`ui_hud_grenadetarget_d`, `opacity: 0.8`).
    if stick.segments_shown {
        out.push(OverlayPrimitive::Sprite(OverlaySprite {
            corners: axis_aligned_corners(centre, stick.segments_size * k),
            source: rects.segments,
            color: rgba_f32(palette.teal, 0.8),
            opacity: stick.opacity,
        }));
    }

    // 3. Sprint-lock target (`touch-lock`: 44 px box, 3 px padding -> 38 px inner circle,
    //    `spot`, and scanlined `sprint` figure).
    if let Some(lock) = &stick.sprint_lock {
        emit_lock_target(out, palette, rects, lock, stick.opacity, k);
    }

    // 4. Stick knob (`paintDisc(..., KNOB, { texel: 0.6, backing: 0.55, opacity: 1 })`).
    let knob_centre = [
        (stick.centre[0] + stick.knob_offset[0]) * k,
        (stick.centre[1] + stick.knob_offset[1]) * k,
    ];
    out.push(OverlayPrimitive::Disc(OverlayDisc {
        centre: knob_centre,
        radius: stick.knob_size * 0.5 * k,
        backing: [10.0 / 255.0, 12.0 / 255.0, 16.0 / 255.0, 0.55],
        frame_texel_px: KNOB_TEXEL_CSS * k,
        frame_opacity: 1.0,
        disc_alpha: stick.knob_disc_opacity,
        active_fill: [0.0; 4],
        rim_width: RIM_WIDTH_CSS * k,
        rim_color: button_rim_rgba(stick.knob_rim, palette, 0.85),
        opacity: stick.opacity,
    }));

    // 5. Sprint-ahead double chevron (`touch-sprint-hint`).
    if let Some(lock) = &stick.sprint_lock {
        let hint_centre = [lock.hint_centre[0] * k, lock.hint_centre[1] * k];
        let hint_color = if lock.hint_lit {
            rgba_f32(palette.teal_hi, 1.0)
        } else {
            rgba_f32(palette.grey, 0.6)
        };
        out.push(OverlayPrimitive::Sprite(OverlaySprite {
            corners: rotated_square_corners(hint_centre, lock.hint_size * k, lock.hint_angle_rad),
            source: rects.sprint_hint,
            color: hint_color,
            opacity: stick.opacity,
        }));
    }
}

fn emit_lock_target(
    out: &mut Vec<OverlayPrimitive>,
    palette: &TouchPalette,
    rects: &AtlasRects,
    lock: &SprintLockDraw,
    stick_opacity: f32,
    k: f32,
) {
    let centre = [lock.target_centre[0] * k, lock.target_centre[1] * k];
    let ts = lock.target_scale;
    let opacity = lock.target_opacity * stick_opacity;
    let inner_radius = (lock.target_size * 0.5 - 3.0).max(0.0) * ts * k;
    let backing = if lock.target_lit {
        rgba_f32(palette.teal, 0.45)
    } else {
        [10.0 / 255.0, 12.0 / 255.0, 16.0 / 255.0, 0.3]
    };

    out.push(OverlayPrimitive::Disc(OverlayDisc {
        centre,
        radius: inner_radius,
        backing,
        frame_texel_px: 0.0,
        frame_opacity: 0.0,
        disc_alpha: 1.0,
        active_fill: [0.0; 4],
        rim_width: 0.0,
        rim_color: [0.0; 4],
        opacity,
    }));

    out.push(OverlayPrimitive::Sprite(OverlaySprite {
        corners: axis_aligned_corners(centre, lock.target_size * ts * k),
        source: rects.spot,
        color: [1.0, 1.0, 1.0, 1.0],
        opacity,
    }));

    let fig_box = lock.target_size * 0.55 * ts * k;
    let fig_color = if lock.target_lit {
        rgba_f32(palette.pale, 1.0)
    } else {
        rgba_f32(palette.teal, 1.0)
    };
    out.push(OverlayPrimitive::ScanlinedGlyph(OverlayGlyph {
        rect: aspect_fit_rect(centre, [fig_box, fig_box], rects.sprint),
        source: rects.sprint,
        color: fig_color,
        opacity,
    }));
}

fn emit_button(
    out: &mut Vec<OverlayPrimitive>,
    palette: &TouchPalette,
    rects: &AtlasRects,
    button: &ButtonDraw,
    k: f32,
) {
    let centre = [button.centre[0] * k, button.centre[1] * k];
    let s = button.scale;
    let radius = button.radius * s * k;
    let active_fill = if button.active {
        rgba_f32(palette.teal, 0.16)
    } else {
        [0.0; 4]
    };

    out.push(OverlayPrimitive::Disc(OverlayDisc {
        centre,
        radius,
        backing: [10.0 / 255.0, 12.0 / 255.0, 16.0 / 255.0, 0.4],
        frame_texel_px: BUTTON_TEXEL_CSS * s * k,
        frame_opacity: 0.85,
        disc_alpha: 1.0,
        active_fill,
        rim_width: RIM_WIDTH_CSS * s * k,
        rim_color: button_rim_rgba(button.rim, palette, 0.7),
        opacity: button.opacity,
    }));

    let src = rects.glyph(button.glyph);
    let glyph_box = [button.glyph_size[0] * s * k, button.glyph_size[1] * s * k];
    let glyph_rgb = match button.glyph_color {
        GlyphColor::Grey => palette.grey,
        GlyphColor::Teal => palette.teal,
        GlyphColor::TealHi => palette.teal_hi,
    };
    out.push(OverlayPrimitive::ScanlinedGlyph(OverlayGlyph {
        rect: aspect_fit_rect(centre, glyph_box, src),
        source: src,
        color: rgba_f32(glyph_rgb, 1.0),
        opacity: button.opacity,
    }));

    if !button.chevrons.is_empty() {
        let bx = centre[0] - radius;
        let by = centre[1] - radius;
        let u = (2.0 * radius) / 100.0;
        let chevron_color = rgba_f32(palette.grey, 0.6);
        for &side in button.chevrons {
            let corners = match side {
                EdgeChevron::Left => [
                    [bx, by + 38.0 * u],
                    [bx + 16.0 * u, by + 38.0 * u],
                    [bx + 16.0 * u, by + 62.0 * u],
                    [bx, by + 62.0 * u],
                ],
                EdgeChevron::Right => [
                    [bx + 100.0 * u, by + 62.0 * u],
                    [bx + 84.0 * u, by + 62.0 * u],
                    [bx + 84.0 * u, by + 38.0 * u],
                    [bx + 100.0 * u, by + 38.0 * u],
                ],
                EdgeChevron::Down => [
                    [bx + 38.0 * u, by + 100.0 * u],
                    [bx + 38.0 * u, by + 84.0 * u],
                    [bx + 62.0 * u, by + 84.0 * u],
                    [bx + 62.0 * u, by + 100.0 * u],
                ],
            };
            out.push(OverlayPrimitive::Sprite(OverlaySprite {
                corners,
                source: rects.edge_chevron,
                color: chevron_color,
                opacity: button.opacity,
            }));
        }
    }
}

fn emit_console_strip(
    out: &mut Vec<OverlayPrimitive>,
    rects: &AtlasRects,
    strip: &ConsoleStripDraw,
    k: f32,
) {
    out.push(OverlayPrimitive::RoundedBox(OverlayRoundedBox {
        rect: strip.bar_rect.map(|v| v * k),
        corner_radius: 0.0,
        border_width: 0.0,
        fill_color: [16.0 / 255.0, 18.0 / 255.0, 22.0 / 255.0, 0.92],
        border_color: [0.0; 4],
        opacity: 1.0,
    }));

    for (i, key) in strip.keys.iter().enumerate() {
        let cap = key.cap_rect.map(|v| v * k);
        let (fill_color, border_color, text_color) = if key.down {
            (
                [36.0 / 255.0, 178.0 / 255.0, 162.0 / 255.0, 0.3],
                [1.0, 1.0, 1.0, 1.0],
                [1.0, 1.0, 1.0, 1.0],
            )
        } else {
            (
                [40.0 / 255.0, 44.0 / 255.0, 50.0 / 255.0, 0.95],
                [178.0 / 255.0, 178.0 / 255.0, 178.0 / 255.0, 0.7],
                [178.0 / 255.0, 178.0 / 255.0, 178.0 / 255.0, 1.0],
            )
        };
        out.push(OverlayPrimitive::RoundedBox(OverlayRoundedBox {
            rect: cap,
            corner_radius: 7.0 * k,
            border_width: RIM_WIDTH_CSS * k,
            fill_color,
            border_color,
            opacity: 1.0,
        }));

        let src = rects.strip_labels[i];
        let nat_w = (src[2] / LABEL_SCALE) * k;
        let nat_h = (src[3] / LABEL_SCALE) * k;
        let avail_w = match strip.orientation {
            StripOrientation::Upright => (cap[2] - 8.0 * k).max(4.0 * k),
            StripOrientation::TurnedCounterClockwise => (cap[3] - 8.0 * k).max(4.0 * k),
        };
        let fit = (avail_w / nat_w.max(1.0)).min(1.0);
        let lw = nat_w * fit;
        let lh = nat_h * fit;
        let kcx = cap[0] + cap[2] * 0.5;
        let kcy = cap[1] + cap[3] * 0.5;
        let corners = match strip.orientation {
            StripOrientation::Upright => [
                [kcx - lw * 0.5, kcy - lh * 0.5],
                [kcx + lw * 0.5, kcy - lh * 0.5],
                [kcx + lw * 0.5, kcy + lh * 0.5],
                [kcx - lw * 0.5, kcy + lh * 0.5],
            ],
            StripOrientation::TurnedCounterClockwise => [
                [kcx - lh * 0.5, kcy + lw * 0.5],
                [kcx - lh * 0.5, kcy - lw * 0.5],
                [kcx + lh * 0.5, kcy - lw * 0.5],
                [kcx + lh * 0.5, kcy + lw * 0.5],
            ],
        };
        out.push(OverlayPrimitive::Sprite(OverlaySprite {
            corners,
            source: src,
            color: text_color,
            opacity: 1.0,
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::touch_controls::{EngineControlState, SafeInsets, TouchControls, ViewportLayout};

    fn non_transparent_texels(img: &Rgba, rect: [f32; 4]) -> usize {
        let [x0, y0, w, h] = rect.map(|v| v as u32);
        let mut count = 0;
        for y in y0..y0 + h {
            for x in x0..x0 + w {
                if img.pixels[((y * img.width + x) * 4 + 3) as usize] > 32 {
                    count += 1;
                }
            }
        }
        count
    }

    #[test]
    fn approximate_atlas_has_non_empty_glyphs_labels_and_clean_gutters() {
        let built = build_approximate_art_cpu();
        assert!(!built.game);
        assert!(built.missing.is_empty());
        assert_eq!(built.palette.teal, APPROXIMATE_TEAL);
        assert_eq!(built.palette.grey, APPROXIMATE_GREY);
        assert_eq!(built.palette.teal_hi, [113, 205, 195]);

        let all_rects = [
            built.rects.crouch,
            built.rects.creep,
            built.rects.sprint,
            built.rects.segments,
            built.rects.spot,
            built.rects.torch_icon,
            built.rects.pda,
            built.rects.menu,
            built.rects.console,
            built.rects.inventory,
            built.rects.torch_beam,
            built.rects.use_door,
            built.rects.jump,
            built.rects.sprint_hint,
            built.rects.edge_chevron,
            built.rects.medkit,
            built.rects.bandage,
        ];
        for (i, &r) in all_rects
            .iter()
            .chain(built.rects.strip_labels.iter())
            .chain(built.rects.slot_labels.iter())
            .enumerate()
        {
            assert!(
                non_transparent_texels(&built.atlas, r) > 20,
                "atlas entry {i} ({r:?}) is empty"
            );
            // Verify 2 px transparent gutter around every entry.
            let [rx, ry, rw, rh] = r.map(|v| v as u32);
            for x in rx.saturating_sub(2)..=(rx + rw + 1) {
                for y in [ry.saturating_sub(2), ry + rh + 1] {
                    assert_eq!(
                        built.atlas.pixels[((y * built.atlas.width + x) * 4 + 3) as usize],
                        0,
                        "gutter alpha leak at ({x}, {y}) around {r:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn emits_primitives_for_level_and_rotated_console_strip() {
        let built = build_approximate_art_cpu();
        let mut tc = TouchControls::new(true);
        tc.set_layout(ViewportLayout {
            width: 956.0,
            height: 440.0,
            dpr: 2.0,
            turned: false,
            physical_insets: SafeInsets {
                top: 0.0,
                right: 59.0,
                bottom: 21.0,
                left: 59.0,
            },
            visual_viewport: None,
        });
        tc.sync_state(
            EngineControlState {
                capture: true,
                level: true,
                crouch: true,
                torch: Some(true),
                night_vision: Some(true),
                usable: true,
                ..Default::default()
            },
            0.0,
        );
        tc.show_stick([150.0, 320.0], None);
        tc.set_preview_button_down(Some(crate::touch_controls::ButtonId::Crouch));

        let draw = tc.draw(0.0);
        let mut prims = Vec::new();
        emit_primitives(&mut prims, &built.palette, &built.rects, &draw);
        let discs = prims
            .iter()
            .filter(|p| matches!(p, OverlayPrimitive::Disc(_)))
            .count();
        let glyphs = prims
            .iter()
            .filter(|p| matches!(p, OverlayPrimitive::ScanlinedGlyph(_)))
            .count();
        let sprites = prims
            .iter()
            .filter(|p| matches!(p, OverlayPrimitive::Sprite(_)))
            .count();
        // 9 level buttons + stick base + lock inner + knob = 12 discs;
        // 9 button glyphs + sprint figure = 10 scanlined glyphs;
        // segments + spot + sprint hint + 3 crouch chevrons = 6 sprites.
        assert_eq!(discs, 12);
        assert_eq!(glyphs, 10);
        assert_eq!(sprites, 6);

        // Portrait console strip (`turned = true`).
        tc.set_layout(ViewportLayout {
            width: 852.0,
            height: 393.0,
            dpr: 2.0,
            turned: true,
            physical_insets: SafeInsets::default(),
            visual_viewport: Some(crate::touch_controls::VisualViewport {
                offset_left: 0.0,
                offset_top: 0.0,
                width: 393.0,
                height: 550.0,
            }),
        });
        tc.sync_state(
            EngineControlState {
                capture: true,
                console_open: true,
                console_focused: true,
                ..Default::default()
            },
            0.0,
        );
        let strip_draw = tc.draw(0.0);
        assert_eq!(strip_draw.console_lift, 0.0);
        prims.clear();
        emit_primitives(&mut prims, &built.palette, &built.rects, &strip_draw);
        let boxes = prims
            .iter()
            .filter(|p| matches!(p, OverlayPrimitive::RoundedBox(_)))
            .count();
        assert_eq!(boxes, 8);
    }
}
