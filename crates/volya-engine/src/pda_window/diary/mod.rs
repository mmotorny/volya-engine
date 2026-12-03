// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The PDA's diary tab (docs/behavior/pda-diary.md, cited by section): its
//! files (1, [`layout`]), the filter and its two views (3), the journal
//! view with its tree and article pane (4, [`journal`]), the news view (5),
//! the new-content flags it sets, draws and clears (6) and its mouse input
//! (7). Its lists and views scroll as [`scroll`] states.
//!
//! The player's news and known articles are the level's, handed over
//! with [`Diary::attach`]; the window tells the tab when a news item or an
//! article arrives (6.1, game-news.md 2.2 step 4).
//!
//! **Touch and gamepad** reach it as the rest of the window: the cursor of
//! the standard touch controls or the gamepad, its Click or south button
//! the left button, the shoulders the wheel (#835, #856).

pub mod journal;
pub mod layout;
pub mod scroll;
#[cfg(test)]
pub(crate) mod tests;

use std::collections::HashMap;
use std::io;
use std::sync::Arc;

use serde::Serialize;

use crate::core::info_portions::Article;
use crate::core::ui::load_ui_file;
use crate::core::vfs::Vfs;
use crate::data::{GameData, encode};
use crate::dialog::{self, Ev};
use crate::draw::{Ctx, picture_desc, pixels};
use crate::pda_window::layout::{SEPARATOR, SEPARATOR_COLOR, TABS};
use crate::scene::Scene;
use crate::script::story::{SharedInfoPortions, SharedNews};
use journal::Tree;
use layout::{ARTICLE_FILE, DiaryLayout, FILE, ItemDesc, NEWS_FILE, SCROLL_FILE};
use scroll::Scroll;
use volya_engine_formats::cp1251;
use volya_engine_formats::ltx::{Config, value};
use volya_engine_formats::text::font::UiFont;
use volya_engine_formats::text::layout::{TextBox, split_complex, wrap};
use volya_engine_formats::text::string_table::StringTable;
use volya_engine_formats::ui::layout::{HAlign, Rect, StaticDesc, TextureRef, VAlign};
use volya_engine_formats::ui::{Color, ColorDefs, Resolution};

/// The diary's tab (`pda` 3.1).
pub const DIARY_TAB: usize = 2;
/// The encyclopedia's and the tasks' tabs (6.1).
pub const ENCYCLOPEDIA_TAB: usize = 6;
pub const TASKS_TAB: usize = 0;
/// The filter's buttons (3.1).
pub const JOURNAL: usize = 0;
pub const NEWS: usize = 1;
/// The portion hiding the news view gives (3.2).
pub const NEWS_HIDDEN: &str = "ui_pda_news_hide";
/// The news view shows this many items at most (5.1).
pub const MAX_NEWS: usize = 50;
/// Every journal row's unread colour (4.3).
pub const UNREAD: Color = Color::rgba(0, 255, 0, 255);
/// An article picture's least size (4.4).
const PICTURE_MIN: f32 = 65.0;
/// The inventory icons' texture and cell size (4.4).
pub const ICON_TEXTURE: &str = "ui\\ui_icon_equipment";
const CELL: f32 = 50.0;
/// The rows' highlight (pda-controls.md 10): at pixel size, 20 units left
/// of the row.
pub const HIGHLIGHT: &str = "ui\\ui_pda_over_list";
const HIGHLIGHT_LEFT: f32 = 20.0;

/// An article's type (4.1): `article_type` compared ignoring letter case,
/// `encyclopedia` when absent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArticleType {
    Encyclopedia,
    Journal,
    Task,
    Info,
}

impl ArticleType {
    /// The type of an `article_type` value; `None` for any other value.
    /// TODO(#2014): such an article's type is unestablished (4.1); it is
    /// left out of the journal and sets no flag.
    pub fn of(value: Option<&str>) -> Option<Self> {
        let v = value.unwrap_or("encyclopedia");
        [
            ("encyclopedia", Self::Encyclopedia),
            ("journal", Self::Journal),
            ("task", Self::Task),
            ("info", Self::Info),
        ]
        .into_iter()
        .find(|(name, _)| v.eq_ignore_ascii_case(name))
        .map(|(_, t)| t)
    }
}

/// A text's measure in UI units (`text` 3.1, 4.2, 4.3).
pub trait Measure {
    /// The lines `text` wraps to at `width` (colour codes and `\n`); 0 for
    /// an empty text.
    fn lines(&self, font: UiFont, text: &[u8], width: f32) -> usize;
    /// The line height *t*.
    fn line_height(&self, font: UiFont) -> f32;
}

/// [`Measure`] in the game's fonts at a resolution.
struct FontMeasure {
    fonts: crate::core::text::Fonts,
    colors: ColorDefs,
    scale: (f32, f32),
}

impl Measure for FontMeasure {
    fn lines(&self, font: UiFont, text: &[u8], width: f32) -> usize {
        if text.is_empty() {
            return 0;
        }
        let font = self.fonts.get(font);
        split_complex(text, Color::WHITE, &self.colors)
            .map(|s| wrap(font, &s, width, self.scale.0).len())
            .unwrap_or(1)
    }

    fn line_height(&self, font: UiFont) -> f32 {
        self.fonts.get(font).line_height() / self.scale.1
    }
}

/// The player's news and information portions (with the known articles),
/// the level's.
pub struct Sources {
    pub news: SharedNews,
    pub portions: Option<SharedInfoPortions>,
}

/// What the tab changes of the window: the tabs' flags (`pda` 2.4) and
/// the portions given (`pda` 8).
pub struct Ctl<'a> {
    pub flags: &'a mut [bool; TABS],
    pub portions: &'a mut Vec<&'static str>,
}

/// The diary's view (3.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum View {
    Journal,
    News,
}

/// A filled item: its statics relative to the item (4.4, 5.2).
#[derive(Clone, Debug, PartialEq)]
struct Item {
    /// The template's `image` with the picture, `None` without one.
    image: Option<StaticDesc>,
    image_rect: Rect,
    text_desc: StaticDesc,
    text: Vec<u8>,
    text_rect: Rect,
    date: Option<(StaticDesc, Vec<u8>, Rect)>,
    height: f32,
    talk: bool,
}

/// The corner animation's state (pda-controls.md 7).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Anim {
    started: bool,
    playing: bool,
    elapsed: u64,
    last: u64,
    step: u64,
    frame: u64,
}

/// The diary tab's window.
pub struct Diary {
    layout: DiaryLayout,
    strings: Arc<StringTable>,
    measure: Box<dyn Measure>,
    sources: Option<Sources>,
    /// The inventory icons of the articles' `ltx` sections (4.4).
    icons: HashMap<String, Rect>,
    /// The filter's selected button (3.1).
    selected: usize,
    current: Option<View>,
    /// The diary's own flags (6.1).
    news_flag: bool,
    journal_flag: bool,
    info_flag: bool,
    /// The news view's rebuild mark (5.1).
    rebuild: bool,
    tree: Tree,
    /// The loaded articles, by the leaves' index (4.1).
    articles: Vec<Article>,
    /// The article pane's item (4.4).
    article: Option<Item>,
    news: Vec<Item>,
    list: Scroll,
    pane: Scroll,
    news_scroll: Scroll,
    /// The last arrow repeat, shared by the bars (options-screens.md 4.8).
    last_repeat: u64,
    anim: Anim,
    cursor: [f32; 2],
    /// The cursor over each filter button.
    over: [bool; 2],
    /// The row pressed, a node of the tree.
    pressed: Option<usize>,
}

impl Diary {
    /// The tab of a level, under the PDA's background at `origin`, its
    /// filter laid out and its texts measured in `fonts` (1, 3.1).
    pub fn load(
        tree: &dyn Vfs,
        data: &GameData,
        resolution: Resolution,
        fonts: &crate::core::text::Fonts,
        origin: (f32, f32),
    ) -> io::Result<Self> {
        let ui = |name| load_ui_file(tree, &data.aliases, name, resolution);
        let sx = resolution.scale().0;
        let width = |font, text: &[u8]| fonts.get(font).width(text) / sx;
        let layout = DiaryLayout::read(
            &ui(FILE)?,
            &ui(NEWS_FILE)?,
            &ui(ARTICLE_FILE)?,
            &ui(SCROLL_FILE)?,
            &data.colors,
            origin,
            &|k| data.text(k),
            &width,
        )?;
        let measure = FontMeasure {
            fonts: fonts.clone(),
            colors: data.colors.clone(),
            scale: resolution.scale(),
        };
        Ok(Self::new(
            layout,
            Arc::clone(&data.strings),
            Box::new(measure),
        ))
    }

    /// The tab of `layout`, its texts through `strings` and measured by
    /// `measure`.
    pub fn new(layout: DiaryLayout, strings: Arc<StringTable>, measure: Box<dyn Measure>) -> Self {
        let l = &layout;
        let list = Scroll::new(
            l.list.rect,
            l.list.item_height as i32,
            l.list.always_show_scroll,
            &l.scroll,
        );
        let view = |v: &layout::ViewDesc| {
            Scroll::new(
                v.rect,
                Scroll::view_step(v.rect.height),
                v.desc.always_show_scroll,
                &l.scroll,
            )
        };
        let pane = view(&l.article_view);
        let news_scroll = view(&l.news_view);
        Self {
            strings,
            measure,
            sources: None,
            icons: HashMap::new(),
            selected: JOURNAL,
            current: None,
            news_flag: false,
            journal_flag: false,
            info_flag: false,
            rebuild: false,
            tree: Tree::default(),
            articles: Vec::new(),
            article: None,
            news: Vec::new(),
            list,
            pane,
            news_scroll,
            last_repeat: 0,
            anim: Anim::default(),
            cursor: [0.0, 0.0],
            over: [false; 2],
            pressed: None,
            layout,
        }
    }

    pub fn layout(&self) -> &DiaryLayout {
        &self.layout
    }

    /// The level's news and portions; the inventory icons of the declared
    /// articles' `ltx` sections read from `system` (4.4).
    pub fn attach(&mut self, sources: Sources, system: &Config) {
        self.icons.clear();
        if let Some(p) = &sources.portions {
            let p = p.borrow();
            let d = p.declarations();
            for id in d.articles.ids() {
                let Some(section) = d.article(id).and_then(|a| a.ltx.clone()) else {
                    continue;
                };
                let cell = |key: &str| {
                    let v = system.get(&section, key)??;
                    Some(value::float(v) * CELL)
                };
                if let (Some(x), Some(y), Some(w), Some(h)) = (
                    cell("inv_grid_x"),
                    cell("inv_grid_y"),
                    cell("inv_grid_width"),
                    cell("inv_grid_height"),
                ) {
                    self.icons.insert(section, Rect::new(x, y, w, h));
                }
            }
        }
        self.sources = Some(sources);
    }

    /// The diary becomes the active tab (3.2 occasion 1).
    pub fn show(&mut self, ctl: &mut Ctl) {
        self.show_selected(ctl);
    }

    /// A news item added (6.1): the diary tab's flag, the news flag and
    /// the news view's rebuild mark (5.1).
    pub fn news_added(&mut self, flags: &mut [bool; TABS]) {
        flags[DIARY_TAB] = true;
        self.news_flag = true;
        self.rebuild = true;
    }

    /// An article of type `t` received (6.1): the tab flags and the
    /// diary's own. TODO(#740): the HUD's flashing icon.
    pub fn article_received(&mut self, t: ArticleType, flags: &mut [bool; TABS]) {
        match t {
            ArticleType::Journal => {
                flags[DIARY_TAB] = true;
                self.journal_flag = true;
            }
            ArticleType::Info => {
                flags[DIARY_TAB] = true;
                self.info_flag = true;
            }
            // The encyclopedia's and tasks' windows' own marks are their
            // tabs' (PD-10, PD-7).
            ArticleType::Encyclopedia => flags[ENCYCLOPEDIA_TAB] = true,
            ArticleType::Task => flags[TASKS_TAB] = true,
        }
    }

    /// 3.2: the current view hidden, then the selected one shown.
    fn show_selected(&mut self, ctl: &mut Ctl) {
        match self.current.take() {
            Some(View::Journal) => {
                self.tree.clear();
                self.list.reset();
                self.article = None;
                self.pane.reset();
                self.articles.clear();
                self.pressed = None;
            }
            Some(View::News) => ctl.portions.push(NEWS_HIDDEN),
            None => {}
        }
        if self.selected == JOURNAL {
            self.current = Some(View::Journal);
            self.build_journal();
            // 6.3: every flag.
            ctl.flags.fill(false);
            self.news_flag = false;
            self.journal_flag = false;
            self.info_flag = false;
        } else {
            self.current = Some(View::News);
            self.build_news();
            ctl.flags[DIARY_TAB] = false;
            self.news_flag = false;
        }
    }

    /// The string-table text of `key` (`text` 1.4).
    fn text(&self, key: &str) -> Vec<u8> {
        encode(self.strings.get(key))
    }

    /// 4.1: the player's known articles of the journal type, in order,
    /// added to the tree.
    fn build_journal(&mut self) {
        self.tree.clear();
        self.articles.clear();
        let portions = self.sources.as_ref().and_then(|s| s.portions.clone());
        if let Some(p) = portions {
            let p = p.borrow();
            for known in p.articles() {
                if ArticleType::of(known.article_type.as_deref()) != Some(ArticleType::Journal) {
                    continue;
                }
                let Some(a) = p.declarations().article(&known.id) else {
                    continue;
                };
                // 4.2 step 1: an empty group gives no part (believed).
                let parts: Vec<Vec<u8>> = if a.group.is_empty() {
                    Vec::new()
                } else {
                    a.group.split('/').map(|k| self.text(k)).collect()
                };
                let index = self.articles.len();
                self.articles.push(a.clone());
                let name = self.text(&a.name);
                self.tree.add_article(&parts, name, index);
            }
        }
        self.update_list();
    }

    fn update_list(&mut self) {
        let rows = self.tree.rows().len() as f32;
        self.list.set_content(rows * self.layout.list.item_height);
    }

    /// 5.1: the newest 50 of the player's news, newest first.
    fn build_news(&mut self) {
        self.news_scroll.reset();
        let mut items = Vec::new();
        if let Some(s) = &self.sources {
            let news = s.news.borrow();
            for n in news.items().iter().rev().take(MAX_NEWS) {
                items.push(self.news_item(n));
            }
        }
        self.news = items;
        let heights: Vec<f32> = self.news.iter().map(|i| i.height).collect();
        let (_, content) = self.layout.news_view.desc.layout(&heights);
        self.news_scroll.set_content(content);
        self.rebuild = false;
    }

    /// The text static's height for `text` (5.2 step 1): *n* · *t*, the
    /// line gap believed 0.
    fn text_height(&self, desc: &StaticDesc, text: &[u8]) -> f32 {
        let font = (desc.text.as_ref())
            .and_then(|t| t.font)
            .unwrap_or(UiFont::DEFAULT);
        let lines = self.measure.lines(font, text, desc.window.width);
        lines as f32 * self.measure.line_height(font)
    }

    /// A news item's window (5.2).
    fn news_item(&self, n: &crate::core::news::NewsItem) -> Item {
        let talk = n.news_type == crate::core::news::TALK_RECORD;
        let t = if talk {
            &self.layout.talk_item
        } else {
            &self.layout.news_item
        };
        // 1: through the string table, a text that is not a key as it is.
        let key = cp1251::decode(&n.text);
        let text = if self.strings.contains(&key) {
            self.text(&key)
        } else {
            n.text.clone()
        };
        let text_rect = Rect {
            height: self.text_height(&t.text, &text),
            ..t.text.window.rect()
        };
        // 2: the date, `time` 2.2.
        let s = crate::script::time::split(n.time);
        let date_text = format!(
            "{:02}/{:02}/{:04} {:02}:{:02}",
            s.day, s.month, s.year, s.hour, s.minute
        );
        let date = t.date.as_ref().map(|d| {
            let font = (d.text.as_ref())
                .and_then(|t| t.font)
                .unwrap_or(UiFont::DEFAULT);
            let r = Rect {
                height: self.measure.line_height(font),
                ..d.window.rect()
            };
            (d.clone(), date_text.into_bytes(), r)
        });
        // 3: the picture. TODO(#2014): an empty texture name is
        // unestablished; nothing is drawn.
        let texture = cp1251::decode(&n.texture);
        let image = (!texture.is_empty()).then(|| {
            let mut d = t.image.clone();
            let [x, y, w, h] = n.rect;
            d.texture = Some(TextureRef {
                name: texture,
                rect: Some(Rect::new(x, y, w, h)),
                color: Color::WHITE,
            });
            d
        });
        let image_rect = t.image.window.rect();
        // 4: the height.
        let mut height = text_rect.y + text_rect.height;
        if let Some((_, _, r)) = &date {
            height = height.max(r.y + r.height);
        }
        height = height.max(image_rect.y + image_rect.height);
        Item {
            image,
            image_rect,
            text_desc: t.text.clone(),
            text,
            text_rect,
            date,
            height,
            talk,
        }
    }

    /// The article window of `a` (4.4).
    fn article_item(&self, a: &Article) -> Item {
        let t: &ItemDesc = &self.layout.article_item;
        let width = t.window.width;
        let picture = match (&a.ltx, &a.texture) {
            (Some(section), _) => self.icons.get(section).map(|r| TextureRef {
                name: ICON_TEXTURE.to_owned(),
                rect: Some(*r),
                color: Color::WHITE,
            }),
            (None, Some(e)) => TextureRef::read(e, &ColorDefs::default()).map(|mut r| {
                r.color = Color::WHITE;
                r
            }),
            (None, None) => None,
        };
        let mut image_rect = t.image.window.rect();
        let image = picture.map(|p| {
            // A texture without its rectangle counts 0 × 0: the box's least
            // size (our reading; every shipped picture gives one).
            let (w, h) = p.rect.map_or((0.0, 0.0), |r| (r.width, r.height));
            image_rect.width = w.max(PICTURE_MIN);
            image_rect.height = h.max(PICTURE_MIN);
            image_rect.x = ((width - image_rect.width) / 2.0).max(0.0);
            let mut d = t.image.clone();
            d.window.width = image_rect.width;
            d.window.height = image_rect.height;
            d.texture = Some(p);
            d
        });
        let text = self.text(&a.text);
        let top = image_rect.y + image_rect.height;
        let text_rect = Rect {
            y: top,
            height: self.text_height(&t.text, &text),
            ..t.text.window.rect()
        };
        Item {
            image,
            image_rect,
            text_desc: t.text.clone(),
            text,
            height: top + text_rect.height,
            text_rect,
            date: None,
            talk: false,
        }
    }

    /// The filter button under `p`.
    fn filter_at(&self, p: [f32; 2]) -> Option<usize> {
        (self.layout.filter.iter()).position(|b| dialog::contains(b.rect, p))
    }

    /// The journal list's row under `p`: its tree node.
    fn row_at(&self, p: [f32; 2]) -> Option<usize> {
        let l = &self.layout.list;
        if self.current != Some(View::Journal) || !dialog::contains(l.rect, p) {
            return None;
        }
        if self.list.shows_bar() && dialog::contains(self.list.bar_rect(), p) {
            return None;
        }
        let y = p[1] - l.rect.y + self.list.pos as f32;
        let i = (y / l.item_height).floor();
        (i >= 0.0)
            .then(|| self.tree.rows().get(i as usize).copied())
            .flatten()
    }

    /// One event with the cursor at `cursor` (7); whether the tab took it.
    pub fn event(&mut self, e: Ev, cursor: [f32; 2], ctl: &mut Ctl) -> bool {
        self.cursor = cursor;
        // 3.1, pda-controls.md 5: a left press on the button not selected;
        // a press counted as a double click does not switch.
        if let Ev::Press { double } = e
            && let Some(i) = self.filter_at(cursor)
        {
            if !double && i != self.selected {
                self.selected = i;
                self.show_selected(ctl);
            }
            return true;
        }
        match self.current {
            Some(View::Journal) => {
                if self.pane.event(e, cursor) || self.list.event(e, cursor) {
                    self.pressed = None;
                    return true;
                }
                match e {
                    Ev::Press { .. } => {
                        self.pressed = self.row_at(cursor);
                        self.pressed.is_some()
                    }
                    // A row is clicked by a press and a release on it (our
                    // reading of the list's click, as a button's).
                    Ev::Release => match self.pressed.take() {
                        Some(node) if self.row_at(cursor) == Some(node) => {
                            self.row_clicked(node);
                            true
                        }
                        _ => false,
                    },
                    _ => false,
                }
            }
            Some(View::News) => self.news_scroll.event(e, cursor),
            None => false,
        }
    }

    /// 4.4: the pane emptied, a leaf's article shown, then the row handles
    /// the click (pda-controls.md 10).
    fn row_clicked(&mut self, node: usize) {
        self.article = None;
        self.pane.reset();
        if !self.tree.is_group(node)
            && let Some(a) = self.tree.nodes[node].article
        {
            let item = self.article_item(&self.articles[a]);
            let (_, content) = self.layout.article_view.desc.layout(&[item.height]);
            self.pane.set_content(content);
            self.article = Some(item);
        } else {
            self.pane.set_content(0.0);
        }
        self.tree.click(node);
        self.update_list();
    }

    /// One frame while the tab is shown: the corner animation on the
    /// interface clock `now` (pda-controls.md 7), the news view's rebuild
    /// (5.1), the held arrows on the global clock and the cursor's flags.
    pub fn update(&mut self, now: u64, global_ms: u64, cursor: [f32; 2], held: bool) {
        self.cursor = cursor;
        self.update_anim(now);
        if self.current == Some(View::News) && self.rebuild {
            self.build_news();
        }
        let r = &mut self.last_repeat;
        match self.current {
            Some(View::Journal) => {
                self.list.held(cursor, held, global_ms, r);
                self.pane.held(cursor, held, global_ms, r);
            }
            Some(View::News) => self.news_scroll.held(cursor, held, global_ms, r),
            None => {}
        }
        for (i, b) in self.layout.filter.iter().enumerate() {
            self.over[i] = dialog::contains(b.rect, cursor);
        }
    }

    /// pda-controls.md 7: the frame shown after this update.
    fn update_anim(&mut self, now: u64) {
        let d = &self.layout.anim;
        let a = &mut self.anim;
        if !a.started {
            a.started = true;
            a.playing = d.autoplay;
            a.last = now;
        }
        if !a.playing || d.frames == 0 {
            a.last = now;
            return;
        }
        if a.step == 0 {
            a.step = d.duration.div_ceil(u64::from(d.frames)).max(1);
            a.frame = 0;
            a.last = now;
            return;
        }
        a.elapsed += now.saturating_sub(a.last);
        a.last = now;
        if a.elapsed > d.duration {
            a.elapsed = 0;
            if !d.cyclic {
                a.playing = false;
            }
        }
        a.frame = a.elapsed / a.step;
    }

    /// The rectangles a gamepad's cursor snaps to: the filter's buttons,
    /// the shown rows and the bars' arrows.
    pub fn cursor_targets(&self) -> Vec<Rect> {
        let mut out: Vec<Rect> = self.layout.filter.iter().map(|b| b.rect).collect();
        let bars: Vec<&Scroll> = match self.current {
            Some(View::Journal) => {
                let l = &self.layout.list;
                let rows = self.tree.rows().len();
                for i in 0..rows {
                    let y = l.rect.y + i as f32 * l.item_height - self.list.pos as f32;
                    let r = Rect::new(l.rect.x, y, l.rect.width, l.item_height);
                    if r.y >= l.rect.y && r.y + r.height <= l.rect.y + l.rect.height {
                        out.push(r);
                    }
                }
                vec![&self.list, &self.pane]
            }
            Some(View::News) => vec![&self.news_scroll],
            None => Vec::new(),
        };
        for b in bars.into_iter().filter(|b| b.shows_bar()) {
            out.extend([b.arrow_rect(true), b.arrow_rect(false)]);
        }
        out
    }

    /// The filter's buttons, for the window's hints (pda-controls.md 6).
    pub fn filter_rects(&self) -> Vec<Rect> {
        self.layout.filter.iter().map(|b| b.rect).collect()
    }

    /// The tab (2): the left frame with its header, filter, corner
    /// animation and the journal list, the right frame with its header
    /// and the article pane or the news view, then the marks (6.2).
    pub fn draw(&self, ctx: &mut Ctx, s: &mut Scene, flags: &[bool; TABS]) -> io::Result<()> {
        let l = &self.layout;
        if let Some(base) = &l.left_frame.base {
            ctx.frame_window(s, "pda diary left frame", base, l.left_frame.rect)?;
        }
        if let Some(base) = &l.left_header.base {
            let r = l.left_header.rect;
            ctx.frame_line(s, "pda diary left header", base, (r.x, r.y), r.width)?;
        }
        self.draw_filter(ctx, s)?;
        self.draw_anim(ctx, s)?;
        if self.current == Some(View::Journal) {
            self.draw_rows(ctx, s)?;
        }
        if let Some(base) = &l.right_frame.base {
            ctx.frame_window(s, "pda diary right frame", base, l.right_frame.rect)?;
        }
        if let Some(base) = &l.right_header.base {
            let r = l.right_header.rect;
            ctx.frame_line(s, "pda diary right header", base, (r.x, r.y), r.width)?;
        }
        match self.current {
            Some(View::Journal) => {
                let items: Vec<&Item> = self.article.iter().collect();
                self.draw_view(ctx, s, &l.article_view, &self.pane, &items, "article")?;
            }
            Some(View::News) => {
                let items: Vec<&Item> = self.news.iter().collect();
                self.draw_view(ctx, s, &l.news_view, &self.news_scroll, &items, "news")?;
            }
            None => {}
        }
        self.draw_marks(ctx, s, flags)
    }

    fn draw_filter(&self, ctx: &mut Ctx, s: &mut Scene) -> io::Result<()> {
        for (i, b) in self.layout.filter.iter().enumerate() {
            let (mut tb, font) = TextBox::of_static(&b.desc, b.rect);
            tb.align = (b.desc.text.as_ref())
                .and_then(|t| t.align)
                .unwrap_or(HAlign::Centre);
            tb.vert_align = VAlign::Centre;
            tb.complex = false;
            let look = if i == self.selected {
                "t"
            } else if self.over[i] {
                "h"
            } else {
                "e"
            };
            tb.color = dialog::look_color(&b.desc, look, tb.color);
            if let Some(key) = b.desc.text.as_ref().and_then(|t| t.key.as_deref()) {
                let layer = format!("pda diary filter {i}");
                ctx.text(s, &layer, &self.text(key), &tb, font)?;
            }
        }
        for (i, sep) in self.layout.separators.iter().enumerate() {
            let tb = TextBox {
                rect: sep.rect,
                offset: (0.0, 0.0),
                align: HAlign::Left,
                vert_align: VAlign::Top,
                complex: false,
                color: SEPARATOR_COLOR,
                line_gap: 0.0,
            };
            let layer = format!("pda diary separator {i}");
            ctx.text(s, &layer, SEPARATOR.as_bytes(), &tb, sep.font)?;
        }
        Ok(())
    }

    fn draw_anim(&self, ctx: &mut Ctx, s: &mut Scene) -> io::Result<()> {
        let d = &self.layout.anim;
        let Some(t) = &d.desc.texture else {
            return Ok(());
        };
        let columns = u64::from(d.columns.max(1));
        let (fw, fh) = d.frame_size;
        let k = self.anim.frame;
        let tex = Rect::new(
            (k % columns) as f32 * fw + d.offset.0,
            (k / columns) as f32 * fh + d.offset.1,
            fw,
            fh,
        );
        let r = Rect::new(d.rect.x, d.rect.y, fw, fh);
        let desc = picture_desc(&t.name, r, Some(tex), t.color);
        ctx.picture(s, "pda diary anim", &desc, r, 0.0, 0, false, None)
    }

    /// The journal list's rows (4.2, 4.3; pda-controls.md 10), clipped to
    /// the list and the highlight's reach, then its bar.
    fn draw_rows(&self, ctx: &mut Ctx, s: &mut Scene) -> io::Result<()> {
        let l = &self.layout.list;
        let start = s.sprites.len();
        let over = self.row_at(self.cursor);
        for (i, node) in self.tree.rows().into_iter().enumerate() {
            let y = l.rect.y + i as f32 * l.item_height - self.list.pos as f32;
            if y + l.item_height <= l.rect.y || y >= l.rect.y + l.rect.height {
                continue;
            }
            let row = Rect::new(l.rect.x, y, l.rect.width, l.item_height);
            if over == Some(node) {
                // At its pixel size (no `stretch`): the rectangle's size
                // does not matter.
                let r = Rect::new(row.x - HIGHLIGHT_LEFT, row.y, 1.0, 1.0);
                let desc = picture_desc(HIGHLIGHT, r, None, Color::WHITE);
                ctx.picture(s, "pda diary highlight", &desc, r, 0.0, 0, false, None)?;
            }
            let font = if self.tree.is_group(node) {
                l.root_font
            } else {
                l.item_font
            };
            let color = if self.tree.is_read(node) {
                font.color
            } else {
                UNREAD
            };
            // The caption at the row's top-left (our reading: the row's
            // text placement is not stated).
            let tb = TextBox {
                rect: row,
                offset: (0.0, 0.0),
                align: HAlign::Left,
                vert_align: VAlign::Top,
                complex: false,
                color,
                line_gap: 0.0,
            };
            let caption = self.tree.caption(node);
            ctx.text(s, &format!("pda diary row {i}"), &caption, &tb, font.font)?;
        }
        let r = l.rect;
        let clip = Rect::new(
            r.x - HIGHLIGHT_LEFT,
            r.y,
            r.width + HIGHLIGHT_LEFT,
            r.height,
        );
        s.clip_from(start, pixels(clip, ctx.scale()));
        self.list
            .draw(ctx, s, "pda diary list bar", &self.layout.scroll)
    }

    /// A scroll view's items (`layout` 9.1) clipped to it, then its bar.
    fn draw_view(
        &self,
        ctx: &mut Ctx,
        s: &mut Scene,
        view: &layout::ViewDesc,
        scroll: &Scroll,
        items: &[&Item],
        name: &str,
    ) -> io::Result<()> {
        let heights: Vec<f32> = items.iter().map(|i| i.height).collect();
        let (positions, _) = view.desc.layout(&heights);
        let start = s.sprites.len();
        let clip = view.desc.clip();
        let clip = Rect::new(
            view.rect.x + clip.x,
            view.rect.y + clip.y,
            clip.width,
            clip.height,
        );
        for (j, (item, (x, y))) in items.iter().zip(positions).enumerate() {
            let (ix, iy) = (view.rect.x + x, view.rect.y + y - scroll.pos as f32);
            if iy >= clip.y + clip.height || iy + item.height <= clip.y {
                continue;
            }
            let at = |r: Rect| Rect::new(ix + r.x, iy + r.y, r.width, r.height);
            if let Some(image) = &item.image {
                let layer = format!("pda diary {name} {j} image");
                ctx.picture(s, &layer, image, at(item.image_rect), 0.0, 0, false, None)?;
            }
            let (tb, font) = TextBox::of_static(&item.text_desc, at(item.text_rect));
            ctx.text(
                s,
                &format!("pda diary {name} {j} text"),
                &item.text,
                &tb,
                font,
            )?;
            if let Some((desc, text, r)) = &item.date {
                let (tb, font) = TextBox::of_static(desc, at(*r));
                ctx.text(s, &format!("pda diary {name} {j} date"), text, &tb, font)?;
            }
        }
        s.clip_from(start, pixels(clip, ctx.scale()));
        scroll.draw(
            ctx,
            s,
            &format!("pda diary {name} bar"),
            &self.layout.scroll,
        )
    }

    /// The marks before the filter's buttons (6.2): "updated" when the
    /// diary tab's flag or the button's own flag is set.
    fn draw_marks(&self, ctx: &mut Ctx, s: &mut Scene, flags: &[bool; TABS]) -> io::Result<()> {
        for (i, updated) in self.marks(flags).into_iter().enumerate() {
            let l = &self.layout;
            let mark = if updated {
                &l.updated_mark
            } else {
                &l.old_mark
            };
            let Some(t) = &mark.texture else { continue };
            let b = &l.filter[i];
            let r = Rect::new(b.mark.0, b.mark.1, mark.window.width, mark.window.height);
            let mut desc = picture_desc(&t.name, r, t.rect, t.color);
            desc.stretch = mark.stretch;
            let layer = format!("pda diary mark {i}");
            ctx.picture(s, &layer, &desc, r, 0.0, 0, false, None)?;
        }
        Ok(())
    }

    /// Whether each filter button's mark shows "updated" (6.2).
    fn marks(&self, flags: &[bool; TABS]) -> [bool; 2] {
        let tab = flags[DIARY_TAB];
        [tab || self.journal_flag, tab || self.news_flag]
    }

    /// What tests observe.
    pub fn state(&self, flags: &[bool; TABS]) -> DiaryState {
        let l = &self.layout;
        let item = |i: &Item| ItemState {
            talk: i.talk,
            text: cp1251::decode(&i.text),
            text_rect: rect(i.text_rect),
            date: i.date.as_ref().map(|(_, t, _)| cp1251::decode(t)),
            image: i.image.as_ref().map(|_| rect(i.image_rect)),
            picture: (i.image.as_ref())
                .and_then(|d| d.texture.as_ref())
                .map(|t| (t.name.clone(), t.rect.map(rect))),
            height: i.height,
        };
        DiaryState {
            selected: self.selected,
            view: self.current,
            news_flag: self.news_flag,
            journal_flag: self.journal_flag,
            info_flag: self.info_flag,
            marks: self.marks(flags),
            filter: l.filter.iter().map(|b| rect(b.rect)).collect(),
            filter_marks: l.filter.iter().map(|b| [b.mark.0, b.mark.1]).collect(),
            rows: (self.tree.rows().into_iter())
                .map(|n| RowState {
                    caption: cp1251::decode(&self.tree.caption(n)),
                    group: self.tree.is_group(n),
                    read: self.tree.is_read(n),
                })
                .collect(),
            article: self.article.as_ref().map(item),
            news: self.news.iter().map(item).collect(),
            list_pos: self.list.pos,
            pane_pos: self.pane.pos,
            news_pos: self.news_scroll.pos,
            anim_frame: self.anim.frame,
        }
    }
}

fn rect(r: Rect) -> [f32; 4] {
    [r.x, r.y, r.width, r.height]
}

/// A journal row as tests see it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RowState {
    pub caption: String,
    pub group: bool,
    pub read: bool,
}

/// An item as tests see it: rectangles relative to the item.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ItemState {
    pub talk: bool,
    pub text: String,
    pub text_rect: [f32; 4],
    pub date: Option<String>,
    pub image: Option<[f32; 4]>,
    /// The picture's texture and its rectangle.
    pub picture: Option<(String, Option<[f32; 4]>)>,
    pub height: f32,
}

/// The diary as tests see it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DiaryState {
    pub selected: usize,
    pub view: Option<View>,
    pub news_flag: bool,
    pub journal_flag: bool,
    pub info_flag: bool,
    /// Each filter button's mark "updated" (6.2).
    pub marks: [bool; 2],
    pub filter: Vec<[f32; 4]>,
    pub filter_marks: Vec<[f32; 2]>,
    pub rows: Vec<RowState>,
    pub article: Option<ItemState>,
    pub news: Vec<ItemState>,
    pub list_pos: i32,
    pub pane_pos: i32,
    pub news_pos: i32,
    pub anim_frame: u64,
}
