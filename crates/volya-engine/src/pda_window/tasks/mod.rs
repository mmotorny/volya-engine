// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The PDA's tasks tab (docs/behavior/pda-tasks.md, cited by section): the
//! list of the player's tasks and their objectives (3), the filter (4),
//! the right pane showing the map pane ([`MapWindow`], pda-map.md) or the
//! description view with the task's articles (7), the clicks (5), showing
//! a task's objective (6), choosing the active objective (8), the time
//! texts (9), showing and hiding (12). Its files are [`layout`]'s.
//!
//! What the tab reads of the game is a [`TasksSource`] the app builds from
//! the scripts' story each frame: the player's tasks (script API P 4), the
//! known articles and, for each objective, the place of its map spot.
//! The choices of 8 go back as [`Request`]s.
//!
//! **What waits**: an objective's map spot needs its location's level-map
//! or mini-map mark, `hud-scope` spec 11's (#178); the articles' group,
//! text and picture are PD-9's (#913). Without them the app gives no spot
//! and no article content (#2030, #2031): no objective shows its map
//! button, and the description view stays empty.
//!
//! **Input**: the mouse as pda-controls.md states, touch and the gamepad
//! through the window's cursor (`super`): the items, their buttons, the
//! filter, the scroll bars and the map pane take presses; the wheel
//! scrolls the lists. The right and middle mouse buttons press the check
//! buttons (PD-2 4).

mod draw;
pub mod layout;
#[cfg(test)]
pub(crate) mod tests;

use std::io;

use serde::Serialize;

use super::map::{MapFrame, MapWindow};
use crate::core::info_portions::KnownArticle;
use crate::core::input::{Action, Control, Input, MouseButton};
use crate::core::text::Fonts;
use crate::core::ui::load_ui_file;
use crate::core::vfs::{self, Vfs};
use crate::data::GameData;
use crate::dialog::{self, Ev, PushButton, Pushed};
use crate::script::story::{COMPLETED, FAIL, IN_PROGRESS, Icon, Objective, PlayerTasks, TaskRef};
use crate::talk_window::Measure;
pub use draw::{ArticleState, HintKey, ItemState, TasksState};
use layout::{ListDesc, TasksLayout};
use volya_engine_formats::cp1251;
use volya_engine_formats::lanims::ColourAnimations;
use volya_engine_formats::text::font::UiFont;
use volya_engine_formats::text::layout::{split_complex, wrap};
use volya_engine_formats::ui::layout::{Rect, StaticDesc};
use volya_engine_formats::ui::{Color, Resolution};

/// The switch button's picture bases (3.3 step 5): map mode, description
/// mode.
pub const SHOW_TEXT: &str = "ui_icons_newPDA_showtext";
pub const SHOW_MAP: &str = "ui_icons_newPDA_showmap";
/// The state pictures (3.4 step 3), by state: failed, in progress,
/// completed.
pub const STATE_TEXTURES: [&str; 3] = [
    "ui_icons_PDA_subtask_failed",
    "ui_icons_PDA_subtask_active",
    "ui_icons_PDA_subtask_accomplished",
];
/// The remaining time's word and units (3.5, 9.2): «Осталось», then
/// months, days, hours, minutes, seconds.
pub const REMAINING_KEYS: [&str; 6] = [
    "ui_st_time_remains",
    "ui_st_months",
    "ui_st_days",
    "ui_st_hours",
    "ui_st_mins",
    "ui_st_secs",
];
/// The known articles' type shown here (7.1), compared ignoring case.
pub const TASK_ARTICLE: &str = "task";
/// A held arrow repeats every more than this, milliseconds
/// (options-screens.md 4.8).
const REPEAT_MS: u64 = 100;
/// The single nearest to 0.001 (colour-animations.md 4.2).
const MS: f32 = f32::from_bits(0x3A83_126F);

/// Where an objective's map spot is (3.5, 6 step 1): its location's level
/// and its target's world (x, z).
#[derive(Clone, Debug, PartialEq)]
pub struct SpotPlace {
    pub level: String,
    pub position: [f32; 2],
}

/// What the tab shows of an article (7.2): PD-9's.
#[derive(Clone, Debug, PartialEq)]
pub struct ArticleContent {
    /// Its `group` (7.1); empty without one.
    pub group: Vec<u8>,
    /// Its text's string key.
    pub text: Vec<u8>,
    /// Its picture: a texture and its rectangle (pixels).
    pub picture: Option<(String, Rect)>,
}

/// What the tab reads of the game (3, 6, 7).
pub struct TasksSource<'a> {
    /// The player's tasks in their order and the active objective; none
    /// without a player (3.2 step 2).
    pub tasks: Option<&'a PlayerTasks>,
    /// An objective's map spot (3.5), if it has one.
    pub spot: &'a dyn Fn(&Objective) -> Option<SpotPlace>,
    /// The player's known articles in their order (7.1).
    pub articles: &'a [KnownArticle],
    /// An article's content by id (PD-9), if known.
    pub article: &'a dyn Fn(&str) -> Option<ArticleContent>,
}

/// What the tab asks of the game.
#[derive(Clone, Debug)]
pub enum Request {
    /// The player's active task and objective become these (8): a task and
    /// an objective's index, or none.
    SetActive(Option<(TaskRef, usize)>),
}

/// The right pane's mode (1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Map,
    Description,
}

/// What an event reads of the game: the string table, the source and the
/// global clock, milliseconds.
#[derive(Clone, Copy)]
pub struct Cx<'a> {
    pub data: &'a GameData,
    pub source: Option<&'a TasksSource<'a>>,
    pub global_ms: u64,
}

/// One frame of the shown tab.
pub struct TasksFrame<'a> {
    pub data: &'a GameData,
    pub source: Option<&'a TasksSource<'a>>,
    /// The game's current time, game milliseconds (3.5).
    pub game_time: u64,
    /// The interface clock, milliseconds (the animations).
    pub now: u64,
    /// The map pane's frame.
    pub map: MapFrame<'a>,
}

/// A task item's own state (3.3, 3.5).
#[derive(Clone, Debug, PartialEq)]
struct TaskItem {
    icon: Icon,
    title: Vec<u8>,
    caption_height: f32,
    /// `caption_time`'s y and text.
    time_y: f32,
    received: String,
    /// `rem_time`'s y while shown, and its text.
    rem_y: Option<f32>,
    remaining: String,
    /// The mode the switch's picture base was last set for.
    seen: Mode,
    checked: bool,
}

/// An objective item's own state (3.4, 3.5).
#[derive(Clone, Debug, PartialEq)]
struct ObjectiveItem {
    text: Vec<u8>,
    text_height: f32,
    state: i32,
    color: Color,
    active: bool,
    /// The active picture's colour animation start, seconds of the
    /// interface clock (colour-animations.md 4.2).
    active_start: Option<f32>,
    active_color: Color,
    show_shown: bool,
    show_checked: bool,
}

#[derive(Clone, Debug, PartialEq)]
enum Kind {
    Task(TaskItem),
    Objective(ObjectiveItem),
}

/// A list item (3): a push button over its rectangle.
#[derive(Clone, Debug)]
struct Item {
    task: TaskRef,
    /// The objective's index, 0 for the task item.
    n: usize,
    height: f32,
    button: PushButton,
    /// The cursor over its check button.
    check_over: bool,
    kind: Kind,
}

/// An article item (7.2).
#[derive(Clone, Debug, PartialEq)]
struct ArticleItem {
    id: String,
    /// The picture's texture, rectangle (pixels) and place relative to the
    /// item.
    picture: Option<(String, Rect)>,
    image: Rect,
    text: Vec<u8>,
    text_y: f32,
    text_height: f32,
    height: f32,
}

/// A vertical scroll bar's values (options-screens.md 4.8 with the
/// profile's thickness *t*, pda-controls.md 11).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Bar {
    pos: i32,
    max: i32,
    /// The bar's length *H*.
    length: f32,
    t: f32,
}

impl Bar {
    fn page(&self) -> i32 {
        self.length as i32
    }

    fn step(&self) -> i32 {
        ((0.1 * self.length) as i32).max(1)
    }

    fn limit(&self) -> i32 {
        (self.max - self.page() + 1).max(0)
    }

    fn n(&self) -> i32 {
        (self.max - self.page() + 1).max(1)
    }

    fn work(&self) -> i32 {
        (self.length - 2.0 * self.t) as i32
    }

    fn set(&mut self, pos: i32) {
        self.pos = pos.clamp(0, self.limit());
    }

    fn scroll(&mut self, steps: i32) {
        self.set(self.pos + steps * self.step());
    }

    fn box_length(&self) -> f32 {
        let room = self.length - 2.0 * self.t;
        let l = if self.max > 0 {
            self.work() as f32 * self.page() as f32 / self.max as f32
        } else {
            room
        };
        let low = self.t.min(room);
        l.clamp(low, room.max(low))
    }

    fn box_start(&self) -> f32 {
        let l = self.box_length();
        let n = self.n();
        let t = self.t as i32;
        let top = (self.pos * (self.work() - l as i32) + n * t) / n;
        (top as f32).clamp(self.t, (self.length - self.t - l).max(self.t))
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
}

/// Which scroll view: the task list or the description view's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum View {
    List,
    Articles,
}

/// What the left button holds (options-screens.md 4.7, 4.8).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Grab {
    /// A drag over the view, from this y.
    View(View, f32),
    Arrow(View, bool),
    /// The box, grabbed this far from its start.
    Box(View, f32),
}

/// The animated corner picture's state (pda-controls.md 7).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct AnimState {
    started: bool,
    elapsed: i64,
    last: u64,
    playing: bool,
    frame: i64,
}

/// The tasks tab.
pub struct TasksTab {
    layout: TasksLayout,
    map: MapWindow,
    measure: Measure,
    filter: usize,
    mode: Mode,
    items: Vec<Item>,
    list: Bar,
    articles: Vec<ArticleItem>,
    descr: Bar,
    shown: bool,
    /// The list is to be filled again at the next update (3.1).
    rebuild: bool,
    /// Counts the list's fillings (the buttons' hints start again).
    generation: u64,
    anim: AnimState,
    filter_over: Vec<bool>,
    cursor: [f32; 2],
    grab: Option<Grab>,
    last_repeat: u64,
    left_was_held: bool,
    requests: Vec<Request>,
    fatal: Option<String>,
}

/// One item's place: its index and absolute top-left (scrolled).
type Placement = (usize, f32, f32);

impl TasksTab {
    /// The tab of a level (1), its parent at `origin` (pda-window.md 2.1),
    /// its texts measured in `fonts` at `resolution`.
    pub fn load(
        tree: &dyn Vfs,
        data: &GameData,
        resolution: Resolution,
        fonts: &Fonts,
        origin: (f32, f32),
    ) -> io::Result<Self> {
        let ui = |name| load_ui_file(tree, &data.aliases, name, resolution);
        let path = data.aliases.path("$game_data$", "lanims.xr")?;
        let animations = match vfs::read(tree, &path) {
            Ok(bytes) => ColourAnimations::parse(&bytes)
                .map_err(|e| io::Error::new(e.kind(), format!("{path}: {e}")))?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => ColourAnimations::default(),
            Err(e) => return Err(e),
        };
        let layout = TasksLayout::read(
            &ui(layout::FILE)?,
            origin,
            &ui(layout::ITEMS_FILE)?,
            &ui(layout::ARTICLES_FILE)?,
            &ui("scroll_bar.xml")?,
            &data.colors,
            &animations,
        )?;
        let r = layout.right_frame;
        let map = MapWindow::load_from(
            tree,
            data,
            resolution,
            fonts,
            layout::FILE,
            layout::MAP_ELEMENT,
            (r.x, r.y),
        )?;
        let (sx, sy) = resolution.scale();
        let (fonts, colors) = (fonts.clone(), data.colors.clone());
        let measure: Measure = Box::new(move |font, text, width, complex| {
            let f = fonts.get(font);
            let t = f.line_height() / sy;
            if !complex {
                return t;
            }
            let lines = split_complex(text, Color::WHITE, &colors)
                .map_or(1, |segments| wrap(f, &segments, width, sx).len());
            lines as f32 * t
        });
        Ok(Self::new(layout, map, measure))
    }

    /// The tab of `layout` with the map pane `map`, texts measured by
    /// `measure` (1: the initial state).
    pub fn new(layout: TasksLayout, map: MapWindow, measure: Measure) -> Self {
        let list = bar_of(&layout.list, 0.0);
        let descr = bar_of(&layout.descr_list, 0.0);
        Self {
            filter_over: vec![false; layout.filter.len()],
            layout,
            map,
            measure,
            filter: 0,
            mode: Mode::Map,
            items: Vec::new(),
            list,
            articles: Vec::new(),
            descr,
            shown: false,
            rebuild: false,
            generation: 0,
            anim: AnimState::default(),
            cursor: [0.0, 0.0],
            grab: None,
            last_repeat: 0,
            left_was_held: false,
            requests: Vec::new(),
            fatal: None,
        }
    }

    pub fn layout(&self) -> &TasksLayout {
        &self.layout
    }

    pub fn map(&self) -> &MapWindow {
        &self.map
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Counts the list's fillings.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// The requests since the last call.
    pub fn take_requests(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.requests)
    }

    /// A fatal error met (3.2 step 2), once.
    pub fn take_fatal(&mut self) -> Option<String> {
        self.fatal.take()
    }

    /// The map pane's log lines since the last call (6 step 1).
    pub fn take_log(&mut self) -> Vec<String> {
        self.map.take_log()
    }

    /// Every texture id the tab draws besides the items' pictures, and its
    /// string keys, for checks.
    pub fn references(&self) -> (Vec<String>, Vec<String>) {
        let (mut textures, mut strings) = self.layout.references();
        let (t, s) = self.map.layout().references();
        textures.extend(t);
        strings.extend(s);
        (textures, strings)
    }

    /// The tab is shown (12): the map pane shown (pda-map.md 3), the list
    /// filled again at the next update (3.1 item 1). The window shows it on
    /// a switch to it only: TODO(#2028), whether opening the PDA on the
    /// active tab shows it again is disputed in review.
    pub fn show(&mut self) {
        self.shown = true;
        self.map.show();
        self.rebuild = true;
        self.grab = None;
    }

    /// The tab is hidden (12): the map pane hidden, the list emptied.
    pub fn hide(&mut self) {
        self.shown = false;
        self.map.hide();
        self.items.clear();
        self.list = bar_of(&self.layout.list, 0.0);
        self.grab = None;
    }

    /// The player's tasks changed (3.1 item 3): the list is filled again
    /// at the tab's next update while shown.
    pub fn tasks_changed(&mut self) {
        if self.shown {
            self.rebuild = true;
        }
    }

    /// Whether the map pane takes keys and the right stick (11).
    pub fn map_mode(&self) -> bool {
        self.shown && self.mode == Mode::Map
    }

    /// The list filled again if due (3.1, 3.2), from `source`.
    pub fn settle(&mut self, data: &GameData, source: Option<&TasksSource>) {
        if self.shown && std::mem::take(&mut self.rebuild) {
            self.fill(data, source);
        }
    }

    /// 3.2: the list emptied, scrolled to its start and filled with the
    /// tasks the filter matches.
    fn fill(&mut self, data: &GameData, source: Option<&TasksSource>) {
        self.items.clear();
        self.generation += 1;
        let tasks = source.and_then(|s| s.tasks);
        if let Some(tasks) = tasks {
            for task in &tasks.list {
                let t = task.borrow();
                let Some(first) = t.objectives.first() else {
                    let id = cp1251::decode(t.id.as_deref().unwrap_or_default());
                    self.fatal
                        .get_or_insert(format!("task '{id}' has no objective"));
                    self.items.clear();
                    break;
                };
                if !matches(self.filter, first.borrow().state) {
                    continue;
                }
                for n in 0..t.objectives.len() {
                    let item = if n == 0 {
                        self.task_item(data, task)
                    } else {
                        self.objective_item(data, task, n)
                    };
                    self.items.push(item);
                }
            }
        }
        self.list = bar_of(&self.layout.list, self.list_content());
    }

    /// A task item filled for `task` (3.3).
    fn task_item(&self, data: &GameData, task: &TaskRef) -> Item {
        let d = &self.layout.task_item;
        let t = task.borrow();
        let title = translate(data, t.title.as_deref().unwrap_or_default());
        let caption_height = self.height_of(&d.caption, &title);
        let time_y = d.caption.window.y + caption_height + 3.0;
        let bottom = |s: &StaticDesc, y: f32| y + s.window.height;
        let mut height = bottom(&d.image, d.image.window.y)
            .max(bottom(&d.caption_time, time_y))
            .max(bottom(&d.switch.desc, d.switch.desc.window.y));
        let state = t.objectives[0].borrow().state;
        let rem_y = (state == IN_PROGRESS && t.time_limit != t.received).then(|| {
            let y = time_y + d.caption_time.window.height;
            height = height.max(y + d.rem_time.window.height);
            y
        });
        Item {
            task: task.clone(),
            n: 0,
            height,
            button: PushButton::default(),
            check_over: false,
            kind: Kind::Task(TaskItem {
                icon: t.objectives[0].borrow().icon.clone(),
                title,
                caption_height,
                time_y,
                received: received_text(t.received),
                rem_y,
                remaining: String::new(),
                seen: self.mode,
                checked: self.mode == Mode::Description,
            }),
        }
    }

    /// An objective item filled for objective `n` of `task` (3.4).
    fn objective_item(&self, data: &GameData, task: &TaskRef, n: usize) -> Item {
        let d = &self.layout.objective_item;
        let o = task.borrow().objectives[n].clone();
        let o = o.borrow();
        let text = translate(data, o.description.as_deref().unwrap_or_default());
        let text_height = self.height_of(&d.description, &text);
        let a = &d.active_image.window;
        let height = (a.y + a.height).max(d.description.window.y + text_height);
        let color = match o.state {
            FAIL => d.colors[1],
            COMPLETED => d.colors[2],
            _ => d.colors[0],
        };
        Item {
            task: task.clone(),
            n,
            height,
            button: PushButton::default(),
            check_over: false,
            kind: Kind::Objective(ObjectiveItem {
                text,
                text_height,
                state: o.state,
                color,
                active: false,
                active_start: None,
                active_color: d
                    .active_image
                    .texture
                    .as_ref()
                    .map_or(Color::WHITE, |t| t.color),
                show_shown: false,
                show_checked: false,
            }),
        }
    }

    /// A static's text height (`layout` 7.4).
    fn height_of(&self, s: &StaticDesc, text: &[u8]) -> f32 {
        let font = s
            .text
            .as_ref()
            .and_then(|t| t.font)
            .unwrap_or(UiFont::DEFAULT);
        (self.measure)(font, text, s.window.width, s.text_complex())
    }

    fn list_content(&self) -> f32 {
        let heights: Vec<f32> = self.items.iter().map(|i| i.height).collect();
        self.layout.list.desc.layout(&heights).1
    }

    fn articles_content(&self) -> f32 {
        let heights: Vec<f32> = self.articles.iter().map(|a| a.height).collect();
        self.layout.descr_list.desc.layout(&heights).1
    }

    /// The items' places: index and absolute top-left, scrolled.
    fn placements(&self) -> Vec<Placement> {
        let heights: Vec<f32> = self.items.iter().map(|i| i.height).collect();
        let l = &self.layout.list;
        let (at, _) = l.desc.layout(&heights);
        (at.into_iter().enumerate())
            .map(|(i, (x, y))| (i, l.rect.x + x, l.rect.y + y - self.list.pos as f32))
            .collect()
    }

    fn item_rect(&self, (i, x, y): Placement) -> Rect {
        let w = match self.items[i].kind {
            Kind::Task(_) => self.layout.task_item.width,
            Kind::Objective(_) => self.layout.objective_item.width,
        };
        Rect::new(x, y, w, self.items[i].height)
    }

    /// The item's check button, while shown: the switch of a task item,
    /// the map button of an objective item.
    fn check_rect(&self, (i, x, y): Placement) -> Option<Rect> {
        match &self.items[i].kind {
            Kind::Task(_) => Some(self.layout.task_item.switch.desc.window.absolute(x, y)),
            Kind::Objective(o) if o.show_shown => Some(
                self.layout
                    .objective_item
                    .show_descr
                    .desc
                    .window
                    .absolute(x, y),
            ),
            Kind::Objective(_) => None,
        }
    }

    /// The item under `p`, inside the list's view.
    fn item_at(&self, p: [f32; 2]) -> Option<Placement> {
        if !dialog::contains(self.layout.list.view(), p) {
            return None;
        }
        (self.placements().into_iter()).find(|&pl| dialog::contains(self.item_rect(pl), p))
    }

    fn filter_at(&self, p: [f32; 2]) -> Option<usize> {
        (self.layout.filter.iter()).position(|b| dialog::contains(b.rect, p))
    }

    fn list_desc(&self, v: View) -> &ListDesc {
        match v {
            View::List => &self.layout.list,
            View::Articles => &self.layout.descr_list,
        }
    }

    fn bar(&self, v: View) -> &Bar {
        match v {
            View::List => &self.list,
            View::Articles => &self.descr,
        }
    }

    fn bar_mut(&mut self, v: View) -> &mut Bar {
        match v {
            View::List => &mut self.list,
            View::Articles => &mut self.descr,
        }
    }

    /// The scroll views taking input now: the list, and the description
    /// view in description mode.
    fn views(&self) -> Vec<View> {
        match self.mode {
            Mode::Map => vec![View::List],
            Mode::Description => vec![View::List, View::Articles],
        }
    }

    /// Whether view `v`'s bar shows (ui-layout.md 9.1).
    fn bar_shown(&self, v: View) -> bool {
        let content = match v {
            View::List => self.list_content(),
            View::Articles => self.articles_content(),
        };
        self.list_desc(v).desc.shows_scroll_bar(content)
    }

    fn arrow_rect(&self, v: View, up: bool) -> Rect {
        let l = self.list_desc(v);
        let r = l.bar();
        let b = self.bar(v);
        let (w, h) = if up { l.up_arrow } else { l.down_arrow };
        let along = if up { 0.0 } else { b.length - b.t };
        Rect::new(r.x, r.y + along, w, h)
    }

    fn box_rect(&self, v: View) -> Rect {
        let r = self.list_desc(v).bar();
        let b = self.bar(v);
        Rect::new(r.x, r.y + b.box_start(), r.width, b.box_length())
    }

    /// The bar under `p`, while shown.
    fn bar_at(&self, p: [f32; 2]) -> Option<View> {
        (self.views().into_iter()).find(|&v| {
            self.bar_shown(v)
                && (dialog::contains(self.list_desc(v).bar(), p)
                    || dialog::contains(self.arrow_rect(v, false), p))
        })
    }

    /// The view whose rectangle holds `p`.
    fn view_at(&self, p: [f32; 2]) -> Option<View> {
        (self.views().into_iter()).find(|&v| dialog::contains(self.list_desc(v).rect, p))
    }

    /// A left press on view `v`'s bar (options-screens.md 4.8).
    fn bar_press(&mut self, v: View, p: [f32; 2]) {
        for up in [true, false] {
            if dialog::contains(self.arrow_rect(v, up), p) {
                self.bar_mut(v).scroll(if up { -1 } else { 1 });
                self.grab = Some(Grab::Arrow(v, up));
                return;
            }
        }
        let b = self.box_rect(v);
        if dialog::contains(b, p) {
            self.grab = Some(Grab::Box(v, p[1] - b.y));
        }
    }

    /// One event while shown, the cursor at `cursor` after it, `held` the
    /// left button; whether it was taken.
    pub fn event(&mut self, e: Ev, cursor: [f32; 2], held: bool, cx: &Cx) -> bool {
        let global_ms = cx.global_ms;
        let previous = self.cursor;
        self.cursor = cursor;
        match e {
            Ev::Move(p) => {
                self.frame_buttons();
                for item in &mut self.items {
                    item.button.event(e);
                }
                match self.grab {
                    Some(Grab::View(v, _)) => {
                        let dy = p[1] - previous[1];
                        let b = self.bar_mut(v);
                        b.set(b.pos - dy as i32);
                        self.grab = Some(Grab::View(v, p[1]));
                    }
                    Some(Grab::Box(v, offset)) => {
                        let r = self.list_desc(v).bar();
                        self.bar_mut(v).drag_to(p[1] - r.y - offset);
                    }
                    _ => {}
                }
                if self.mode == Mode::Map {
                    self.map.event(e, cursor, held, global_ms);
                }
                true
            }
            Ev::Press { double } => self.press(double, cx),
            Ev::Release => {
                self.frame_buttons();
                if let Some(Grab::Arrow(v, up)) = self.grab
                    && dialog::contains(self.arrow_rect(v, up), cursor)
                {
                    // options-screens.md 4.8: the click steps again.
                    self.bar_mut(v).scroll(if up { -1 } else { 1 });
                }
                self.grab = None;
                let mut clicked = None;
                for (i, item) in self.items.iter_mut().enumerate() {
                    if item.button.event(e) == Pushed::Activated {
                        clicked = Some(i);
                    }
                }
                // 5: a click on an item shows its task's objective.
                if let Some(i) = clicked {
                    let (task, n) = (self.items[i].task.clone(), self.items[i].n);
                    self.show_objective(&task, n, cx);
                }
                if self.mode == Mode::Map {
                    self.map.event(e, cursor, held, global_ms);
                }
                true
            }
            Ev::Wheel { up } => {
                if let Some(v) = self.bar_at(cursor).or_else(|| self.view_at(cursor)) {
                    self.bar_mut(v).scroll(if up { -1 } else { 1 });
                    return true;
                }
                self.mode == Mode::Map && self.map.event(e, cursor, held, global_ms)
            }
            Ev::Key { .. } => self.mode == Mode::Map && self.map.event(e, cursor, held, global_ms),
            _ => false,
        }
    }

    /// A left press (4, 5; options-screens.md 4.7, 4.8).
    fn press(&mut self, double: bool, cx: &Cx) -> bool {
        let p = self.cursor;
        self.frame_buttons();
        // 4; PD-2 5: a press on another filter button changes the filter;
        // one counted as a double click does not (as the tab bar's).
        if let Some(i) = self.filter_at(p) {
            if !double && i != self.filter {
                self.set_filter(i, cx);
            }
            return true;
        }
        if let Some(v) = self.bar_at(p) {
            self.bar_press(v, p);
            return true;
        }
        if let Some(pl) = self.item_at(p) {
            let i = pl.0;
            if double {
                // 5: a double click is the item's, its button's included:
                // on an objective item it chooses the active objective (8).
                if self.items[i].n > 0 {
                    self.choose(i);
                }
            } else if self.check_rect(pl).is_some_and(|r| dialog::contains(r, p)) {
                self.check_click(i, cx);
            } else {
                self.items[i].button.event(Ev::Press { double });
                self.grab = Some(Grab::View(View::List, p[1]));
            }
            return true;
        }
        if let Some(v) = self.view_at(p) {
            self.grab = Some(Grab::View(v, p[1]));
            return true;
        }
        if self.mode == Mode::Map {
            return self.map.event(Ev::Press { double }, p, true, cx.global_ms);
        }
        dialog::contains(self.layout.right_frame, p)
    }

    /// A press reported by item `i`'s check button (5).
    fn check_click(&mut self, i: usize, cx: &Cx) {
        let (task, n) = (self.items[i].task.clone(), self.items[i].n);
        if n > 0 {
            // The map button: shows the objective; 6 step 3 sets its state.
            self.show_objective(&task, n, cx);
            return;
        }
        // The switch: its state becomes the old mode's map flag, the mode
        // is toggled, then the task is shown in the new mode.
        let was_map = self.mode == Mode::Map;
        if let Kind::Task(t) = &mut self.items[i].kind {
            t.checked = was_map;
        }
        self.mode = if was_map {
            Mode::Description
        } else {
            Mode::Map
        };
        self.show_objective(&task, 0, cx);
    }

    /// 4: the filter becomes `i`, the list is filled again, description
    /// mode switches to map mode.
    fn set_filter(&mut self, i: usize, cx: &Cx) {
        self.filter = i;
        self.fill(cx.data, cx.source);
        self.mode = Mode::Map;
    }

    /// 6: shows objective `n` of `task` in the current mode, then sets the
    /// objective items' map buttons.
    fn show_objective(&mut self, task: &TaskRef, n: usize, cx: &Cx) {
        match self.mode {
            Mode::Map => {
                let objective = task.borrow().objectives.get(n).cloned();
                let place = (cx.source.zip(objective)).and_then(|(s, o)| (s.spot)(&o.borrow()));
                if let Some(place) = place {
                    self.map
                        .show_place(&place.level, place.position, cx.global_ms);
                }
            }
            Mode::Description => self.fill_articles(task, cx),
        }
        let shown = if self.mode == Mode::Map { n } else { 0 };
        for item in &mut self.items {
            if let Kind::Objective(o) = &mut item.kind {
                o.show_checked = item.n == shown && std::rc::Rc::ptr_eq(&item.task, task);
            }
        }
    }

    /// 6 step 2, 7: the description view emptied and scrolled to its
    /// start, then the task's articles added.
    fn fill_articles(&mut self, task: &TaskRef, cx: &Cx) {
        self.articles.clear();
        if let Some(source) = cx.source {
            let t = task.borrow();
            let id = t.id.clone().unwrap_or_default();
            let mut prefix = id.clone();
            prefix.push(b'/');
            let first = t.objectives.first().map(|o| o.borrow().article.clone());
            for known in source.articles {
                let is_task = (known.article_type.as_deref())
                    .is_some_and(|k| k.eq_ignore_ascii_case(TASK_ARTICLE));
                if !is_task {
                    continue;
                }
                // TODO(#2031): an article whose content is not known yet is
                // not shown. TODO(#2028): whether the objective's article
                // key takes part is a review gap; it does not here.
                let Some(content) = (source.article)(&known.id) else {
                    continue;
                };
                let g = &content.group;
                let grouped = !id.is_empty() && (*g == id || g.starts_with(&prefix));
                let objective_0 = first
                    .as_deref()
                    .is_some_and(|a| !a.is_empty() && cp1251::decode(a) == known.id);
                if grouped || objective_0 {
                    self.articles
                        .push(self.article_item(cx.data, &known.id, &content));
                }
            }
        }
        self.descr = bar_of(&self.layout.descr_list, self.articles_content());
    }

    /// An article item (7.2).
    fn article_item(&self, data: &GameData, id: &str, a: &ArticleContent) -> ArticleItem {
        let d = &self.layout.article_item;
        let w = &d.image.window;
        let mut image = Rect::new(w.x, w.y, w.width, w.height);
        if let Some((_, r)) = &a.picture {
            image = Rect::new(((d.width - r.width) / 2.0).max(0.0), w.y, r.width, r.height);
        }
        let text = translate(data, &a.text);
        let text_height = self.height_of(&d.text, &text);
        let text_y = image.y + image.height;
        ArticleItem {
            id: id.to_owned(),
            picture: a.picture.clone(),
            image,
            text,
            text_y,
            text_height,
            height: text_height + image.y + image.height,
        }
    }

    /// 8: a double click on objective item `i` in progress makes it the
    /// active objective, or none when it is.
    fn choose(&mut self, i: usize) {
        let (task, n) = (self.items[i].task.clone(), self.items[i].n);
        let state = task.borrow().objectives.get(n).map(|o| o.borrow().state);
        if state != Some(IN_PROGRESS) {
            return;
        }
        let active = matches!(&self.items[i].kind, Kind::Objective(o) if o.active);
        self.requests
            .push(Request::SetActive((!active).then_some((task, n))));
    }

    fn frame_buttons(&mut self) {
        let p = self.cursor;
        let in_view = dialog::contains(self.layout.list.view(), p);
        for pl in self.placements() {
            let r = self.item_rect(pl);
            let check = self.check_rect(pl);
            let item = &mut self.items[pl.0];
            item.button.frame(r, if in_view { p } else { [-1e9, -1e9] });
            item.check_over = in_view && check.is_some_and(|c| dialog::contains(c, p));
        }
        for (i, b) in self.layout.filter.iter().enumerate() {
            self.filter_over[i] = dialog::contains(b.rect, p);
        }
    }

    /// One frame while shown (3.5, 12): the list filled again if due, the
    /// items' per-frame values, the right and middle buttons' presses on
    /// the check buttons (PD-2 4), the corner animation and the map pane.
    pub fn update(&mut self, f: TasksFrame, input: &Input, paused: bool) {
        if !self.shown {
            return;
        }
        if std::mem::take(&mut self.rebuild) {
            self.fill(f.data, f.source);
        }
        self.cursor = f.map.cursor;
        let global_ms = f.map.global_ms;
        if !paused {
            let others = (input.actions().iter()).filter(|a| {
                matches!(
                    a,
                    Action::Press {
                        control: Control::Mouse(MouseButton::Right | MouseButton::Middle),
                        ..
                    }
                )
            });
            let cx = Cx {
                data: f.data,
                source: f.source,
                global_ms,
            };
            for _ in others.collect::<Vec<_>>() {
                self.frame_buttons();
                if let Some(pl) = self.item_at(self.cursor)
                    && self.items[pl.0].check_over
                {
                    self.check_click(pl.0, &cx);
                }
            }
        }
        self.update_items(&f);
        self.frame_buttons();
        self.repeat_arrow(input, global_ms);
        self.update_anim(f.now);
        if self.mode == Mode::Map && !paused {
            self.map.update(f.map);
        }
    }

    /// 3.5: each item's update.
    fn update_items(&mut self, f: &TasksFrame) {
        let tasks = f.source.and_then(|s| s.tasks);
        // API P 5.4: the first of the player's tasks with the active task's
        // id, and the active objective's index.
        let active = tasks.and_then(|t| {
            let (task, n) = t.active.as_ref()?;
            let id = task.borrow().id.clone();
            let first = t.list.iter().find(|x| x.borrow().id == id)?.clone();
            Some((first, *n))
        });
        let mode = self.mode;
        let now = f.now as f32 * MS;
        let units: Vec<String> = REMAINING_KEYS
            .iter()
            .map(|k| f.data.strings.get(k).to_owned())
            .collect();
        let anim = self.layout.objective_item.active_animation.clone();
        let on_texture = self.layout.objective_item.active_on_texture;
        for item in &mut self.items {
            match &mut item.kind {
                Kind::Task(t) => {
                    t.seen = mode;
                    t.checked = mode == Mode::Description;
                    if t.rem_y.is_some() {
                        let limit = item.task.borrow().time_limit;
                        t.remaining = format!(
                            "{} {}",
                            units[0],
                            remaining_text(f.game_time, limit, &units[1..])
                        );
                    }
                }
                Kind::Objective(o) => {
                    o.active = active
                        .as_ref()
                        .is_some_and(|(t, n)| std::rc::Rc::ptr_eq(t, &item.task) && *n == item.n);
                    let objective = item.task.borrow().objectives.get(item.n).cloned();
                    let spot = (f.source.zip(objective)).and_then(|(s, o)| (s.spot)(&o.borrow()));
                    o.show_shown = mode == Mode::Map && spot.is_some();
                    if o.active {
                        // colour-animations.md 4.2, 4.3: started at its first
                        // update while shown.
                        let start = *o.active_start.get_or_insert(now);
                        if let Some(a) = anim.as_ref().filter(|_| on_texture) {
                            let e = now - start;
                            if e >= 0.0 && (a.cyclic || e < a.entry.length()) {
                                let [vb, vg, vr, va] = a.entry.colour_at(e).0.to_le_bytes();
                                let c = o.active_color;
                                o.active_color = if a.alpha {
                                    Color::rgba(c.r, c.g, c.b, va)
                                } else {
                                    Color::rgba(vr, vg, vb, va)
                                };
                            }
                        }
                    }
                }
            }
        }
    }

    /// options-screens.md 4.8: a held arrow repeats.
    fn repeat_arrow(&mut self, input: &Input, global_ms: u64) {
        let held = dialog::left_held(input);
        if held
            && self.left_was_held
            && let Some(Grab::Arrow(v, up)) = self.grab
            && dialog::contains(self.arrow_rect(v, up), self.cursor)
            && global_ms.saturating_sub(self.last_repeat) > REPEAT_MS
        {
            self.last_repeat = global_ms;
            self.bar_mut(v).scroll(if up { -1 } else { 1 });
        }
        self.left_was_held = held;
    }

    /// pda-controls.md 7 on the interface clock at `now`.
    fn update_anim(&mut self, now: u64) {
        let d = &self.layout.anim;
        let a = &mut self.anim;
        if !a.started {
            a.started = true;
            a.playing = d.autoplay;
            a.last = now;
            a.elapsed = 0;
            a.frame = 0;
            return;
        }
        if !a.playing {
            a.last = now;
            return;
        }
        a.elapsed += now.saturating_sub(a.last) as i64;
        a.last = now;
        if a.elapsed > d.duration {
            a.elapsed = 0;
            if !d.cyclic {
                a.playing = false;
            }
        }
        let step = d.step();
        a.frame = if step > 0 { a.elapsed / step } else { 0 };
    }
}

/// `r` cut to `clip`; `None` when they do not meet.
fn cut(r: Rect, clip: Rect) -> Option<Rect> {
    let (x0, y0) = (r.x.max(clip.x), r.y.max(clip.y));
    let x1 = (r.x + r.width).min(clip.x + clip.width);
    let y1 = (r.y + r.height).min(clip.y + clip.height);
    (x1 > x0 && y1 > y0).then(|| Rect::new(x0, y0, x1 - x0, y1 - y0))
}

/// Whether a task of state `state` is listed by filter `filter` (4).
fn matches(filter: usize, state: i32) -> bool {
    match filter {
        0 => state == IN_PROGRESS,
        1 => state == COMPLETED,
        2 => state == FAIL,
        _ => false,
    }
}

/// A scroll view's bar for `content` units of items, at its start.
fn bar_of(l: &ListDesc, content: f32) -> Bar {
    Bar {
        pos: 0,
        max: content as i32,
        length: l.rect.height,
        t: l.profile.width,
    }
}

/// A text through the string table (`text` 1.4), Windows-1251.
fn translate(data: &GameData, text: &[u8]) -> Vec<u8> {
    data.text(&cp1251::decode(text))
}

/// The received time's text (9.1): `DD/MM/YYYY HH:MM`.
pub fn received_text(t: u64) -> String {
    let s = crate::script::time::split(t);
    format!(
        "{:02}/{:02}/{:04} {:02}:{:02}",
        s.day, s.month, s.year, s.hour, s.minute
    )
}

/// The remaining time's text from `now` to `limit` (9.2): the first of
/// month, day, hour, minute, second in which they differ, the limit's
/// minus the current, a space and its unit (`units`: months … seconds;
/// the months' followed by one more space); empty when all are equal.
pub fn remaining_text(now: u64, limit: u64, units: &[String]) -> String {
    let (a, b) = (
        crate::script::time::split(now),
        crate::script::time::split(limit),
    );
    let fields = [
        (a.month, b.month),
        (a.day, b.day),
        (a.hour, b.hour),
        (a.minute, b.minute),
        (a.second, b.second),
    ];
    let Some(i) = fields.iter().position(|(x, y)| x != y) else {
        return String::new();
    };
    let (x, y) = fields[i];
    let diff = i64::from(y) - i64::from(x);
    let space = if i == 0 { " " } else { "" };
    format!("{diff} {}{space}", units.get(i).map_or("", String::as_str))
}
