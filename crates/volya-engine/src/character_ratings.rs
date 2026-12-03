// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The character ratings a character panel shows
//! (docs/behavior/character-ratings.md, cited by section): the name tables
//! `rating_names`, `reputation_names` and `goodwill_names` and their
//! lookup (2.1, 2.2), the community names (2.4), a panel's character from
//! a record (3.2) and the relation and its colour from an attitude (3.3).
//! The panel itself is [`crate::talk_window`]'s.
//!
//! The attitude (3.3's sum of script API Q 4.4's five terms) is the
//! caller's: [`Ratings::standing`] turns it into the relation shown.
//! [`RecordPanels`] fills and refreshes panels from the simulation's
//! records ([`Records`]), as the PDA's contacts tab reads them.

use std::cell::{OnceCell, RefCell};
use std::collections::BTreeMap;
use std::io;

use crate::characters::Characters;
use crate::core::config::{self, Config, PathAliases};
use crate::core::vfs::Vfs;
use crate::data::GameData;
use crate::pda_window::contacts::ContactWorld;
use crate::talk_window::{Character, Icon, Standing};
use volya_engine_formats::object::TraderLike;

/// The section of the tables and thresholds (2.1, 3.3).
pub const SECTION: &str = "game_relations";
/// The unset value of a rank or reputation (`identity` 1.1), and the
/// attitude whose relation is `neutral` (3.3).
pub const UNSET: i32 = -2_147_483_647;
/// The relation kinds, as [`crate::talk_window::relation_color`] colours
/// them (3.3).
pub const FRIEND: i32 = 0;
pub const NEUTRAL: i32 = 1;
pub const ENEMY: i32 = 2;

fn invalid(m: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, m.into())
}

/// A name table (2.1): names by number, the first name of a number kept.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NameTable(BTreeMap<i64, String>);

/// The number a C `%i` conversion reads at the start of `s`: blanks, a
/// sign, then `0x` hexadecimal, a leading `0` octal or decimal; `None`
/// when no number starts it.
fn c_int(s: &str) -> Option<i64> {
    let s = s.trim_start();
    let (negative, s) = match s.as_bytes().first() {
        Some(b'-') => (true, &s[1..]),
        Some(b'+') => (false, &s[1..]),
        _ => (false, s),
    };
    let lower = s.to_ascii_lowercase();
    let (radix, digits) = if let Some(hex) = lower.strip_prefix("0x")
        && hex.starts_with(|c: char| c.is_ascii_hexdigit())
    {
        (16, hex)
    } else if lower.starts_with('0') {
        (8, lower.as_str())
    } else {
        (10, lower.as_str())
    };
    let end = digits
        .find(|c: char| !c.is_digit(radix))
        .unwrap_or(digits.len());
    if end == 0 {
        return None;
    }
    let v = i64::from_str_radix(&digits[..end], radix).ok()?;
    Some(if negative { -v } else { v })
}

impl NameTable {
    /// The table of value `value` (2.1): items split at commas, blanks
    /// around each removed; an even count fails a check.
    pub fn parse(value: &str) -> io::Result<Self> {
        let items: Vec<&str> = value.split(',').map(str::trim).collect();
        if items.len().is_multiple_of(2) {
            return Err(invalid("there're must be an odd number of elements"));
        }
        let mut table = BTreeMap::new();
        let mut number = 0i64;
        for pair in items.chunks(2) {
            match pair {
                [name, n] => {
                    if let Some(v) = c_int(n) {
                        number = v;
                    }
                    table.entry(number).or_insert_with(|| (*name).to_owned());
                }
                [name] => {
                    table
                        .entry(number + 1)
                        .or_insert_with(|| (*name).to_owned());
                }
                _ => {}
            }
        }
        Ok(Self(table))
    }

    /// The category of `v` (2.2): the name of the first entry whose number
    /// is greater than `v`, else the last entry's.
    pub fn category(&self, v: i32) -> &str {
        (self.0.range(i64::from(v) + 1..).next())
            .or_else(|| self.0.iter().next_back())
            .map_or("", |(_, name)| name.as_str())
    }
}

/// The tables, thresholds and community names a panel uses.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ratings {
    pub rating: NameTable,
    pub reputation: NameTable,
    pub goodwill: NameTable,
    /// `attitude_neutal_threshold` and `attitude_friend_threshold` (3.3).
    pub neutral_threshold: i32,
    pub friend_threshold: i32,
    /// The community list's names in position order (2.4; `identity` 1.3).
    pub communities: Vec<String>,
}

impl Ratings {
    /// Reads `[game_relations]` of the system configuration `system`, or of
    /// `config\creatures\game_relations.ltx` when it does not hold the
    /// section (as [`crate::characters::communities_in`]); a missing key is
    /// fatal (`ltx-config`).
    pub fn load(tree: &dyn Vfs, aliases: &PathAliases, system: &Config) -> io::Result<Self> {
        let loaded;
        let relations = match system.section(SECTION) {
            Some(_) => system,
            None => {
                loaded = config::load(
                    tree,
                    &aliases.path("$game_config$", "creatures\\game_relations.ltx")?,
                )?;
                &loaded
            }
        };
        let communities = crate::characters::communities_in(tree, aliases, relations)?;
        Self::read(relations, communities.into_iter().map(|(n, _)| n).collect())
    }

    /// Reads `[game_relations]` of `relations`, the communities' names
    /// `communities` in position order.
    pub fn read(relations: &Config, communities: Vec<String>) -> io::Result<Self> {
        let s = (relations.section(SECTION)).ok_or_else(|| invalid("no [game_relations]"))?;
        let table = |key: &str| NameTable::parse(s.read(key)?);
        let int = |key: &str| -> io::Result<i32> { Ok(config::value::int(s.read(key)?) as i32) };
        Ok(Self {
            rating: table("rating_names")?,
            reputation: table("reputation_names")?,
            goodwill: table("goodwill_names")?,
            neutral_threshold: int("attitude_neutal_threshold")?,
            friend_threshold: int("attitude_friend_threshold")?,
            communities,
        })
    }

    /// The community name at position `position` (2.4); outside the list
    /// is fatal.
    pub fn community(&self, position: i32) -> io::Result<&str> {
        usize::try_from(position)
            .ok()
            .and_then(|i| self.communities.get(i))
            .map(String::as_str)
            .ok_or_else(|| {
                invalid(format!(
                    "item by index not found in section {SECTION}, line {position}"
                ))
            })
    }

    /// A panel's character for object `id` from its record `record` (3.2):
    /// the name as it is, the string ids of the rank's and reputation's
    /// categories and of the community's name, and the picture `icon`, the
    /// specific character's `icon`. A position outside the community list
    /// is fatal, an empty specific character fails a check.
    pub fn character(&self, id: u16, record: &TraderLike, icon: &str) -> io::Result<Character> {
        if record.specific_character.as_str().is_empty() {
            return Err(invalid(format!(
                "object {id}: the character's record has no specific character"
            )));
        }
        Ok(Character {
            id,
            name: record.character_name.as_str().to_owned(),
            rank: self.rating.category(record.rank).to_owned(),
            community: self.community(record.community)?.to_owned(),
            reputation: self.reputation.category(record.reputation).to_owned(),
            icon: Some(Icon {
                texture: icon.to_owned(),
                rect: None,
            }),
        })
    }

    /// The relation kind of attitude `attitude` (3.3): `neutral` at exactly
    /// [`UNSET`], else `enemy` below the neutral threshold, `neutral` below
    /// the friend threshold, `friend` from it.
    pub fn relation(&self, attitude: i32) -> i32 {
        if attitude == UNSET {
            NEUTRAL
        } else if attitude < self.neutral_threshold {
            ENEMY
        } else if attitude < self.friend_threshold {
            NEUTRAL
        } else {
            FRIEND
        }
    }

    /// What a panel's update shows of a character with attitude `attitude`
    /// towards the player and health `health` (3.3; `None` when not a
    /// creature): the relation's kind, the string id of the attitude's
    /// `goodwill_names` category.
    pub fn standing(&self, attitude: i32, health: Option<f32>) -> Standing {
        Standing {
            relation: self.relation(attitude),
            relation_name: self.goodwill.category(attitude).to_owned(),
            health,
        }
    }
}

/// What panels filled from records read of the game (3.2, 3.3).
pub trait Records {
    /// Whether the level has an object of id `id` with an inventory.
    fn has_inventory(&self, id: u16) -> bool;

    /// The Trader-like block of the simulation object `id` (`identity`
    /// 1.1) and, when it is a creature, its Creature block's health; `None`
    /// when the simulation has no such object or it has no such block.
    fn record(&self, id: u16) -> Option<(TraderLike, Option<f32>)>;

    /// The attitude of the record of `of` towards that of `towards` (3.3:
    /// script API Q 4.4's five terms over the two records); `None` when
    /// either has no record. An error is fatal.
    fn attitude(&self, of: u16, towards: u16) -> io::Result<Option<i32>>;
}

/// Character panels' characters and standings read from the simulation's
/// records: the PDA's contacts tab's [`ContactWorld`] (pda-contacts.md
/// 4.3, 4.4).
pub struct RecordPanels<'a> {
    pub tree: &'a dyn Vfs,
    pub data: &'a GameData,
    /// The tables, read on first use ([`Ratings::load`]) and kept by the
    /// caller.
    pub ratings: &'a OnceCell<Ratings>,
    pub records: &'a dyn Records,
    /// The specific characters, for their pictures.
    pub characters: RefCell<Characters<'a>>,
    /// The player character's object id, whose record is the attitude's
    /// other side (3.3).
    pub player: Option<u16>,
}

impl<'a> RecordPanels<'a> {
    /// Panels over `records` with the player character `player`.
    pub fn new(
        tree: &'a dyn Vfs,
        data: &'a GameData,
        ratings: &'a OnceCell<Ratings>,
        records: &'a dyn Records,
        player: Option<u16>,
    ) -> Self {
        Self {
            tree,
            data,
            ratings,
            records,
            characters: RefCell::new(Characters::new(tree, data)),
            player,
        }
    }

    fn ratings(&self) -> io::Result<&Ratings> {
        if let Some(r) = self.ratings.get() {
            return Ok(r);
        }
        let r = Ratings::load(self.tree, &self.data.aliases, &self.data.system)?;
        Ok(self.ratings.get_or_init(|| r))
    }
}

impl ContactWorld for RecordPanels<'_> {
    /// 3.2 with pda-contacts.md 4.3: the level object must have an
    /// inventory and a record (believed access faults otherwise); the
    /// picture is its specific character's `icon`.
    fn character(&self, id: u16) -> io::Result<Character> {
        if !self.records.has_inventory(id) {
            return Err(invalid(format!(
                "object {id}: no level object with an inventory"
            )));
        }
        let (record, _) =
            (self.records.record(id)).ok_or_else(|| invalid(format!("object {id}: no record")))?;
        let icon = match record.specific_character.as_str() {
            // `Ratings::character` fails the check.
            "" => String::new(),
            id => (self.characters.borrow_mut())
                .specific_character(id)?
                .icon
                .clone(),
        };
        self.ratings()?.character(id, &record, &icon)
    }

    /// 3.3: `None` without a record; the attitude towards the player's
    /// record and the creature's health.
    fn standing(&self, id: u16) -> io::Result<Option<Standing>> {
        let Some((_, health)) = self.records.record(id) else {
            return Ok(None);
        };
        let player = (self.player).ok_or_else(|| invalid("no player character"))?;
        let attitude = (self.records.attitude(id, player)?)
            .ok_or_else(|| invalid(format!("object {player}: the player has no record")))?;
        Ok(Some(self.ratings()?.standing(attitude, health)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use volya_engine_formats::ltx;

    /// `[game_relations]` with the values of 2.3 and 3.3.
    const RELATIONS: &str = "[game_relations]\n\
        rating_names = novice, 300, experienced, 600, veteran, 900, master\n\
        reputation_names = terrible, -1000, very_bad, -150, bad, -50, neutral, 50, good, 150, very_good, 1000, excellent\n\
        goodwill_names = enemy, -400, indifferent, 500, friendly\n\
        attitude_neutal_threshold = -400\n\
        attitude_friend_threshold = 500\n";

    fn ratings() -> Ratings {
        let c = ltx::parse(RELATIONS.as_bytes()).unwrap();
        let names = ["actor", "stalker", "trader"].map(String::from).to_vec();
        Ratings::read(&c, names).unwrap()
    }

    #[test]
    fn the_tables_load_as_2_3_states() {
        let r = ratings();
        let numbers = |t: &NameTable| t.0.keys().copied().collect::<Vec<_>>();
        assert_eq!(numbers(&r.rating), [300, 600, 900, 901]);
        assert_eq!(
            numbers(&r.reputation),
            [-1000, -150, -50, 50, 150, 1000, 1001]
        );
        assert_eq!(numbers(&r.goodwill), [-400, 500, 501]);
        assert_eq!(r.rating.0[&901], "master");
    }

    #[test]
    fn categories_are_the_first_greater_number_else_the_last() {
        let r = ratings();
        for (v, name) in [
            (299, "novice"),
            (300, "experienced"),
            (330, "experienced"),
            (599, "experienced"),
            (899, "veteran"),
            (900, "master"),
            (100_000, "master"),
            (UNSET, "novice"),
        ] {
            assert_eq!(r.rating.category(v), name, "{v}");
        }
        assert_eq!(r.reputation.category(23), "neutral");
        assert_eq!(r.reputation.category(-50), "neutral");
        assert_eq!(r.reputation.category(-51), "bad");
        assert_eq!(r.reputation.category(UNSET), "terrible");
        assert_eq!(r.goodwill.category(-401), "enemy");
        assert_eq!(r.goodwill.category(-400), "indifferent");
        assert_eq!(r.goodwill.category(500), "friendly");
    }

    #[test]
    fn numbers_read_as_c_does_and_the_first_name_of_a_number_wins() {
        // `%i`: hexadecimal and octal; an item without a number keeps the
        // running number, so `b` repeats 16 and is dropped.
        let t = NameTable::parse(" a , 0x10, b, none, c , 010, d").unwrap();
        assert_eq!(t.0.len(), 3);
        assert_eq!(t.0[&16], "a");
        assert_eq!(t.0[&8], "c");
        assert_eq!(t.0[&9], "d");
        assert!(NameTable::parse("a, 1").is_err(), "an even count");
    }

    #[test]
    fn relations_follow_the_thresholds_and_the_unset_attitude_is_neutral() {
        let r = ratings();
        assert_eq!(r.relation(-401), ENEMY);
        assert_eq!(r.relation(-400), NEUTRAL);
        assert_eq!(r.relation(499), NEUTRAL);
        assert_eq!(r.relation(500), FRIEND);
        let s = r.standing(UNSET, Some(1.0));
        assert_eq!((s.relation, s.relation_name.as_str()), (NEUTRAL, "enemy"));
        let s = r.standing(0, Some(0.5));
        assert_eq!(
            (s.relation, s.relation_name.as_str()),
            (NEUTRAL, "indifferent")
        );
    }

    #[test]
    fn a_character_from_its_record() {
        let r = ratings();
        let mut record = TraderLike {
            money: 0,
            specific_character: "sc".into(),
            trader_flags: 0,
            character_profile: "p".into(),
            community: 2,
            rank: 330,
            reputation: 23,
            character_name: "Name".into(),
        };
        let c = r.character(7, &record, "ui_npc_x").unwrap();
        assert_eq!(c.name, "Name");
        assert_eq!(
            (c.rank.as_str(), c.community.as_str(), c.reputation.as_str()),
            ("experienced", "trader", "neutral")
        );
        assert_eq!(c.icon.unwrap().texture, "ui_npc_x");
        record.community = -1;
        assert!(r.character(7, &record, "i").is_err(), "unset community");
        record.community = 3;
        assert!(r.character(7, &record, "i").is_err(), "outside the list");
        record.community = 0;
        record.specific_character = "".into();
        assert!(
            r.character(7, &record, "i").is_err(),
            "no specific character"
        );
    }

    /// Synthetic records: by id, whether the level object has an
    /// inventory, its Trader-like block and creature health, and the
    /// attitudes by (of, towards).
    #[derive(Default)]
    struct Game {
        owners: Vec<u16>,
        records: BTreeMap<u16, (TraderLike, Option<f32>)>,
        attitudes: BTreeMap<(u16, u16), i32>,
    }

    impl Records for Game {
        fn has_inventory(&self, id: u16) -> bool {
            self.owners.contains(&id)
        }

        fn record(&self, id: u16) -> Option<(TraderLike, Option<f32>)> {
            self.records.get(&id).cloned()
        }

        fn attitude(&self, of: u16, towards: u16) -> io::Result<Option<i32>> {
            let has = |id| self.records.contains_key(&id);
            Ok((has(of) && has(towards)).then(|| self.attitudes[&(of, towards)]))
        }
    }

    fn record(specific: &str, community: i32, rank: i32, reputation: i32) -> TraderLike {
        TraderLike {
            money: 0,
            specific_character: specific.into(),
            trader_flags: 0,
            character_profile: "p".into(),
            community,
            rank,
            reputation,
            character_name: format!("name of {specific}").as_str().into(),
        }
    }

    /// 3.2, 3.3 from the records: the specific character's picture, the
    /// relation from the attitude towards the player's record, the health
    /// only of a creature; a missing object, inventory or record.
    #[test]
    fn panels_read_the_records() {
        use crate::characters::CharacterFiles;
        use crate::fixture;
        let mut tree = fixture::tree();
        tree.insert(
            "gamedata/config/gameplay/sc.xml",
            "<xml><specific_character id=\"wolf\"><name>n</name><icon>ui_npc_wolf</icon>\
             <community>stalker</community><rank>0</rank><reputation>0</reputation>\
             </specific_character></xml>",
        );
        let mut data = fixture::data(&tree);
        let system = format!(
            "[profiles]\nspecific_characters_files = sc\n{RELATIONS}\
             communities = actor, 0, stalker, 1, trader, 2\n"
        );
        data.system = ltx::parse(system.as_bytes()).unwrap();
        data.characters = CharacterFiles::register(&tree, &data.aliases, &data.system).unwrap();
        let ratings = OnceCell::new();
        let (player, wolf, trader, lone, item) = (0, 1, 2, 3, 4);
        let game = Game {
            owners: vec![player, wolf, trader, lone],
            records: [
                (player, (record("wolf", 0, 100, 0), Some(1.0))),
                (wolf, (record("wolf", 1, 330, 23), Some(0.0))),
                (trader, (record("wolf", 2, 650, 200), None)),
                (item, (record("", 0, 0, 0), None)),
            ]
            .into(),
            attitudes: [((wolf, player), -401), ((trader, player), 500)].into(),
        };
        let panels = RecordPanels::new(&tree, &data, &ratings, &game, Some(player));
        let c = panels.character(wolf).unwrap();
        assert_eq!(
            (c.name.as_str(), c.rank.as_str(), c.community.as_str()),
            ("name of wolf", "experienced", "stalker")
        );
        assert_eq!(c.reputation, "neutral");
        assert_eq!(c.icon.unwrap().texture, "ui_npc_wolf");
        let s = panels.standing(wolf).unwrap().unwrap();
        assert_eq!((s.relation, s.relation_name.as_str()), (ENEMY, "enemy"));
        assert_eq!(s.health, Some(0.0));
        let s = panels.standing(trader).unwrap().unwrap();
        assert_eq!((s.relation, s.relation_name.as_str()), (FRIEND, "friendly"));
        assert_eq!(s.health, None, "not a creature");
        assert!(panels.standing(lone).unwrap().is_none(), "no record");
        assert!(panels.character(lone).is_err(), "no record");
        assert!(panels.character(item).is_err(), "no inventory");
        assert!(panels.character(9).is_err(), "no object");
        let mut alone = Game {
            records: game.records.clone(),
            ..Game::default()
        };
        alone.records.remove(&player);
        let panels = RecordPanels::new(&tree, &data, &ratings, &alone, Some(player));
        assert!(panels.standing(wolf).is_err(), "the player has no record");
    }
}
