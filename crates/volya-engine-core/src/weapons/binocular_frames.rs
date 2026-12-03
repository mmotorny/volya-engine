// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The binoculars' target frames (docs/behavior/hud-binocular-frames.md,
//! HUD 16, cited by section): the keys (1), the frame set and its found
//! sound (2), a frame and its corner pictures (3), the set's update, a
//! frame's homing and its lock colour (4) and what is drawn (5). The
//! weapon makes and removes the set as it zooms
//! ([`super::Weapon::zoom_in`], [`super::Weapon::zoom_out`]); the level
//! hands the update the player's sight watcher's records, the creatures'
//! bodies and relations ([`Targets`]) and plays the found sound.
//!
//! The order the update sorts the frames by (4.2 step 3) has no meaning
//! to the game (the original's memory addresses): ours is the order the
//! frames were made in, which the list already keeps, so the sort leaves
//! it as it is.
// TODO(#169): whether the HUD switches or open screens hide the frames,
// and whether a frame's drawing sees that frame's update (7).

use std::io;

use crate::camera::Mat4;
use crate::config::{Section, value};

/// The corner pictures' texture, a path (3; ui-layout.md 5.2).
pub const TEXTURE: &str = "ui\\ui_enemy_frame";
/// A corner picture's size in UI units and its texture rectangle's in
/// pixels (3).
pub const CORNER: f32 = 16.0;
/// The UI space (ui-layout.md 3): a new frame's rectangle (3) and the
/// target's scale (4.3 step 4).
pub const UI_WIDTH: f32 = 1024.0;
pub const UI_HEIGHT: f32 = 768.0;
/// Every side within this many units of its target locks a frame (4.3
/// step 5).
pub const LOCK_DISTANCE: f32 = 2.0;
/// The alpha a frame's colour gets when made (3).
const MADE_ALPHA: u32 = 0x80;

/// The lock colours by relation (4.4).
pub const FRIEND: u32 = 0xFF00_FF00;
pub const NEUTRAL: u32 = 0xFFFF_FF80;
pub const ENEMY: u32 = 0xFFFF_0000;

/// The binoculars' frame keys (1), read with `vision_present` true.
#[derive(Clone, Debug, PartialEq)]
pub struct FrameKeys {
    /// `vis_frame_speed` *s*.
    pub speed: f32,
    /// `vis_frame_color`: r, g, b, a.
    pub color: [f32; 4],
    /// `found_snd`: the found sound's name.
    pub found_sound: String,
}

impl FrameKeys {
    /// The keys of the binoculars' section `s` (1): `vision_present`
    /// (required), and with it true the three keys of the set (each
    /// required). The original reads those three as the set is made; here
    /// they are read with the section (our choice: a missing key is a
    /// reading error either way).
    pub fn read(s: Section<'_>) -> io::Result<Option<Self>> {
        if !value::bool(s.read("vision_present")?) {
            return Ok(None);
        }
        Ok(Some(Self {
            speed: value::float(s.read("vis_frame_speed")?),
            color: value::floats(s.read("vis_frame_color")?),
            found_sound: s.read("found_snd")?.trim().to_owned(),
        }))
    }

    /// The colour of a new frame (3): each component × 255 in single
    /// precision, rounded down and kept within 0 … 255, packed a r g b,
    /// then the alpha replaced by 0x80.
    pub fn made_color(&self) -> u32 {
        let byte = |c: f32| (c * 255.0).floor().clamp(0.0, 255.0) as u32;
        let [r, g, b, _] = self.color.map(byte);
        (MADE_ALPHA << 24) | (r << 16) | (g << 8) | b
    }
}

/// A character's relation to the player (4.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Relation {
    Friend,
    Neutral,
    Enemy,
}

impl Relation {
    /// Its lock colour (4.4).
    pub fn color(self) -> u32 {
        match self {
            Relation::Friend => FRIEND,
            Relation::Neutral => NEUTRAL,
            Relation::Enemy => ENEMY,
        }
    }
}

/// A creature's body for its frame's update (4.3 step 2): its transform
/// *X* (row-vector convention) and its model box's corners, minimum and
/// maximum, in its own space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body {
    pub transform: Mat4,
    pub min: [f32; 3],
    pub max: [f32; 3],
}

/// What the set's update reads of the level (4.2 – 4.4).
pub trait Targets {
    /// The creatures of the player's sight watcher's seen records, in the
    /// list's order, that the watcher sees now and that are a living kind
    /// and alive (4.2 step 2).
    fn seen(&mut self) -> Vec<u16>;
    /// The body of creature `id`; `None` when it has none.
    fn body(&mut self, id: u16) -> Option<Body>;
    /// The relation to the player of creature `id` when it is a character,
    /// `None` for a monster (4.4); an error is fatal.
    fn relation(&mut self, id: u16) -> Result<Option<Relation>, String>;
}

/// A frame (3): its creature, its rectangle (left, top, right, bottom in
/// UI units), its marks and its corner pictures' colour (the four always
/// get the same one, 3, 4.4).
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub creature: u16,
    pub rect: [f32; 4],
    /// The lost mark, which doubles as the not-drawn mark (4.3 step 1).
    pub lost: bool,
    pub locked: bool,
    pub color: u32,
}

/// A corner picture placed (3, 5): its top-left in UI units, its texture
/// rectangle in pixels (x, y; [`CORNER`] square) and its colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Corner {
    pub position: (f32, f32),
    pub texture_rect: (f32, f32),
    pub color: u32,
}

impl Frame {
    fn new(creature: u16, color: u32) -> Self {
        Self {
            creature,
            rect: [0.0, 0.0, UI_WIDTH, UI_HEIGHT],
            lost: false,
            locked: false,
            color,
        }
    }

    /// Marked drawn (4.3 step 6).
    pub fn drawn(&self) -> bool {
        !self.lost
    }

    /// Its four corner pictures placed from its rectangle, 1st to 4th (3):
    /// top-left, bottom-left, top-right, bottom-right.
    pub fn corners(&self) -> [Corner; 4] {
        let [l, t, r, b] = self.rect;
        let corner = |position, texture_rect| Corner {
            position,
            texture_rect,
            color: self.color,
        };
        [
            corner((l + 2.0, t + 2.0), (0.0, 0.0)),
            corner((l + 2.0, b - 14.0), (0.0, CORNER)),
            corner((r - 14.0, t + 2.0), (CORNER, 0.0)),
            corner((r - 14.0, b - 14.0), (CORNER, CORNER)),
        ]
    }

    /// A frame's update (4.3) with the creature's body `body`, the
    /// view-projection `vp`, display frame time `dt_f` and speed `s`.
    /// Without a body the frame stays not drawn (our choice: what a frame
    /// does when its creature is gone is unestablished, 7).
    fn update(
        &mut self,
        body: Option<Body>,
        vp: &Mat4,
        dt_f: f32,
        s: f32,
        targets: &mut dyn Targets,
    ) -> Result<(), String> {
        self.lost = true;
        let Some(body) = body else { return Ok(()) };
        let [x0, x1, y0, y1] = projected_box(&body, vp);
        let off = x1 < -1.0 || x0 > 1.0 || y1 < -1.0 || y0 > 1.0;
        let covers = x0 <= -1.0 && x1 >= 1.0 && y0 <= -1.0 && y1 >= 1.0;
        if off || covers {
            return Ok(());
        }
        let target = [
            (x0 + 1.0) * 512.0,
            (1.0 - y1) * 384.0,
            (x1 + 1.0) * 512.0,
            (1.0 - y0) * 384.0,
        ];
        if self.locked {
            self.rect = target;
        } else {
            for (v, t) in self.rect.iter_mut().zip(target) {
                *v += (t - *v) * dt_f * s;
            }
            let near = (self.rect.iter().zip(target)).all(|(v, t)| (t - v).abs() < LOCK_DISTANCE);
            if near {
                self.locked = true;
                self.color = match targets.relation(self.creature)? {
                    Some(r) => r.color(),
                    None => self.color | 0xFF00_0000,
                };
            }
        }
        self.lost = false;
        Ok(())
    }
}

/// The 8 corners of `body`'s model box mapped with *M* = *X* · **VP**
/// (4.3 step 2): the minimum and maximum of *x* / *w* and *y* / *w*, as
/// *x*₀, *x*₁, *y*₀, *y*₁ (no special case for *w* ≤ 0).
pub fn projected_box(body: &Body, vp: &Mat4) -> [f32; 4] {
    let m: Mat4 = std::array::from_fn(|r| {
        std::array::from_fn(|c| (0..4).map(|k| body.transform[r][k] * vp[k][c]).sum())
    });
    let mut out = [
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
    ];
    for i in 0..8 {
        let p = [
            if i & 1 == 0 { body.min[0] } else { body.max[0] },
            if i & 2 == 0 { body.min[1] } else { body.max[1] },
            if i & 4 == 0 { body.min[2] } else { body.max[2] },
            1.0,
        ];
        let v: [f32; 4] = std::array::from_fn(|c| (0..4).map(|k| p[k] * m[k][c]).sum());
        let (x, y) = (v[0] / v[3], v[1] / v[3]);
        out = [out[0].min(x), out[1].max(x), out[2].min(y), out[3].max(y)];
    }
    out
}

/// The binoculars' frame set (2): its frames, the speed and colour new
/// ones get, and its found sound's name.
#[derive(Clone, Debug, PartialEq)]
pub struct FrameSet {
    pub frames: Vec<Frame>,
    pub keys: FrameKeys,
}

impl FrameSet {
    /// A new set (2): no frames.
    pub fn new(keys: FrameKeys) -> Self {
        Self {
            frames: Vec::new(),
            keys,
        }
    }

    /// The set's update (4.2) with view-projection `vp` and display frame
    /// time `dt_f`: whether a new frame was made, when the found sound is
    /// played unless it is playing (it has an emitter). An error of
    /// [`Targets::relation`] is fatal.
    pub fn update(
        &mut self,
        targets: &mut dyn Targets,
        vp: &Mat4,
        dt_f: f32,
    ) -> Result<bool, String> {
        for f in &mut self.frames {
            f.lost = true;
        }
        let mut found = false;
        for creature in targets.seen() {
            match self.frames.iter_mut().find(|f| f.creature == creature) {
                Some(f) => f.lost = false,
                None => {
                    self.frames
                        .push(Frame::new(creature, self.keys.made_color()));
                    found = true;
                }
            }
        }
        // Step 3: the order they were made in (module docs).
        while self.frames.last().is_some_and(|f| f.lost) {
            self.frames.pop();
        }
        let s = self.keys.speed;
        for f in &mut self.frames {
            let body = targets.body(f.creature);
            f.update(body, vp, dt_f, s, targets)?;
        }
        Ok(found)
    }

    /// The corner pictures drawn (5): every frame marked drawn, 1st to 4th
    /// corner, frames in list order.
    pub fn corners(&self) -> impl Iterator<Item = Corner> + '_ {
        (self.frames.iter())
            .filter(|f| f.drawn())
            .flat_map(Frame::corners)
    }
}

#[cfg(test)]
mod tests;
