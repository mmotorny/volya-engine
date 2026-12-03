// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The PDA's scroll views and scroll bars (docs/behavior/pda-controls.md
//! 11): a scroll view of `ui-layout` 9.1 that behaves as options-screens.md
//! 4.7 and 4.8 state, with the profile's thickness *t* and its arrows'
//! own sizes in place of the `default` profile's ([`ScrollView`]), and the
//! value model of a bar ([`BarValues`]), shared with the map's bars.

use std::io;

use crate::dialog::{self, Ev};
use crate::draw::Ctx;
use crate::scene::Scene;
use volya_engine_formats::ui::ColorDefs;
use volya_engine_formats::ui::layout::{Rect, ScrollListDesc, StaticDesc, require};
use volya_engine_formats::ui::options::ScrollBarProfile;
use volya_engine_formats::xml::{Document, Element};

/// A held arrow repeats every more than this, milliseconds
/// (options-screens.md 4.8).
pub const REPEAT_MS: u64 = 100;

/// One scroll bar's values (options-screens.md 4.8, with the profile's
/// *t*, pda-controls.md 11).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct BarValues {
    pub(crate) pos: i32,
    pub(crate) max: i32,
    pub(crate) page: i32,
    pub(crate) step: i32,
    /// The bar's length *H*.
    pub(crate) length: f32,
    /// Its thickness *t*.
    pub(crate) t: f32,
}

impl BarValues {
    pub(crate) fn limit(&self) -> i32 {
        (self.max - self.page + 1).max(0)
    }

    fn n(&self) -> i32 {
        (self.max - self.page + 1).max(1)
    }

    fn work(&self) -> i32 {
        (self.length - 2.0 * self.t) as i32
    }

    /// The box length (options-screens.md 4.8, with the profile's *t*).
    pub(crate) fn box_length(&self) -> f32 {
        let room = self.length - 2.0 * self.t;
        let l = if self.max > 0 {
            self.work() as f32 * self.page as f32 / self.max as f32
        } else {
            room
        };
        let low = self.t.min(room);
        l.clamp(low, room.max(low))
    }

    /// The box's start along the bar.
    pub(crate) fn box_start(&self) -> f32 {
        let l = self.box_length();
        let n = self.n();
        let t = self.t as i32;
        let top = (self.pos * (self.work() - l as i32) + n * t) / n;
        (top as f32).clamp(self.t, (self.length - self.t - l).max(self.t))
    }

    /// The position for the box's start at `y`.
    pub(crate) fn drag_to(&self, y: f32) -> i32 {
        let room = self.work() as f32 - self.box_length();
        let pos = if room > 0.0 {
            (self.n() as f32 * (y - self.t) / room) as i32
        } else {
            0
        };
        pos.clamp(0, self.limit())
    }
}

/// A profile's arrows' sizes: their elements' (pda-controls.md 11).
pub fn arrow_sizes(
    scroll: &Document,
    profile: &str,
    colors: &ColorDefs,
) -> io::Result<[(f32, f32); 2]> {
    let arrow = |name: &str| -> io::Result<(f32, f32)> {
        let e = require(scroll, &format!("{profile}:{name}"), 0)?;
        let w = StaticDesc::read(e, colors)?.window;
        Ok((w.width, w.height))
    };
    Ok([arrow("up_arrow")?, arrow("down_arrow")?])
}

/// A scroll view's layout at its absolute rectangle, with its profile and
/// the profile's arrows' sizes.
#[derive(Clone, Debug, PartialEq)]
pub struct ViewLayout {
    pub desc: ScrollListDesc,
    pub rect: Rect,
    pub profile: ScrollBarProfile,
    /// The up and down arrows' sizes.
    pub arrows: [(f32, f32); 2],
}

impl ViewLayout {
    /// Element `e` relative to `parent`, its profile read from `scroll`
    /// (`scroll_bar.xml`).
    pub fn read(
        e: &Element,
        colors: &ColorDefs,
        parent: Rect,
        scroll: &Document,
    ) -> io::Result<Self> {
        let desc = ScrollListDesc::read(e, colors)?;
        let rect = desc.window.absolute(parent.x, parent.y);
        let profile = ScrollBarProfile::read(scroll, &desc.scroll_profile)?;
        let arrows = arrow_sizes(scroll, &desc.scroll_profile, colors)?;
        Ok(Self {
            desc,
            rect,
            profile,
            arrows,
        })
    }

    /// The items' view, absolute: what they are clipped to (`ui-layout`
    /// 9.1).
    pub fn view(&self) -> Rect {
        let c = self.desc.clip();
        Rect::new(self.rect.x + c.x, self.rect.y + c.y, c.width, c.height)
    }

    /// The bar's rectangle: *t* wide at the view's right edge, as long as
    /// the view.
    pub fn bar_rect(&self) -> Rect {
        let (r, t) = (self.rect, self.profile.width);
        Rect::new(r.x + r.width - t, r.y, t, r.height)
    }
}

/// What the held left button holds of a view.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Grab {
    /// A drag over the view (options-screens.md 4.7).
    View,
    /// The box, grabbed this far below its top.
    Box(f32),
    /// An arrow (`true` up).
    Arrow(bool),
}

/// A scroll view's state: its position and what the left button holds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScrollView {
    pub pos: i32,
    grab: Option<Grab>,
    /// The left button was down at the previous frame.
    was_held: bool,
}

impl ScrollView {
    /// The bar's values over content `content` high.
    pub(crate) fn values(&self, l: &ViewLayout, content: f32) -> BarValues {
        let h = l.rect.height;
        BarValues {
            pos: self.pos,
            max: content as i32,
            page: h as i32,
            step: ((0.1 * h) as i32).max(1),
            length: h,
            t: l.profile.width,
        }
    }

    /// Whether the bar shows over `content` (`ui-layout` 9.1).
    pub fn bar_shown(l: &ViewLayout, content: f32) -> bool {
        l.desc.shows_scroll_bar(content)
    }

    /// Scrolls to the start.
    pub fn to_start(&mut self) {
        self.pos = 0;
    }

    fn set(&mut self, v: BarValues, pos: i32) {
        self.pos = pos.clamp(0, v.limit());
    }

    fn steps(&mut self, l: &ViewLayout, content: f32, steps: i32) {
        let v = self.values(l, content);
        self.set(v, v.pos + steps * v.step);
    }

    /// Arrow `up`'s rectangle: the up arrow at the bar's top, the down
    /// arrow *t* above its end, each at its element's size
    /// (pda-controls.md 11).
    pub fn arrow_rect(l: &ViewLayout, up: bool) -> Rect {
        let b = l.bar_rect();
        let (w, h) = l.arrows[usize::from(!up)];
        let y = if up {
            b.y
        } else {
            b.y + b.height - l.profile.width
        };
        Rect::new(b.x, y, w, h)
    }

    /// The box's rectangle.
    pub fn box_rect(&self, l: &ViewLayout, content: f32) -> Rect {
        let v = self.values(l, content);
        let b = l.bar_rect();
        Rect::new(b.x, b.y + v.box_start(), b.width, v.box_length())
    }

    /// Whether `p` is on the shown bar or its arrows.
    pub fn on_bar(l: &ViewLayout, content: f32, p: [f32; 2]) -> bool {
        Self::bar_shown(l, content)
            && (dialog::contains(l.bar_rect(), p)
                || [true, false]
                    .iter()
                    .any(|&up| dialog::contains(Self::arrow_rect(l, up), p)))
    }

    /// One event over view `l` with content `content` high, the cursor at
    /// `cursor` after it; returns whether the view took it. A press on an
    /// arrow steps (and a release over it steps again), on the box grabs
    /// it, elsewhere on the view starts a drag; the wheel over the view
    /// steps (options-screens.md 4.7, 4.8).
    pub fn event(&mut self, l: &ViewLayout, content: f32, e: Ev, cursor: [f32; 2]) -> bool {
        match e {
            Ev::Press { .. } => {
                if Self::bar_shown(l, content) {
                    for up in [true, false] {
                        if dialog::contains(Self::arrow_rect(l, up), cursor) {
                            self.steps(l, content, if up { -1 } else { 1 });
                            self.grab = Some(Grab::Arrow(up));
                            return true;
                        }
                    }
                    if dialog::contains(l.bar_rect(), cursor) {
                        let b = self.box_rect(l, content);
                        if dialog::contains(b, cursor) {
                            self.grab = Some(Grab::Box(cursor[1] - b.y));
                        }
                        return true;
                    }
                }
                if dialog::contains(l.rect, cursor) {
                    self.grab = Some(Grab::View);
                }
                false
            }
            Ev::Release => {
                if let Some(Grab::Arrow(up)) = self.grab
                    && dialog::contains(Self::arrow_rect(l, up), cursor)
                {
                    // options-screens.md 4.8: the click steps again.
                    self.steps(l, content, if up { -1 } else { 1 });
                }
                self.grab = None;
                false
            }
            Ev::Wheel { up } => {
                if dialog::contains(l.rect, cursor) || Self::on_bar(l, content, cursor) {
                    self.steps(l, content, if up { -1 } else { 1 });
                    return true;
                }
                false
            }
            _ => false,
        }
    }

    /// The cursor moved from `from` to `to` with the left button held.
    pub fn moved(&mut self, l: &ViewLayout, content: f32, from: [f32; 2], to: [f32; 2]) {
        let v = self.values(l, content);
        match self.grab {
            // options-screens.md 4.7: a drag scrolls the content by the
            // cursor's vertical movement.
            Some(Grab::View) => self.set(v, v.pos - (to[1] - from[1]) as i32),
            Some(Grab::Box(offset)) => {
                let pos = v.drag_to(to[1] - l.rect.y - offset);
                self.set(v, pos);
            }
            _ => {}
        }
    }

    /// A frame with the left button `held`: while it was down at the
    /// previous frame too, a held arrow under the cursor repeats every more
    /// than [`REPEAT_MS`] of `global_ms` after the last repeat
    /// `last_repeat`, shared by the bars (options-screens.md 4.8); a
    /// released button lets go.
    pub fn held(
        &mut self,
        l: &ViewLayout,
        content: f32,
        held: bool,
        cursor: [f32; 2],
        global_ms: u64,
        last_repeat: &mut u64,
    ) {
        let was_held = std::mem::replace(&mut self.was_held, held);
        if !held {
            self.grab = None;
            return;
        }
        if was_held
            && let Some(Grab::Arrow(up)) = self.grab
            && dialog::contains(Self::arrow_rect(l, up), cursor)
            && global_ms.saturating_sub(*last_repeat) > REPEAT_MS
        {
            *last_repeat = global_ms;
            self.steps(l, content, if up { -1 } else { 1 });
        }
    }

    /// The bar over `l` while shown: the track stretched over it, the box,
    /// the arrows at their sizes.
    pub fn draw_bar(
        &self,
        ctx: &mut Ctx,
        s: &mut Scene,
        layer: &str,
        l: &ViewLayout,
        content: f32,
    ) -> io::Result<()> {
        if !Self::bar_shown(l, content) {
            return Ok(());
        }
        let p = &l.profile;
        ctx.part_stretched(s, layer, &p.track, l.bar_rect())?;
        ctx.part_stretched(s, layer, &p.thumb, self.box_rect(l, content))?;
        ctx.part_stretched(s, layer, &p.up, Self::arrow_rect(l, true))?;
        ctx.part_stretched(s, layer, &p.down, Self::arrow_rect(l, false))
    }
}
