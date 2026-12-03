// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The encyclopedia tab on a layout with the spec's values
//! (pda-encyclopedia.md 2, 5.2) and synthetic articles: the layout, the
//! index's rows, captions and read states (3), clicks (4), the article item
//! (5), scrolling, the animation, and every input path.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use super::*;
use crate::core::info_portions::Declarations;
use crate::core::input::{CursorButton, Event, GamepadAxis, GamepadButton, MouseButton};
use crate::fixture::{self, MemVfs};
use crate::pda_window::tests::Run;
use volya_engine_formats::ui::ColorDefs;
use volya_engine_formats::xml;

/// `encyclopedia.xml` with the values of 2.
pub(crate) const ENCYCLOPEDIA: &str = r#"<window>
<main_wnd x="110" y="90" width="761" height="455"/>
<right_frame_window x="0" y="0" width="298" height="475" a="80"><texture>ui_pda_frame_sub</texture></right_frame_window>
<tree_item_font font="letterica16" r="255" g="255" b="255">Encyclopedia</tree_item_font>
<tree_root_font font="letterica18" r="225" g="225" b="250">Encyclopedia</tree_root_font>
<right_frame_line x="8" y="16" width="284" height="27"><texture>ui_string_02</texture>
<title x="15" y="1" width="270" height="27"><text font="letterica25" r="225" g="225" b="250">Encyclopedia</text></title>
</right_frame_line>
<a_static x="250" y="-3" width="32" height="32" frames="16" duration="1000" columns="8" frame_width="32" frame_height="32" cyclic="1" autoplay="1"><texture>ui\ui_pda_anims_04</texture></a_static>
<idx_list x="35" y="55" width="258" height="415" item_height="20" scroll_profile="pda"><font font="letterica16"/></idx_list>
<right_auto_static x="8" y="52" width="4" height="420"><texture>ui\ui_pda_vertical_line_r_l</texture></right_auto_static>
<right_auto_static x="269" y="52" width="4" height="420"><texture>ui\ui_pda_vertical_line_r_r</texture></right_auto_static>
<right_auto_static x="8" y="48" width="262" height="2" stretch="1"><texture>ui\ui_pda_horizontal_line</texture></right_auto_static>
<left_frame_window x="313" y="0" width="448" height="475" a="80"><texture>ui_pda_frame_sub</texture></left_frame_window>
<left_frame_line x="8" y="17" width="434" height="21"><texture>ui_string_03</texture>
<title x="10" y="1" width="435" height="18" complex_mode="0"><text font="letterica16" r="255" g="255" b="255"/></title>
</left_frame_line>
<article_header_static x="22" y="48" width="298" height="22" complex_mode="0"><text font="letterica25" r="225" g="225" b="250"/></article_header_static>
<info_list x="20" y="41" width="422" height="428" item_height="15" right_ident="5" top_indent="47" scroll_profile="pda"/>
<left_auto_static x="8" y="41" width="4" height="430"><texture>ui\ui_pda_vertical_line_r_l</texture></left_auto_static>
<left_auto_static x="416" y="41" width="4" height="430"><texture>ui\ui_pda_vertical_line_r_r</texture></left_auto_static>
<left_auto_static x="14" y="40" width="405" height="2" stretch="1"><texture>ui\ui_pda_horizontal_line</texture></left_auto_static>
<mask_frame_window x="0" y="0" width="1" height="1"/>
</window>"#;

/// `encyclopedia_item.xml` with the templates of 5.2.
pub(crate) const ITEMS: &str = r#"<window>
<encyclopedia_wnd><objective_item x="0" y="0" width="390" height="10">
<image x="170" y="0" width="5" height="5" stretch="1"/>
<text_cont x="0" y="90" width="390" height="10" complex_mode="1"><text font="letterica18" r="255" g="255" b="255"/></text_cont>
</objective_item></encyclopedia_wnd>
<events_wnd><objective_item x="0" y="0" width="365" height="10">
<image x="170" y="32" width="5" height="5" stretch="1"/>
<text_cont x="0" y="90" width="365" height="10" complex_mode="1"><text font="letterica18" r="255" g="255" b="255"/></text_cont>
</objective_item></events_wnd>
</window>"#;

/// The PDA's background's top-left (pda-window.md 2.1).
const BACKGROUND: (f32, f32) = (3.0, 20.0);

fn layout() -> EncyclopediaLayout {
    let doc = |s: &str| xml::parse(s.as_bytes()).unwrap();
    EncyclopediaLayout::read(
        &doc(ENCYCLOPEDIA),
        &doc(ITEMS),
        &doc(crate::pda_window::map_tests::SCROLL),
        &ColorDefs::default(),
        BACKGROUND,
    )
    .unwrap()
}

/// 20 units per line of 39 characters (10 units each in 390).
fn text_height(t: &[u8]) -> f32 {
    20.0 * t.len().div_ceil(39).max(1) as f32
}

fn tab() -> EncyclopediaWindow {
    EncyclopediaWindow::new(layout(), Box::new(text_height))
}

/// Articles files: the spec's example (3.2, 4), with a picture by `ltx`,
/// one by `texture`, a journal article and one whose text (its key, which
/// the string table does not have) is long.
fn articles() -> String {
    let long = "word ".repeat(400);
    ARTICLES.replace("LONG", &long)
}

const ARTICLES: &str = r#"<encyclopedia>
<article id="ammo" name="Ammo 9x18" group="Weapons1/Ammo"><text>ammo_text</text><ltx>ammo_9x18_fmj</ltx></article>
<article id="pm" name="PM" group="Weapons1"><text>pm_text</text><ltx>ammo_11.43x23_fmj</ltx></article>
<article id="about" name="About" group="About" article_type="Encyclopedia"><text>about_text</text></article>
<article id="flesh" name="Flesh" group="Mutants/Flesh"><text>flesh_text</text><texture x="0" y="0" width="165" height="108">ui\ui_npc_monster_flesh</texture></article>
<article id="diary" name="Entry" group="Diary" article_type="journal"><text>x</text></article>
<article id="odd" name="Odd" group="Odd" article_type="1"><text>x</text></article>
<article id="wide" name="Wide" group="Wide"><text>wide_text</text><texture>ui\ui_wide_picture</texture></article>
<article id="long" name="Long" group="Long"><text>LONG</text></article>
</encyclopedia>"#;

fn declarations() -> Arc<Declarations> {
    let doc = |s: &str| xml::parse(s.as_bytes()).unwrap();
    Arc::new(
        Declarations::from_documents(
            &[],
            &[("articles".into(), doc(&articles()))],
            &[],
            &doc("<game_tasks/>"),
        )
        .unwrap(),
    )
}

/// The item sections the pictures by `ltx` name (5.4's examples).
const SYSTEM: &str = "[ammo_9x18_fmj]\ninv_grid_x = 11\ninv_grid_y = 12\ninv_grid_width = 1\ninv_grid_height = 1\n\
    [ammo_11.43x23_fmj]\ninv_grid_x = 0\ninv_grid_y = 0\ninv_grid_width = 2\ninv_grid_height = 1\n";

fn data(tree: &MemVfs) -> GameData {
    let mut data = fixture::data(tree);
    data.system = volya_engine_formats::ltx::parse(SYSTEM.as_bytes()).unwrap();
    data
}

/// The player character's portions knowing `known` (id, read) in order.
fn known(known: &[(&str, bool)]) -> Rc<RefCell<InfoPortions>> {
    let mut info = InfoPortions::new(declarations(), 0);
    for &(id, read) in known {
        info.learn_article(id, 0).unwrap();
        if read {
            info.articles_mut().last_mut().unwrap().read = true;
        }
    }
    Rc::new(RefCell::new(info))
}

/// A tab shown and updated once with `info`.
struct Tab {
    tree: MemVfs,
    tab: EncyclopediaWindow,
    info: Rc<RefCell<InfoPortions>>,
    now: u64,
}

impl Tab {
    fn new(k: &[(&str, bool)]) -> Self {
        let mut t = Self {
            tree: fixture::tree(),
            tab: tab(),
            info: known(k),
            now: 0,
        };
        t.tab.show();
        t.update();
        t
    }

    fn update(&mut self) {
        let data = data(&self.tree);
        self.now += 16;
        let f = TabFrame {
            data: &data,
            tree: &self.tree,
            info: Some(&self.info),
            now: self.now,
            held: false,
        };
        self.tab.update(&f).unwrap();
    }

    fn event(&mut self, e: Ev, at: [f32; 2]) -> bool {
        let data = data(&self.tree);
        self.tab.event(e, at, &data, Some(&self.info))
    }

    /// A press and a release on row `i` of the list.
    fn click_row(&mut self, i: usize) {
        let at = row_centre(&self.tab, i);
        self.event(Ev::Move(at), at);
        self.event(Ev::Press { double: false }, at);
        self.event(Ev::Release, at);
    }

    fn captions(&self) -> Vec<String> {
        self.tab
            .state()
            .rows
            .into_iter()
            .map(|r| r.caption)
            .collect()
    }
}

fn row_centre(tab: &EncyclopediaWindow, i: usize) -> [f32; 2] {
    let r = tab.state().rows[i].rect;
    [r[0] + r[2] / 2.0, r[1] + r[3] / 2.0]
}

const GREEN: [u8; 4] = [0, 255, 0, 255];
const ROOT: [u8; 4] = [225, 225, 250, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];

/// 2: each element at its absolute top-left; 5.1: the item at (451, 198).
#[test]
fn the_layout_follows_the_table() {
    let l = layout();
    let at = |r: Rect| (r.x, r.y);
    assert_eq!(l.tab, Rect::new(113.0, 110.0, 761.0, 455.0));
    assert_eq!(at(l.right_frame.rect), (113.0, 110.0));
    assert_eq!(l.right_frame.base.as_deref(), Some("ui_pda_frame_sub"));
    assert_eq!(at(l.right_line.rect), (121.0, 126.0));
    assert_eq!(
        at(l.right_line.title.as_ref().unwrap().rect),
        (136.0, 127.0)
    );
    assert_eq!(at(l.anim.rect), (371.0, 123.0));
    assert_eq!(l.index.rect, Rect::new(148.0, 165.0, 258.0, 415.0));
    assert_eq!(l.index.item_height, 20.0);
    assert_eq!(at(l.left_frame.rect), (426.0, 110.0));
    assert_eq!(at(l.left_line.rect), (434.0, 127.0));
    assert_eq!(at(l.left_line.title.as_ref().unwrap().rect), (444.0, 128.0));
    assert_eq!(at(l.header.rect), (448.0, 158.0));
    assert_eq!(l.view_rect, Rect::new(446.0, 151.0, 422.0, 428.0));
    let (positions, _) = l.view.layout(&[10.0]);
    assert_eq!(
        (446.0 + positions[0].0, 151.0 + positions[0].1),
        (451.0, 198.0)
    );
    assert_eq!(l.right_auto.len(), 3);
    assert_eq!(l.left_auto.len(), 3);
    assert_eq!(l.root_font.1, Color::rgba(225, 225, 250, 255));
    assert_eq!(l.item_font.1, Color::WHITE);
    assert_eq!(l.view_bar.profile.width, 17.0);
    assert_eq!(
        (l.view_bar.up, l.view_bar.down),
        ((17.0, 21.0), (17.0, 30.0))
    );
}

/// 2, pda-controls.md 9: a tree font naming no font is an error report.
#[test]
fn a_tree_font_without_a_font_is_an_error() {
    let doc = |s: &str| xml::parse(s.as_bytes()).unwrap();
    let file = ENCYCLOPEDIA.replace(r#"<tree_root_font font="letterica18""#, "<tree_root_font");
    let read = EncyclopediaLayout::read(
        &doc(&file),
        &doc(ITEMS),
        &doc(crate::pda_window::map_tests::SCROLL),
        &ColorDefs::default(),
        BACKGROUND,
    );
    assert!(read.is_err());
}

/// 3.2, 3.3: group paths become group rows, closed, with their depths and
/// captions; texts are compared, not keys (c3 X1–X3, with the texts).
#[test]
fn rows_follow_the_group_paths() {
    let mut i = Index::default();
    let s = |t: &str| t.to_owned();
    i.add_article(&[s("Оружие"), s("Боеприпасы")], "Патроны 9х18 мм", 0, false);
    i.add_article(&[s("Оружие")], "ПМм", 1, false);
    i.add_article(&[s("Об энциклопедии")], "Об энциклопедии", 2, true);
    let caption = |i: &Index, r: RowId| i.row(r).caption.clone();
    let rows: Vec<String> = i.rows().iter().map(|&r| caption(&i, r)).collect();
    assert_eq!(rows, ["+Оружие", "+Об энциклопедии"]);
    let weapons = i.rows()[0];
    assert!(!i.row(weapons).read, "an unread article below");
    assert!(i.row(i.rows()[1]).read);
    assert_eq!(i.row(weapons).depth, 1);
    i.click(weapons);
    let rows: Vec<String> = i.rows().iter().map(|&r| caption(&i, r)).collect();
    assert_eq!(
        rows,
        ["-Оружие", " +Боеприпасы", "  ПМм", "+Об энциклопедии"]
    );
    let ammo = i.rows()[1];
    assert_eq!(i.row(ammo).depth, 2);
    assert_eq!(i.row(i.rows()[2]).depth, 2);
    i.click(ammo);
    let leaf = i.rows()[2];
    assert_eq!(caption(&i, leaf), "   Патроны 9х18 мм");
    assert_eq!(i.row(leaf).depth, 3);
    assert_eq!(caption(&i, ammo), " -Боеприпасы");
    // Marking the leaf read: its group read, the top one not (ПМм).
    i.click(leaf);
    assert!(i.row(leaf).read && i.row(ammo).read && !i.row(weapons).read);
    // Closing the top group closes its open sub-group first.
    i.click(weapons);
    assert_eq!(i.rows().len(), 2);
    assert!(!i.row(ammo).open);
    assert_eq!(caption(&i, ammo), " +Боеприпасы");
}

/// 3.2: a new article closes every top-level group up to the one its path
/// starts in; all of them when the path exists or its first level is new;
/// a missing level is created under the last found row, the rows after it
/// left as they are (c3 X4).
#[test]
fn a_new_article_closes_the_groups_it_passes() {
    let mut i = Index::default();
    let s = |t: &str| t.to_owned();
    i.add_article(&[s("A")], "a1", 0, false);
    i.add_article(&[s("B")], "b1", 1, false);
    i.add_article(&[s("C")], "c1", 2, false);
    let tops = i.top().to_vec();
    for &t in &tops {
        i.open(t);
    }
    // A missing level under B: A and B closed, C stays open.
    i.add_article(&[s("B"), s("B2")], "b2", 3, false);
    let open: Vec<bool> = tops.iter().map(|&t| i.row(t).open).collect();
    assert_eq!(open, [false, false, true]);
    let b2 = *i.row(tops[1]).children.last().unwrap();
    assert_eq!(i.row(b2).caption, " +B2");
    // The whole path exists: all closed.
    for &t in &tops {
        i.open(t);
    }
    i.add_article(&[s("B"), s("B2")], "b3", 4, false);
    assert!(tops.iter().all(|&t| !i.row(t).open));
    assert_eq!(i.row(b2).children.len(), 2);
    // A new first level: appended at the end.
    i.open(tops[0]);
    i.add_article(&[s("D")], "d1", 5, false);
    assert!(!i.row(tops[0]).open);
    assert_eq!(i.top().len(), 4);
    assert_eq!(i.row(i.top()[3]).caption, "+D");
}

/// 3.2: a level is found anywhere below the matched row, depth first: a
/// match deeper down counts.
#[test]
fn a_level_is_found_depth_first() {
    let mut i = Index::default();
    let s = |t: &str| t.to_owned();
    i.add_article(&[s("A"), s("X"), s("Y")], "first", 0, false);
    i.add_article(&[s("A"), s("Y")], "second", 1, false);
    let a = i.top()[0];
    assert_eq!(i.row(a).children.len(), 1, "Y found below X");
    let x = i.row(a).children[0];
    let y = i.row(x).children[0];
    assert_eq!(i.row(y).children.len(), 2);
    assert_eq!(i.row(i.row(y).children[1]).caption, "    second");
}

/// 3.1, 3.4: the known list's type-0 entries in list order with their read
/// flags; the row colours; other types skipped.
#[test]
fn showing_the_tab_builds_the_index() {
    let t = Tab::new(&[
        ("ammo", false),
        ("diary", false),
        ("odd", false),
        ("pm", false),
        ("about", true),
    ]);
    let s = t.tab.state();
    assert_eq!(s.articles, ["ammo", "pm", "about"]);
    assert_eq!(s.examined, 5);
    assert!(!s.stale);
    let rows: Vec<(String, [u8; 4])> = s
        .rows
        .iter()
        .map(|r| (r.caption.clone(), r.color))
        .collect();
    assert_eq!(rows, [(s_("+Weapons1"), GREEN), (s_("+About"), ROOT)]);
}

fn s_(t: &str) -> String {
    t.to_owned()
}

/// 3.1: an article known while the tab shows appears only after it is
/// shown again; one the tab holds keeps its row.
#[test]
fn the_index_is_brought_up_to_date_when_shown() {
    let mut t = Tab::new(&[("about", false)]);
    t.info.borrow_mut().learn_article("pm", 0).unwrap();
    t.update();
    assert_eq!(t.tab.state().rows.len(), 1);
    t.tab.hide();
    t.tab.show();
    assert!(t.tab.state().stale);
    t.update();
    assert_eq!(t.captions(), ["+About", "+Weapons1"]);
    assert_eq!(t.tab.state().examined, 2);
}

/// 3.4: rows are not refreshed from the known list's read flags.
#[test]
fn rows_keep_their_read_state() {
    let mut t = Tab::new(&[("about", false)]);
    t.info.borrow_mut().articles_mut()[0].read = true;
    t.tab.show();
    t.update();
    assert_eq!(t.tab.state().rows[0].color, GREEN);
}

/// 4 (c3 X1–X3): a group's click titles it from its first child's
/// article (article 0 when that child is a group) and opens it; an article
/// row's click titles it, shows it, marks the first type-0 entry read, and
/// the row and its groups follow.
#[test]
fn clicking_rows() {
    let mut t = Tab::new(&[("ammo", false), ("pm", false), ("about", true)]);
    t.click_row(0);
    let s = t.tab.state();
    assert_eq!(s.title, "# /Weapons1/Ammo");
    assert_eq!(s.header, "Weapons1/Ammo");
    assert!(s.item.is_none());
    assert_eq!(t.captions(), ["-Weapons1", " +Ammo", "  PM", "+About"]);
    t.click_row(1);
    assert_eq!(
        t.captions(),
        ["-Weapons1", " -Ammo", "   Ammo 9x18", "  PM", "+About"]
    );
    t.click_row(2);
    let s = t.tab.state();
    assert_eq!(s.title, "# /Weapons1/Ammo/Ammo 9x18");
    assert_eq!(s.header, "Ammo 9x18");
    assert_eq!(s.item.as_ref().unwrap().article, "ammo");
    assert!(t.info.borrow().articles()[0].read, "the saved flag");
    assert!(!t.info.borrow().articles()[1].read);
    let colors: Vec<[u8; 4]> = s.rows.iter().map(|r| r.color).collect();
    assert_eq!(colors, [GREEN, ROOT, WHITE, GREEN, ROOT]);
    // A group's click empties the view.
    t.click_row(1);
    assert!(t.tab.state().item.is_none());
    assert_eq!(t.tab.state().title, "# /Weapons1/Ammo");
}

/// pda-controls.md 10: a click is a press and a release on the same row;
/// released elsewhere nothing happens.
#[test]
fn a_press_released_off_the_row_is_no_click() {
    let mut t = Tab::new(&[("about", false)]);
    let at = row_centre(&t.tab, 0);
    t.event(Ev::Press { double: false }, at);
    t.event(Ev::Release, [at[0], at[1] + 100.0]);
    assert_eq!(t.captions(), ["+About"]);
}

/// 5.3, 5.4 (c3 X5): the picture box, the image centred, the text below it;
/// without a picture the template's image rectangle.
#[test]
fn the_article_item() {
    let tree = fixture::tree();
    let data = data(&tree);
    let d = declarations();
    let mut size = |_: &str| -> io::Result<(f32, f32)> { Ok((300.0, 40.0)) };
    let load = |id: &str, size: &mut dyn FnMut(&str) -> io::Result<(f32, f32)>| {
        TabArticle::load(id, d.article(id).unwrap(), &data, size).unwrap()
    };
    let ammo = load("ammo", &mut size).picture.unwrap();
    assert_eq!(ammo.texture, ICONS);
    assert_eq!(ammo.rect, Rect::new(550.0, 600.0, 50.0, 50.0));
    assert_eq!(ammo.size, (65.0, 65.0));
    assert_eq!(load("pm", &mut size).picture.unwrap().size, (100.0, 65.0));
    let flesh = load("flesh", &mut size).picture.unwrap();
    assert_eq!(flesh.size, (165.0, 108.0));
    // A texture without a rectangle: the whole texture's.
    let wide = load("wide", &mut size).picture.unwrap();
    assert_eq!(wide.rect, Rect::new(0.0, 0.0, 300.0, 40.0));
    assert_eq!(wide.size, (300.0, 65.0));
    assert!(load("about", &mut size).picture.is_none());

    let mut t = Tab::new(&[
        ("ammo", false),
        ("pm", false),
        ("about", false),
        ("flesh", false),
    ]);
    t.click_row(0); // Weapons1
    t.click_row(1); // Ammo
    t.click_row(2); // the ammo article
    let i = t.tab.state().item.unwrap();
    assert_eq!(i.image, [162.5, 0.0, 65.0, 65.0]);
    assert_eq!(i.text[1], 65.0);
    assert_eq!(i.height, 85.0);
    t.click_row(3); // PM
    assert_eq!(t.tab.state().item.unwrap().image, [145.0, 0.0, 100.0, 65.0]);
    t.click_row(4); // About
    t.click_row(5);
    let i = t.tab.state().item.unwrap();
    assert_eq!(i.image, [170.0, 0.0, 5.0, 5.0]);
    assert_eq!(i.text[1], 5.0);
    assert_eq!(i.picture, None);
}

/// pda-controls.md 7: 16 frames of 63 ms on the interface clock, cycling
/// after 1000 ms.
#[test]
fn the_corner_animation_runs() {
    let mut t = Tab::new(&[]);
    assert_eq!(t.tab.state().anim_frame, 0);
    for _ in 0..4 {
        t.update();
    }
    assert_eq!(t.tab.state().anim_frame, 1, "64 ms");
    for _ in 0..58 {
        t.update();
    }
    assert_eq!(t.tab.state().anim_frame, 15, "992 ms");
    t.update();
    assert_eq!(t.tab.state().anim_frame, 0, "past 1000 ms");
}

/// 5.1, options-screens.md 4.7, 4.8: a long article scrolls with the wheel,
/// the arrows and a drag; showing an article scrolls the view to its start.
#[test]
fn the_view_scrolls() {
    let mut t = Tab::new(&[("long", false)]);
    t.click_row(0);
    t.click_row(1);
    let s = t.tab.state();
    let item = s.item.unwrap();
    assert!(item.height > 428.0, "{}", item.height);
    assert_eq!(s.view_bar, Some([851.0, 151.0, 17.0, 428.0]));
    let v = t.tab.layout().view_rect;
    let inside = [v.x + 100.0, v.y + 200.0];
    t.event(Ev::Wheel { up: false }, inside);
    assert_eq!(t.tab.state().view_pos, 42);
    t.event(Ev::Wheel { up: true }, inside);
    assert_eq!(t.tab.state().view_pos, 0);
    // The down arrow: the press and the click on release.
    let down = [v.x + v.width - 8.0, v.y + v.height - 8.0];
    t.event(Ev::Press { double: false }, down);
    t.event(Ev::Release, down);
    assert_eq!(t.tab.state().view_pos, 84);
    // A drag up moves the content up.
    t.event(Ev::Move(inside), inside);
    t.event(Ev::Press { double: false }, inside);
    let up = [inside[0], inside[1] - 30.0];
    t.event(Ev::Move(up), up);
    t.event(Ev::Release, up);
    assert_eq!(t.tab.state().view_pos, 114);
    // Showing the article again scrolls to the start.
    t.click_row(1);
    assert_eq!(t.tab.state().view_pos, 0);
}

/// TODO(#2017): the index scrolls by rows while they overflow it.
#[test]
fn the_index_scrolls_while_its_rows_overflow() {
    let mut i = Index::default();
    for k in 0..30 {
        i.add_article(&[format!("G{k:02}")], "a", 0, false);
    }
    let mut t = Tab::new(&[]);
    t.tab.index = i;
    let s = t.tab.state();
    assert_eq!(s.index_bar, Some([389.0, 165.0, 17.0, 415.0]));
    let l = t.tab.layout().index.rect;
    let inside = [l.x + 50.0, l.y + 50.0];
    t.event(Ev::Wheel { up: false }, inside);
    let s = t.tab.state();
    assert_eq!(s.index_pos, 20);
    assert_eq!(s.rows[1].rect[1], 165.0);
    for _ in 0..20 {
        t.event(Ev::Wheel { up: false }, inside);
    }
    // 600 units of rows in 415: the last position 186.
    assert_eq!(t.tab.state().index_pos, 186);
}

/// pda-controls.md 10: the row under the cursor is highlighted.
#[test]
fn the_row_under_the_cursor_is_highlighted() {
    let mut t = Tab::new(&[("about", false), ("pm", false)]);
    let at = row_centre(&t.tab, 1);
    t.event(Ev::Move(at), at);
    let h: Vec<bool> = t.tab.state().rows.iter().map(|r| r.highlighted).collect();
    assert_eq!(h, [false, true]);
}

/// pda-window.md 3.3 with 3.1: switching to the tab shows it and marks the
/// index stale; the PDA window's update brings it up to date.
fn pda_on_tab(k: &[(&str, bool)]) -> Run {
    let mut r = Run::new();
    r.window = crate::pda_window::tests::window().with_encyclopedia(tab());
    r.info = Some(known(k));
    r.window.switch_to(TAB);
    r.window.open([0.0, 0.0]);
    r.window.take_portions();
    r.frame(0);
    r
}

fn pda_rows(r: &Run) -> Vec<String> {
    let s = r.window.state().encyclopedia.unwrap();
    s.rows.into_iter().map(|r| r.caption).collect()
}

fn pda_row(r: &Run, i: usize) -> [f32; 2] {
    row_centre(r.window.encyclopedia().unwrap(), i)
}

/// The mouse: a click on a group row opens it.
#[test]
fn the_mouse_clicks_a_row() {
    let mut r = pda_on_tab(&[("about", false)]);
    assert_eq!(pda_rows(&r), ["+About"]);
    let at = pda_row(&r, 0);
    r.input.handle(Event::PointerMoved { at });
    for pressed in [true, false] {
        r.input.handle(Event::PointerButton {
            at: Some(at),
            button: MouseButton::Left,
            pressed,
            time: 100.0,
        });
    }
    r.frame(0);
    assert_eq!(pda_rows(&r), ["-About", "  About"]);
}

/// Moves the gamepad cursor to `to` with the left stick.
fn pad_to(r: &mut Run, to: [f32; 2]) {
    for _ in 0..600 {
        let [x, y] = r.input.cursor_ui();
        let (dx, dy) = (to[0] - x, to[1] - y);
        let d = dx.hypot(dy);
        if d < 3.0 {
            break;
        }
        for (axis, v) in [(GamepadAxis::LeftX, dx / d), (GamepadAxis::LeftY, dy / d)] {
            r.input.handle(Event::GamepadAxis {
                axis,
                value: v * 0.5,
            });
        }
        r.frame(0);
    }
    for axis in [GamepadAxis::LeftX, GamepadAxis::LeftY] {
        r.input.handle(Event::GamepadAxis { axis, value: 0.0 });
    }
    r.frame(0);
}

/// The gamepad (#835): the left stick moves the cursor to a row, south
/// clicks it.
#[test]
fn the_gamepad_clicks_a_row() {
    let mut r = pda_on_tab(&[("about", false)]);
    let at = pda_row(&r, 0);
    pad_to(&mut r, at);
    for pressed in [true, false] {
        r.input.handle(Event::GamepadButton {
            button: GamepadButton::South,
            pressed,
        });
        r.frame(0);
    }
    assert_eq!(pda_rows(&r), ["-About", "  About"]);
}

/// Touch (#856): the cursor's Click clicks a row.
#[test]
fn touch_clicks_a_row() {
    let mut r = pda_on_tab(&[("about", false)]);
    let at = pda_row(&r, 0);
    pad_to(&mut r, at);
    for pressed in [true, false] {
        r.input.handle(Event::CursorButton {
            button: CursorButton::Click,
            pressed,
        });
        r.frame(0);
    }
    assert_eq!(pda_rows(&r), ["-About", "  About"]);
}

/// The gamepad's right stick is the wheel over the view.
#[test]
fn the_right_stick_scrolls_the_view() {
    let mut r = pda_on_tab(&[("long", false)]);
    // Opens the group, then shows the article.
    for i in 0..2 {
        let at = pda_row(&r, i);
        r.click(at, 1000.0 * (i + 1) as f64);
        r.frame(0);
    }
    let item = r.window.state().encyclopedia.unwrap().item.unwrap();
    assert!(item.height > 428.0, "{}", item.height);
    let v = r.window.encyclopedia().unwrap().layout().view_rect;
    pad_to(&mut r, [v.x + 100.0, v.y + 200.0]);
    r.input.handle(Event::GamepadAxis {
        axis: GamepadAxis::RightY,
        value: 1.0,
    });
    for _ in 0..30 {
        r.frame(0);
    }
    assert!(r.window.state().encyclopedia.unwrap().view_pos > 0);
}

/// pda-window.md 7: opening the window on the already active tab does not
/// mark the index stale.
#[test]
fn opening_on_the_active_tab_keeps_the_index() {
    let mut r = pda_on_tab(&[("about", false)]);
    r.window.close();
    r.info
        .as_ref()
        .unwrap()
        .borrow_mut()
        .learn_article("flesh", 0)
        .unwrap();
    r.window.tutorial_section("pda_encyclopedia", [0.0, 0.0]);
    r.frame(0);
    assert_eq!(pda_rows(&r), ["+About"]);
    r.window.switch_to(0);
    r.window.switch_to(TAB);
    r.frame(0);
    assert_eq!(pda_rows(&r), ["+About", "+Mutants"]);
}

/// 1, 3.2: an article with an empty group is an error report, fatal.
#[test]
fn an_empty_group_is_an_error() {
    let mut t = tab();
    let tree = fixture::tree();
    let data = data(&tree);
    let a = Article {
        name: "n".into(),
        ..Article::default()
    };
    let mut size = |_: &str| -> io::Result<(f32, f32)> { Ok((1.0, 1.0)) };
    assert!(t.add(&data, "x", &a, false, &mut size).is_err());
}

/// The input reaches the tab only while it shows.
#[test]
fn the_tab_is_updated_only_while_shown() {
    let mut r = pda_on_tab(&[("about", false)]);
    r.window.switch_to(0);
    r.info
        .as_ref()
        .unwrap()
        .borrow_mut()
        .learn_article("flesh", 0)
        .unwrap();
    r.frame(0);
    let s = r.window.state().encyclopedia.unwrap();
    assert!(!s.shown);
    assert_eq!(s.articles, ["about"]);
}
