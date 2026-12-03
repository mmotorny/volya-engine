// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The contacts tab on layouts with the spec's values (pda-contacts.md
//! 2.1, 2.2) and synthetic characters: the layout, the reload mark and the
//! reload, the rows' panels, the list's scrolling, selecting a row, the
//! details pane and the animated picture; the mouse's and the gamepad's
//! paths (touch reaches the window as the mouse, through the touch
//! controls' stick and Click).

use std::collections::HashMap;

use super::contacts::*;
use super::map_tests::SCROLL;
use super::tests::Run;
use super::*;
use crate::core::input::{Event, GamepadAxis, GamepadButton, MouseButton};
use crate::fixture;
use crate::talk_window::{Character, Standing, TINT};
use volya_engine_formats::ui::ColorDefs;
use volya_engine_formats::xml;

/// `pda_contacts_new.xml` with the values of 2.1.
pub(crate) const CONTACTS: &str = r#"<window>
<main_wnd x="110" y="90" width="761" height="475"/>
<left_frame_window x="0" y="0" width="448" height="475"><texture>ui_pda_frame_sub</texture></left_frame_window>
<left_frame_line x="8" y="17" width="434" height="27"><texture>ui_string_02</texture>
<title x="10" y="1" width="435" height="18"><text font="letterica25" r="255" g="255" b="250">Contacts</text></title></left_frame_line>
<right_frame_window x="463" y="0" width="298" height="475"><texture>ui_pda_frame_sub</texture></right_frame_window>
<right_frame_line x="8" y="17" width="284" height="21"><texture>ui_string_03</texture></right_frame_line>
<list x="20" y="53" width="422" height="416" always_show_scroll="1" can_select="1" scroll_profile="pda"/>
<detail_list x="20" y="48" width="272" height="421" always_show_scroll="1" left_ident="5" scroll_profile="pda"/>
<a_static x="395" y="-3" width="32" height="32" frames="16" duration="1000" columns="8" frame_width="32" frame_height="32" cyclic="1" autoplay="1"><texture>ui\ui_pda_anims_03</texture></a_static>
<left_auto_static x="8" y="53" width="4" height="400"><texture>ui\ui_pda_vertical_line_r_l</texture></left_auto_static>
<left_auto_static x="416" y="53" width="4" height="400"><texture>ui\ui_pda_vertical_line_r_r</texture></left_auto_static>
<left_auto_static x="14" y="53" width="405" height="2" stretch="1"><texture>ui\ui_pda_horizontal_line</texture></left_auto_static>
<right_auto_static x="8" y="52" width="4" height="420"><texture>ui\ui_pda_vertical_line_r_l</texture></right_auto_static>
<right_auto_static x="269" y="52" width="4" height="420"><texture>ui\ui_pda_vertical_line_r_r</texture></right_auto_static>
<right_auto_static x="8" y="48" width="262" height="2" stretch="1"><texture>ui\ui_pda_horizontal_line</texture></right_auto_static>
</window>"#;

/// `pda_character.xml` with the values of 2.2.
pub(crate) const CHARACTER: &str = r#"<window>
<name_static x="0" y="0" width="260" height="18"><text x="16" y="0" font="letterica18" r="225" g="225" b="250"/></name_static>
<icon_static x="295" y="5" width="98" height="64"/>
<community_caption x="0" y="20" width="240" height="15"><text font="letterica16" r="128" g="128" b="128">ui_st_community</text></community_caption>
<community_static x="85" y="20" width="240" height="15"><text font="letterica16" r="150" g="150" b="180"/></community_static>
<reputation_caption x="0" y="34" width="240" height="15"><text font="letterica16" r="128" g="128" b="128">ui_st_reputation</text></reputation_caption>
<reputation_static x="85" y="34" width="240" height="15"><text font="letterica16" r="150" g="150" b="180"/></reputation_static>
<relation_caption x="0" y="48" width="240" height="15"><text font="letterica16" r="128" g="128" b="128">ui_st_relation</text></relation_caption>
<relation_static x="85" y="48" width="240" height="15"><text font="letterica16" r="150" g="150" b="180"/></relation_static>
<rank_caption x="0" y="62" width="240" height="15"><text font="letterica16" r="128" g="128" b="128">ui_st_rank</text></rank_caption>
<rank_static x="85" y="62" width="240" height="16"><text font="letterica16" r="150" g="150" b="180"/></rank_static>
<pda_char_auto_statics>
<auto_static x="5" y="5" width="10" height="10"><texture>ui\ui_pda_contacts_online</texture></auto_static>
<auto_static x="0" y="85" width="395" height="3" stretch="1"><texture>ui\ui_pda_horizontal_line</texture></auto_static>
</pda_char_auto_statics>
</window>"#;

/// The PDA background's rectangle (pda-window.md 2.1).
const BACKGROUND: Rect = Rect::new(3.0, 20.0, 891.0, 643.0);
const PLAYER: u16 = 0;

fn layout() -> ContactsLayout {
    let doc = |s: &str| xml::parse(s.as_bytes()).unwrap();
    ContactsLayout::read(
        &doc(CONTACTS),
        &doc(CHARACTER),
        &doc(SCROLL),
        &ColorDefs::default(),
        BACKGROUND,
    )
    .unwrap()
}

/// Synthetic characters: each id's character and standing.
#[derive(Default)]
struct World {
    characters: HashMap<u16, (Character, Standing)>,
    /// The character whose look-up fails.
    failing: Option<u16>,
}

impl World {
    fn with(ids: &[u16]) -> Self {
        let mut w = Self::default();
        for &id in ids {
            w.add(id, 1, Some(1.0));
        }
        w
    }

    fn add(&mut self, id: u16, relation: i32, health: Option<f32>) {
        let c = Character {
            id,
            name: format!("name {id}"),
            rank: format!("rank {id}"),
            community: format!("community {id}"),
            reputation: format!("reputation {id}"),
            icon: None,
        };
        let s = Standing {
            relation,
            relation_name: format!("relation {relation}"),
            health,
        };
        self.characters.insert(id, (c, s));
    }
}

impl ContactWorld for World {
    fn character(&self, id: u16) -> io::Result<Character> {
        (self.characters.get(&id))
            .map(|(c, _)| c.clone())
            .ok_or_else(|| io::Error::other("no object"))
    }

    fn standing(&self, id: u16) -> io::Result<Option<Standing>> {
        if self.failing == Some(id) {
            return Err(io::Error::other("a fatal error"));
        }
        Ok(self.characters.get(&id).map(|(_, s)| s.clone()))
    }
}

/// The window with the tab, open on it.
struct Tab {
    run: Run,
    frame: u64,
}

impl Tab {
    fn new() -> Self {
        let mut run = Run::new();
        run.window = super::tests::window().with_contacts(ContactsWindow::new(layout()));
        run.window.switch_to(CONTACTS_TAB);
        run.window.open([0.0, 0.0]);
        Self { run, frame: 1 }
    }

    /// One frame: the window's update, then the tab's with the player's
    /// PDA `pda`.
    fn step(&mut self, world: &World, pda: Option<&[Option<u16>]>) -> io::Result<()> {
        self.run.frame(0);
        self.frame += 1;
        let data = fixture::data(&self.run.tree);
        self.run.window.update_contacts(ContactsFrame {
            data: &data,
            now: self.run.now,
            frame: self.frame,
            player: Some(PLAYER),
            pda,
            world,
        })
    }

    fn state(&self) -> ContactsState {
        self.run.window.state().contacts.unwrap()
    }

    fn names(&self) -> Vec<String> {
        (self.state().rows.iter())
            .map(|r| r.name.clone().unwrap_or_default())
            .collect()
    }

    fn press(&mut self, at: [f32; 2], button: MouseButton, time: f64) {
        self.run.input.handle(Event::PointerMoved { at });
        for pressed in [true, false] {
            self.run.input.handle(Event::PointerButton {
                at: Some(at),
                button,
                pressed,
                time,
            });
        }
    }

    fn wheel(&mut self, at: [f32; 2], up: bool) {
        self.run.input.handle(Event::PointerMoved { at });
        self.run.input.handle(Event::Wheel {
            steps: if up { -1 } else { 1 },
        });
    }

    /// A tab reloaded with rows for `ids`.
    fn listing(ids: &[u16]) -> (Self, World) {
        let mut t = Self::new();
        let world = World::with(ids);
        let pda: Vec<Option<u16>> = ids.iter().map(|&i| Some(i)).collect();
        t.run.window.contacts_changed();
        t.step(&world, Some(&pda)).unwrap();
        (t, world)
    }
}

/// The middle of row `i` as shown.
fn row_centre(s: &ContactsState, i: usize) -> [f32; 2] {
    let [x, y, w, h] = s.rects[i];
    [x + w / 2.0, y + h / 2.0]
}

/// 2.1: each element at the tab's (113, 110) plus its parents' offsets;
/// 2.2: the row's elements relative to the row.
#[test]
fn the_elements_are_placed_as_2_1_states() {
    let l = layout();
    assert_eq!(l.tab, Rect::new(113.0, 110.0, 761.0, 475.0));
    assert_eq!(l.left_frame.rect, Rect::new(113.0, 110.0, 448.0, 475.0));
    assert_eq!((l.left_line.rect.x, l.left_line.rect.y), (121.0, 127.0));
    let title = l.left_line.title.as_ref().unwrap();
    assert_eq!((title.rect.x, title.rect.y), (131.0, 128.0));
    assert_eq!(l.right_frame.rect, Rect::new(576.0, 110.0, 298.0, 475.0));
    assert_eq!((l.right_line.rect.x, l.right_line.rect.y), (584.0, 127.0));
    assert_eq!(l.list.rect, Rect::new(133.0, 163.0, 422.0, 416.0));
    assert_eq!(l.details.rect, Rect::new(596.0, 158.0, 272.0, 421.0));
    assert_eq!((l.anim.rect.x, l.anim.rect.y), (516.0, 124.0));
    assert_eq!(l.left_statics.len(), 3);
    assert_eq!(l.right_statics.len(), 3);
    assert_eq!(l.left_statics[1].rect, Rect::new(529.0, 163.0, 4.0, 400.0));
    assert_eq!(l.row.panel.rect, Rect::new(0.0, 0.0, 422.0, 85.0));
    let icon = l.row.panel.icon.as_ref().unwrap();
    assert_eq!(icon.rect, Rect::new(295.0, 5.0, 98.0, 64.0));
    assert_eq!(l.row.statics.len(), 2, "the online mark and the separator");
    assert!(l.row.mask.is_none());
    let (_, strings) = l.references();
    assert!(strings.contains(&"Contacts".to_owned()));
    assert!(strings.contains(&"ui_st_rank".to_owned()));
}

/// 3, 4.1, 4.2: built empty with the mark clear; nothing is listed until
/// the mark is set, then one row per entry with a slot-7 item, in order,
/// each filled with its PDA's original owner, the mark cleared.
#[test]
fn a_set_mark_reloads_the_list_from_the_living_contacts() {
    let mut t = Tab::new();
    let world = World::with(&[4, 7, 9]);
    let pda = [Some(7), None, Some(4), Some(9)];
    t.step(&world, Some(&pda)).unwrap();
    assert!(t.state().rows.is_empty(), "the mark is clear");
    t.run.window.contacts_changed();
    assert!(t.state().reload);
    t.step(&world, Some(&pda)).unwrap();
    let s = t.state();
    assert!(!s.reload);
    assert_eq!(t.names(), ["name 7", "name 4", "name 9"]);
    let r = &s.rows[0];
    assert_eq!(r.character, Some(7));
    assert_eq!(r.rank.as_deref(), Some("rank 7"));
    assert_eq!(r.community.as_deref(), Some("community 7"));
    assert_eq!(r.reputation.as_deref(), Some("reputation 7"));
    // 4.4: the relation from the panel's first update, the same frame.
    assert_eq!(r.relation.as_deref(), Some("relation 1"));
    // With the mark clear the list keeps its rows, whatever the PDA lists.
    t.step(&world, Some(&[Some(9)])).unwrap();
    assert_eq!(t.names(), ["name 7", "name 4", "name 9"]);
    // 5: rows top to bottom, 85 apart, at the list's left.
    let s = t.state();
    assert_eq!(s.rects[0], [133.0, 163.0, 422.0, 85.0]);
    assert_eq!(s.rects[2], [133.0, 333.0, 422.0, 85.0]);
}

/// 4.2 step 2: without the player's PDA a set mark empties the list at
/// every update and stays set; the elements are not updated.
#[test]
fn without_the_players_pda_the_list_empties_and_the_mark_stays() {
    let (mut t, world) = Tab::listing(&[1, 2]);
    for _ in 0..10 {
        t.step(&world, Some(&[Some(1)])).unwrap();
    }
    let frame = t.state().anim_frame;
    assert!(frame > 0, "the picture runs: {frame}");
    t.run.window.contacts_changed();
    for _ in 0..10 {
        t.step(&world, None).unwrap();
        let s = t.state();
        assert!(s.rows.is_empty());
        assert!(s.reload, "the mark stays");
        assert_eq!(s.anim_frame, frame, "the picture does not advance");
    }
    t.step(&world, Some(&[Some(2)])).unwrap();
    assert_eq!(t.names(), ["name 2"]);
    assert!(!t.state().reload);
}

/// 4.3: a PDA whose original owner is no object with an inventory is an
/// error (believed an access fault).
#[test]
fn an_owner_without_an_object_is_an_error() {
    let mut t = Tab::new();
    t.run.window.contacts_changed();
    assert!(
        t.step(&World::with(&[1]), Some(&[Some(1), Some(2)]))
            .is_err()
    );
}

/// 4.5: the list changes only while the tab is shown; a mark set
/// meanwhile reloads at its next update while shown.
#[test]
fn the_list_changes_only_while_the_tab_shows() {
    let (mut t, _) = Tab::listing(&[1]);
    let world = World::with(&[1, 2]);
    t.run.window.switch_to(0);
    t.run.window.contacts_changed();
    t.step(&world, Some(&[Some(1), Some(2)])).unwrap();
    assert_eq!(t.names(), ["name 1"]);
    t.run.window.close();
    t.run.window.switch_to(CONTACTS_TAB);
    t.step(&world, Some(&[Some(1), Some(2)])).unwrap();
    assert_eq!(t.names(), ["name 1"], "closed");
    t.run.window.open([0.0, 0.0]);
    // While paused the tab is not updated (as the map tab).
    t.run.paused = true;
    t.step(&world, Some(&[Some(1), Some(2)])).unwrap();
    assert_eq!(t.names(), ["name 1"], "paused");
    t.run.paused = false;
    t.step(&world, Some(&[Some(1), Some(2)])).unwrap();
    assert_eq!(t.names(), ["name 1", "name 2"]);
}

/// character-ratings.md 3.3: the relation refreshed every 100th frame, the
/// picture tinted for a dead character, the relation hidden for the
/// player; a character gone leaves its row's texts.
#[test]
fn the_rows_panels_follow_their_characters() {
    let (mut t, mut world) = Tab::listing(&[1, PLAYER, 3]);
    let s = t.state();
    assert!(!s.rows[1].relation_shown, "the player's own relation");
    world.add(1, 2, Some(0.0));
    world.characters.remove(&3);
    while !(t.frame + 1).is_multiple_of(100) {
        t.step(&world, None).unwrap();
        assert_eq!(t.state().rows[0].relation.as_deref(), Some("relation 1"));
    }
    t.step(&world, None).unwrap();
    let s = t.state();
    assert_eq!(s.rows[0].relation.as_deref(), Some("relation 2"));
    assert_eq!(s.rows[0].relation_color, Some([255, 0, 0, 255]));
    assert_eq!(s.rows[0].icon_color, Some([TINT.r, TINT.g, TINT.b, TINT.a]));
    assert_eq!(s.rows[2].character, None, "gone");
    assert_eq!(s.rows[2].name.as_deref(), Some("name 3"), "its texts stay");
    // A record that is not a creature: never tinted.
    let (mut t, mut world) = Tab::listing(&[1]);
    world.add(1, 1, None);
    while !t.frame.is_multiple_of(100) {
        t.step(&world, None).unwrap();
    }
    assert_eq!(t.state().rows[0].icon_color, None);
    // A look-up's error is the update's.
    world.failing = Some(1);
    while !(t.frame + 1).is_multiple_of(100) {
        t.step(&world, None).unwrap();
    }
    assert!(t.step(&world, None).is_err());
}

/// 6: a left press on a row selects it, the others not; one counted as a
/// double click does not, nor do right presses or keys; a reload leaves
/// none selected.
#[test]
fn a_left_press_selects_a_row() {
    let (mut t, world) = Tab::listing(&[1, 2, 3]);
    let at = row_centre(&t.state(), 1);
    t.press(at, MouseButton::Right, 1000.0);
    t.step(&world, None).unwrap();
    assert_eq!(t.state().selected, None, "a right press");
    t.press(at, MouseButton::Left, 2000.0);
    t.step(&world, None).unwrap();
    assert_eq!(t.state().selected, Some(1));
    // Within 250 ms: a double click's press.
    let other = row_centre(&t.state(), 2);
    t.press(other, MouseButton::Left, 2100.0);
    t.step(&world, None).unwrap();
    assert_eq!(t.state().selected, Some(1), "a double click");
    t.press(other, MouseButton::Left, 3000.0);
    t.step(&world, None).unwrap();
    assert_eq!(t.state().selected, Some(2));
    for key in [Key::Up, Key::Enter, Key::Down] {
        for pressed in [true, false] {
            t.run.input.handle(Event::Key { key, pressed });
        }
    }
    t.step(&world, None).unwrap();
    assert_eq!(t.state().selected, Some(2), "keys do nothing");
    t.run.window.contacts_changed();
    t.step(&world, Some(&[Some(1)])).unwrap();
    assert_eq!(t.state().selected, None);
}

/// 6.2: selecting looks the character's record up; without one it is an
/// error (believed an access fault).
#[test]
fn selecting_a_row_without_a_record_is_an_error() {
    let (mut t, mut world) = Tab::listing(&[1, 2]);
    world.characters.remove(&2);
    t.press(row_centre(&t.state(), 0), MouseButton::Left, 1000.0);
    t.step(&world, None).unwrap();
    t.press(row_centre(&t.state(), 1), MouseButton::Left, 2000.0);
    assert!(t.step(&world, None).is_err());
}

/// 5, options-screens.md 4.7, 4.8 with the `pda` profile: the wheel steps
/// 41 units (a tenth of 416), the position up to the rows' height less
/// the page plus 1; the down arrow steps on its press and its click; a
/// drag scrolls by the cursor's movement; a reload scrolls to the start.
#[test]
fn the_list_scrolls() {
    let ids: Vec<u16> = (1..=8).collect();
    let (mut t, world) = Tab::listing(&ids);
    let list = layout().list.rect;
    let inside = [list.x + 100.0, list.y + 100.0];
    t.wheel(inside, false);
    t.step(&world, None).unwrap();
    assert_eq!(t.state().list_scroll, 41);
    assert_eq!(t.state().rects[0][1], list.y - 41.0);
    for _ in 0..10 {
        t.wheel(inside, false);
        t.step(&world, None).unwrap();
    }
    // 8 rows: 680 high; 680 − 416 + 1.
    assert_eq!(t.state().list_scroll, 265);
    t.wheel(inside, true);
    t.step(&world, None).unwrap();
    assert_eq!(t.state().list_scroll, 224);
    // The down arrow, 17 units above the bar's end.
    let down = [list.x + list.width - 8.0, list.y + list.height - 10.0];
    t.press(down, MouseButton::Left, 5000.0);
    t.step(&world, None).unwrap();
    assert_eq!(t.state().list_scroll, 265, "press and click");
    assert_eq!(t.state().selected, None, "the bar is no row");
    // A drag over the view: the content follows the cursor.
    let at = [list.x + 50.0, list.y + 200.0];
    t.run.input.handle(Event::PointerMoved { at });
    t.run.input.handle(Event::PointerButton {
        at: Some(at),
        button: MouseButton::Left,
        pressed: true,
        time: 9000.0,
    });
    t.step(&world, None).unwrap();
    t.run.input.handle(Event::PointerMoved {
        at: [at[0], at[1] + 100.0],
    });
    t.step(&world, None).unwrap();
    assert_eq!(t.state().list_scroll, 165);
    t.run.input.handle(Event::PointerButton {
        at: None,
        button: MouseButton::Left,
        pressed: false,
        time: 9100.0,
    });
    t.run.window.contacts_changed();
    t.step(
        &world,
        Some(&[Some(1), Some(2), Some(3), Some(4), Some(5), Some(6)]),
    )
    .unwrap();
    assert_eq!(t.state().list_scroll, 0);
}

/// 7: the details pane stays empty: nothing scrolls it.
#[test]
fn the_details_pane_is_always_empty() {
    let (mut t, world) = Tab::listing(&[1, 2]);
    let d = layout().details.rect;
    t.wheel([d.x + 50.0, d.y + 50.0], false);
    t.press(
        [d.x + d.width - 8.0, d.y + d.height - 10.0],
        MouseButton::Left,
        1000.0,
    );
    t.step(&world, None).unwrap();
    assert_eq!(t.state().details_scroll, 0);
    assert_eq!(t.state().rows.len(), 2);
}

/// The gamepad (#835): the left stick moves the cursor onto a row and
/// south presses it; the right stick scrolls the list as the wheel.
#[test]
fn the_gamepad_selects_and_scrolls() {
    let ids: Vec<u16> = (1..=8).collect();
    let (mut t, world) = Tab::listing(&ids);
    let to = row_centre(&t.state(), 2);
    for _ in 0..600 {
        let [x, y] = t.run.input.cursor_ui();
        let (dx, dy) = (to[0] - x, to[1] - y);
        let d = dx.hypot(dy);
        if d < 3.0 {
            break;
        }
        for (axis, v) in [(GamepadAxis::LeftX, dx / d), (GamepadAxis::LeftY, dy / d)] {
            t.run.input.handle(Event::GamepadAxis {
                axis,
                value: v * 0.5,
            });
        }
        t.step(&world, None).unwrap();
    }
    for axis in [GamepadAxis::LeftX, GamepadAxis::LeftY] {
        t.run.input.handle(Event::GamepadAxis { axis, value: 0.0 });
    }
    t.step(&world, None).unwrap();
    t.run.input.handle(Event::GamepadButton {
        button: GamepadButton::South,
        pressed: true,
    });
    t.step(&world, None).unwrap();
    assert_eq!(t.state().selected, Some(2));
    t.run.input.handle(Event::GamepadButton {
        button: GamepadButton::South,
        pressed: false,
    });
    t.run.input.handle(Event::GamepadAxis {
        axis: GamepadAxis::RightY,
        value: 1.0,
    });
    for _ in 0..30 {
        t.step(&world, None).unwrap();
    }
    assert!(t.state().list_scroll > 0, "{}", t.state().list_scroll);
}
