// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The statistics tab (pda-statistics.md) on a layout with the spec's
//! values (2, 4.2, 6.1) and synthetic statistics: the layout, the filling
//! with its values and created sections, selecting rows by every input
//! path, the detail rows, scrolling and the drawing order.

use super::statistics::*;
use super::tests::Run;
use super::*;
use crate::core::input::{Event, GamepadAxis, GamepadButton, MouseButton};
use crate::fixture;
use crate::script::relations::{Detail, StatisticsSection};
use crate::talk_window::Measure;
use volya_engine_formats::ui::ColorDefs;
use volya_engine_formats::xml;

/// A `master_part` counter row of 4.2 with id `id` and caption `key`.
fn counter(id: &str, key: &str) -> String {
    format!(
        r#"<master_part id="{id}" x="0" y="0" width="250" height="25">
<text_1 x="0" y="0" width="200" height="20" highlight_text="1" hR="255" hG="255" hB="255"><text font="letterica18" r="170" g="170" b="170" a="160">{key}</text></text_1>
<text_2 x="210" y="0" width="25" height="20"><text font="letterica18" align="r" a="200"/></text_2>
<auto><auto_static x="0" y="20" width="250" height="3" stretch="1"><texture>ui_string_01_back</texture></auto_static></auto>
</master_part>"#
    )
}

const FOO_ROW: &str = r#"<master_part id="foo" x="0" y="0" width="250" height="55">
<text_1 x="0" y="20" width="200" height="20"><text font="letterica25" r="230" g="230" b="200" a="230">st_pda_statistic_score</text></text_1>
<text_2 x="0" y="0" width="0" height="0"/></master_part>"#;

const TOTAL_ROW: &str = r#"<master_part id="total" x="0" y="0" width="250" height="45">
<text_1 x="0" y="20" width="200" height="20"><text font="letterica18" r="180" g="180" b="180" a="230">st_pda_total</text></text_1>
<text_2 x="210" y="20" width="25" height="20"><text font="letterica18" align="r" a="200"/></text_2></master_part>"#;

const DETAIL_ROW: &str = r#"<detail_part_def x="0" y="0" width="390" height="25">
<text_0 x="0" y="0" width="20" height="20"><text font="letterica18" a="200"/></text_0>
<text_1 x="30" y="0" width="270" height="20" complex_mode="1"><text font="letterica18" a="200"/></text_1>
<text_2 x="290" y="0" width="30" height="20"><text font="letterica16" align="r" a="200"/></text_2>
<text_3 x="330" y="0" width="60" height="20"><text font="letterica18" align="r" a="200"/></text_3>
<auto><auto_static x="0" y="0" width="390" height="3" stretch="1"><texture>ui_string_01_back</texture></auto_static></auto>
</detail_part_def>"#;

/// `actor_statistic.xml` with the elements of 2 around `rows`.
fn statistic(rows: &str) -> String {
    format!(
        r#"<w>
<main_wnd x="110" y="90" width="761" height="455"/>
<list x="0" y="0" width="1" height="1"/>
<chicon_frame_window x="0" y="0" width="298" height="475"><texture>ui_pda_frame_sub</texture></chicon_frame_window>
<chicon_frame_line x="8" y="16" width="284" height="27"><texture>ui_string_01</texture>
<title x="15" y="1" width="250" height="27"><text font="letterica25" r="225" g="225" b="250"/></title></chicon_frame_line>
<a_static x="250" y="0" width="32" height="32" frames="16" duration="1000" columns="8" frame_width="32" frame_height="32" cyclic="1" autoplay="1"><texture>ui_string_01_b</texture></a_static>
<character_info x="26" y="58" width="236" height="120"/>
<master_list x="15" y="200" width="280" height="262" can_select="1" always_show_scroll="0" scroll_profile="pda"/>
<info_frame_window x="313" y="0" width="448" height="475"><texture>ui_pda_frame2</texture></info_frame_window>
<info_frame_line x="8" y="17" width="434" height="21"><texture>ui_string_01</texture>
<title x="10" y="1" width="435" height="18"><text font="letterica16">st_pda_detail_info</text></title></info_frame_line>
<detail_list x="20" y="80" width="423" height="380" always_show_scroll="0" scroll_profile="pda"/>
<right_auto_static x="5" y="190" width="280" height="3"><texture>ui_string_01_b</texture></right_auto_static>
<left_auto_static x="10" y="60" width="420" height="3"><texture>ui_string_01_b</texture></left_auto_static>
<actor_stats_wnd>{rows}{DETAIL_ROW}</actor_stats_wnd>
</w>"#
    )
}

/// The shipped rows of 4.2.
pub(crate) fn shipped() -> String {
    statistic(&format!(
        "{FOO_ROW}{}{}{}{TOTAL_ROW}",
        counter("stalkerkills", "st_pda_stalker_kills"),
        counter("monsterkills", "st_pda_monster_kills"),
        counter("quests", "st_pda_quest_complete"),
    ))
}

/// `pda_dialog_character.xml` of 3.2.
pub(crate) const PANEL: &str = r#"<w>
<icon_static x="0" y="0" width="165" height="108"/>
<rank_static x="165" y="15" width="70" height="15"><text font="letterica16"/></rank_static>
<rank_caption x="165" y="0" width="70" height="15"><text font="letterica16">ui_st_rank</text></rank_caption>
<community_static x="165" y="59" width="70" height="15"><text font="letterica16"/></community_static>
<community_caption x="165" y="44" width="70" height="15"><text font="letterica16">ui_st_community</text></community_caption>
<reputation_static x="165" y="104" width="70" height="15"><text font="letterica16"/></reputation_static>
<reputation_caption x="165" y="90" width="70" height="15"><text font="letterica16">ui_st_reputation</text></reputation_caption>
</w>"#;

/// The background's top-left (pda-window.md 2.1).
const ORIGIN: Rect = Rect::new(3.0, 20.0, 891.0, 643.0);

/// Texts 20 units a line, wrapped at 10 units a byte in complex mode.
fn measure() -> Measure {
    Box::new(|_, text, width, complex| {
        let per_line = ((width / 10.0) as usize).max(1);
        let lines = if complex {
            text.len().div_ceil(per_line).max(1)
        } else {
            1
        };
        20.0 * lines as f32
    })
}

fn layout_of(xml_text: &str) -> StatisticsLayout {
    let doc = xml::parse(xml_text.as_bytes()).unwrap();
    let panel = xml::parse(PANEL.as_bytes()).unwrap();
    let scroll = xml::parse(super::map_tests::SCROLL.as_bytes()).unwrap();
    StatisticsLayout::read(doc, &panel, &scroll, &ColorDefs::default(), ORIGIN).unwrap()
}

fn tab_of(xml_text: &str) -> StatisticsWindow {
    StatisticsWindow::new(layout_of(xml_text), measure())
}

fn player() -> crate::talk_window::Character {
    crate::talk_window::Character {
        id: 0,
        name: "Меченый".to_owned(),
        rank: "novice".to_owned(),
        community: "actor".to_owned(),
        reputation: "neutral".to_owned(),
        icon: None,
    }
}

fn detail(key: &str, count: i32, points: i32, text: &str) -> Detail {
    Detail {
        key: key.as_bytes().to_vec(),
        count,
        points,
        text: text.as_bytes().to_vec(),
    }
}

fn section(key: &str, details: Vec<Detail>) -> StatisticsSection {
    StatisticsSection {
        key: key.as_bytes().to_vec(),
        details,
    }
}

/// 11's example: one section, `stalkerkills`, with two details.
fn example() -> Vec<StatisticsSection> {
    vec![section(
        "stalkerkills",
        vec![
            detail("bandit_novice", 2, 10, ""),
            detail("dolg_experienced", 1, 20, ""),
        ],
    )]
}

fn serve(w: &mut StatisticsWindow, sections: &mut Vec<StatisticsSection>) -> io::Result<()> {
    let tree = fixture::tree();
    let data = fixture::data(&tree);
    w.serve(
        &data,
        &mut StatisticsPlayer {
            character: player(),
            sections,
        },
    )
}

fn keys(sections: &[StatisticsSection]) -> Vec<String> {
    sections
        .iter()
        .map(|s| String::from_utf8(s.key.clone()).unwrap())
        .collect()
}

/// 2: the tab at (113, 110); the lists, the panel and the lines under
/// their frames.
#[test]
fn the_elements_are_placed_under_their_parents() {
    let l = layout_of(&shipped());
    assert_eq!((l.tab.x, l.tab.y), (113.0, 110.0));
    assert_eq!((l.master_list.rect.x, l.master_list.rect.y), (128.0, 310.0));
    assert_eq!(
        (l.character_info.rect.x, l.character_info.rect.y),
        (139.0, 168.0)
    );
    assert_eq!((l.detail_list.rect.x, l.detail_list.rect.y), (446.0, 190.0));
    assert_eq!((l.chicon_line.rect.x, l.chicon_line.rect.y), (121.0, 126.0));
    assert_eq!((l.anim.rect.x, l.anim.rect.y), (371.0, 126.0));
    // 3.2: the panel sized to `character_info`.
    assert_eq!(l.panel.rect, Rect::new(139.0, 168.0, 236.0, 120.0));
    let rank = l.panel.rank.as_ref().unwrap().rect;
    assert_eq!((rank.x, rank.y), (304.0, 183.0));
    assert_eq!(
        (l.right_auto[0].rect.x, l.right_auto[0].rect.y),
        (118.0, 300.0)
    );
    assert_eq!(
        (l.left_auto[0].rect.x, l.left_auto[0].rect.y),
        (436.0, 170.0)
    );
}

/// 3, 4, 6, 7, 11: the filling fills the panel and the name, builds the
/// master list with its values (creating the counters' sections in order,
/// none for `total`), selects the second row and builds its detail list.
#[test]
fn filling_builds_the_lists_from_the_statistics() {
    let mut w = tab_of(&shipped());
    let mut sections = example();
    w.show();
    assert!(w.pending());
    serve(&mut w, &mut sections).unwrap();
    assert!(!w.pending());
    assert_eq!(
        keys(&sections),
        ["stalkerkills", "monsterkills", "quests"],
        "created in order, none for total"
    );
    let s = w.state();
    assert_eq!(s.name.as_deref(), Some("Меченый"));
    assert_eq!(s.rank.as_deref(), Some("novice"));
    assert_eq!(s.reputation.as_deref(), Some("neutral"));
    let values: Vec<(&str, &str, bool)> = (s.rows.iter())
        .map(|r| (r.id.as_str(), r.value.as_str(), r.selected))
        .collect();
    assert_eq!(
        values,
        [
            ("foo", "", false),
            ("stalkerkills", "40", true),
            ("monsterkills", "0", false),
            ("quests", "0", false),
            ("total", "40", false),
        ]
    );
    // Rows at y 0, 55, 80, 105, 130 of the list; 4.3: the selected
    // caption opaque, the others at their alpha.
    let ys: Vec<f32> = s.rows.iter().map(|r| r.at[1] - 310.0).collect();
    assert_eq!(ys, [0.0, 55.0, 80.0, 105.0, 130.0]);
    let alphas: Vec<u8> = s.rows.iter().map(|r| r.alpha).collect();
    assert_eq!(alphas, [230, 255, 160, 160, 230]);
    assert_eq!(
        s.detail_title.as_deref(),
        Some("st_detail_list_for_stalkerkills")
    );
    let d: Vec<_> = s.details.iter().map(|d| (d.texts.clone(), d.at)).collect();
    let t = |a: &str, b: &str, c: &str, e: &str| [a, b, c, e].map(str::to_owned);
    assert_eq!(
        d,
        [
            (t("0.", "bandit_novice", "x2", "10"), [446.0, 190.0]),
            (t("1.", "dolg_experienced", "x1", "20"), [446.0, 215.0]),
        ]
    );
}

/// 4.1 step 3, 6 step 5, 7: a detail with a text shows it in place of the
/// count with an empty last column; its section's value is empty and it is
/// left out of the total; a section summing to −1 likewise; sections
/// without a row count.
#[test]
fn a_detail_text_empties_the_value_and_leaves_the_total() {
    let mut w = tab_of(&shipped());
    let mut sections = vec![
        section(
            "stalkerkills",
            vec![detail("a", 1, 5, ""), detail("b", 3, 2, "note")],
        ),
        section("monsterkills", vec![detail("c", 1, -1, "")]),
        section("artefacts", vec![detail("d", 2, 7, "")]),
    ];
    w.show();
    serve(&mut w, &mut sections).unwrap();
    let s = w.state();
    let values: Vec<&str> = s.rows.iter().map(|r| r.value.as_str()).collect();
    assert_eq!(values, ["", "", "", "0", "14"]);
    assert_eq!(
        s.details[1].texts,
        ["1.", "b", "note", ""].map(str::to_owned)
    );
}

/// 7: no section counted, the total is empty; with fewer than two rows
/// nothing is selected (unestablished, believed).
#[test]
fn without_a_counted_section_the_total_is_empty() {
    let mut w = tab_of(&statistic(TOTAL_ROW));
    let mut sections = vec![section("x", vec![detail("a", 1, 1, "t")])];
    w.show();
    serve(&mut w, &mut sections).unwrap();
    let s = w.state();
    assert_eq!(s.rows[0].value, "");
    assert!(!s.rows[0].selected);
    assert_eq!(s.detail_title, None);
    assert_eq!(keys(&sections), ["x"]);
}

/// 6: the caption laid out at its width; a taller one makes its row
/// taller (its y + its height + 3); the rows follow each other.
#[test]
fn a_wrapped_caption_makes_its_row_taller() {
    let mut w = tab_of(&shipped());
    // 27 bytes a line at 270 units: 60 bytes take three lines, 60 units.
    let long = "k".repeat(60);
    let mut sections = vec![section(
        "stalkerkills",
        vec![detail(&long, 1, 1, ""), detail("short", 1, 1, "")],
    )];
    w.show();
    serve(&mut w, &mut sections).unwrap();
    let s = w.state();
    assert_eq!(s.details[0].height, 63.0);
    assert_eq!(s.details[1].height, 25.0);
    assert_eq!(s.details[1].at[1], 190.0 + 63.0);
}

/// A row without `text_1` or `text_2` fails a check (4.1).
#[test]
fn a_row_without_its_texts_fails() {
    let rows = r#"<master_part id="a" width="250" height="25"><text_1/></master_part>"#;
    let mut w = tab_of(&statistic(rows));
    w.show();
    let e = serve(&mut w, &mut Vec::new()).unwrap_err();
    assert!(e.to_string().contains("XML node not found"), "{e}");
}

/// The window's run with the tab open and served.
fn opened(sections: &mut Vec<StatisticsSection>) -> Run {
    let mut r = Run::new();
    r.window = super::tests::window().with_statistics(tab_of(&shipped()));
    r.window.switch_to(STATISTICS_TAB);
    r.window.open([0.0, 0.0]);
    serve_window(&mut r, sections);
    r
}

fn serve_window(r: &mut Run, sections: &mut Vec<StatisticsSection>) {
    let data = fixture::data(&r.tree);
    r.window
        .serve_statistics(
            &data,
            &mut StatisticsPlayer {
                character: player(),
                sections,
            },
        )
        .unwrap();
}

fn stats(r: &Run) -> StatisticsState {
    r.window.state().statistics.unwrap()
}

/// The centre of master row `i`.
fn row_centre(r: &Run, i: usize) -> [f32; 2] {
    let row = &stats(r).rows[i];
    [row.at[0] + 100.0, row.at[1] + row.size[1] / 2.0]
}

/// 5: a left press on a row selects it and builds its detail list; a press
/// on `total` or one counted as a double click does nothing; a press on
/// `foo` creates its section and shows its caption id.
#[test]
fn a_press_on_a_row_selects_it() {
    let mut sections = example();
    let mut r = opened(&mut sections);
    let at = row_centre(&r, 2);
    r.click(at, 1000.0);
    r.frame(0);
    assert!(r.window.statistics_pending());
    serve_window(&mut r, &mut sections);
    let s = stats(&r);
    let selected: Vec<bool> = s.rows.iter().map(|r| r.selected).collect();
    assert_eq!(selected, [false, false, true, false, false]);
    assert_eq!(s.rows[1].alpha, 160);
    assert_eq!(
        s.detail_title.as_deref(),
        Some("st_detail_list_for_monsterkills")
    );
    assert!(s.details.is_empty());
    // `total`: nothing.
    let at = row_centre(&r, 4);
    r.click(at, 5000.0);
    r.frame(0);
    assert!(!r.window.statistics_pending());
    // A second press within 250 ms is a double click: nothing.
    let at = row_centre(&r, 0);
    r.click(at, 5100.0);
    r.frame(0);
    assert!(!r.window.statistics_pending());
    r.click(at, 9000.0);
    r.frame(0);
    serve_window(&mut r, &mut sections);
    let s = stats(&r);
    assert!(s.rows[0].selected);
    assert_eq!(s.rows[0].alpha, 255);
    assert_eq!(s.detail_title.as_deref(), Some("st_detail_list_for_foo"));
    assert_eq!(
        keys(&sections),
        ["stalkerkills", "monsterkills", "quests", "foo"]
    );
}

/// The gamepad (and touch's Click, the same south button) moves the
/// cursor to a row and selects it (#835, #856).
#[test]
fn the_gamepad_selects_a_row() {
    let mut sections = example();
    let mut r = opened(&mut sections);
    let to = row_centre(&r, 3);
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
    r.input.handle(Event::GamepadButton {
        button: GamepadButton::South,
        pressed: true,
    });
    r.frame(0);
    serve_window(&mut r, &mut sections);
    assert!(stats(&r).rows[3].selected);
}

/// 3.1: shown again, the tab is filled again (new values); hidden it
/// changes nothing.
#[test]
fn each_showing_fills_it_again() {
    let mut sections = example();
    let mut r = opened(&mut sections);
    sections[0].details.push(detail("x", 1, 1, ""));
    r.window.switch_to(0);
    assert!(!r.window.statistics_pending());
    assert_eq!(stats(&r).rows[1].value, "40", "hidden: unchanged");
    r.window.switch_to(STATISTICS_TAB);
    serve_window(&mut r, &mut sections);
    assert_eq!(stats(&r).rows[1].value, "41");
    assert_eq!(stats(&r).details.len(), 3);
}

/// options-screens.md 4.7, 4.8: the wheel over the detail list scrolls it
/// when its rows overflow, a drag over it too; a list that fits does not.
#[test]
fn the_lists_scroll_by_the_wheel_and_a_drag() {
    let details = (0..30)
        .map(|i| detail(&format!("k{i}"), 1, 1, ""))
        .collect();
    let mut sections = vec![section("stalkerkills", details)];
    let mut r = opened(&mut sections);
    let at = [600.0, 300.0];
    r.input.handle(Event::PointerMoved { at });
    r.input.handle(Event::Wheel { steps: 1 });
    r.frame(0);
    assert_eq!(stats(&r).detail_scroll, 38, "a step of a tenth of 380");
    let master = row_centre(&r, 2);
    r.input.handle(Event::PointerMoved { at: master });
    r.input.handle(Event::Wheel { steps: 1 });
    r.frame(0);
    assert_eq!(stats(&r).master_scroll, 0, "the master list fits");
    // A drag up by 50 over the detail list.
    r.input.handle(Event::PointerMoved { at });
    r.input.handle(Event::PointerButton {
        at: Some(at),
        button: MouseButton::Left,
        pressed: true,
        time: 20_000.0,
    });
    r.frame(0);
    r.input.handle(Event::PointerMoved {
        at: [at[0], at[1] - 50.0],
    });
    r.frame(0);
    assert_eq!(stats(&r).detail_scroll, 88);
    assert_eq!(stats(&r).details[0].at[1], 190.0 - 88.0);
}

/// 2: drawn in the attachment order: the left frame, its line and title,
/// the animation, the master rows, the panel, then the right frame and
/// its detail rows; the selected caption opaque.
#[test]
fn the_tab_draws_in_its_attachment_order() {
    let tree = fixture::tree();
    let data = fixture::data(&tree);
    let mut assets = fixture::assets();
    let res = Resolution::new(1024, 768);
    let mut w = tab_of(&shipped());
    w.show();
    let mut sections = example();
    w.serve(
        &data,
        &mut StatisticsPlayer {
            character: player(),
            sections: &mut sections,
        },
    )
    .unwrap();
    let mut ctx = Ctx {
        tree: &tree,
        data: &data,
        assets: &mut assets,
        resolution: res,
        surface: crate::draw::Surface::screen(res),
        clock_ms: 0,
    };
    let mut s = Scene::new(res);
    w.draw(&mut ctx, &mut s, [0.0, 0.0]).unwrap();
    let first = |prefix: &str| {
        (s.sprites.iter())
            .position(|sp| sp.layer.starts_with(prefix))
            .unwrap_or_else(|| panic!("no {prefix}"))
    };
    let order = [
        "pda statistics chicon line title",
        "pda statistics anim",
        "pda statistics master 1 caption",
        "pda statistics master 1 value",
        "pda statistics panel rank",
        "pda statistics right auto 0",
        "pda statistics info line title",
        "pda statistics detail 0 text_0",
        "pda statistics detail 1 text_3",
        "pda statistics left auto 0",
    ]
    .map(first);
    assert!(order.windows(2).all(|p| p[0] < p[1]), "{order:?}");
    let caption = |i: usize| {
        let l = format!("pda statistics master {i} caption text");
        s.sprites.iter().find(|sp| sp.layer == l).unwrap().color
    };
    assert_eq!(caption(1).a, 255, "selected: opaque");
    assert_eq!(caption(2).a, 160);
}
