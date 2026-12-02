// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The player character's state (docs/behavior/player-state.md, cited by
//! section): what a New Game gives it from the player's `all.spawn` record
//! and the configuration (section 2), its inventory (section 3,
//! [`inventory`]), its conditions over game time and their limits on
//! movement (section 4, [`condition`]), eating (section 5), and where a
//! save holds each value (section 6): the player's record, the items'
//! records and the client-data blocks, which [`CharacterState`] fills for
//! a save writer. Hits on it, the wounds they open and their healing are
//! docs/behavior/player-hits.md's ([`hits`], [`CharacterState::hit`]).
//!
//! Death, artefacts, sleeping, trading, dialogs and scripts are out of
//! scope (section 9). The game here is always single-player.

pub mod active_slot;
pub mod condition;
pub mod hits;
pub mod inventory;

use std::io;

use volya_engine_formats::object::{Object, ObjectRecord, Q8};
use volya_engine_formats::packet::Writer;

use crate::config::Config;
use crate::movement::Limits;
use active_slot::RequestKind;
use condition::{Activity, ConditionConfig, Conditions, Load};
use hits::{Hit, HitConfig, HitType};
use inventory::{
    BOLT_SECTION, IdPool, Inventory, InventoryConfig, InventoryItem, ItemConfig, ItemState,
    OUTFIT_SLOT, Owner, PDA_SECTION, Place, Rand15, Supplies, SupplyEntry, read_supplies,
};

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

/// The player's object id at a New Game (2.1).
pub const PLAYER_ID: u16 = 0;
/// A rank or reputation that is not set (`0x80000001`, 2.2).
pub const NOT_SET: i32 = volya_engine_formats::character_descriptions::NOT_SET;
/// A community that is not set (2.2).
pub const NO_COMMUNITY: i32 = -1;

/// A specific character (2.2; docs/formats/character-descriptions.md
/// section 5).
pub use volya_engine_formats::character_descriptions::SpecificCharacter;

/// `[game_relations] communities`: its names with the number after each
/// (2.2).
pub fn communities(value: &str) -> Vec<(String, i32)> {
    let items: Vec<&str> = value.split(',').map(str::trim).collect();
    items
        .chunks(2)
        .filter_map(|pair| match pair {
            [name, number] => Some(((*name).to_owned(), crate::config::value::int(number) as i32)),
            _ => None,
        })
        .collect()
}

/// What a New Game reads for the player (sections 2, 3).
pub struct NewGame<'a> {
    /// The player's `all.spawn` record.
    pub record: &'a ObjectRecord,
    /// The system configuration.
    pub system: &'a Config,
    /// The specific character the profile resolves to (2.2 item 1): what
    /// it supplies (3.1) and the PDA's specific character.
    pub character: &'a SpecificCharacter,
    /// Seeds the supply's generator (the game seeds it from a timer, 3.1).
    pub seed: u32,
    /// The first id the items take from the simulation's id pool
    /// (offline-simulation.md 8.1: the ids after the player's
    /// registration), each next item the next id.
    pub first_id: u16,
}

/// The player character's state. Its money and identity (2.2) are not
/// here: the player's record's Trader-like block holds them, the
/// simulation's object (character-identity.md 7) the one source of them.
#[derive(Clone, Debug, PartialEq)]
pub struct CharacterState {
    /// The player's object, as its items' records take it (3.1).
    pub owner: Owner,
    pub conditions: Conditions,
    pub condition_config: ConditionConfig,
    pub inventory: Inventory,
    /// What hits read (player-hits.md 1, 3, 4.3).
    pub hits: HitConfig,
    /// The bone names of the player's model, by bone number (player-hits.md
    /// 4.3); empty until the model is set.
    pub bones: Vec<String>,
    /// The 15-bit generator hits draw from (player-hits.md 4.6): any
    /// uniform generator serves; ours starts at 1, not saved (our choice).
    pub random: Rand15,
    /// The game time of the latest update, game ms; `None` until the first
    /// update after coming online, whose `dt` is 0 (4.1).
    last_update: Option<u64>,
    /// The items used up on the player since [`CharacterState::take_used`]
    /// (eaten, section 5), oldest first: the scripts' event (script API O
    /// 4, id 15).
    used: Vec<u16>,
    /// The take-restore slot (active-slot.md 2, 8): the saved active slot
    /// to request when an item of that slot is taken.
    pub take_restore: Option<u8>,
}

/// What a hit asks of the movement (player-hits.md 4.1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HitMovement {
    /// The sprint request is cleared, if the state sprints (4.1 item 1).
    pub cancels_sprint: bool,
    /// The slowdown `s` (4.1 item 2).
    pub slowdown: f32,
}

impl HitMovement {
    /// A hit of type `t` as it arrives with power `p` (4.1).
    pub fn of(t: HitType, p: f32) -> Self {
        Self {
            cancels_sprint: t != HitType::RADIATION && t != HitType::TELEPATIC,
            slowdown: if t == HitType::STRIKE || t == HitType::WOUND {
                p.clamp(0.0, 1.0)
            } else {
                0.0
            },
        }
    }
}

impl CharacterState {
    /// A state from its parts, not yet updated (the first update's `dt` is
    /// 0, 4.1).
    pub fn new(
        owner: Owner,
        conditions: Conditions,
        condition_config: ConditionConfig,
        inventory: Inventory,
    ) -> Self {
        Self {
            owner,
            conditions,
            condition_config,
            inventory,
            hits: HitConfig::default(),
            bones: Vec::new(),
            random: Rand15(1),
            last_update: None,
            used: Vec::new(),
            take_restore: None,
        }
    }

    /// The state after a New Game (sections 2, 3): the record's health,
    /// the conditions of 2.3, the items supplied by the
    /// simulation (3.1) taken by the online character in their order. The
    /// items take consecutive ids from `first_id`. The bolt (3.2) comes
    /// later, when the player comes online: [`CharacterState::receive_bolt`].
    pub fn new_game(n: &NewGame) -> io::Result<Self> {
        let Object::Player(player) = &n.record.object else {
            return Err(invalid(format!(
                "{}: not the player's record",
                n.record.header.name
            )));
        };
        let (condition_config, hits) = configs(n.system, n.record)?;
        let block = &player.creature.object;
        let owner = Owner {
            id: PLAYER_ID,
            ..Owner::of(n.record)
        };

        // 3.1: what the simulation creates, in order.
        let mut ids = IdPool::starting_at(n.first_id);
        let mut rng = Rand15(n.seed);
        let mut children = Vec::new();
        let make = |e: &SupplyEntry, ids: &mut IdPool| -> io::Result<InventoryItem> {
            Ok(InventoryItem::create(
                ItemConfig::read(n.system, &e.section)?,
                ids.take()?,
                Some(e),
                owner.id,
                &n.character.id,
            ))
        };
        let custom = Supplies::parse(&block.custom_data)?;
        read_supplies(&custom.entries, &mut rng, |e| {
            children.push(make(e, &mut ids)?);
            Ok(())
        })?;
        // The PDA, always: no draw (new-game-supplies.md 2).
        children.push(make(&SupplyEntry::one(PDA_SECTION), &mut ids)?);
        if !custom.dont_spawn_character_supplies {
            let entries = Supplies::parse(&n.character.supplies)?.entries;
            read_supplies(&entries, &mut rng, |e| {
                children.push(make(e, &mut ids)?);
                Ok(())
            })?;
        }
        // The online character takes them in their order (3.3: believed).
        let mut inventory = Inventory::new(InventoryConfig::read(n.system)?);
        for item in children {
            inventory.take(item);
        }
        Ok(Self {
            owner,
            conditions: Conditions::new_game(player.creature.health),
            condition_config,
            inventory,
            hits,
            bones: Vec::new(),
            random: Rand15(1),
            last_update: None,
            used: Vec::new(),
            take_restore: None,
        })
    }

    /// The state of the player of a loaded save (section 6): `records` are
    /// chunk 2's in stored order (sav.md 7.1), the player's first. Health
    /// comes from its record (the money and identity of its Trader-like
    /// block stay the record's, the simulation's object holding them); the
    /// items are its children's records in increasing id (sav.md 7.1: a
    /// load rebuilds every child list in increasing id), each with the
    /// condition and the kind's state of its record, and each taken into the
    /// place its client-data item block stores ([`Inventory::take_stored`],
    /// instead of 3.3; empty client data follows 3.3). The other conditions
    /// are as at a New Game (2.3). The bolt (3.2) comes when the player
    /// comes online, as at a New Game: [`CharacterState::receive_bolt`].
    pub fn loaded(records: &[ObjectRecord], system: &Config) -> io::Result<Self> {
        let player = records
            .first()
            .ok_or_else(|| invalid("a save without the player's record"))?;
        let Object::Player(p) = &player.object else {
            return Err(invalid(format!(
                "{}: not the player's record",
                player.header.name
            )));
        };
        let (condition_config, hits) = configs(system, player)?;
        let owner = Owner::of(player);
        let mut s = Self {
            hits,
            ..Self::new(
                owner,
                Conditions::new_game(p.creature.health),
                condition_config,
                Inventory::new(InventoryConfig::read(system)?),
            )
        };
        // TODO(#1412): the conditions, wounds and active slot of the
        // player's client data, the slot through
        // [`CharacterState::restore_active_slot`] before the items are
        // taken (active-slot.md 8); until then a save holds it empty, which
        // starts them as at a New Game (sav.md 8).
        // TODO(#1412, #1415): the radiation from the player's update, saved
        // × 100 (sav.md 7.4.2), so read back ÷ 100.
        let mut children: Vec<_> = (records.iter())
            .filter(|r| r.header.parent_id == owner.id)
            .collect();
        children.sort_by_key(|r| r.header.id);
        for r in children {
            let code = InventoryItem::stored_place(r)?;
            s.take_stored(InventoryItem::of_record(r, system)?, code);
        }
        Ok(s)
    }

    /// The client data's active-slot byte `byte` read as the player comes
    /// online (active-slot.md 8): the inventory's recorded slot or none,
    /// and the take-restore slot `byte` (255 for none, which no item's slot
    /// equals).
    pub fn restore_active_slot(&mut self, byte: u8) {
        self.inventory.restore_saved_slot(byte);
        self.take_restore = Some(byte);
    }

    /// Takes `item` by `pstate` 3.3 ([`Inventory::take`]), then the
    /// take-restore rule (active-slot.md 8).
    pub fn take(&mut self, item: InventoryItem) -> Place {
        let slot = item.config.slot_number();
        let place = self.inventory.take(item);
        self.taken(slot);
        place
    }

    /// Takes `item` into stored place `code` ([`Inventory::take_stored`]),
    /// then the take-restore rule (active-slot.md 8).
    pub fn take_stored(&mut self, item: InventoryItem, code: u8) -> Place {
        let slot = item.config.slot_number();
        let place = self.inventory.take_stored(item, code);
        self.taken(slot);
        place
    }

    /// After an item of section slot `slot` was placed (active-slot.md 8):
    /// if the take-restore slot is that slot, it is requested and the
    /// take-restore slot becomes none, whether or not it was accepted.
    fn taken(&mut self, slot: Option<u8>) {
        if let Some(restore) = self.take_restore
            && slot == Some(restore)
        {
            self.inventory.request(Some(restore), RequestKind::Other);
            self.take_restore = None;
        }
    }

    /// **Quick use** of a bandage or a medkit, object class `class`
    /// (active-slot.md 9 steps 3, 4): the first usable item of that class
    /// is used as section 5 uses it. The item used, if any.
    pub fn quick_use(&mut self, class: &str) -> io::Result<Option<InventoryItem>> {
        let Some(id) = self.inventory.quick_use_item(class) else {
            return Ok(None);
        };
        let item = self.inventory.item(id).cloned();
        self.eat(id)?;
        Ok(item)
    }

    /// The player's model is set, with these bone names by number: the
    /// damage table is resolved against it (player-hits.md 4.3), an error
    /// as there.
    pub fn set_model(&mut self, bones: Vec<String>) -> io::Result<()> {
        self.hits.damage.set_model(&bones)?;
        self.bones = bones;
        Ok(())
    }

    /// The number of the model's bone `name`.
    pub fn bone(&self, name: &str) -> Option<u16> {
        let name = name.to_lowercase();
        self.bones.iter().position(|b| *b == name).map(|i| i as u16)
    }

    /// `g_game_difficulty` is `name` (player-hits.md 3): the immunities of
    /// `actor_immunities_<name>`, an error when that section is missing or
    /// lacks a key.
    pub fn set_difficulty(&mut self, name: &str) -> io::Result<()> {
        self.hits.set_difficulty(name)
    }

    /// A hit on the player character in a single-player game
    /// (player-hits.md 4.2 – 4.6; what it asks of the movement, 4.1, is
    /// [`HitMovement::of`]): the conditions change at the next update
    /// (4.7), the worn outfit's condition and the wounds at once. An error
    /// where the outfit's bone table names a bone the model lacks (4.4).
    pub fn hit(&mut self, hit: &Hit) -> io::Result<()> {
        // 4.2 item 1: the belt's factor.
        // TODO(#247): how artefacts on the belt give `B_t` is not specified;
        // it is 1, as with an empty belt.
        let p1 = hit.power;
        // Item 2: the disabling flag is never set (no console command sets
        // it). Item 3: `wound_2` is `wound` from here on.
        let t = hit.kind.as_applied();
        let scales = self.hits.damage.scales(hit.bone);
        // 4.4: the worn outfit.
        let mut p2 = p1;
        if let Some(id) = self.inventory.worn_outfit().map(|o| o.id) {
            let bones = &self.bones;
            let outfit = (self.inventory.items.iter_mut())
                .find(|i| i.id == id)
                .expect("the worn outfit is an item");
            let protection = (outfit.config.protection.as_ref())
                .ok_or_else(|| invalid(format!("{}: not an outfit", outfit.config.section)))?;
            let armour = protection.bones.entry(bones, hit.bone)?;
            let c = outfit.condition;
            p2 = protection.power(t, p1, armour, c, hit.armour_piercing);
            outfit.condition = protection.condition_after(t, p1, c);
        }
        // 4.5: the changes by type.
        let h = &self.hits;
        let x = h.immunities[t.index()] * p2;
        let (big_h, q) = (h.health_hit_part, h.power_hit_part);
        let (health, power, wound) = match t {
            HitType::BURN => (-scales.hit * big_h * x, -q * x, None),
            HitType::SHOCK => (-big_h * x, -q * x, None),
            HitType::STRIKE | HitType::EXPLOSION | HitType::PHYSIC_STRIKE => {
                (-big_h * x, -q * x, Some(scales.wound * x))
            }
            HitType::WOUND | HitType::FIRE_WOUND => {
                (-scales.hit * big_h * x, -q * x, Some(scales.wound * x))
            }
            HitType::CHEMICAL_BURN => (0.0, 0.0, Some(scales.wound * x)),
            _ => (0.0, 0.0, None),
        };
        let radiation = if t == HitType::RADIATION { p2 } else { 0.0 };
        let psy = if t == HitType::TELEPATIC {
            let i5 = h.immunities[HitType::TELEPATIC.index()];
            -i5 * i5 * p2
        } else {
            0.0
        };
        // 4.6: the wound, with the health before this hit's changes.
        if let Some(z) = wound
            && self.conditions.health > 0.0
        {
            let r = self.random.rand15();
            self.conditions.wounds.grow(hit.bone, t, z, r);
        }
        self.conditions
            .add_hit_changes(health, power, radiation, psy);
        Ok(())
    }

    /// The bolt the online player receives (3.2), after its supplies, with
    /// id `id` from the simulation's pool (offline-simulation.md: requested
    /// once every New Game record exists).
    pub fn receive_bolt(&mut self, system: &Config, id: u16) -> io::Result<()> {
        self.take(InventoryItem::create(
            ItemConfig::read(system, BOLT_SECTION)?,
            id,
            None,
            self.owner.id,
            // A bolt is no PDA: it keeps no specific character.
            "",
        ));
        Ok(())
    }

    /// The carried weight and the worn outfit's limits (3.4, 4.2).
    pub fn load(&self) -> Load {
        let inv = &self.inventory;
        let outfit = inv.worn_outfit();
        let extra = |f: fn(&ItemConfig) -> f32| outfit.map_or(0.0, |o| f(&o.config));
        let power_loss = outfit
            .and_then(|o| {
                o.config
                    .power_loss
                    .filter(|&l| !(l < 1.0 && o.condition <= 0.0))
            })
            .unwrap_or(1.0);
        Load {
            weight: inv.weight(),
            max_weight: inv.config.max_weight,
            carry_limit: inv.config.max_weight + extra(|c| c.additional_inventory_weight2),
            walk_limit: self.condition_config.max_walk_weight
                + extra(|c| c.additional_inventory_weight),
            power_loss,
        }
    }

    /// The thresholds re-evaluated for the movement (4.3), and what they
    /// allow it. Evaluated once per frame before the movement update (our
    /// choice: the game evaluates each when the movement asks). The third
    /// unable-to-move condition, a conversation, never holds here (no
    /// dialogs).
    pub fn movement_limits(&mut self) -> Limits {
        self.conditions.evaluate_thresholds(&self.condition_config);
        let load = self.load();
        Limits {
            limping: self.conditions.limping,
            cant_sprint: self.conditions.cant_sprint,
            sprint_not_allowed: !self.sprint_allowed(),
            unable_to_move: self.conditions.cant_walk || load.weight > load.walk_limit,
        }
    }

    /// The check of player-movement.md 4.3 made by the character itself
    /// (weapon-states.md 8): the item in the active slot, if any, and the
    /// item in slot 6, if any, both have `sprint_allowed` true.
    pub fn sprint_allowed(&self) -> bool {
        let inv = &self.inventory;
        [inv.in_hands(), inv.slots[usize::from(OUTFIT_SLOT)]]
            .into_iter()
            .flatten()
            .filter_map(|id| inv.item(id))
            .all(|i| i.config.sprint_allowed)
    }

    /// `c` of player-movement.md 8.1, 8.2 (weapon-states.md 8): the item in
    /// the active slot's `control_inertion_factor`, else 1.
    // TODO(#1057, #1762): a vehicle's or mounted weapon's factor while the
    // player uses one.
    pub fn control_inertion_factor(&self) -> f32 {
        (self.inventory.in_hands())
            .and_then(|id| self.inventory.item(id))
            .map_or(1.0, |i| i.config.control_inertion_factor)
    }

    /// A jump started (4.4).
    pub fn jump(&mut self) {
        let load = self.load();
        self.conditions.jump(&self.condition_config, &load);
    }

    /// The player's scheduled update at game time `now` (game ms) after a
    /// movement update that left `activity` (4.1, 4.2): first the
    /// inventory's update (active-slot.md 3), then the conditions': `dt` is
    /// the game time since the previous update, 0 for the first. The
    /// conditions change no more once health is 0 or less (dead; death is
    /// out of scope).
    pub fn update(&mut self, now: u64, activity: Activity) {
        // active-slot.md 3: the inventory's update first, alive or not.
        self.inventory.update();
        let dt = self
            .last_update
            .map_or(0.0, |last| now.saturating_sub(last) as f32 * 0.001);
        if self.last_update.is_none() {
            self.conditions.discard_pending();
        }
        self.last_update = Some(now);
        if !self.conditions.alive() {
            return;
        }
        let load = self.load();
        self.conditions
            .update(&self.condition_config, dt, activity, &load);
    }

    /// Uses eatable item `id` (section 5): its effects, then one portion
    /// less, the item removed when none remain.
    pub fn eat(&mut self, id: u16) -> io::Result<()> {
        let item = self
            .inventory
            .items
            .iter_mut()
            .find(|i| i.id == id)
            .ok_or_else(|| invalid(format!("no item {id} in the inventory")))?;
        let eatable = item
            .config
            .eatable
            .ok_or_else(|| invalid(format!("{} is not eatable", item.config.section)))?;
        self.conditions.eat(&self.condition_config, &eatable);
        self.used.push(id);
        let left = match item.portions.unwrap_or(0) {
            p if p >= 1 => p - 1,
            _ => 0,
        };
        item.portions = Some(left);
        if left == 0 {
            self.inventory.remove(id);
        }
        Ok(())
    }

    /// The items used up on the player since the last call, oldest first.
    pub fn take_used(&mut self) -> Vec<u16> {
        std::mem::take(&mut self.used)
    }

    /// **Drop** of item `id` (inventory-screen.md section 5.7): nothing for
    /// an item of a quest (`quest_item = true`) or one not in the inventory;
    /// otherwise it leaves its place (put away if in the hands) and the
    /// inventory, lowering the carried weight, and is returned. Where it
    /// goes in the world is the caller's.
    pub fn drop_item(&mut self, id: u16) -> Option<InventoryItem> {
        if self.inventory.item(id)?.config.quest_item {
            return None;
        }
        self.inventory.remove(id)
    }

    /// Writes the state into the player's record (section 6): its id (2.1),
    /// health in the Creature block and update, and the update's radiation:
    /// the condition's × 100 (sav.md 7.4.2). The Trader-like block is the
    /// record's own already.
    pub fn apply_to_record(&self, record: &mut ObjectRecord) -> io::Result<()> {
        let Object::Player(p) = &mut record.object else {
            return Err(invalid(format!(
                "{}: not the player's record",
                record.header.name
            )));
        };
        record.header.id = self.owner.id;
        p.creature.health = self.conditions.health;
        p.update.creature.health = self.conditions.health;
        p.update.radiation = self.conditions.radiation * 100.0;
        Ok(())
    }

    /// How many items it holds (after a New Game, before the bolt: how many
    /// ids its supplies took).
    pub fn item_count(&self) -> usize {
        self.inventory.items.len()
    }

    /// The records of the items a save writes after the player's, in the
    /// order it lists them (3.1; the bolt is never saved), children of
    /// `owner` (the player as its record stands), each with the client data
    /// a save collects from it ([`InventoryItem::client_data`], section 6).
    pub fn item_records(&self, owner: &Owner) -> io::Result<Vec<ObjectRecord>> {
        self.inventory
            .items
            .iter()
            .filter(|i| i.can_be_saved())
            .map(|i| {
                let mut r = i.record(owner)?;
                r.header.client_data = i.client_data();
                Ok(r)
            })
            .collect()
    }

    /// The client data's condition block (section 6): alive, then power,
    /// radiation, morale and psy health, and the wounds (player-hits.md
    /// 5.5): their count's low 8 bits, then each wound's bone (its number's
    /// low 8 bits, 255 for no bone) and its 11 amounts as `q8(amount, 0,
    /// 10)`.
    pub fn condition_block(&self, w: &mut Writer) {
        let c = &self.conditions;
        w.bool8(c.alive());
        if c.alive() {
            for v in [c.power, c.radiation, c.morale, c.psy_health] {
                w.float(v);
            }
            let wounds = &c.wounds.0;
            w.u8(wounds.len() as u8);
            for wound in wounds {
                w.u8(wound.bone.map_or(255, |b| b as u8));
                for &a in &wound.amounts {
                    w.u8(Q8::quantise(a, 0.0, hits::MAX_AMOUNT).0);
                }
            }
        }
    }

    /// The player condition block (section 6): the condition block, alcohol,
    /// the flags (0: tutorial hints and over-weight state are out of scope)
    /// and satiety.
    pub fn player_condition_block(&self, w: &mut Writer) {
        self.condition_block(w);
        w.float(self.conditions.alcohol);
        w.u16(0);
        w.float(self.conditions.satiety);
    }

    /// The active slot as the inventory-owner block stores it
    /// (active-slot.md 8: its `u8`, 0xFF none; the active slot, not the
    /// pending one).
    pub fn active_slot_byte(&self) -> u8 {
        self.inventory.active_slot.unwrap_or(0xFF)
    }
}

/// The condition and hit configuration of the player's record `record`
/// (section 1; player-hits.md 1): its section's `condition_sect`.
fn configs(system: &Config, record: &ObjectRecord) -> io::Result<(ConditionConfig, HitConfig)> {
    let section = &record.header.section;
    let condition_sect = system
        .get(section, "condition_sect")
        .flatten()
        .ok_or_else(|| invalid(format!("[{section}] has no condition_sect")))?;
    Ok((
        ConditionConfig::read(system, condition_sect.trim())?,
        HitConfig::read(system, section, condition_sect.trim())?,
    ))
}

impl Owner {
    /// The player's object as its record `record` places it: its id,
    /// position, game vertex and level node (3.1).
    fn of(record: &ObjectRecord) -> Self {
        let block = record.object.object_block();
        Self {
            id: record.header.id,
            position: record.header.position,
            game_graph_vertex: block.game_graph_vertex,
            level_graph_node: block.level_graph_node,
        }
    }
}

impl InventoryItem {
    /// Whether the item can still be used (inventory-screen.md section 5.7,
    /// believed: it has portions left): an eatable whose portions are not 0.
    /// A count of −1, which every shipped food has, is not 0 (section 5
    /// item 8 uses it up at once).
    pub fn usable(&self) -> bool {
        self.config.is_eatable() && self.portions != Some(0)
    }

    /// The client data's item block (section 6, believed): the place, the
    /// condition, and no physics state.
    pub fn item_block(&self, w: &mut Writer) {
        w.u8(self.place.code());
        w.float(self.condition);
        w.u8(0);
    }

    /// The client data a save collects from the item in the player's
    /// inventory (sav.md 8): for an item, an outfit, a torch or ammunition,
    /// the physics flag 2 (it has no physics shell there) and the item
    /// block; for the PDA, then its display name, written empty (the name
    /// is then composed again). Empty for the weapons, which an empty block
    /// always allows (sav.md 8): their magazine part's shots per burst and
    /// fire-mode index follow the weapon's fire modes, which no spec gives
    /// (TODO(#251)), and the binoculars' and the launcher's parts follow
    /// it. Empty for documents too: section 8 gives no part for them.
    pub fn client_data(&self) -> Vec<u8> {
        let mut w = Writer::new();
        match self.state {
            ItemState::Plain
            | ItemState::Outfit
            | ItemState::Torch { .. }
            | ItemState::Ammunition { .. } => {
                w.u8(NO_PHYSICS_SHELL);
                self.item_block(&mut w);
            }
            ItemState::Pda { .. } => {
                w.u8(NO_PHYSICS_SHELL);
                self.item_block(&mut w);
                w.u8(0);
            }
            ItemState::Weapon(_) | ItemState::Document { .. } | ItemState::Undescribed => {}
        }
        w.into_inner()
    }
}

/// The client data's physics flag of an object without a physics shell
/// (sav.md 8).
pub const NO_PHYSICS_SHELL: u8 = 2;

impl Owner {
    /// The player as its record `record` stands: its id, position, game
    /// vertex and level node, which its items' records take (3.1).
    pub fn of_record(record: &ObjectRecord) -> Self {
        let block = record.object.object_block();
        Self {
            id: record.header.id,
            position: record.header.position,
            game_graph_vertex: block.game_graph_vertex,
            level_graph_node: block.level_graph_node,
        }
    }
}

/// Writes the player's pose into its record `record` as a save collects it
/// (sav.md 8; 1.2 step 1): its feet `position` as the spawn packet's
/// position and the Creature update's (sav.md 7.4.1: the same value), and
/// the first-person `camera`'s yaw and pitch as the Creature update's yaw
/// and pitch, each wrapped into 0 … 2π (sav.md 7.4.1, The player's angles
/// at an ordinary save; the update's yaw is −yaw and its pitch the pitch,
/// as the spawn angles a1 and a0 they stand for at a level change, 1.2 step
/// 2, and world-coordinates.md 2). The spawn packet's angles stay as last
/// read: no update changes them (7.4.1). The update's model yaw and roll
/// stay as the record holds them: which of the online player's values
/// they are is not given (TODO(#1501)).
pub fn apply_pose(
    record: &mut ObjectRecord,
    position: [f32; 3],
    camera: crate::camera::Angles,
) -> io::Result<()> {
    let Object::Player(p) = &mut record.object else {
        return Err(invalid(format!(
            "{}: not the player's record",
            record.header.name
        )));
    };
    record.header.position = position;
    let u = &mut p.update.creature;
    u.position = position;
    u.yaw = wrapped(-camera.yaw);
    u.pitch = wrapped(camera.pitch);
    Ok(())
}

/// `angle` wrapped into 0 … 2π (sav.md 7.4.1: 2π = 6.2831855, the `f32`
/// τ).
pub fn wrapped(angle: f32) -> f32 {
    angle.rem_euclid(std::f32::consts::TAU)
}

/// The camera angles the player takes from its record `record` when it
/// comes online after a load (sav.md 7.4.1): yaw and pitch from the
/// Creature update's yaw and pitch (as [`apply_pose`] writes them), roll 0;
/// each brought into −π … π, the same orientation, the camera limiting its
/// pitch (world-coordinates.md 2). The player's record only.
pub fn loaded_angles(record: &ObjectRecord) -> io::Result<crate::camera::Angles> {
    let Object::Player(p) = &record.object else {
        return Err(invalid(format!(
            "{}: not the player's record",
            record.header.name
        )));
    };
    let near = |a: f32| {
        let a = wrapped(a);
        if a > std::f32::consts::PI {
            a - std::f32::consts::TAU
        } else {
            a
        }
    };
    let u = &p.update.creature;
    Ok(crate::camera::Angles {
        yaw: -near(u.yaw),
        pitch: near(u.pitch),
        roll: 0.0,
    })
}

#[cfg(test)]
pub(crate) mod tests;
