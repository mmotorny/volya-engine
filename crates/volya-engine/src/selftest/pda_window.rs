// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The PDA window (docs/behavior/pda-window.md) built from the game's
//! data and drawn without errors: on the tasks tab at the New Game's start,
//! the diary's new-content mark set and the cursor resting on the contacts
//! tab, its hint shown (pda-controls.md 6). Every texture id and string
//! key it draws exists. Frame `pda`. The map tab (pda-map.md) after its
//! first showing's flight to the New Game's start, the cursor resting on
//! the player's mark (frame `pda-map`), then at the global map with the
//! cursor on Escape's picture (frame `pda-map-global`). The contacts tab
//! (pda-contacts.md) with synthetic contacts whose rank, reputation,
//! community and relation are read with the game's tables
//! (character-ratings.md 2, 3), their pictures the game's specific
//! characters', one dead, the first selected (frame `pda-contacts`). The
//! encyclopedia tab (pda-encyclopedia.md) with the data's first
//! encyclopedia articles known: groups opened by clicks down to an article,
//! shown, and the cursor resting on a row (frame `pda-encyclopedia`). The
//! tasks tab (pda-tasks.md) with synthetic tasks, one objective active and
//! one task with a time limit, in map mode (frame `pda-tasks`), then in
//! description mode with a synthetic article (frame `pda-tasks-text`).
//! The diary tab (pda-diary.md) on the game's articles and synthetic
//! news: the journal with its first group open and an article with a
//! picture shown, the cursor on a row (frame `pda-diary`), then the news
//! view (frame `pda-diary-news`).

use super::{Context, Outcome, Run, capture, ensure};
use crate::character_ratings::{Ratings, UNSET};
use crate::characters::Characters;
use crate::core::info_portions::KnownArticle;
use crate::core::input::{Event, Input, MouseButton};
use crate::data::{Assets, GameData};
use crate::draw::Ctx;
use crate::pda_window::contacts::{ContactWorld, ContactsFrame};
use crate::pda_window::map::{GLOBAL_BUTTON, MapPlayer};
use crate::pda_window::tasks::{ArticleContent, Mode, TasksSource};
use crate::pda_window::{CONTACTS_TAB, Frame, Keys, MAP_TAB, PdaWindow, TASKS_TAB};
use crate::present::Presenter;
use crate::scene::Scene;
use crate::script::story::{Icon, Objective, PlayerTasks, Task, TaskRef};
use crate::talk_window::{Character, Standing};
use volya_engine_formats::object::TraderLike;
use volya_engine_formats::ui::Resolution;

pub const CHECKS: &[(&str, Run)] = &[
    ("pda window draws", |c| Box::pin(draws(c))),
    ("pda map draws", |c| Box::pin(map_draws(c))),
    ("pda contacts draws", |c| Box::pin(contacts_draws(c))),
    ("pda encyclopedia draws", |c| {
        Box::pin(encyclopedia_draws(c))
    }),
    ("pda tasks draws", |c| Box::pin(tasks_draws(c))),
    ("pda diary draws", |c| Box::pin(diary_draws(c))),
];

const XGA: Resolution = Resolution::new(1024, 768);
/// The New Game's start, 01.05.2012 05:30 (sav.md 12).
const NEW_GAME: u64 = 63_471_533_400_000;

async fn draws(cx: &Context<'_>) -> Outcome {
    let tree = cx.tree;
    let data = GameData::read(tree, None, XGA).map_err(|e| format!("game data: {e}"))?;
    let mut assets = Assets::default();
    let fonts = assets
        .fonts(tree, &data, XGA.height)
        .map_err(|e| format!("fonts: {e}"))?;
    let mut window =
        PdaWindow::load(tree, &data, XGA, fonts).map_err(|e| format!("pda window: {e}"))?;
    let (textures, strings) = window.references();
    for id in &textures {
        ensure!(data.descriptions.get(id).is_some(), "texture id {id}");
    }
    for key in &strings {
        ensure!(data.strings.get(key) != key.as_str(), "string {key}");
    }
    window.set_new_content(2);
    window.switch_to(0);
    window.open([512.0, 384.0]);
    let r = window.layout().buttons[3].rect;
    let mut input = Input::new();
    input.handle(Event::PointerMoved {
        at: [r.x + r.width / 2.0, r.y + r.height / 2.0],
    });
    let keys = Keys::default();
    // The cursor enters and rests 3.6 s, a frame every 16 ms: the hint
    // shows after 500 ms and its animation, played once, has ended.
    for now in (16..=3616).step_by(16) {
        let out = window.update(Frame {
            data: &data,
            tree,
            info: None,
            keys: &keys,
            game_time: NEW_GAME,
            now,
            global_ms: now,
            input: &input,
            paused: false,
            alive: true,
            player: None,
            tasks: None,
        });
        ensure!(!out.closed, "closed");
        input.end_frame();
    }
    let s = window.state();
    ensure!(s.clock == "05:30 01/05/2012", "the clock: {}", s.clock);
    ensure!(s.tabs[3].look == "h", "the contacts tab under the cursor");
    let hint = s.hint.ok_or("the contacts tab's hint")?;
    ensure!(
        hint.text == data.strings.get("pda_btn_contacts_hint"),
        "the hint: {}",
        hint.text
    );
    ensure!(hint.alpha > 0, "the hint faded in: alpha {}", hint.alpha);
    let mut ctx = Ctx {
        tree,
        data: &data,
        assets: &mut assets,
        resolution: XGA,
        surface: crate::draw::Surface::screen(XGA),
        clock_ms: 1000,
    };
    let mut scene = Scene::new(XGA);
    window
        .draw(&mut ctx, &mut scene)
        .map_err(|e| format!("draw: {e}"))?;
    let mut r = cx.renderer();
    let mut presenter = Presenter::new();
    let list = presenter.draw_list(&mut r, tree, &scene, 1000);
    let errors = presenter.take_errors();
    ensure!(errors.is_empty(), "{errors:?}");
    let pixels = capture(&mut r, &list, XGA.width, XGA.height).await?;
    cx.dump("pda", XGA.width, XGA.height, &pixels);
    Ok(String::new())
}

/// The New Game's start (sav.md 10.2, world-coordinates.md 4) on `l01_escape`.
const START: [f32; 2] = [-246.7263, -134.43387];
const START_YAW: f32 = 1.3962544;

/// Runs `window` for `ms` from `*now`, a frame every 16 ms, the cursor at
/// `cursor`, clicking there first when `click`.
fn run(
    tree: &dyn crate::core::vfs::Vfs,
    window: &mut PdaWindow,
    data: &GameData,
    now: &mut u64,
    ms: u64,
    cursor: [f32; 2],
    click: bool,
) -> Result<(), super::Problem> {
    let mut input = Input::new();
    input.handle(Event::PointerMoved { at: cursor });
    let keys = Keys::default();
    let end = *now + ms;
    let mut frames = 0;
    while *now < end {
        *now += 16;
        frames += 1;
        if click && frames == 2 {
            for pressed in [true, false] {
                input.handle(Event::PointerButton {
                    at: None,
                    button: MouseButton::Left,
                    pressed,
                    time: *now as f64,
                });
            }
        }
        let out = window.update(Frame {
            data,
            tree,
            info: None,
            keys: &keys,
            game_time: NEW_GAME,
            now: *now,
            global_ms: *now,
            input: &input,
            paused: false,
            alive: true,
            player: Some(MapPlayer {
                level: "l01_escape",
                position: START,
                yaw: START_YAW,
            }),
            tasks: None,
        });
        ensure!(!out.closed, "closed");
        input.end_frame();
    }
    Ok(())
}

/// Draws `window` and keeps the frame as `name`.
async fn draw_frame(
    cx: &Context<'_>,
    window: &PdaWindow,
    data: &GameData,
    assets: &mut Assets,
    name: &str,
) -> Outcome {
    let mut ctx = Ctx {
        tree: cx.tree,
        data,
        assets,
        resolution: XGA,
        surface: crate::draw::Surface::screen(XGA),
        clock_ms: 1000,
    };
    let mut scene = Scene::new(XGA);
    window
        .draw(&mut ctx, &mut scene)
        .map_err(|e| format!("draw: {e}"))?;
    ensure!(
        scene.first("pda map global").is_some(),
        "{name}: the global picture drawn"
    );
    let mut r = cx.renderer();
    let mut presenter = Presenter::new();
    let list = presenter.draw_list(&mut r, cx.tree, &scene, 1000);
    let errors = presenter.take_errors();
    ensure!(errors.is_empty(), "{name}: {errors:?}");
    let pixels = capture(&mut r, &list, XGA.width, XGA.height).await?;
    cx.dump(name, XGA.width, XGA.height, &pixels);
    Ok(String::new())
}

async fn map_draws(cx: &Context<'_>) -> Outcome {
    let tree = cx.tree;
    let data = GameData::read(tree, None, XGA).map_err(|e| format!("game data: {e}"))?;
    let mut assets = Assets::default();
    let fonts = assets
        .fonts(tree, &data, XGA.height)
        .map_err(|e| format!("fonts: {e}"))?;
    let mut window =
        PdaWindow::load(tree, &data, XGA, fonts).map_err(|e| format!("pda window: {e}"))?;
    let map = window.map().ok_or("no map")?;
    let levels = map.maps().levels.len();
    ensure!(levels == 17, "17 level maps: {levels}");
    let (textures, strings) = map.layout().references();
    for id in &textures {
        ensure!(data.descriptions.get(id).is_some(), "texture id {id}");
    }
    for key in &strings {
        ensure!(data.strings.get(key) != key.as_str(), "string {key}");
    }
    let frame = map.layout().frame;
    let tool = map.layout().tools[GLOBAL_BUTTON].rect;
    let escape = map.maps().levels[map.maps().level("l01_escape").ok_or("no Escape")?].global;
    let centre = [frame.x + frame.width / 2.0, frame.y + frame.height / 2.0];
    window.switch_to(MAP_TAB);
    window.open(centre);
    // The flight and more, the cursor resting on the player's mark.
    let mut now = 0;
    run(tree, &mut window, &data, &mut now, 9000, centre, false)?;
    // A move over the mark names its level (pda-map.md 7.1).
    let nudged = [centre[0] + 1.0, centre[1]];
    run(tree, &mut window, &data, &mut now, 100, nudged, false)?;
    let s = window.state().map.ok_or("no map state")?;
    ensure!(!s.moving, "still moving: {s:?}");
    ensure!((s.scale - 6.0).abs() < 1e-3, "zoom {}", s.scale);
    ensure!(s.marks.len() == 2, "the player's marks: {:?}", s.marks);
    let hint = s.hint.ok_or("the mark's hint")?;
    ensure!(
        hint.text == data.strings.get("actor"),
        "the hint: {}",
        hint.text
    );
    ensure!(
        s.label.as_deref() == Some("l01_escape"),
        "label {:?}",
        s.label
    );
    draw_frame(cx, &window, &data, &mut assets, "pda-map").await?;
    // The global map button, then the cursor on Escape's picture.
    let at = [tool.x + tool.width / 2.0, tool.y + tool.height / 2.0];
    run(tree, &mut window, &data, &mut now, 2000, at, true)?;
    let s = window.state().map.ok_or("no map state")?;
    ensure!((s.scale - s.min_zoom).abs() < 1e-3, "zoomed out: {s:?}");
    let k = s.scale;
    let on = [
        frame.x + s.picture[0] + k * (escape[0] + escape[2]) / 2.0,
        frame.y + s.picture[1] + k * (escape[1] + escape[3]) / 2.0,
    ];
    run(tree, &mut window, &data, &mut now, 1000, on, false)?;
    let s = window.state().map.ok_or("no map state")?;
    let hint = s.hint.ok_or("the level's hint")?;
    ensure!(
        hint.text == data.strings.get("l01_escape"),
        "the hint: {}",
        hint.text
    );
    draw_frame(cx, &window, &data, &mut assets, "pda-map-global").await
}

/// Synthetic contacts: each id's character and standing.
struct Contacts(Vec<(Character, Standing)>);

impl ContactWorld for Contacts {
    fn character(&self, id: u16) -> std::io::Result<Character> {
        (self.0.iter().find(|(c, _)| c.id == id))
            .map(|(c, _)| c.clone())
            .ok_or_else(|| std::io::Error::other(format!("no contact {id}")))
    }

    fn standing(&self, id: u16) -> std::io::Result<Option<Standing>> {
        Ok((self.0.iter().find(|(c, _)| c.id == id)).map(|(_, s)| s.clone()))
    }
}

/// Rank, reputation, attitude and health of each synthetic contact: every
/// relation, a dead one (character-ratings.md 3.3) and the unset values.
const CONTACT_VALUES: [(i32, i32, i32, f32); 6] = [
    (330, 23, 0, 1.0),
    (700, 120, 600, 1.0),
    (100, -500, -900, 1.0),
    (950, 1500, 0, 0.0),
    (UNSET, UNSET, UNSET, 1.0),
    (450, 60, 100, 1.0),
];

/// The synthetic contacts, each with the next specific character that has
/// a picture, read with the game's tables.
fn contacts(tree: &dyn crate::core::vfs::Vfs, data: &GameData) -> Result<Contacts, String> {
    let ratings =
        Ratings::load(tree, &data.aliases, &data.system).map_err(|e| format!("ratings: {e}"))?;
    let mut characters = Characters::new(tree, data);
    let mut out = Vec::new();
    let mut index = 0;
    for (k, (rank, reputation, attitude, health)) in CONTACT_VALUES.into_iter().enumerate() {
        let sc = loop {
            let sc = (characters.specific_character_at(index))
                .map_err(|e| format!("specific character {index}: {e}"))?
                .clone();
            index += 1;
            if !sc.icon.is_empty() {
                break sc;
            }
        };
        let record = TraderLike {
            money: 0,
            specific_character: sc.id.as_str().into(),
            trader_flags: 0,
            character_profile: sc.id.as_str().into(),
            community: (k % ratings.communities.len()) as i32,
            rank,
            reputation,
            character_name: sc.name.as_str().into(),
        };
        let id = 100 + k as u16;
        let c = (ratings.character(id, &record, &sc.icon)).map_err(|e| e.to_string())?;
        out.push((c, ratings.standing(attitude, Some(health))));
    }
    Ok(Contacts(out))
}

async fn contacts_draws(cx: &Context<'_>) -> Outcome {
    let tree = cx.tree;
    let data = GameData::read(tree, None, XGA).map_err(|e| format!("game data: {e}"))?;
    let mut assets = Assets::default();
    let fonts = assets
        .fonts(tree, &data, XGA.height)
        .map_err(|e| format!("fonts: {e}"))?;
    let mut window =
        PdaWindow::load(tree, &data, XGA, fonts).map_err(|e| format!("pda window: {e}"))?;
    let tab = window.contacts().ok_or("no contacts tab")?;
    let (textures, strings) = tab.layout().references();
    for id in &textures {
        ensure!(data.descriptions.get(id).is_some(), "texture id {id}");
    }
    for key in &strings {
        ensure!(data.strings.get(key) != key.as_str(), "string {key}");
    }
    let world = contacts(tree, &data)?;
    let pda: Vec<Option<u16>> = world.0.iter().map(|(c, _)| Some(c.id)).collect();
    window.switch_to(CONTACTS_TAB);
    window.open([512.0, 384.0]);
    window.contacts_changed();
    let keys = Keys::default();
    let mut input = Input::new();
    for (frame, now) in (16..=1600).step_by(16).enumerate() {
        // The first row pressed once the list is filled.
        if frame == 2 {
            let s = window.state().contacts.ok_or("no contacts state")?;
            let [x, y, w, h] = s.rects[0];
            let at = [x + w / 4.0, y + h / 2.0];
            input.handle(Event::PointerMoved { at });
            input.handle(Event::PointerButton {
                at: Some(at),
                button: MouseButton::Left,
                pressed: true,
                time: now as f64,
            });
        }
        let out = window.update(Frame {
            data: &data,
            tree,
            info: None,
            keys: &keys,
            game_time: NEW_GAME,
            now,
            global_ms: now,
            input: &input,
            paused: false,
            alive: true,
            player: None,
            tasks: None,
        });
        ensure!(!out.closed, "closed");
        window
            .update_contacts(ContactsFrame {
                data: &data,
                now,
                frame: frame as u64 + 1,
                player: Some(0),
                pda: Some(&pda),
                world: &world,
            })
            .map_err(|e| format!("contacts: {e}"))?;
        input.end_frame();
    }
    let s = window.state().contacts.ok_or("no contacts state")?;
    ensure!(
        s.rows.len() == CONTACT_VALUES.len(),
        "rows: {}",
        s.rows.len()
    );
    ensure!(s.selected == Some(0), "selected: {:?}", s.selected);
    let row = &s.rows[0];
    ensure!(
        row.rank.as_deref() == Some(data.strings.get("experienced")),
        "rank: {:?}",
        row.rank
    );
    ensure!(
        row.relation.as_deref() == Some(data.strings.get("indifferent")),
        "relation: {:?}",
        row.relation
    );
    ensure!(s.rows[3].icon_color.is_some(), "the dead contact's picture");
    let mut ctx = Ctx {
        tree,
        data: &data,
        assets: &mut assets,
        resolution: XGA,
        surface: crate::draw::Surface::screen(XGA),
        clock_ms: 1000,
    };
    let mut scene = Scene::new(XGA);
    window
        .draw(&mut ctx, &mut scene)
        .map_err(|e| format!("draw: {e}"))?;
    ensure!(
        scene.first("pda contacts row 0 icon").is_some(),
        "the first row's picture drawn"
    );
    let mut r = cx.renderer();
    let mut presenter = Presenter::new();
    let list = presenter.draw_list(&mut r, tree, &scene, 1000);
    let errors = presenter.take_errors();
    ensure!(errors.is_empty(), "{errors:?}");
    let pixels = capture(&mut r, &list, XGA.width, XGA.height).await?;
    cx.dump("pda-contacts", XGA.width, XGA.height, &pixels);
    Ok(String::new())
}

/// How many of the data's encyclopedia articles the player knows.
const KNOWN: usize = 12;

/// Runs `window` ten frames from `*now` with the cursor at `at`, clicking
/// there on the second when `click`.
#[allow(clippy::too_many_arguments)]
fn encyclopedia_frames(
    tree: &dyn crate::core::vfs::Vfs,
    data: &GameData,
    info: &std::cell::RefCell<crate::core::info_portions::InfoPortions>,
    window: &mut PdaWindow,
    now: &mut u64,
    at: [f32; 2],
    click: bool,
) -> Outcome {
    let mut input = Input::new();
    input.handle(Event::PointerMoved { at });
    let keys = Keys::default();
    for frame in 0..10 {
        *now += 16;
        if click && frame == 1 {
            for pressed in [true, false] {
                input.handle(Event::PointerButton {
                    at: None,
                    button: MouseButton::Left,
                    pressed,
                    time: *now as f64,
                });
            }
        }
        let out = window.update(Frame {
            data,
            tree,
            info: Some(info),
            keys: &keys,
            game_time: NEW_GAME,
            now: *now,
            global_ms: *now,
            input: &input,
            paused: false,
            alive: true,
            player: None,
            tasks: None,
        });
        ensure!(!out.closed, "closed");
        if let Some(e) = window.take_error() {
            return Err(format!("the tab: {e}").into());
        }
        input.end_frame();
    }
    Ok(String::new())
}

fn encyclopedia_state(
    w: &PdaWindow,
) -> Result<crate::pda_window::encyclopedia::EncyclopediaState, super::Problem> {
    Ok(w.state().encyclopedia.ok_or("no encyclopedia state")?)
}

async fn encyclopedia_draws(cx: &Context<'_>) -> Outcome {
    use crate::core::info_portions::InfoPortions;
    use crate::pda_window::encyclopedia;
    let tree = cx.tree;
    let data = GameData::read(tree, None, XGA).map_err(|e| format!("game data: {e}"))?;
    let mut assets = Assets::default();
    let fonts = assets
        .fonts(tree, &data, XGA.height)
        .map_err(|e| format!("fonts: {e}"))?;
    let mut window =
        PdaWindow::load(tree, &data, XGA, fonts).map_err(|e| format!("pda window: {e}"))?;
    let tab = window.encyclopedia().ok_or("no encyclopedia tab")?;
    let (textures, strings) = tab.layout().references();
    for id in &textures {
        ensure!(data.descriptions.get(id).is_some(), "texture id {id}");
    }
    for key in &strings {
        ensure!(data.strings.get(key) != key.as_str(), "string {key}");
    }
    let declarations = data
        .info_portions(tree)
        .map_err(|e| format!("declarations: {e}"))?;
    // The first declared articles of type 0, all unread.
    let ids: Vec<String> = (declarations.articles.ids().iter())
        .filter(|id| {
            (declarations.article(id)).is_some_and(|a| {
                (a.article_type.as_deref()).is_none_or(|t| t.eq_ignore_ascii_case("encyclopedia"))
            })
        })
        .take(KNOWN)
        .cloned()
        .collect();
    ensure!(ids.len() == KNOWN, "{} encyclopedia articles", ids.len());
    let mut held = InfoPortions::new(declarations.clone(), 0);
    for id in &ids {
        held.learn_article(id, NEW_GAME)
            .map_err(|e| format!("article {id}: {e}"))?;
    }
    let info = std::cell::RefCell::new(held);
    window.switch_to(encyclopedia::TAB);
    window.open([512.0, 384.0]);
    let mut now = 0;
    let (d, i) = (&data, &info);
    encyclopedia_frames(tree, d, i, &mut window, &mut now, [512.0, 384.0], false)?;
    let s = encyclopedia_state(&window)?;
    ensure!(s.articles == ids, "the tab's articles: {:?}", s.articles);
    // 3.2, 3.3: the top-level rows are closed groups, one per first level.
    let text = |k: &str| data.strings.get(k).to_owned();
    let mut firsts: Vec<String> = Vec::new();
    for id in &ids {
        let a = declarations.article(id).ok_or("no article")?;
        let first = format!("+{}", text(a.group.split('/').next().unwrap_or("")));
        if !firsts.contains(&first) {
            firsts.push(first);
        }
    }
    let rows: Vec<&str> = s.rows.iter().map(|r| r.caption.as_str()).collect();
    ensure!(rows == firsts, "the index: {rows:?}, wanted {firsts:?}");
    // Groups opened from the top until an article row, which is clicked.
    let mut row = 0;
    loop {
        let s = encyclopedia_state(&window)?;
        let r = s.rows.get(row).ok_or("no article row")?;
        let leaf = !r.group;
        let at = [r.rect[0] + r.rect[2] / 2.0, r.rect[1] + r.rect[3] / 2.0];
        encyclopedia_frames(tree, d, i, &mut window, &mut now, at, true)?;
        if leaf {
            break;
        }
        row += 1;
    }
    let s = encyclopedia_state(&window)?;
    let item = s.item.as_ref().ok_or("no article shown")?;
    let a = declarations.article(&item.article).ok_or("no article")?;
    let title = format!("# /{}/{}", text(&a.group), text(&a.name));
    ensure!(s.title == title, "the title: {}, wanted {title}", s.title);
    ensure!(s.header == text(&a.name), "the header: {}", s.header);
    let k = ids
        .iter()
        .position(|id| *id == item.article)
        .ok_or("unknown")?;
    ensure!(info.borrow().articles()[k].read, "the article marked read");
    let (green, white) = ([0, 255, 0, 255], [255, 255, 255, 255]);
    ensure!(
        s.rows[row].color == white,
        "the read row: {:?}",
        s.rows[row]
    );
    ensure!(
        s.rows[0].color == green || s.rows[0].read,
        "the top row: {:?}",
        s.rows[0]
    );
    // The cursor resting on the top row: its highlight.
    let r = s.rows[0].rect;
    let at = [r[0] + r[2] / 2.0, r[1] + r[3] / 2.0];
    encyclopedia_frames(tree, d, i, &mut window, &mut now, at, false)?;
    ensure!(
        encyclopedia_state(&window)?.rows[0].highlighted,
        "the highlight"
    );
    draw_tab(
        cx,
        &window,
        &data,
        &mut assets,
        "pda-encyclopedia",
        &[
            "pda encyclopedia row",
            "pda encyclopedia text",
            "pda encyclopedia highlight",
            "pda encyclopedia anim",
        ],
    )
    .await
}

/// A synthetic task `id` with objectives of `states` (0 the task's), the
/// default icon's first cell, received at the New Game's start.
fn task(id: &str, title: &str, states: &[i32]) -> TaskRef {
    use std::cell::RefCell;
    use std::rc::Rc;
    let objectives = (states.iter().enumerate())
        .map(|(n, &state)| {
            let mut o = Objective::new(None, n as i32);
            o.state = state;
            o.description = Some(format!("{title}, objective {n}").into_bytes());
            if n == 0 {
                o.icon = Icon {
                    texture: b"ui\\ui_icons_task".to_vec(),
                    rect: [0.0, 0.0, 50.0, 50.0],
                };
            }
            Rc::new(RefCell::new(o))
        })
        .collect();
    Rc::new(RefCell::new(Task {
        id: Some(id.as_bytes().to_vec()),
        title: Some(title.as_bytes().to_vec()),
        objectives,
        received: NEW_GAME,
        time_limit: NEW_GAME,
        ..Task::default()
    }))
}

/// Runs `window` a frame every 16 ms for `ms` from `*now` with the tasks
/// of `source`, the cursor at `cursor`, clicking there first when `click`.
#[allow(clippy::too_many_arguments)]
fn run_tasks(
    tree: &dyn crate::core::vfs::Vfs,
    window: &mut PdaWindow,
    data: &GameData,
    source: &TasksSource,
    now: &mut u64,
    ms: u64,
    cursor: [f32; 2],
    click: bool,
) -> Result<(), super::Problem> {
    let mut input = Input::new();
    input.handle(Event::PointerMoved { at: cursor });
    let keys = Keys::default();
    let end = *now + ms;
    let mut frames = 0;
    while *now < end {
        *now += 16;
        frames += 1;
        if click && frames == 2 {
            for pressed in [true, false] {
                input.handle(Event::PointerButton {
                    at: None,
                    button: MouseButton::Left,
                    pressed,
                    time: *now as f64,
                });
            }
        }
        let out = window.update(Frame {
            data,
            tree,
            info: None,
            keys: &keys,
            game_time: NEW_GAME + 3_600_000,
            now: *now,
            global_ms: *now,
            input: &input,
            paused: false,
            alive: true,
            player: Some(MapPlayer {
                level: "l01_escape",
                position: START,
                yaw: START_YAW,
            }),
            tasks: Some(source),
        });
        window.settle_tasks(data, Some(source));
        ensure!(!out.closed, "closed");
        input.end_frame();
    }
    Ok(())
}

/// Draws `window` and keeps the frame as `name`, `layers` among its
/// sprites.
async fn draw_tab(
    cx: &Context<'_>,
    window: &PdaWindow,
    data: &GameData,
    assets: &mut Assets,
    name: &str,
    layers: &[&str],
) -> Outcome {
    let mut ctx = Ctx {
        tree: cx.tree,
        data,
        assets,
        resolution: XGA,
        surface: crate::draw::Surface::screen(XGA),
        clock_ms: 1000,
    };
    let mut scene = Scene::new(XGA);
    window
        .draw(&mut ctx, &mut scene)
        .map_err(|e| format!("draw: {e}"))?;
    for layer in layers {
        ensure!(scene.first(layer).is_some(), "{name}: {layer} drawn");
    }
    let mut r = cx.renderer();
    let mut presenter = Presenter::new();
    let list = presenter.draw_list(&mut r, cx.tree, &scene, 1000);
    let errors = presenter.take_errors();
    ensure!(errors.is_empty(), "{name}: {errors:?}");
    let pixels = capture(&mut r, &list, XGA.width, XGA.height).await?;
    cx.dump(name, XGA.width, XGA.height, &pixels);
    Ok(String::new())
}

async fn tasks_draws(cx: &Context<'_>) -> Outcome {
    use crate::script::story::{COMPLETED, FAIL, IN_PROGRESS};
    let tree = cx.tree;
    let data = GameData::read(tree, None, XGA).map_err(|e| format!("game data: {e}"))?;
    let mut assets = Assets::default();
    let fonts = assets
        .fonts(tree, &data, XGA.height)
        .map_err(|e| format!("fonts: {e}"))?;
    let mut window =
        PdaWindow::load(tree, &data, XGA, fonts).map_err(|e| format!("pda window: {e}"))?;
    let tab = window.tasks().ok_or("no tasks tab")?;
    let (textures, strings) = tab.references();
    for id in &textures {
        ensure!(data.descriptions.get(id).is_some(), "texture id {id}");
    }
    for key in &strings {
        ensure!(data.strings.get(key) != key.as_str(), "string {key}");
    }
    let first = task(
        "first",
        "Find the stash",
        &[IN_PROGRESS, COMPLETED, IN_PROGRESS, FAIL],
    );
    let limited = task("second", "Meet the trader", &[IN_PROGRESS, IN_PROGRESS]);
    limited.borrow_mut().time_limit = NEW_GAME + 24 * 3_600_000;
    let tasks = PlayerTasks {
        list: vec![first.clone(), limited],
        active: Some((first.clone(), 2)),
        changed: false,
    };
    let articles = [KnownArticle {
        received: NEW_GAME,
        id: "note".into(),
        read: false,
        article_type: Some("task".into()),
    }];
    let article = |id: &str| {
        (id == "note").then(|| ArticleContent {
            group: b"first".to_vec(),
            text: b"st_pda_task_detail_information".to_vec(),
            picture: None,
        })
    };
    let source = TasksSource {
        tasks: Some(&tasks),
        spot: &|_| None,
        articles: &articles,
        article: &article,
    };
    window.switch_to(TASKS_TAB);
    window.open([512.0, 384.0]);
    let mut now = 0;
    // The map pane's first showing flies to the player.
    run_tasks(
        tree,
        &mut window,
        &data,
        &source,
        &mut now,
        9000,
        [512.0, 384.0],
        false,
    )?;
    let s = window.state().tasks.ok_or("no tasks state")?;
    ensure!(s.items.len() == 6, "six items: {:?}", s.items.len());
    ensure!(s.items[2].active, "the active objective");
    let remaining = s.items[4].remaining.clone().unwrap_or_default();
    ensure!(
        remaining.ends_with("дн."),
        "the remaining time: {remaining}"
    );
    draw_tab(
        cx,
        &window,
        &data,
        &mut assets,
        "pda-tasks",
        &["pda tasks item 0 caption"],
    )
    .await?;
    // The first task's switch: the description view with its article.
    let r = s.items[0].rect;
    let w = &window
        .tasks()
        .ok_or("no tasks tab")?
        .layout()
        .task_item
        .switch
        .desc
        .window;
    let at = [r[0] + w.x + w.width / 2.0, r[1] + w.y + w.height / 2.0];
    run_tasks(tree, &mut window, &data, &source, &mut now, 200, at, true)?;
    let s = window.state().tasks.ok_or("no tasks state")?;
    ensure!(s.mode == Mode::Description, "description mode");
    ensure!(s.articles.len() == 1, "the article: {:?}", s.articles);
    let layer = "pda tasks article 0 text";
    draw_tab(cx, &window, &data, &mut assets, "pda-tasks-text", &[layer]).await
}

/// One frame of `window` with the cursor at `at`, the left button clicked
/// there when `click`; then 300 ms pass (past a double click).
fn diary_frame(
    tree: &dyn crate::core::vfs::Vfs,
    window: &mut PdaWindow,
    data: &GameData,
    now: &mut u64,
    at: [f32; 2],
    click: bool,
) -> Result<(), super::Problem> {
    let mut input = Input::new();
    input.handle(Event::PointerMoved { at });
    if click {
        for pressed in [true, false] {
            input.handle(Event::PointerButton {
                at: Some(at),
                button: MouseButton::Left,
                pressed,
                time: *now as f64,
            });
        }
    }
    let keys = Keys::default();
    *now += 16;
    let out = window.update(Frame {
        data,
        tree,
        info: None,
        keys: &keys,
        game_time: NEW_GAME,
        now: *now,
        global_ms: *now,
        input: &input,
        paused: false,
        alive: true,
        player: None,
        tasks: None,
    });
    ensure!(!out.closed, "closed");
    *now += 300;
    Ok(())
}

async fn diary_draws(cx: &Context<'_>) -> Outcome {
    use crate::core::info_portions::InfoPortions;
    use crate::core::news::{News, NewsItem};
    use crate::pda_window::diary::{ArticleType, DIARY_TAB, ICON_TEXTURE, Sources, View};
    use std::cell::RefCell;
    use std::rc::Rc;

    let tree = cx.tree;
    let data = GameData::read(tree, None, XGA).map_err(|e| format!("game data: {e}"))?;
    let mut assets = Assets::default();
    let fonts = assets
        .fonts(tree, &data, XGA.height)
        .map_err(|e| format!("fonts: {e}"))?;
    let mut window =
        PdaWindow::load(tree, &data, XGA, fonts).map_err(|e| format!("pda window: {e}"))?;
    let declarations = data
        .info_portions(tree)
        .map_err(|e| format!("declarations: {e}"))?;
    // The game's journal articles (pda-diary.md 4.1, D7: 48), one with a
    // picture in a group of one level received first.
    let journal: Vec<String> = (declarations.articles.ids().iter())
        .filter(|id| {
            declarations.article(id).is_some_and(|a| {
                ArticleType::of(a.article_type.as_deref()) == Some(ArticleType::Journal)
            })
        })
        .cloned()
        .collect();
    ensure!(
        journal.len() == 48,
        "48 journal articles: {}",
        journal.len()
    );
    let pictured = (journal.iter())
        .find(|id| {
            (declarations.article(id)).is_some_and(|a| {
                let named =
                    (a.texture.as_ref()).is_some_and(|t| t.value().is_some_and(|v| !v.is_empty()));
                named && !a.group.contains('/')
            })
        })
        .ok_or("a journal article with a picture")?
        .clone();
    let mut portions = InfoPortions::new(declarations, 0);
    for (i, id) in std::iter::once(&pictured).chain(&journal).enumerate() {
        portions
            .learn_article(id, NEW_GAME + i as u64)
            .map_err(|e| format!("{id}: {e}"))?;
    }
    // Synthetic news: two items and a talk record (game-news.md 1).
    let mut news = News::new();
    let icon = ICON_TEXTURE.as_bytes().to_vec();
    let texts = [
        "Stalker: the first news",
        "Stalker: a longer second news item, wrapped over more than one line of the view",
    ];
    for (i, text) in texts.iter().enumerate() {
        let item = NewsItem::news(
            text.as_bytes().to_vec(),
            icon.clone(),
            [0.0, 0.0, 50.0, 50.0],
            0,
        );
        news.add(item, NEW_GAME + i as u64 * 60_000);
    }
    news.add_talk_record(
        b"Stalker >> Hello".to_vec(),
        icon,
        [50.0, 0.0, 50.0, 50.0],
        NEW_GAME,
    );
    window.attach_diary(
        Sources {
            news: Rc::new(RefCell::new(news)),
            portions: Some(Rc::new(RefCell::new(portions))),
        },
        &data.system,
    );
    window.news_added();
    window.switch_to(DIARY_TAB);
    window.open([512.0, 384.0]);
    let list = window.diary().ok_or("no diary")?.layout().list.rect;
    let row = |i: usize| [list.x + 40.0, list.y + 20.0 * i as f32 + 10.0];
    let mut now = 16;
    // The first group opened, its first leaf: the article with a picture;
    // then the cursor resting on the next row.
    diary_frame(tree, &mut window, &data, &mut now, row(0), true)?;
    diary_frame(tree, &mut window, &data, &mut now, row(1), true)?;
    diary_frame(tree, &mut window, &data, &mut now, row(2), false)?;
    let s = window.state().diary.ok_or("no diary state")?;
    ensure!(s.view == Some(View::Journal), "the journal view");
    let article = (s.article.clone())
        .ok_or_else(|| format!("no article shown: rows {:?}, list {list:?}", s.rows))?;
    ensure!(article.image.is_some(), "the article's picture");
    ensure!(s.rows[1].read && !s.rows[0].read, "rows {:?}", s.rows);
    draw_tab(
        cx,
        &window,
        &data,
        &mut assets,
        "pda-diary",
        &[
            "pda diary left frame",
            "pda diary anim",
            "pda diary row 0",
            "pda diary highlight",
            "pda diary article 0 image",
            "pda diary article 0 text",
            "pda diary mark 0",
        ],
    )
    .await?;
    let b = window.diary().ok_or("no diary")?.layout().filter[1].rect;
    let at = [b.x + b.width / 2.0, b.y + b.height / 2.0];
    diary_frame(tree, &mut window, &data, &mut now, at, true)?;
    let s = window.state().diary.ok_or("no diary state")?;
    ensure!(
        s.view == Some(View::News) && s.news.len() == 3,
        "the news view: {:?}",
        s.news
    );
    ensure!(
        s.news[1].date.as_deref() == Some("01/05/2012 05:31"),
        "the date {:?}",
        s.news[1].date
    );
    draw_tab(
        cx,
        &window,
        &data,
        &mut assets,
        "pda-diary-news",
        &[
            "pda diary news 0 image",
            "pda diary news 1 text",
            "pda diary news 1 date",
        ],
    )
    .await
}
