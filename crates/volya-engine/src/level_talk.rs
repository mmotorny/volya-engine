// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The level's talks (docs/behavior/talk.md, cited by section; DG-3, with
//! docs/behavior/use-action.md 6.2): the characters' talk states
//! ([`crate::core::talk`]), the character under the crosshair and the use
//! action's offer (2.1, 2.2), the characters' scheduled updates (5.1), the
//! talk's set-up with the partner's opening dialog (3, 3.1, 3.2), the
//! player character's dialogs as the choices (3.3), choosing one (3.5),
//! the end of a dialog (3.6) and hiding the window (5.2). The talk screen
//! that shows a talk is [`crate::talk_window::screen`].
//!
//! The dialogs are DG-4's flow ([`DialogFlow`], docs/behavior/dialog-flow.md)
//! with DG-2's conditions and effects, run over the level's information
//! portions, the scripts' functions and the shared generator ([`Story`]).
//!
//! **What waits for other systems**: the scripts' talk calls
//! (`run_talk_dialog`, `stop_talk`, the start dialog's setters) keep script
//! API R's own talk state (#1081); the talk-enabled flag is taken from it
//! by the app. A character's start dialog is taken from its description
//! the first time a talk needs it (6: coming online; nothing changes it
//! before here); saving it is the saved games' (roadmap, Saved games).

use std::cell::OnceCell;
use std::io;
use std::sync::Arc;

use serde::Serialize;

use crate::character_ratings::Ratings;
use crate::characters::Characters;
use crate::core::camera::Mat4;
use crate::core::collision::geometry::Vec3;
use crate::core::dialogs::Dialogs;
use crate::core::dialogs::conditions::{DialogFunctions, DialogWorld, dialog_test};
use crate::core::dialogs::flow::{DialogFlow, TalkWorld};
use crate::core::info_portions::{Event as PortionEvent, InfoPortions};
use crate::core::particles::random::Shared;
use crate::core::talk::{Speakers, TalkSides};
#[cfg(test)]
use crate::core::talk::{Talks, scheduled_update};
use crate::core::trade::{TradeKind, Trades};
use crate::core::vfs::Vfs;
use crate::data::GameData;
use crate::script::story::SharedInfoPortions;
use crate::script::story::TalkMessage;
use crate::talk_window::screen::{Said, TalkStart};
use crate::talk_window::{self, Character, Icon, IconedLine};
use volya_engine_formats::character_descriptions::SpecificCharacter;
use volya_engine_formats::cp1251;
use volya_engine_formats::dialog_files::Dialog;
use volya_engine_formats::object::TraderLike;

/// A character the crosshair can pick (use-action.md 2.1): its object id,
/// its model's bounding sphere in the world, its position and health.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Candidate {
    pub id: u16,
    pub sphere: [f32; 4],
    pub position: Vec3,
    pub health: f32,
}

/// A talk partner as its object gives it.
pub struct Partner<'a> {
    pub id: u16,
    pub trader: &'a TraderLike,
    /// Its object section (talk-window.md 9: the special mode).
    pub section: &'a str,
}

/// The player character as the talk needs it: its record's Trader-like
/// block.
pub struct Player<'a> {
    pub id: u16,
    pub trader: &'a TraderLike,
}

/// What the talk's dialogs reach (DG-2 3, 4.2; DG-4's [`TalkWorld`]): the
/// level's information portions at game time `now`, the scripts'
/// functions and the shared generator.
pub struct Story<'a> {
    /// Shared with the scripts' story, whose functions reach them too:
    /// borrowed only for each question or change.
    pub portions: &'a SharedInfoPortions,
    pub now: u64,
    pub functions: &'a mut dyn TalkFunctions,
    pub random: &'a Shared,
}

/// The script functions a talk calls and the lines they give the talk
/// window (talk-window.md 6.2).
pub trait TalkFunctions: DialogFunctions {
    /// The lines the scripts gave since the last call, oldest first.
    fn take_iconed_lines(&mut self) -> Vec<IconedLine>;
}

/// A line `give_talk_message` gave (script API P 7.2), for the answer
/// log: the text as given, untranslated; the picture's rectangle the
/// `Frect`'s four numbers in order, read as x, y, width and height
/// (talk-window.md 6.2), as a news item's (game-news.md 1).
pub fn iconed_line(message: TalkMessage) -> IconedLine {
    IconedLine {
        text: cp1251::decode(&message.text),
        icon: Icon {
            texture: cp1251::decode(&message.texture),
            rect: Some(message.rect),
        },
        template: cp1251::decode(&message.template),
    }
}

/// A line of the answer log as the talk makes it.
enum Line {
    /// A phrase's line, by its speaker.
    Phrase(u16, String),
    Iconed(IconedLine),
}

/// The talk world of one call: the story, the dialogs loaded from `tree`,
/// the partner's actor dialogs and the lines said, for the answer log.
struct Talking<'a, 'b> {
    story: &'a mut Story<'b>,
    dialogs: &'a mut Dialogs,
    tree: &'a dyn Vfs,
    data: &'a GameData,
    actor_dialogs: &'a [String],
    lines: Vec<Line>,
}

impl Talking<'_, '_> {
    /// The lines the scripts gave, after the lines said before them
    /// (talk-window.md 6.2: added at the call).
    fn take_iconed_lines(&mut self) {
        let given = self.story.functions.take_iconed_lines();
        self.lines.extend(given.into_iter().map(Line::Iconed));
    }

    /// A transfer on the player character (`IP` 3.1, 4.1), then its events
    /// handed to the functions before the next effect (DG-2 4.2 step 2.1).
    fn transfer(
        &mut self,
        change: impl FnOnce(&mut InfoPortions, u16) -> io::Result<()>,
    ) -> io::Result<()> {
        let events = {
            let mut p = self.story.portions.borrow_mut();
            let player = p.player();
            change(&mut p, player)?;
            p.take_events()
        };
        if events.is_empty() {
            return Ok(());
        }
        let run = self.story.functions.portion_events(events);
        self.take_iconed_lines();
        run
    }
}

/// The dialogs and trade's world (DG-2 3, 4.2): a transfer's receiving is
/// the portions', its script part (`IP` 3.3, 3.4) the functions'.
impl DialogWorld for Talking<'_, '_> {
    fn player_holds(&mut self, id: &str) -> bool {
        let p = self.story.portions.borrow();
        p.holds(p.player(), id)
    }

    fn give_to_player(&mut self, id: &str) -> io::Result<()> {
        let now = self.story.now;
        self.transfer(|p, player| p.give(player, id, now))
    }

    fn disable_on_player(&mut self, id: &str) -> io::Result<()> {
        self.transfer(|p, player| p.disable(player, id))
    }

    fn call_precondition(
        &mut self,
        function: &str,
        first: u16,
        second: u16,
        texts: [&str; 3],
    ) -> io::Result<bool> {
        let holds = (self.story.functions).call_precondition(function, first, second, texts);
        self.take_iconed_lines();
        holds
    }

    fn call_action(
        &mut self,
        function: &str,
        speaker: u16,
        listener: u16,
        dialog: &str,
        phrase: &str,
    ) -> io::Result<()> {
        let run = (self.story.functions).call_action(function, speaker, listener, dialog, phrase);
        self.take_iconed_lines();
        run
    }
}

impl TalkWorld for Talking<'_, '_> {
    fn dialog(&mut self, id: &str) -> io::Result<Arc<Dialog>> {
        self.dialogs.load(self.tree, &self.data.aliases, id)
    }

    /// 3.3, info-portions.md 6: each dialog tried with its own conditions
    /// (DG-2 2).
    /// The list is built as [`InfoPortions::dialog_list`] builds it, the
    /// portions borrowed only to read the held ones: the conditions'
    /// script functions reach them too.
    fn player_dialog_list(&mut self, player: u16, partner: u16) -> io::Result<Vec<String>> {
        let declarations = self.data.info_portions(self.tree)?;
        let held: Vec<String> = {
            let p = self.story.portions.borrow();
            (p.list(p.player()).iter())
                .filter_map(|k| declarations.portion(&k.id))
                .flat_map(|d| d.dialogs.iter().cloned())
                .collect()
        };
        let ids: Vec<String> = held
            .into_iter()
            .chain(self.actor_dialogs.iter().cloned())
            .collect();
        let mut tried = std::collections::HashSet::new();
        let mut list = Vec::new();
        for id in ids {
            if !tried.insert(id.clone()) {
                continue;
            }
            let mut log = Vec::new();
            declarations.dialogs.look_up(&id, &mut log)?;
            let d = self.dialogs.load(self.tree, &self.data.aliases, &id)?;
            if dialog_test(&d, self, player, partner)? {
                list.push((d.priority, id));
            }
        }
        list.sort_by_key(|&(priority, _)| std::cmp::Reverse(priority));
        Ok(list.into_iter().map(|(_, id)| id).collect())
    }

    fn draw(&mut self) -> u32 {
        self.story.random.next_k()
    }

    /// Script API Q's (4.3, 4.4), as the scripts' `general_goodwill`.
    fn attitude(&mut self, of: u16, towards: u16) -> io::Result<i32> {
        let attitude = self.story.functions.general_goodwill(of, towards);
        self.take_iconed_lines();
        attitude
    }

    fn add_line(&mut self, speaker: u16, text: &str) {
        self.lines.push(Line::Phrase(speaker, text.to_owned()));
    }
}

/// The level's talks.
#[derive(Default)]
pub struct LevelTalk {
    /// The character under the crosshair (use-action.md 2.2), from the
    /// level's crosshair record.
    picked: Option<u16>,
    /// The talk sides as last synced ([`LevelTalk::sync`]): the
    /// characters talking and the player character's partner.
    talking: Vec<u16>,
    partner: Option<u16>,
    dialogs: Option<Dialogs>,
    /// The talk window's dialog flow (3.2, 3.5, 3.6; DG-4).
    flow: DialogFlow,
    /// The partner's actor dialogs, read at the set-up (3.3).
    actor_dialogs: Vec<String>,
    /// The speakers and their names in the answer log (talk-window.md 6.1).
    names: Vec<(u16, String)>,
    /// The characters' trades (trade-window.md 8.1).
    pub trades: Trades,
    /// The panels' tables (character-ratings.md 2), read on first use.
    ratings: OnceCell<Ratings>,
}

/// The two speakers' names for the panels and the frame titles
/// (`character-identity` 5): the records' character names as stored, the
/// text the string table gave when the specific character was set, not
/// looked up again.
fn speaker_names(player: &Player, partner: &Partner) -> [(u16, String); 2] {
    [
        (player.id, player.trader.character_name.as_str().to_owned()),
        (
            partner.id,
            partner.trader.character_name.as_str().to_owned(),
        ),
    ]
}

/// A panel's character (talk-window.md 5): its name, the string ids of
/// the rank's and reputation's categories and of the community's name of
/// its record `trader` (character-ratings.md 3.2; a community outside the
/// list is fatal) and its specific character's icon.
fn panel(
    id: u16,
    name: &str,
    trader: &TraderLike,
    ratings: &Ratings,
    specific: Option<&SpecificCharacter>,
) -> io::Result<Character> {
    Ok(Character {
        id,
        name: name.to_owned(),
        rank: ratings.rating.category(trader.rank).to_owned(),
        community: ratings.community(trader.community)?.to_owned(),
        reputation: ratings.reputation.category(trader.reputation).to_owned(),
        icon: specific.filter(|s| !s.icon.is_empty()).map(|s| Icon {
            texture: s.icon.clone(),
            rect: None,
        }),
    })
}

impl LevelTalk {
    /// The character under the crosshair (use-action.md 2.2), as the
    /// level's crosshair record holds it ([`crate::crosshair`]).
    pub fn set_picked(&mut self, picked: Option<u16>) {
        self.picked = picked;
    }

    /// The character under the crosshair.
    pub fn picked(&self) -> Option<u16> {
        self.picked
    }

    /// Character `c` under the crosshair, the use action's (use-action.md 3
    /// step 7, 6.2): the scripts' use and the offer are script API R's
    /// (`offer_talk`); a character with health 0 or less is not offered.
    pub fn usable(c: &Candidate) -> bool {
        c.health > 0.0
    }

    /// The talk sides as `sides` holds them now, for the report: the
    /// characters among `ids` talking and `player`'s partner.
    pub fn sync(&mut self, sides: &dyn TalkSides, ids: &[u16], player: u16) {
        self.talking = (ids.iter().copied())
            .filter(|&id| sides.is_talking(id))
            .collect();
        self.partner = sides.partner(player);
    }

    /// Runs `f` with the talk world over `story`.
    fn with_world<R>(
        &mut self,
        tree: &dyn Vfs,
        data: &GameData,
        story: &mut Story,
        f: impl FnOnce(&mut DialogFlow, &mut Talking) -> io::Result<R>,
    ) -> io::Result<(R, Vec<Said>)> {
        let dialogs = match &mut self.dialogs {
            Some(d) => d,
            None => self.dialogs.insert(Dialogs::new(data.info_portions(tree)?)),
        };
        let mut world = Talking {
            story,
            dialogs,
            tree,
            data,
            actor_dialogs: &self.actor_dialogs,
            lines: Vec::new(),
        };
        // Lines the scripts gave before this call come first.
        world.take_iconed_lines();
        let r = f(&mut self.flow, &mut world)?;
        let names = &self.names;
        let said = (world.lines.into_iter())
            .map(|line| match line {
                Line::Phrase(id, text) => Said::Phrase {
                    speaker: (names.iter())
                        .find(|(n, _)| *n == id)
                        .map(|(_, name)| name.clone())
                        .unwrap_or_default(),
                    text,
                },
                Line::Iconed(line) => Said::Iconed(line),
            })
            .collect();
        Ok((r, said))
    }

    /// The talk's set-up (3 steps 1–2) when the player character is
    /// talking with `partner`: the speakers for the panels and titles, then
    /// the dialog flow's talk start with the partner's start dialog (3.1,
    /// 3.2; DG-4 2.1), its lines said. `None` when the player character is
    /// not talking (3: the set-up does nothing).
    pub fn set_up(
        &mut self,
        tree: &dyn Vfs,
        data: &GameData,
        player: &Player,
        partner: &Partner,
        sides: &dyn TalkSides,
        story: &mut Story,
    ) -> io::Result<Option<TalkStart>> {
        if !sides.is_talking(player.id) {
            return Ok(None);
        }
        let mut characters = Characters::new(tree, data);
        let own = match player.trader.specific_character.as_str() {
            "" => None,
            id => Some(characters.specific_character(id)?.clone()),
        };
        let specific = characters.for_trader(partner.trader)?.cloned();
        self.names = speaker_names(player, partner).to_vec();
        let partner_name = self.names[1].1.clone();
        let player_name = self.names[0].1.clone();
        // 3.3: reading the actor dialogs needs a specific character.
        self.actor_dialogs = match &specific {
            Some(s) => s.actor_dialogs.clone(),
            None => {
                return Err(io::Error::other(format!(
                    "{}: no specific character",
                    partner.trader.character_profile
                )));
            }
        };
        let start_dialog = sides.start_dialog(partner.id);
        let start_dialog = (!start_dialog.is_empty()).then_some(start_dialog.as_str());
        // Lines given before belong to the log the talk start empties
        // (talk-window.md 6).
        story.functions.take_iconed_lines();
        let ((), said) = self.with_world(tree, data, story, |flow, world| {
            flow.set_shown(true);
            flow.talk_start(world, player.id, partner.id, start_dialog)
        })?;
        let ratings = match self.ratings.get() {
            Some(r) => r,
            None => {
                let r = Ratings::load(tree, &data.aliases, &data.system)?;
                self.ratings.get_or_init(|| r)
            }
        };
        let (me, other) = (player.trader, partner.trader);
        Ok(Some(TalkStart {
            player: panel(player.id, &player_name, me, ratings, own.as_ref())?,
            partner: panel(partner.id, &partner_name, other, ratings, specific.as_ref())?,
            special_mode: talk_window::has_special_mode(data, partner.section),
            said,
        }))
    }

    /// A talk start between `player` and `partner`, of `kind` (`None`:
    /// neither a stalker nor a trader), at server time `now`: the
    /// partner's side, then the player character's, readies its trade
    /// with the other (trade-window.md 8.1). Each makes its trade first if
    /// it has none (`character-identity` 5 makes it when the character
    /// comes online; nothing reads it before).
    pub fn ready_trades(&mut self, player: u16, partner: u16, kind: Option<TradeKind>, now: u64) {
        self.trades.make(player, TradeKind::Player);
        if let Some(kind) = kind {
            self.trades.make(partner, kind);
        }
        (self.trades).ready(partner, player, Some(TradeKind::Player), now);
        self.trades.ready(player, partner, kind, now);
    }

    /// Marks the question list for a refill (3.3; DG-4 5.1).
    pub fn mark_refill(&mut self) {
        self.flow.mark_refill();
    }

    /// The talk window's part of the information portions' `events`: for
    /// each portion the player character was given or lost, the question
    /// list marked for a refill if the window is shown (3.3; `IP` 3.4 step
    /// 4, 4.2).
    pub fn portion_events<'a>(&mut self, events: impl IntoIterator<Item = &'a PortionEvent>) {
        for event in events {
            if let PortionEvent::DialogsChanged = event {
                self.flow.dialogs_changed();
            }
        }
    }

    /// The window's update of the dialog flow (DG-4 5.1): when marked, the
    /// question list refilled, as text keys, and the lines said on the way
    /// (the empty-text choices said on their own, 5.2).
    pub fn refill(
        &mut self,
        tree: &dyn Vfs,
        data: &GameData,
        story: &mut Story,
    ) -> io::Result<(Option<Vec<String>>, Vec<Said>)> {
        if !self.flow.is_refill_marked() {
            return Ok((None, Vec::new()));
        }
        let ((), said) = self.with_world(tree, data, story, |flow, world| flow.update(world))?;
        let texts = (self.flow.questions().iter())
            .map(|q| q.text.clone())
            .collect();
        Ok((Some(texts), said))
    }

    /// A click on question `index` (3.5; DG-6 3.4, DG-4 5.3): the dialog
    /// started or the phrase said, the lines said.
    pub fn click(
        &mut self,
        tree: &dyn Vfs,
        data: &GameData,
        index: usize,
        story: &mut Story,
    ) -> io::Result<Vec<Said>> {
        let Some(id) = self.flow.questions().get(index).map(|q| q.id.clone()) else {
            return Ok(Vec::new());
        };
        let ((), said) =
            self.with_world(tree, data, story, |flow, world| flow.click(world, &id))?;
        Ok(said)
    }

    /// The talk window hidden by any route (5.2): the dialog in progress
    /// dropped (DG-4 7), and the player character's side stopped while it
    /// talks.
    pub fn hidden(&mut self, sides: &mut dyn TalkSides, player: u16) {
        self.flow.close();
        self.flow.set_shown(false);
        if sides.is_talking(player) {
            sides.stop_talk(player);
        }
    }

    /// Where a speaker is for the window's distance test (5.2 rule 3,
    /// believed: the position of its object): a character its engine
    /// object moves, where that object is (`placed`, its placement); any
    /// other at its record's position `record`.
    pub fn speaker_position(record: Vec3, placed: Option<&Mat4>) -> Vec3 {
        placed.map_or(record, |m| [m[3][0], m[3][1], m[3][2]])
    }

    /// What the window's update tests (5.2) for `player` and `partner`,
    /// their positions where they exist.
    pub fn speakers(
        player_talking: bool,
        positions: [Option<Vec3>; 2],
        special_mode: bool,
    ) -> Speakers {
        let distance = match positions {
            [Some(a), Some(b)] => {
                let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
                (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
            }
            _ => f32::INFINITY,
        };
        Speakers {
            player_talking,
            both_exist: positions.iter().all(Option::is_some),
            distance,
            special_mode,
        }
    }

    /// The talk as tests see it.
    pub fn report(&self) -> TalkReport {
        TalkReport {
            picked: self.picked,
            talking: self.talking.clone(),
            partner: self.partner,
            dialog: self.flow.current().map(|d| d.dialog().id.clone()),
            first_speaker: self.flow.current().map(|d| d.first_speaker()),
            choices: (self.flow.questions().iter())
                .map(|q| q.id.clone())
                .collect(),
            refill_marked: self.flow.is_refill_marked(),
        }
    }
}

/// The talks as the engine interface reports them.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct TalkReport {
    /// The character under the crosshair within 2 m.
    pub picked: Option<u16>,
    /// The characters talking.
    pub talking: Vec<u16>,
    /// The player character's partner.
    pub partner: Option<u16>,
    /// The dialog in progress and its first speaker.
    pub dialog: Option<String>,
    pub first_speaker: Option<u16>,
    /// What the questions listed stand for: dialog or phrase ids.
    pub choices: Vec<String>,
    /// Whether the question list is marked for a refill at the window's
    /// next update (talk-window-input.md 4.3).
    pub refill_marked: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// talk-window.md 6.2: `give_talk_message`'s `Frect` (0, 94, 83, 47) is
    /// x, y, width and height, the picture's rectangle as it is; the text
    /// and template decoded as given.
    #[test]
    fn a_talk_messages_frect_is_x_y_width_height() {
        let line = iconed_line(TalkMessage {
            text: b"Found".to_vec(),
            texture: b"ui\\ui_iconstotal".to_vec(),
            rect: [0.0, 94.0, 83.0, 47.0],
            template: b"iconed_answer_item".to_vec(),
        });
        assert_eq!(line.icon.rect, Some([0.0, 94.0, 83.0, 47.0]));
        assert_eq!(line.icon.texture, "ui\\ui_iconstotal");
        assert_eq!(
            (line.text.as_str(), line.template.as_str()),
            ("Found", "iconed_answer_item")
        );
    }

    /// talk-window.md 5 with character-ratings.md 3.2: a record of rank
    /// 330, reputation 23 and community position 2 gives the string ids of
    /// `experienced`, `neutral` and the third community; a community
    /// outside the list is fatal.
    #[test]
    fn the_panels_rank_and_community_are_the_records() {
        let relations = volya_engine_formats::ltx::parse(
            b"[game_relations]\n\
              rating_names = novice, 300, experienced, 600, veteran, 900, master\n\
              reputation_names = bad, -50, neutral, 50, good\n\
              goodwill_names = enemy, -400, indifferent, 500, friendly\n\
              attitude_neutal_threshold = -400\nattitude_friend_threshold = 500\n",
        )
        .unwrap();
        let communities = ["actor", "stalker", "trader"].map(String::from).to_vec();
        let ratings = Ratings::read(&relations, communities).unwrap();
        let mut trader = TraderLike {
            money: 0,
            specific_character: "sc".into(),
            trader_flags: 0,
            character_profile: "sc".into(),
            community: 2,
            rank: 330,
            reputation: 23,
            character_name: "trader_name".into(),
        };
        let c = panel(7, "Trader", &trader, &ratings, None).unwrap();
        assert_eq!(
            (c.rank.as_str(), c.community.as_str(), c.reputation.as_str()),
            ("experienced", "trader", "neutral")
        );
        assert_eq!(c.name, "Trader");
        trader.community = 3;
        assert!(panel(7, "Trader", &trader, &ratings, None).is_err());
    }

    /// talk.md 5.1, 5.2: hiding stops the player character's side, the
    /// partner's at its scheduled update; beyond 3 m the window closes.
    #[test]
    fn hiding_ends_the_players_side() {
        let mut t = LevelTalk::default();
        let mut sides = Talks::default();
        assert!(sides.offer(84, 1.0, 0, 1.0));
        let s = LevelTalk::speakers(true, [Some([0.0; 3]), Some([0.0, 0.0, 2.9])], false);
        assert!(!s.window_closes());
        let far = LevelTalk::speakers(true, [Some([0.0; 3]), Some([0.0, 0.0, 3.1])], false);
        assert!(far.window_closes());
        assert!(LevelTalk::speakers(true, [Some([0.0; 3]), None], false).window_closes());
        t.hidden(&mut sides, 0);
        t.sync(&sides, &[0, 84], 0);
        assert_eq!(t.report().talking, [84], "the partner's side goes on");
        scheduled_update(&mut sides, 84, 1.0);
        t.sync(&sides, &[0, 84], 0);
        assert!(t.report().talking.is_empty(), "until its scheduled update");
    }

    /// `character-identity` 5: the speakers' names are the records'
    /// character names as stored, even one that is also a string id.
    #[test]
    fn the_speakers_names_are_shown_as_stored() {
        let trader = TraderLike {
            money: 0,
            specific_character: "sc".into(),
            trader_flags: 0,
            character_profile: "p".into(),
            community: 0,
            rank: 0,
            reputation: 0,
            character_name: "some_string_id".into(),
        };
        let player_trader = TraderLike {
            character_name: "other_string_id".into(),
            ..trader.clone()
        };
        let player = Player {
            id: 0,
            trader: &player_trader,
        };
        let partner = Partner {
            id: 7,
            trader: &trader,
            section: "s",
        };
        assert_eq!(
            speaker_names(&player, &partner),
            [
                (0, "other_string_id".to_owned()),
                (7, "some_string_id".to_owned())
            ]
        );
    }

    /// talk.md 5.2 rule 3: a partner that walked from where its record
    /// put it is measured where its object is, so a talk started beside it
    /// stays open; one that walked off closes it. A partner its engine
    /// object doesn't move is at its record's position.
    #[test]
    fn the_partner_is_measured_where_its_object_is() {
        let record = [20.0, 0.0, 0.0];
        let at = |x: f32| {
            let mut m = [[0.0; 4]; 4];
            m[3] = [x, 0.0, 0.0, 1.0];
            m
        };
        let player = Some([0.0; 3]);
        let near = LevelTalk::speaker_position(record, Some(&at(1.2)));
        assert_eq!(near, [1.2, 0.0, 0.0]);
        assert!(!LevelTalk::speakers(true, [player, Some(near)], false).window_closes());
        let away = LevelTalk::speaker_position([1.0, 0.0, 0.0], Some(&at(3.5)));
        assert!(LevelTalk::speakers(true, [player, Some(away)], false).window_closes());
        let still = LevelTalk::speaker_position([1.0, 0.0, 0.0], None);
        assert!(!LevelTalk::speakers(true, [player, Some(still)], false).window_closes());
    }

    /// talk.md 3.3; info-portions.md 3.4 step 4, 4.2: a portion given to
    /// or lost by the player character while the window is shown marks the
    /// questions for a refill; the portions' other events do not, nor does
    /// any while the window is hidden.
    #[test]
    fn a_portion_given_or_lost_marks_the_questions_while_shown() {
        let mut t = LevelTalk::default();
        t.flow.set_shown(true);
        let others = [
            PortionEvent::ArticleInfo {
                article: "a".into(),
            },
            PortionEvent::InventoryInfo {
                portion: "p".into(),
            },
        ];
        t.portion_events(&others);
        assert!(!t.report().refill_marked, "no dialogs changed");
        t.portion_events(&[PortionEvent::DialogsChanged]);
        assert!(t.report().refill_marked);
        let mut t = LevelTalk::default();
        t.hidden(&mut Talks::default(), 0);
        t.portion_events(&[PortionEvent::DialogsChanged]);
        assert!(!t.report().refill_marked, "the window hidden");
    }

    /// Functions whose every call gives the talk window a line named after
    /// it (script API P 7.2).
    #[derive(Default)]
    struct Giving(Vec<IconedLine>);

    impl Giving {
        fn give(&mut self, text: &str) {
            self.0.push(IconedLine {
                text: text.into(),
                icon: Icon {
                    texture: "ui\\tex".into(),
                    rect: Some([1.0, 2.0, 3.0, 4.0]),
                },
                template: "iconed_answer_item".into(),
            });
        }
    }

    impl DialogFunctions for Giving {
        fn call_precondition(
            &mut self,
            function: &str,
            _: u16,
            _: u16,
            _: [&str; 3],
        ) -> io::Result<bool> {
            self.give(function);
            Ok(true)
        }

        fn call_action(
            &mut self,
            function: &str,
            _: u16,
            _: u16,
            _: &str,
            _: &str,
        ) -> io::Result<()> {
            self.give(function);
            Ok(())
        }

        fn portion_events(&mut self, _: Vec<PortionEvent>) -> io::Result<()> {
            Ok(())
        }

        fn general_goodwill(&mut self, _: u16, _: u16) -> io::Result<i32> {
            self.give("goodwill");
            Ok(0)
        }
    }

    impl TalkFunctions for Giving {
        fn take_iconed_lines(&mut self) -> Vec<IconedLine> {
            std::mem::take(&mut self.0)
        }
    }

    /// talk-window.md 6.2, dialog-flow.md 3: a line a script gives is in
    /// the answer log at its call, after the lines said before it; lines
    /// given before the talk's call come first.
    #[test]
    fn the_scripts_lines_keep_their_place_among_the_phrases() {
        let tree = crate::fixture::tree();
        let data = crate::fixture::data(&tree);
        let declarations = Arc::new(crate::core::info_portions::Declarations::default());
        let portions: SharedInfoPortions = std::rc::Rc::new(std::cell::RefCell::new(
            InfoPortions::new(Arc::clone(&declarations), 0),
        ));
        let random = Shared::new(1);
        let mut functions = Giving::default();
        functions.give("pending");
        let mut story = Story {
            portions: &portions,
            now: 0,
            functions: &mut functions,
            random: &random,
        };
        let mut t = LevelTalk {
            dialogs: Some(Dialogs::new(declarations)),
            names: vec![(0, "Hero".into()), (7, "Wolf".into())],
            ..LevelTalk::default()
        };
        let ((), said) = t
            .with_world(&tree, &data, &mut story, |_, world| {
                world.add_line(7, "first");
                world.call_action("action", 7, 0, "d", "0")?;
                assert!(world.call_precondition("precondition", 0, 7, ["", "", ""])?);
                world.add_line(0, "second");
                Ok(())
            })
            .unwrap();
        let lines: Vec<String> = (said.iter())
            .map(|s| match s {
                Said::Phrase { speaker, text } => format!("{speaker}: {text}"),
                Said::Iconed(line) => line.text.clone(),
            })
            .collect();
        assert_eq!(
            lines,
            [
                "pending",
                "Wolf: first",
                "action",
                "precondition",
                "Hero: second"
            ]
        );
    }
}
