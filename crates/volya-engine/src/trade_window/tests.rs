// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The window on layouts with the spec's values (trade-window.md 1–6, 13):
//! the rectangles, the pictures at their sizes, the drawing order, the
//! set-up, showing and hiding.

use super::layout::{Layout, Placed};
use super::*;
use crate::fixture;
use crate::talk_window::tests::{TRADE_CHARACTER, hero, wolf};
use volya_engine_formats::ui::ColorDefs;
use volya_engine_formats::xml;

/// `trade.xml` with the values of trade-window.md 2–6, its top elements
/// in the file's order (c1 D1–D5). The captions' phrases are left out:
/// what they show is TR-2's and PS-9's.
pub(crate) const TRADE: &str = r#"<window>
<static_icon x="27" y="22" width="200" height="218"><texture>ui_charinfo_left</texture><texture_offset x="-11" y="0"/></static_icon>
<static_icon x="800" y="22" width="200" height="218"><texture>ui_charinfo_right</texture></static_icon>
<main x="0" y="0" width="1024" height="768"/>
<top_background x="0" y="0" width="1024" height="128"><texture>ui\ui_top_background</texture></top_background>
<bottom_background x="0" y="736" width="1024" height="32"><texture>ui\ui_bottom_background</texture></bottom_background>
<button x="350" y="705" width="157" height="48" highlight_text="1" hR="255" hG="255" hB="255"><texture>ui_button_main01</texture>
<text font="graffiti22" r="238" g="153" b="26" align="c">ui_st_trade</text></button>
<button x="570" y="705" width="157" height="48" highlight_text="1" hR="255" hG="255" hB="255"><texture>ui_button_main01</texture>
<text font="graffiti22" r="238" g="153" b="26" align="c">ui_st_leave</text></button>
<our_bag_static x="20" y="270" width="290" height="450"><texture>ui\ui_dg_inventory_exchange_trade</texture></our_bag_static>
<our_money_static x="0" y="-17" width="119" height="46"><texture>ui_hud_frame_moneyNumber</texture>
<text font="graffiti22" r="238" g="155" b="23" align="c" y="10"/></our_money_static>
<dragdrop_list x="29" y="37" width="266" height="410"/>
<others_bag_static x="705" y="270" width="305" height="455"><texture width="305" height="455" mirror="h">ui\ui_dg_inventory_exchange_trade</texture></others_bag_static>
<other_money_static x="168" y="-17" width="119" height="46"><texture>ui_hud_frame_moneyNumber</texture>
<text font="graffiti22" r="238" g="155" b="23" align="c" y="10"/></other_money_static>
<dragdrop_list x="18" y="35" width="262" height="410"/>
<static x="338" y="260" width="347" height="212"><texture>ui\ui_trade_list_back</texture></static>
<dragdrop_list x="31" y="37" width="303" height="164"/>
<static x="338" y="480" width="347" height="212"><texture>ui\ui_trade_list_back</texture></static>
<dragdrop_list x="31" y="37" width="303" height="164"/>
<desc_frame_window x="350" y="22" width="320" height="230"><texture>ui_frame_03</texture></desc_frame_window>
<desc_static x="225" y="22" width="507" height="232"><texture>ui_hud_frame_buyM</texture></desc_static>
<price_mt_static x="35" y="10" width="347" height="40"/>
</window>"#;

/// `trade_16.xml`: `trade.xml` with the differences of trade-window.md 13.
fn trade_16() -> String {
    let swaps = [
        (
            r#"<static_icon x="27" y="22" width="200" height="218">"#,
            r#"<static_icon x="27" y="22" width="150" height="220" stretch="1">"#,
        ),
        (
            r#"<static_icon x="800" y="22" width="200" height="218">"#,
            r#"<static_icon x="850" y="22" width="150" height="220" stretch="1">"#,
        ),
        (r#"<button x="350""#, r#"<button x="360""#),
        (
            r#"<our_bag_static x="20" y="270" width="290" height="450"><texture>"#,
            r#"<our_bag_static x="15" y="270" width="333" height="450" stretch="1"><texture width="305" height="455">"#,
        ),
        (
            r#"<others_bag_static x="705" y="270" width="305" height="455">"#,
            r#"<others_bag_static x="680" y="270" width="333" height="455" stretch="1">"#,
        ),
        (
            r#"<dragdrop_list x="29" y="37" width="266""#,
            r#"<dragdrop_list x="29" y="37" width="296""#,
        ),
        (
            r#"<dragdrop_list x="18" y="35" width="262""#,
            r#"<dragdrop_list x="29" y="35" width="296""#,
        ),
        (
            r#"<static x="338" y="260" width="347" height="212"><texture>"#,
            r#"<static x="350" y="260" width="333" height="212" stretch="1"><texture width="350" height="210">"#,
        ),
        (
            r#"<static x="338" y="480" width="347" height="212"><texture>"#,
            r#"<static x="350" y="480" width="333" height="212" stretch="1"><texture width="350" height="210">"#,
        ),
        (r#"width="303""#, r#"width="296""#),
        (
            r#"<desc_static x="225" y="22" width="507" height="232">"#,
            r#"<desc_static x="258" y="22" width="507" height="232" stretch="1">"#,
        ),
    ];
    let mut s = TRADE.to_owned();
    for (a, b) in swaps {
        assert!(s.contains(a), "{a}");
        s = s.replace(a, b);
    }
    s
}

fn doc(text: &str) -> xml::Document {
    xml::parse(text.as_bytes()).unwrap()
}

pub(crate) fn layout_of(trade: &str) -> Layout {
    Layout::read(
        &doc(trade),
        &doc(TRADE_CHARACTER),
        &doc(crate::pda_window::map_tests::SCROLL),
        &ColorDefs::default(),
    )
    .unwrap()
}

fn rect4(r: Rect) -> [f32; 4] {
    [r.x, r.y, r.width, r.height]
}

/// 2, 4, 5: every element at the table's absolute rectangle, whatever its
/// order in the file; the panels' elements relative to the picture
/// elements.
#[test]
fn the_elements_stand_at_the_tables_rectangles() {
    let l = layout_of(TRADE);
    assert_eq!(rect4(l.window), [0.0, 0.0, 1024.0, 768.0]);
    assert_eq!(rect4(l.top_background.rect), [0.0, 0.0, 1024.0, 128.0]);
    assert_eq!(rect4(l.bottom_background.rect), [0.0, 736.0, 1024.0, 32.0]);
    let r = |p: &[Placed; 2]| p.each_ref().map(|p| rect4(p.rect));
    assert_eq!(
        r(&l.icons),
        [[27.0, 22.0, 200.0, 218.0], [800.0, 22.0, 200.0, 218.0]]
    );
    assert_eq!(rect4(l.panels[0].rect), [27.0, 22.0, 200.0, 218.0]);
    assert_eq!(rect4(l.panels[1].rect), [800.0, 22.0, 200.0, 218.0]);
    assert_eq!(
        r(&l.bags),
        [[20.0, 270.0, 290.0, 450.0], [705.0, 270.0, 305.0, 455.0]]
    );
    assert_eq!(
        r(&l.money),
        [[20.0, 253.0, 119.0, 46.0], [873.0, 253.0, 119.0, 46.0]]
    );
    assert_eq!(
        r(&l.offers),
        [[338.0, 260.0, 347.0, 212.0], [338.0, 480.0, 347.0, 212.0]]
    );
    assert_eq!(
        l.captions.map(rect4),
        [[373.0, 270.0, 347.0, 40.0], [373.0, 490.0, 347.0, 40.0]]
    );
    assert_eq!(
        l.lists.map(rect4),
        [
            [49.0, 307.0, 266.0, 410.0],
            [723.0, 305.0, 262.0, 410.0],
            [369.0, 297.0, 303.0, 164.0],
            [369.0, 517.0, 303.0, 164.0]
        ]
    );
    assert_eq!(rect4(l.description.rect), [225.0, 22.0, 507.0, 232.0]);
    assert_eq!(
        r(&l.buttons),
        [[350.0, 705.0, 157.0, 48.0], [570.0, 705.0, 157.0, 48.0]]
    );
    let at = |p: &Option<Placed>| {
        let r = p.as_ref().unwrap().rect;
        [r.x, r.y]
    };
    for (p, x) in [(&l.panels[0], 27.0), (&l.panels[1], 800.0)] {
        assert_eq!(at(&p.icon), [x + 18.0, 57.0]);
        assert_eq!(at(&p.name), [x + 23.0, 29.0]);
        assert_eq!(at(&p.rank), [x + 23.0, 172.0]);
        assert_eq!(at(&p.community), [x + 23.0, 186.0]);
        assert_eq!(at(&p.relation), [x + 23.0, 199.0]);
    }
    let (textures, strings) = l.references();
    assert_eq!(strings, ["ui_st_leave", "ui_st_trade"]);
    for id in [
        "ui\\ui_dg_inventory_exchange_trade",
        "ui\\ui_trade_list_back",
        "ui_hud_frame_moneyNumber",
        "ui_hud_frame_buyM",
        "ui_charinfo_left",
        "ui_button_main01_t",
    ] {
        assert!(textures.iter().any(|t| t == id), "{id}: {textures:?}");
    }
    // 6: `desc_frame_window` is not read.
    assert!(!textures.iter().any(|t| t == "ui_frame_03"));
}

/// 13: the wide-screen layout.
#[test]
fn the_wide_layout() {
    let l = layout_of(&trade_16());
    let r = |p: &[Placed; 2]| p.each_ref().map(|p| rect4(p.rect));
    assert_eq!(
        r(&l.icons),
        [[27.0, 22.0, 150.0, 220.0], [850.0, 22.0, 150.0, 220.0]]
    );
    assert_eq!(rect4(l.panels[1].rect), [850.0, 22.0, 150.0, 220.0]);
    assert!(l.icons[0].desc.stretch && l.description.desc.stretch);
    assert_eq!(rect4(l.buttons[0].rect), [360.0, 705.0, 157.0, 48.0]);
    assert_eq!(rect4(l.buttons[1].rect), [570.0, 705.0, 157.0, 48.0]);
    assert_eq!(
        r(&l.money),
        [[15.0, 253.0, 119.0, 46.0], [848.0, 253.0, 119.0, 46.0]]
    );
    assert_eq!(
        l.captions.map(|c| [c.x, c.y]),
        [[385.0, 270.0], [385.0, 490.0]]
    );
    assert_eq!(
        l.lists.map(|c| [c.x, c.y, c.width]),
        [
            [44.0, 307.0, 296.0],
            [709.0, 305.0, 296.0],
            [381.0, 297.0, 296.0],
            [381.0, 517.0, 296.0]
        ]
    );
    assert_eq!(rect4(l.description.rect), [258.0, 22.0, 507.0, 232.0]);
}

/// The layers of a drawing, in order, deduplicated.
fn layers(s: &Scene) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for sp in &s.sprites {
        if out.last() != Some(&sp.layer) {
            out.push(sp.layer.clone());
        }
    }
    out
}

/// The first part of `layer` as [left, top, right, bottom] in units at
/// 1024 × 768.
fn bounds(s: &Scene, layer: &str) -> [f32; 4] {
    let sp = (s.sprites.iter()).find(|sp| sp.layer == layer);
    sp.unwrap_or_else(|| panic!("{layer}"))
        .bounds()
        .map(|v| v + 0.5)
}

/// 1, 2, 3, 5: hidden at first; shown, the children in attachment order
/// (each picture with its panel, each bag with its money static, the
/// buttons last); the pictures at their pixel sizes, the partner's bag
/// its texture rectangle, not mirrored.
#[test]
fn the_window_draws_its_children_in_order() {
    let tree = fixture::tree();
    let data = fixture::data(&tree);
    let mut assets = fixture::assets();
    let res = Resolution::new(1024, 768);
    let mut w = TradeWindow::load(&tree, &data, res).unwrap();
    let mut ctx = Ctx {
        tree: &tree,
        data: &data,
        assets: &mut assets,
        resolution: res,
        surface: crate::draw::Surface::screen(res),
        clock_ms: 0,
    };
    let mut s = Scene::new(res);
    w.draw(&mut ctx, &mut s).unwrap();
    assert!(s.sprites.is_empty(), "1: hidden");
    w.set_up(&data, &hero(), &wolf(), [0, 7]);
    w.show();
    w.draw(&mut ctx, &mut s).unwrap();
    let order = layers(&s);
    let expected = [
        "trade top_background",
        "trade bottom_background",
        "trade left static_icon",
        "trade left panel icon",
        "trade left panel name text",
        "trade right static_icon",
        "trade right panel name text",
        "trade our_bag_static",
        "trade our money_static",
        "trade others_bag_static",
        "trade others money_static",
        "trade static 0",
        "trade static 1",
        "trade desc_static",
        "trade button 0",
        "trade button 0 text",
        "trade button 1",
        "trade button 1 text",
    ];
    let shown: Vec<&str> = (order.iter())
        .map(String::as_str)
        .filter(|l| expected.contains(l))
        .collect();
    assert_eq!(shown, expected, "{order:?}");
    assert_eq!(bounds(&s, "trade top_background"), [0.0, 0.0, 1024.0, 32.0]);
    assert_eq!(
        bounds(&s, "trade left static_icon"),
        [16.0, 22.0, 226.0, 240.0]
    );
    assert_eq!(
        bounds(&s, "trade right static_icon"),
        [800.0, 22.0, 1011.0, 240.0]
    );
    assert_eq!(
        bounds(&s, "trade our_bag_static"),
        [20.0, 270.0, 532.0, 782.0]
    );
    assert_eq!(
        bounds(&s, "trade others_bag_static"),
        [705.0, 270.0, 1010.0, 725.0]
    );
    let others = (s.sprites.iter())
        .find(|sp| sp.layer == "trade others_bag_static")
        .unwrap();
    let mine = (s.sprites.iter())
        .find(|sp| sp.layer == "trade our_bag_static")
        .unwrap();
    assert_eq!(
        others.uv_min, mine.uv_min,
        "the same top-left, not mirrored"
    );
    assert!(others.uv_max[0] > others.uv_min[0], "not mirrored");
    assert_eq!(
        bounds(&s, "trade our money_static"),
        [20.0, 253.0, 139.0, 299.0]
    );
    assert_eq!(
        bounds(&s, "trade others money_static"),
        [873.0, 253.0, 992.0, 299.0]
    );
    assert_eq!(bounds(&s, "trade static 1"), [338.0, 480.0, 850.0, 736.0]);
    assert_eq!(bounds(&s, "trade desc_static"), [225.0, 22.0, 799.0, 254.0]);
    assert_eq!(bounds(&s, "trade button 1"), [570.0, 705.0, 727.0, 753.0]);
    w.hide();
    let mut s = Scene::new(res);
    w.draw(&mut ctx, &mut s).unwrap();
    assert!(s.sprites.is_empty(), "9.3: hidden");
}

/// 4, 7.2, 7.3, 9.3: the set-up fills the panels and the partner's
/// caption; hiding reports whether trading had started, once.
#[test]
fn set_up_show_and_hide() {
    let tree = fixture::tree();
    let data = fixture::data(&tree);
    let mut w = TradeWindow::new(layout_of(TRADE));
    assert_eq!(w.button_rect(LEAVE_BUTTON), None, "hidden");
    w.set_up(&data, &hero(), &wolf(), [0, 7]);
    w.show();
    let s = w.state();
    assert!(s.shown && !s.trading);
    assert_eq!(s.trades, Some([0, 7]));
    assert_eq!(s.partner_caption.as_deref(), Some("Рюкзак"));
    assert_eq!(s.panels[0].name.as_deref(), Some("Hero"));
    assert_eq!(s.panels[1].name.as_deref(), Some("Wolf"));
    assert_eq!(
        w.button_rect(LEAVE_BUTTON).map(rect4),
        Some([570.0, 705.0, 157.0, 48.0])
    );
    assert!(!w.hide(), "no trading started");
    w.show();
    w.set_trading();
    assert!(w.hide());
    assert!(!w.hide(), "stopped once");
    // 4: the panels' refresh, as the talk window's: the player
    // character's relation hidden.
    w.update(&data, 1, &|_| {
        Some(Standing {
            relation: 0,
            relation_name: "friend".into(),
            health: 1.0,
        })
    });
    let s = w.state();
    assert!(!s.panels[0].relation_shown && s.panels[1].relation_shown);
}
