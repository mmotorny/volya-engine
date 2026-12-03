// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The trade window (docs/behavior/trade-window.md, cited by section;
//! TR-1): its layout ([`layout`]; 1, 2, 13), its pictures (3), the
//! character panels (4, the talk window's), the trade and leave buttons
//! (5), its set-up (7.2), showing (7.3) and hiding (9.3) and its update
//! (10). The talk screen holds it and switches to it
//! ([`crate::talk_window::screen`]); the characters' trades it starts and
//! stops are [`crate::core::trade`]'s.
//!
//! **The item lists** ([`lists`], trade-lists.md, TR-2): the bag lists
//! filled with what each side offers, the marks, the captions' phrases,
//! selection, double click and drag and drop between a bag list and its
//! offer, the refresh of a side whose inventory changed. **The item
//! panel** ([`item_panel`], trade-item-panel.md, TR-3) shows the selected
//! item. What the window reads of the characters comes through
//! [`TradeSides`].
//!
//! **Input.** The talk screen passes the mouse to the window
//! ([`TradeWindow::mouse`]); touch and a gamepad reach it through the
//! cursor controls, as the talk window's (the stick moves the cursor, a
//! press or the gamepad's south is the left button, held for drags, the
//! touch controls' Right-click or the gamepad's west the right one). Keys
//! act on no item (trade-lists.md 4.4).
//!
//! **The deal** (docs/behavior/trade-transfers.md, PS-9): the prices
//! ([`TradeSides::price`]), the offer totals in the captions' third
//! phrases, the money statics' texts, the item panel's price, and the
//! trade button's deal ([`TradeWindow::deal`]): the money test, the money
//! messages (kept in the HUD's custom statics and drawn by the window),
//! the items and money handed over and the callbacks.
//!
//! **What waits for other systems**: the panels' values are the
//! characters scope's (#279).

pub mod item_panel;
pub mod layout;
pub mod lists;
#[cfg(test)]
mod lists_tests;
#[cfg(test)]
pub(crate) mod tests;

use std::cell::RefCell;
use std::io;
use std::rc::Rc;

use serde::Serialize;

use crate::core::character::inventory::Inventory;
use crate::core::vfs::Vfs;
use crate::data::{GameData, encode};
use crate::draw::Ctx;
use crate::scene::Scene;
use crate::script::game_object::callbacks::ObjectEvent;
use crate::script::hud::Hud;
use crate::talk_window::{Character, Panel, PanelState, Standing, draw_panel, draw_static};
use item_panel::{ItemPanel, PanelLayout};
use layout::Layout;
use layout::Placed;
use lists::{PARTNER, PARTNER_BAG, PARTNER_OFFER, PLAYER, PLAYER_BAG, PLAYER_OFFER, TradeLists};
use lists::{Partner, counterpart, side};
use volya_engine_formats::text::layout::TextBox;
use volya_engine_formats::ui::layout::{HAlign, Rect, VAlign};
use volya_engine_formats::ui::{Color, Resolution};

/// The string key of the partner's offer caption's first phrase (7.2).
pub const PARTNER_ITEMS: &str = "ui_st_opponent_items";
/// The trade button and the leave button (5).
pub const TRADE_BUTTON: usize = 0;
pub const LEAVE_BUTTON: usize = 1;
/// Alpha of the drag picture (`inv` 5.3).
const DRAG_ALPHA: u8 = 0xAA;
/// The two money messages, statics of `ui_custom_msgs.xml`
/// (trade-transfers.md 3.2): the player character's money, the partner's.
pub const MONEY_MESSAGES: [&str; 2] = ["not_enough_money_mine", "not_enough_money_other"];
const NOT_ENOUGH_MINE: usize = 0;
const NOT_ENOUGH_OTHER: usize = 1;
/// How long a money message is pending, ms of the world clock (3.3).
const MESSAGE_MS: u64 = 2000;
/// The partner's money text with `infinitive` money (2 item 3).
const INFINITE_MONEY: &str = "---";

/// What the trade window reads of the characters (trade-lists.md 2, 3;
/// trade-item-panel.md 4).
pub trait TradeSides {
    /// Character `id`'s inventory (script API S 2.2), `None` before it is
    /// made.
    fn inventory(&self, id: u16) -> Option<Inventory>;
    /// The items character `id` offers for trade (S 3.4), in S 3.4's
    /// order.
    fn offered(&mut self, id: u16) -> io::Result<Vec<u16>>;
    /// Whether item section `section` is in character `id`'s own buy item
    /// list or the default one (script API R 5.3).
    fn buy_listed(&mut self, id: u16, section: &str) -> io::Result<bool>;
    /// The maximum weight stored in character `id`'s inventory
    /// (trade-lists.md 3.1 *M*).
    fn max_weight(&mut self, id: u16) -> io::Result<f32>;
    /// The weapon parameter functions for weapon section `section`
    /// (script API EP 2.5): rate of fire, accuracy, damage, handling.
    fn weapon_parameters(&mut self, section: &str) -> io::Result<[f32; 4]>;
    /// The price of item `item` asked of character `partner`'s trade,
    /// whose partner is the player character `player`, on the partner's
    /// side when `partner_side`, else the player character's
    /// (trade-transfers.md 1).
    fn price(
        &mut self,
        partner: u16,
        player: u16,
        item: u16,
        partner_side: bool,
    ) -> io::Result<i32>;
    /// Character `id`'s money and whether it is `infinitive` (S 6).
    fn money(&self, id: u16) -> (u32, bool);
    /// Item `item` handed over from `seller` to `buyer` at `price`
    /// (trade-transfers.md 4.1 steps 2 and 3).
    fn hand_over(&mut self, seller: u16, buyer: u16, item: u16, price: i32) -> io::Result<()>;
    /// Character `id`'s money set to its current value with event 32
    /// (trade-transfers.md 3.4).
    fn send_money(&mut self, id: u16) -> io::Result<()>;
    /// `event` raised on object `receiver` (script API O 4).
    fn raise(&mut self, receiver: u16, event: &ObjectEvent) -> io::Result<()>;
}

/// No characters: nothing offered, nothing made.
pub struct NoSides;

impl TradeSides for NoSides {
    fn inventory(&self, _: u16) -> Option<Inventory> {
        None
    }

    fn offered(&mut self, _: u16) -> io::Result<Vec<u16>> {
        Ok(Vec::new())
    }

    fn buy_listed(&mut self, _: u16, _: &str) -> io::Result<bool> {
        Ok(false)
    }

    fn max_weight(&mut self, _: u16) -> io::Result<f32> {
        Ok(0.0)
    }

    fn weapon_parameters(&mut self, _: &str) -> io::Result<[f32; 4]> {
        Ok([0.0; 4])
    }

    fn price(&mut self, _: u16, _: u16, _: u16, _: bool) -> io::Result<i32> {
        Ok(0)
    }

    fn money(&self, _: u16) -> (u32, bool) {
        (0, false)
    }

    fn hand_over(&mut self, _: u16, _: u16, _: u16, _: i32) -> io::Result<()> {
        Ok(())
    }

    fn send_money(&mut self, _: u16) -> io::Result<()> {
        Ok(())
    }

    fn raise(&mut self, _: u16, _: &ObjectEvent) -> io::Result<()> {
        Ok(())
    }
}

/// The mouse as the window takes it (trade-lists.md 9).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mouse {
    Move([f32; 2]),
    /// A press: the right button's, or the left's (`double` the second
    /// press of a double click, title-menu.md 4.4).
    Press {
        right: bool,
        double: bool,
    },
    /// The left button's release.
    Release,
    Wheel {
        up: bool,
    },
}

/// A drag (trade-lists.md 4.3, `inv` 5.3).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Drag {
    list: usize,
    item: u16,
    /// From the cursor to the cell item's top-left when it began, whole
    /// units.
    offset: [f32; 2],
}

/// The trade window.
pub struct TradeWindow {
    layout: Layout,
    panel_layout: PanelLayout,
    shown: bool,
    /// The trades set up (7.2): the player character's and the one its
    /// trade records as its partner; the characters whose items are
    /// listed (items 3, 4).
    trades: Option<[u16; 2]>,
    /// The talk partner given to the set-up, the right panel's (7.2 item
    /// 2), whose buy item lists the acceptance asks (trade-lists.md 3.1).
    talk_partner: Option<u16>,
    /// The left panel (the player character) and the right (the partner).
    panels: [Panel; 2],
    /// The partner's offer caption's first phrase (7.2).
    partner_caption: Option<String>,
    /// Trading has started (8.2) and not yet stopped (8.3).
    trading: bool,
    /// The buttons' looks (pda-controls.md 4).
    looks: [&'static str; 2],
    lists: TradeLists,
    /// Each side's items at the last set-up or update (trade-lists.md 6).
    seen: [Vec<u16>; 2],
    /// The selected cell item, by the item it shows (trade-lists.md 5.1).
    selected: Option<u16>,
    item_panel: ItemPanel,
    cursor: [f32; 2],
    left_held: bool,
    drag: Option<Drag>,
    /// The offer totals *P* and *Q* as last refreshed (trade-transfers.md
    /// 2), none before the first set-up.
    totals: Option<[i32; 2]>,
    /// The money statics' texts (2 item 3).
    money_texts: [String; 2],
    /// The money messages' statics and texts (3.3), when read.
    messages: Option<[(Placed, String); 2]>,
    /// The pending money message and its end time, ms of the world clock
    /// (3.3).
    pending: Option<(usize, u64)>,
    /// The level's HUD, whose messages the money messages are.
    hud: Option<Rc<RefCell<Hud>>>,
}

impl TradeWindow {
    /// The window of a level, its layout and its item panel's read for
    /// `resolution` (1; trade-item-panel.md 1).
    pub fn load(tree: &dyn Vfs, data: &GameData, resolution: Resolution) -> io::Result<Self> {
        let layout = Layout::load(tree, data, resolution)?;
        let panel = PanelLayout::load(tree, data, resolution, layout.description.rect)?;
        let mut w = Self::new(layout, panel);
        w.messages = Some(load_messages(tree, data, resolution)?);
        Ok(w)
    }

    /// The level's HUD, whose messages the money messages join
    /// (trade-transfers.md 3.3).
    pub fn set_hud(&mut self, hud: Rc<RefCell<Hud>>) {
        self.hud = Some(hud);
    }

    /// The window of `layout` with the item panel of `panel_layout`,
    /// hidden, with nothing set up (1).
    pub fn new(layout: Layout, panel_layout: PanelLayout) -> Self {
        Self {
            lists: TradeLists::new(layout.lists),
            layout,
            panel_layout,
            shown: false,
            trades: None,
            talk_partner: None,
            panels: Default::default(),
            partner_caption: None,
            trading: false,
            looks: ["e"; 2],
            seen: Default::default(),
            selected: None,
            item_panel: ItemPanel::default(),
            cursor: [512.0, 384.0],
            left_held: false,
            drag: None,
            totals: None,
            money_texts: Default::default(),
            messages: None,
            pending: None,
            hud: None,
        }
    }

    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    pub fn panel_layout(&self) -> &PanelLayout {
        &self.panel_layout
    }

    pub fn is_shown(&self) -> bool {
        self.shown
    }

    /// The trades set up: the player character's and its recorded
    /// partner's (7.2).
    pub fn trades(&self) -> Option<[u16; 2]> {
        self.trades
    }

    /// The set-up (7.2) for `player`, the player character, and
    /// `partner`, the talk partner, with `trades`, the player character's
    /// trade and its recorded partner's: the partner's offer caption, the
    /// panels filled (4), the lists emptied and the bag lists filled
    /// (trade-lists.md 2.1).
    pub fn set_up(
        &mut self,
        data: &GameData,
        player: &Character,
        partner: &Character,
        trades: [u16; 2],
        sides: &mut dyn TradeSides,
    ) -> io::Result<()> {
        self.partner_caption = Some(data.strings.get(PARTNER_ITEMS).to_owned());
        self.panels[0].fill(data, player);
        self.panels[1].fill(data, partner);
        // 7.2 items 3, 4: the bag lists list the inventories of the trades'
        // characters, the partner's that of the character the player
        // character's trade records, not looked up from the talk.
        self.trades = Some(trades);
        self.talk_partner = Some(partner.id);
        self.lists.clear();
        for s in [PLAYER, PARTNER] {
            self.lists.inventories[s] = sides.inventory(trades[s]);
            self.seen[s] = lists::item_ids(self.lists.inventory(s));
        }
        self.refresh_totals(sides)?;
        let acceptor = self.partner();
        for s in [PLAYER, PARTNER] {
            self.lists.fill(sides, s, trades[s], acceptor)?;
        }
        Ok(())
    }

    /// Showing (7.3): shown and enabled; no item selected; the buttons'
    /// looks reset.
    pub fn show(&mut self) {
        self.shown = true;
        self.looks = ["e"; 2];
        self.deselect();
        self.left_held = false;
        self.drag = None;
        // A pending money message forgotten (trade-transfers.md 3.3).
        self.pending = None;
    }

    /// Records that trading started (8.2).
    pub fn set_trading(&mut self) {
        self.trading = true;
    }

    /// Hiding (9.3 item 2): hidden and disabled; whether trading had
    /// started, which the hide stops (item 3); a pending money message
    /// forgotten and both removed from the HUD's messages (item 4); the
    /// four lists emptied (item 5).
    pub fn hide(&mut self) -> bool {
        self.shown = false;
        let trading = std::mem::take(&mut self.trading);
        self.pending = None;
        self.remove_messages();
        self.lists.clear();
        self.drag = None;
        self.left_held = false;
        trading
    }

    /// Button `i`'s rectangle while the window is shown (5).
    pub fn button_rect(&self, i: usize) -> Option<Rect> {
        self.shown.then(|| self.layout.buttons[i].rect)
    }

    /// The buttons' looks under the cursor.
    pub fn set_looks(&mut self, looks: [&'static str; 2]) {
        self.looks = looks;
    }

    /// The window's update (10) on frame number `frame`, `dt` seconds after
    /// the last, at `now` ms of the world clock: each side whose inventory
    /// changed refreshed (trade-lists.md 6), then its elements', the
    /// panels' refresh among them (`TW` 5) and the item panel's bars
    /// (trade-item-panel.md 3.4); then a pending money message whose end
    /// time is not after `now` ends, both money messages removed from the
    /// HUD's (trade-transfers.md 3.3). The camera turn is the caller's.
    pub fn update(
        &mut self,
        data: &GameData,
        frame: u64,
        dt: f32,
        now: u64,
        lookup: &dyn Fn(u16) -> Option<Standing>,
        sides: &mut dyn TradeSides,
    ) -> io::Result<()> {
        self.refresh(sides)?;
        let player = self.trades.map(|[p, _]| p);
        crate::talk_window::update_panels(&mut self.panels, data, player, frame, lookup);
        self.item_panel.update(&self.panel_layout, dt);
        if self.pending.is_some_and(|(_, end)| end <= now) {
            self.pending = None;
            self.remove_messages();
        }
        Ok(())
    }

    /// The offer totals and the money statics' texts refreshed
    /// (trade-transfers.md 2): *P* over the player's offer on the player
    /// character's side, *Q* over the partner's on the partner's side,
    /// every grouped item counted; "*m* RU" of each one's money, `---` for
    /// a partner with `infinitive` money.
    fn refresh_totals(&mut self, sides: &mut dyn TradeSides) -> io::Result<()> {
        let Some([player, partner]) = self.trades else {
            return Ok(());
        };
        let mut totals = [0i32; 2];
        for (s, list) in [(PLAYER, PLAYER_OFFER), (PARTNER, PARTNER_OFFER)] {
            for id in self.lists.lists[list].items().collect::<Vec<_>>() {
                let n = sides.price(partner, player, id, s == PARTNER)?;
                totals[s] = totals[s].wrapping_add(n);
            }
        }
        self.totals = Some(totals);
        // 2: the numbers are written as signed decimals.
        self.money_texts[PLAYER] = format!("{} RU", sides.money(player).0 as i32);
        self.money_texts[PARTNER] = match sides.money(partner) {
            (_, true) => INFINITE_MONEY.to_owned(),
            (m, false) => format!("{} RU", m as i32),
        };
        Ok(())
    }

    /// The offer totals *P* and *Q* as last refreshed (trade-transfers.md
    /// 2).
    pub fn totals(&self) -> Option<[i32; 2]> {
        self.totals
    }

    /// A click on the trade button: the deal (trade-transfers.md 3), at
    /// `now` ms of the world clock; `partner_trader` whether the partner's
    /// trade is a trader's (own kind 1). Nothing with both offers empty
    /// (3.1); otherwise the money test on the totals as last refreshed
    /// (3.2): refused, the money message pending (3.3); carried out, the
    /// trader's `trade_perform_operation`, each offer handed over, the
    /// player's first, its cells to the other side's bag list, then both
    /// monies sent (3.4). Either way no item is selected after. The totals
    /// and money texts are not refreshed.
    pub fn deal(
        &mut self,
        sides: &mut dyn TradeSides,
        now: u64,
        partner_trader: bool,
    ) -> io::Result<()> {
        // 7.2 item 3: the prices, money and items are the recorded
        // partner's, the talk partner with the shipped talks.
        let (Some([player, partner]), Some([p, q])) = (self.trades, self.totals) else {
            return Ok(());
        };
        let offers = [PLAYER_OFFER, PARTNER_OFFER];
        if offers.iter().all(|&l| self.lists.lists[l].cells.is_empty()) {
            return Ok(());
        }
        let d = p.wrapping_sub(q);
        let mine = sides.money(player).0 as i32;
        let other = sides.money(partner).0 as i32;
        let refused = if other.wrapping_sub(d) < 0 {
            Some(NOT_ENOUGH_OTHER)
        } else if mine.wrapping_add(d) < 0 {
            Some(NOT_ENOUGH_MINE)
        } else {
            None
        };
        if let Some(i) = refused {
            self.show_message(i, now);
            self.deselect();
            return Ok(());
        }
        if partner_trader {
            let e = ObjectEvent::TradePerformOperation(f64::from(q), f64::from(p));
            sides.raise(partner, &e)?;
        }
        let ways = [
            (PLAYER_OFFER, PARTNER_BAG, player, partner),
            (PARTNER_OFFER, PLAYER_BAG, partner, player),
        ];
        for (from, to, seller, buyer) in ways {
            while let Some(c) = self.lists.lists[from].cells.first() {
                let id = c.item();
                // 4.1: the price asked anew.
                let n = sides.price(partner, player, id, from == PARTNER_OFFER)?;
                sides.hand_over(seller, buyer, id, n)?;
                // 4.1 step 4: the trader's answer about an artefact is
                // always no, so the trade's further mark stays as it is.
                let e = ObjectEvent::TradeSellBuyItem {
                    item: Some(id),
                    sold: from == PLAYER_OFFER,
                    money: f64::from(n),
                };
                sides.raise(player, &e)?;
                self.lists.hand_over(from, to, id)?;
            }
            sides.send_money(partner)?;
            sides.send_money(player)?;
        }
        self.deselect();
        Ok(())
    }

    /// Money message `i` made pending until 2 s from `now` (3.3), found
    /// among the HUD's messages by name or added there with its text.
    fn show_message(&mut self, i: usize, now: u64) {
        if let (Some(hud), Some(m)) = (&self.hud, &self.messages)
            && let Some(g) = hud.borrow_mut().game_interface()
            && g.custom_static(MONEY_MESSAGES[i]).is_none()
        {
            let k = g.add_custom_static(MONEY_MESSAGES[i], true);
            g.custom_statics[k].text = m[i].1.clone();
        }
        self.pending = Some((i, now + MESSAGE_MS));
    }

    /// Both money messages removed from the HUD's messages (3.3; `TW` 9.3
    /// item 4).
    fn remove_messages(&mut self) {
        if let Some(hud) = &self.hud
            && let Some(g) = hud.borrow_mut().game_interface()
        {
            for name in MONEY_MESSAGES {
                g.remove_custom_static(name);
            }
        }
    }

    /// trade-lists.md 6: a side whose items differ from the last update's
    /// has its bag list and offer emptied, then the totals refreshed, then
    /// its bag list filled again, the player character's side first. The
    /// sides are the inventories listed (7.2 item 3), so the prices'
    /// refresh tests them, not the lists (10).
    // TODO(#1943): the inventories' frame change stamps (S 2.2; 10) in
    // place of the comparison of their items.
    fn refresh(&mut self, sides: &mut dyn TradeSides) -> io::Result<()> {
        let Some(characters) = self.trades else {
            return Ok(());
        };
        let acceptor = self.partner();
        let mut changed = [false; 2];
        for s in [PLAYER, PARTNER] {
            let inv = sides.inventory(characters[s]);
            let ids = lists::item_ids(inv.as_ref());
            changed[s] = ids != self.seen[s];
            self.seen[s] = ids;
            self.lists.inventories[s] = inv;
        }
        if changed == [false; 2] {
            return Ok(());
        }
        for s in [PLAYER, PARTNER] {
            if changed[s] {
                self.lists.clear_side(s);
                if self.drag.is_some_and(|d| side(d.list) == s) {
                    self.drag = None;
                }
            }
        }
        self.refresh_totals(sides)?;
        for s in [PLAYER, PARTNER] {
            if changed[s] {
                self.lists.fill(sides, s, characters[s], acceptor)?;
            }
        }
        Ok(())
    }

    /// Selects the cell item of list `list` showing `id` (trade-lists.md
    /// 5): when the selection changes, the item panel is given its item
    /// (trade-item-panel.md 6).
    fn select(
        &mut self,
        data: &GameData,
        sides: &mut dyn TradeSides,
        list: usize,
        id: u16,
    ) -> io::Result<()> {
        // TODO(#1937): whether a cell item a refresh made anew for the
        // selected item is a new selection; here it is the same.
        if self.selected == Some(id) {
            return Ok(());
        }
        self.selected = Some(id);
        let Some(item) = self.lists.inventory(side(list)).and_then(|i| i.item(id)) else {
            self.item_panel.clear();
            return Ok(());
        };
        let mut weapon = |section: &str| sides.weapon_parameters(section);
        self.item_panel.fill(data, item, &mut weapon)?;
        // trade-item-panel.md 3.3: the price of the item from the partner's
        // trade on the side of its list.
        if let Some([player, partner]) = self.trades {
            let n = sides.price(partner, player, id, side(list) == PARTNER)?;
            self.item_panel.set_cost(format!("{n} RU"));
        }
        Ok(())
    }

    /// No item selected: the panel given no item (trade-item-panel.md 6).
    fn deselect(&mut self) {
        self.selected = None;
        self.item_panel.clear();
    }

    /// The partner whose acceptance the player character's moves ask
    /// (trade-lists.md 3.1).
    fn partner(&self) -> Partner {
        Partner {
            talk: self.talk_partner.unwrap_or(0),
            listed: self.trades.map_or(0, |t| t[PARTNER]),
        }
    }

    /// One mouse event on the shown window (trade-lists.md 4, 5, 9).
    pub fn mouse(
        &mut self,
        data: &GameData,
        sides: &mut dyn TradeSides,
        e: Mouse,
    ) -> io::Result<()> {
        if !self.shown {
            return Ok(());
        }
        match e {
            Mouse::Move(p) => {
                self.cursor = p;
                // 4.3: moving with the left button held over a cell item
                // selects it and starts dragging it.
                if self.left_held
                    && self.drag.is_none()
                    && let Some((l, i)) = self.lists.cell_at(p)
                {
                    let id = self.lists.lists[l].cells[i].item();
                    let r = self.lists.lists[l].cell_rect(i);
                    self.select(data, sides, l, id)?;
                    self.drag = Some(Drag {
                        list: l,
                        item: id,
                        offset: [(r.x - p[0]).trunc(), (r.y - p[1]).trunc()],
                    });
                }
            }
            Mouse::Press { right, double } => {
                if !right {
                    self.left_held = true;
                }
                let Some((l, i)) = self.lists.cell_at(self.cursor) else {
                    return Ok(());
                };
                let id = self.lists.lists[l].cells[i].item();
                self.select(data, sides, l, id)?;
                // 4.2: a double click then makes the move from its list.
                if !right && double {
                    let partner = self.partner();
                    if (self.lists).try_move(sides, partner, l, counterpart(l), id)? {
                        self.refresh_totals(sides)?;
                    }
                }
            }
            Mouse::Release => {
                self.left_held = false;
                if let Some(d) = self.drag.take() {
                    self.drop_dragged(data, sides, d)?;
                }
            }
            Mouse::Wheel { up } => {
                if let Some(l) = self.lists.list_at(self.cursor)
                    && self.lists.lists[l].bar_shown()
                {
                    self.lists.lists[l].scroll_by(if up { -1 } else { 1 });
                }
            }
        }
        Ok(())
    }

    /// The left release of a drag (4.3): the dragged cell item selected,
    /// then by its list and the list under the cursor.
    fn drop_dragged(
        &mut self,
        data: &GameData,
        sides: &mut dyn TradeSides,
        d: Drag,
    ) -> io::Result<()> {
        if self.lists.lists[d.list].find(d.item).is_none() {
            return Ok(());
        }
        self.select(data, sides, d.list, d.item)?;
        let Some(t) = self.lists.list_at(self.cursor) else {
            return Ok(());
        };
        if t == d.list {
            let p = self.cursor;
            let picture = [p[0] + d.offset[0], p[1] + d.offset[1]];
            let at = self.lists.lists[t].cell_of(picture);
            return self.lists.place_at(t, d.item, at);
        }
        let partner = self.partner();
        if self.lists.try_move(sides, partner, d.list, t, d.item)? {
            self.refresh_totals(sides)?;
        }
        Ok(())
    }

    /// The rectangle of the cell item holding `id` in list `list`.
    pub fn cell_rect(&self, list: usize, id: u16) -> Option<Rect> {
        let l = &self.lists.lists[list];
        l.find(id).map(|i| l.cell_rect(i))
    }

    /// The gamepad cursor's targets: every cell item shown (its part
    /// inside its list) and the two buttons.
    pub fn cursor_targets(&self) -> Vec<Rect> {
        if !self.shown {
            return Vec::new();
        }
        let mut t = Vec::new();
        for l in &self.lists.lists {
            let lr = l.desc.rect;
            for i in 0..l.cells.len() {
                let r = l.cell_rect(i);
                let x0 = r.x.max(lr.x);
                let y0 = r.y.max(lr.y);
                let x1 = (r.x + r.width).min(lr.x + lr.width);
                let y1 = (r.y + r.height).min(lr.y + lr.height);
                if x1 > x0 && y1 > y0 {
                    t.push(Rect::new(x0, y0, x1 - x0, y1 - y0));
                }
            }
        }
        t.extend([TRADE_BUTTON, LEAVE_BUTTON].map(|i| self.layout.buttons[i].rect));
        t
    }

    /// Draws the shown window: its children in attachment order (2), each
    /// picture with its panel, each bag with its money static and its bag
    /// list, each offer background with its caption and its offer,
    /// `desc_static` with the item panel, then the buttons; the drag
    /// picture over them.
    pub fn draw(&self, ctx: &mut Ctx, s: &mut Scene) -> io::Result<()> {
        if !self.shown {
            return Ok(());
        }
        let l = &self.layout;
        draw_static(
            ctx,
            s,
            "trade top_background",
            &l.top_background,
            None,
            None,
        )?;
        let bottom = &l.bottom_background;
        draw_static(ctx, s, "trade bottom_background", bottom, None, None)?;
        for (i, side) in ["left", "right"].iter().enumerate() {
            draw_static(
                ctx,
                s,
                &format!("trade {side} static_icon"),
                &l.icons[i],
                None,
                None,
            )?;
            let layer = format!("trade {side} panel");
            draw_panel(ctx, s, &l.panels[i], &self.panels[i], &layer)?;
        }
        for (i, side) in ["our", "others"].iter().enumerate() {
            draw_static(
                ctx,
                s,
                &format!("trade {side}_bag_static"),
                &l.bags[i],
                None,
                None,
            )?;
            let layer = format!("trade {side} money_static");
            let text = Some(self.money_texts[i].as_str());
            draw_static(ctx, s, &layer, &l.money[i], text, None)?;
            self.draw_list(ctx, s, i)?;
        }
        for (i, offer) in l.offers.iter().enumerate() {
            draw_static(ctx, s, &format!("trade static {i}"), offer, None, None)?;
            self.draw_caption(ctx, s, i)?;
            self.draw_list(ctx, s, i + 2)?;
        }
        draw_static(ctx, s, "trade desc_static", &l.description, None, None)?;
        self.item_panel.draw(ctx, s, &self.panel_layout)?;
        for (i, b) in l.buttons.iter().enumerate() {
            let layer = format!("trade button {i}");
            crate::dialog::draw_button(ctx, s, &layer, &b.desc, b.rect, self.looks[i])?;
        }
        // trade-transfers.md 3.3: the pending money message after the
        // children.
        if let (Some((i, _)), Some(m)) = (self.pending, &self.messages) {
            let (placed, text) = &m[i];
            draw_static(ctx, s, "trade money message", placed, Some(text), None)?;
        }
        self.draw_drag(ctx, s)
    }

    /// List `i` (trade-lists.md 1.2): its cells and cell items, the marked
    /// ones tinted (3.2).
    fn draw_list(&self, ctx: &mut Ctx, s: &mut Scene, i: usize) -> io::Result<()> {
        let Some(own) = self.lists.inventory(side(i)) else {
            return Ok(());
        };
        // After a deal the cells show their items before the inventories
        // change (trade-lists.md 7).
        let view = (self.lists.shows_other_items(side(i)))
            .then(|| self.lists.view(side(i)))
            .flatten();
        let inv = view.as_ref().unwrap_or(own);
        let list = &self.lists.lists[i];
        let name = format!("trade list {i}");
        let tint = |c: &crate::inventory_screen::list::CellItem| {
            if self.lists.marked.contains(&c.item()) {
                lists::MARK
            } else {
                Color::WHITE
            }
        };
        let scroll = &self.layout.scroll;
        crate::inventory_screen::draw_cells(ctx, s, &name, list, inv, scroll, tint)
    }

    /// Offer `i`'s caption (trade-lists.md 8): its phrases, each a text at
    /// the caption's top-left plus its own (`x`, `y`), placed left and top
    /// (believed). The partner's first phrase is the set-up's.
    fn draw_caption(&self, ctx: &mut Ctx, s: &mut Scene, i: usize) -> io::Result<()> {
        let c = self.layout.captions[i];
        for (k, p) in self.layout.phrases.iter().enumerate() {
            let bytes = match (i, k) {
                (1, 0) if self.partner_caption.is_some() => {
                    encode(self.partner_caption.as_deref().unwrap_or_default())
                }
                // trade-transfers.md 2 item 2: the offer's total.
                (_, 2) if let Some(t) = self.totals => encode(&format!("{} RU", t[i])),
                _ => match p.text.key.as_deref() {
                    Some(key) => ctx.data.text(key),
                    None => continue,
                },
            };
            if bytes.is_empty() {
                continue;
            }
            let b = TextBox {
                rect: Rect::new(c.x + p.x, c.y + p.y, p.width, c.height),
                offset: (0.0, 0.0),
                align: HAlign::Left,
                vert_align: VAlign::Top,
                complex: false,
                color: p.text.color,
                line_gap: 0.0,
            };
            let font = p
                .text
                .font
                .unwrap_or(volya_engine_formats::text::font::UiFont::DEFAULT);
            ctx.text(
                s,
                &format!("trade caption {i} phrase {k}"),
                &bytes,
                &b,
                font,
            )?;
        }
        Ok(())
    }

    /// The drag picture following the cursor (4.3, `inv` 5.3): the cell
    /// item's icon at its size, as the inventory screen's.
    fn draw_drag(&self, ctx: &mut Ctx, s: &mut Scene) -> io::Result<()> {
        let Some(d) = &self.drag else {
            return Ok(());
        };
        let list = &self.lists.lists[d.list];
        let (Some(i), Some(item)) = (
            list.find(d.item),
            self.lists
                .inventory(side(d.list))
                .and_then(|v| v.item(d.item)),
        ) else {
            return Ok(());
        };
        let r = list.cell_rect(i);
        let at = Rect::new(
            self.cursor[0] + d.offset[0],
            self.cursor[1] + d.offset[1],
            r.width,
            r.height,
        );
        let color = Color::rgba(255, 255, 255, DRAG_ALPHA);
        crate::inventory_screen::draw_icon(ctx, s, "trade drag", item, at, color)
    }

    /// What tests observe.
    pub fn state(&self) -> TradeState {
        let list = |i: usize| -> Vec<CellState> {
            let l = &self.lists.lists[i];
            (l.cells.iter())
                .map(|c| CellState {
                    items: c.items.clone(),
                    cell: c.cell,
                    marked: self.lists.marked.contains(&c.item()),
                })
                .collect()
        };
        TradeState {
            shown: self.shown,
            trading: self.trading,
            trades: self.trades,
            partner_caption: self.partner_caption.clone(),
            panels: self.panels.iter().map(PanelState::of).collect(),
            looks: self.looks,
            lists: (0..4).map(list).collect(),
            selected: self.selected,
            item_panel: self.item_panel.state(),
            dragging: self.drag.map(|d| d.item),
            totals: self.totals,
            money_texts: self.money_texts.clone(),
            message: self.pending.map(|(i, _)| MONEY_MESSAGES[i]),
        }
    }
}

/// A cell item as tests see it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CellState {
    /// Its own item first, then the items grouped in it.
    pub items: Vec<u16>,
    pub cell: (usize, usize),
    pub marked: bool,
}

/// The window as tests see it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TradeState {
    pub shown: bool,
    pub trading: bool,
    pub trades: Option<[u16; 2]>,
    pub partner_caption: Option<String>,
    pub panels: Vec<PanelState>,
    pub looks: [&'static str; 2],
    /// The four lists (trade-lists.md 1.1 order).
    pub lists: Vec<Vec<CellState>>,
    pub selected: Option<u16>,
    pub item_panel: Option<item_panel::PanelState>,
    pub dragging: Option<u16>,
    /// *P* and *Q* (trade-transfers.md 2).
    pub totals: Option<[i32; 2]>,
    pub money_texts: [String; 2],
    /// The pending money message's static (3.3).
    pub message: Option<&'static str>,
}

/// The money messages' statics of `ui_custom_msgs.xml` (`hud-scope` 1.3)
/// for `resolution`, each with its text's translation (trade-transfers.md
/// 3.3); a missing one is an error, as the static builder's failed check.
pub(crate) fn load_messages(
    tree: &dyn Vfs,
    data: &GameData,
    resolution: Resolution,
) -> io::Result<[(Placed, String); 2]> {
    use volya_engine_formats::ui::layout::{StaticDesc, require};
    let file = crate::custom_statics::FILE;
    let doc = crate::core::ui::load_ui_file(tree, &data.aliases, file, resolution)?;
    let read = |name: &str| -> io::Result<(Placed, String)> {
        let desc = StaticDesc::read(require(&doc, name, 0)?, &data.colors)?;
        let rect = desc.window.absolute(0.0, 0.0);
        let text = (desc.text.as_ref().and_then(|t| t.key.as_deref()))
            .map_or(String::new(), |k| data.strings.get(k).to_owned());
        Ok((Placed { desc, rect }, text))
    };
    Ok([read(MONEY_MESSAGES[0])?, read(MONEY_MESSAGES[1])?])
}
