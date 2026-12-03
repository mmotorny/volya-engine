// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The tasks tab's drawing (docs/behavior/pda-tasks.md 2, 3.3, 3.4, 7.2),
//! its buttons' hints and the gamepad cursor's targets, and what tests
//! observe.

use std::io;

use serde::Serialize;

use super::layout::{self, ListDesc};
use super::{
    Bar, Item, Kind, Mode, ObjectiveItem, SHOW_MAP, SHOW_TEXT, STATE_TEXTURES, TaskItem, TasksTab,
    View, cut,
};
use crate::data::encode;
use crate::dialog::{self, ButtonState};
use crate::draw::{Ctx, picture_desc, pixels};
use crate::pda_window::layout::Placed;
use crate::pda_window::map::MapState;
use crate::scene::Scene;
use crate::script::story::{COMPLETED, FAIL};
use volya_engine_formats::cp1251;
use volya_engine_formats::text::layout::TextBox;
use volya_engine_formats::ui::Color;
use volya_engine_formats::ui::layout::{HAlign, Rect, StaticDesc, VAlign};

/// A hint the tab's buttons show (pda-controls.md 6): an index into
/// [`TasksTab::hint_keys`].
pub type HintKey = usize;

impl TasksTab {
    /// The hint keys of the tab's buttons, in a fixed order: the filter's
    /// buttons, the switch button, the map button, the map pane's tools.
    pub fn hint_keys(&self) -> Vec<Option<String>> {
        let l = &self.layout;
        let mut keys: Vec<Option<String>> = l.filter.iter().map(|b| b.hint.clone()).collect();
        keys.push(l.task_item.switch.hint.clone());
        keys.push(l.objective_item.show_descr.hint.clone());
        keys.extend(self.map.layout().tools.iter().map(|t| t.hint.clone()));
        keys
    }

    /// The buttons under which a hint may show, while the tab shows: their
    /// rectangles (an item's cut to the list's view) and hint keys.
    pub fn hint_targets(&self) -> Vec<(Rect, HintKey)> {
        let l = &self.layout;
        let f = l.filter.len();
        let mut out: Vec<(Rect, HintKey)> = (l.filter.iter().enumerate())
            .map(|(i, b)| (b.rect, i))
            .collect();
        let view = l.list.view();
        for pl in self.placements() {
            if let Some(r) = self.check_rect(pl).and_then(|r| cut(r, view)) {
                let key = if self.items[pl.0].n == 0 { f } else { f + 1 };
                out.push((r, key));
            }
        }
        if self.mode == Mode::Map {
            for (i, r) in self.map.tool_rects().into_iter().enumerate() {
                out.push((r, f + 2 + i));
            }
        }
        out
    }

    /// The gamepad cursor's targets: the filter, the items and their
    /// buttons in the view, the map pane's tools in map mode.
    pub fn cursor_targets(&self) -> Vec<Rect> {
        let view = self.layout.list.view();
        let mut out: Vec<Rect> = self.layout.filter.iter().map(|b| b.rect).collect();
        for pl in self.placements() {
            out.extend(cut(self.item_rect(pl), view));
            out.extend(self.check_rect(pl).and_then(|r| cut(r, view)));
        }
        if self.mode == Mode::Map {
            out.extend(self.map.tool_rects());
        }
        out
    }

    /// The tab (2): the left frame with its header and corner animation,
    /// the list, the filter, then the right pane.
    pub fn draw(&self, ctx: &mut Ctx, s: &mut Scene) -> io::Result<()> {
        let l = &self.layout;
        frame(ctx, s, "pda tasks left", &l.left_frame)?;
        line(ctx, s, "pda tasks header", &l.header)?;
        let a = &l.anim;
        if let Some(t) = &a.placed.desc.texture {
            let (w, h) = a.frame_size;
            let r = Rect::new(a.placed.rect.x, a.placed.rect.y, w, h);
            let desc = picture_desc(&t.name, r, Some(a.frame_rect(self.anim.frame)), t.color);
            ctx.picture(s, "pda tasks anim", &desc, r, 0.0, 0, false, None)?;
        }
        self.draw_items(ctx, s)?;
        let shown = self.bar_shown(View::List);
        bar(ctx, s, "pda tasks list bar", &l.list, &self.list, shown)?;
        for (i, b) in l.filter.iter().enumerate() {
            let (mut tb, font) = TextBox::of_static(&b.desc, b.rect);
            tb.align = (b.desc.text.as_ref())
                .and_then(|t| t.align)
                .unwrap_or(HAlign::Centre);
            tb.vert_align = VAlign::Centre;
            tb.complex = false;
            let look = if i == self.filter {
                "t"
            } else if self.filter_over[i] {
                "h"
            } else {
                "e"
            };
            tb.color = dialog::look_color(&b.desc, look, tb.color);
            if let Some(key) = b.desc.text.as_ref().and_then(|t| t.key.as_deref()) {
                let layer = format!("pda tasks filter {i}");
                ctx.text(s, &layer, &ctx.data.text(key), &tb, font)?;
            }
        }
        match self.mode {
            Mode::Map => self.map.draw(ctx, s),
            Mode::Description => self.draw_description(ctx, s),
        }
    }

    /// The list's items (3.3, 3.4) clipped to its view.
    fn draw_items(&self, ctx: &mut Ctx, s: &mut Scene) -> io::Result<()> {
        let view = self.layout.list.view();
        let start = s.sprites.len();
        for pl in self.placements() {
            if cut(self.item_rect(pl), view).is_none() {
                continue;
            }
            let (i, x, y) = pl;
            let item = &self.items[i];
            let layer = format!("pda tasks item {i}");
            match &item.kind {
                Kind::Task(t) => self.draw_task(ctx, s, &layer, item, t, (x, y))?,
                Kind::Objective(o) => self.draw_objective(ctx, s, &layer, item, o, (x, y))?,
            }
        }
        s.clip_from(start, pixels(view, ctx.scale()));
        Ok(())
    }

    fn draw_task(
        &self,
        ctx: &mut Ctx,
        s: &mut Scene,
        layer: &str,
        item: &Item,
        t: &TaskItem,
        (x, y): (f32, f32),
    ) -> io::Result<()> {
        let d = &self.layout.task_item;
        // 3.3 step 1: the icon stretched into the picture, clipped to it.
        // An icon without a texture draws nothing: what the original shows
        // is unestablished (3.3).
        if !t.icon.texture.is_empty() {
            let r = d.image.window.absolute(x, y);
            let [ix, iy, iw, ih] = t.icon.rect;
            let texture = cp1251::decode(&t.icon.texture);
            let tr = (iw > 0.0 && ih > 0.0).then(|| Rect::new(ix, iy, iw, ih));
            let mut desc = picture_desc(&texture, r, tr, Color::WHITE);
            desc.stretch = true;
            ctx.picture(s, &format!("{layer} image"), &desc, r, 0.0, 0, false, None)?;
        }
        let c = d.caption.window.absolute(x, y);
        let caption = Rect::new(c.x, c.y, c.width, t.caption_height);
        let layer_of = |part: &str| format!("{layer} {part}");
        text(
            ctx,
            s,
            &layer_of("caption"),
            &d.caption,
            caption,
            &t.title,
            None,
        )?;
        let w = &d.caption_time.window;
        let time = Rect::new(x + w.x, y + t.time_y, w.width, w.height);
        let received = encode(&t.received);
        text(
            ctx,
            s,
            &layer_of("time"),
            &d.caption_time,
            time,
            &received,
            None,
        )?;
        if let Some(ry) = t.rem_y {
            let w = &d.rem_time.window;
            let r = Rect::new(x + w.x, y + ry, w.width, w.height);
            let remaining = encode(&t.remaining);
            text(
                ctx,
                s,
                &layer_of("remaining"),
                &d.rem_time,
                r,
                &remaining,
                None,
            )?;
        }
        let base = if t.seen == Mode::Map {
            SHOW_TEXT
        } else {
            SHOW_MAP
        };
        let look = check_look(t.checked, item.check_over);
        let at = d.switch.desc.window.absolute(x, y);
        let id = format!("{base}_{look}");
        ctx.part(
            s,
            &layer_of("switch"),
            &id,
            (at.x, at.y),
            None,
            Color::WHITE,
        )
    }

    fn draw_objective(
        &self,
        ctx: &mut Ctx,
        s: &mut Scene,
        layer: &str,
        item: &Item,
        o: &ObjectiveItem,
        (x, y): (f32, f32),
    ) -> io::Result<()> {
        let d = &self.layout.objective_item;
        let state = match o.state {
            FAIL => 0,
            COMPLETED => 2,
            _ => 1,
        };
        let layer_of = |part: &str| format!("{layer} {part}");
        let r = d.state_image.window.absolute(x, y);
        let mut desc = d.state_image.clone();
        desc.texture = picture_desc(STATE_TEXTURES[state], r, None, Color::WHITE).texture;
        ctx.picture(s, &layer_of("state"), &desc, r, 0.0, 0, false, None)?;
        let r = d.description.window.absolute(x, y);
        let r = Rect::new(r.x, r.y, r.width, o.text_height);
        text(
            ctx,
            s,
            &layer_of("text"),
            &d.description,
            r,
            &o.text,
            Some(o.color),
        )?;
        if o.active {
            let r = d.active_image.window.absolute(x, y);
            let c = Some(o.active_color);
            ctx.picture(s, &layer_of("active"), &d.active_image, r, 0.0, 0, false, c)?;
        }
        if o.show_shown
            && let Some(base) = &d.show_descr.base
        {
            let look = check_look(o.show_checked, item.check_over);
            let at = d.show_descr.desc.window.absolute(x, y);
            let id = format!("{base}_{look}");
            ctx.part(s, &layer_of("show"), &id, (at.x, at.y), None, Color::WHITE)?;
        }
        Ok(())
    }

    /// The description view (1, 7): its frame, header line and articles.
    fn draw_description(&self, ctx: &mut Ctx, s: &mut Scene) -> io::Result<()> {
        let l = &self.layout;
        frame(ctx, s, "pda tasks descr", &l.descr_frame)?;
        line(ctx, s, "pda tasks descr header", &l.descr_header)?;
        let list = &l.descr_list;
        let view = list.view();
        let heights: Vec<f32> = self.articles.iter().map(|a| a.height).collect();
        let (at, _) = list.desc.layout(&heights);
        let d = &l.article_item;
        let start = s.sprites.len();
        for (i, (a, (x, y))) in self.articles.iter().zip(at).enumerate() {
            let (x, y) = (list.rect.x + x, list.rect.y + y - self.descr.pos as f32);
            if cut(Rect::new(x, y, d.width, a.height), view).is_none() {
                continue;
            }
            let layer = format!("pda tasks article {i}");
            if let Some((texture, tr)) = &a.picture {
                let r = Rect::new(x + a.image.x, y + a.image.y, a.image.width, a.image.height);
                let mut desc = picture_desc(texture, r, Some(*tr), Color::WHITE);
                desc.stretch = d.image.stretch;
                ctx.picture(s, &format!("{layer} image"), &desc, r, 0.0, 0, false, None)?;
            }
            let w = &d.text.window;
            let r = Rect::new(x + w.x, y + a.text_y, w.width, a.text_height);
            text(ctx, s, &format!("{layer} text"), &d.text, r, &a.text, None)?;
        }
        s.clip_from(start, pixels(view, ctx.scale()));
        let shown = self.bar_shown(View::Articles);
        bar(ctx, s, "pda tasks descr bar", list, &self.descr, shown)
    }

    /// What tests observe.
    pub fn state(&self) -> TasksState {
        let items = (self.placements().into_iter())
            .map(|pl| self.item_state(pl))
            .collect();
        TasksState {
            filter: self.filter,
            mode: self.mode,
            items,
            list_scroll: scroll_state(&self.list),
            articles: (self.articles.iter())
                .map(|a| ArticleState {
                    id: a.id.clone(),
                    image: [a.image.x, a.image.y, a.image.width, a.image.height],
                    text: cp1251::decode(&a.text),
                    text_y: a.text_y,
                    height: a.height,
                })
                .collect(),
            descr_scroll: scroll_state(&self.descr),
            anim_frame: self.anim.frame,
            map: self.map.state(),
        }
    }

    fn item_state(&self, pl: super::Placement) -> ItemState {
        let item = &self.items[pl.0];
        let r = self.item_rect(pl);
        let id = item.task.borrow().id.as_deref().map(cp1251::decode);
        let mut st = ItemState {
            task: id.unwrap_or_default(),
            objective: item.n,
            rect: [r.x, r.y, r.width, r.height],
            pressed: item.button.state != ButtonState::Idle,
            ..ItemState::default()
        };
        match &item.kind {
            Kind::Task(t) => {
                st.text = cp1251::decode(&t.title);
                st.time = Some(t.received.clone());
                st.time_y = Some(t.time_y);
                st.remaining = t.rem_y.map(|_| t.remaining.clone());
                st.remaining_y = t.rem_y;
                let base = if t.seen == Mode::Map {
                    SHOW_TEXT
                } else {
                    SHOW_MAP
                };
                st.button = Some(base.to_owned());
                st.checked = t.checked;
            }
            Kind::Objective(o) => {
                st.text = cp1251::decode(&o.text);
                st.state = Some(o.state);
                st.color = Some([o.color.r, o.color.g, o.color.b, o.color.a]);
                st.active = o.active;
                st.active_alpha = o.active_color.a;
                let base = &self.layout.objective_item.show_descr.base;
                st.button = o.show_shown.then(|| base.clone().unwrap_or_default());
                st.checked = o.show_checked;
            }
        }
        st
    }
}

fn scroll_state(b: &Bar) -> [i32; 4] {
    [b.pos, b.max, b.page(), b.step()]
}

/// A check button's look (pda-controls.md 4): checked `t`, under the
/// cursor `h`, else `e`.
fn check_look(checked: bool, over: bool) -> &'static str {
    if checked {
        "t"
    } else if over {
        "h"
    } else {
        "e"
    }
}

/// A static's text `bytes` in `rect`, in `color` when given.
fn text(
    ctx: &mut Ctx,
    s: &mut Scene,
    layer: &str,
    desc: &StaticDesc,
    rect: Rect,
    bytes: &[u8],
    color: Option<Color>,
) -> io::Result<()> {
    if bytes.is_empty() {
        return Ok(());
    }
    let (mut b, font) = TextBox::of_static(desc, rect);
    if let Some(c) = color {
        b.color = c;
    }
    ctx.text(s, layer, bytes, &b, font)
}

/// A static at its place: its picture, then its text's translation.
fn placed(ctx: &mut Ctx, s: &mut Scene, layer: &str, p: &Placed) -> io::Result<()> {
    ctx.picture(s, layer, &p.desc, p.rect, 0.0, 0, false, None)?;
    if let Some(key) = p.desc.text.as_ref().and_then(|t| t.key.as_deref()) {
        let bytes = ctx.data.text(key);
        text(
            ctx,
            s,
            &format!("{layer} text"),
            &p.desc,
            p.rect,
            &bytes,
            None,
        )?;
    }
    Ok(())
}

/// A frame window (PD-2 2) with its `auto_static` children and title.
fn frame(ctx: &mut Ctx, s: &mut Scene, layer: &str, f: &layout::FrameDesc) -> io::Result<()> {
    if let Some(base) = &f.base {
        ctx.frame_window(s, layer, base, f.rect)?;
    }
    for (i, p) in f.statics.iter().enumerate() {
        placed(ctx, s, &format!("{layer} static {i}"), p)?;
    }
    if let Some(t) = &f.title {
        placed(ctx, s, &format!("{layer} title"), t)?;
    }
    Ok(())
}

/// A frame line (PD-2 3) and its title.
fn line(ctx: &mut Ctx, s: &mut Scene, layer: &str, l: &layout::LineDesc) -> io::Result<()> {
    if let Some(base) = &l.base {
        let r = l.rect;
        ctx.frame_line_colored(s, layer, base, (r.x, r.y), r.width, l.color)?;
    }
    if let Some(t) = &l.title {
        placed(ctx, s, &format!("{layer} title"), t)?;
    }
    Ok(())
}

/// A scroll view's bar while shown (PD-2 11): the track and the box
/// stretched, the arrows at their elements' sizes.
fn bar(
    ctx: &mut Ctx,
    s: &mut Scene,
    layer: &str,
    l: &ListDesc,
    b: &Bar,
    shown: bool,
) -> io::Result<()> {
    if !shown {
        return Ok(());
    }
    let r = l.bar();
    let p = &l.profile;
    ctx.part_stretched(s, layer, &p.track, r)?;
    let boxed = Rect::new(r.x, r.y + b.box_start(), r.width, b.box_length());
    ctx.part_stretched(s, layer, &p.thumb, boxed)?;
    let (uw, uh) = l.up_arrow;
    ctx.part_stretched(s, layer, &p.up, Rect::new(r.x, r.y, uw, uh))?;
    let (dw, dh) = l.down_arrow;
    let down = Rect::new(r.x, r.y + b.length - b.t, dw, dh);
    ctx.part_stretched(s, layer, &p.down, down)
}

/// A list item as tests see it.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ItemState {
    pub task: String,
    pub objective: usize,
    /// Absolute, scrolled.
    pub rect: [f32; 4],
    pub pressed: bool,
    /// The title or the description, translated.
    pub text: String,
    pub time: Option<String>,
    /// `caption_time`'s and `rem_time`'s y relative to the item.
    pub time_y: Option<f32>,
    pub remaining: Option<String>,
    pub remaining_y: Option<f32>,
    /// The objective's state when filled, and its text colour.
    pub state: Option<i32>,
    pub color: Option<[u8; 4]>,
    pub active: bool,
    pub active_alpha: u8,
    /// The check button's picture base while shown.
    pub button: Option<String>,
    pub checked: bool,
}

/// An article item as tests see it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ArticleState {
    pub id: String,
    /// The picture's rectangle relative to the item.
    pub image: [f32; 4],
    pub text: String,
    pub text_y: f32,
    pub height: f32,
}

/// The tab as tests see it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TasksState {
    pub filter: usize,
    pub mode: Mode,
    pub items: Vec<ItemState>,
    /// The list's bar: position, maximum, page, step.
    pub list_scroll: [i32; 4],
    pub articles: Vec<ArticleState>,
    pub descr_scroll: [i32; 4],
    pub anim_frame: i64,
    pub map: MapState,
}
