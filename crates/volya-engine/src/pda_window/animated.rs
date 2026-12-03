// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The tabs' animated pictures (docs/behavior/pda-controls.md 7): a static
//! read with its frame grid and timing, updated on the interface clock
//! while shown, drawing one frame of its texture.
//!
//! The step is computed by each picture on its first update; the original
//! shares one step among all animated pictures of the game, which differs
//! only when the multiplayer menu's picture updates in between (7: whether
//! that happens in single-player play is unestablished). The elapsed time
//! counts from the first update rather than from the set-up (the window is
//! built before the interface clock reaches it): the two differ only when a
//! tab first shows within `duration` of the level's start.

use std::io;

use crate::draw::{Ctx, picture_desc};
use crate::scene::Scene;
use volya_engine_formats::ui::layout::{Rect, StaticDesc};
use volya_engine_formats::ui::{ColorDefs, float_attr, int_attr};
use volya_engine_formats::xml::Element;

/// An animated picture (7).
#[derive(Clone, Debug, PartialEq)]
pub struct Animated {
    pub desc: StaticDesc,
    /// Its absolute rectangle.
    pub rect: Rect,
    pub offset: (f32, f32),
    pub frames: i64,
    pub duration: i64,
    pub columns: i64,
    pub frame_size: (f32, f32),
    pub cyclic: bool,
    playing: bool,
    /// The step, set by the first update while playing.
    step: Option<u64>,
    elapsed: u64,
    /// The previous update's interface clock.
    last: Option<u64>,
    frame: i64,
}

impl Animated {
    /// Element `e` relative to `parent` (7, Reading).
    pub fn read(e: &Element, colors: &ColorDefs, parent: Rect) -> io::Result<Self> {
        let desc = StaticDesc::read(e, colors)?;
        let rect = desc.window.absolute(parent.x, parent.y);
        let int = |name: &str| int_attr(e, name, 0);
        Ok(Self {
            rect,
            offset: (
                float_attr(e, "x_offset", 0.0),
                float_attr(e, "y_offset", 0.0),
            ),
            frames: int("frames"),
            duration: int("duration"),
            columns: int("columns"),
            frame_size: (int("frame_width") as f32, int("frame_height") as f32),
            cyclic: int("cyclic") != 0,
            playing: int("autoplay") != 0,
            step: None,
            elapsed: 0,
            last: None,
            frame: 0,
            desc,
        })
    }

    /// The frame shown.
    pub fn frame(&self) -> i64 {
        self.frame
    }

    /// An update at interface clock `now` (7, Timing).
    pub fn update(&mut self, now: u64) {
        if !self.playing {
            return;
        }
        let since = now.saturating_sub(self.last.unwrap_or(now));
        self.last = Some(now);
        let step = *self.step.get_or_insert_with(|| {
            let frames = self.frames.max(1) as u64;
            (self.duration.max(0) as u64).div_ceil(frames)
        });
        self.elapsed += since;
        if self.elapsed > self.duration.max(0) as u64 {
            self.elapsed = 0;
            if !self.cyclic {
                self.playing = false;
            }
        }
        self.frame = self.elapsed.checked_div(step).unwrap_or(0) as i64;
    }

    /// The shown frame's picture (7, Frame picture): its texture rectangle
    /// at `frame_width` × `frame_height` units from the element's top-left.
    pub fn draw(&self, ctx: &mut Ctx, s: &mut Scene, layer: &str) -> io::Result<()> {
        let Some(t) = &self.desc.texture else {
            return Ok(());
        };
        let columns = self.columns.max(1);
        let (fw, fh) = self.frame_size;
        let tex = Rect::new(
            (self.frame % columns) as f32 * fw + self.offset.0,
            (self.frame / columns) as f32 * fh + self.offset.1,
            fw,
            fh,
        );
        let r = Rect::new(self.rect.x, self.rect.y, fw, fh);
        let desc = picture_desc(&t.name, r, Some(tex), t.color);
        ctx.picture(s, layer, &desc, r, 0.0, 0, false, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use volya_engine_formats::xml;

    #[test]
    fn the_pda_pictures_step_63_ms_and_cycle_after_1000() {
        let doc = xml::parse(
            br#"<w><a_static x="395" y="-3" width="32" height="32" frames="16" duration="1000" columns="8" frame_width="32" frame_height="32" cyclic="1" autoplay="1"><texture>ui\ui_pda_anims_03</texture></a_static></w>"#,
        )
        .unwrap();
        let e = doc.find("a_static", 0).unwrap();
        let mut a =
            Animated::read(e, &ColorDefs::default(), Rect::new(121.0, 127.0, 0.0, 0.0)).unwrap();
        assert_eq!((a.rect.x, a.rect.y), (516.0, 124.0));
        a.update(5000);
        assert_eq!(a.frame(), 0);
        a.update(5062);
        assert_eq!(a.frame(), 0);
        a.update(5063);
        assert_eq!(a.frame(), 1);
        a.update(5945);
        assert_eq!(a.frame(), 15);
        a.update(6000);
        assert_eq!(a.frame(), 15, "1000 is not past the duration");
        a.update(6001);
        assert_eq!(a.frame(), 0, "past it: the elapsed time restarts");
        // Hidden for longer than the duration: frame 0 at the next update.
        a.update(6400);
        a.update(9000);
        assert_eq!(a.frame(), 0);
    }
}
