// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The PDA's encyclopedia tab (docs/behavior/pda-encyclopedia.md, cited by
//! section): built once with the PDA window from `encyclopedia.xml` (1, 2,
//! [`layout`]); the index of the player's known articles of type 0, brought
//! up to date when the tab is shown (3.1) and grouped by their group paths
//! ([`index`], 3.2–3.4); a click on a row (4); the article view and its
//! article item (5); the corner animation (pda-controls.md 7) and the
//! index's highlight (pda-controls.md 10).
//!
//! **Input.** The tab handles no keys (6). Its controls take the mouse as
//! the PDA window gives it (a gamepad and touch drive the same cursor and
//! left button, [`crate::pda_window`]): a click on a row, the wheel over
//! the view or the index, a drag in the view, the scroll bars' arrows and
//! boxes (options-screens.md 4.7, 4.8 with the `pda` profile,
//! pda-controls.md 11). The gamepad's right stick is the wheel.
//!
//! **What waits**: how the index scrolls and when its scroll bar shows are
//! unestablished (7; pda-controls.md 10; the review's first gap): here it
//! scrolls as a scroll view by whole rows, its bar shown while the rows
//! overflow it (TODO(#2017)). The examined count is never lowered when
//! entries leave the known list (the review's second gap, TODO(#2018)). The
//! type of an article whose `article_type` is none of the four names is
//! PD-9's (TODO(#913)): such an article is not shown. When the in-game
//! interface's reset marks the index stale is unestablished (3.1).

pub mod index;
pub mod layout;
#[cfg(test)]
pub(crate) mod tests;

use std::cell::RefCell;
use std::io;

use serde::Serialize;

use crate::core::info_portions::{Article, InfoPortions, KnownArticle};
use crate::core::vfs::Vfs;
use crate::data::{Assets, GameData, encode};
use crate::dialog::{self, Ev};
use crate::draw::{Ctx, picture_desc, pixels};
use crate::inventory_screen::layout::ICONS;
use crate::pda_window::scroll::{BarValues, REPEAT_MS};
use crate::scene::Scene;
use index::{Index, RowId};
use layout::{BarLook, EncyclopediaLayout, FrameLine};
use volya_engine_formats::ltx::value;
use volya_engine_formats::text::layout::TextBox;
use volya_engine_formats::ui::layout::{HAlign, Rect, StaticDesc, TextureRef, VAlign};
use volya_engine_formats::ui::picture::Picture;
use volya_engine_formats::ui::{Color, Resolution};

fn invalid(m: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, m.into())
}

/// The tab's place in the tab bar (pda-window.md 3.1).
pub const TAB: usize = 6;
/// A row's unread colour (3.4).
pub const UNREAD: Color = Color::rgba(0, 255, 0, 255);
/// The rows' highlight (pda-controls.md 10): drawn 20 units left of the
/// row's left edge.
pub const HIGHLIGHT: &str = "ui\\ui_pda_over_list";
const HIGHLIGHT_OFFSET: f32 = -20.0;
/// The title line's text before the group (4).
pub const TITLE_PREFIX: &str = "# /";
/// A picture box's least side, units (5.4).
const BOX_MIN: f32 = 65.0;
/// An inventory grid cell of the icon texture, pixels (5.4).
const CELL: f32 = 50.0;

/// Whether a known-list entry is of type 0, `encyclopedia` (the article's
/// `article_type`, absent or that name, letter case ignored).
pub fn is_encyclopedia(entry: &KnownArticle) -> bool {
    entry
        .article_type
        .as_deref()
        .is_none_or(|t| t.eq_ignore_ascii_case("encyclopedia"))
}

/// An article's picture (5.4): its texture, texture rectangle (pixels) and
/// colour, and its box (units).
#[derive(Clone, Debug, PartialEq)]
pub struct ArticlePicture {
    pub texture: String,
    pub rect: Rect,
    pub color: Color,
    pub size: (f32, f32),
}

/// An article of the tab's article list (3.1): what the tab shows of it.
#[derive(Clone, Debug, PartialEq)]
pub struct TabArticle {
    pub id: String,
    /// The string keys of its `name`, `group` and `text`.
    pub name: String,
    pub group: String,
    pub text: String,
    pub picture: Option<ArticlePicture>,
}

impl TabArticle {
    /// Article `id` as declared (`a`) with its picture (5.4): by `ltx`, the
    /// inventory icon rectangle of that section of the game's settings;
    /// else by the `texture` child read as a static's texture, its
    /// rectangle the whole texture's when none is given (`texture_size`).
    pub fn load(
        id: &str,
        a: &Article,
        data: &GameData,
        texture_size: &mut dyn FnMut(&str) -> io::Result<(f32, f32)>,
    ) -> io::Result<Self> {
        let picture = if let Some(section) = &a.ltx {
            let cells = |key: &str| -> io::Result<f32> {
                Ok(value::int(data.system.read(section, key)?) as f32 * CELL)
            };
            Some((
                ICONS.to_owned(),
                Rect::new(
                    cells("inv_grid_x")?,
                    cells("inv_grid_y")?,
                    cells("inv_grid_width")?,
                    cells("inv_grid_height")?,
                ),
                Color::WHITE,
            ))
        } else if let Some(t) = (a.texture.as_ref()).and_then(|e| TextureRef::read(e, &data.colors))
        {
            let resolved = Picture::resolve(&t, &data.descriptions);
            let rect = match resolved.rect {
                Some(r) => r,
                None => {
                    let (w, h) = texture_size(&resolved.texture)?;
                    Rect::new(0.0, 0.0, w, h)
                }
            };
            Some((t.name, rect, t.color))
        } else {
            None
        };
        Ok(Self {
            id: id.to_owned(),
            name: a.name.clone(),
            group: a.group.clone(),
            text: a.text.clone(),
            picture: picture.map(|(texture, rect, color)| ArticlePicture {
                texture,
                size: (rect.width.max(BOX_MIN), rect.height.max(BOX_MIN)),
                rect,
                color,
            }),
        })
    }
}

/// The article item in the view (5.3): rectangles relative to the item.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// The article index.
    pub article: usize,
    pub image: Rect,
    pub text: Rect,
    pub height: f32,
}

/// The two scrolled areas.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Area {
    Index,
    View,
}

/// What the left button holds.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Grab {
    Arrow {
        area: Area,
        up: bool,
    },
    /// The box, grabbed this far from its start.
    Box {
        area: Area,
        offset: f32,
    },
    /// The view's content, dragged (options-screens.md 4.7).
    View,
    /// A row, pressed (a click is its release over it).
    Row(RowId),
}

/// A text's height in units, laid out multi-line in the item's
/// `text_cont` (`text` 4.3).
pub type TextHeight = Box<dyn Fn(&[u8]) -> f32>;

/// The encyclopedia tab.
pub struct EncyclopediaWindow {
    layout: EncyclopediaLayout,
    text_height: TextHeight,
    shown: bool,
    stale: bool,
    /// The count of examined known-list entries (3.1).
    examined: usize,
    articles: Vec<TabArticle>,
    index: Index,
    title: String,
    header: String,
    item: Option<Item>,
    /// The view's and the index's scroll positions, units.
    view_pos: i32,
    index_pos: i32,
    grab: Option<Grab>,
    /// The last repeat of a held arrow (options-screens.md 4.8).
    last_repeat: u64,
    cursor: [f32; 2],
}

/// One update of the shown tab.
pub struct TabFrame<'a> {
    pub data: &'a GameData,
    pub tree: &'a dyn Vfs,
    /// The player character's portions with its known articles.
    pub info: Option<&'a RefCell<InfoPortions>>,
    /// The interface clock, milliseconds.
    pub now: u64,
    pub held: bool,
}

impl EncyclopediaWindow {
    /// The tab of the PDA window built with `resolution`'s layout files and
    /// fonts, under the PDA's background at `parent` (1).
    pub fn load(
        tree: &dyn Vfs,
        data: &GameData,
        resolution: Resolution,
        fonts: &crate::core::text::Fonts,
        parent: (f32, f32),
    ) -> io::Result<Self> {
        use crate::core::ui::load_ui_file;
        let ui = |name| load_ui_file(tree, &data.aliases, name, resolution);
        let layout = EncyclopediaLayout::read(
            &ui(layout::FILE)?,
            &ui(layout::ITEM_FILE)?,
            &ui("scroll_bar.xml")?,
            &data.colors,
            parent,
        )?;
        let d = &layout.item.text;
        let font = (d.text.as_ref())
            .and_then(|t| t.font)
            .unwrap_or(volya_engine_formats::text::font::UiFont::DEFAULT);
        let font = fonts.get(font).clone();
        let colors = data.colors.clone();
        let (sx, sy) = resolution.scale();
        let width = d.window.width;
        let text_height = move |text: &[u8]| {
            use volya_engine_formats::text::layout::{split_complex, wrap};
            let lines = split_complex(text, Color::WHITE, &colors)
                .map(|s| wrap(&font, &s, width, sx).len())
                .unwrap_or(1);
            lines as f32 * font.line_height() / sy
        };
        Ok(Self::new(layout, Box::new(text_height)))
    }

    /// The tab of `layout`, item texts `text_height` high: its index and
    /// article list empty, nothing examined (1).
    pub fn new(layout: EncyclopediaLayout, text_height: TextHeight) -> Self {
        Self {
            layout,
            text_height,
            shown: false,
            stale: false,
            examined: 0,
            articles: Vec::new(),
            index: Index::default(),
            title: String::new(),
            header: String::new(),
            item: None,
            view_pos: 0,
            index_pos: 0,
            grab: None,
            last_repeat: 0,
            cursor: [0.0, 0.0],
        }
    }

    pub fn layout(&self) -> &EncyclopediaLayout {
        &self.layout
    }

    pub fn index(&self) -> &Index {
        &self.index
    }

    pub fn articles(&self) -> &[TabArticle] {
        &self.articles
    }

    /// Showing the tab (3.1): the index is marked stale.
    pub fn show(&mut self) {
        self.shown = true;
        self.stale = true;
    }

    pub fn hide(&mut self) {
        self.shown = false;
        self.grab = None;
    }

    /// The tab's update while shown (3.1): a stale index is brought up to
    /// date from the known list, then its children are updated (the
    /// animation, a held arrow).
    pub fn update(&mut self, f: &TabFrame) -> io::Result<()> {
        if self.stale {
            if let Some(info) = f.info {
                let info = info.borrow();
                let known = info.articles();
                let mut assets = Assets::default();
                let mut size = |texture: &str| -> io::Result<(f32, f32)> {
                    let t = assets.texture(f.tree, f.data, texture, f.now)?;
                    let (w, h) = t.size();
                    Ok((w as f32, h as f32))
                };
                for entry in known.iter().skip(self.examined) {
                    if is_encyclopedia(entry) {
                        let a = (info.declarations().article(&entry.id))
                            .ok_or_else(|| invalid(format!("article {} not found", entry.id)))?;
                        self.add(f.data, &entry.id, a, entry.read, &mut size)?;
                    }
                }
                // TODO(#2018): never lowered (the review's second gap).
                self.examined = self.examined.max(known.len());
            }
            self.stale = false;
        }
        // pda-controls.md 7.
        self.layout.anim.update(f.now);
        self.repeat(f.now, f.held);
        Ok(())
    }

    /// Adds an article (3.1): nothing when the tab's article list holds its
    /// id; else it is loaded, appended and its row built (3.2).
    pub fn add(
        &mut self,
        data: &GameData,
        id: &str,
        a: &Article,
        read: bool,
        texture_size: &mut dyn FnMut(&str) -> io::Result<(f32, f32)>,
    ) -> io::Result<()> {
        if self.articles.iter().any(|t| t.id == id) {
            return Ok(());
        }
        if a.group.is_empty() {
            return Err(invalid(format!("article {id}: empty group")));
        }
        let article = TabArticle::load(id, a, data, texture_size)?;
        let text = |k: &str| data.strings.get(k).to_owned();
        let levels: Vec<String> = a.group.split('/').map(text).collect();
        self.articles.push(article);
        let n = self.articles.len() - 1;
        self.index.add_article(&levels, &text(&a.name), n, read);
        Ok(())
    }

    /// The rows of the list with their absolute rectangles, scrolled.
    fn row_rects(&self) -> Vec<(RowId, Rect)> {
        let l = &self.layout.index;
        let pos = self.bar(Area::Index).pos as f32;
        (self.index.rows().into_iter().enumerate())
            .map(|(i, id)| {
                let y = l.rect.y + i as f32 * l.item_height - pos;
                (id, Rect::new(l.rect.x, y, l.rect.width, l.item_height))
            })
            .collect()
    }

    /// The row under `p`: inside the list and its row, off its scroll bar.
    fn row_at(&self, p: [f32; 2]) -> Option<RowId> {
        if !dialog::contains(self.layout.index.rect, p) || self.bar_at(p).is_some() {
            return None;
        }
        (self.row_rects().into_iter())
            .find(|(_, r)| dialog::contains(*r, p))
            .map(|(id, _)| id)
    }

    /// An area's scroll bar values.
    fn bar(&self, area: Area) -> BarValues {
        let (rect, content, step, pos, look) = match area {
            Area::Index => {
                let l = &self.layout.index;
                let content = self.index.rows().len() as f32 * l.item_height;
                let step = (l.item_height as i32).max(1);
                (
                    l.rect,
                    content,
                    step,
                    self.index_pos,
                    &self.layout.index_bar,
                )
            }
            Area::View => {
                let r = self.layout.view_rect;
                (
                    r,
                    self.view_content(),
                    ((0.1 * r.height) as i32).max(1),
                    self.view_pos,
                    &self.layout.view_bar,
                )
            }
        };
        let mut b = BarValues {
            pos: 0,
            max: content as i32,
            page: rect.height as i32,
            step,
            length: rect.height,
            t: look.profile.width,
        };
        b.pos = pos.clamp(0, b.limit());
        b
    }

    /// The view's content height (layout 9.1).
    fn view_content(&self) -> f32 {
        let heights: Vec<f32> = self.item.iter().map(|i| i.height).collect();
        self.layout.view.layout(&heights).1
    }

    /// Whether an area's scroll bar shows: the view's by its
    /// `always_show_scroll` (layout 9.1); the index's while its rows
    /// overflow it (TODO(#2017)).
    fn bar_shown(&self, area: Area) -> bool {
        match area {
            Area::Index => {
                let l = &self.layout.index;
                self.index.rows().len() as f32 * l.item_height > l.rect.height
            }
            Area::View => self.layout.view.shows_scroll_bar(self.view_content()),
        }
    }

    fn area_rect(&self, area: Area) -> Rect {
        match area {
            Area::Index => self.layout.index.rect,
            Area::View => self.layout.view_rect,
        }
    }

    fn look(&self, area: Area) -> &BarLook {
        match area {
            Area::Index => &self.layout.index_bar,
            Area::View => &self.layout.view_bar,
        }
    }

    /// An area's bar rectangle, at the area's right edge.
    fn bar_rect(&self, area: Area) -> Rect {
        let r = self.area_rect(area);
        let t = self.look(area).profile.width;
        Rect::new(r.x + r.width - t, r.y, t, r.height)
    }

    fn arrow_rect(&self, area: Area, up: bool) -> Rect {
        let r = self.bar_rect(area);
        let look = self.look(area);
        let (w, h) = if up { look.up } else { look.down };
        let y = if up { r.y } else { r.y + r.height - r.width };
        Rect::new(r.x, y, w, h)
    }

    fn box_rect(&self, area: Area) -> Rect {
        let r = self.bar_rect(area);
        let b = self.bar(area);
        Rect::new(r.x, r.y + b.box_start(), r.width, b.box_length())
    }

    /// The shown bar under `p`.
    fn bar_at(&self, p: [f32; 2]) -> Option<Area> {
        [Area::Index, Area::View].into_iter().find(|&a| {
            self.bar_shown(a)
                && (dialog::contains(self.bar_rect(a), p)
                    || dialog::contains(self.arrow_rect(a, false), p))
        })
    }

    fn set_pos(&mut self, area: Area, pos: i32) {
        let pos = pos.clamp(0, self.bar(area).limit());
        match area {
            Area::Index => self.index_pos = pos,
            Area::View => self.view_pos = pos,
        }
    }

    fn step(&mut self, area: Area, steps: i32) {
        let b = self.bar(area);
        self.set_pos(area, b.pos + steps * b.step);
    }

    /// The held left button over an arrow repeats it every > 100 ms
    /// (options-screens.md 4.8).
    fn repeat(&mut self, now: u64, held: bool) {
        let Some(Grab::Arrow { area, up }) = self.grab else {
            return;
        };
        if held
            && dialog::contains(self.arrow_rect(area, up), self.cursor)
            && now.saturating_sub(self.last_repeat) > REPEAT_MS
        {
            self.step(area, if up { -1 } else { 1 });
            self.last_repeat = now;
        }
    }

    /// One event while shown, the cursor at `cursor` after it; returns
    /// whether the tab took it. A click on a row reaches the tab before the
    /// row (4).
    pub fn event(
        &mut self,
        e: Ev,
        cursor: [f32; 2],
        data: &GameData,
        info: Option<&RefCell<InfoPortions>>,
    ) -> bool {
        let previous = self.cursor;
        self.cursor = cursor;
        match e {
            Ev::Move(p) => {
                match self.grab {
                    Some(Grab::Box { area, offset }) => {
                        let r = self.bar_rect(area);
                        let pos = self.bar(area).drag_to(p[1] - r.y - offset);
                        self.set_pos(area, pos);
                    }
                    // options-screens.md 4.7: the content follows the
                    // cursor's vertical movement.
                    Some(Grab::View) => {
                        let b = self.bar(Area::View);
                        self.set_pos(Area::View, b.pos - (p[1] - previous[1]) as i32);
                    }
                    _ => {}
                }
                false
            }
            Ev::Press { double } => {
                if let Some(area) = self.bar_at(cursor) {
                    for up in [true, false] {
                        if dialog::contains(self.arrow_rect(area, up), cursor) {
                            self.step(area, if up { -1 } else { 1 });
                            self.grab = Some(Grab::Arrow { area, up });
                            return true;
                        }
                    }
                    let b = self.box_rect(area);
                    // save-load-screens.md 3.1: the box ignores a double
                    // click.
                    if !double && dialog::contains(b, cursor) {
                        self.grab = Some(Grab::Box {
                            area,
                            offset: cursor[1] - b.y,
                        });
                    }
                    return true;
                }
                if let Some(row) = self.row_at(cursor) {
                    self.grab = Some(Grab::Row(row));
                    return true;
                }
                if dialog::contains(self.layout.view_rect, cursor) {
                    self.grab = Some(Grab::View);
                    return true;
                }
                false
            }
            Ev::Release => {
                let grab = self.grab.take();
                match grab {
                    Some(Grab::Arrow { area, up })
                        if dialog::contains(self.arrow_rect(area, up), cursor) =>
                    {
                        // options-screens.md 4.8: the click steps again.
                        self.step(area, if up { -1 } else { 1 });
                    }
                    Some(Grab::Row(row)) if self.row_at(cursor) == Some(row) => {
                        self.clicked(row, data, info);
                    }
                    _ => {}
                }
                grab.is_some()
            }
            Ev::Wheel { up } => {
                let area = [Area::View, Area::Index]
                    .into_iter()
                    .find(|&a| dialog::contains(self.area_rect(a), cursor));
                match area {
                    Some(area) => {
                        self.step(area, if up { -1 } else { 1 });
                        true
                    }
                    None => false,
                }
            }
            _ => false,
        }
    }

    /// A click on row `row` (4): the tab sees the row as it was before the
    /// click, then the row handles it.
    fn clicked(&mut self, row: RowId, data: &GameData, info: Option<&RefCell<InfoPortions>>) {
        let text = |k: &str| data.strings.get(k).to_owned();
        let r = self.index.row(row).clone();
        if r.group {
            // A group's own article index is 0: a group whose first child
            // is a group uses the tab's first article.
            let first = r.children.first().map_or(0, |&c| self.index.row(c).article);
            if let Some(a) = self.articles.get(first) {
                let group = text(&a.group);
                self.title = format!("{TITLE_PREFIX}{group}");
                self.header = group;
            }
            self.show_article(None);
        } else {
            let a = self.articles[r.article].clone();
            self.title = format!("{TITLE_PREFIX}{}/{}", text(&a.group), text(&a.name));
            self.show_article(Some((r.article, &text(&a.text))));
            if !r.read
                && let Some(info) = info
                && let Some(entry) = (info.borrow_mut().articles_mut().iter_mut())
                    .find(|e| is_encyclopedia(e) && e.id == a.id)
            {
                entry.read = true;
            }
            self.header = text(&a.name);
        }
        self.index.click(row);
    }

    /// Shows the article of article index `n` with text `body` (its
    /// `text` through the string table) in the view, or empties it (5.1):
    /// the view scrolled to its start, its item removed, then the article's
    /// item built (5.3).
    fn show_article(&mut self, article: Option<(usize, &str)>) {
        self.view_pos = 0;
        self.item = None;
        let Some((n, body)) = article else {
            return;
        };
        let t = &self.layout.item;
        let a = &self.articles[n];
        let mut image = t.image.window.rect();
        let width = t.window.width;
        if let Some(p) = &a.picture {
            image.width = p.size.0;
            image.height = p.size.1;
            image.x = ((width - p.size.0) / 2.0).max(0.0);
        }
        let text_rect = t.text.window.rect();
        // Laid out multi-line at the `text_cont`'s width.
        let height = (self.text_height)(&encode(body));
        let y = image.y + image.height;
        self.item = Some(Item {
            article: n,
            image,
            text: Rect::new(text_rect.x, y, text_rect.width, height),
            height: height + image.height + image.y,
        });
    }

    /// The gamepad cursor's targets: the rows of the list in view and the
    /// shown bars' arrows.
    pub fn cursor_targets(&self) -> Vec<Rect> {
        let list = self.layout.index.rect;
        let mut targets: Vec<Rect> = (self.row_rects().into_iter())
            .map(|(_, r)| r)
            .filter(|r| r.y >= list.y && r.y + r.height <= list.y + list.height)
            .collect();
        for area in [Area::Index, Area::View] {
            if self.bar_shown(area) {
                targets.extend([true, false].map(|up| self.arrow_rect(area, up)));
            }
        }
        targets
    }

    /// The tab (2, layout 4.3): each frame window with its children after
    /// it, in the order they are attached.
    pub fn draw(&self, ctx: &mut Ctx, s: &mut Scene) -> io::Result<()> {
        let l = &self.layout;
        if let Some(base) = &l.right_frame.base {
            ctx.frame_window(s, "pda encyclopedia right frame", base, l.right_frame.rect)?;
        }
        let title = (l.right_line.title.as_ref())
            .and_then(|t| t.desc.text.as_ref())
            .and_then(|t| t.key.as_deref())
            .map(|k| ctx.data.text(k))
            .unwrap_or_default();
        frame_line(ctx, s, "pda encyclopedia right line", &l.right_line, &title)?;
        l.anim.draw(ctx, s, "pda encyclopedia anim")?;
        self.draw_index(ctx, s)?;
        for (i, a) in l.right_auto.iter().enumerate() {
            let layer = format!("pda encyclopedia right auto {i}");
            ctx.picture(s, &layer, &a.desc, a.rect, 0.0, 0, false, None)?;
        }
        if let Some(base) = &l.left_frame.base {
            ctx.frame_window(s, "pda encyclopedia left frame", base, l.left_frame.rect)?;
        }
        frame_line(
            ctx,
            s,
            "pda encyclopedia title",
            &l.left_line,
            &encode(&self.title),
        )?;
        single_line(
            ctx,
            s,
            "pda encyclopedia header",
            &l.header.desc,
            l.header.rect,
            &encode(&self.header),
        )?;
        self.draw_view(ctx, s)?;
        for (i, a) in l.left_auto.iter().enumerate() {
            let layer = format!("pda encyclopedia left auto {i}");
            ctx.picture(s, &layer, &a.desc, a.rect, 0.0, 0, false, None)?;
        }
        Ok(())
    }

    /// The index (3, pda-controls.md 10): each row of the list in view, the
    /// highlight under the row the cursor is over, its caption in its
    /// colour and font, then the scroll bar.
    fn draw_index(&self, ctx: &mut Ctx, s: &mut Scene) -> io::Result<()> {
        let l = &self.layout;
        let list = l.index.rect;
        let start = s.sprites.len();
        let over = self.row_at(self.cursor);
        for (id, r) in self.row_rects() {
            if r.y + r.height < list.y || r.y > list.y + list.height {
                continue;
            }
            if over == Some(id) {
                let mut desc = picture_desc(HIGHLIGHT, r, None, Color::WHITE);
                desc.texture_offset = (HIGHLIGHT_OFFSET, 0.0);
                ctx.picture(
                    s,
                    "pda encyclopedia highlight",
                    &desc,
                    r,
                    0.0,
                    0,
                    false,
                    None,
                )?;
            }
            let row = self.index.row(id);
            let (font, read) = if row.group { l.root_font } else { l.item_font };
            let tb = TextBox {
                rect: r,
                offset: (0.0, 0.0),
                align: HAlign::Left,
                vert_align: VAlign::Top,
                complex: false,
                color: if row.read { read } else { UNREAD },
                line_gap: 0.0,
            };
            ctx.text(s, "pda encyclopedia row", &encode(&row.caption), &tb, font)?;
        }
        // The rows in view only: the list's height, the whole screen's
        // width (the highlight starts left of the list).
        let w = ctx.resolution.width as f32;
        let clip = Rect::new(-w, list.y, 3.0 * w, list.height);
        s.clip_from(start, pixels(clip, ctx.scale()));
        if self.bar_shown(Area::Index) {
            self.draw_bar(ctx, s, Area::Index, "pda encyclopedia index bar")?;
        }
        Ok(())
    }

    /// The view (5): its item clipped to the view less its top indent
    /// (layout 9.1), then its scroll bar.
    fn draw_view(&self, ctx: &mut Ctx, s: &mut Scene) -> io::Result<()> {
        let l = &self.layout;
        let v = l.view_rect;
        if let Some(item) = &self.item {
            let start = s.sprites.len();
            let (positions, _) = l.view.layout(&[item.height]);
            let (x, y) = positions[0];
            let (x, y) = (v.x + x, v.y + y - self.bar(Area::View).pos as f32);
            let a = &self.articles[item.article];
            if let Some(p) = &a.picture {
                let mut desc = l.item.image.clone();
                desc.texture = Some(TextureRef {
                    name: p.texture.clone(),
                    rect: Some(p.rect),
                    color: p.color,
                });
                desc.texture_offset = (0.0, 0.0);
                let r = Rect::new(
                    x + item.image.x,
                    y + item.image.y,
                    item.image.width,
                    item.image.height,
                );
                desc.window.width = r.width;
                desc.window.height = r.height;
                ctx.picture(s, "pda encyclopedia picture", &desc, r, 0.0, 0, false, None)?;
            }
            let t = item.text;
            let r = Rect::new(x + t.x, y + t.y, t.width, t.height);
            let (tb, font) = TextBox::of_static(&l.item.text, r);
            ctx.text(
                s,
                "pda encyclopedia text",
                &ctx.data.text(&a.text),
                &tb,
                font,
            )?;
            let c = l.view.clip();
            let clip = Rect::new(v.x + c.x, v.y + c.y, c.width, c.height);
            s.clip_from(start, pixels(clip, ctx.scale()));
        }
        if self.bar_shown(Area::View) {
            self.draw_bar(ctx, s, Area::View, "pda encyclopedia view bar")?;
        }
        Ok(())
    }

    /// A scroll bar (options-screens.md 4.8 with the `pda` profile,
    /// pda-controls.md 11): the track and the box stretched, the arrows.
    fn draw_bar(&self, ctx: &mut Ctx, s: &mut Scene, area: Area, layer: &str) -> io::Result<()> {
        let p = &self.look(area).profile;
        ctx.part_stretched(s, layer, &p.track, self.bar_rect(area))?;
        ctx.part_stretched(s, layer, &p.thumb, self.box_rect(area))?;
        ctx.part_stretched(s, layer, &p.up, self.arrow_rect(area, true))?;
        ctx.part_stretched(s, layer, &p.down, self.arrow_rect(area, false))
    }

    /// What tests observe.
    pub fn state(&self) -> EncyclopediaState {
        let l = &self.layout;
        let over = self.row_at(self.cursor);
        let rect = |r: Rect| [r.x, r.y, r.width, r.height];
        let color = |c: Color| [c.r, c.g, c.b, c.a];
        EncyclopediaState {
            shown: self.shown,
            stale: self.stale,
            examined: self.examined,
            articles: self.articles.iter().map(|a| a.id.clone()).collect(),
            rows: (self.row_rects().into_iter())
                .map(|(id, r)| {
                    let row = self.index.row(id);
                    let read = if row.group {
                        l.root_font.1
                    } else {
                        l.item_font.1
                    };
                    RowState {
                        caption: row.caption.clone(),
                        depth: row.depth,
                        group: row.group,
                        read: row.read,
                        color: color(if row.read { read } else { UNREAD }),
                        rect: rect(r),
                        highlighted: over == Some(id),
                    }
                })
                .collect(),
            title: self.title.clone(),
            header: self.header.clone(),
            item: self.item.as_ref().map(|i| {
                let a = &self.articles[i.article];
                ItemState {
                    article: a.id.clone(),
                    image: rect(i.image),
                    picture: a.picture.as_ref().map(|p| p.texture.clone()),
                    texture_rect: a.picture.as_ref().map(|p| rect(p.rect)),
                    text: rect(i.text),
                    height: i.height,
                }
            }),
            view_pos: self.bar(Area::View).pos,
            view_bar: self
                .bar_shown(Area::View)
                .then(|| rect(self.bar_rect(Area::View))),
            index_pos: self.bar(Area::Index).pos,
            index_bar: self
                .bar_shown(Area::Index)
                .then(|| rect(self.bar_rect(Area::Index))),
            anim_frame: l.anim.frame(),
        }
    }
}

/// A frame line (pda-controls.md 3): its band, then its title's text
/// `text`, single-line.
fn frame_line(
    ctx: &mut Ctx,
    s: &mut Scene,
    layer: &str,
    line: &FrameLine,
    text: &[u8],
) -> io::Result<()> {
    if let Some(base) = &line.base {
        let r = line.rect;
        ctx.frame_line_colored(s, layer, base, (r.x, r.y), r.width, line.color)?;
    }
    if let Some(t) = &line.title {
        single_line(ctx, s, &format!("{layer} text"), &t.desc, t.rect, text)?;
    }
    Ok(())
}

/// A static's text `text`, single-line, as its `text` child places it (4:
/// left, top, not clipped).
fn single_line(
    ctx: &mut Ctx,
    s: &mut Scene,
    layer: &str,
    desc: &StaticDesc,
    rect: Rect,
    text: &[u8],
) -> io::Result<()> {
    if text.is_empty() {
        return Ok(());
    }
    let (mut tb, font) = TextBox::of_static(desc, rect);
    tb.complex = false;
    ctx.text(s, layer, text, &tb, font)
}

/// A row as tests see it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RowState {
    pub caption: String,
    pub depth: usize,
    pub group: bool,
    pub read: bool,
    /// The caption's colour, RGBA.
    pub color: [u8; 4],
    /// Absolute, scrolled.
    pub rect: [f32; 4],
    pub highlighted: bool,
}

/// The article item as tests see it: rectangles relative to the item.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ItemState {
    pub article: String,
    pub image: [f32; 4],
    pub picture: Option<String>,
    pub texture_rect: Option<[f32; 4]>,
    pub text: [f32; 4],
    pub height: f32,
}

/// The tab as tests see it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct EncyclopediaState {
    pub shown: bool,
    pub stale: bool,
    pub examined: usize,
    /// The tab's article list's ids.
    pub articles: Vec<String>,
    /// The rows of the list, in order.
    pub rows: Vec<RowState>,
    pub title: String,
    pub header: String,
    pub item: Option<ItemState>,
    pub view_pos: i32,
    pub view_bar: Option<[f32; 4]>,
    pub index_pos: i32,
    pub index_bar: Option<[f32; 4]>,
    pub anim_frame: i64,
}
