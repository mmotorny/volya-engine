// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The PDA window (docs/behavior/pda-window.md, cited by section) and its
//! seven tabs: built with the level's in-game interface (1), its
//! layout and drawing (2, [`layout`]), the clock (2.3), the new-content
//! marks (2.4), the tab bar and switching tabs (3), opening and closing
//! (4, 5), its input while open (6), the information portions it gives
//! (8), and the buttons' hint window (docs/behavior/pda-controls.md 6,
//! [`hint`]). The tabs' contents are their own specs' (pda-scope.md PD-4 …
//! PD-17): the map tab's is [`map`]'s, the contacts tab's [`contacts`]'s,
//! the statistics tab's [`statistics`]'s, the encyclopedia tab's
//! [`encyclopedia`]'s, the tasks tab's [`tasks`]', the diary's [`diary`]'s.
//!
//! **Input.** A mouse window drawing the game's cursor, as the inventory
//! screen: keys it does not take reach the character. The keys bound to
//! `active_jobs`, `map` and `contacts` switch to their tab and open or
//! close it (4.1), the key bound to `quit` closes it (5). Touch and the
//! gamepad are our design, as for the inventory screen
//! ([`crate::controls`]): touch reaches the open window through the
//! standard touch controls' stick and Click (#856), and the PDA button acts as
//! the key bound to `active_jobs`; a gamepad's View button does too (#1287),
//! and in the window the gamepad is a mouse (#835,
//! [`crate::core::input::Input::set_pad_cursor`]): its left stick moves
//! the cursor, south (A / cross) is the left button; east (B / circle) and
//! Menu are the key bound to `quit`.
//!
//! The information portions are collected ([`PdaWindow::take_portions`])
//! for the level to give the character (info-portions.md 7.3).
//!
//! A tutorial item's `pda_section` (7) switches tabs and opens or closes
//! the window through [`PdaWindow::tutorial_section`].
//!
//! **What waits for other systems**: the HUD's flashing icon and the HUD
//! hidden while open (#740).

pub mod animated;
pub mod contacts;
#[cfg(test)]
pub(crate) mod contacts_tests;
pub mod diary;
pub mod encyclopedia;
pub mod hint;
pub mod layout;
pub mod map;
#[cfg(test)]
pub(crate) mod map_tests;
pub mod scroll;
pub mod statistics;
#[cfg(test)]
pub(crate) mod statistics_tests;
pub mod tasks;
#[cfg(test)]
pub(crate) mod tests;

use std::cell::RefCell;
use std::io;

use serde::Serialize;

use crate::core::info_portions::InfoPortions;
use crate::core::input::{Action, Control, GamepadButton, Input, Key, TouchButton};
use crate::core::vfs::Vfs;
use crate::data::{GameData, encode};
use crate::dialog::{self, Ev};
use crate::draw::{Ctx, picture_desc};
use crate::scene::Scene;
use contacts::{ContactsFrame, ContactsState, ContactsWindow};
use diary::{ArticleType, Ctl, DIARY_TAB, Diary, DiaryState, Sources};
use encyclopedia::{EncyclopediaState, EncyclopediaWindow, TabFrame};
use hint::{Hint, HintDesc};
use layout::{Layout, Placed, SEPARATOR, SEPARATOR_COLOR, TABS};
use map::{MapFrame, MapPlayer, MapState, MapWindow};
use statistics::{StatisticsPlayer, StatisticsState, StatisticsWindow};
use tasks::{Cx, TasksFrame, TasksSource, TasksState, TasksTab};
use volya_engine_core::text::Fonts;
use volya_engine_formats::text::font::UiFont;
use volya_engine_formats::text::layout::TextBox;
use volya_engine_formats::ui::layout::{HAlign, Rect, VAlign};
use volya_engine_formats::ui::{Color, Resolution};

/// The portion given when the window opens (4.2, 8).
pub const OPENED: &str = "ui_pda";
/// The portion given when it closes (5, 8).
pub const CLOSED: &str = "ui_pda_hide";
/// The portion given when a PDA map is shown: tab 1 becoming active (8).
pub const MAP_SHOWN: &str = "ui_pda_map_local";
/// The portion each tab gives when it becomes active (3.1).
pub const TAB_PORTIONS: [Option<&str>; TABS] = [
    None,
    Some(MAP_SHOWN),
    Some("ui_pda_events"),
    Some("ui_pda_contacts"),
    Some("ui_pda_ranking"),
    Some("ui_pda_actor_info"),
    Some("ui_pda_encyclopedia"),
];
/// The tasks tab and the map tab (3.1).
pub const TASKS_TAB: usize = 0;
pub const MAP_TAB: usize = 1;
/// The contacts tab (3.1).
pub const CONTACTS_TAB: usize = 3;
/// The statistics tab (3.1).
pub const STATISTICS_TAB: usize = 5;

/// The tabs the actions select (4.1): `active_jobs`, `map`, `contacts`.
pub const ACTION_TABS: [usize; 3] = [0, MAP_TAB, CONTACTS_TAB];

/// A tutorial item's `pda_section` values that name a tab (7), in tab
/// order.
pub const TUTORIAL_SECTIONS: [&str; 7] = [
    "pda_quests",
    "pda_map",
    "pda_diary",
    "pda_contacts",
    "pda_ranking",
    "pda_statistics",
    "pda_encyclopedia",
];

/// The keys the window reads (4.1, 5), from the effective bindings.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Keys {
    /// Bound to `active_jobs`, `map` and `contacts`, in [`ACTION_TABS`]
    /// order.
    pub actions: [Vec<Key>; 3],
    pub quit: Vec<Key>,
}

impl Keys {
    /// Every key the window uses: kept from the character's controls while
    /// it is open (6).
    pub fn used(&self) -> Vec<Control> {
        (self.actions.iter().flatten())
            .chain(&self.quit)
            .map(|&k| Control::Key(k))
            .collect()
    }

    /// The tab whose action key `key` is bound to (4.1).
    pub fn tab_of(&self, key: Key) -> Option<usize> {
        (self.actions.iter())
            .position(|keys| keys.contains(&key))
            .map(|i| ACTION_TABS[i])
    }
}

/// One frame of the open window.
pub struct Frame<'a> {
    pub data: &'a GameData,
    pub tree: &'a dyn Vfs,
    /// The player character's portions and known articles (the
    /// encyclopedia tab, pda-encyclopedia.md 3.1, 4).
    pub info: Option<&'a RefCell<InfoPortions>>,
    pub keys: &'a Keys,
    /// The game's current time, game milliseconds (2.3).
    pub game_time: u64,
    /// The engine clock, milliseconds: the interface clock of the hint's
    /// animation (pda-controls.md 6).
    pub now: u64,
    /// The global clock, milliseconds: the hint's delay (pda-controls.md
    /// 6).
    pub global_ms: u64,
    pub input: &'a Input,
    /// The game is paused: the window takes no input but `quit` (5, 6).
    pub paused: bool,
    /// The character's health is above 0 (5 item 3).
    pub alive: bool,
    /// The player, for the map (pda-map.md 5.2, 6.7).
    pub player: Option<MapPlayer<'a>>,
    /// What the tasks tab reads of the game (pda-tasks.md).
    pub tasks: Option<&'a TasksSource<'a>>,
}

/// What a frame did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// The window closed this frame.
    pub closed: bool,
}

/// The PDA window of a level.
pub struct PdaWindow {
    hint_desc: HintDesc,
    /// The buttons' hint texts and their widths in units, if any: the tab
    /// buttons', the map's tool buttons' from [`PdaWindow::map_hints`], the
    /// tasks tab's keys ([`TasksTab::hint_keys`]) from
    /// [`PdaWindow::tasks_hints`] and the diary's filter buttons' from
    /// [`PdaWindow::diary_hints`].
    hints: Vec<Option<(String, f32)>>,
    map_hints: usize,
    tasks_hints: usize,
    diary_hints: usize,
    /// The hint window, while a button holds it.
    hint: Option<Hint>,
    /// When the cursor entered each hint target
    /// ([`PdaWindow::hint_targets`]), global clock milliseconds.
    entered: Vec<Option<u64>>,
    /// What the targets after the tab buttons belong to: the active tab and
    /// the tasks tab's list and mode.
    targets_of: (Option<usize>, u64, tasks::Mode),
    layout: Layout,
    open: bool,
    /// The tab shown, none until the first switch (3.3).
    active: Option<usize>,
    /// The tab bar's selected button: tab 0 when built (3.3).
    selected: usize,
    /// One new-content flag per tab (2.4).
    new_content: [bool; TABS],
    /// The clock's text (2.3), empty before the first update.
    clock: String,
    cursor: [f32; 2],
    /// The cursor over each hint target (3.3), as [`PdaWindow::entered`].
    over: Vec<bool>,
    last_update: Option<u64>,
    /// The information portions given and not yet taken (8).
    portions: Vec<&'static str>,
    /// The map tab's window (pda-map.md).
    map: Option<MapWindow>,
    /// The contacts tab's window (pda-contacts.md).
    contacts: Option<ContactsWindow>,
    /// The statistics tab's window (pda-statistics.md).
    statistics: Option<StatisticsWindow>,
    /// The game was paused at the last update (6).
    paused: bool,
    /// The encyclopedia tab (pda-encyclopedia.md).
    encyclopedia: Option<EncyclopediaWindow>,
    /// An error report of a tab's update (pda-encyclopedia.md 1, 3.2):
    /// fatal.
    error: Option<String>,
    /// The tasks tab (pda-tasks.md).
    tasks: Option<TasksTab>,
    /// The diary tab's window (pda-diary.md).
    diary: Option<Box<Diary>>,
}

impl PdaWindow {
    /// The window of a level, its tab bar laid out in `fonts`, the fonts
    /// of `resolution` (3.2).
    pub fn load(
        tree: &dyn Vfs,
        data: &GameData,
        resolution: Resolution,
        fonts: &Fonts,
    ) -> io::Result<Self> {
        let sx = resolution.scale().0;
        let width = |font, text: &[u8]| fonts.get(font).width(text) / sx;
        let layout = Layout::load(tree, data, resolution, &width)?;
        let hint = HintDesc::load(tree, data, resolution)?;
        let map = MapWindow::load(tree, data, resolution, fonts)?;
        let contacts = ContactsWindow::load(tree, data, resolution, layout.background.rect)?;
        let statistics =
            StatisticsWindow::load(tree, data, resolution, fonts, layout.background.rect)?;
        let text = |k: &str| data.strings.get(k).to_owned();
        // 2.1: the tab windows are the background's children.
        let bg = (layout.background.rect.x, layout.background.rect.y);
        let encyclopedia = EncyclopediaWindow::load(tree, data, resolution, fonts, bg)?;
        let tasks = TasksTab::load(tree, data, resolution, fonts, bg)?;
        let diary = Diary::load(tree, data, resolution, fonts, bg)?;
        Ok(Self::new(layout, hint, &text, &width)
            .with_map(map, &text, &width)
            .with_contacts(contacts)
            .with_statistics(statistics)
            .with_encyclopedia(encyclopedia)
            .with_tasks(tasks, &text, &width)
            .with_diary(diary, &text, &width))
    }

    /// The window of `layout` with the hint window `hint_desc`, the hints'
    /// texts by `text` (pda-controls.md 4: through the string table) and
    /// their widths by `width` (6 step 2), measured once.
    pub fn new(
        layout: Layout,
        hint_desc: HintDesc,
        text: &dyn Fn(&str) -> String,
        width: &dyn Fn(UiFont, &[u8]) -> f32,
    ) -> Self {
        let font = (hint_desc.description.text.as_ref())
            .and_then(|t| t.font)
            .unwrap_or(UiFont::DEFAULT);
        let hints = (layout.buttons.iter())
            .map(|b| {
                let t = text(b.hint.as_deref()?);
                (!t.is_empty()).then(|| {
                    let w = width(font, &encode(&t));
                    (t, w)
                })
            })
            .collect();
        Self {
            hint_desc,
            hints,
            map_hints: TABS,
            tasks_hints: TABS,
            hint: None,
            entered: vec![None; TABS],
            targets_of: (None, 0, tasks::Mode::Map),
            layout,
            open: false,
            active: None,
            selected: 0,
            new_content: [false; TABS],
            clock: String::new(),
            cursor: [512.0, 384.0],
            over: vec![false; TABS],
            last_update: None,
            portions: Vec::new(),
            map: None,
            diary: None,
            diary_hints: TABS,
            contacts: None,
            statistics: None,
            paused: false,
            tasks: None,
            encyclopedia: None,
            error: None,
        }
    }

    /// The window with the statistics tab's window `statistics`.
    pub fn with_statistics(mut self, statistics: StatisticsWindow) -> Self {
        self.statistics = Some(statistics);
        self
    }

    pub fn statistics(&self) -> Option<&StatisticsWindow> {
        self.statistics.as_ref()
    }

    /// The statistics tab's window while it shows.
    fn shown_statistics(&mut self) -> Option<&mut StatisticsWindow> {
        if self.open && self.active == Some(STATISTICS_TAB) {
            self.statistics.as_mut()
        } else {
            None
        }
    }

    /// Whether the statistics tab waits to be served
    /// ([`PdaWindow::serve_statistics`]).
    pub fn statistics_pending(&self) -> bool {
        (self.statistics.as_ref()).is_some_and(StatisticsWindow::pending)
    }

    /// Serves the statistics tab's queued filling and selections with the
    /// player (pda-statistics.md 3.1, 5).
    pub fn serve_statistics(
        &mut self,
        data: &GameData,
        player: &mut StatisticsPlayer,
    ) -> io::Result<()> {
        match &mut self.statistics {
            Some(w) => w.serve(data, player),
            None => Ok(()),
        }
    }

    /// The window with the contacts tab's window `contacts`.
    pub fn with_contacts(mut self, contacts: ContactsWindow) -> Self {
        self.contacts = Some(contacts);
        self
    }

    pub fn contacts(&self) -> Option<&ContactsWindow> {
        self.contacts.as_ref()
    }

    /// The contacts tab's window while it shows.
    fn shown_contacts(&mut self) -> Option<&mut ContactsWindow> {
        if self.open && self.active == Some(CONTACTS_TAB) {
            self.contacts.as_mut()
        } else {
            None
        }
    }

    /// A new contact or a contact gone reported to the player character
    /// (pda-contacts.md 4.1): the contacts tab's reload mark is set.
    pub fn contacts_changed(&mut self) {
        if let Some(c) = &mut self.contacts {
            c.set_reload();
        }
    }

    /// The contacts tab's update while it shows and the game runs
    /// (pda-contacts.md 4.2), after [`PdaWindow::update`].
    pub fn update_contacts(&mut self, f: ContactsFrame) -> io::Result<()> {
        if self.paused {
            return Ok(());
        }
        match self.shown_contacts() {
            Some(c) => c.update(f),
            None => Ok(()),
        }
    }

    /// The window with the encyclopedia tab `tab`.
    pub fn with_encyclopedia(mut self, tab: EncyclopediaWindow) -> Self {
        self.encyclopedia = Some(tab);
        self
    }

    pub fn encyclopedia(&self) -> Option<&EncyclopediaWindow> {
        self.encyclopedia.as_ref()
    }

    /// The encyclopedia tab while it shows.
    fn shown_encyclopedia(&mut self) -> Option<&mut EncyclopediaWindow> {
        if self.open && self.active == Some(encyclopedia::TAB) {
            self.encyclopedia.as_mut()
        } else {
            None
        }
    }

    /// Hint texts of keys `keys` through `text`, with their widths.
    fn hint_texts(
        &self,
        keys: &[Option<String>],
        text: &dyn Fn(&str) -> String,
        width: &dyn Fn(UiFont, &[u8]) -> f32,
    ) -> Vec<Option<(String, f32)>> {
        let font = (self.hint_desc.description.text.as_ref())
            .and_then(|t| t.font)
            .unwrap_or(UiFont::DEFAULT);
        (keys.iter())
            .map(|k| {
                let t = text(k.as_deref()?);
                (!t.is_empty()).then(|| {
                    let w = width(font, &encode(&t));
                    (t, w)
                })
            })
            .collect()
    }

    /// The window with the tasks tab `tasks`, its buttons' hints as the
    /// tab buttons' (pda-controls.md 6).
    pub fn with_tasks(
        mut self,
        tasks: TasksTab,
        text: &dyn Fn(&str) -> String,
        width: &dyn Fn(UiFont, &[u8]) -> f32,
    ) -> Self {
        let texts = self.hint_texts(&tasks.hint_keys(), text, width);
        self.tasks_hints = self.hints.len();
        self.hints.extend(texts);
        self.tasks = Some(tasks);
        self
    }

    pub fn tasks(&self) -> Option<&TasksTab> {
        self.tasks.as_ref()
    }

    /// The tasks tab while it shows.
    fn shown_tasks(&mut self) -> Option<&mut TasksTab> {
        if self.open && self.active == Some(TASKS_TAB) {
            self.tasks.as_mut()
        } else {
            None
        }
    }

    /// A tab's error report since the last call: the game stops.
    pub fn take_error(&mut self) -> Option<String> {
        self.error.take()
    }

    /// The player's tasks changed (pda-window.md 2.4; pda-tasks.md 3.1
    /// item 3): the tasks tab's new-content flag is set and its list is
    /// filled again at its next update.
    pub fn tasks_changed(&mut self) {
        self.set_new_content(TASKS_TAB);
        if let Some(t) = &mut self.tasks {
            t.tasks_changed();
        }
    }

    /// The tasks tab's list filled again if due (pda-tasks.md 3.1), from
    /// `source`: after a frame's switches, before the drawing.
    pub fn settle_tasks(&mut self, data: &GameData, source: Option<&TasksSource>) {
        if let Some(t) = &mut self.tasks {
            t.settle(data, source);
        }
    }

    /// The tasks tab's requests since the last call (pda-tasks.md 8).
    pub fn take_requests(&mut self) -> Vec<tasks::Request> {
        self.tasks
            .as_mut()
            .map(TasksTab::take_requests)
            .unwrap_or_default()
    }

    /// A fatal error the tasks tab met (pda-tasks.md 3.2), once.
    pub fn take_fatal(&mut self) -> Option<String> {
        self.tasks.as_mut().and_then(TasksTab::take_fatal)
    }

    /// The window with the map tab's window `map`, its tool buttons' hints
    /// as the tab buttons' (pda-controls.md 6).
    pub fn with_map(
        mut self,
        map: MapWindow,
        text: &dyn Fn(&str) -> String,
        width: &dyn Fn(UiFont, &[u8]) -> f32,
    ) -> Self {
        let keys: Vec<Option<String>> = map.layout().tools.iter().map(|t| t.hint.clone()).collect();
        let texts = self.hint_texts(&keys, text, width);
        self.map_hints = self.hints.len();
        self.hints.extend(texts);
        self.map = Some(map);
        self
    }

    /// The window with the diary tab's window `diary`, its filter buttons'
    /// hints as the tab buttons' (pda-controls.md 6).
    pub fn with_diary(
        mut self,
        diary: Diary,
        text: &dyn Fn(&str) -> String,
        width: &dyn Fn(UiFont, &[u8]) -> f32,
    ) -> Self {
        let keys: Vec<Option<String>> = (diary.layout().filter.iter())
            .map(|b| b.hint.clone())
            .collect();
        let texts = self.hint_texts(&keys, text, width);
        self.diary_hints = self.hints.len();
        self.hints.extend(texts);
        self.diary = Some(Box::new(diary));
        self
    }

    pub fn diary(&self) -> Option<&Diary> {
        self.diary.as_deref()
    }

    /// The level's news and portions for the diary (pda-diary.md 4.1, 5.1),
    /// the articles' icons from `system` (4.4).
    pub fn attach_diary(&mut self, sources: Sources, system: &volya_engine_formats::ltx::Config) {
        if let Some(d) = &mut self.diary {
            d.attach(sources, system);
        }
    }

    /// A news item added to the player's news (2.4; game-news.md 2.2 step
    /// 4; pda-diary.md 6.1): the diary tab's flag and the diary's own.
    /// TODO(#740): the HUD's flashing icon.
    pub fn news_added(&mut self) {
        match &mut self.diary {
            Some(d) => d.news_added(&mut self.new_content),
            None => self.new_content[DIARY_TAB] = true,
        }
    }

    /// An article new to the player received, its `article_type`
    /// `article_type` (pda-diary.md 6.1).
    pub fn article_received(&mut self, article_type: Option<&str>) {
        let (Some(t), Some(d)) = (ArticleType::of(article_type), &mut self.diary) else {
            return;
        };
        d.article_received(t, &mut self.new_content);
    }

    /// Whether the diary tab shows.
    fn diary_shown(&self) -> bool {
        self.open && self.active == Some(DIARY_TAB) && self.diary.is_some()
    }

    pub fn map(&self) -> Option<&MapWindow> {
        self.map.as_ref()
    }

    /// The gamepad cursor's targets ([`crate::core::input::Input::pad_cursor_frame`]):
    /// the tab buttons, the map's tool buttons while it shows, the tasks
    /// tab's while it shows.
    pub fn cursor_targets(&self) -> Vec<Rect> {
        let mut targets: Vec<Rect> = self.layout.buttons.iter().map(|b| b.rect).collect();
        if self.map_shown()
            && let Some(map) = &self.map
        {
            targets.extend(map.tool_rects());
        }
        if self.open
            && self.active == Some(CONTACTS_TAB)
            && let Some(c) = &self.contacts
        {
            targets.extend(c.cursor_targets());
        }
        if self.open
            && self.active == Some(STATISTICS_TAB)
            && let Some(w) = &self.statistics
        {
            targets.extend(w.cursor_targets());
        }
        if self.open
            && self.active == Some(encyclopedia::TAB)
            && let Some(tab) = &self.encyclopedia
        {
            targets.extend(tab.cursor_targets());
        }
        if self.open
            && self.active == Some(TASKS_TAB)
            && let Some(t) = &self.tasks
        {
            targets.extend(t.cursor_targets());
        }
        if self.diary_shown()
            && let Some(d) = &self.diary
        {
            targets.extend(d.cursor_targets());
        }
        targets
    }

    /// Whether the map tab shows: it takes the gamepad's right stick.
    pub fn map_shown(&self) -> bool {
        self.open && self.active == Some(MAP_TAB) && self.map.is_some()
    }

    /// The map tab's window while it shows.
    fn shown_map(&mut self) -> Option<&mut MapWindow> {
        if self.open && self.active == Some(MAP_TAB) {
            self.map.as_mut()
        } else {
            None
        }
    }

    /// The keys kept from the character's controls (6): the window's, and
    /// the map's keypad zoom while it shows (pda-map.md 5.7), and the
    /// tasks tab's map pane's in map mode (pda-tasks.md 11).
    pub fn kept(&self, keys: &Keys) -> Vec<Control> {
        let mut kept = keys.used();
        let map = self.active == Some(MAP_TAB) && self.map.is_some();
        let pane =
            self.active == Some(TASKS_TAB) && self.tasks.as_ref().is_some_and(|t| t.map_mode());
        if map || pane {
            kept.extend([Key::NumpadAdd, Key::NumpadSubtract].map(Control::Key));
        }
        kept
    }

    /// The log lines written since the last call (pda-map.md 5.2,
    /// pda-tasks.md 6).
    pub fn take_log(&mut self) -> Vec<String> {
        let mut log = self
            .map
            .as_mut()
            .map(MapWindow::take_log)
            .unwrap_or_default();
        log.extend(
            self.tasks
                .as_mut()
                .map(TasksTab::take_log)
                .unwrap_or_default(),
        );
        log
    }

    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    /// Every texture id the window draws and its string keys, the hint
    /// window's included, for checks.
    pub fn references(&self) -> (Vec<String>, Vec<String>) {
        let (mut textures, mut strings) = self.layout.references();
        let line = &self.hint_desc.line;
        textures.extend(["b", "back", "e"].map(|p| format!("{line}_{p}")));
        if let Some(d) = &self.diary {
            let (t, s) = d.layout().references();
            textures.extend(t);
            strings.extend(s);
        }
        (textures, strings)
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The tab shown, if any (3.3).
    pub fn active_tab(&self) -> Option<usize> {
        self.active
    }

    /// Sets tab `tab`'s new-content flag (2.4: a task or news event).
    pub fn set_new_content(&mut self, tab: usize) {
        self.new_content[tab] = true;
    }

    /// The information portions given since the last call (8).
    pub fn take_portions(&mut self) -> Vec<&'static str> {
        std::mem::take(&mut self.portions)
    }

    /// Switches to tab `tab` (3.3), from any source; nothing when it is
    /// already the active tab.
    pub fn switch_to(&mut self, tab: usize) {
        if self.active == Some(tab) {
            return;
        }
        // pda-map.md 3: the map window is shown and hidden with its tab.
        if let Some(map) = &mut self.map {
            if self.active == Some(MAP_TAB) {
                map.hide();
            } else if tab == MAP_TAB {
                map.show();
            }
        }
        // pda-contacts.md 9.
        if tab == CONTACTS_TAB
            && let Some(c) = &mut self.contacts
        {
            c.show();
        }
        // pda-statistics.md 3.1: filled each time its window is shown.
        if tab == STATISTICS_TAB
            && let Some(w) = &mut self.statistics
        {
            w.show();
        }
        // pda-encyclopedia.md 3.1: showing the tab marks its index stale.
        if let Some(e) = &mut self.encyclopedia {
            if self.active == Some(encyclopedia::TAB) {
                e.hide();
            } else if tab == encyclopedia::TAB {
                e.show();
            }
        }
        // pda-tasks.md 12: so is the tasks tab, its map pane with it.
        let tasks = self.tasks.as_mut();
        if let Some(t) = tasks {
            if self.active == Some(TASKS_TAB) {
                t.hide();
            } else if tab == TASKS_TAB {
                t.show();
            }
        }
        self.active = Some(tab);
        // pda-diary.md 3.2: the diary shows its view each time it becomes
        // the active tab.
        if tab == DIARY_TAB
            && let Some(d) = &mut self.diary
        {
            d.show(&mut Ctl {
                flags: &mut self.new_content,
                portions: &mut self.portions,
            });
        }
        self.selected = tab;
        self.new_content[tab] = false;
        self.portions.extend(TAB_PORTIONS[tab]);
        // 8: the tasks tab's map pane shown gives `ui_pda_map_local`.
        if tab == TASKS_TAB && self.tasks.is_some() {
            self.portions.push(MAP_SHOWN);
        }
    }

    /// Opens the window with the cursor at `cursor` (4.2): `ui_pda`. A tab
    /// is selected first by every opening (4.1, 7).
    pub fn open(&mut self, cursor: [f32; 2]) {
        if self.open {
            return;
        }
        self.open = true;
        self.cursor = cursor;
        self.last_update = None;
        self.over.fill(false);
        self.entered.fill(None);
        self.hint = None;
        self.portions.push(OPENED);
    }

    /// Closes the window (5): `ui_pda_hide`; the active tab is kept.
    pub fn close(&mut self) {
        if !self.open {
            return;
        }
        self.open = false;
        self.hint = None;
        self.portions.push(CLOSED);
    }

    /// A tutorial item with `pda_section` `section` starts (7): a value
    /// naming a tab (ignoring letter case) switches to it and opens the
    /// window if it is closed; any other closes it if it is open. The
    /// conditions of 4.1 are not tested.
    pub fn tutorial_section(&mut self, section: &str, cursor: [f32; 2]) {
        match (TUTORIAL_SECTIONS.iter()).position(|s| s.eq_ignore_ascii_case(section)) {
            Some(tab) => {
                self.switch_to(tab);
                self.open(cursor);
            }
            None => self.close(),
        }
    }

    /// An action of 4.1 while the window is the topmost one, or none is
    /// open: switch to `tab`, then open the window (the cursor at
    /// `cursor`) if it was closed, close it if it was open.
    pub fn act(&mut self, tab: usize, cursor: [f32; 2]) {
        self.switch_to(tab);
        if self.open {
            self.close();
        } else {
            self.open(cursor);
        }
    }

    /// One frame of the open window: the character's death (5 item 3), its
    /// input (3.3, 4.1, 5, 6), the captions' cursor flags and the hint
    /// (pda-controls.md 6), then the clock (2.3).
    pub fn update(&mut self, f: Frame) -> Outcome {
        let mut out = Outcome::default();
        if !self.open {
            return out;
        }
        self.paused = f.paused;
        if !f.alive {
            self.close();
            out.closed = true;
            return out;
        }
        // A frame counts 100 ms at most (as the inventory screen's).
        let dt = f
            .now
            .saturating_sub(self.last_update.unwrap_or(f.now))
            .min(100) as f32
            / 1000.0;
        self.last_update = Some(f.now);
        // The touch PDA button and the gamepad's View button act as the key
        // bound to `active_jobs` (our design, #730, #1287).
        let touched = (f.input.actions().iter()).any(|a| {
            matches!(
                a,
                Action::Press {
                    control: Control::Touch(TouchButton::Pda),
                    ..
                }
            )
        });
        let pad_view = f.input.pad_changes().contains(&(GamepadButton::View, true));
        if (touched || pad_view) && !f.paused {
            self.act(ACTION_TABS[0], self.cursor);
            out.closed = true;
            return out;
        }
        for e in dialog::events(f.data, f.input) {
            // 6: while paused the window takes no input; the key bound to
            // `quit` still closes it (5 item 2).
            if f.paused && !matches!(e, Ev::Quit { pressed: true }) {
                continue;
            }
            if self.event(e, &f) {
                out.closed = true;
                return out;
            }
        }
        if !f.paused
            && let Some(c) = self.shown_contacts()
        {
            c.held(dialog::left_held(f.input), f.global_ms);
        }
        let (held, at) = (!f.paused && dialog::left_held(f.input), self.cursor);
        if let Some(w) = self.shown_statistics() {
            w.update(f.now, held, at, f.global_ms);
        }
        let (player, cursor) = (f.player, self.cursor);
        let map_frame = || MapFrame {
            data: f.data,
            input: f.input,
            player,
            cursor,
            global_ms: f.global_ms,
            dt,
        };
        if !f.paused
            && let Some(map) = self.shown_map()
        {
            map.update(map_frame());
        }
        if !f.paused
            && let Some(tab) = self.shown_encyclopedia()
        {
            let tab_frame = TabFrame {
                data: f.data,
                tree: f.tree,
                info: f.info,
                now: f.now,
                held: dialog::left_held(f.input),
            };
            if let Err(e) = tab.update(&tab_frame) {
                self.error.get_or_insert(e.to_string());
            }
        }
        if let Some(t) = self.shown_tasks() {
            let frame = TasksFrame {
                data: f.data,
                source: f.tasks,
                game_time: f.game_time,
                now: f.now,
                map: map_frame(),
            };
            t.update(frame, f.input, f.paused);
        }
        if !f.paused && self.diary_shown() {
            let (cursor, held) = (self.cursor, dialog::left_held(f.input));
            if let Some(d) = &mut self.diary {
                d.update(f.now, f.global_ms, cursor, held);
            }
        }
        self.follow_targets();
        let over = self.over_flags(self.cursor);
        for (i, &now_over) in over.iter().enumerate() {
            if now_over && !self.over[i] {
                self.entered[i] = Some(f.global_ms);
            } else if !now_over && self.over[i] {
                self.entered[i] = None;
                if self.hint.as_ref().is_some_and(|h| h.owner == i) {
                    self.hint = None;
                }
            }
        }
        self.over = over;
        self.update_hint(f.now, f.global_ms);
        self.clock = clock_text(f.game_time);
        out
    }

    /// pda-controls.md 6: a caption under the cursor for over 500 ms of
    /// the global clock takes the free hint window; the shown one's
    /// animation runs.
    fn update_hint(&mut self, now: u64, global_ms: u64) {
        if let Some(h) = &mut self.hint {
            h.update(&self.hint_desc, now);
            return;
        }
        let targets = self.hint_targets();
        let text = |i: usize| targets[i].1.and_then(|t| self.hints.get(t)?.clone());
        let ready = (0..targets.len()).find(|&i| {
            self.over[i]
                && text(i).is_some()
                && self.entered[i].is_some_and(|t| global_ms.saturating_sub(t) > hint::DELAY_MS)
        });
        if let Some(i) = ready
            && let Some((text, width)) = text(i)
        {
            let h = Hint::take(&self.hint_desc, i, text, width, self.cursor, now);
            self.hint = Some(h);
        }
    }

    /// One event; returns whether the window closed.
    fn event(&mut self, e: Ev, f: &Frame) -> bool {
        let (keys, input, global_ms) = (f.keys, f.input, f.global_ms);
        let cx = &Cx {
            data: f.data,
            source: f.tasks,
            global_ms,
        };
        let cursor = match e {
            Ev::Move(p) => p,
            _ => self.cursor,
        };
        // pda-window.md 6: the active tab is offered the events first (the
        // map takes of the keys only the keypad's plus and minus,
        // pda-map.md 5.7); a press on a tab button is the tab bar's.
        let on_tab = matches!(e, Ev::Press { .. }) && self.button_at(cursor).is_some();
        let held = dialog::left_held(input);
        if !on_tab
            && !matches!(e, Ev::Quit { .. })
            && let Some(map) = self.shown_map()
            && map.event(e, cursor, held, cx.global_ms)
        {
            if let Ev::Move(p) = e {
                self.cursor = p;
            }
            return false;
        }
        if !on_tab
            && !matches!(e, Ev::Quit { .. })
            && let Some(tasks) = self.shown_tasks()
            && tasks.event(e, cursor, held, cx)
        {
            if let Ev::Move(p) = e {
                self.cursor = p;
            }
            return false;
        }
        // pda-contacts.md 6.1: the contacts tab takes the mouse over it,
        // never a key.
        if !on_tab
            && !matches!(e, Ev::Quit { .. } | Ev::Key { .. })
            && let Some(c) = self.shown_contacts()
            && c.event(e, cursor)
        {
            return false;
        }
        // pda-statistics.md 5: the mouse over the tab, never a key.
        let before = self.cursor;
        if !on_tab
            && !matches!(e, Ev::Quit { .. } | Ev::Key { .. })
            && let Some(w) = self.shown_statistics()
            && w.event(e, before, cursor)
        {
            return false;
        }
        if !on_tab
            && !matches!(e, Ev::Quit { .. })
            && let Some(tab) = self.shown_encyclopedia()
            && tab.event(e, cursor, f.data, f.info)
        {
            return false;
        }
        if !on_tab && !matches!(e, Ev::Quit { .. } | Ev::Key { .. }) && self.diary_shown() {
            let mut ctl = Ctl {
                flags: &mut self.new_content,
                portions: &mut self.portions,
            };
            if let Some(d) = &mut self.diary
                && d.event(e, cursor, &mut ctl)
            {
                if let Ev::Move(p) = e {
                    self.cursor = p;
                }
                return false;
            }
        }
        match e {
            // 4.1: an action's key switches to its tab, then closes the
            // window; 5 item 2: `quit` closes it (a gamepad's east too).
            Ev::Key { key, pressed: true } => {
                if let Some(tab) = keys.tab_of(key) {
                    self.act(tab, self.cursor);
                    return true;
                }
            }
            Ev::Quit { pressed: true } => {
                self.close();
                return true;
            }
            Ev::Move(p) => self.cursor = p,
            // 3.3, pda-controls.md 5: a left press on a tab button selects
            // it at once; a press counted as a double click does not.
            Ev::Press { double: false } => {
                if let Some(i) = self.button_at(self.cursor)
                    && i != self.selected
                {
                    self.switch_to(i);
                }
            }
            _ => {}
        }
        false
    }

    /// The tab whose caption holds `p`.
    fn button_at(&self, p: [f32; 2]) -> Option<usize> {
        (self.layout.buttons.iter()).position(|b| dialog::contains(b.rect, p))
    }

    /// The buttons that may hold the hint window, and their texts' indexes
    /// into [`PdaWindow::hints`]: the tab buttons, then the active tab's:
    /// the map's tools, the tasks tab's buttons or the diary's filter.
    fn hint_targets(&self) -> Vec<(Rect, Option<usize>)> {
        let mut out: Vec<(Rect, Option<usize>)> = (self.layout.buttons.iter().enumerate())
            .map(|(i, b)| (b.rect, Some(i)))
            .collect();
        match self.active {
            Some(MAP_TAB) => {
                if let Some(m) = &self.map {
                    let tools = m.tool_rects().into_iter().enumerate();
                    out.extend(tools.map(|(i, r)| (r, Some(self.map_hints + i))));
                }
            }
            Some(TASKS_TAB) => {
                if let Some(t) = &self.tasks {
                    let targets = t.hint_targets().into_iter();
                    out.extend(targets.map(|(r, k)| (r, Some(self.tasks_hints + k))));
                }
            }
            Some(DIARY_TAB) => {
                if let Some(d) = &self.diary {
                    let filter = d.filter_rects().into_iter().enumerate();
                    out.extend(filter.map(|(i, r)| (r, Some(self.diary_hints + i))));
                }
            }
            _ => {}
        }
        out
    }

    /// The targets after the tab buttons start again when the active tab,
    /// the tasks tab's list or its mode changed: their flags cleared, a
    /// hint one of them held released.
    fn follow_targets(&mut self) {
        let tasks = self.tasks.as_ref();
        let of = (
            self.active,
            tasks.map_or(0, TasksTab::generation),
            tasks.map_or(tasks::Mode::Map, TasksTab::mode),
        );
        let n = self.hint_targets().len();
        if of != self.targets_of {
            self.targets_of = of;
            self.over.truncate(TABS);
            self.entered.truncate(TABS);
            if self.hint.as_ref().is_some_and(|h| h.owner >= TABS) {
                self.hint = None;
            }
        }
        self.over.resize(n, false);
        self.entered.resize(n, None);
        if self.hint.as_ref().is_some_and(|h| h.owner >= n) {
            self.hint = None;
        }
    }

    /// The cursor over each hint target.
    fn over_flags(&self, p: [f32; 2]) -> Vec<bool> {
        (self.hint_targets().iter())
            .map(|&(r, _)| dialog::contains(r, p))
            .collect()
    }

    /// Tab `i`'s caption look (3.3): selected `t`, under the cursor `h`,
    /// else `e`.
    fn look(&self, i: usize) -> &'static str {
        if i == self.selected {
            "t"
        } else if self.over[i] {
            "h"
        } else {
            "e"
        }
    }

    /// The window over the level (2.2), then the cursor.
    pub fn draw(&self, ctx: &mut Ctx, s: &mut Scene) -> io::Result<()> {
        if !self.open {
            return Ok(());
        }
        let l = &self.layout;
        ctx.picture(
            s,
            "pda background",
            &l.background.desc,
            l.background.rect,
            0.0,
            0,
            false,
            None,
        )?;
        frame_line(ctx, s, "pda mbbackground_frame_line", &l.mb_line)?;
        frame_line(ctx, s, "pda timer_frame_line", &l.timer_line)?;
        if !self.clock.is_empty() {
            let (b, font) = TextBox::of_static(&l.timer_title.desc, l.timer_title.rect);
            ctx.text(s, "pda clock", &encode(&self.clock), &b, font)?;
        }
        for (i, b) in l.buttons.iter().enumerate() {
            let (mut tb, font) = TextBox::of_static(&b.desc, b.rect);
            tb.align = b
                .desc
                .text
                .as_ref()
                .and_then(|t| t.align)
                .unwrap_or(HAlign::Centre);
            tb.vert_align = VAlign::Centre;
            tb.complex = false;
            tb.color = dialog::look_color(&b.desc, self.look(i), tb.color);
            if let Some(key) = b.desc.text.as_ref().and_then(|t| t.key.as_deref()) {
                ctx.text(s, &format!("pda tab {i}"), &ctx.data.text(key), &tb, font)?;
            }
        }
        for (i, sep) in l.separators.iter().enumerate() {
            let tb = TextBox {
                rect: sep.rect,
                offset: (0.0, 0.0),
                align: HAlign::Left,
                vert_align: VAlign::Top,
                complex: false,
                color: SEPARATOR_COLOR,
                line_gap: 0.0,
            };
            ctx.text(
                s,
                &format!("pda separator {i}"),
                SEPARATOR.as_bytes(),
                &tb,
                sep.font,
            )?;
        }
        // The active tab's window (each tab's own spec).
        if self.active == Some(MAP_TAB)
            && let Some(map) = &self.map
        {
            map.draw(ctx, s)?;
        }
        if self.active == Some(CONTACTS_TAB)
            && let Some(c) = &self.contacts
        {
            c.draw(ctx, s)?;
        }
        if self.active == Some(STATISTICS_TAB)
            && let Some(w) = &self.statistics
        {
            w.draw(ctx, s, self.cursor)?;
        }
        if self.active == Some(encyclopedia::TAB)
            && let Some(tab) = &self.encyclopedia
        {
            tab.draw(ctx, s)?;
        }
        if self.active == Some(TASKS_TAB)
            && let Some(tasks) = &self.tasks
        {
            tasks.draw(ctx, s)?;
        }
        if self.active == Some(DIARY_TAB)
            && let Some(d) = &self.diary
        {
            d.draw(ctx, s, &self.new_content)?;
        }
        for (i, b) in l.buttons.iter().enumerate() {
            let mark = if self.new_content[i] {
                &l.updated_mark
            } else {
                &l.old_mark
            };
            let Some(t) = &mark.texture else { continue };
            let r = Rect::new(b.mark.0, b.mark.1, mark.window.width, mark.window.height);
            let desc = picture_desc(&t.name, r, t.rect, t.color);
            ctx.picture(s, &format!("pda mark {i}"), &desc, r, 0.0, 0, false, None)?;
        }
        self.draw_hint(ctx, s)?;
        crate::draw::cursor(ctx, s, self.cursor)
    }

    /// pda-controls.md 6: the hint window over the interface, its frame
    /// line white with the text's alpha.
    fn draw_hint(&self, ctx: &mut Ctx, s: &mut Scene) -> io::Result<()> {
        let Some(h) = &self.hint else {
            return Ok(());
        };
        let d = &self.hint_desc;
        let line = Color::rgba(255, 255, 255, h.color.a);
        let r = h.rect;
        ctx.frame_line_colored(s, "pda hint line", &d.line, (r.x, r.y), r.width, line)?;
        let w = &d.description.window;
        let rect = Rect::new(r.x + w.x, r.y + w.y, h.text_width, w.height);
        let (mut tb, font) = TextBox::of_static(&d.description, rect);
        tb.complex = false;
        tb.color = h.color;
        ctx.text(s, "pda hint", &encode(&h.text), &tb, font)
    }

    /// What tests observe.
    pub fn state(&self) -> PdaState {
        PdaState {
            tab: self.active,
            selected: self.selected,
            clock: self.clock.clone(),
            cursor: self.cursor,
            tabs: (self.layout.buttons.iter().enumerate())
                .map(|(i, b)| TabState {
                    rect: [b.rect.x, b.rect.y, b.rect.width, b.rect.height],
                    mark: [b.mark.0, b.mark.1],
                    look: self.look(i),
                    new_content: self.new_content[i],
                })
                .collect(),
            map: self.map.as_ref().map(MapWindow::state),
            contacts: self.contacts.as_ref().map(ContactsWindow::state),
            statistics: self.statistics.as_ref().map(StatisticsWindow::state),
            encyclopedia: self.encyclopedia.as_ref().map(EncyclopediaWindow::state),
            tasks: self.tasks.as_ref().map(TasksTab::state),
            diary: (self.diary.as_ref()).map(|d| d.state(&self.new_content)),
            hint: self.hint.as_ref().map(|h| HintState {
                tab: h.owner,
                text: h.text.clone(),
                rect: [h.rect.x, h.rect.y, h.rect.width, h.rect.height],
                alpha: h.color.a,
            }),
        }
    }
}

/// A frame line (pda-controls.md 3): its band at the line's top-left.
fn frame_line(ctx: &mut Ctx, s: &mut Scene, layer: &str, line: &Placed) -> io::Result<()> {
    let Some(t) = &line.desc.texture else {
        return Ok(());
    };
    ctx.frame_line_colored(
        s,
        layer,
        &t.name,
        (line.rect.x, line.rect.y),
        line.rect.width,
        t.color,
    )
}

/// The clock's text at game time `ms` (2.3): `HH:MM DD/MM/YYYY`. The date
/// is the one whose game time (sav.md 12's formula) is the latest not
/// after `ms`: the game's own inverse conversion is unestablished (#741).
pub fn clock_text(ms: u64) -> String {
    const DAY: u64 = 24 * 60 * 60 * 1000;
    const MONTH_DAYS: [u64; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let leap = |y: u64| (y.is_multiple_of(4) && !y.is_multiple_of(100)) || y.is_multiple_of(400);
    // The formula's days before 1 January of year `y`.
    let start = |y: u64| (y - 1) * 365 + y / 4 - y / 100 + y / 400;
    let days = ms / DAY;
    let mut year = (days * 400 / 146_097).max(1);
    while year > 1 && start(year) > days {
        year -= 1;
    }
    while start(year + 1) <= days {
        year += 1;
    }
    let mut day = days - start(year);
    let mut month = 0;
    while month < 11 {
        let n = MONTH_DAYS[month] + u64::from(month == 1 && leap(year));
        if day < n {
            break;
        }
        day -= n;
        month += 1;
    }
    let minutes = ms % DAY / 60_000;
    format!(
        "{:02}:{:02} {:02}/{:02}/{:04}",
        minutes / 60,
        minutes % 60,
        day + 1,
        month + 1,
        year
    )
}

/// One tab as tests see it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TabState {
    /// The caption's rectangle, UI units.
    pub rect: [f32; 4],
    pub mark: [f32; 2],
    pub look: &'static str,
    pub new_content: bool,
}

/// The open window as tests see it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PdaState {
    pub tab: Option<usize>,
    pub selected: usize,
    pub clock: String,
    pub cursor: [f32; 2],
    pub tabs: Vec<TabState>,
    pub map: Option<MapState>,
    pub contacts: Option<ContactsState>,
    pub statistics: Option<StatisticsState>,
    pub encyclopedia: Option<EncyclopediaState>,
    pub tasks: Option<TasksState>,
    pub diary: Option<DiaryState>,
    pub hint: Option<HintState>,
}

/// The hint window as tests see it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct HintState {
    /// The button holding it: a tab, [`TABS`] + a map tool, then the
    /// diary's filter buttons.
    pub tab: usize,
    pub text: String,
    pub rect: [f32; 4],
    /// The text's alpha as last animated.
    pub alpha: u8,
}
