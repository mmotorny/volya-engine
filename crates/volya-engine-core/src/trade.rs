// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The characters' trades (docs/behavior/trade-window.md, cited by
//! section): the record every character that can talk keeps for trading,
//! its own kind, its readying at a talk start (8.1) and trading's start and
//! stop (8.2, 8.3).
//!
//! **What waits for other systems**: what reads a trade's trading mark and
//! start time is unestablished (8.1), and so is what reads the further
//! mark (trade-transfers.md 4.1: a deal never sets it); saving the trades
//! is CH-27's (#977).

use std::collections::BTreeMap;

/// A trade's own kind, and the kind of the partner it records (c2 B9).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TradeKind {
    Trader = 1,
    Stalker = 2,
    Player = 3,
}

/// A character's trade (8.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Trade {
    pub kind: TradeKind,
    /// The partner recorded at the last readying, with its kind.
    pub partner: Option<(u16, TradeKind)>,
    /// The trading mark the readying sets.
    pub trading: bool,
    /// The server time of the last readying.
    pub started: u64,
    /// The further mark: the readying clears it; a deal's item transfer
    /// would or the trader's answer about an artefact into it, which is
    /// always no (trade-transfers.md 4.1 step 4).
    pub transferred: bool,
    /// A trader's own trading mark (8.2, 8.3).
    pub trader_trading: bool,
}

impl Trade {
    pub fn new(kind: TradeKind) -> Self {
        Self {
            kind,
            partner: None,
            trading: false,
            started: 0,
            transferred: false,
            trader_trading: false,
        }
    }
}

/// The trades of a level's characters, by object id.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Trades {
    by_id: BTreeMap<u16, Trade>,
}

impl Trades {
    pub fn get(&self, id: u16) -> Option<&Trade> {
        self.by_id.get(&id)
    }

    /// Character `id` of `kind` comes online: it makes its trade, if it
    /// has none (`character-identity` 5).
    pub fn make(&mut self, id: u16, kind: TradeKind) {
        self.by_id.entry(id).or_insert_with(|| Trade::new(kind));
    }

    /// Speaker `speaker`'s side of a talk starts with `other`, of kind
    /// `other_kind` (`None`: none of the three), at server time `now`
    /// (8.1): the other recorded as the partner unless it is of no kind or
    /// the trade's own character (the earlier record then stays); the
    /// trading mark set, the start time kept, the transfer mark cleared.
    pub fn ready(&mut self, speaker: u16, other: u16, other_kind: Option<TradeKind>, now: u64) {
        let Some(t) = self.by_id.get_mut(&speaker) else {
            return;
        };
        if let Some(kind) = other_kind
            && other != speaker
        {
            t.partner = Some((other, kind));
        }
        t.trading = true;
        t.started = now;
        t.transferred = false;
    }

    /// Trading starts for the trades of `ids` (8.2): in order, each trader
    /// marked as trading; the traders, to receive `trade_start`.
    pub fn start(&mut self, ids: [u16; 2]) -> Vec<u16> {
        self.mark(ids, true)
    }

    /// Trading stops for the trades of `ids` (8.3): in order, each trader's
    /// mark cleared; the traders, to receive `trade_stop`.
    pub fn stop(&mut self, ids: [u16; 2]) -> Vec<u16> {
        self.mark(ids, false)
    }

    fn mark(&mut self, ids: [u16; 2], trading: bool) -> Vec<u16> {
        let mut traders = Vec::new();
        for id in ids {
            if let Some(t) = self.by_id.get_mut(&id)
                && t.kind == TradeKind::Trader
            {
                t.trader_trading = trading;
                traders.push(id);
            }
        }
        traders
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 8.1: the partner recorded with its kind; none of the kinds, or the
    /// trade's own character, keeps the earlier record; the marks and the
    /// start time.
    #[test]
    fn readying_records_the_partner() {
        let mut t = Trades::default();
        t.make(0, TradeKind::Player);
        t.make(5, TradeKind::Trader);
        t.ready(5, 0, Some(TradeKind::Player), 100);
        t.ready(0, 5, Some(TradeKind::Trader), 101);
        assert_eq!(t.get(5).unwrap().partner, Some((0, TradeKind::Player)));
        let me = *t.get(0).unwrap();
        assert_eq!(me.partner, Some((5, TradeKind::Trader)));
        assert!(me.trading && me.started == 101 && !me.transferred);
        t.ready(0, 9, None, 200);
        t.ready(0, 0, Some(TradeKind::Player), 201);
        let me = *t.get(0).unwrap();
        assert_eq!(me.partner, Some((5, TradeKind::Trader)), "kept");
        assert_eq!(me.started, 201);
        // A character with no trade is not readied.
        t.ready(7, 0, Some(TradeKind::Player), 300);
        assert_eq!(t.get(7), None);
    }

    /// `character-identity` 5: a trade is made once.
    #[test]
    fn a_trade_is_made_once() {
        let mut t = Trades::default();
        t.make(0, TradeKind::Player);
        t.ready(0, 5, Some(TradeKind::Stalker), 1);
        t.make(0, TradeKind::Player);
        assert_eq!(t.get(0).unwrap().partner, Some((5, TradeKind::Stalker)));
    }

    /// 8.2, 8.3: only a trader's trade marks and reports; the player
    /// character's own kind is never 1.
    #[test]
    fn only_traders_start_and_stop() {
        let mut t = Trades::default();
        t.make(0, TradeKind::Player);
        t.make(5, TradeKind::Trader);
        t.make(6, TradeKind::Stalker);
        assert_eq!(t.start([0, 5]), [5]);
        assert!(t.get(5).unwrap().trader_trading);
        assert_eq!(t.start([0, 6]), Vec::<u16>::new());
        assert_eq!(t.stop([0, 5]), [5]);
        assert!(!t.get(5).unwrap().trader_trading);
    }
}
