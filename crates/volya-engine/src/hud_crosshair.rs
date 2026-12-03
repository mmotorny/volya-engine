// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The HUD's crosshair (docs/behavior/hud-crosshair.md, cited by section):
//! the cross of four lines and a dot, whose radius follows the weapon's
//! spread, or the aim-point picture `ui\cursor`; which item in the hands
//! shows which (2), the colour from the character under the crosshair (4),
//! the cross's geometry and radius (5) and the picture's place and size
//! (6), and when it is drawn (3) as far as the level and the switches the
//! app passes tell.

use std::io;

use crate::core::camera::{Mat4, Vec3};
use crate::core::config::Config;
use crate::core::weapons::WeaponKind;
use crate::core::weapons::dispersion;
use crate::draw::Ctx;
use crate::level::LevelScreen;
use crate::scene::{Scene, Sprite, TextureId};
use volya_engine_formats::ltx::value;
use volya_engine_formats::ui::Color;
use volya_engine_formats::ui::picture::Quad;

/// The cross's sprites' layer.
pub const CROSS_LAYER: &str = "hud crosshair";
/// The aim-point picture's sprite's layer.
pub const AIM_POINT_LAYER: &str = "hud aim point";
/// The aim-point picture's texture (1.3).
pub const AIM_POINT_TEXTURE: &str = "ui\\cursor";

/// The colours of section 4.
pub const WHITE: Color = Color::rgba(255, 255, 255, 255);
pub const PALE_YELLOW: Color = Color::rgba(255, 255, 128, 255);
pub const RED: Color = Color::rgba(255, 0, 0, 255);
pub const GREEN: Color = Color::rgba(0, 255, 0, 255);

/// The attitude that gives pale yellow whatever the thresholds (4).
const NEUTRAL_ATTITUDE: i32 = -2_147_483_647;

/// The longest frame the radius step counts, s (5.3).
const LONGEST_STEP: f32 = 0.033;

/// The smallest difference the radius step closes (5.3).
const SETTLED: f32 = 0.00001;

/// `[hud_cursor]` of `system.ltx` (1.1), widths as fractions of *W*.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CursorSettings {
    pub cross_length: f32,
    pub min_radius: f32,
    pub max_radius: f32,
    /// Fractions of *W* per second.
    pub radius_lerp_speed: f32,
}

impl CursorSettings {
    /// 1.1: the four floats, read with no defaults. What the original does
    /// without one is unestablished: an error here (TODO(#1923)).
    pub fn read(system: &Config) -> io::Result<Self> {
        let float = |key: &str| {
            let text = system.get("hud_cursor", key).flatten().ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("unestablished: [hud_cursor] {key} is missing"),
                )
            })?;
            Ok::<_, io::Error>(value::float(text))
        };
        Ok(Self {
            cross_length: float("cross_length")?,
            min_radius: float("min_radius")?,
            max_radius: float("max_radius")?,
            radius_lerp_speed: float("radius_lerp_speed")?,
        })
    }
}

/// The picture the crosshair shows (2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picture {
    Cross,
    AimPoint,
}

/// 2: the cross for a weapon in the hands other than the binoculars (the
/// knife included); the aim-point picture for the binoculars, for no item
/// and for an item that is not a weapon (`None`).
pub fn picture(in_hands: Option<WeaponKind>) -> Picture {
    match in_hands {
        Some(kind) if kind != WeaponKind::Binoculars => Picture::Cross,
        _ => Picture::AimPoint,
    }
}

/// `[game_relations]`'s attitude thresholds (4).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Thresholds {
    /// `attitude_neutal_threshold`.
    pub neutral: f64,
    /// `attitude_friend_threshold`.
    pub friend: f64,
}

impl Thresholds {
    /// Read from `system` (on first use, 4). Without one: an error
    /// (unestablished).
    pub fn read(system: &Config) -> io::Result<Self> {
        let number = |key: &str| {
            let text = system.get("game_relations", key).flatten().ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("unestablished: [game_relations] {key} is missing"),
                )
            })?;
            Ok::<_, io::Error>(value::double(text))
        };
        Ok(Self {
            neutral: number("attitude_neutal_threshold")?,
            friend: number("attitude_friend_threshold")?,
        })
    }
}

/// 4: the colour for the attitude of the picked character towards the
/// player, `None` when the conditions for a coloured crosshair don't hold
/// (white).
pub fn colour(attitude: Option<i32>, t: Thresholds) -> Color {
    match attitude {
        None => WHITE,
        Some(NEUTRAL_ATTITUDE) => PALE_YELLOW,
        Some(a) if f64::from(a) < t.neutral => RED,
        Some(a) if f64::from(a) < t.friend => PALE_YELLOW,
        Some(_) => GREEN,
    }
}

/// The cross (5): its target radius (2, 5.2) and current radius (5.3),
/// pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cross {
    settings: CursorSettings,
    target: f32,
    current: f32,
}

impl Cross {
    /// Made with the HUD (5.3): the current radius 0. The target radius
    /// before the player's first update is unestablished (2; believed
    /// never drawn): 0 here.
    pub fn new(settings: CursorSettings) -> Self {
        Self {
            settings,
            target: 0.0,
            current: 0.0,
        }
    }

    /// The target radius handed over by the player's update (2), pixels.
    pub fn set_target(&mut self, radius: f32) {
        self.target = radius;
    }

    pub fn target(&self) -> f32 {
        self.target
    }

    pub fn current(&self) -> f32 {
        self.current
    }

    /// One drawing of the cross on a `width` × `height` frame in `color`
    /// (5.1, 5.2): the target radius limited and stored, then the five
    /// lines added to `scene`. The radius step after it is
    /// [`Cross::step`].
    pub fn draw(&mut self, scene: &mut Scene, width: u32, height: u32, color: Color) {
        let s = self.settings;
        let w = width as f32;
        // 5.2: the lower limit first, then the upper.
        let (low, high) = (s.min_radius * w, s.max_radius * w);
        if self.target < low {
            self.target = low;
        }
        if self.target > high {
            self.target = high;
        }
        for (from, to) in self.lines(width, height) {
            if let Some(quad) = line_pixels(from, to, color) {
                scene
                    .sprites
                    .push(Sprite::picture(CROSS_LAYER, TextureId::White, &quad));
            }
        }
    }

    /// 5.1: the five lines' ends (down, up, right, left, centre) on a
    /// `width` × `height` frame, with the current radius.
    pub fn lines(&self, width: u32, height: u32) -> [([f32; 2], [f32; 2]); 5] {
        let s = self.settings;
        let (w, h) = (width as f32, height as f32);
        let (cx, cy) = (w * 0.5, h * 0.5);
        let l = s.cross_length * w;
        let r = self.current + s.min_radius * w;
        [
            ([cx + 1.0, cy + r], [cx + 1.0, cy + r + l]),
            ([cx + 1.0, cy - r], [cx + 1.0, cy - r - l]),
            ([cx + r + 1.0, cy], [cx + r + l + 1.0, cy]),
            ([cx - r, cy], [cx - r - l, cy]),
            ([cx, cy], [cx + 1.0, cy]),
        ]
    }

    /// 5.3: after a drawing of the cross on a frame `width` pixels wide,
    /// the current radius moves toward the target by at most
    /// `radius_lerp_speed` × *W* per second of the display frame time
    /// `dt_f`, frames longer than 0.033 s counted as 0.033 s, never past
    /// the target.
    pub fn step(&mut self, width: u32, dt_f: f32) {
        let d = (self.target - self.current).abs();
        if d < SETTLED {
            return;
        }
        let speed = self.settings.radius_lerp_speed * width as f32;
        let s = (dt_f * speed)
            .clamp(0.0, LONGEST_STEP * speed)
            .clamp(0.0, d);
        if self.current > self.target {
            self.current -= s;
        } else {
            self.current += s;
        }
    }
}

/// The crosshair's state in the HUD: made with it, so on its first
/// drawing after the HUD loads (1.1, 5.3).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HudCrosshair {
    pub cross: Cross,
    /// Read on first use (4).
    thresholds: Option<Thresholds>,
}

/// What section 3 takes from outside the level for a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Switches {
    /// The HUD is loaded with its game interface (3 item 1).
    pub game_interface: bool,
    /// The console's `hud_crosshair` (3 item 2).
    pub hud_crosshair: bool,
    /// The crosshair switch (3 item 3).
    pub crosshair: bool,
    /// The console's `hud_info` (4).
    pub hud_info: bool,
}

impl HudCrosshair {
    /// Made with the HUD from `system`'s `[hud_cursor]` (1.1).
    pub fn new(system: &Config) -> io::Result<Self> {
        Ok(Self {
            cross: Cross::new(CursorSettings::read(system)?),
            thresholds: None,
        })
    }

    /// One frame's drawing of the crosshair over `level` into `scene` at
    /// `ctx`'s resolution (3, 4, 5, 6): nothing unless section 3's
    /// conditions hold; else the colour, then the picture section 2
    /// chooses, the cross's radius stepping after it. `goodwill(of,
    /// towards)` is the attitude of one character towards another
    /// (script API Q 4.4), none without the game's scripts to ask: white,
    /// as with no character picked.
    pub fn frame(
        &mut self,
        ctx: &mut Ctx,
        scene: &mut Scene,
        level: &LevelScreen,
        switches: Switches,
        goodwill: impl FnOnce(u16, u16) -> io::Result<Option<i32>>,
    ) -> io::Result<()> {
        // 3 item 5: a current entity, the player (single play).
        let Some(character) = level.character() else {
            return Ok(());
        };
        let weapon = character.inventory.weapon_in_hands();
        // 3 item 4: the not-zoomed condition (the player's update clears
        // it for a zoomed weapon in the active slot).
        let zoomed = weapon.is_some_and(|w| w.zoomed);
        if !(switches.game_interface && switches.hud_crosshair && switches.crosshair) || zoomed {
            return Ok(());
        }
        // 4: single play, the player an inventory owner.
        let attitude = match level.crosshair_character().filter(|_| switches.hud_info) {
            Some(id) => goodwill(id, character.owner.id)?,
            None => None,
        };
        let color = match attitude {
            None => WHITE,
            Some(_) => {
                let t = match self.thresholds {
                    Some(t) => t,
                    None => *self.thresholds.insert(Thresholds::read(&ctx.data.system)?),
                };
                colour(attitude, t)
            }
        };
        // 5.1, 6: the frame's size; that the render target's equals the
        // screen's is believed (8).
        let (w, h) = (ctx.resolution.width, ctx.resolution.height);
        let (view, projection) = level.view_projection(w, h);
        match picture(weapon.map(|w| w.kind)) {
            Picture::Cross => {
                // 2, weapon-dispersion.md 3: the target radius from the
                // player's update's value.
                let x = level.crosshair_dispersion();
                let target = dispersion::crosshair_radius(x, &projection, w as f32);
                self.cross.set_target(target);
                self.cross.draw(scene, w, h, color);
                self.cross.step(w, level.display_frame_time());
            }
            Picture::AimPoint => {
                // The pick before the player's first update: believed
                // never drawn (8); nothing here.
                let Some(ray) = level.crosshair_pick() else {
                    return Ok(());
                };
                let vp = crate::render::world::multiply(&view, &projection);
                let quad = aim_point(ray.eye, ray.direction, ray.pick.distance, &vp, w, h, color);
                let tree = ctx.tree;
                let path =
                    crate::core::ui::still_image(tree, &ctx.data.aliases, AIM_POINT_TEXTURE)?;
                let texture = TextureId::Image { path };
                (scene.sprites).push(Sprite::picture(AIM_POINT_LAYER, texture, &quad));
            }
        }
        Ok(())
    }
}

/// The pixels a line from `from` to `to` lights (5.1, which leaves
/// Direct3D 9's line rasterisation to it), as one quad of `color`, in the
/// scene's pixel convention (centres at whole numbers): Direct3D 9 draws
/// lines as GDI does (documented, "Rasterization Rules (Direct3D 9)"),
/// taken here as the diamond-exit rule, which for whole-pixel ends lights
/// the first pixel and not the last as GDI does: along the line, a pixel is
/// lit when the line leaves its diamond, the point half a pixel past its
/// centre in the line's direction. The cross's lines run along a row or a
/// column only; across, the pixel whose centre is nearest, a tie going to
/// the larger coordinate (our choice). TODO(#1923): the pixels the
/// original lights. `None` when no pixel is lit or the line is neither.
fn line_pixels(from: [f32; 2], to: [f32; 2], color: Color) -> Option<Quad> {
    let across = |c: f32| (c + 0.5).floor();
    let (min, max) = if from[1] == to[1] {
        let (a, b) = lit(from[0], to[0])?;
        let y = across(from[1]);
        ((a, y), (b, y))
    } else if from[0] == to[0] {
        let (a, b) = lit(from[1], to[1])?;
        let x = across(from[0]);
        ((x, a), (x, b))
    } else {
        return None;
    };
    Some(Quad {
        min: (min.0 - 0.5, min.1 - 0.5),
        max: (max.0 + 0.5, max.1 + 0.5),
        uv_min: (0.0, 0.0),
        uv_max: (1.0, 1.0),
        color,
    })
}

/// The first and last pixel lit along a line from `a` to `b` by the
/// diamond-exit rule ([`line_pixels`]).
fn lit(a: f32, b: f32) -> Option<(f32, f32)> {
    let (first, last) = if b > a {
        // Leaves pixel p at p + 0.5: a < p + 0.5 ≤ b.
        ((a - 0.5).floor() + 1.0, (b - 0.5).floor())
    } else if b < a {
        // Leaves pixel p at p − 0.5: b ≤ p − 0.5 < a.
        ((b + 0.5).ceil(), (a + 0.5).ceil() - 1.0)
    } else {
        return None;
    };
    (first <= last).then_some((first, last))
}

/// 6: the aim-point picture for the pick from `eye` along the unit
/// `direction` at `distance` (use-action.md 2.1), the frame's
/// view-projection matrix `view_projection` (row-vector convention) and a
/// screen `width` × `height`: the square the texture covers, upright, in
/// `color`.
pub fn aim_point(
    eye: Vec3,
    direction: Vec3,
    distance: f32,
    view_projection: &Mat4,
    width: u32,
    height: u32,
    color: Color,
) -> Quad {
    let p = [0, 1, 2].map(|i| eye[i] + direction[i] * distance);
    let p = [p[0], p[1], p[2], 1.0];
    let column = |j: usize| (0..4).map(|i| p[i] * view_projection[i][j]).sum::<f32>();
    let (x, y, w) = (column(0), column(1), column(3));
    let (xn, yn) = (x / w, -y / w);
    let k = 0.025 / w.powf(0.2);
    let (ws, hs) = (width as f32, height as f32);
    let (px, py) = ((xn + 1.0) * ws * 0.5, (yn + 1.0) * hs * 0.5);
    let s = ws * k;
    Quad {
        min: (px - s, py - s),
        max: (px + s, py + s),
        uv_min: (0.0, 0.0),
        uv_max: (1.0, 1.0),
        color,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::camera;
    use crate::scene::Scene;
    use volya_engine_formats::ui::Resolution;

    /// The shipped `[hud_cursor]` (1.1).
    const HUD_CURSOR: &str = "[hud_cursor]\ncross_length = 0.015\nmin_radius = 0.0\n\
        max_radius = 1.0\nradius_lerp_speed = 0.08\ncross_color = 0.7,0.7,0.7,1.0\n";

    fn settings() -> CursorSettings {
        let system = volya_engine_formats::ltx::parse(HUD_CURSOR.as_bytes()).unwrap();
        CursorSettings::read(&system).unwrap()
    }

    /// 7's projection at 1024 × 768 (VP 2: *a*/*T* = 1.122454).
    fn projection() -> Mat4 {
        let (n, z) = (0.2_f32, 100.0_f32);
        [
            [1.122_454, 0.0, 0.0, 0.0],
            [0.0, 1.5, 0.0, 0.0],
            [0.0, 0.0, z / (z - n), 1.0],
            [0.0, 0.0, -n * z / (z - n), 0.0],
        ]
    }

    #[test]
    fn reads_the_cursor_settings_and_fails_without_one() {
        assert_eq!(
            settings(),
            CursorSettings {
                cross_length: 0.015,
                min_radius: 0.0,
                max_radius: 1.0,
                radius_lerp_speed: 0.08,
            }
        );
        let system = volya_engine_formats::ltx::parse(b"[hud_cursor]\ncross_length = 0.015\n");
        assert!(CursorSettings::read(&system.unwrap()).is_err());
    }

    #[test]
    fn the_cross_for_weapons_the_aim_point_for_the_binoculars_and_the_rest() {
        assert_eq!(picture(None), Picture::AimPoint);
        assert_eq!(picture(Some(WeaponKind::Binoculars)), Picture::AimPoint);
        for kind in [
            WeaponKind::Knife,
            WeaponKind::Pistol,
            WeaponKind::Magazine,
            WeaponKind::Rpg7,
            WeaponKind::Shotgun,
        ] {
            assert_eq!(picture(Some(kind)), Picture::Cross, "{kind:?}");
        }
    }

    #[test]
    fn the_colour_follows_the_attitude() {
        let t = Thresholds {
            neutral: -400.0,
            friend: 500.0,
        };
        assert_eq!(colour(None, t), WHITE);
        assert_eq!(colour(Some(-2_147_483_647), t), PALE_YELLOW);
        assert_eq!(colour(Some(-2_147_483_648), t), RED);
        assert_eq!(colour(Some(-500), t), RED);
        assert_eq!(colour(Some(-401), t), RED);
        assert_eq!(colour(Some(-400), t), PALE_YELLOW);
        assert_eq!(colour(Some(499), t), PALE_YELLOW);
        assert_eq!(colour(Some(500), t), GREEN);
        let system = volya_engine_formats::ltx::parse(
            b"[game_relations]\nattitude_neutal_threshold = -400\nattitude_friend_threshold = 500\n",
        )
        .unwrap();
        assert_eq!(Thresholds::read(&system).unwrap(), t);
    }

    /// 7's first example: `wpn_ak74` standing still, its target radius
    /// reached at 1024 × 768.
    #[test]
    fn the_cross_of_the_worked_example() {
        let x = 1.4_f32.to_radians();
        let target = crate::core::weapons::dispersion::crosshair_radius(x, &projection(), 1024.0);
        assert!((target - 14.04).abs() < 0.01, "{target}");
        let mut cross = Cross::new(settings());
        cross.set_target(target);
        // 11 frames at 60 per second, 1.365 px each, below the 2.7034 cap.
        let mut frames = 0;
        while cross.current() != cross.target() {
            let mut scene = Scene::new(Resolution::new(1024, 768));
            cross.draw(&mut scene, 1024, 768, WHITE);
            cross.step(1024, 1.0 / 60.0);
            frames += 1;
        }
        assert_eq!(frames, 11);
        let lines = cross.lines(1024, 768);
        let close =
            |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() < 0.01 && (a[1] - b[1]).abs() < 0.01;
        let expected = [
            ([513.0, 398.04], [513.0, 413.40]),
            ([513.0, 369.96], [513.0, 354.60]),
            ([527.04, 384.0], [542.40, 384.0]),
            ([497.96, 384.0], [482.60, 384.0]),
            ([512.0, 384.0], [513.0, 384.0]),
        ];
        for (got, want) in lines.iter().zip(expected) {
            assert!(close(got.0, want.0) && close(got.1, want.1), "{got:?}");
        }
        let mut scene = Scene::new(Resolution::new(1024, 768));
        cross.draw(&mut scene, 1024, 768, RED);
        let quads: Vec<[f32; 4]> = (scene.layer(CROSS_LAYER))
            .map(|s| {
                assert_eq!(s.color, RED);
                assert_eq!(s.texture, TextureId::White);
                let b = s.bounds();
                [b[0] + 0.5, b[2] - 0.5, b[1] + 0.5, b[3] - 0.5]
            })
            .collect();
        assert_eq!(
            quads,
            [
                [513.0, 513.0, 398.0, 412.0],
                [513.0, 513.0, 356.0, 370.0],
                [527.0, 541.0, 384.0, 384.0],
                [484.0, 498.0, 384.0, 384.0],
                [512.0, 512.0, 384.0, 384.0],
            ]
        );
    }

    /// 5.3: a long frame counts as 0.033 s, the radius never overshoots,
    /// moves down as well as up and stands still with `dt_f` 0.
    #[test]
    fn the_radius_moves_at_its_speed_and_stops_at_the_target() {
        let mut cross = Cross::new(settings());
        cross.set_target(73.0);
        cross.step(1024, 0.0);
        assert_eq!(cross.current(), 0.0);
        cross.step(1024, 1.0);
        assert!((cross.current() - 0.033 * 0.08 * 1024.0).abs() < 1e-4);
        for _ in 0..100 {
            cross.step(1024, 0.1);
        }
        assert_eq!(cross.current(), 73.0);
        cross.set_target(11.49);
        cross.step(1024, 0.01);
        assert!((cross.current() - (73.0 - 0.8192)).abs() < 1e-3);
    }

    /// 5.2: the target limited to `min_radius` × *W* … `max_radius` × *W*
    /// at a drawing, and stored.
    #[test]
    fn the_target_is_limited_at_a_drawing() {
        let s = CursorSettings {
            min_radius: 0.01,
            max_radius: 0.05,
            ..settings()
        };
        let mut cross = Cross::new(s);
        let mut scene = Scene::new(Resolution::new(1000, 750));
        cross.set_target(100.0);
        cross.draw(&mut scene, 1000, 750, WHITE);
        assert_eq!(cross.target(), 50.0);
        cross.set_target(-3.0);
        cross.draw(&mut scene, 1000, 750, WHITE);
        assert_eq!(cross.target(), 10.0);
        // The drawn radius adds min_radius × W to the current one.
        assert_eq!(cross.lines(1000, 750)[0].0, [501.0, 375.0 + 10.0]);
    }

    /// 7: the aim-point picture's half size at 10 m, 1 m and 0.5 m ahead,
    /// centred on the screen.
    #[test]
    fn the_aim_point_shrinks_slowly_with_distance() {
        let eye = [3.0, 1.5, -2.0];
        let dir = [0.6, 0.0, 0.8];
        let view = camera::view_matrix(eye, dir, [0.0, 1.0, 0.0]);
        let vp = crate::render::world::multiply(&view, &projection());
        for (d, half) in [(10.0, 16.15), (1.0, 25.60), (0.5, 29.41)] {
            let q = aim_point(eye, dir, d, &vp, 1024, 768, WHITE);
            let s = (q.max.0 - q.min.0) * 0.5;
            assert!((s - half).abs() < 0.01, "{d}: {s}");
            assert!((q.max.1 - q.min.1 - 2.0 * half).abs() < 0.02);
            let centre = ((q.min.0 + q.max.0) * 0.5, (q.min.1 + q.max.1) * 0.5);
            assert!((centre.0 - 512.0).abs() < 1e-2 && (centre.1 - 384.0).abs() < 1e-2);
            assert_eq!((q.uv_min, q.uv_max), ((0.0, 0.0), (1.0, 1.0)));
        }
    }
}
