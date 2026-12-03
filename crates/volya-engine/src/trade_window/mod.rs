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
//! **What waits for other systems**: the four item lists, their captions'
//! phrases and the keys and clicks on items are TR-2's (#1481); the item
//! panel in `desc_static` TR-3's (#1482); the deal (the trade button's
//! action), the prices, totals, money texts and money messages PS-9's
//! (#256); the panels' values the characters scope's (#279).

pub mod layout;
#[cfg(test)]
pub(crate) mod tests;

use std::io;

use serde::Serialize;

use crate::core::vfs::Vfs;
use crate::data::GameData;
use crate::draw::Ctx;
use crate::scene::Scene;
use crate::talk_window::{Character, Panel, PanelState, Standing, draw_panel, draw_static};
use layout::Layout;
use volya_engine_formats::ui::Resolution;
use volya_engine_formats::ui::layout::Rect;

/// The string key of the partner's offer caption's first phrase (7.2).
pub const PARTNER_ITEMS: &str = "ui_st_opponent_items";
/// The trade button and the leave button (5).
pub const TRADE_BUTTON: usize = 0;
pub const LEAVE_BUTTON: usize = 1;

/// The trade window.
pub struct TradeWindow {
    layout: Layout,
    shown: bool,
    /// The trades set up (7.2): the player character's and the one its
    /// trade records as its partner.
    trades: Option<[u16; 2]>,
    /// The left panel (the player character) and the right (the partner).
    panels: [Panel; 2],
    /// The partner's offer caption's first phrase (7.2).
    partner_caption: Option<String>,
    /// Trading has started (8.2) and not yet stopped (8.3).
    trading: bool,
    /// The buttons' looks (pda-controls.md 4).
    looks: [&'static str; 2],
}

impl TradeWindow {
    /// The window of a level, its layout read for `resolution` (1).
    pub fn load(tree: &dyn Vfs, data: &GameData, resolution: Resolution) -> io::Result<Self> {
        Ok(Self::new(Layout::load(tree, data, resolution)?))
    }

    /// The window of `layout`, hidden, with nothing set up (1).
    pub fn new(layout: Layout) -> Self {
        Self {
            layout,
            shown: false,
            trades: None,
            panels: Default::default(),
            partner_caption: None,
            trading: false,
            looks: ["e"; 2],
        }
    }

    pub fn layout(&self) -> &Layout {
        &self.layout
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
    /// panels filled (4).
    pub fn set_up(
        &mut self,
        data: &GameData,
        player: &Character,
        partner: &Character,
        trades: [u16; 2],
    ) {
        // TODO(#1481): the caption's drawing and the other phrases; the
        // items listed in the bag lists (TR-2).
        self.partner_caption = Some(data.strings.get(PARTNER_ITEMS).to_owned());
        self.panels[0].fill(data, player);
        self.panels[1].fill(data, partner);
        self.trades = Some(trades);
        // TODO(#256): the totals and the money texts (PS-9).
    }

    /// Showing (7.3): shown and enabled; the buttons' looks reset.
    pub fn show(&mut self) {
        // TODO(#1482): no item selected; TODO(#256): a pending money
        // message forgotten.
        self.shown = true;
        self.looks = ["e"; 2];
    }

    /// Records that trading started (8.2).
    pub fn set_trading(&mut self) {
        self.trading = true;
    }

    /// Hiding (9.3 item 2): hidden and disabled; whether trading had
    /// started, which the hide stops (item 3).
    pub fn hide(&mut self) -> bool {
        // TODO(#256): the money messages removed (item 4); TODO(#1481): the
        // four lists emptied (item 5).
        self.shown = false;
        std::mem::take(&mut self.trading)
    }

    /// Button `i`'s rectangle while the window is shown (5).
    pub fn button_rect(&self, i: usize) -> Option<Rect> {
        self.shown.then(|| self.layout.buttons[i].rect)
    }

    /// The buttons' looks under the cursor.
    pub fn set_looks(&mut self, looks: [&'static str; 2]) {
        self.looks = looks;
    }

    /// The window's update (10): its elements', the panels' refresh among
    /// them (`TW` 5). The camera turn is the caller's.
    pub fn update(
        &mut self,
        data: &GameData,
        frame: u64,
        lookup: &dyn Fn(u16) -> Option<Standing>,
    ) {
        // TODO(#256): the prices refreshed; an expired money message
        // removed (PS-9).
        let player = self.trades.map(|[p, _]| p);
        crate::talk_window::update_panels(&mut self.panels, data, player, frame, lookup);
    }

    /// Draws the shown window: its children in attachment order (2), each
    /// picture with its panel, each bag with its money static, each offer
    /// background, `desc_static`, then the buttons.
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
        // TODO(#256): the money statics' texts; TODO(#1481): the lists.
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
            draw_static(ctx, s, &layer, &l.money[i], None, None)?;
        }
        // TODO(#256): the offers' captions (the multi-text statics).
        for (i, offer) in l.offers.iter().enumerate() {
            draw_static(ctx, s, &format!("trade static {i}"), offer, None, None)?;
        }
        // TODO(#1482): the item panel.
        draw_static(ctx, s, "trade desc_static", &l.description, None, None)?;
        for (i, b) in l.buttons.iter().enumerate() {
            let layer = format!("trade button {i}");
            crate::dialog::draw_button(ctx, s, &layer, &b.desc, b.rect, self.looks[i])?;
        }
        Ok(())
    }

    /// What tests observe.
    pub fn state(&self) -> TradeState {
        TradeState {
            shown: self.shown,
            trading: self.trading,
            trades: self.trades,
            partner_caption: self.partner_caption.clone(),
            panels: self.panels.iter().map(PanelState::of).collect(),
            looks: self.looks,
        }
    }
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
}
