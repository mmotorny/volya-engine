// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The PDA's contacts tab (docs/behavior/pda-contacts.md, cited by
//! section): its layout (2.1) and rows (2.2), the reload mark and the
//! reload from the player's PDA (4), the rows' character panels
//! (character-ratings.md 3, [`crate::talk_window`]'s panel), the list and
//! the always empty details pane as scroll views (5, 7;
//! [`super::scroll`]), selecting a row (6) and the animated picture
//! (pda-controls.md 7, [`super::animated`]).
//!
//! What the tab reads of the level comes through a [`ContactsFrame`]: the
//! player's PDA's living-contact list (sound-notifications.md 3.4 and its
//! gaps), and the rows' characters and their standing through a
//! [`ContactWorld`]. The reports that set the reload mark reach the window
//! through [`super::PdaWindow::contacts_changed`].
//!
//! **Input** is the window's mouse (touch and the gamepad drive it, as
//! everywhere in the window): a left press on a row selects it, the wheel,
//! a drag and the scroll bars scroll the views; no key does anything (6.1).
//! While the game is paused the tab is not updated, as the map tab.

use std::io;

use serde::Serialize;

use super::animated::Animated;
use super::layout::Placed;
use super::scroll::{ScrollView, ViewLayout};
use crate::core::ui::load_ui_file;
use crate::core::vfs::Vfs;
use crate::data::GameData;
use crate::dialog::{self, Ev};
use crate::draw::{Ctx, pixels};
use crate::scene::Scene;
use crate::talk_window::layout::{FrameLine, PanelLayout};
use crate::talk_window::{
    Character, Panel, PanelState, Standing, draw_panel, draw_static, update_panels,
};
use volya_engine_formats::ui::layout::{Rect, StaticDesc, require};
use volya_engine_formats::ui::{ColorDefs, Resolution};
use volya_engine_formats::xml::Document;

/// The tab's layout file (2.1) and the rows' (2.2).
pub const FILE: &str = "pda_contacts_new.xml";
pub const ROW_FILE: &str = "pda_character.xml";
/// A row's height (2.2).
pub const ROW_HEIGHT: f32 = 85.0;
/// The PDA's inventory slot (player-state.md 3.3).
pub const PDA_SLOT: usize = 7;

fn invalid(m: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, m.into())
}

/// A row's elements (2.2), relative to the row.
#[derive(Clone, Debug, PartialEq)]
pub struct RowLayout {
    /// The character panel at (0, 0), as large as the row.
    pub panel: PanelLayout,
    /// `mask_frame_window`, when the file has it.
    pub mask: Option<StaticDesc>,
    /// `pda_char_auto_statics`' `auto_static` children: the online mark
    /// and the separator in the shipped file (8).
    pub statics: Vec<StaticDesc>,
}

/// What the tab reads (2.1), each element at its absolute rectangle.
#[derive(Clone, Debug, PartialEq)]
pub struct ContactsLayout {
    /// `main_wnd`: the tab's own rectangle.
    pub tab: Rect,
    pub left_frame: Placed,
    pub left_line: FrameLine,
    pub right_frame: Placed,
    pub right_line: FrameLine,
    /// `list`: the contact list.
    pub list: ViewLayout,
    /// `detail_list`: the details pane.
    pub details: ViewLayout,
    pub anim: Animated,
    /// The `left_auto_static` and `right_auto_static` groups.
    pub left_statics: Vec<Placed>,
    pub right_statics: Vec<Placed>,
    pub row: RowLayout,
}

impl ContactsLayout {
    /// Reads `doc` (`pda_contacts_new.xml`) with the tab attached to the
    /// PDA background at `parent`, the rows' `row` (`pda_character.xml`)
    /// and the scroll bars' `scroll` (`scroll_bar.xml`).
    pub fn read(
        doc: &Document,
        row: &Document,
        scroll: &Document,
        colors: &ColorDefs,
        parent: Rect,
    ) -> io::Result<Self> {
        let placed = |name: &str, i: usize, p: Rect| -> io::Result<Placed> {
            let desc = StaticDesc::read(require(doc, name, i)?, colors)?;
            let rect = desc.window.absolute(p.x, p.y);
            Ok(Placed { desc, rect })
        };
        let tab = StaticDesc::read(require(doc, "main_wnd", 0)?, colors)?
            .window
            .absolute(parent.x, parent.y);
        let left_frame = placed("left_frame_window", 0, tab)?;
        let line = |name: &str, p: Rect| FrameLine::read(require(doc, name, 0)?, colors, p);
        let left_line = line("left_frame_line", left_frame.rect)?;
        let right_frame = placed("right_frame_window", 0, tab)?;
        let right_line = line("right_frame_line", right_frame.rect)?;
        let anim = Animated::read(require(doc, "a_static", 0)?, colors, left_line.rect)?;
        let view =
            |name: &str, p: Rect| ViewLayout::read(require(doc, name, 0)?, colors, p, scroll);
        let list = view("list", left_frame.rect)?;
        let details = view("detail_list", right_frame.rect)?;
        let group = |name: &str, p: Rect| -> io::Result<Vec<Placed>> {
            (0..)
                .map_while(|i| doc.find(name, i).map(|_| placed(name, i, p)))
                .collect()
        };
        let left_statics = group("left_auto_static", left_frame.rect)?;
        let right_statics = group("right_auto_static", right_frame.rect)?;
        let width = list.rect.width;
        let panel =
            PanelLayout::read_in(row, colors, scroll, Rect::new(0.0, 0.0, width, ROW_HEIGHT))?;
        let mask = (row.find("mask_frame_window", 0))
            .map(|e| StaticDesc::read(e, colors))
            .transpose()?;
        let statics = match row.find("pda_char_auto_statics", 0) {
            Some(e) => volya_engine_formats::ui::layout::WindowDesc::read(e, colors)?.auto_statics,
            None => Vec::new(),
        };
        Ok(Self {
            tab,
            left_frame,
            left_line,
            right_frame,
            right_line,
            list,
            details,
            anim,
            left_statics,
            right_statics,
            row: RowLayout {
                panel,
                mask,
                statics,
            },
        })
    }

    /// Every texture id the tab draws and its string keys, for checks.
    pub fn references(&self) -> (Vec<String>, Vec<String>) {
        let mut textures = Vec::new();
        for f in [&self.left_frame, &self.right_frame] {
            if let Some(t) = &f.desc.texture {
                textures.extend(
                    ["lt", "t", "rt", "l", "back", "r", "lb", "b", "rb"]
                        .map(|p| format!("{}_{p}", t.name)),
                );
            }
        }
        for l in [&self.left_line, &self.right_line] {
            if let Some(t) = &l.desc.texture {
                textures.extend(["b", "back", "e"].map(|p| format!("{}_{p}", t.name)));
            }
        }
        for v in [&self.list, &self.details] {
            let p = &v.profile;
            textures.extend([&p.up, &p.down, &p.track, &p.thumb].map(|t| t.clone()));
        }
        let mut strings: Vec<String> = (self.left_line.title.iter())
            .flat_map(|t| t.desc.text.iter().flat_map(|t| t.key.clone()))
            .collect();
        for c in self.row.panel.captions() {
            strings.extend(c.desc.text.iter().flat_map(|t| t.key.clone()));
        }
        textures.sort();
        textures.dedup();
        (textures, strings)
    }
}

/// What the tab reads of the level: a row's character and its standing.
pub trait ContactWorld {
    /// The character panel's character for the object `id`: the level
    /// object of that id with an inventory, its record read as
    /// character-ratings.md 3.2 states. An id without such an object is an
    /// error (4.3: believed an access fault), as are 3.2's fatal cases.
    fn character(&self, id: u16) -> io::Result<Character>;

    /// The record of `id` looked up again (character-ratings.md 3.3):
    /// `None` when it is gone; an error is fatal.
    fn standing(&self, id: u16) -> io::Result<Option<Standing>>;
}

/// One update of the shown tab (4.2).
pub struct ContactsFrame<'a> {
    pub data: &'a GameData,
    /// The interface clock, milliseconds (pda-controls.md 7).
    pub now: u64,
    /// The device's frame number (character-ratings.md 3.3).
    pub frame: u64,
    /// The player character's object id.
    pub player: Option<u16>,
    /// The player's PDA, `None` without an item in the player's slot 7:
    /// for each entry of its living-contact list in order, the original
    /// owner of the entry's slot-7 item, `None` when it has none (4.2
    /// steps 2, 3; sound-notifications.md 3.2).
    pub pda: Option<&'a [Option<u16>]>,
    pub world: &'a dyn ContactWorld,
}

/// The contacts tab's window.
pub struct ContactsWindow {
    layout: ContactsLayout,
    anim: Animated,
    /// The rows' character panels, in list order.
    rows: Vec<Panel>,
    selected: Option<usize>,
    /// The reload mark (4.1).
    reload: bool,
    list: ScrollView,
    details: ScrollView,
    /// The last repeat of a held arrow, shared by the bars
    /// (options-screens.md 4.8).
    last_repeat: u64,
    cursor: [f32; 2],
    /// The characters of the selections since the last update, whose
    /// records are looked up (6.2 step 2).
    selections: Vec<Option<u16>>,
    /// The rows' top-lefts relative to the list and their content height
    /// (`ui-layout` 9.1), laid out at each reload.
    places: Vec<(f32, f32)>,
    content: f32,
}

impl ContactsWindow {
    /// The tab of a PDA window whose background is at `parent` (2.1):
    /// both layout files and `scroll_bar.xml` read once; a missing file is
    /// an error.
    pub fn load(
        tree: &dyn Vfs,
        data: &GameData,
        resolution: Resolution,
        parent: Rect,
    ) -> io::Result<Self> {
        let ui = |name| load_ui_file(tree, &data.aliases, name, resolution);
        let layout = ContactsLayout::read(
            &ui(FILE)?,
            &ui(ROW_FILE)?,
            &ui("scroll_bar.xml")?,
            &data.colors,
            parent,
        )?;
        Ok(Self::new(layout))
    }

    /// The tab as built (3): both views empty, the mark clear.
    pub fn new(layout: ContactsLayout) -> Self {
        Self {
            anim: layout.anim.clone(),
            layout,
            rows: Vec::new(),
            selected: None,
            reload: false,
            list: ScrollView::default(),
            details: ScrollView::default(),
            last_repeat: 0,
            cursor: [0.0, 0.0],
            selections: Vec::new(),
            places: Vec::new(),
            content: 0.0,
        }
    }

    pub fn layout(&self) -> &ContactsLayout {
        &self.layout
    }

    /// Sets the reload mark (4.1): a new contact or a contact gone
    /// reported to the player character.
    pub fn set_reload(&mut self) {
        self.reload = true;
    }

    /// The tab is shown (9): the details pane emptied and scrolled to its
    /// start.
    pub fn show(&mut self) {
        self.details.to_start();
    }

    fn content(&self) -> f32 {
        self.content
    }

    /// Lays the rows out (5): each [`ROW_HEIGHT`] high.
    fn lay_out(&mut self) {
        let heights = vec![ROW_HEIGHT; self.rows.len()];
        (self.places, self.content) = self.layout.list.desc.layout(&heights);
    }

    /// Row `i`'s rectangle, absolute, after scrolling (5).
    fn row_rect(&self, i: usize) -> Rect {
        let l = &self.layout.list;
        let (x, y) = self.places.get(i).copied().unwrap_or_default();
        Rect::new(
            l.rect.x + x,
            l.rect.y + y - self.list.pos as f32,
            l.rect.width,
            ROW_HEIGHT,
        )
    }

    /// The row under `p` within the list's view.
    fn row_at(&self, p: [f32; 2]) -> Option<usize> {
        if !dialog::contains(self.layout.list.view(), p) {
            return None;
        }
        (0..self.rows.len()).find(|&i| dialog::contains(self.row_rect(i), p))
    }

    /// One event while shown, the cursor at `cursor` after it; returns
    /// whether the tab took it. A move is never taken.
    pub fn event(&mut self, e: Ev, cursor: [f32; 2]) -> bool {
        let previous = self.cursor;
        self.cursor = cursor;
        let content = self.content();
        let (list, details) = (&self.layout.list, &self.layout.details);
        if let Ev::Move(p) = e {
            self.list.moved(list, content, previous, p);
            self.details.moved(details, 0.0, previous, p);
            return false;
        }
        if self.details.event(details, 0.0, e, cursor) {
            return true;
        }
        let on_bar = ScrollView::on_bar(list, content, cursor);
        let taken = self.list.event(list, content, e, cursor);
        // 6.1: a left press on a row selects it; one counted as a double
        // click does not.
        if let Ev::Press { double } = e
            && !on_bar
            && let Some(i) = self.row_at(cursor)
        {
            if !double {
                self.select(i);
            }
            return true;
        }
        taken
    }

    /// 6.2: the row selected, the others not; the details pane emptied and
    /// scrolled to its start, the character's record looked up.
    fn select(&mut self, i: usize) {
        self.selected = Some(i);
        self.details.to_start();
        self.selections.push(self.rows[i].character());
    }

    /// The frame's held left button (options-screens.md 4.8).
    pub fn held(&mut self, held: bool, global_ms: u64) {
        let content = self.content();
        let (l, c) = (&self.layout, self.cursor);
        (self.list).held(&l.list, content, held, c, global_ms, &mut self.last_repeat);
        (self.details).held(&l.details, 0.0, held, c, global_ms, &mut self.last_repeat);
    }

    /// One update while shown (4.2): the selections' look-ups (6.2), the
    /// reload while marked, then the elements' updates: the animated
    /// picture and the rows' panels (character-ratings.md 3.3).
    pub fn update(&mut self, f: ContactsFrame) -> io::Result<()> {
        for character in std::mem::take(&mut self.selections) {
            // 6.2 step 2: a panel without a record reads through none
            // (believed an access fault).
            let standing = character.map(|id| f.world.standing(id)).transpose()?;
            if standing.flatten().is_none() {
                return Err(invalid(format!(
                    "pda contacts: the selected row's character {character:?} has no record"
                )));
            }
        }
        if self.reload {
            // 4.2 step 1.
            self.rows.clear();
            self.lay_out();
            self.selected = None;
            self.list.to_start();
            self.details.to_start();
            // Step 2: without the player's PDA the mark stays and nothing
            // is updated.
            let Some(pda) = f.pda else {
                return Ok(());
            };
            // Steps 3, 4 and 4.3.
            for &owner in pda.iter().flatten() {
                let c = f.world.character(owner)?;
                let mut panel = Panel::default();
                panel.fill(f.data, &c);
                self.rows.push(panel);
            }
            self.lay_out();
            self.reload = false;
        }
        self.anim.update(f.now);
        // The first error of the look-ups ends the update.
        let failed = std::cell::RefCell::new(None);
        let lookup = |id: u16| match f.world.standing(id) {
            Ok(s) => s,
            Err(e) => {
                failed.borrow_mut().get_or_insert(e);
                None
            }
        };
        update_panels(&mut self.rows, f.data, f.player, f.frame, &lookup);
        failed.into_inner().map_or(Ok(()), Err)
    }

    /// The gamepad cursor's targets: the rows seen and the bars' arrows.
    pub fn cursor_targets(&self) -> Vec<Rect> {
        let view = self.layout.list.view();
        let mut out: Vec<Rect> = (0..self.rows.len())
            .filter_map(|i| clip(self.row_rect(i), view))
            .collect();
        for (l, content) in [
            (&self.layout.list, self.content()),
            (&self.layout.details, 0.0),
        ] {
            if ScrollView::bar_shown(l, content) {
                out.extend([true, false].map(|up| ScrollView::arrow_rect(l, up)));
            }
        }
        out
    }

    /// The tab (2.1): each frame window with its frame line, the list or
    /// the pane, and its lines, in attachment order (pda-controls.md 8;
    /// `layout` 4.3).
    pub fn draw(&self, ctx: &mut Ctx, s: &mut Scene) -> io::Result<()> {
        let l = &self.layout;
        frame_window(ctx, s, "pda contacts left frame", &l.left_frame)?;
        frame_line(ctx, s, "pda contacts left line", &l.left_line)?;
        self.anim.draw(ctx, s, "pda contacts anim")?;
        self.draw_rows(ctx, s)?;
        (self.list).draw_bar(ctx, s, "pda contacts list bar", &l.list, self.content())?;
        for (i, p) in l.left_statics.iter().enumerate() {
            let layer = format!("pda contacts left static {i}");
            ctx.picture(s, &layer, &p.desc, p.rect, 0.0, 0, false, None)?;
        }
        frame_window(ctx, s, "pda contacts right frame", &l.right_frame)?;
        frame_line(ctx, s, "pda contacts right line", &l.right_line)?;
        (self.details).draw_bar(ctx, s, "pda contacts details bar", &l.details, 0.0)?;
        for (i, p) in l.right_statics.iter().enumerate() {
            let layer = format!("pda contacts right static {i}");
            ctx.picture(s, &layer, &p.desc, p.rect, 0.0, 0, false, None)?;
        }
        Ok(())
    }

    /// The rows seen, clipped to the list's view (5): each panel, then the
    /// row's mask frame and statics over it (2.2).
    fn draw_rows(&self, ctx: &mut Ctx, s: &mut Scene) -> io::Result<()> {
        let view = self.layout.list.view();
        let start = s.sprites.len();
        let row = &self.layout.row;
        for (i, panel) in self.rows.iter().enumerate() {
            let r = self.row_rect(i);
            if clip(Rect::new(r.x, r.y, r.width, r.height + 3.0), view).is_none() {
                continue;
            }
            let layer = format!("pda contacts row {i}");
            draw_panel(ctx, s, &row.panel.moved(r.x, r.y), panel, &layer)?;
            if let Some(m) = &row.mask
                && let Some(t) = &m.texture
            {
                let rect = m.window.absolute(r.x, r.y);
                ctx.frame_window(s, &format!("{layer} mask"), &t.name, rect)?;
            }
            for (k, d) in row.statics.iter().enumerate() {
                let rect = d.window.absolute(r.x, r.y);
                let layer = format!("{layer} auto_static_{k}");
                ctx.picture(s, &layer, d, rect, 0.0, 0, false, None)?;
            }
        }
        s.clip_from(start, pixels(view, ctx.scale()));
        Ok(())
    }

    /// What tests observe.
    pub fn state(&self) -> ContactsState {
        ContactsState {
            rows: self.rows.iter().map(PanelState::of).collect(),
            rects: (0..self.rows.len())
                .map(|i| {
                    let r = self.row_rect(i);
                    [r.x, r.y, r.width, r.height]
                })
                .collect(),
            selected: self.selected,
            reload: self.reload,
            list_scroll: self.list.pos,
            details_scroll: self.details.pos,
            anim_frame: self.anim.frame(),
        }
    }
}

/// `r` cut to `c`; `None` when they do not meet.
fn clip(r: Rect, c: Rect) -> Option<Rect> {
    let (x0, y0) = (r.x.max(c.x), r.y.max(c.y));
    let x1 = (r.x + r.width).min(c.x + c.width);
    let y1 = (r.y + r.height).min(c.y + c.height);
    (x1 > x0 && y1 > y0).then(|| Rect::new(x0, y0, x1 - x0, y1 - y0))
}

/// A frame window (pda-controls.md 2) with its texture base.
fn frame_window(ctx: &mut Ctx, s: &mut Scene, layer: &str, p: &Placed) -> io::Result<()> {
    match &p.desc.texture {
        Some(t) => ctx.frame_window(s, layer, &t.name, p.rect),
        None => Ok(()),
    }
}

/// A frame line (pda-controls.md 3) and its title.
fn frame_line(ctx: &mut Ctx, s: &mut Scene, layer: &str, l: &FrameLine) -> io::Result<()> {
    if let Some(t) = &l.desc.texture {
        let at = (l.rect.x, l.rect.y);
        ctx.frame_line_colored(s, layer, &t.name, at, l.rect.width, t.color)?;
    }
    if let Some(title) = &l.title {
        draw_static(ctx, s, &format!("{layer} title"), title, None, None)?;
    }
    Ok(())
}

/// The tab as tests see it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ContactsState {
    pub rows: Vec<PanelState>,
    /// Each row's rectangle, absolute, after scrolling.
    pub rects: Vec<[f32; 4]>,
    pub selected: Option<usize>,
    pub reload: bool,
    pub list_scroll: i32,
    pub details_scroll: i32,
    pub anim_frame: i64,
}
