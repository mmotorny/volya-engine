// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The tasks tab on layouts with the spec's values (pda-tasks.md 2, 3.3,
//! 3.4, 7.2) and synthetic tasks, in the PDA window: the layout, filling
//! the list and when, the items' geometry, texts and per-frame values, the
//! filter, the clicks, showing an objective on the map and the task's
//! articles, choosing the active objective, the time texts, the scroll
//! views, the corner animation, the hints, and every input path (mouse
//! buttons, wheel, touch and gamepad through the cursor).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use super::*;
use crate::core::info_portions::KnownArticle;
use crate::core::input::{Event, Input, Key, MouseButton};
use crate::fixture::{self, MemVfs};
use crate::level_maps::LevelMaps;
use crate::pda_window::map::{MapLayout, MapPlayer, MapWindow};
use crate::pda_window::map_tests::{GAME, HINTS, MAP_SPOTS, SCROLL};
use crate::pda_window::tests::{keys, window};
use crate::pda_window::{Frame, MAP_SHOWN, MAP_TAB, PdaWindow, TASKS_TAB};
use crate::script::story::{Objective, PlayerTasks, Task};
use volya_engine_formats::lanims::{ColourAnimations, Entry};
use volya_engine_formats::ui::ColorDefs;
use volya_engine_formats::xml;

/// `pda_events.xml` with the values of 2 and pda-map.md 1.1 (the tasks
/// pane), with the elements nothing reads (10).
pub(crate) const EVENTS: &str = r#"<window>
<main_wnd x="110" y="90" width="761" height="475">
<left_frame x="0" y="0" width="340" height="475"><texture>ui_pda_frame_sub</texture>
<auto_static x="0" y="44" width="340" height="4" stretch="1"><texture>ui\ui_pda_horizontal_line</texture></auto_static>
<left_frame_header x="8" y="17" width="325" height="27"><texture>ui_string_02</texture>
<title x="40" y="0" width="200" height="27"><text font="letterica25" r="225" g="225" b="250">Tasks</text></title>
<anim_static x="2" y="-3" width="32" height="32" frames="16" duration="1000" columns="8" frame_width="32" frame_height="32" cyclic="1" autoplay="1"><texture>ui\ui_pda_anims_01</texture></anim_static>
</left_frame_header>
<list x="0" y="48" width="334" height="421" right_ident="10" bottom_indent="42" scroll_profile="pda"/>
<filter_tab x="15" y="450" width="293" height="18">
<button x="0" y="0" width="90" height="18" hint="pda_btn_active_hint"><text font="letterica18" align="l">pda_btn_active</text>
<text_color><e r="127" g="127" b="127"/><t r="231" g="168" b="12"/><h r="255" g="255" b="255"/></text_color></button>
<button x="100" y="0" width="90" height="18" hint="pda_btn_accomplished_hint"><text font="letterica18" align="l">pda_btn_accomplished</text>
<text_color><e r="127" g="127" b="127"/><t r="231" g="168" b="12"/><h r="255" g="255" b="255"/></text_color></button>
<button x="200" y="0" width="90" height="18" hint="pda_btn_failed_hint"><text font="letterica18" align="l">pda_btn_failed</text>
<text_color><e r="127" g="127" b="127"/><t r="231" g="168" b="12"/><h r="255" g="255" b="255"/></text_color></button>
<notused_button x="300" y="0" width="90" height="18" hint="pda_btn_own_hint"><text>pda_btn_own</text></notused_button>
</filter_tab>
<primary_or_all x="10" y="20" width="17" height="17" check_mode="1"><texture>ui_PDA_checker</texture></primary_or_all>
</left_frame>
<right_frame x="352" y="0" width="409" height="475">
<map_wnd><main_wnd x="0" y="0" width="409" height="475">
<main_map_frame x="0" y="0" width="409" height="475"><texture>ui_pda_frame_sub</texture>
<level_frame x="8" y="41" width="373" height="406"/></main_map_frame>
<map_header_frame_line x="8" y="17" width="395" height="21"><texture>ui_string_03</texture><title/>
<tool_bar>
<global_map_btn x="0" y="1" width="21" height="15" check_mode="0" hint="global_map_btn_hint"><texture>ui_icons_newPDA_compas</texture></global_map_btn>
<actor_btn x="22" y="1" width="21" height="15" check_mode="0" hint="actor_btn_hint"><texture>ui_icons_newPDA_showpers</texture></actor_btn>
<zoom_in_btn x="296" y="2" width="21" height="15" check_mode="1" hint="zoom_in_btn_hint"><texture>ui_icons_newPDA_zoom</texture></zoom_in_btn>
<zoom_out_btn x="318" y="2" width="21" height="15" check_mode="1" hint="zoom_out_btn_hint"><texture>ui_icons_newPDA_ZoomMin</texture></zoom_out_btn>
<notused_highlight_spot_btn x="44" y="1" width="21" height="15"/>
</tool_bar></map_header_frame_line>
<text_hint x="735" y="450" width="100" height="22" complex_mode="1"><text font="graffiti22"/></text_hint>
</main_wnd></map_wnd>
<task_descr_view x="0" y="0" width="409" height="475">
<main_frame x="0" y="0" width="409" height="475"><texture>ui_pda_frame_sub</texture>
<header_frame_line x="8" y="17" width="395" height="21"><texture>ui_string_03</texture>
<title x="10" y="0" width="300" height="21"><text font="letterica16">st_pda_task_detail_information</text></title></header_frame_line>
<scroll_view x="8" y="45" width="394" height="425" right_ident="10" scroll_profile="pda">
<objective_item x="0" y="0" width="1" height="1"/></scroll_view>
</main_frame></task_descr_view>
</right_frame>
</main_wnd></window>"#;

/// `job_item.xml` with the values of 3.3 and 3.4 (and the elements nothing
/// reads, 10).
pub(crate) const ITEMS: &str = r#"<window>
<task_root_item x="0" y="0" width="320" height="100">
<image x="8" y="16" width="83" height="47"/>
<caption x="93" y="16" width="180" height="18" complex_mode="1"><text font="letterica18" align="l"/></caption>
<caption_time x="93" y="86" width="210" height="18"><text font="letterica16" r="150" g="150" b="180" a="255" align="l"/></caption_time>
<rem_time x="93" y="50" width="210" height="18" _light_anim="ui_slow_blinking" la_cyclic="1" la_texture="0" la_text="1" la_alpha="1"><text font="letterica16" r="150" g="150" b="180" a="255" align="l"/></rem_time>
<switch_description_btn x="272" y="16" width="20" height="20" check_mode="1" hint="pda_switch_description_btn_hint"><texture>ui_icons_newPDA_showtext</texture></switch_description_btn>
<location_btn x="272" y="40" width="20" height="20" check_mode="1"><texture>ui_icons_newPDA_showMarkonmap</texture></location_btn>
</task_root_item>
<task_sub_item x="0" y="0" width="320" height="30">
<state_image x="8" y="10" width="11" height="11"/>
<description x="25" y="8" width="220" height="16" complex_mode="1"><text font="letterica16" r="255" g="255" b="255"/>
<text_colors><active r="128" g="128" b="128"/><failed r="150" g="150" b="180"/><accomplished r="150" g="150" b="180"/></text_colors></description>
<active_objecttive_image x="249" y="4" width="19" height="19" stretch="1" light_anim="ui_too_slow_blinking" la_cyclic="1" la_texture="1" la_text="0" la_alpha="1"><texture>ui_cur_task</texture></active_objecttive_image>
<show_descr_btn x="272" y="4" width="21" height="19" check_mode="1" hint="pda_show_descr_btn_hint"><texture>ui_icons_newPDA_gomark</texture></show_descr_btn>
<show_pointer_btn x="249" y="4" width="18" height="18" check_mode="1"><texture>ui_icons_newPDA_setSelect</texture></show_pointer_btn>
</task_sub_item>
</window>"#;

/// `encyclopedia_item.xml` (7.2).
pub(crate) const ARTICLES: &str = r#"<window>
<encyclopedia_wnd><objective_item x="0" y="0" width="390" height="10"/></encyclopedia_wnd>
<events_wnd><objective_item x="0" y="0" width="365" height="10">
<image x="170" y="32" width="5" height="5" stretch="1"/>
<text_cont x="0" y="90" width="365" height="10" complex_mode="1"><text font="letterica18"/></text_cont>
</objective_item></events_wnd></window>"#;

/// A synthetic `ui_too_slow_blinking`: alpha 255 to 0 over 1 s.
fn animations() -> ColourAnimations {
    ColourAnimations {
        version: 1,
        entries: vec![Entry {
            name: b"ui_too_slow_blinking".to_vec(),
            frame_rate: 10.0,
            frame_count: 10,
            keys: vec![(0, 0xFFFF_FFFF), (10, 0x00FF_FFFF)],
        }],
    }
}

fn doc(s: &str) -> xml::Document {
    xml::parse(s.as_bytes()).unwrap()
}

/// pda-window.md 2.1: the background's top-left.
const ORIGIN: (f32, f32) = (3.0, 20.0);

fn tasks_layout() -> TasksLayout {
    let colors = ColorDefs::default();
    let (events, items, articles, scroll) = (doc(EVENTS), doc(ITEMS), doc(ARTICLES), doc(SCROLL));
    TasksLayout::read(
        &events,
        ORIGIN,
        &items,
        &articles,
        &scroll,
        &colors,
        &animations(),
    )
    .unwrap()
}

/// 18 units a line, 10 units a character.
fn measure() -> Measure {
    Box::new(|_, text: &[u8], width, complex| {
        let lines = if complex {
            (text.len() as f32 * 10.0 / width).ceil().max(1.0)
        } else {
            1.0
        };
        18.0 * lines
    })
}

fn tab() -> TasksTab {
    let layout = tasks_layout();
    let r = layout.right_frame;
    let map = MapLayout::read_at(
        &doc(EVENTS),
        layout::MAP_ELEMENT,
        (r.x, r.y),
        &doc(MAP_SPOTS),
        &doc(HINTS),
        &doc(SCROLL),
        &ColorDefs::default(),
    )
    .unwrap();
    let game = volya_engine_formats::ltx::parse(GAME.as_bytes()).unwrap();
    let maps = LevelMaps::read(&game).unwrap();
    let map = MapWindow::new(map, maps, Box::new(|_: &[u8]| 20.0));
    TasksTab::new(layout, map, measure())
}

/// The New Game's start, 01.05.2012 05:30 (sav.md 12; pda-tasks.md 9.1).
const START: u64 = 63_471_533_400_000;
const HOUR: u64 = 3_600_000;

fn objective(n: i32, state: i32, text: &str) -> Rc<RefCell<Objective>> {
    let mut o = Objective::new(None, n);
    o.state = state;
    o.description = Some(text.as_bytes().to_vec());
    Rc::new(RefCell::new(o))
}

/// A task `id` with title `title` and objectives of `states` (0 the
/// task's), received at the start.
fn task(id: &str, title: &str, states: &[i32]) -> TaskRef {
    let objectives = (states.iter().enumerate())
        .map(|(n, &s)| objective(n as i32, s, &format!("{id}_{n}")))
        .collect();
    Rc::new(RefCell::new(Task {
        id: Some(id.as_bytes().to_vec()),
        title: Some(title.as_bytes().to_vec()),
        objectives,
        received: START,
        time_limit: START,
        ..Task::default()
    }))
}

struct Run {
    tree: MemVfs,
    window: PdaWindow,
    input: Input,
    now: u64,
    game_time: u64,
    tasks: PlayerTasks,
    articles: Vec<KnownArticle>,
    contents: HashMap<String, ArticleContent>,
    /// Map spots by objective description.
    spots: HashMap<String, SpotPlace>,
    paused: bool,
}

impl Run {
    fn new() -> Self {
        let window = window().with_tasks(tab(), &|k| k.to_owned(), &|_, t| 10.0 * t.len() as f32);
        Self {
            tree: fixture::tree(),
            window,
            input: Input::new(),
            now: 0,
            game_time: START,
            tasks: PlayerTasks::default(),
            articles: Vec::new(),
            contents: HashMap::new(),
            spots: HashMap::new(),
            paused: false,
        }
    }

    /// The window open on the tasks tab after a frame.
    fn open(tasks: Vec<TaskRef>) -> Self {
        let mut r = Self::new();
        r.tasks.list = tasks;
        r.window.switch_to(TASKS_TAB);
        r.window.open([0.0, 0.0]);
        r.window.take_portions();
        r.frame();
        r
    }

    fn frame(&mut self) {
        let data = fixture::data(&self.tree);
        self.now += 16;
        let spots = &self.spots;
        let spot = |o: &Objective| {
            let d = cp1251::decode(o.description.as_deref().unwrap_or_default());
            spots.get(&d).cloned()
        };
        let contents = &self.contents;
        let article = |id: &str| contents.get(id).cloned();
        let source = TasksSource {
            tasks: Some(&self.tasks),
            spot: &spot,
            articles: &self.articles,
            article: &article,
        };
        self.input.set_pad_cursor(true);
        let targets = crate::dialog::cursor_targets(&self.window.cursor_targets());
        (self.input).pad_cursor_frame(self.now as f64, &targets, !self.window.map_shown());
        self.window.update(Frame {
            data: &data,
            tree: &self.tree,
            info: None,
            keys: &keys(),
            game_time: self.game_time,
            now: self.now,
            global_ms: self.now,
            input: &self.input,
            paused: self.paused,
            alive: true,
            player: Some(MapPlayer {
                level: "l01_escape",
                position: [0.0, 0.0],
                yaw: 0.0,
            }),
            tasks: Some(&source),
        });
        self.window.settle_tasks(&data, Some(&source));
        for request in self.window.take_requests() {
            let Request::SetActive(a) = request;
            self.tasks.active = a;
        }
        self.input.end_frame();
    }

    fn state(&self) -> TasksState {
        self.window.state().tasks.unwrap()
    }

    fn move_to(&mut self, p: [f32; 2]) {
        self.input.handle(Event::PointerMoved { at: p });
        self.frame();
    }

    fn button(&mut self, button: MouseButton, pressed: bool) {
        self.input.handle(Event::PointerButton {
            at: None,
            button,
            pressed,
            time: self.now as f64,
        });
    }

    /// A left click at `p`, apart from the previous one.
    fn click(&mut self, p: [f32; 2]) {
        self.now += 300;
        self.move_to(p);
        self.button(MouseButton::Left, true);
        self.frame();
        self.button(MouseButton::Left, false);
        self.frame();
    }

    /// Two left clicks at `p` within 250 ms.
    fn double_click(&mut self, p: [f32; 2]) {
        self.click(p);
        self.button(MouseButton::Left, true);
        self.frame();
        self.button(MouseButton::Left, false);
        self.frame();
    }

    /// Item `i`'s rectangle, absolute.
    fn item(&self, i: usize) -> Rect {
        let [x, y, w, h] = self.state().items[i].rect;
        Rect::new(x, y, w, h)
    }

    /// A point inside item `i` and outside its buttons.
    fn in_item(&self, i: usize) -> [f32; 2] {
        let r = self.item(i);
        [r.x + 30.0, r.y + 12.0]
    }

    /// Item `i`'s check button's centre.
    fn check(&self, i: usize) -> [f32; 2] {
        let r = self.item(i);
        let l = self.window.tasks().unwrap().layout();
        let w = if self.state().items[i].objective == 0 {
            &l.task_item.switch.desc.window
        } else {
            &l.objective_item.show_descr.desc.window
        };
        [r.x + w.x + w.width / 2.0, r.y + w.y + w.height / 2.0]
    }

    fn filter(&self, i: usize) -> [f32; 2] {
        let r = self.window.tasks().unwrap().layout().filter[i].rect;
        [r.x + r.width / 2.0, r.y + r.height / 2.0]
    }
}

/// 2: the elements at the absolute places of the table, the tab at
/// (113, 110); pda-map.md 1.1: the tasks pane's map window.
#[test]
fn reads_the_tab_at_the_spec_s_places() {
    let l = tasks_layout();
    assert_eq!(l.main, Rect::new(113.0, 110.0, 761.0, 475.0));
    assert_eq!(l.left_frame.rect, Rect::new(113.0, 110.0, 340.0, 475.0));
    assert_eq!(l.left_frame.base.as_deref(), Some("ui_pda_frame_sub"));
    assert_eq!(l.left_frame.statics.len(), 1);
    assert_eq!(l.header.rect, Rect::new(121.0, 127.0, 325.0, 27.0));
    let title = l.header.title.as_ref().unwrap();
    assert_eq!(
        title.desc.text.as_ref().unwrap().key.as_deref(),
        Some("Tasks")
    );
    assert_eq!(l.list.rect, Rect::new(113.0, 158.0, 334.0, 421.0));
    // ui-layout.md 9.1: the view shortened by `bottom_indent`.
    assert_eq!(l.list.view(), Rect::new(113.0, 158.0, 334.0, 379.0));
    assert_eq!(l.list.bar(), Rect::new(430.0, 158.0, 17.0, 421.0));
    assert_eq!(l.right_frame, Rect::new(465.0, 110.0, 409.0, 475.0));
    assert_eq!(l.descr_frame.rect, Rect::new(465.0, 110.0, 409.0, 475.0));
    assert_eq!(l.descr_header.rect, Rect::new(473.0, 127.0, 395.0, 21.0));
    assert_eq!(l.descr_list.rect, Rect::new(473.0, 155.0, 394.0, 425.0));
    // 4: three buttons; `notused_button` is not one.
    let filter: Vec<Rect> = l.filter.iter().map(|b| b.rect).collect();
    assert_eq!(filter.len(), 3);
    assert_eq!(filter[0], Rect::new(128.0, 560.0, 90.0, 18.0));
    let o = &l.objective_item;
    assert_eq!(
        o.colors,
        [
            Color::rgba(128, 128, 128, 255),
            Color::rgba(150, 150, 180, 255),
            Color::rgba(150, 150, 180, 255)
        ]
    );
    assert!(o.active_on_texture && o.active_animation.as_ref().unwrap().alpha);
    assert_eq!(l.article_item.width, 365.0);
    let t = tab();
    let m = t.map().layout();
    assert_eq!(m.main, Rect::new(465.0, 110.0, 409.0, 475.0));
    assert_eq!(m.frame, Rect::new(473.0, 151.0, 373.0, 406.0));
    let (textures, strings) = t.references();
    assert!(textures.contains(&"ui_icons_newPDA_showmap_t".to_owned()));
    assert!(textures.contains(&"ui_icons_PDA_subtask_failed".to_owned()));
    assert!(strings.contains(&"ui_st_time_remains".to_owned()));
}

/// 3.2, 4: one item per objective of each task the filter matches, in
/// the tasks' order; the filter's buttons change it.
#[test]
fn the_list_holds_the_filter_s_tasks_with_every_objective() {
    use crate::script::story::{COMPLETED, FAIL, IN_PROGRESS};
    let tasks = vec![
        task("a", "A", &[IN_PROGRESS, COMPLETED, IN_PROGRESS]),
        task("b", "B", &[COMPLETED, COMPLETED]),
        task("c", "C", &[FAIL, IN_PROGRESS]),
        task("d", "D", &[IN_PROGRESS]),
    ];
    let mut r = Run::open(tasks);
    let listed = |r: &Run| -> Vec<(String, usize)> {
        (r.state().items.iter())
            .map(|i| (i.task.clone(), i.objective))
            .collect()
    };
    let pairs = |v: &[(&str, usize)]| -> Vec<(String, usize)> {
        v.iter().map(|&(t, n)| (t.to_owned(), n)).collect()
    };
    assert_eq!(listed(&r), pairs(&[("a", 0), ("a", 1), ("a", 2), ("d", 0)]));
    // Laid out one below the other from `right_ident`.
    let s = r.state();
    assert_eq!(s.items[0].rect[..2], [123.0, 158.0]);
    assert_eq!(s.items[1].rect[1], 158.0 + s.items[0].rect[3]);
    r.click(r.filter(1));
    assert_eq!(r.state().filter, 1);
    assert_eq!(listed(&r), pairs(&[("b", 0), ("b", 1)]));
    r.click(r.filter(2));
    assert_eq!(listed(&r), pairs(&[("c", 0), ("c", 1)]));
    assert_eq!(
        r.window.state().tabs[0].look,
        "t",
        "the tab bar keeps its tab"
    );
}

/// 3.3: the item's geometry, the worked example: one line of title gives
/// `caption_time` at 19 + h, the height max(63, 37 + h); a time limit adds
/// `rem_time` at 37 + h and the height max(63, 55 + h); a long title wraps
/// and the item grows.
#[test]
fn the_task_item_grows_with_its_title_and_time_limit() {
    use crate::script::story::IN_PROGRESS;
    let limited = task("b", "B", &[IN_PROGRESS]);
    limited.borrow_mut().time_limit = START + 24 * HOUR;
    let long = task("c", &"x".repeat(40), &[IN_PROGRESS]);
    let r = Run::open(vec![task("a", "A", &[IN_PROGRESS]), limited, long]);
    let s = r.state();
    let (a, b, c) = (&s.items[0], &s.items[1], &s.items[2]);
    assert_eq!(
        (a.time_y, a.remaining_y, a.rect[3]),
        (Some(37.0), None, 63.0)
    );
    assert_eq!(
        (b.time_y, b.remaining_y, b.rect[3]),
        (Some(37.0), Some(55.0), 73.0)
    );
    // 40 characters in 180 units: three lines of 18.
    assert_eq!((c.time_y, c.rect[3]), (Some(73.0), 91.0));
    assert_eq!(a.time.as_deref(), Some("01/05/2012 05:30"));
    assert_eq!(a.text, "A", "a title not a string id shows itself");
    assert_eq!(a.button.as_deref(), Some(SHOW_TEXT));
    // 3.5: «Осталось» and the remaining time, each frame.
    assert_eq!(
        b.remaining.as_deref(),
        Some("ui_st_time_remains 1 ui_st_days")
    );
}

/// 3.4: the objective item's height, state picture's colour by state.
#[test]
fn objective_items_take_their_state_s_colour() {
    use crate::script::story::{COMPLETED, FAIL, IN_PROGRESS};
    let t = task("a", "A", &[IN_PROGRESS, IN_PROGRESS, COMPLETED, FAIL]);
    t.borrow().objectives[1].borrow_mut().description = Some(b"y".repeat(50));
    let r = Run::open(vec![t]);
    let s = r.state();
    // max(23, 8 + H): one line 23; 50 characters in 220 units, 3 lines.
    assert_eq!(s.items[1].rect[3], 62.0);
    assert_eq!(s.items[2].rect[3], 26.0);
    assert_eq!(s.items[1].color, Some([128, 128, 128, 255]));
    assert_eq!(s.items[2].color, Some([150, 150, 180, 255]));
    assert_eq!(s.items[3].color, Some([150, 150, 180, 255]));
    assert_eq!(s.items[3].state, Some(FAIL));
}

/// 9.1, 9.2: the time texts' worked examples (c3 E1–E10).
#[test]
fn the_time_texts_follow_the_calendar_fields() {
    assert_eq!(received_text(START), "01/05/2012 05:30");
    let units: Vec<String> = ["мес.", "дн.", "час.", "мин.", "сек."]
        .map(str::to_owned)
        .into();
    let limit = START + 24 * HOUR;
    let at = |ms: u64| remaining_text(ms, limit, &units);
    assert_eq!(at(START + HOUR / 2), "1 дн.");
    assert_eq!(at(START + 18 * HOUR + 29 * 60_000), "1 дн.");
    assert_eq!(at(START + 18 * HOUR + 40 * 60_000), "5 час.");
    assert_eq!(at(START + 23 * HOUR + 40 * 60_000), "20 мин.");
    assert_eq!(at(limit - 30_000), "1 мин.");
    assert_eq!(at(limit), "");
    // 08:50 to 09:10: the hours differ.
    let from = START + 3 * HOUR + 20 * 60_000;
    assert_eq!(remaining_text(from, from + 20 * 60_000, &units), "1 час.");
    // 31 May 23:00 to 1 June 01:00: the months differ, one more space.
    let may_31 = START + 30 * 24 * HOUR + 17 * HOUR + 30 * 60_000;
    assert_eq!(remaining_text(may_31, may_31 + 2 * HOUR, &units), "1 мес. ");
    // A limit passed: negative.
    assert_eq!(remaining_text(limit + HOUR, limit, &units), "-1 час.");
}

/// 3.1: shown, the list is filled; hidden, emptied; a change of the
/// player's tasks fills it again while shown; nothing else does.
#[test]
fn the_list_is_filled_again_when_shown_and_on_changes() {
    use crate::script::story::IN_PROGRESS;
    let mut r = Run::open(vec![task("a", "A", &[IN_PROGRESS])]);
    assert_eq!(r.state().items.len(), 1);
    r.tasks.list.push(task("b", "B", &[IN_PROGRESS]));
    r.frame();
    assert_eq!(r.state().items.len(), 1, "not filled without a change");
    r.window.tasks_changed();
    r.frame();
    assert_eq!(r.state().items.len(), 2);
    r.window.switch_to(MAP_TAB);
    r.frame();
    assert!(r.state().items.is_empty(), "hidden: emptied");
    r.tasks.list.push(task("c", "C", &[IN_PROGRESS]));
    r.window.switch_to(TASKS_TAB);
    // 12, pda-window.md 8: the map pane shown gives `ui_pda_map_local`.
    assert!(r.window.take_portions().contains(&MAP_SHOWN));
    r.frame();
    assert_eq!(r.state().items.len(), 3);
    // pda-window.md 2.4: the change sets the tab's new-content flag.
    r.window.switch_to(MAP_TAB);
    r.window.tasks_changed();
    assert!(r.window.state().tabs[0].new_content);
}

/// 3.2: a task without objectives is fatal.
#[test]
fn a_task_without_objectives_is_fatal() {
    let empty = Rc::new(RefCell::new(Task {
        id: Some(b"none".to_vec()),
        ..Task::default()
    }));
    let mut r = Run::open(vec![empty]);
    assert!(r.window.take_fatal().unwrap().contains("none"));
}

/// 3.5, 8: the active objective's picture, blinking on its alpha; a double
/// click on an objective in progress chooses it, on the active one none;
/// on a finished objective or a task item nothing.
#[test]
fn a_double_click_chooses_the_active_objective() {
    use crate::script::story::{COMPLETED, IN_PROGRESS};
    let t = task(
        "a",
        "A",
        &[IN_PROGRESS, IN_PROGRESS, IN_PROGRESS, COMPLETED],
    );
    let mut r = Run::open(vec![t.clone()]);
    r.tasks.active = Some((t.clone(), 1));
    r.frame();
    let s = r.state();
    assert_eq!(
        s.items.iter().map(|i| i.active).collect::<Vec<_>>(),
        [false, true, false, false]
    );
    for _ in 0..20 {
        r.frame();
    }
    assert!(r.state().items[1].active_alpha < 255, "blinking");
    r.double_click(r.in_item(2));
    assert!(r.tasks.is_active(&t, 2));
    r.frame();
    assert!(r.state().items[2].active && !r.state().items[1].active);
    // Its map button included.
    r.spots.insert("a_2".into(), spot());
    r.frame();
    r.double_click(r.check(2));
    assert!(r.tasks.active.is_none(), "the active one: none");
    r.double_click(r.in_item(3));
    assert!(r.tasks.active.is_none(), "completed: nothing");
    r.double_click(r.in_item(0));
    assert!(r.tasks.active.is_none(), "a task item: nothing");
}

fn spot() -> SpotPlace {
    SpotPlace {
        level: "l01_escape".into(),
        position: [100.0, 300.0],
    }
}

/// 3.5, 5, 6: in map mode an objective with a map spot shows its map
/// button; a click on it or on the item shows the spot with "zoom up" and
/// checks it; a spot on a level without a picture logs and the map stays.
#[test]
fn a_click_shows_the_objective_s_place_on_the_map() {
    use crate::script::story::IN_PROGRESS;
    let mut r = Run::open(vec![task(
        "a",
        "A",
        &[IN_PROGRESS, IN_PROGRESS, IN_PROGRESS],
    )]);
    r.spots.insert("a_1".into(), spot());
    r.spots.insert(
        "a_2".into(),
        SpotPlace {
            level: "l99_nowhere".into(),
            position: [0.0, 0.0],
        },
    );
    r.frame();
    let s = r.state();
    assert_eq!(s.items[1].button.as_deref(), Some("ui_icons_newPDA_gomark"));
    // Let the first showing's flight end.
    for _ in 0..600 {
        r.frame();
    }
    let before = r.state().map;
    r.click(r.in_item(1));
    let s = r.state();
    assert!(s.items[1].checked && !s.items[2].checked);
    let m = s.map;
    assert_ne!(m.target, before.target, "the map moves to the place");
    assert!(m.moving);
    r.click(r.check(2));
    assert_eq!(
        r.window.take_log(),
        ["~ Level Map 'l99_nowhere' not registered"]
    );
    let s = r.state();
    assert!(s.items[2].checked && !s.items[1].checked);
    assert_eq!(s.map.target, m.target, "a level without a picture: no move");
    // Without a spot: no button, a click moves nothing.
    r.spots.clear();
    r.frame();
    assert_eq!(r.state().items[1].button, None);
}

/// 5, 6, 7: the switch button turns the right pane to the description
/// view with the task's articles; the filter turns it back.
#[test]
fn the_switch_shows_the_task_s_articles() {
    use crate::script::story::IN_PROGRESS;
    let t = task("esc_task", "A", &[IN_PROGRESS, IN_PROGRESS]);
    t.borrow().objectives[0].borrow_mut().article = b"own".to_vec();
    let mut r = Run::open(vec![t]);
    let known = |id: &str, kind: Option<&str>| KnownArticle {
        received: START,
        id: id.into(),
        read: false,
        article_type: kind.map(str::to_owned),
    };
    r.articles = vec![
        known("grouped", Some("task")),
        known("other_type", Some("encyclopedia")),
        known("sub", Some("TASK")),
        known("own", Some("task")),
        known("elsewhere", Some("task")),
        known("prefix_only", Some("task")),
    ];
    let content = |group: &str, picture: Option<(String, Rect)>| ArticleContent {
        group: group.as_bytes().to_vec(),
        text: b"text".to_vec(),
        picture,
    };
    let picture = Some(("ui\\ui_npc".to_owned(), Rect::new(0.0, 0.0, 165.0, 108.0)));
    r.contents
        .insert("grouped".into(), content("esc_task", picture));
    r.contents
        .insert("other_type".into(), content("esc_task", None));
    r.contents.insert("sub".into(), content("esc_task/0", None));
    r.contents.insert("own".into(), content("", None));
    r.contents
        .insert("elsewhere".into(), content("esc_other", None));
    r.contents
        .insert("prefix_only".into(), content("esc_task_x", None));
    r.click(r.check(0));
    let s = r.state();
    assert_eq!(s.mode, Mode::Description);
    assert!(s.items[0].checked);
    assert_eq!(s.items[0].button.as_deref(), Some(SHOW_MAP));
    let ids: Vec<&str> = s.articles.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(ids, ["grouped", "sub", "own"]);
    // 7.2: a picture centred at y 32, the text below it; none: from 37.
    let a = &s.articles[0];
    assert_eq!(a.image, [100.0, 32.0, 165.0, 108.0]);
    assert_eq!((a.text_y, a.height), (140.0, 158.0));
    assert_eq!((s.articles[1].text_y, s.articles[1].height), (37.0, 55.0));
    // In description mode no objective shows its map button.
    r.spots.insert("esc_task_1".into(), spot());
    r.frame();
    assert_eq!(r.state().items[1].button, None);
    // Back with the switch; the filter also returns to map mode.
    r.click(r.check(0));
    assert_eq!(r.state().mode, Mode::Map);
    r.click(r.check(0));
    r.click(r.filter(1));
    assert_eq!(r.state().mode, Mode::Map);
    assert_eq!(r.state().articles.len(), 3, "the view keeps its articles");
}

/// PD-2 4: the right and middle buttons press a check button too.
#[test]
fn the_right_button_presses_the_switch() {
    use crate::script::story::IN_PROGRESS;
    let mut r = Run::open(vec![task("a", "A", &[IN_PROGRESS])]);
    r.move_to(r.check(0));
    r.button(MouseButton::Right, true);
    r.frame();
    r.button(MouseButton::Right, false);
    r.frame();
    assert_eq!(r.state().mode, Mode::Description);
    r.button(MouseButton::Middle, true);
    r.frame();
    assert_eq!(r.state().mode, Mode::Map);
}

/// options-screens.md 4.7, 4.8: the wheel and the bar's arrows scroll the
/// list; a press and a release on an item scrolled are its click.
#[test]
fn the_list_scrolls() {
    use crate::script::story::IN_PROGRESS;
    let tasks = (0..8)
        .map(|i| task(&format!("t{i}"), "T", &[IN_PROGRESS]))
        .collect();
    let mut r = Run::open(tasks);
    // 8 items of 63 and the bottom indent: max 546, page 421, step 42.
    assert_eq!(r.state().list_scroll, [0, 546, 421, 42]);
    r.move_to(r.in_item(0));
    r.input.handle(Event::Wheel { steps: 1 });
    r.frame();
    assert_eq!(r.state().list_scroll[0], 42);
    assert_eq!(r.state().items[0].rect[1], 158.0 - 42.0);
    let bar = r.window.tasks().unwrap().layout().list.bar();
    let down = [bar.x + 8.0, bar.y + bar.height - 10.0];
    r.click(down);
    // The press and the click: two steps.
    assert_eq!(r.state().list_scroll[0], 126);
    r.input.handle(Event::Wheel { steps: -1 });
    r.frame();
    assert_eq!(r.state().list_scroll[0], 84);
}

/// pda-controls.md 7: the corner picture's frame steps every 63 ms of the
/// interface clock and starts again after 1 s.
#[test]
fn the_corner_picture_plays() {
    let mut r = Run::open(Vec::new());
    for _ in 0..4 {
        r.frame();
    }
    // 4 frames of 16 ms after the first update.
    assert_eq!(r.state().anim_frame, 1);
    for _ in 0..58 {
        r.frame();
    }
    assert_eq!(r.state().anim_frame, 15);
    r.frame();
    assert_eq!(r.state().anim_frame, 0);
}

/// pda-controls.md 6: the switch button's hint shows after 500 ms over it.
#[test]
fn the_buttons_show_their_hints() {
    use crate::script::story::IN_PROGRESS;
    let mut r = Run::open(vec![task("a", "A", &[IN_PROGRESS])]);
    r.move_to(r.check(0));
    for _ in 0..40 {
        r.frame();
    }
    let h = r.window.state().hint.expect("the hint");
    assert_eq!(h.text, "pda_switch_description_btn_hint");
    r.move_to(r.filter(2));
    for _ in 0..40 {
        r.frame();
    }
    assert_eq!(r.window.state().hint.unwrap().text, "pda_btn_failed_hint");
}

/// 11: the map pane takes the keypad's zoom in map mode only; the window's
/// keys still act.
#[test]
fn the_map_pane_keeps_its_keys_in_map_mode() {
    use crate::script::story::IN_PROGRESS;
    let mut r = Run::open(vec![task("a", "A", &[IN_PROGRESS])]);
    let kept = r.window.kept(&keys());
    assert!(kept.contains(&crate::core::input::Control::Key(Key::NumpadAdd)));
    r.click(r.check(0));
    let kept = r.window.kept(&keys());
    assert!(!kept.contains(&crate::core::input::Control::Key(Key::NumpadAdd)));
}

/// Touch and the gamepad reach the tab through the window's cursor: the
/// gamepad's south button clicks an item's switch.
#[test]
fn the_gamepad_presses_the_switch() {
    use crate::core::input::GamepadButton;
    use crate::script::story::IN_PROGRESS;
    let mut r = Run::open(vec![task("a", "A", &[IN_PROGRESS])]);
    assert!(
        (r.window.cursor_targets().iter()).any(|t| crate::dialog::contains(*t, r.check(0))),
        "the switch is a cursor target"
    );
    r.move_to(r.check(0));
    for pressed in [true, false] {
        r.input.handle(Event::GamepadButton {
            button: GamepadButton::South,
            pressed,
        });
        r.frame();
    }
    assert_eq!(r.state().mode, Mode::Description);
}
