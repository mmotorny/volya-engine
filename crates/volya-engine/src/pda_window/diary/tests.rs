// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The diary on layouts with the spec's values (pda-diary.md 2, 4.4, 5.2),
//! synthetic articles and news, captions 10 units a character and text
//! lines 20 high: the layout and the filter, the two views and the
//! portions, the journal's tree, rows and article pane, the news view,
//! the new-content flags and marks, the corner animation, scrolling, and
//! the mouse, touch and gamepad paths.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use super::*;
use crate::core::info_portions::{Declarations, InfoPortions};
use crate::core::input::{Event, GamepadAxis, GamepadButton, MouseButton};
use crate::core::news::{News, NewsItem};
use crate::pda_window::tests::Run;
use crate::pda_window::{PdaWindow, tests as window_tests};
use volya_engine_formats::xml::{self, Document};

/// `events_new.xml` with the values of 2 and 3.1 (the third filter child
/// `_button` is not read).
pub(crate) const EVENTS: &str = r#"<window>
<main_wnd x="110" y="90" width="761" height="475">
<left_frame x="0" y="0" width="298" height="475"><texture>ui_pda_frame_sub</texture>
<left_frame_header x="8" y="17" width="283" height="27"><texture>ui_string_02</texture>
<filter_tab x="0" y="6" width="252" height="12">
<button x="10" y="0" width="70" height="12" hint="pda_btn_journal_hint"><text font="letterica18" align="l">pda_btn_journal</text>
<text_color><e r="127" g="127" b="127"/><t r="231" g="168" b="12"/><d r="181" g="170" b="148"/><h r="255" g="255" b="255"/></text_color></button>
<button x="90" y="0" width="120" height="12" hint="pda_btn_news_hint"><text font="letterica18" align="l">pda_btn_news</text>
<text_color><e r="127" g="127" b="127"/><t r="231" g="168" b="12"/><d r="181" g="170" b="148"/><h r="255" g="255" b="255"/></text_color></button>
<_button x="220" y="0" width="70" height="12" hint="pda_btn_info_hint"><text font="letterica18" align="l">pda_btn_info</text></_button>
</filter_tab>
<anim_static x="250" y="-3" width="32" height="32" frames="16" duration="1000" columns="8" frame_width="32" frame_height="32" cyclic="1" autoplay="1"><texture>ui\ui_pda_anims_01</texture></anim_static>
</left_frame_header>
<work_area x="8" y="44" width="290" height="475">
<src_list x="20" y="10" width="265" height="414" item_height="20" scroll_profile="pda">
<tree_item_font font="letterica16" r="255" g="255" b="255">Encyclopedia</tree_item_font>
<tree_root_font font="letterica18" r="225" g="225" b="250">Encyclopedia</tree_root_font>
</src_list></work_area></left_frame>
<right_frame x="313" y="0" width="448" height="475"><texture>ui_pda_frame_sub</texture>
<right_frame_header x="8" y="17" width="434" height="21"><texture>ui_string_03</texture></right_frame_header>
<work_area x="8" y="33" width="445" height="485">
<scroll_view x="0" y="10" width="434" height="426" right_ident="10" scroll_profile="pda" always_show_scroll="0"/>
</work_area></right_frame></main_wnd>
<updated_section_static x="0" y="0" width="9" height="11" stretch="1"><texture>ui_pda_m_noupdate</texture></updated_section_static>
<old_section_static x="0" y="0" width="9" height="11" stretch="1"><texture>ui_pda_m_update</texture></old_section_static>
</window>"#;

/// `news.xml` with the values of 2 and 5.2.
pub(crate) const NEWS_XML: &str = r#"<window>
<list x="0" y="5" width="434" height="426" right_ident="10" scroll_profile="pda" always_show_scroll="0"/>
<news_item x="0" y="0" width="400" height="100">
<image x="0" y="11" width="49" height="29" stretch="1"/>
<text_cont x="55" y="10" width="350" height="10" complex_mode="1"><text font="letterica16" r="255" g="255" b="250" align="l"/></text_cont>
<date_text_cont x="280" y="10" width="120" height="10"><text font="letterica16" r="200" g="200" b="200" align="l"/></date_text_cont>
</news_item>
<talk_item x="0" y="0" width="400" height="100">
<image x="0" y="13" width="61" height="40" stretch="1"/>
<text_cont x="70" y="30" width="330" height="10" complex_mode="1"><text font="letterica18" r="255" g="255" b="250" align="l"/></text_cont>
<date_text_cont x="65" y="10" width="160" height="10"><text font="letterica16" r="200" g="200" b="200" align="l"/></date_text_cont>
</talk_item>
</window>"#;

/// Articles of every type (4.1, 4.2): two journal groups, one of two
/// levels, a key with a string and one without.
const ARTICLES: &str = r#"<encyclopedia>
<article id="memo_1" name="memo_1_name" group="memuars" article_type="journal"><text>memo_1_text</text></article>
<article id="pda_1" name="pda_1_name" group="Found_PDA" article_type="Journal"><text>pda_1_text</text>
<texture x="0" y="0" width="50" height="50">ui\ui_icon_photo</texture></article>
<article id="memo_2" name="memo_2_name" group="memuars" article_type="JOURNAL"><text>memo_2_text</text></article>
<article id="beast" name="Pseudo dog" group="Diary/Creatures" article_type="journal"><text>beast_text</text></article>
<article id="gun" name="gun_name" group="memuars" article_type="journal"><text>gun_text</text><ltx>wpn_x</ltx></article>
<article id="enc" name="enc_name" group="Weapons"><text>enc_text</text></article>
<article id="info" name="info_name" group="memuars" article_type="info"><text>i</text></article>
<article id="task" name="task_name" group="memuars" article_type="task"><text>t</text></article>
<article id="odd" name="odd_name" group="memuars" article_type="1"><text>o</text></article>
</encyclopedia>"#;

/// The string table: the captions and texts, some keys left without one.
fn strings() -> Arc<StringTable> {
    let entries = [
        ("pda_btn_journal", "Journal"),
        ("pda_btn_news", "News"),
        ("memuars", "Notes"),
        ("Found_PDA", "Found PDAs"),
        ("memo_1_name", "First"),
        ("memo_2_name", "Second"),
        ("pda_1_name", "Owner"),
        ("gun_name", "Gun"),
        ("memo_1_text", "one two three"),
        ("pda_1_text", "x"),
        ("news_key", "translated"),
    ];
    Arc::new(StringTable::new(
        entries.map(|(k, v)| (k.to_owned(), v.to_owned())),
    ))
}

/// Ten units a character, wrapped at whole characters; lines 20 high.
struct TestMeasure;

impl Measure for TestMeasure {
    fn lines(&self, _: UiFont, text: &[u8], width: f32) -> usize {
        let per_line = ((width / 10.0) as usize).max(1);
        text.len().div_ceil(per_line)
    }

    fn line_height(&self, _: UiFont) -> f32 {
        20.0
    }
}

fn doc(s: &str) -> Document {
    xml::parse(s.as_bytes()).unwrap()
}

fn layout() -> DiaryLayout {
    let text = |key: &str| key.trim_start_matches("pda_btn_").as_bytes().to_vec();
    let width = |_: UiFont, t: &[u8]| 10.0 * t.len() as f32;
    DiaryLayout::read(
        &doc(EVENTS),
        &doc(NEWS_XML),
        &doc(crate::pda_window::encyclopedia::tests::ITEMS),
        &doc(crate::pda_window::map_tests::SCROLL),
        &ColorDefs::default(),
        (3.0, 20.0),
        &text,
        &width,
    )
    .unwrap()
}

fn diary() -> Diary {
    Diary::new(layout(), strings(), Box::new(TestMeasure))
}

/// The player's portions with `known` learnt in order.
fn portions(known: &[&str]) -> SharedInfoPortions {
    let empty = doc("<w/>");
    let decl =
        Declarations::from_documents(&[], &[("articles".into(), doc(ARTICLES))], &[], &empty)
            .unwrap();
    let mut p = InfoPortions::new(Arc::new(decl), 0);
    for (i, id) in known.iter().enumerate() {
        p.learn_article(id, i as u64).unwrap();
    }
    Rc::new(RefCell::new(p))
}

/// The item section the `ltx` article names (4.4).
const SYSTEM: &[u8] =
    b"[wpn_x]\ninv_grid_x = 2\ninv_grid_y = 3\ninv_grid_width = 1\ninv_grid_height = 2\n";

fn sources(news: &SharedNews, known: &[&str]) -> Sources {
    Sources {
        news: Rc::clone(news),
        portions: Some(portions(known)),
    }
}

/// A window with the diary, its sources `known` and `news`.
fn window(news: &SharedNews, known: &[&str]) -> PdaWindow {
    let w = window_tests::window();
    let width = |_: UiFont, t: &[u8]| 10.0 * t.len() as f32;
    let mut w = w.with_diary(diary(), &|k| k.to_owned(), &width);
    let system = volya_engine_formats::ltx::parse(SYSTEM).unwrap();
    w.attach_diary(sources(news, known), &system);
    w
}

fn news_list() -> SharedNews {
    Rc::new(RefCell::new(News::new()))
}

fn state(w: &PdaWindow) -> DiaryState {
    w.state().diary.unwrap()
}

/// The New Game's start, 01.05.2012 05:30 (`news` 2.3).
const START: u64 = 63_471_533_400_000;

fn add_news(w: &mut PdaWindow, news: &SharedNews, text: &str, time: u64) {
    let item = NewsItem::news(
        text.into(),
        b"ui\\ui_iconsTotal".to_vec(),
        [1.0, 2.0, 3.0, 4.0],
        0,
    );
    news.borrow_mut().add(item, time);
    w.news_added();
}

fn centre(r: [f32; 4]) -> [f32; 2] {
    [r[0] + r[2] / 2.0, r[1] + r[3] / 2.0]
}

/// A mouse click at `at` in one frame: moved, pressed, released.
fn click(r: &mut Run, at: [f32; 2]) {
    r.input.handle(Event::PointerMoved { at });
    for pressed in [true, false] {
        r.input.handle(Event::PointerButton {
            at: Some(at),
            button: MouseButton::Left,
            pressed,
            time: (r.now + 16) as f64,
        });
    }
    r.frame(START);
    // Past the double-click time (save-load-screens.md 3.1).
    r.now += 300;
}

/// An open window with the diary active, the portions taken.
fn open(known: &[&str]) -> (Run, SharedNews) {
    let news = news_list();
    let mut r = Run::new();
    r.window = window(&news, known);
    r.window.switch_to(DIARY_TAB);
    r.window.open([0.0, 0.0]);
    r.window.take_portions();
    (r, news)
}

/// 2: every element at its absolute rectangle; 3.1: the filter laid out
/// from x 10, y 0, its buttons 12 high.
#[test]
fn the_layout_and_the_filter() {
    let l = layout();
    assert_eq!(l.left_frame.rect, Rect::new(113.0, 110.0, 298.0, 475.0));
    assert_eq!(l.left_frame.base.as_deref(), Some("ui_pda_frame_sub"));
    assert_eq!((l.left_header.rect.x, l.left_header.rect.y), (121.0, 127.0));
    assert_eq!((l.anim.rect.x, l.anim.rect.y), (371.0, 124.0));
    assert_eq!(l.list.rect, Rect::new(141.0, 164.0, 265.0, 414.0));
    assert_eq!(l.list.item_height, 20.0);
    assert_eq!(l.list.root_font.color, Color::rgba(225, 225, 250, 255));
    assert_eq!((l.right_frame.rect.x, l.right_frame.rect.y), (426.0, 110.0));
    assert_eq!(
        (l.right_header.rect.x, l.right_header.rect.y),
        (434.0, 127.0)
    );
    assert_eq!(l.article_view.rect, Rect::new(434.0, 153.0, 434.0, 426.0));
    assert_eq!(l.news_view.rect, Rect::new(434.0, 153.0, 434.0, 426.0));
    // p0 = (10, 0) from the filter at (121, 133); the journal caption at
    // x 22, 70 wide; `//` 3 later, 20 wide; p1 after it; news 12 later.
    assert_eq!(l.filter.len(), 2);
    assert_eq!(l.filter[0].mark, (131.0, 133.0));
    assert_eq!(l.filter[0].rect, Rect::new(143.0, 133.0, 70.0, 12.0));
    assert_eq!(l.separators[0].rect.x, 216.0);
    assert_eq!(l.filter[1].mark, (236.0, 133.0));
    assert_eq!(l.filter[1].rect, Rect::new(248.0, 133.0, 40.0, 12.0));
    assert_eq!(l.filter[1].hint.as_deref(), Some("pda_btn_news_hint"));
}

/// 1: a tree font naming no font is an error.
#[test]
fn a_tree_font_without_a_font_is_an_error() {
    let events = EVENTS.replace(r#"<tree_item_font font="letterica16""#, "<tree_item_font");
    let text = |k: &str| k.as_bytes().to_vec();
    let width = |_: UiFont, t: &[u8]| t.len() as f32;
    let read = DiaryLayout::read(
        &doc(&events),
        &doc(NEWS_XML),
        &doc(crate::pda_window::encyclopedia::tests::ITEMS),
        &doc(crate::pda_window::map_tests::SCROLL),
        &ColorDefs::default(),
        (3.0, 20.0),
        &text,
        &width,
    );
    assert!(read.is_err());
}

/// 3.2, 6.3: becoming the active tab shows the journal view, which clears
/// every flag; the news view gives `ui_pda_news_hide` when hidden, also
/// when the diary becomes the active tab again with «История» selected.
#[test]
fn the_views_and_their_portions() {
    let news = news_list();
    let mut w = window(&news, &[]);
    for tab in [0, 3, 6] {
        w.set_new_content(tab);
    }
    w.switch_to(DIARY_TAB);
    assert_eq!(w.take_portions(), ["ui_pda_events"]);
    let s = w.state();
    assert!(s.tabs.iter().all(|t| !t.new_content), "every flag cleared");
    assert_eq!(state(&w).view, Some(View::Journal));
    w.switch_to(0);
    w.open([0.0, 0.0]);
    w.take_portions();
    // The filter's news button: the news view.
    let mut r = Run::new();
    r.window = w;
    r.window.switch_to(DIARY_TAB);
    r.window.take_portions();
    let at = centre(state(&r.window).filter[1]);
    click(&mut r, at);
    assert_eq!(state(&r.window).view, Some(View::News));
    assert_eq!(state(&r.window).selected, NEWS);
    assert!(r.window.take_portions().is_empty());
    // Back to the journal: the news view hidden.
    let at = centre(state(&r.window).filter[0]);
    click(&mut r, at);
    assert_eq!(r.window.take_portions(), [NEWS_HIDDEN]);
    let at = centre(state(&r.window).filter[1]);
    click(&mut r, at);
    // Another tab and back: hidden, then shown again.
    r.window.switch_to(3);
    assert_eq!(r.window.take_portions(), ["ui_pda_contacts"]);
    r.window.switch_to(DIARY_TAB);
    assert_eq!(r.window.take_portions(), [NEWS_HIDDEN, "ui_pda_events"]);
    assert_eq!(state(&r.window).view, Some(View::News));
    // Closing keeps the view and gives no diary portion.
    r.window.close();
    assert_eq!(r.window.take_portions(), ["ui_pda_hide"]);
    assert_eq!(state(&r.window).view, Some(View::News));
}

/// 4.1, 4.2, 4.3: the journal articles in order of receipt under their
/// groups, the keys through the string table, every row unread (green).
#[test]
fn the_journal_tree() {
    let known = [
        "memo_1", "enc", "pda_1", "beast", "memo_2", "info", "task", "odd",
    ];
    let (mut r, _) = open(&known);
    let s = state(&r.window);
    let captions: Vec<&str> = s.rows.iter().map(|r| r.caption.as_str()).collect();
    assert_eq!(captions, ["+Notes", "+Found PDAs", "+Diary"]);
    assert!(s.rows.iter().all(|r| r.group && !r.read));
    // Opening the first group: its leaves after it, two spaces deep.
    let row = |i: usize| centre([141.0, 164.0 + 20.0 * i as f32, 100.0, 20.0]);
    click(&mut r, row(0));
    let s = state(&r.window);
    let captions: Vec<&str> = s.rows.iter().map(|r| r.caption.as_str()).collect();
    assert_eq!(
        captions,
        ["-Notes", "  First", "  Second", "+Found PDAs", "+Diary"]
    );
    // The two-level group, its parts without strings shown as written.
    click(&mut r, row(4));
    click(&mut r, row(5));
    let s = state(&r.window);
    assert_eq!(s.rows[5].caption, " -Creatures");
    assert_eq!(s.rows[6].caption, "   Pseudo dog");
    // A leaf clicked turns read; its group once every row below it is.
    click(&mut r, row(1));
    let s = state(&r.window);
    assert!(s.rows[1].read && !s.rows[0].read);
    click(&mut r, row(2));
    assert!(state(&r.window).rows[0].read);
    // Closing removes the rows; built again, everything is unread again.
    click(&mut r, row(0));
    assert_eq!(state(&r.window).rows.len(), 5);
    r.window.switch_to(0);
    r.window.switch_to(DIARY_TAB);
    let s = state(&r.window);
    assert_eq!(s.rows.len(), 3);
    assert!(s.rows.iter().all(|r| !r.read));
}

/// 4.4: a leaf shows its article; a picture of 50 × 50 is 65 × 65,
/// centred; the text below it; a group empties the pane.
#[test]
fn the_article_pane() {
    let (mut r, _) = open(&["pda_1", "memo_1", "gun"]);
    let row = |i: usize| centre([141.0, 164.0 + 20.0 * i as f32, 100.0, 20.0]);
    click(&mut r, row(0));
    click(&mut r, row(1));
    let a = state(&r.window).article.unwrap();
    assert_eq!(a.text, "x");
    assert_eq!(a.image, Some([162.5, 0.0, 65.0, 65.0]));
    let picture = a.picture.unwrap();
    assert_eq!(picture.0, "ui\\ui_icon_photo");
    assert_eq!(picture.1, Some([0.0, 0.0, 50.0, 50.0]));
    assert_eq!(a.text_rect, [0.0, 65.0, 390.0, 20.0]);
    assert_eq!(a.height, 85.0);
    // Without a picture the text starts at 5; "one two three" is 130 wide.
    click(&mut r, row(2));
    click(&mut r, row(3));
    let a = state(&r.window).article.unwrap();
    assert_eq!((a.text.as_str(), a.image), ("one two three", None));
    assert_eq!(a.text_rect[1], 5.0);
    // An `ltx` item's icon: its cells × 50 of the equipment icons.
    click(&mut r, row(4));
    let a = state(&r.window).article.unwrap();
    let picture = a.picture.unwrap();
    assert_eq!(picture.0, ICON_TEXTURE);
    assert_eq!(picture.1, Some([100.0, 150.0, 50.0, 100.0]));
    assert_eq!(a.image, Some([162.5, 0.0, 65.0, 100.0]));
    // A group's click empties the pane.
    click(&mut r, row(2));
    assert_eq!(state(&r.window).article, None);
}

/// 5.1, 5.2: the newest 50 items, newest first, with their dates, texts
/// through the string table and heights; a talk record's template.
#[test]
fn the_news_view() {
    let (mut r, news) = open(&[]);
    for i in 0..60 {
        add_news(&mut r.window, &news, &format!("n{i}"), START + i * 60_000);
    }
    add_news(&mut r.window, &news, "news_key", START);
    news.borrow_mut()
        .add_talk_record(b"a >> b".to_vec(), Vec::new(), [0.0; 4], START);
    let at = centre(state(&r.window).filter[1]);
    click(&mut r, at);
    let s = state(&r.window);
    assert_eq!(s.news.len(), MAX_NEWS);
    let talk = &s.news[0];
    assert!(talk.talk);
    assert_eq!(talk.text_rect, [70.0, 30.0, 330.0, 20.0]);
    assert_eq!(talk.image, None, "no texture name");
    let n = &s.news[1];
    assert_eq!(n.text, "translated");
    assert_eq!(n.date.as_deref(), Some("01/05/2012 05:30"));
    assert_eq!(
        n.picture,
        Some(("ui\\ui_iconsTotal".into(), Some([1.0, 2.0, 3.0, 4.0])))
    );
    // `news` 2.3's example: three lines, 10 + 3t.
    let long = "a".repeat(100);
    add_news(&mut r.window, &news, &long, START);
    r.frame(START);
    let s = state(&r.window);
    assert_eq!(s.news[0].text, long, "rebuilt at the next update");
    assert_eq!(s.news[0].height, 10.0 + 3.0 * 20.0);
    assert_eq!(s.news[2].date.as_deref(), Some("01/05/2012 05:30"));
    assert_eq!(s.news[3].text, "n59");
    assert_eq!(s.news[3].date.as_deref(), Some("01/05/2012 06:29"));
    // One line: the image's bottom, 40.
    assert_eq!(s.news[3].height, 40.0);
}

/// 6.1–6.3: news and articles set the flags; the marks draw "updated"
/// for the diary tab's flag or the button's own; the views clear them.
#[test]
fn the_new_content_marks() {
    let (mut r, news) = open(&[]);
    let s = state(&r.window);
    assert_eq!(s.marks, [false, false]);
    assert_eq!(s.filter_marks, [[131.0, 133.0], [236.0, 133.0]]);
    add_news(&mut r.window, &news, "n", START);
    let s = state(&r.window);
    assert!(s.news_flag && r.window.state().tabs[DIARY_TAB].new_content);
    assert_eq!(s.marks, [true, true], "both through the diary tab's flag");
    // A journal article, then the news view: the news mark goes out.
    r.window.article_received(Some("journal"));
    let at = centre(state(&r.window).filter[1]);
    click(&mut r, at);
    let s = state(&r.window);
    assert_eq!(s.marks, [true, false]);
    assert!(!r.window.state().tabs[DIARY_TAB].new_content);
    // The journal view puts both out, and every tab's flag.
    r.window.article_received(Some("task"));
    r.window.article_received(None);
    r.window.article_received(Some("info"));
    let w = r.window.state();
    assert!(w.tabs[0].new_content && w.tabs[6].new_content && w.tabs[2].new_content);
    assert!(state(&r.window).info_flag);
    let at = centre(state(&r.window).filter[0]);
    click(&mut r, at);
    let s = state(&r.window);
    assert_eq!(s.marks, [false, false]);
    assert!(!s.news_flag && !s.journal_flag && !s.info_flag);
    assert!(r.window.state().tabs.iter().all(|t| !t.new_content));
    // An unknown type sets nothing (unestablished).
    r.window.article_received(Some("1"));
    assert!(r.window.state().tabs.iter().all(|t| !t.new_content));
}

/// pda-controls.md 7: 16 frames of 63 ms on the interface clock, frame 0
/// again once more than 1000 ms passed.
#[test]
fn the_corner_animation() {
    let (mut r, _) = open(&[]);
    r.frame(START);
    assert_eq!(state(&r.window).anim_frame, 0);
    for _ in 0..8 {
        r.frame(START);
    }
    // 8 × 16 = 128 ms: frame 2.
    assert_eq!(state(&r.window).anim_frame, 2);
    r.now += 900;
    r.frame(START);
    assert_eq!(state(&r.window).anim_frame, 0, "1044 ms passed");
}

/// `layout` 9.1, options-screens.md 4.7, 4.8: the wheel scrolls the news
/// view by a tenth of its height; the journal list a row (#2015).
#[test]
fn scrolling() {
    let (mut r, news) = open(&["memo_1", "memo_2", "gun"]);
    for i in 0..30 {
        add_news(&mut r.window, &news, &format!("n{i}"), START);
    }
    let at = centre(state(&r.window).filter[1]);
    click(&mut r, at);
    let wheel = |r: &mut Run, at: [f32; 2], up: bool| {
        r.input.handle(Event::PointerMoved { at });
        r.input.handle(Event::Wheel {
            steps: if up { -1 } else { 1 },
        });
        r.frame(START);
    };
    let view = [434.0 + 100.0, 153.0 + 100.0];
    wheel(&mut r, view, false);
    assert_eq!(state(&r.window).news_pos, 42);
    wheel(&mut r, view, true);
    assert_eq!(state(&r.window).news_pos, 0);
    // The journal's rows fit: nothing to scroll.
    let at = centre(state(&r.window).filter[0]);
    click(&mut r, at);
    wheel(&mut r, [200.0, 200.0], false);
    assert_eq!(state(&r.window).list_pos, 0);
}

/// Touch and the gamepad reach the filter as the mouse (#835, #856): the
/// gamepad's cursor moves to the news button and its south button presses.
#[test]
fn the_gamepad_presses_a_filter_button() {
    let (mut r, _) = open(&[]);
    let to = centre(state(&r.window).filter[1]);
    for _ in 0..600 {
        let [x, y] = r.input.cursor_ui();
        let (dx, dy) = (to[0] - x, to[1] - y);
        let d = dx.hypot(dy);
        if d < 2.0 {
            break;
        }
        for (axis, v) in [(GamepadAxis::LeftX, dx / d), (GamepadAxis::LeftY, dy / d)] {
            r.input.handle(Event::GamepadAxis {
                axis,
                value: v * 0.3,
            });
        }
        r.frame(START);
    }
    for axis in [GamepadAxis::LeftX, GamepadAxis::LeftY] {
        r.input.handle(Event::GamepadAxis { axis, value: 0.0 });
    }
    r.frame(START);
    r.input.handle(Event::GamepadButton {
        button: GamepadButton::South,
        pressed: true,
    });
    r.frame(START);
    assert_eq!(state(&r.window).view, Some(View::News));
}

/// pda-controls.md 6: a filter button's hint shows after 500 ms.
#[test]
fn a_filter_button_shows_its_hint() {
    let (mut r, _) = open(&[]);
    let at = centre(state(&r.window).filter[0]);
    r.input.handle(Event::PointerMoved { at });
    for _ in 0..40 {
        r.frame(START);
    }
    let hint = r.window.state().hint.unwrap();
    assert_eq!(hint.text, "pda_btn_journal_hint");
}
