// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The PDA's statistics tab (docs/behavior/pda-statistics.md, cited by
//! section): `actor_statistic.xml` read when the window is built (2), the
//! filling each time the tab is shown (3): the player panel (3.2), the name
//! title (3.3), the master list of `master_part` rows with their values
//! (4, 7), selecting a row (5) and its detail list (6).
//!
//! **Serving.** Filling and selecting read and change the player's
//! statistics (7: missing sections are created), which the level holds; the
//! tab queues them ([`StatisticsWindow::pending`]) and the app serves the
//! queue in order with the player's record and sections
//! ([`StatisticsWindow::serve`]) after each part of the frame that can
//! switch tabs or press a row, before drawing.
//!
//! **Input.** A left press on a row selects it (5); the wheel, a drag over
//! a list and its scroll bar scroll the lists (options-screens.md 4.7,
//! 4.8). Touch and the gamepad reach them as the mouse, as everywhere in
//! the window ([`super`]). No key acts on the tab (5).
//!
//! **What waits**: a `reputation` row and its community relations
//! (character-ratings.md 4) are faked, its value empty and its detail list
//! without rows (#2013); the shipped file has neither (8).

use std::io;

use serde::Serialize;

use super::animated::Animated;
use super::scroll::{ScrollView, ViewLayout};
use crate::core::ui::load_ui_file;
use crate::core::vfs::Vfs;
use crate::data::{GameData, encode};
use crate::dialog::{self, Ev};
use crate::draw::{Ctx, pixels};
use crate::scene::Scene;
use crate::script::relations::StatisticsSection;
use crate::talk_window::layout::{FrameLine, PanelLayout, Placed};
use crate::talk_window::{self, Character, Measure, Panel, draw_static};
use volya_engine_formats::cp1251;
use volya_engine_formats::text::font::UiFont;
use volya_engine_formats::ui::layout::{Rect, StaticDesc, WindowDesc, require};
use volya_engine_formats::ui::{Color, ColorDefs, Resolution, int_attr};
use volya_engine_formats::xml::{Document, Element};

/// The tab's layout file (2; no `_16` variant) and the player panel's.
pub const FILE: &str = "actor_statistic.xml";
pub const PANEL_FILE: &str = "pda_dialog_character.xml";
/// The element holding the rows' descriptions (4.1, 6).
pub const ROWS: &str = "actor_stats_wnd";
/// The row ids with their own rules (4.1, 5, 6).
pub const FOO: &str = "foo";
pub const TOTAL: &str = "total";
pub const REPUTATION: &str = "reputation";
/// A detail row's element without its own (6 step 2).
pub const DETAIL_DEFAULT: &str = "detail_part_def";
/// The detail list's caption's prefix (6 step 4) and the community
/// relations' caption (6 step 3).
pub const CAPTION_PREFIX: &str = "st_detail_list_for_";
pub const COMMUNITY_RELATIONS: &str = "st_detail_list_for_community_relations";
/// A detail row is at least this taller than its caption's bottom (6).
const DETAIL_GAP: f32 = 3.0;

fn invalid(m: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, m.into())
}

/// A row's static (4.1, 6): read from the row's element, with the
/// highlight colour of `highlight_text` (4.3).
#[derive(Clone, Debug, PartialEq)]
pub struct RowStatic {
    pub desc: StaticDesc,
    pub highlight: Option<Color>,
}

impl RowStatic {
    fn read(e: &Element, colors: &ColorDefs) -> io::Result<Self> {
        let c = |name: &str| int_attr(e, name, 255).clamp(0, 255) as u8;
        Ok(Self {
            desc: StaticDesc::read(e, colors)?,
            highlight: (int_attr(e, "highlight_text", 0) != 0)
                .then(|| Color::rgba(c("hR"), c("hG"), c("hB"), c("hA"))),
        })
    }

    /// Child `name` of row element `e`, required: a missing one fails a
    /// check (4.1, 6).
    fn child(e: &Element, name: &str, colors: &ColorDefs) -> io::Result<Self> {
        let c = e
            .child(name)
            .ok_or_else(|| invalid(format!("{FILE}: XML node not found: {}:{name}", e.name)))?;
        Self::read(c, colors)
    }
}

/// The `auto_static` children of row element `e`'s `auto` (4.1).
fn autos(e: &Element, colors: &ColorDefs) -> io::Result<Vec<StaticDesc>> {
    (e.child("auto").into_iter())
        .flat_map(|a| a.children_named("auto_static"))
        .map(|s| StaticDesc::read(s, colors))
        .collect()
}

/// What the tab reads when the window is built (2), at absolute
/// rectangles, and the kept document the rows are read from (4.1, 6).
#[derive(Clone, Debug, PartialEq)]
pub struct StatisticsLayout {
    /// `main_wnd`: the tab's window.
    pub tab: Rect,
    pub chicon_frame: Placed,
    pub chicon_line: FrameLine,
    /// `a_static`, attached to `chicon_frame_line`.
    pub anim: Animated,
    pub info_frame: Placed,
    pub info_line: FrameLine,
    pub detail_list: ViewLayout,
    pub master_list: ViewLayout,
    pub character_info: Placed,
    pub panel: PanelLayout,
    /// The `right_auto_static` group (→ `chicon_frame_window`) and the
    /// `left_auto_static` group (→ `info_frame_window`).
    pub right_auto: Vec<Placed>,
    pub left_auto: Vec<Placed>,
    pub doc: Document,
}

impl StatisticsLayout {
    /// Loads the tab's files, the tab's window under the background at
    /// `origin` (pda-window.md 2.1).
    pub fn load(
        tree: &dyn Vfs,
        data: &GameData,
        resolution: Resolution,
        origin: Rect,
    ) -> io::Result<Self> {
        let doc = load_ui_file(tree, &data.aliases, FILE, resolution)?;
        let panel = load_ui_file(tree, &data.aliases, PANEL_FILE, resolution)?;
        let scroll = load_ui_file(tree, &data.aliases, "scroll_bar.xml", resolution)?;
        Self::read(doc, &panel, &scroll, &data.colors, origin)
    }

    /// Reads the elements in the construction's order (2).
    pub fn read(
        doc: Document,
        panel: &Document,
        scroll: &Document,
        colors: &ColorDefs,
        origin: Rect,
    ) -> io::Result<Self> {
        let at = |name: &str, parent: Rect| -> io::Result<Placed> {
            let desc = StaticDesc::read(require(&doc, name, 0)?, colors)?;
            let rect = desc.window.absolute(parent.x, parent.y);
            Ok(Placed { desc, rect })
        };
        let tab =
            (WindowDesc::read(require(&doc, "main_wnd", 0)?, colors)?).absolute(origin.x, origin.y);
        let chicon_frame = at("chicon_frame_window", tab)?;
        let chicon_line = FrameLine::read(
            require(&doc, "chicon_frame_line", 0)?,
            colors,
            chicon_frame.rect,
        )?;
        let anim = Animated::read(require(&doc, "a_static", 0)?, colors, chicon_line.rect)?;
        let info_frame = at("info_frame_window", tab)?;
        let info_line = FrameLine::read(
            require(&doc, "info_frame_line", 0)?,
            colors,
            info_frame.rect,
        )?;
        let list = |name: &str, parent: Rect| {
            ViewLayout::read(require(&doc, name, 0)?, colors, parent, scroll)
        };
        let detail_list = list("detail_list", info_frame.rect)?;
        let master_list = list("master_list", chicon_frame.rect)?;
        let character_info = at("character_info", chicon_frame.rect)?;
        let panel = PanelLayout::read(
            panel,
            colors,
            scroll,
            &character_info.desc,
            character_info.rect,
        )?;
        let group = |name: &str, parent: Rect| -> io::Result<Vec<Placed>> {
            (doc.root().into_iter().flat_map(|r| r.children_named(name)))
                .map(|e| {
                    let desc = StaticDesc::read(e, colors)?;
                    let rect = desc.window.absolute(parent.x, parent.y);
                    Ok(Placed { desc, rect })
                })
                .collect()
        };
        let right_auto = group("right_auto_static", chicon_frame.rect)?;
        let left_auto = group("left_auto_static", info_frame.rect)?;
        Ok(Self {
            tab,
            chicon_frame,
            chicon_line,
            anim,
            info_frame,
            info_line,
            detail_list,
            master_list,
            character_info,
            panel,
            right_auto,
            left_auto,
            doc,
        })
    }

    /// The `master_part` children of `actor_stats_wnd`, in document order.
    fn master_parts(&self) -> io::Result<Vec<&Element>> {
        Ok(require(&self.doc, ROWS, 0)?
            .children_named("master_part")
            .collect())
    }

    /// The detail row element for id `id` (6 step 2).
    fn detail_element(&self, id: &str) -> io::Result<&Element> {
        let own = format!("{ROWS}:detail_part_{id}");
        match self.doc.find(&own, 0) {
            Some(e) => Ok(e),
            None => require(&self.doc, &format!("{ROWS}:{DETAIL_DEFAULT}"), 0),
        }
    }

    /// Every texture id the tab draws and its string keys, for checks.
    pub fn references(&self) -> (Vec<String>, Vec<String>) {
        let mut textures = Vec::new();
        for f in [&self.chicon_frame, &self.info_frame] {
            if let Some(t) = &f.desc.texture {
                let parts = ["lt", "t", "rt", "l", "back", "r", "lb", "b", "rb"];
                textures.extend(parts.map(|p| format!("{}_{p}", t.name)));
            }
        }
        for line in [&self.chicon_line, &self.info_line] {
            if let Some(t) = &line.desc.texture {
                textures.extend(["b", "back", "e"].map(|p| format!("{}_{p}", t.name)));
            }
        }
        let mut strings: Vec<String> = Vec::new();
        let mut key = |d: &StaticDesc| strings.extend(d.text.iter().flat_map(|t| t.key.clone()));
        for p in [
            &self.info_line.title,
            &self.chicon_line.title,
            &self.panel.rank_caption,
            &self.panel.community_caption,
            &self.panel.reputation_caption,
        ]
        .into_iter()
        .flatten()
        {
            key(&p.desc);
        }
        for e in self.master_parts().unwrap_or_default() {
            if let Some(c) = e.child("text_1").and_then(|c| c.child("text")) {
                strings.extend(c.value().filter(|v| !v.is_empty()).map(str::to_owned));
            }
            if let Some(id) = e.attr("id").filter(|&id| id != FOO && id != TOTAL) {
                strings.push(format!("{CAPTION_PREFIX}{id}"));
            }
        }
        textures.sort();
        textures.dedup();
        strings.sort();
        strings.dedup();
        (textures, strings)
    }
}

/// A header row of the master list (4.1).
#[derive(Clone, Debug, PartialEq)]
struct HeaderRow {
    id: String,
    width: f32,
    height: f32,
    caption: RowStatic,
    value: RowStatic,
    autos: Vec<StaticDesc>,
    /// The caption's text alpha as read (4.1).
    normal_alpha: u8,
    /// The value's text, `None` for the layout's (4.1 step 3: `foo`).
    value_text: Option<String>,
    selected: bool,
}

/// A detail row (6).
#[derive(Clone, Debug, PartialEq)]
struct DetailRow {
    width: f32,
    height: f32,
    /// `text_0` … `text_3` and their texts.
    statics: [RowStatic; 4],
    texts: [String; 4],
    /// `text_1`'s height after its layout.
    caption_height: f32,
    autos: Vec<StaticDesc>,
}

/// The player as the tab reads it (3, 7): the panel's character and the
/// player's statistics sections, in their order.
pub struct StatisticsPlayer<'a> {
    pub character: Character,
    pub sections: &'a mut Vec<StatisticsSection>,
}

/// What the tab does when served, queued in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    /// The filling of 3.1.
    Fill,
    /// Selecting master row *i* (5).
    Select(usize),
}

/// The tab's window.
pub struct StatisticsWindow {
    layout: StatisticsLayout,
    measure: Measure,
    pending: Vec<Op>,
    panel: Panel,
    /// `chicon_frame_line`'s title: the player's name (3.3).
    name: Option<String>,
    /// `info_frame_line`'s title once a detail list was built (6).
    detail_title: Option<String>,
    rows: Vec<HeaderRow>,
    details: Vec<DetailRow>,
    master_view: ScrollView,
    detail_view: ScrollView,
    /// The last repeat of a held arrow, shared by the bars
    /// (options-screens.md 4.8).
    last_repeat: u64,
}

impl StatisticsWindow {
    /// The tab of a level, its texts measured in `fonts`, under the
    /// background at `origin`.
    pub fn load(
        tree: &dyn Vfs,
        data: &GameData,
        resolution: Resolution,
        fonts: &volya_engine_core::text::Fonts,
        origin: Rect,
    ) -> io::Result<Self> {
        let layout = StatisticsLayout::load(tree, data, resolution, origin)?;
        Ok(Self::new(
            layout,
            talk_window::measure(data, resolution, fonts),
        ))
    }

    pub fn new(layout: StatisticsLayout, measure: Measure) -> Self {
        Self {
            master_view: ScrollView::default(),
            detail_view: ScrollView::default(),
            last_repeat: 0,
            layout,
            measure,
            pending: Vec::new(),
            panel: Panel::default(),
            name: None,
            detail_title: None,
            rows: Vec::new(),
            details: Vec::new(),
        }
    }

    pub fn layout(&self) -> &StatisticsLayout {
        &self.layout
    }

    /// The tab's window is shown (3.1): it is filled.
    pub fn show(&mut self) {
        self.pending.push(Op::Fill);
    }

    /// Whether work waits for [`StatisticsWindow::serve`].
    pub fn pending(&self) -> bool {
        !self.pending.is_empty()
    }

    /// Does the queued work in order with `player` (3.1, 5).
    pub fn serve(&mut self, data: &GameData, player: &mut StatisticsPlayer) -> io::Result<()> {
        for op in std::mem::take(&mut self.pending) {
            match op {
                Op::Fill => {
                    self.panel.fill(data, &player.character);
                    self.name = Some(player.character.name.clone());
                    self.build_master(data, player.sections)?;
                }
                Op::Select(i) => self.select(data, i, player.sections)?,
            }
        }
        Ok(())
    }

    /// Builds the master list (4.1).
    fn build_master(
        &mut self,
        data: &GameData,
        sections: &mut Vec<StatisticsSection>,
    ) -> io::Result<()> {
        self.rows.clear();
        let colors = &data.colors;
        let parts: Vec<Element> = self.layout.master_parts()?.into_iter().cloned().collect();
        for e in &parts {
            let window = WindowDesc::read(e, colors)?;
            let caption = RowStatic::child(e, "text_1", colors)?;
            let value = RowStatic::child(e, "text_2", colors)?;
            let id = e.attr("id").unwrap_or_default().to_owned();
            let value_text = match id.as_str() {
                FOO => None,
                // #2013: character-ratings.md 4 faked.
                REPUTATION => Some(String::new()),
                _ => {
                    let p = points(&id, sections);
                    Some(if p == -1 {
                        String::new()
                    } else {
                        data.strings.get(&p.to_string()).to_owned()
                    })
                }
            };
            let normal_alpha = caption.desc.text.as_ref().map_or(255, |t| t.color.a);
            self.rows.push(HeaderRow {
                id,
                width: window.width,
                height: window.height,
                caption,
                value,
                autos: autos(e, colors)?,
                normal_alpha,
                value_text,
                selected: false,
            });
        }
        self.master_view.to_start();
        // 4.1 step 4: the second row; with fewer, none (unestablished,
        // believed).
        if self.rows.len() >= 2 {
            self.select(data, 1, sections)?;
        }
        Ok(())
    }

    /// Selects master row `i` (5): every row told whether it is the
    /// selected one, the selected row's detail list built.
    fn select(
        &mut self,
        data: &GameData,
        i: usize,
        sections: &mut Vec<StatisticsSection>,
    ) -> io::Result<()> {
        if !self.layout.master_list.desc.can_select || i >= self.rows.len() {
            return Ok(());
        }
        for (j, r) in self.rows.iter_mut().enumerate() {
            r.selected = j == i;
        }
        let id = self.rows[i].id.clone();
        self.build_details(data, &id, sections)
    }

    /// Builds the detail list of row id `id` (6).
    fn build_details(
        &mut self,
        data: &GameData,
        id: &str,
        sections: &mut Vec<StatisticsSection>,
    ) -> io::Result<()> {
        self.details.clear();
        self.detail_view.to_start();
        let e = self.layout.detail_element(id)?.clone();
        let colors = &data.colors;
        let text = |s: &str| data.strings.get(s).to_owned();
        if id == REPUTATION {
            // #2013: the community relations of character-ratings.md 4.
            self.detail_title = Some(text(COMMUNITY_RELATIONS));
        } else {
            self.detail_title = Some(text(&format!("{CAPTION_PREFIX}{id}")));
            let section = section(id, sections);
            for (n, d) in section.details.iter().enumerate() {
                let window = WindowDesc::read(&e, colors)?;
                let statics = ["text_0", "text_1", "text_2", "text_3"]
                    .map(|name| RowStatic::child(&e, name, colors));
                let [s0, s1, s2, s3] = statics;
                let statics = [s0?, s1?, s2?, s3?];
                let key = text(&cp1251::decode(&d.key));
                let caption = text(&key);
                let (value, points) = if d.text.is_empty() {
                    (text(&format!("x{}", d.count)), text(&d.points.to_string()))
                } else {
                    (text(&cp1251::decode(&d.text)), String::new())
                };
                let c = &statics[1].desc;
                let font = c
                    .text
                    .as_ref()
                    .and_then(|t| t.font)
                    .unwrap_or(UiFont::DEFAULT);
                let caption_height =
                    (self.measure)(font, &encode(&caption), c.window.width, c.text_complex());
                let height = window.height.max(c.window.y + caption_height + DETAIL_GAP);
                self.details.push(DetailRow {
                    width: window.width,
                    height,
                    statics,
                    texts: [format!("{n}."), caption, value, points],
                    caption_height,
                    autos: autos(&e, colors)?,
                });
            }
        }
        Ok(())
    }

    /// The master list (`true`) or the detail list: its layout, state and
    /// content height.
    fn list(&self, master: bool) -> (&ViewLayout, &ScrollView, f32) {
        let (l, v) = if master {
            (&self.layout.master_list, &self.master_view)
        } else {
            (&self.layout.detail_list, &self.detail_view)
        };
        let (_, content) = l.desc.layout(&self.heights(master));
        (l, v, content)
    }

    fn heights(&self, master: bool) -> Vec<f32> {
        if master {
            self.rows.iter().map(|r| r.height).collect()
        } else {
            self.details.iter().map(|r| r.height).collect()
        }
    }

    /// Runs `f` on a list's layout, state and content height.
    fn with_view<R>(
        &mut self,
        master: bool,
        f: impl FnOnce(&ViewLayout, &mut ScrollView, f32) -> R,
    ) -> R {
        let (_, _, content) = self.list(master);
        let (l, v) = if master {
            (&self.layout.master_list, &mut self.master_view)
        } else {
            (&self.layout.detail_list, &mut self.detail_view)
        };
        f(l, v, content)
    }

    /// Row `i`'s top-left, absolute and scrolled.
    fn row_origin(&self, master: bool, i: usize) -> Option<(f32, f32)> {
        let (l, v, _) = self.list(master);
        let (at, _) = l.desc.layout(&self.heights(master));
        let (x, y) = *at.get(i)?;
        Some((l.rect.x + x, l.rect.y + y - v.pos as f32))
    }

    /// The master row under `p`, within the list's view.
    fn row_at(&self, p: [f32; 2]) -> Option<usize> {
        if !dialog::contains(self.layout.master_list.view(), p) {
            return None;
        }
        (0..self.rows.len()).find(|&i| {
            self.row_origin(true, i).is_some_and(|(x, y)| {
                let r = &self.rows[i];
                dialog::contains(Rect::new(x, y, r.width, r.height), p)
            })
        })
    }

    /// The rectangles the gamepad cursor snaps to: the master rows shown.
    pub fn cursor_targets(&self) -> Vec<Rect> {
        let view = self.layout.master_list.view();
        (0..self.rows.len())
            .filter_map(|i| {
                let (x, y) = self.row_origin(true, i)?;
                let r = Rect::new(x, y, self.rows[i].width, self.rows[i].height);
                talk_window::intersects(r, view).then_some(r)
            })
            .collect()
    }

    /// One event at cursor `cursor`, the previous cursor `before`; returns
    /// whether the tab took it: the lists scroll (options-screens.md 4.7,
    /// 4.8), a left press on a row selects it (5).
    pub fn event(&mut self, e: Ev, before: [f32; 2], cursor: [f32; 2]) -> bool {
        if let Ev::Move(p) = e {
            for m in [true, false] {
                self.with_view(m, |l, v, c| v.moved(l, c, before, p));
            }
            return false;
        }
        let mut taken = false;
        for m in [true, false] {
            taken |= self.with_view(m, |l, v, c| v.event(l, c, e, cursor));
        }
        // 5: a left press on a row other than `total`, not on a bar; a
        // press counted as a double click is not one.
        if let Ev::Press { double: false } = e
            && !taken
            && let Some(i) = self.row_at(cursor)
            && self.rows[i].id != TOTAL
        {
            self.pending.push(Op::Select(i));
        }
        taken
    }

    /// One frame while shown at interface-clock time `now`: the held arrows
    /// repeat (options-screens.md 4.8) on `global_ms`, the animated picture
    /// runs (pda-controls.md 7).
    pub fn update(&mut self, now: u64, held: bool, cursor: [f32; 2], global_ms: u64) {
        self.layout.anim.update(now);
        for m in [true, false] {
            let mut last = self.last_repeat;
            self.with_view(m, |l, v, c| {
                v.held(l, c, held, cursor, global_ms, &mut last)
            });
            self.last_repeat = last;
        }
    }

    /// The tab (2: the attachment order), the cursor at `cursor` for the
    /// captions' highlight (4.3).
    pub fn draw(&self, ctx: &mut Ctx, s: &mut Scene, cursor: [f32; 2]) -> io::Result<()> {
        let l = &self.layout;
        frame(ctx, s, "pda statistics chicon frame", &l.chicon_frame)?;
        line(
            ctx,
            s,
            "pda statistics chicon line",
            &l.chicon_line,
            self.name.as_deref(),
        )?;
        l.anim.draw(ctx, s, "pda statistics anim")?;
        self.draw_master(ctx, s, cursor)?;
        talk_window::draw_panel(ctx, s, &l.panel, &self.panel, "pda statistics panel")?;
        for (i, p) in l.right_auto.iter().enumerate() {
            draw_static(
                ctx,
                s,
                &format!("pda statistics right auto {i}"),
                p,
                None,
                None,
            )?;
        }
        frame(ctx, s, "pda statistics info frame", &l.info_frame)?;
        line(
            ctx,
            s,
            "pda statistics info line",
            &l.info_line,
            self.detail_title.as_deref(),
        )?;
        self.draw_details(ctx, s, cursor)?;
        for (i, p) in l.left_auto.iter().enumerate() {
            draw_static(
                ctx,
                s,
                &format!("pda statistics left auto {i}"),
                p,
                None,
                None,
            )?;
        }
        Ok(())
    }

    fn draw_master(&self, ctx: &mut Ctx, s: &mut Scene, cursor: [f32; 2]) -> io::Result<()> {
        let (list, v, content) = self.list(true);
        let view = list.view();
        let start = s.sprites.len();
        for (i, r) in self.rows.iter().enumerate() {
            let Some((x, y)) = self.row_origin(true, i) else {
                continue;
            };
            if !talk_window::intersects(Rect::new(x, y, r.width, r.height), view) {
                continue;
            }
            let layer = format!("pda statistics master {i}");
            // 4.3: the caption's alpha by the selection.
            let mut caption = r.caption.clone();
            if let Some(t) = &mut caption.desc.text {
                t.color.a = if r.selected { 255 } else { r.normal_alpha };
            }
            row_static(
                ctx,
                s,
                &format!("{layer} caption"),
                &caption,
                (x, y),
                None,
                None,
                cursor,
            )?;
            row_static(
                ctx,
                s,
                &format!("{layer} value"),
                &r.value,
                (x, y),
                r.value_text.as_deref(),
                None,
                cursor,
            )?;
            for (k, a) in r.autos.iter().enumerate() {
                let p = Placed {
                    desc: a.clone(),
                    rect: a.window.absolute(x, y),
                };
                draw_static(ctx, s, &format!("{layer} auto {k}"), &p, None, None)?;
            }
        }
        s.clip_from(start, pixels(view, ctx.scale()));
        v.draw_bar(ctx, s, "pda statistics master bar", list, content)
    }

    fn draw_details(&self, ctx: &mut Ctx, s: &mut Scene, cursor: [f32; 2]) -> io::Result<()> {
        let (list, v, content) = self.list(false);
        let view = list.view();
        let start = s.sprites.len();
        for (i, r) in self.details.iter().enumerate() {
            let Some((x, y)) = self.row_origin(false, i) else {
                continue;
            };
            if !talk_window::intersects(Rect::new(x, y, r.width, r.height), view) {
                continue;
            }
            let layer = format!("pda statistics detail {i}");
            for (k, (st, text)) in r.statics.iter().zip(&r.texts).enumerate() {
                let height = (k == 1).then_some(r.caption_height);
                let layer = format!("{layer} text_{k}");
                row_static(ctx, s, &layer, st, (x, y), Some(text), height, cursor)?;
            }
            for (k, a) in r.autos.iter().enumerate() {
                let p = Placed {
                    desc: a.clone(),
                    rect: a.window.absolute(x, y),
                };
                draw_static(ctx, s, &format!("{layer} auto {k}"), &p, None, None)?;
            }
        }
        s.clip_from(start, pixels(view, ctx.scale()));
        v.draw_bar(ctx, s, "pda statistics detail bar", list, content)
    }

    /// What tests observe.
    pub fn state(&self) -> StatisticsState {
        let text = |r: &HeaderRow| match &r.value_text {
            Some(t) => t.clone(),
            None => r
                .value
                .desc
                .text
                .as_ref()
                .and_then(|t| t.key.clone())
                .unwrap_or_default(),
        };
        StatisticsState {
            name: self.name.clone(),
            rank: self.panel.rank.clone(),
            community: self.panel.community.clone(),
            reputation: self.panel.reputation.clone(),
            detail_title: self.detail_title.clone(),
            rows: (self.rows.iter().enumerate())
                .map(|(i, r)| MasterRowState {
                    id: r.id.clone(),
                    value: text(r),
                    selected: r.selected,
                    alpha: if r.selected { 255 } else { r.normal_alpha },
                    at: self.row_origin(true, i).map_or([0.0; 2], |(x, y)| [x, y]),
                    size: [r.width, r.height],
                })
                .collect(),
            details: (self.details.iter().enumerate())
                .map(|(i, r)| DetailRowState {
                    texts: r.texts.clone(),
                    at: self.row_origin(false, i).map_or([0.0; 2], |(x, y)| [x, y]),
                    height: r.height,
                })
                .collect(),
            master_scroll: self.master_view.pos,
            detail_scroll: self.detail_view.pos,
            anim_frame: self.layout.anim.frame(),
        }
    }
}

/// The points of id `id` (7): its section's sum of count × points, −1 when
/// a detail has a text; `total` the sum over the sections counted. A
/// missing section is created, but not for `total`.
fn points(id: &str, sections: &mut Vec<StatisticsSection>) -> i32 {
    if id == TOTAL {
        let values: Vec<i32> = (sections.iter())
            .map(StatisticsSection::points)
            .filter(|&p| p != -1)
            .collect();
        if values.is_empty() {
            return -1;
        }
        return values.into_iter().fold(0i32, i32::wrapping_add);
    }
    section(id, sections).points()
}

/// The player's section `id`, created empty and appended when missing (6
/// step 4, 7).
fn section<'a>(id: &str, sections: &'a mut Vec<StatisticsSection>) -> &'a StatisticsSection {
    let key = cp1251::encode(id).unwrap_or_else(|| id.as_bytes().to_vec());
    let i = match sections.iter().position(|s| s.key == key) {
        Some(i) => i,
        None => {
            sections.push(StatisticsSection {
                key,
                details: Vec::new(),
            });
            sections.len() - 1
        }
    };
    &sections[i]
}

/// A frame window (pda-controls.md 2): its nine parts.
fn frame(ctx: &mut Ctx, s: &mut Scene, layer: &str, f: &Placed) -> io::Result<()> {
    match &f.desc.texture {
        Some(t) => ctx.frame_window(s, layer, &t.name, f.rect),
        None => Ok(()),
    }
}

/// A frame line (pda-controls.md 3): its band, then its title with `title`
/// in place of the layout's text when set.
fn line(
    ctx: &mut Ctx,
    s: &mut Scene,
    layer: &str,
    l: &FrameLine,
    title: Option<&str>,
) -> io::Result<()> {
    if let Some(t) = &l.desc.texture {
        ctx.frame_line_colored(
            s,
            layer,
            &t.name,
            (l.rect.x, l.rect.y),
            l.rect.width,
            t.color,
        )?;
    }
    match &l.title {
        Some(p) => draw_static(ctx, s, &format!("{layer} title"), p, title, None),
        None => Ok(()),
    }
}

/// A row's static at the row's top-left `at`: `text` in place of the
/// layout's text when given, its height `height` when given (6), in its
/// highlight colour while the cursor is over it and its text is not empty
/// (4.3).
#[allow(clippy::too_many_arguments)]
fn row_static(
    ctx: &mut Ctx,
    s: &mut Scene,
    layer: &str,
    st: &RowStatic,
    at: (f32, f32),
    text: Option<&str>,
    height: Option<f32>,
    cursor: [f32; 2],
) -> io::Result<()> {
    let mut rect = st.desc.window.absolute(at.0, at.1);
    if let Some(h) = height {
        rect.height = h;
    }
    let shown = match text {
        Some(t) => !t.is_empty(),
        None => st
            .desc
            .text
            .as_ref()
            .and_then(|t| t.key.as_ref())
            .is_some_and(|k| !k.is_empty()),
    };
    let color = st
        .highlight
        .filter(|_| shown && dialog::contains(rect, cursor))
        .or_else(|| st.desc.text.as_ref().map(|t| t.color));
    let p = Placed {
        desc: st.desc.clone(),
        rect,
    };
    draw_static(ctx, s, layer, &p, text, color)
}

/// A master row as tests see it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MasterRowState {
    pub id: String,
    /// The value's text (the layout's key when not set).
    pub value: String,
    pub selected: bool,
    /// The caption's text alpha.
    pub alpha: u8,
    /// The row's top-left, absolute and scrolled, and its size.
    pub at: [f32; 2],
    pub size: [f32; 2],
}

/// A detail row as tests see it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DetailRowState {
    pub texts: [String; 4],
    pub at: [f32; 2],
    pub height: f32,
}

/// The tab as tests see it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StatisticsState {
    pub name: Option<String>,
    pub rank: Option<String>,
    pub community: Option<String>,
    pub reputation: Option<String>,
    pub detail_title: Option<String>,
    pub rows: Vec<MasterRowState>,
    pub details: Vec<DetailRowState>,
    pub master_scroll: i32,
    pub detail_scroll: i32,
    pub anim_frame: i64,
}
