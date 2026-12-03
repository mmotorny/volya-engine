// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! A scroll view with the `pda` scroll bar (docs/behavior/pda-controls.md
//! 11): the value model, the wheel, the drag, the arrows with their repeat
//! and the box of options-screens.md 4.7 and 4.8, with the profile's
//! thickness *t* and its arrows' own sizes in place of the `default`
//! profile's.

use std::io;

use super::layout::ScrollLook;
use crate::dialog::{self, Ev};
use crate::draw::Ctx;
use crate::scene::Scene;
use volya_engine_formats::ui::layout::Rect;

/// A held arrow repeats every more than this, milliseconds
/// (options-screens.md 4.8).
pub const REPEAT_MS: u64 = 100;

/// What the left button holds.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Grab {
    Arrow {
        up: bool,
    },
    /// The box, grabbed this far from its start.
    Box {
        offset: f32,
    },
    /// The content, the cursor last at this y (options-screens.md 4.7).
    Content {
        y: f32,
    },
}

/// A vertical scroll view's position and bar.
#[derive(Clone, Debug, PartialEq)]
pub struct Scroll {
    /// The view, absolute.
    pub rect: Rect,
    pub pos: i32,
    /// The content's height.
    content: f32,
    step: i32,
    always: bool,
    t: f32,
    up: (f32, f32),
    down: (f32, f32),
    grab: Option<Grab>,
}

impl Scroll {
    /// A view over `rect` scrolled by `step` units a step, its bar always
    /// shown when `always`, in `look`.
    pub fn new(rect: Rect, step: i32, always: bool, look: &ScrollLook) -> Self {
        Self {
            rect,
            pos: 0,
            content: 0.0,
            step: step.max(1),
            always,
            t: look.profile.width,
            up: look.up,
            down: look.down,
            grab: None,
        }
    }

    /// A scroll view's step: max(1, trunc(0.1 · *H*)).
    pub fn view_step(height: f32) -> i32 {
        ((0.1 * height) as i32).max(1)
    }

    /// The content is now `content` high; the position kept in range.
    pub fn set_content(&mut self, content: f32) {
        self.content = content;
        self.set(self.pos);
    }

    /// Back to the top, the grab let go (emptied, `layout` 9.1).
    pub fn reset(&mut self) {
        self.pos = 0;
        self.grab = None;
    }

    fn max(&self) -> i32 {
        self.content as i32
    }

    fn page(&self) -> i32 {
        self.rect.height as i32
    }

    fn limit(&self) -> i32 {
        (self.max() - self.page() + 1).max(0)
    }

    fn n(&self) -> i32 {
        (self.max() - self.page() + 1).max(1)
    }

    fn work(&self) -> i32 {
        (self.rect.height - 2.0 * self.t) as i32
    }

    fn set(&mut self, pos: i32) {
        self.pos = pos.clamp(0, self.limit());
    }

    fn scroll(&mut self, steps: i32) {
        self.set(self.pos + steps * self.step);
    }

    /// Whether the bar shows (`layout` 9.1).
    pub fn shows_bar(&self) -> bool {
        self.always || self.content > self.rect.height
    }

    /// The bar, at the view's right edge.
    pub fn bar_rect(&self) -> Rect {
        let r = self.rect;
        Rect::new(r.x + r.width - self.t, r.y, self.t, r.height)
    }

    /// The up arrow at the bar's top, the down arrow at *H* − *t*, each at
    /// its element's size (pda-controls.md 11).
    pub fn arrow_rect(&self, up: bool) -> Rect {
        let b = self.bar_rect();
        if up {
            Rect::new(b.x, b.y, self.up.0, self.up.1)
        } else {
            Rect::new(b.x, b.y + b.height - self.t, self.down.0, self.down.1)
        }
    }

    fn box_length(&self) -> f32 {
        let room = self.rect.height - 2.0 * self.t;
        let l = if self.max() > 0 {
            self.work() as f32 * self.page() as f32 / self.max() as f32
        } else {
            room
        };
        let low = self.t.min(room);
        l.clamp(low, room.max(low))
    }

    fn box_start(&self) -> f32 {
        let l = self.box_length();
        let n = self.n();
        let top = (self.pos * (self.work() - l as i32) + n * self.t as i32) / n;
        (top as f32).clamp(self.t, (self.rect.height - self.t - l).max(self.t))
    }

    pub fn box_rect(&self) -> Rect {
        let b = self.bar_rect();
        Rect::new(b.x, b.y + self.box_start(), b.width, self.box_length())
    }

    fn drag_to(&mut self, y: f32) {
        let room = self.work() as f32 - self.box_length();
        let pos = if room > 0.0 {
            (self.n() as f32 * (y - self.t) / room) as i32
        } else {
            0
        };
        self.set(pos);
    }

    /// One event with the cursor at `cursor`; whether the bar or the wheel
    /// took it. A press on the view outside the bar holds the content for
    /// a drag and is not taken.
    pub fn event(&mut self, e: Ev, cursor: [f32; 2]) -> bool {
        let bar = self.shows_bar();
        match e {
            Ev::Wheel { up } if dialog::contains(self.rect, cursor) => {
                self.scroll(if up { -1 } else { 1 });
                true
            }
            Ev::Press { .. } => {
                for up in [true, false] {
                    if bar && dialog::contains(self.arrow_rect(up), cursor) {
                        self.scroll(if up { -1 } else { 1 });
                        self.grab = Some(Grab::Arrow { up });
                        return true;
                    }
                }
                let b = self.box_rect();
                if bar && dialog::contains(b, cursor) {
                    self.grab = Some(Grab::Box {
                        offset: cursor[1] - b.y,
                    });
                    return true;
                }
                if bar && dialog::contains(self.bar_rect(), cursor) {
                    // A press on the track does nothing (4.8).
                    return true;
                }
                if dialog::contains(self.rect, cursor) {
                    self.grab = Some(Grab::Content { y: cursor[1] });
                }
                false
            }
            Ev::Move(p) => match self.grab {
                Some(Grab::Box { offset }) => {
                    self.drag_to(p[1] - offset - self.rect.y);
                    true
                }
                Some(Grab::Content { y }) => {
                    let pos = self.pos as f32 - (p[1] - y);
                    self.set(pos as i32);
                    self.grab = Some(Grab::Content { y: p[1] });
                    false
                }
                _ => false,
            },
            Ev::Release => match self.grab.take() {
                // The arrow's click on release (4.8).
                Some(Grab::Arrow { up }) => {
                    if dialog::contains(self.arrow_rect(up), cursor) {
                        self.scroll(if up { -1 } else { 1 });
                    }
                    true
                }
                Some(Grab::Box { .. }) => true,
                _ => false,
            },
            _ => false,
        }
    }

    /// A frame with the left button held (4.8): over the held arrow, a step
    /// when more than [`REPEAT_MS`] passed since `last_repeat`, which all
    /// bars share.
    pub fn held(&mut self, cursor: [f32; 2], held: bool, now: u64, last_repeat: &mut u64) {
        if !held {
            if matches!(self.grab, Some(Grab::Content { .. })) {
                self.grab = None;
            }
            return;
        }
        if let Some(Grab::Arrow { up }) = self.grab
            && dialog::contains(self.arrow_rect(up), cursor)
            && now.saturating_sub(*last_repeat) > REPEAT_MS
        {
            self.scroll(if up { -1 } else { 1 });
            *last_repeat = now;
        }
    }

    /// The bar while it shows: the track and the box stretched over their
    /// rectangles, the arrows at their sizes.
    pub fn draw(
        &self,
        ctx: &mut Ctx,
        s: &mut Scene,
        layer: &str,
        look: &ScrollLook,
    ) -> io::Result<()> {
        if !self.shows_bar() {
            return Ok(());
        }
        let p = &look.profile;
        ctx.part_stretched(s, layer, &p.track, self.bar_rect())?;
        ctx.part_stretched(s, layer, &p.thumb, self.box_rect())?;
        ctx.part_stretched(s, layer, &p.up, self.arrow_rect(true))?;
        ctx.part_stretched(s, layer, &p.down, self.arrow_rect(false))
    }
}
