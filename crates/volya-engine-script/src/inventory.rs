// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The inventory as scripts reach it (script API S,
//! docs/behavior/script-api-inventory.md; section numbers are its): the
//! `game_object` members for items, slots, moving items, money,
//! ammunition and attachable items, and the entry points
//! `iterate_inventory` and `inventory_for_each`.
//!
//! What scripts read and change is [`Inventories`]: each owner's
//! inventory (`volya_engine_core`'s [`Inventory`], made on first need,
//! with its slot state, and its money), the state of the items no inventory
//! holds, the items' dropped and enabled marks, and the events members send
//! to the game's server ([`Event`]). The engine serves the take and drop
//! events ([`Scripts::serve_inventory_events`]), takes items into an
//! inventory ([`Scripts::take_item`]) and runs the inventories' update
//! ([`Scripts::update_inventories`]). The `game_object` members are
//! defined by the Lua side (`inventory.lua`) over one hidden Rust function,
//! as the story's are. See docs/architecture/scripts.md, Inventory.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::rc::Rc;

use volya_engine_core::character::active_slot::{RequestKind, can_be_active};
use volya_engine_core::character::condition::Eatable;
use volya_engine_core::character::inventory::{
    GRENADE_SLOT, Inventory, InventoryConfig, InventoryItem, ItemConfig, ItemState, OUTFIT_SLOT,
    Place, SLOT_COUNT,
};
use volya_engine_core::config::{Config, value};
use volya_engine_core::evaluation_functions::Store;
use volya_engine_core::weapons::RecoilKeys;
use volya_engine_formats::cp1251;
use volya_engine_formats::object::Kind;

use crate::classes::ObjectMaker;
use crate::dialogs::{DialogsAndTrade, TradeParameters, trade};
use crate::files::{FileSystem, IniFile};
use crate::game_object::members::Handle;
use crate::game_object::{CREATURE_CLASSES, GameObject, GameObjects, Kinds, ObjectClass};
use crate::loader::Scripts;
use crate::object_factory::class_id;
use crate::services::{EngineServices, Fatal, report_fatal};
use crate::values::Vector;
use crate::{Error, ErrorKind, Value};

/// "No slot" (4).
pub const NO_SLOT: u32 = u32::MAX;

/// The class `CAI_Trader` (3.4).
const TRADER: &str = "CAI_Trader";

/// What the members send to the game's server or ask of the engine, in
/// order ([`Inventories::take_events`]).
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Event 1, the take request (`use` 9.2): `taker` asks for `item`.
    Take { taker: u16, item: u16 },
    /// Event 3: `holder` drops `item` (5.1).
    Drop { holder: u16, item: u16 },
    /// Event 3 served (5.1 step 5): `item` left `holder` and lies in the
    /// world, for the level to drop it (`use` 9.2); `unusable` when it is
    /// an eatable no longer useful as it leaves (no portions left or not
    /// to be taken, script-api-script-and-smart-zones.md 5.2.1: made
    /// invisible; item-physics.md 4.2: it gets no shell).
    Dropped {
        holder: u16,
        item: u16,
        unusable: bool,
    },
    /// Event 1 granted and accepted (`use` 9.2): `taker` now holds `item`.
    Taken { taker: u16, item: u16 },
    /// Event 8: destroy `object`.
    Destroy { object: u16 },
    /// Event 29: put `item` at `position` (5.2).
    PutAt { item: u16, position: [f32; 3] },
    /// `buy_supplies` (5.6 step 4): an item of `section` created at
    /// `holder`'s position with `holder` as its holder (the simulation's
    /// to spawn).
    Create { section: Vec<u8>, holder: u16 },
    /// Event 32: `owner`'s money is now `money` (6).
    Money { owner: u16, money: u32 },
    /// `eat` (5.5 step 2): the eating of `pstate` 5 on `eater`'s
    /// conditions, which are the engine's.
    Eat {
        eater: u16,
        item: u16,
        eatable: Eatable,
    },
    /// `eat` (5.5 step 3): the player's callback 15 `use_object` with the
    /// item, for the engine to raise (spec O).
    UseObject { player: u16, item: u16 },
    /// `enable_attachable_item` (8.1): `item` attached to `holder`'s model
    /// and shown, or detached and hidden.
    Attachment {
        item: u16,
        holder: u16,
        attached: bool,
    },
}

/// An owner's inventory and what goes with it (2.2, 4.1, 6).
#[derive(Clone, Debug, PartialEq)]
pub struct OwnerInventory {
    pub inventory: Inventory,
    /// 32-bit unsigned (6).
    pub money: u32,
    /// The `infinitive` attribute of its specific character's `money`
    /// element (6): the money never falls. The engine sets it.
    pub infinite_money: bool,
    /// Whether the belt counts for `inventory_for_each` (2.2): the
    /// player's.
    pub belt_counts: bool,
    /// Whether the slots count for `inventory_for_each` (2.2): true when
    /// made; the engine clears it on a stalker's (believed when it dies).
    pub slots_count: bool,
    /// The restock record (5.6 step 5): each line's section with its value.
    pub restock: Vec<(Vec<u8>, f32)>,
    /// Stamped by each take (2.2).
    pub changed: u32,
}

/// An item's marks (2.2, 8.1).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Marks {
    /// The dropped mark (5.4).
    pub dropped: bool,
    /// The attachable item's enabled flag (8.1).
    pub enabled: bool,
    /// The item's own flag that keeps it disabled when it is made
    /// independent (script-api-script-and-smart-zones.md 5.2.1): clear at
    /// spawning, set as it is made independent while not useful.
    pub kept_disabled: bool,
}

/// The inventories scripts see, and what their members ask of the server
/// and the engine.
#[derive(Default)]
pub struct Inventories {
    owners: BTreeMap<u16, OwnerInventory>,
    /// The state of the items no inventory holds, made on first need.
    loose: BTreeMap<u16, InventoryItem>,
    marks: BTreeMap<u16, Marks>,
    /// The ammunition items' rounds (7.5), once set from their spawn data;
    /// an item without an entry holds its box size.
    rounds: BTreeMap<u16, u16>,
    /// The stalkers' best-weapon state (8.4).
    best_weapons: BTreeMap<u16, BestWeapon>,
    events: Vec<Event>,
    /// The `infinitive` attribute of owners whose inventory is not made
    /// yet, as they come online (6.1 step 1): taken when it is made.
    infinitive: BTreeMap<u16, bool>,
    /// The low 32 bits of the processor's performance counter, which
    /// seeds `buy_supplies`' generators (5.6 step 4): the engine sets it.
    pub performance_counter: u32,
}

impl Inventories {
    pub fn new() -> Self {
        Self::default()
    }

    /// Owner `id`'s inventory, once made.
    pub fn owner(&self, id: u16) -> Option<&OwnerInventory> {
        self.owners.get(&id)
    }

    /// Owner `id`'s inventory, for the engine to set its money and the
    /// rest; `None` before it is made ([`Scripts::take_item`] makes it).
    pub fn owner_mut(&mut self, id: u16) -> Option<&mut OwnerInventory> {
        self.owners.get_mut(&id)
    }

    /// Runs `f` on owner `id`'s inventory as its weapons reach it
    /// (weapon-reloading.md 2, 4): its ammunition items holding their
    /// rounds now (7.5) while `f` runs, and holding what `f` left them
    /// after; an item `f` marked to be dropped (an emptied box) gets the
    /// dropped mark instead, which the inventories' update serves as
    /// event 3 (5.4). `None` before its inventory is made.
    pub(crate) fn with_ammunition<R>(
        &mut self,
        system: &Config,
        id: u16,
        f: impl FnOnce(&mut Inventory) -> R,
    ) -> Result<Option<R>, String> {
        let Some(owner) = self.owners.get(&id) else {
            return Ok(None);
        };
        let mut now = Vec::new();
        for i in &owner.inventory.items {
            if matches!(i.state, ItemState::Ammunition { .. }) {
                now.push((i.id, self.rounds_of(system, i)?));
            }
        }
        let owner = self.owners.get_mut(&id).expect("got above");
        for (item, rounds) in now {
            if let Some(i) = owner.inventory.items.iter_mut().find(|i| i.id == item) {
                i.state = ItemState::Ammunition {
                    rounds_left: rounds,
                };
            }
        }
        let r = f(&mut owner.inventory);
        for i in &mut owner.inventory.items {
            if let ItemState::Ammunition { rounds_left } = i.state {
                self.rounds.insert(i.id, rounds_left);
            }
            if std::mem::take(&mut i.drop_marked) {
                self.marks.entry(i.id).or_default().dropped = true;
            }
        }
        Ok(Some(r))
    }

    /// The owners' inventories, by id.
    pub fn owners(&self) -> impl Iterator<Item = (u16, &OwnerInventory)> {
        self.owners.iter().map(|(&id, o)| (id, o))
    }

    /// Item `id`'s marks.
    pub fn marks(&self, id: u16) -> Marks {
        self.marks.get(&id).copied().unwrap_or_default()
    }

    /// Clears item `id`'s enabled flag, as the engine does once it has left
    /// its holder (docs/behavior/character-items.md 8.4).
    pub fn disable_attachable(&mut self, id: u16) {
        if let Some(m) = self.marks.get_mut(&id) {
            m.enabled = false;
        }
    }

    /// Gives item `item` the dropped mark (5.4), as `mark_item_dropped`
    /// does: the inventories' update clears it and sends event 3.
    pub(crate) fn mark_dropped(&mut self, item: u16) {
        self.marks.entry(item).or_default().dropped = true;
    }

    /// The events not yet taken, oldest first.
    pub fn events(&self) -> &[Event] {
        &self.events
    }

    /// The events since the last call, oldest first.
    pub fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    /// Stalker `id`'s enemy choice took another enemy (8.4): its best
    /// weapon's mark "chosen" is cleared.
    pub(crate) fn enemy_changed(&mut self, id: u16) {
        if let Some(b) = self.best_weapons.get_mut(&id) {
            b.chosen = false;
        }
    }

    /// The owner whose inventory holds item `item` (its holder).
    pub fn holder(&self, item: u16) -> Option<u16> {
        (self.owners.iter())
            .find(|(_, o)| o.inventory.item(item).is_some())
            .map(|(&id, _)| id)
    }

    /// Item `id`'s state, held or loose.
    pub fn item(&self, id: u16) -> Option<&InventoryItem> {
        (self.owners.values())
            .find_map(|o| o.inventory.item(id))
            .or_else(|| self.loose.get(&id))
    }

    pub(crate) fn item_mut(&mut self, id: u16) -> Option<&mut InventoryItem> {
        for o in self.owners.values_mut() {
            if let Some(i) = o.inventory.items.iter_mut().find(|i| i.id == id) {
                return Some(i);
            }
        }
        self.loose.get_mut(&id)
    }

    /// Forgets object `id`: an item leaves its inventory, an owner's
    /// inventory goes.
    pub fn forget(&mut self, id: u16) {
        self.owners.remove(&id);
        self.infinitive.remove(&id);
        for o in self.owners.values_mut() {
            o.inventory.remove(id);
        }
        self.loose.remove(&id);
        self.marks.remove(&id);
        self.rounds.remove(&id);
        self.best_weapons.remove(&id);
        // A destroyed best weapon is none (our choice: the spec keeps an
        // object, not its absence).
        for b in self.best_weapons.values_mut() {
            if b.weapon == Some(id) {
                b.weapon = None;
            }
        }
    }

    /// Owner `id`'s inventory made on first need (2.2), reading
    /// `[inventory]` from `system`; `player` whether it is the player's.
    pub(crate) fn make_owner(
        &mut self,
        id: u16,
        player: bool,
        system: &Config,
    ) -> Result<&mut OwnerInventory, String> {
        match self.owners.entry(id) {
            Entry::Occupied(o) => Ok(o.into_mut()),
            Entry::Vacant(v) => {
                let config = InventoryConfig::read(system).map_err(|e| e.to_string())?;
                let infinite_money = self.infinitive.remove(&id).unwrap_or(false);
                Ok(v.insert(OwnerInventory {
                    inventory: Inventory::new(config),
                    money: 0,
                    infinite_money,
                    belt_counts: player,
                    slots_count: true,
                    restock: Vec::new(),
                    changed: 0,
                }))
            }
        }
    }

    /// Event 3 (5.1): `holder` drops `item`, as `drop_item` sends it.
    pub(crate) fn drop_event(&mut self, holder: u16, item: u16) {
        self.events.push(Event::Drop { holder, item });
    }

    /// Ammunition item `item`'s rounds now (7.5): those its spawn data
    /// set, or those the engine's reloading left, else its box size; a
    /// missing `box_size` is the reading's error.
    fn rounds_of(&self, system: &Config, item: &InventoryItem) -> Result<u16, String> {
        match self.rounds.get(&item.id) {
            Some(&n) => Ok(n),
            None => {
                let section = &item.config.section;
                let s =
                    (system.section(section)).ok_or_else(|| format!("no section [{section}]"))?;
                let v = s.read("box_size").map_err(|e| e.to_string())?;
                Ok(value::int(v) as u16)
            }
        }
    }

    /// Weapon `item`'s `get_ammo_total()` (7.2) without the further count:
    /// its magazine plus the rounds of its holder's ammunition items of
    /// its ammunition types in the belt and backpack; 0 for an item that
    /// is not a weapon or not held here.
    pub(crate) fn ammo_total(&self, system: &Config, item: u16) -> Result<u32, String> {
        let Some(holder) = self.holder(item) else {
            return Ok(0);
        };
        let inventory = &self.owners[&holder].inventory;
        let Some(weapon) = inventory.item(item).filter(|i| is_weapon(i)) else {
            return Ok(0);
        };
        let mut total = magazine(weapon);
        let types = ammunition_types(system, &weapon.config.section);
        for i in &inventory.items {
            if matches!(i.place, Place::Backpack | Place::Belt)
                && i.config.class_id.kind() == Kind::Ammunition
                && types.contains(&i.config.section)
            {
                total = total.wrapping_add(u32::from(self.rounds_of(system, i)?));
            }
        }
        Ok(total)
    }
}

/// A stalker's best-weapon state (8.4).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct BestWeapon {
    weapon: Option<u16>,
    /// The stored rating.
    rating: f32,
    /// The mark "chosen": clear when made (believed); a change of the
    /// enemy choice's enemy clears it ([`Inventories::enemy_changed`]).
    chosen: bool,
    /// The killing item the update recorded (stalker-combat.md 3.3): the
    /// best weapon step 2 found.
    killing: Option<u16>,
    /// The remembered pick-ups (steps 3, 4).
    to_take: Option<u16>,
    ammo_to_take: Option<u16>,
}

/// What a stalker's best-weapon update recorded (8.4), for the engine's
/// combat (stalker-combat.md 3.3): the best weapon, the killing item, the
/// weapon to take and the ammunition to take.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct WeaponChoice {
    pub best: Option<u16>,
    pub killing: Option<u16>,
    pub to_take: Option<u16>,
    pub ammo_to_take: Option<u16>,
}

/// What the members share.
#[derive(Clone)]
pub(crate) struct Context {
    pub state: Rc<RefCell<Inventories>>,
    pub objects: Rc<RefCell<GameObjects>>,
    pub services: Rc<RefCell<EngineServices>>,
    pub files: Rc<RefCell<FileSystem>>,
    pub dialogs: Option<Rc<RefCell<DialogsAndTrade>>>,
    pub fatal: Rc<RefCell<Option<String>>>,
    /// The store of evaluation functions (8.5), the game object basics'.
    pub evaluation_store: Rc<RefCell<Option<Store>>>,
}

type Results = Result<Vec<Value>, String>;

impl Context {
    fn stopped(&self) -> Result<(), String> {
        match &*self.fatal.borrow() {
            Some(message) => Err(message.clone()),
            None => Ok(()),
        }
    }

    fn report(&self, function: &str, line: u32, description: &str, arguments: &[&str]) -> String {
        report_fatal(
            &self.services,
            &self.fatal,
            Fatal {
                function,
                file: file!(),
                line,
                expression: "fatal error",
                description,
                arguments,
            },
        )
    }

    /// A fatal error standing for a crash the spec believes (our wording).
    fn crash(&self, function: &str, text: &str) -> String {
        self.report(function, line!(), "<no expression>", &[text])
    }

    /// A failed check (`console-log` 3.8): fatal.
    fn failed_check(&self, function: &str, description: &str) -> String {
        self.report(function, line!(), description, &[])
    }

    /// A failed check of `expression` with a message (`console-log` 3.8):
    /// fatal.
    fn check_failed(&self, function: &str, expression: &str, description: &str) -> String {
        report_fatal(
            &self.services,
            &self.fatal,
            Fatal {
                function,
                file: file!(),
                line: line!(),
                expression,
                description,
                arguments: &[],
            },
        )
    }

    fn system(&self) -> Rc<Config> {
        Rc::clone(&self.files.borrow().system)
    }

    fn log(&self, line: &str) {
        self.services.borrow_mut().console.log_mut().write(line);
    }
}

/// The section of `object`, decoded.
fn section_of(object: &GameObject) -> Option<String> {
    object.section.as_deref().map(cp1251::decode)
}

/// The kind of class id the section of `object` names, if any.
fn class_kind(system: &Config, object: &GameObject) -> Option<(Kind, String)> {
    let section = section_of(object)?;
    let class = system.get(&section, "class").flatten()?.trim().to_owned();
    let id = volya_engine_formats::object::ClassId::new(&class).ok()?;
    Some((id.kind(), class))
}

/// The item query (2.1): the item classes of M 2.2, and every object whose
/// section's class id is an item's.
fn is_item(system: &Config, object: &GameObject) -> bool {
    object.kinds.has(Kinds::ITEM)
        || class_kind(system, object).is_some_and(|(kind, _)| is_item_kind(kind))
}

/// Whether a class id of kind `kind` is an item's.
fn is_item_kind(kind: Kind) -> bool {
    use Kind::*;
    matches!(
        kind,
        Item | Torch
            | Pda
            | Document
            | Outfit
            | Ammunition
            | Knife
            | MagazineWeapon
            | WeaponWithGrenadeLauncher
            | Shotgun
    )
}

fn is_owner(object: &GameObject) -> bool {
    object.kinds.has(Kinds::INVENTORY_OWNER)
}

fn is_trader(object: &GameObject) -> bool {
    matches!(object.class, ObjectClass::Named(TRADER))
}

fn health(object: &GameObject) -> f32 {
    object.entity.as_ref().map_or(1.0, |e| e.health)
}

/// Whether item `item` is a weapon (2.1): the 19 weapon classes, the knife
/// and the binoculars included.
fn is_weapon(item: &InventoryItem) -> bool {
    item.config.is_weapon()
}

/// A magazine weapon (2.1): a weapon but the knife.
fn is_magazine_weapon(item: &InventoryItem) -> bool {
    is_weapon(item) && item.config.class_id.kind() != Kind::Knife
}

/// "Rounded" (1.2): to the nearest integer, ties to even (believed), then
/// modulo 2³².
pub fn rounded(n: f64) -> u32 {
    n.round_ties_even() as i64 as u32
}

/// "Made an integer" (1.2): truncated toward zero (believed).
fn integer(n: f64) -> i32 {
    n as i32
}

fn arg(args: &[Value], i: usize) -> &Value {
    args.get(i).unwrap_or(&Value::Nil)
}

fn number(args: &[Value], i: usize, what: &str) -> Result<f64, String> {
    match arg(args, i) {
        Value::Number(n) => Ok(*n),
        _ => Err(format!("{what}: number expected")),
    }
}

/// A handle argument: `None` for nil (each member tests it, depends on A).
fn handle(
    maker: &ObjectMaker,
    args: &[Value],
    i: usize,
    what: &str,
) -> Result<Option<u16>, String> {
    match arg(args, i) {
        Value::Nil => Ok(None),
        v => maker
            .get::<Handle>(v)
            .map(|h| Some(h.id))
            .ok_or_else(|| format!("{what}: game object expected")),
    }
}

fn one(v: Value) -> Results {
    Ok(vec![v])
}

fn whole(n: u32) -> Results {
    one(Value::Number(f64::from(n)))
}

fn boolean(b: bool) -> Results {
    one(Value::Boolean(b))
}

fn nothing() -> Results {
    Ok(Vec::new())
}

/// The state the raw function works on, borrowed once.
struct Call<'a> {
    ctx: &'a Context,
    objects: &'a mut GameObjects,
    state: &'a mut Inventories,
    system: Rc<Config>,
}

impl Call<'_> {
    fn object(&self, id: u16) -> Result<&GameObject, String> {
        self.objects
            .get(id)
            .ok_or_else(|| format!("game object {id} no longer exists"))
    }

    fn is_item(&self, id: u16) -> bool {
        self.objects
            .get(id)
            .is_some_and(|o| is_item(&self.system, o))
    }

    fn is_owner(&self, id: u16) -> bool {
        self.objects.get(id).is_some_and(is_owner)
    }

    fn handle(&self, id: Option<u16>) -> Value {
        self.objects.handle_value(id)
    }

    /// Owner `id`'s inventory, made on first need (2.2).
    fn owner(&mut self, id: u16) -> Result<&mut OwnerInventory, String> {
        make_owner(self.ctx, self.objects, self.state, &self.system, id)
    }

    /// Item `id`'s state, made from its section on first need.
    fn item(&mut self, id: u16) -> Result<&mut InventoryItem, String> {
        make_item(self.ctx, self.objects, self.state, &self.system, id)?;
        Ok(self.state.item_mut(id).expect("made above"))
    }
}

fn make_owner<'a>(
    ctx: &Context,
    objects: &GameObjects,
    state: &'a mut Inventories,
    system: &Config,
    id: u16,
) -> Result<&'a mut OwnerInventory, String> {
    let player = objects.get(id).is_some_and(|o| o.kinds.has(Kinds::PLAYER));
    (state.make_owner(id, player, system)).map_err(|e| ctx.failed_check("CInventory", &e))
}

fn make_item(
    ctx: &Context,
    objects: &GameObjects,
    state: &mut Inventories,
    system: &Config,
    id: u16,
) -> Result<(), String> {
    if state.item(id).is_some() {
        return Ok(());
    }
    let object = objects
        .get(id)
        .ok_or_else(|| format!("game object {id} no longer exists"))?;
    let section = section_of(object).unwrap_or_default();
    // A missing key is fatal (ltx-config.md 11).
    let config = ItemConfig::read(system, &section)
        .map_err(|e| ctx.failed_check("CInventoryItem", &e.to_string()))?;
    let item = InventoryItem::create(
        config,
        id,
        None,
        volya_engine_core::character::inventory::NO_ID,
        "",
    );
    state.loose.insert(id, item);
    Ok(())
}

/// Takes item `item` into owner `owner`'s inventory (2.2, `pstate` 3.3):
/// appended to its list of all items, its dropped mark cleared, the
/// inventory stamped as changed, the object's parent the owner.
fn take(
    ctx: &Context,
    objects: &mut GameObjects,
    state: &mut Inventories,
    system: &Config,
    owner: u16,
    item: u16,
) -> Result<(), String> {
    make_item(ctx, objects, state, system, item)?;
    let taken = match state.loose.remove(&item) {
        Some(i) => i,
        None => {
            let holder = state.holder(item).expect("held when not loose");
            if holder == owner {
                return Ok(());
            }
            let removed = state
                .owners
                .get_mut(&holder)
                .and_then(|o| o.inventory.remove(item))
                .expect("held");
            if let Some(s) = objects
                .get_mut(holder)
                .and_then(|o| o.movement.stalker.as_mut())
            {
                s.handler.lost(item);
            }
            removed
        }
    };
    let player = objects
        .get(owner)
        .is_some_and(|o| o.kinds.has(Kinds::PLAYER));
    let inventory = make_owner(ctx, objects, state, system, owner)?;
    inventory.inventory.take(taken);
    inventory.changed = inventory.changed.wrapping_add(1);
    if !player && let Some(i) = (inventory.inventory.items.iter_mut()).find(|i| i.id == item) {
        taken_by_other(i);
    }
    // A stalker's item handler, after the inventory's own step
    // (stalker-weapons.md 2.6); then its shot effect set up from a
    // weapon (4.5).
    if let Some(i) = inventory.inventory.item(item)
        && let Some(s) = objects
            .get_mut(owner)
            .and_then(|o| o.movement.stalker.as_mut())
    {
        s.handler.taken(i);
        if i.weapon.is_some() {
            let keys = RecoilKeys::read(system, &i.config.section).map_err(|e| e.to_string())?;
            s.shot_effect.set_up(keys.stalker_values());
        }
    }
    state.marks.entry(item).or_default().dropped = false;
    // Attached to a parent: out of the spatial index (object-visibility.md
    // 2.1) and disabled (script-api-script-and-smart-zones.md 5.2.1).
    objects.attach(item, owner);
    if let Some(o) = objects.get_mut(item) {
        o.set_enabled(false);
    }
    Ok(())
}

/// Item `i` taken by a holder that is not the player: its first-person
/// model is not active (hud-first-person-model.md 2), and a weapon with
/// fire modes gets the queue −1 (weapon-firing.md 5.2).
fn taken_by_other(i: &mut InventoryItem) {
    if let Some(hud) = i.hud_mut() {
        hud.taken(false);
    }
    if let Some(w) = &mut i.weapon {
        w.taken_by_other();
    }
}

/// The class ids of the eatable items (script-api-script-and-smart-zones.md
/// 5.2.1).
const EATABLE_ITEMS: [&str; 5] = ["II_FOOD", "II_BOTTL", "II_MEDKI", "II_BANDG", "II_ANTIR"];
/// The class ids of the ammunition boxes (5.2.1).
const AMMUNITION_BOXES: [&str; 4] = ["AMMO", "A_VOG25", "A_OG7B", "A_M209"];

/// Whether item `i`'s section's class is one of `ids`.
fn of_class(i: &InventoryItem, ids: &[&str]) -> bool {
    ids.contains(&i.config.class_id.as_str())
}

/// Whether loose item `i` is useful as it is made independent
/// (script-api-script-and-smart-zones.md 5.2.1): an eatable item while its
/// can-take flag is set (item-physics.md 4.2: cleared only by its
/// section's `can_take` false, set when absent) and its portions left are
/// not 0, an ammunition box while it holds rounds; any other item.
fn useful(system: &Config, state: &Inventories, i: &InventoryItem) -> bool {
    if of_class(i, &EATABLE_ITEMS) {
        let can_take =
            (system.get(&i.config.section, "can_take").flatten()).is_none_or(value::bool);
        // Set from the section's `eat_portions_num` at spawning.
        let portions = i.portions.or(i.config.eatable.map(|e| e.eat_portions_num));
        can_take && portions != Some(0)
    } else if of_class(i, &AMMUNITION_BOXES) {
        state
            .rounds
            .get(&i.id)
            .copied()
            .unwrap_or(i.config.box_size)
            != 0
    } else {
        true
    }
}

/// Item `item` leaves its holder's inventory and lies in the world: made
/// independent, it is enabled again unless its own flag is set
/// (script-api-script-and-smart-zones.md 5.2.1), which it gets now when it
/// is not useful ([`useful`]): a not useful eatable item is also made
/// invisible and disabled; a not useful ammunition box, when it is local
/// and not being destroyed, asks for its own destruction.
fn release(objects: &mut GameObjects, state: &mut Inventories, system: &Config, item: u16) {
    if let Some(holder) = state.holder(item)
        && let Some(i) = state
            .owners
            .get_mut(&holder)
            .and_then(|o| o.inventory.remove(item))
    {
        let mut i = i;
        i.place = Place::None;
        state.loose.insert(item, i);
        // A stalker's item handler, after the inventory's own step
        // (stalker-weapons.md 2.6).
        if let Some(s) = objects
            .get_mut(holder)
            .and_then(|o| o.movement.stalker.as_mut())
        {
            s.handler.lost(item);
        }
    }
    // Back in the spatial index, its sphere taken anew (object-visibility.md
    // 2.1).
    objects.detach(item);
    let Some(o) = objects.get_mut(item) else {
        return;
    };
    let not_useful = (state.loose.get(&item))
        .filter(|i| !useful(system, state, i))
        .map(|i| of_class(i, &AMMUNITION_BOXES));
    if let Some(ammunition_box) = not_useful {
        state.marks.entry(item).or_default().kept_disabled = true;
        if !ammunition_box {
            o.visible = false;
            o.set_enabled(false);
        } else if o.local && !o.destroying {
            state.events.push(Event::Destroy { object: item });
        }
    }
    if !state.marks(item).kept_disabled {
        o.set_enabled(true);
    }
}

/// The money owner `o` has once set to `new` (6): never lower with the
/// `infinitive` attribute, compared as unsigned.
fn settled_money(o: &OwnerInventory, new: u32) -> u32 {
    if o.infinite_money {
        o.money.max(new)
    } else {
        new
    }
}

/// Sets owner `id`'s money to `new` (6): never lower with the
/// `infinitive` attribute; event 32 sent.
fn set_money(state: &mut Inventories, id: u16, new: u32) {
    let Some(o) = state.owners.get_mut(&id) else {
        return;
    };
    o.money = settled_money(o, new);
    let money = o.money;
    state.events.push(Event::Money { owner: id, money });
}

/// Registers the raw function and the Lua side.
fn register(scripts: &mut Scripts, ctx: &Context) -> Result<(), Error> {
    let lua = scripts.lua_mut();
    let c = ctx.clone();
    lua.register_with_objects("__volya_inventory", move |maker, args| raw(&c, maker, args))?;
    lua.exec("=inventory", include_bytes!("inventory.lua"))
        .map(drop)
}

/// The engine part of the Lua side's members: `args[0]` names it,
/// `args[1]` is the member's object.
fn raw(ctx: &Context, maker: &ObjectMaker, args: &[Value]) -> Results {
    let op = match arg(args, 0) {
        Value::String(op) => String::from_utf8_lossy(op).into_owned(),
        _ => return Err("inventory: operation expected".into()),
    };
    let op = op.as_str();
    if op == "fatal" {
        // A failing script function (3.3): fatal as D 1.2.
        let text = match arg(args, 1) {
            Value::String(s) => String::from_utf8_lossy(s).into_owned(),
            _ => String::new(),
        };
        let message = format!("LUA error: {text}");
        *ctx.fatal.borrow_mut() = Some(message.clone());
        return one(Value::String(message.into_bytes()));
    }
    ctx.stopped()?;
    if op == "crash" {
        return Err(ctx.crash(op, "the function is nil"));
    }
    let id = handle(maker, args, 1, op)?.ok_or_else(|| format!("{op}: game object expected"))?;
    let args = args.get(2..).unwrap_or(&[]);
    let system = ctx.system();
    let mut objects = ctx.objects.borrow_mut();
    let mut state = ctx.state.borrow_mut();
    let mut call = Call {
        ctx,
        objects: &mut objects,
        state: &mut state,
        system,
    };
    let c = &mut call;
    let owner = c.is_owner(id);
    match op {
        // 3.1, 3.2.
        "object_count" => {
            if !owner {
                return whole(0);
            }
            let n = c.owner(id)?.inventory.items.len();
            whole(n as u32)
        }
        "object" => {
            if !owner {
                return one(Value::Nil);
            }
            let items = &c.owner(id)?.inventory.items;
            let found = match arg(args, 0) {
                Value::Number(i) => {
                    let i = integer(*i);
                    usize::try_from(i)
                        .ok()
                        .and_then(|i| items.get(i))
                        .map(|i| i.id)
                }
                Value::String(name) => {
                    let name = cp1251::decode(name);
                    items
                        .iter()
                        .find(|i| i.config.section == name)
                        .map(|i| i.id)
                }
                _ => return Err("object: no form of it takes these arguments".into()),
            };
            one(c.handle(found))
        }
        // 3.3: the items' handles, in list order; nil for a non-owner.
        "iterate_inventory" => {
            if !owner {
                return one(Value::Nil);
            }
            let ids: Vec<u16> = c.owner(id)?.inventory.items.iter().map(|i| i.id).collect();
            one(list(c, &ids))
        }
        "inventory_for_each" => {
            if !owner {
                return one(Value::Nil);
            }
            let ids = offered(c, id)?;
            one(list(c, &ids))
        }
        // 4.
        "item_in_slot" => {
            let n = rounded(number(args, 0, op)?);
            if !owner || n as usize >= SLOT_COUNT {
                return one(Value::Nil);
            }
            let found = c.owner(id)?.inventory.slots[n as usize];
            one(c.handle(found))
        }
        "active_slot" => {
            if !owner {
                return whole(0);
            }
            let active = c.owner(id)?.inventory.active_slot;
            whole(active.map_or(NO_SLOT, u32::from))
        }
        "active_item" => {
            if !owner {
                return one(Value::Nil);
            }
            let found = c.owner(id)?.inventory.in_hands();
            one(c.handle(found))
        }
        "activate_slot" => {
            let n = rounded(number(args, 0, op)?);
            if owner {
                activate_slot(c, id, n)?;
            }
            nothing()
        }
        "get_current_outfit" => {
            if !owner {
                return one(Value::Nil);
            }
            let found = c.owner(id)?.inventory.slots[usize::from(OUTFIT_SLOT)];
            one(c.handle(found))
        }
        "get_current_outfit_protection" => {
            let t = integer(number(args, 0, op)?);
            if !owner {
                return one(Value::Number(0.0));
            }
            let inventory = &c.owner(id)?.inventory;
            let Some(outfit) = inventory.slots[usize::from(OUTFIT_SLOT)] else {
                // Believed a crash (4).
                return Err(ctx.crash(op, "slot 6 is empty"));
            };
            let item = inventory.item(outfit).expect("in its slot");
            let Some(p) = &item.config.protection else {
                return one(Value::Number(0.0));
            };
            // `t` outside 0 … 10 reads beyond the table (believed): fatal
            // here (our wording).
            let Some(&p_t) = usize::try_from(t).ok().and_then(|t| p.protections.get(t)) else {
                return Err(ctx.crash(op, "no such hit type"));
            };
            let condition = item.condition;
            one(Value::Number(f64::from(1.0 - (1.0 - p_t * condition))))
        }
        // 5.
        "drop_item" => {
            if let Some(item) = handle(maker, args, 0, op)? {
                drop_item(c, id, item);
            }
            nothing()
        }
        "drop_item_and_teleport" => {
            let item = handle(maker, args, 0, op)?;
            let position = maker
                .get::<Vector>(arg(args, 1))
                .ok_or_else(|| format!("{op}: vector expected"))?;
            if let Some(item) = item {
                drop_item(c, id, item);
                c.state.events.push(Event::PutAt {
                    item,
                    position: [position.x, position.y, position.z],
                });
            }
            nothing()
        }
        "transfer_item" => {
            let item = handle(maker, args, 0, op)?;
            let to = handle(maker, args, 1, op)?;
            if let (Some(item), Some(to)) = (item, to)
                && c.is_item(item)
            {
                c.state.events.push(Event::Drop { holder: id, item });
                c.state.events.push(Event::Take { taker: to, item });
            }
            nothing()
        }
        "mark_item_dropped" | "marked_dropped" => {
            let item = handle(maker, args, 0, op)?;
            let Some(item) = item.filter(|&i| owner && c.is_item(i)) else {
                return if op == "marked_dropped" {
                    boolean(false)
                } else {
                    nothing()
                };
            };
            if op == "marked_dropped" {
                return boolean(c.state.marks(item).dropped);
            }
            c.state.marks.entry(item).or_default().dropped = true;
            nothing()
        }
        "eat" => {
            if let Some(item) = handle(maker, args, 0, op)?
                && owner
                && c.is_item(item)
            {
                eat(c, id, item)?;
            }
            nothing()
        }
        "buy_supplies" => {
            let ini = match arg(args, 0) {
                Value::Nil => None,
                v => Some(
                    maker
                        .get::<IniFile>(v)
                        .ok_or_else(|| format!("{op}: ini_file expected"))?,
                ),
            };
            let Value::String(section) = arg(args, 1) else {
                return Err(format!("{op}: text expected"));
            };
            if owner {
                buy_supplies(c, id, ini, section)?;
            }
            nothing()
        }
        // 6.
        "money" => {
            if !owner {
                return Err(ctx.crash(op, "the object is not an inventory owner"));
            }
            whole(c.owner(id)?.money)
        }
        "give_money" => {
            let n = integer(number(args, 0, op)?);
            if !owner {
                return Err(ctx.crash(op, "the object is not an inventory owner"));
            }
            let new = c.owner(id)?.money.wrapping_add(n as u32);
            set_money(c.state, id, new);
            nothing()
        }
        "transfer_money" => {
            let n = integer(number(args, 0, op)?) as u32;
            let Some(to) = handle(maker, args, 1, op)? else {
                return nothing();
            };
            if !owner || !c.is_owner(to) {
                return Err(ctx.crash(op, "the object is not an inventory owner"));
            }
            let new = c.owner(id)?.money.wrapping_sub(n);
            set_money(c.state, id, new);
            let new = c.owner(to)?.money.wrapping_add(n);
            set_money(c.state, to, new);
            nothing()
        }
        // 7.
        "get_ammo_in_magazine" => {
            if !c.is_item(id) {
                return whole(0);
            }
            whole(magazine(c.item(id)?))
        }
        "get_ammo_total" => {
            if !c.is_item(id) {
                return whole(0);
            }
            whole(ammo_total(c, id)?)
        }
        "set_ammo_elapsed" => {
            let n = integer(number(args, 0, op)?);
            if !c.is_item(id) {
                return nothing();
            }
            let item = c.item(id)?;
            if let ItemState::Weapon(w) = &mut item.state {
                // A negative count is believed to run out of memory: fatal
                // here (our wording); the magazine's count is 16-bit.
                let Ok(n) = u16::try_from(n) else {
                    return Err(ctx.crash(op, "out of memory"));
                };
                w.ammo_in_magazine = n;
            }
            nothing()
        }
        "unload_magazine" => {
            // No stalker's dying-fire flag is ever set here (7.4).
            if c.is_item(id) {
                let item = c.item(id)?;
                if is_magazine_weapon(item)
                    && let ItemState::Weapon(w) = &mut item.state
                {
                    w.ammo_in_magazine = 0;
                }
            }
            nothing()
        }
        // 8.
        "enable_attachable_item" => {
            let b = match arg(args, 0) {
                Value::Boolean(b) => *b,
                _ => return Err(format!("{op}: boolean expected")),
            };
            if c.is_item(id) {
                enable_attachable(c, id, b);
            }
            nothing()
        }
        "attachable_item_enabled" => boolean(c.is_item(id) && c.state.marks(id).enabled),
        "is_inv_box_empty" => {
            let object = c.object(id)?;
            let inv_box = matches!(object.class, ObjectClass::Unnamed(i) if i == class_id(b"O_INVBOX"))
                || class_kind(&c.system, object).is_some_and(|(_, class)| class == "O_INVBOX");
            boolean(inv_box && !c.objects.iter().any(|o| o.parent == Some(id)))
        }
        // 8.3: a fighter's item memory's selection.
        "best_item" => {
            let object = c.object(id)?;
            let chosen = (object.kinds.has(Kinds::FIGHTER))
                .then(|| c.objects.senses.creatures.get(&id))
                .flatten()
                .and_then(|s| s.memory.items.chosen);
            one(c.handle(chosen))
        }
        "best_weapon" => {
            let object = c.object(id)?;
            if !object.kinds.has(Kinds::STALKER) || health(object) <= 0.0 {
                return one(Value::Nil);
            }
            let weapon = best_weapon(c, id)?;
            one(c.handle(weapon))
        }
        _ => Err(format!("inventory: unknown operation {op}")),
    }
}

/// The handles of `ids` as a list.
fn list(c: &Call, ids: &[u16]) -> Value {
    Value::Table(
        ids.iter()
            .enumerate()
            .map(|(i, &id)| (Value::Number((i + 1) as f64), c.handle(Some(id))))
            .collect(),
    )
}

/// The items owner `id` offers for trade (3.4), in order: the backpack,
/// the belt when it counts, the slots' items in slot order (every slot that
/// is not persistent, and slot 3).
fn offered(c: &mut Call, id: u16) -> Result<Vec<u16>, String> {
    let object = c.object(id)?.clone();
    let own = object
        .owner
        .as_ref()
        .map(|o| o.trade.clone())
        .unwrap_or_default();
    let defaults = default_trade(c)?;
    let system = Rc::clone(&c.system);
    let inventory = c.owner(id)?;
    let belt_counts = inventory.belt_counts;
    let slots_count = inventory.slots_count;
    let inventory = &inventory.inventory;
    let mut ids: Vec<u16> = (inventory.items.iter())
        .filter(|i| i.place == Place::Backpack)
        .map(|i| i.id)
        .collect();
    if belt_counts {
        ids.extend(&inventory.belt);
    }
    let slots = if slots_count {
        &inventory.slots[..]
    } else {
        &[]
    };
    for (slot, item) in slots.iter().enumerate() {
        let slot = slot as u8;
        if let Some(item) = item
            && (!inventory.is_persistent(slot) || slot == GRENADE_SLOT)
        {
            ids.push(*item);
        }
    }
    let can_trade = |section: &str| {
        system
            .get(section, "can_trade")
            .flatten()
            .is_none_or(value::bool)
    };
    let allowed = |item: &InventoryItem| {
        let section = cp1251::encode(&item.config.section)
            .unwrap_or_else(|| item.config.section.as_bytes().to_vec());
        // The sell part's item lists (docs/behavior/trade-lists.md 2.2).
        let by_lists = trade::item_factors(&own.sell, &defaults.sell, &section).is_some();
        let dead = health(&object) <= 0.0;
        if object.kinds.has(Kinds::STALKER) {
            // A live stalker's own keep choice is spec X's: none here.
            !dead || trade::shown(&own.show, &defaults.show, &section)
        } else if is_trader(&object) {
            dead || (item.config.class_id.as_str() != "D_PDA" && by_lists)
        } else {
            by_lists
        }
    };
    Ok(ids
        .into_iter()
        .filter(|&i| {
            inventory.item(i).is_some_and(|item| {
                can_trade(&item.config.section) && !item.config.quest_item && allowed(item)
            })
        })
        .collect())
}

/// The default trade parameters (script API R 5.2), made on first use.
fn default_trade(c: &Call) -> Result<TradeParameters, String> {
    let Some(dialogs) = &c.ctx.dialogs else {
        return Ok(TradeParameters::default());
    };
    let mut d = dialogs.borrow_mut();
    if d.default_trade.is_none() {
        let made = TradeParameters::defaults(&c.system)
            .map_err(|key| c.ctx.failed_check("CTradeParameters", &key))?;
        d.default_trade = Some(made);
    }
    Ok(d.default_trade.clone().expect("made above"))
}

/// `activate_slot(n)` (4.1): the inventory's request
/// (docs/behavior/active-slot.md 2.1); a slot outside the slots is a failed
/// check.
fn activate_slot(c: &mut Call, id: u16, n: u32) -> Result<(), String> {
    if n != NO_SLOT && n as usize >= SLOT_COUNT {
        return Err(c.ctx.failed_check("activate_slot", "slot out of range"));
    }
    let slot = (n != NO_SLOT).then_some(n as u8);
    if slot.is_some_and(|s| !can_be_active(s)) {
        return Ok(());
    }
    c.owner(id)?.inventory.request(slot, RequestKind::Other);
    Ok(())
}

/// The generator of `original-determinism` 2.2: a draw 0 … 32,767.
fn draw(s: &mut u32) -> u16 {
    *s = s.wrapping_mul(214_013).wrapping_add(2_531_011);
    ((*s >> 16) & 32_767) as u16
}

/// `buy_supplies(ini, section)` (5.6).
fn buy_supplies(c: &mut Call, id: u16, ini: Option<IniFile>, section: &[u8]) -> Result<(), String> {
    let ctx = c.ctx;
    // Step 1: every item destroyed, but the bolt and a PDA `obj` owned
    // first.
    let o = c.owner(id)?;
    let destroyed: Vec<u16> = (o.inventory.items.iter())
        .filter(|i| {
            let pda_of_owner = matches!(
                i.state,
                ItemState::Pda { original_owner_id, .. } if original_owner_id == id
            );
            !i.config.is_bolt() && !pda_of_owner
        })
        .map(|i| i.id)
        .collect();
    // Step 2.
    o.restock.clear();
    c.state.events.extend(
        destroyed
            .into_iter()
            .map(|object| Event::Destroy { object }),
    );
    // Step 3: `ini` = nil is believed a crash; a missing section fatal (F 2.4).
    let Some(ini) = ini else {
        return Err(ctx.crash("buy_supplies", "the ini_file is nil"));
    };
    let name = cp1251::decode(section);
    let Some(found) = ini.0.section(&name) else {
        return Err(ctx.failed_check(
            "CInifile::r_section",
            &format!("Can't open section '{name}'"),
        ));
    };
    // In the section's sorted order (F 3.7's `r_line`).
    let lines: Vec<(String, String)> = (found.entries())
        .map(|e| (e.key().to_owned(), e.value().unwrap_or("").to_owned()))
        .collect();
    let mut record = Vec::new();
    for (item, v) in lines {
        let mut parts = v.split(',');
        let count = value::int(parts.next().unwrap_or("").trim()) as u32;
        let probability = value::float(parts.next().unwrap_or("").trim());
        // Step 4: a generator of its own per line.
        let mut s = c.state.performance_counter;
        let mut k: u32 = 0;
        let mut checked = false;
        for _ in 0..count {
            if f32::from(draw(&mut s)) / 32_767.0 <= probability {
                if !checked {
                    let names_item = (c.system.get(&item, "class").flatten())
                        .and_then(|class| {
                            volya_engine_formats::object::ClassId::new(class.trim()).ok()
                        })
                        .is_some_and(|id| is_item_kind(id.kind()));
                    if !names_item {
                        return Err(ctx.failed_check("buy_supplies", "the section names no item"));
                    }
                    checked = true;
                }
                k += 1;
                c.state.events.push(Event::Create {
                    section: crate::game_object::game_bytes(&item),
                    holder: id,
                });
            }
        }
        // Step 5, both unsigned.
        let value = count as f32 / (k as f32).max(0.3) * probability;
        record.push((crate::game_object::game_bytes(&item), value));
    }
    c.owner(id)?.restock = record;
    Ok(())
}

/// `drop_item(item)` (5.1): event 3 for an owner and an item.
fn drop_item(c: &mut Call, id: u16, item: u16) {
    if c.is_owner(id) && c.is_item(item) {
        c.state.events.push(Event::Drop { holder: id, item });
    }
}

/// `eat(item)` (5.5 steps 1 to 4).
fn eat(c: &mut Call, id: u16, item: u16) -> Result<(), String> {
    let ctx = c.ctx;
    let object = c.object(id)?.clone();
    let inventory = c.owner(id)?;
    let Some(held) = inventory.inventory.items.iter_mut().find(|i| i.id == item) else {
        return Err(ctx.failed_check("eat", "the item is not in the inventory"));
    };
    let Some(eatable) = held.config.eatable else {
        return Err(ctx.failed_check("eat", "the item is not eatable"));
    };
    if !object.kinds.has(Kinds::LIVING) {
        return Err(ctx.failed_check("eat", "the object is not living"));
    }
    // `pstate` 5 step 8: the remaining portions.
    let portions = held.portions.get_or_insert(eatable.eat_portions_num);
    *portions = if *portions >= 1 { *portions - 1 } else { 0 };
    let used_up = *portions == 0;
    c.state.events.push(Event::Eat {
        eater: id,
        item,
        eatable,
    });
    // B's game type is single-player here.
    if object.kinds.has(Kinds::PLAYER) {
        c.state.events.push(Event::UseObject { player: id, item });
    }
    if used_up {
        c.state.events.push(Event::Drop { holder: id, item });
        c.state.events.push(Event::Destroy { object: item });
    }
    Ok(())
}

/// The rounds in a weapon's magazine (7.1): 0 for any other item.
fn magazine(item: &InventoryItem) -> u32 {
    match &item.state {
        ItemState::Weapon(w) if is_weapon(item) => u32::from(w.ammo_in_magazine),
        _ => 0,
    }
}

/// A weapon section's ammunition types (7.2): the comma-separated items of
/// its `ammo_class`, spaces around them dropped (believed); none without
/// the key.
fn ammunition_types(system: &Config, section: &str) -> Vec<String> {
    (system.get(section, "ammo_class").flatten())
        .map(|v| {
            (v.split(','))
                .map(|t| t.trim().to_owned())
                .filter(|t| !t.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// A section's `ef_weapon_type`, unsigned: 4,294,967,295 when absent
/// (8.5).
fn weapon_type(system: &Config, section: &str) -> u32 {
    (system.get(section, "ef_weapon_type").flatten()).map_or(u32::MAX, |v| value::int(v) as u32)
}

/// An ammunition item's box size (7.5): its section's `box_size`, read as
/// an integer and kept as 16 bits; a missing key is fatal (ltx-config.md
/// 11).
fn box_size(ctx: &Context, system: &Config, section: &str) -> Result<u16, String> {
    let s = (system.section(section))
        .ok_or_else(|| ctx.failed_check("ammunition", &format!("no section [{section}]")))?;
    let v = s
        .read("box_size")
        .map_err(|e| ctx.failed_check("ammunition", &e.to_string()))?;
    Ok(value::int(v) as u16)
}

/// Ammunition item `item`'s rounds now (7.5): those its spawn data set, or
/// for the player's items those the engine's reloading left
/// ([`Scripts::set_owner_inventory`]), else its box size. The server's
/// update data never reaches the scripts.
fn rounds(c: &Call, item: &InventoryItem) -> Result<u16, String> {
    match c.state.rounds.get(&item.id) {
        Some(&n) => Ok(n),
        None => box_size(c.ctx, &c.system, &item.config.section),
    }
}

/// `get_ammo_total()` (7.2): the magazine, plus the rounds of the holder's
/// ammunition items in its belt and backpack of the weapon's ammunition
/// types, each at its rounds now; the holder's further count is
/// unestablished: none.
fn ammo_total(c: &mut Call, id: u16) -> Result<u32, String> {
    let item = c.item(id)?.clone();
    if !is_weapon(&item) {
        return Ok(0);
    }
    let mut total = magazine(&item);
    let types = ammunition_types(&c.system, &item.config.section);
    if let Some(holder) = c.state.holder(id) {
        let inventory = &c.state.owners[&holder].inventory;
        for i in &inventory.items {
            if matches!(i.place, Place::Backpack | Place::Belt)
                && i.config.class_id.kind() == Kind::Ammunition
                && types.contains(&i.config.section)
            {
                total = total.wrapping_add(u32::from(rounds(c, i)?));
            }
        }
    }
    Ok(total)
}

/// Whether item `id` is usable (8.4): a weapon whose `get_ammo_total()` is
/// not 0 or that has no ammunition types.
fn usable(c: &mut Call, id: u16) -> Result<bool, String> {
    let item = c.item(id)?;
    if !is_weapon(item) {
        return Ok(false);
    }
    let section = item.config.section.clone();
    Ok(ammunition_types(&c.system, &section).is_empty() || ammo_total(c, id)? != 0)
}

/// The weapons in owner `id`'s slots with enough rounds (8.5, input 43):
/// those whose `get_ammo_total()` is above their `ammo_mag_size` divided
/// by 10 (integer division); none without an inventory.
fn slot_weapons_with_enough_rounds(c: &mut Call, id: u16) -> Result<Vec<u16>, String> {
    let Some(owner) = c.state.owners.get(&id) else {
        return Ok(Vec::new());
    };
    let slotted: Vec<(u16, u16)> = (owner.inventory.items.iter())
        .filter(|i| matches!(i.place, Place::Slot(_)) && is_weapon(i))
        .map(|i| (i.id, i.config.ammo_mag_size))
        .collect();
    let mut weapons = Vec::new();
    for (weapon, size) in slotted {
        if ammo_total(c, weapon)? > u32::from(size / 10) {
            weapons.push(weapon);
        }
    }
    Ok(weapons)
}

/// The rating of `weapon` for stalker `stalker` against `enemy` (8.5).
fn rating(c: &mut Call, stalker: u16, enemy: u16, weapon: u16) -> Result<f32, String> {
    let slot_weapons = slot_weapons_with_enough_rounds(c, enemy)?;
    crate::game_object::evaluation_functions::weapon_rating(
        &c.ctx.evaluation_store,
        &c.ctx.files,
        &c.ctx.services,
        &c.ctx.fatal,
        c.objects,
        &c.system,
        (stalker, enemy, weapon),
        slot_weapons,
    )
}

/// Whether owner `id` carries ammunition of a weapon of section `weapon`
/// (8.3, 8.4): an item of its list of all items whose section is one of
/// the weapon's ammunition types.
fn carries_ammunition_of(c: &Call, id: u16, weapon: &str) -> bool {
    let types = ammunition_types(&c.system, weapon);
    (c.state.owners.get(&id))
        .is_some_and(|o| (o.inventory.items.iter()).any(|i| types.contains(&i.config.section)))
}

/// The `ef_weapon_type` of item `id`'s section (8.4).
fn item_weapon_type(c: &Call, id: u16) -> u32 {
    let section = (c.state.item(id)).map(|i| i.config.section.clone());
    weapon_type(&c.system, &section.unwrap_or_default())
}

/// Stalker `id`'s best weapon brought up to date (8.4), against its enemy
/// (`best_enemy()`, or itself without one).
fn best_weapon(c: &mut Call, id: u16) -> Result<Option<u16>, String> {
    let (enemy, list) = match c.objects.senses.creatures.get(&id) {
        Some(s) => (s.memory.enemy.enemy, s.memory.items.candidates.clone()),
        None => (None, Vec::new()),
    };
    let against = enemy.unwrap_or(id);
    let state = c.state.best_weapons.get(&id).copied().unwrap_or_default();
    // Step 1: kept while usable; with an enemy, while its rating stays.
    if state.chosen
        && let Some(weapon) = state.weapon
        && c.objects.get(weapon).is_some()
        && usable(c, weapon)?
        && (enemy.is_none() || (rating(c, id, against, weapon)? - state.rating).abs() < 0.00001)
    {
        return Ok(Some(weapon));
    }
    // Step 2.
    let mut best = BestWeapon {
        weapon: None,
        rating: 0.0,
        chosen: true,
        killing: None,
        to_take: None,
        ammo_to_take: None,
    };
    let items: Vec<u16> = c.owner(id)?.inventory.items.iter().map(|i| i.id).collect();
    for &item in &items {
        if !usable(c, item)? {
            continue;
        }
        let v = match enemy {
            None => item_weapon_type(c, item) as f32,
            Some(_) => rating(c, id, against, item)?,
        };
        let taken = v - best.rating >= 0.00001
            || ((v - best.rating).abs() < 0.00001
                && (best.weapon)
                    .is_none_or(|b| item_weapon_type(c, item) > item_weapon_type(c, b)));
        if taken {
            best.weapon = Some(item);
            best.killing = Some(item);
            best.rating = v;
        }
    }
    if best.weapon.is_some() {
        c.state.best_weapons.insert(id, best);
        return Ok(best.weapon);
    }
    // Step 3: the item memory's objects that are items passing the common
    // test.
    let mut seen = Vec::new();
    for &o in &list {
        if c.is_item(o) && common_test(c, id, o)? {
            seen.push(o);
        }
    }
    for &o in &seen {
        let item = c.item(o)?.clone();
        let section = item.config.section.clone();
        if is_weapon(&item) {
            let ready = magazine(&item) > 0
                || ammunition_types(&c.system, &section).is_empty()
                || carries_ammunition_of(c, id, &section);
            if !ready {
                continue;
            }
            let r = rating(c, id, against, o)?;
            if r > best.rating {
                best.rating = r;
                best.to_take = Some(o);
            }
        } else if item.config.class_id.kind() == Kind::Ammunition {
            let weapon = items.iter().copied().find(|&w| {
                (c.state.item(w)).is_some_and(|w| {
                    is_weapon(w)
                        && ammunition_types(&c.system, &w.config.section).contains(&section)
                })
            });
            let Some(weapon) = weapon else { continue };
            let r = rating(c, id, against, weapon)?;
            if r > best.rating {
                best.rating = r;
                best.weapon = Some(weapon);
                best.ammo_to_take = Some(o);
            }
        }
    }
    // Step 4: the weapons with known ammunition.
    if best.to_take.is_none() && best.ammo_to_take.is_none() {
        for &o in &seen {
            let item = c.item(o)?.clone();
            if !is_weapon(&item) {
                continue;
            }
            let types = ammunition_types(&c.system, &item.config.section);
            let known = list.iter().copied().find(|&a| {
                c.is_item(a)
                    && (c.objects.get(a))
                        .and_then(section_of)
                        .is_some_and(|s| types.contains(&s))
            });
            if !types.is_empty() && known.is_none() {
                continue;
            }
            let r = rating(c, id, against, o)?;
            if r > best.rating {
                if types.is_empty() {
                    // Not reached: step 3 takes such a weapon as ready.
                    return Err(format!(
                        "best_weapon: the ammunition to take for a weapon without ammunition \
                         types is unestablished (TODO(#1206)): {}",
                        item.config.section
                    ));
                }
                best.rating = r;
                best.to_take = Some(o);
                best.ammo_to_take = known;
            }
        }
    }
    c.state.best_weapons.insert(id, best);
    Ok(best.weapon)
}

/// Whether object `o` uses AI locations (8.3): the creatures and the
/// grenades always; the bolt, the physics objects, the restrictors and
/// the anomalous zones never; every other object when its spawn data's
/// state flags had bit 0x80.
fn uses_ai_locations(system: &Config, o: &GameObject) -> bool {
    let named = |n: &str| matches!(o.class, ObjectClass::Named(c) if c == n);
    let creature = matches!(o.class, ObjectClass::Named(c) if CREATURE_CLASSES.contains(&c));
    if creature || named("CF1") || named("CRGD5") {
        return true;
    }
    let bolt = class_kind(system, o).is_some_and(|(_, class)| class == "II_BOLT");
    if bolt
        || named("CPhysicObject")
        || named("CSpaceRestrictor")
        || o.kinds.has(Kinds::ANOMALOUS_ZONE)
    {
        return false;
    }
    o.state_flags & 0x80 != 0
}

/// The artefact classes (M 2.2).
const ARTEFACT_CLASSES: [&str; 12] = [
    "CBastArtefact",
    "CBlackDrops",
    "CBlackGraviArtefact",
    "CDummyArtefact",
    "CElectricBall",
    "CFadedBall",
    "CGalantineArtefact",
    "CGraviArtefact",
    "CMercuryBall",
    "CRustyHairArtefact",
    "CThornArtefact",
    "CZudaArtefact",
];

/// Whether item `id` answers that it is useful (8.3): ammunition while it
/// holds a round, an eatable while it may be taken and has portions left
/// (believed the portions), never the bolt, every other item while its
/// section's `can_take` holds (true when absent). The grenades' and
/// artefacts' answers are unestablished (TODO(#1874)).
fn answers_useful(c: &mut Call, id: u16) -> Result<bool, String> {
    let class = c.object(id)?.class;
    let thrown = matches!(class, ObjectClass::Named("CF1" | "CRGD5"));
    let artefact = matches!(class, ObjectClass::Named(n) if ARTEFACT_CLASSES.contains(&n));
    if thrown || artefact {
        return Err(format!(
            "the item memory: whether a grenade or an artefact is useful is unestablished \
             (TODO(#1874)): object {id}"
        ));
    }
    let item = c.item(id)?.clone();
    let can_take =
        (c.system.get(&item.config.section, "can_take").flatten()).is_none_or(value::bool);
    if item.config.is_bolt() {
        Ok(false)
    } else if item.config.class_id.kind() == Kind::Ammunition {
        Ok(rounds(c, &item)? >= 1)
    } else if of_class(&item, &EATABLE_ITEMS) {
        let portions = item
            .portions
            .or(item.config.eatable.map(|e| e.eat_portions_num));
        Ok(can_take && portions != Some(0))
    } else {
        Ok(can_take)
    }
}

/// Whether object `o`'s position and level vertex are accessible to
/// fighter `fighter` (X 5); everything is without a level graph (our
/// choice, as the scripts' `accessible`).
fn accessible_to(objects: &mut GameObjects, fighter: u16, o: u16) -> bool {
    let Some((p, k)) = objects.get(o).map(|x| (position_of(x), x.level_vertex)) else {
        return false;
    };
    (objects.with_restrictions(fighter, |g, r, _| {
        r.accessible_vertex(g, k) && r.accessible_position(g, p)
    }))
    .unwrap_or(true)
}

fn position_of(o: &GameObject) -> [f32; 3] {
    let m = o.placement;
    [m[3][0], m[3][1], m[3][2]]
}

/// The item memory's common test of object `id` for fighter `fighter`
/// (8.3). The fighter's engine flag is unestablished: taken as clear
/// (TODO(#1874)).
fn common_test(c: &mut Call, fighter: u16, id: u16) -> Result<bool, String> {
    let Some(o) = c.objects.get(id) else {
        return Ok(false);
    };
    let valid =
        (c.objects.level_graph.as_ref()).is_some_and(|g| (o.level_vertex as usize) < g.ai.len());
    let passes = o.seen_by_creatures
        && c.object(fighter)?.parent.is_none()
        && uses_ai_locations(&c.system, o)
        && valid
        && accessible_to(c.objects, fighter, id);
    if !passes {
        return Ok(false);
    }
    if !c.is_item(id) {
        return Ok(true);
    }
    let flag = c.object(id)?.state_flags & 0x20 != 0;
    Ok(flag && answers_useful(c, id)?)
}

/// The rank of a weapon of section `section` (8.3): the first *k* of the
/// sections `rank_0` … `rank_4` whose `available_items` text holds the
/// section's name; in none, a failed check (believed fatal).
fn rank(c: &Call, section: &str) -> Result<u32, String> {
    for k in 0..5u32 {
        let text = (c.system.read(&format!("rank_{k}"), "available_items"))
            .map_err(|e| c.ctx.failed_check("rank", &e.to_string()))?;
        if text.contains(section) {
            return Ok(k);
        }
    }
    Err(c
        .ctx
        .check_failed("rank", "res!=-1", "cannot find rank for"))
}

/// Whether carried item `carried` covers the seen weapon `seen` (8.3) for
/// stalker `stalker`; `seen_rank` is the seen weapon's rank.
fn covers(
    c: &mut Call,
    stalker: u16,
    carried: u16,
    seen: u16,
    seen_rank: u32,
) -> Result<bool, String> {
    if carried == seen {
        return Ok(false);
    }
    let Some(i) = c.state.item(carried).filter(|i| is_weapon(i)).cloned() else {
        return Ok(false);
    };
    let w = c.item(seen)?.clone();
    let ti = weapon_type(&c.system, &i.config.section);
    let tw = weapon_type(&c.system, &w.config.section);
    let comparable = match ti {
        2..=4 => true,
        1 | 5 | 9 | 10 => tw == ti,
        6..=8 => (6..=8).contains(&tw),
        // Disputed in review (always or never, TODO(#1206)): never here,
        // as the spec's text states.
        _ => false,
    };
    if !comparable {
        return Ok(false);
    }
    let ai = carries_ammunition_of(c, stalker, &i.config.section);
    let aw = carries_ammunition_of(c, stalker, &w.config.section);
    Ok(if ai != aw {
        ai
    } else if (i.condition - w.condition).abs() >= 0.05 {
        i.condition >= w.condition
    } else if ti != tw {
        ti > tw
    } else {
        rank(c, &i.config.section)? >= seen_rank
    })
}

/// The stalker's item test of object `id` (8.3): the common test, then a
/// weapon that no carried item covers and that the stalker can take. It
/// asks for the weapon first, which gives the same answer. Unestablished,
/// faked until TODO(#1874): the object's engine flag (clear), the
/// carrying limit (never reached) and the test's effects on other kinds
/// of object (none).
fn stalker_item(c: &mut Call, stalker: u16, id: u16) -> Result<bool, String> {
    let weapon = c
        .objects
        .get(id)
        .is_some_and(|o| o.kinds.has(Kinds::WEAPON));
    if !weapon || !common_test(c, stalker, id)? {
        return Ok(false);
    }
    let section = c.item(id)?.config.section.clone();
    let seen_rank = rank(c, &section)?;
    let carried: Vec<u16> = (c.state.owners.get(&stalker))
        .map(|o| o.inventory.items.iter().map(|i| i.id).collect())
        .unwrap_or_default();
    for i in carried {
        if covers(c, stalker, i, id, seen_rank)? {
            return Ok(false);
        }
    }
    Ok((c.system.get(&section, "can_take").flatten()).is_none_or(value::bool))
}

/// The rating of `weapon` for stalker `stalker` against `enemy` (8.5).
pub(crate) fn weapon_rating(
    ctx: &Context,
    stalker: u16,
    enemy: u16,
    weapon: u16,
) -> Result<f32, String> {
    let system = ctx.system();
    let mut objects = ctx.objects.borrow_mut();
    let mut state = ctx.state.borrow_mut();
    let mut call = Call {
        ctx,
        objects: &mut objects,
        state: &mut state,
        system,
    };
    rating(&mut call, stalker, enemy, weapon)
}

/// Stalker `stalker`'s item test of object `id` (8.3), for its memory.
pub(crate) fn stalker_item_test(ctx: &Context, stalker: u16, id: u16) -> Result<bool, String> {
    let system = ctx.system();
    let mut objects = ctx.objects.borrow_mut();
    let mut state = ctx.state.borrow_mut();
    let mut call = Call {
        ctx,
        objects: &mut objects,
        state: &mut state,
        system,
    };
    stalker_item(&mut call, stalker, id)
}

/// Stalker `id`'s best weapon renewed (8.4), with what the update recorded
/// (stalker-combat.md 3.3).
pub(crate) fn renew_weapon_choice(ctx: &Context, id: u16) -> Result<WeaponChoice, String> {
    renew_best_weapon(ctx, id)?;
    Ok(weapon_choice(ctx, id))
}

/// What stalker `id`'s last best-weapon update recorded, not renewed
/// (stalker-weapons.md 8: the best weapon as last chosen).
pub(crate) fn weapon_choice(ctx: &Context, id: u16) -> WeaponChoice {
    let state = ctx.state.borrow();
    let b = state.best_weapons.get(&id).copied().unwrap_or_default();
    WeaponChoice {
        best: b.weapon,
        killing: b.killing,
        to_take: b.to_take,
        ammo_to_take: b.ammo_to_take,
    }
}

/// Weapon `id`'s parts the engine's combat reads (stalker-weapons.md 4.1,
/// 8): its `ef_weapon_type`, its rounds in the magazine and its
/// `ammo_mag_size`; `None` for an item that is not a weapon.
pub(crate) fn weapon_parts(ctx: &Context, id: u16) -> Option<(u32, u32, u16)> {
    let system = ctx.system();
    let state = ctx.state.borrow();
    let item = state.item(id).filter(|i| is_weapon(i))?;
    Some((
        weapon_type(&system, &item.config.section),
        magazine(item),
        item.config.ammo_mag_size,
    ))
}

/// Whether item `id` is usable (8.4), for the engine's combat
/// (stalker-combat.md 7.1).
pub(crate) fn item_usable(ctx: &Context, id: u16) -> Result<bool, String> {
    let system = ctx.system();
    let mut objects = ctx.objects.borrow_mut();
    let mut state = ctx.state.borrow_mut();
    let mut call = Call {
        ctx,
        objects: &mut objects,
        state: &mut state,
        system,
    };
    usable(&mut call, id)
}

/// Stalker `id`'s best weapon renewed as `best_weapon()` renews it (8.4),
/// for the engine's own requests (stalker-planner.md 3.4).
pub(crate) fn renew_best_weapon(ctx: &Context, id: u16) -> Result<Option<u16>, String> {
    let system = ctx.system();
    let mut objects = ctx.objects.borrow_mut();
    let mut state = ctx.state.borrow_mut();
    let mut call = Call {
        ctx,
        objects: &mut objects,
        state: &mut state,
        system,
    };
    best_weapon(&mut call, id)
}

/// `enable_attachable_item(b)` (8.1).
fn enable_attachable(c: &mut Call, id: u16, b: bool) {
    let holder = c.state.holder(id);
    let Some(holder) = holder else {
        c.state.marks.entry(id).or_default().enabled = b;
        return;
    };
    let carries = c
        .objects
        .get(holder)
        .is_some_and(|o| o.kinds.has(Kinds::PLAYER) || o.kinds.has(Kinds::STALKER) || is_trader(o));
    let enabled = c.state.marks(id).enabled;
    if !carries || enabled == b {
        return;
    }
    c.state.marks.entry(id).or_default().enabled = b;
    if let Some(o) = c.objects.get_mut(id) {
        o.visible = b;
    }
    c.state.events.push(Event::Attachment {
        item: id,
        holder,
        attached: b,
    });
}

/// What a state with the inventory registered keeps for the engine's
/// calls.
pub(crate) struct Registered {
    ctx: Context,
}

impl Scripts {
    /// Registers the inventory's names (1.1): after the game object basics
    /// (whose objects, services and files it shares) and the dialogs and
    /// trade, if registered (their default trade parameters), before
    /// [`Scripts::load_globals`].
    /// The state is the objects' ([`GameObjects::inventories`]).
    pub fn register_inventory(&mut self) -> Result<(), Error> {
        let basics = (self.game_object_state.as_ref()).ok_or_else(|| Error {
            kind: ErrorKind::Api,
            message: "the game object basics aren't registered".into(),
        })?;
        let ctx = Context {
            state: basics.objects.borrow().inventories(),
            objects: Rc::clone(&basics.objects),
            services: Rc::clone(&basics.services),
            files: Rc::clone(&basics.files),
            dialogs: self.dialogs_state.as_ref().map(|d| d.shared_state()),
            fatal: self.fatal_flag(),
            evaluation_store: Rc::clone(&basics.evaluation_store),
        };
        register(self, &ctx)?;
        self.inventory_state = Some(Registered { ctx });
        Ok(())
    }

    pub(crate) fn inventory_context(&self) -> Result<Context, Error> {
        self.inventory_state
            .as_ref()
            .map(|r| r.ctx.clone())
            .ok_or_else(|| Error {
                kind: ErrorKind::Api,
                message: "the inventory isn't registered".into(),
            })
    }

    /// The inventories, shared.
    pub fn inventories(&self) -> Result<Rc<RefCell<Inventories>>, Error> {
        Ok(self.inventory_context()?.state)
    }

    /// The items owner `owner` offers for trade (3.4), in its order, its
    /// inventory made on first need: what the trade window lists
    /// (docs/behavior/trade-lists.md 2).
    pub fn trade_offered(&mut self, owner: u16) -> Result<Vec<u16>, Error> {
        let ctx = self.inventory_context()?;
        let system = ctx.system();
        let mut objects = ctx.objects.borrow_mut();
        let mut state = ctx.state.borrow_mut();
        let mut call = Call {
            ctx: &ctx,
            objects: &mut objects,
            state: &mut state,
            system,
        };
        let offered = offered(&mut call, owner);
        drop(call);
        offered.map_err(|m| self.stop_with(m))
    }

    /// The maximum weight stored in character `id`'s inventory
    /// (docs/behavior/trade-lists.md 3.1 *M*; character-items.md 4): the
    /// trader's section's `max_item_mass` × 1000; a stalker's section's
    /// `inv_max_weight` when present; else `[inventory] max_weight`, as the
    /// inventory is made (and when a section lacks its key: our choice).
    /// The worn outfit's addition is not part of it (trade-lists.md 3.1:
    /// whether it counts there is unestablished).
    pub fn trade_max_weight(&mut self, id: u16) -> Result<f32, Error> {
        let ctx = self.inventory_context()?;
        let system = ctx.system();
        let objects = ctx.objects.borrow();
        let base = InventoryConfig::read(&system)
            .map_err(|e| self.stop_with(ctx.failed_check("CInventory", &e.to_string())))?
            .max_weight;
        let Some(object) = objects.get(id) else {
            return Ok(base);
        };
        let section = section_of(object).unwrap_or_default();
        let float = |key: &str| system.get(&section, key).flatten().map(value::float);
        Ok(if is_trader(object) {
            float("max_item_mass").map_or(base, |m| m * 1000.0)
        } else if object.kinds.has(Kinds::STALKER) {
            float("inv_max_weight").unwrap_or(base)
        } else {
            base
        })
    }

    /// Whether item section `section` is in character `id`'s own buy item
    /// list or the default one (script API R 5.3): the first condition of
    /// the trade window's acceptance test (docs/behavior/trade-lists.md
    /// 3.1 item 1). A character without trade parameters has empty lists.
    pub fn trade_buy_listed(&mut self, id: u16, section: &str) -> Result<bool, Error> {
        let ctx = self.inventory_context()?;
        let system = ctx.system();
        let mut objects = ctx.objects.borrow_mut();
        let mut state = ctx.state.borrow_mut();
        let call = Call {
            ctx: &ctx,
            objects: &mut objects,
            state: &mut state,
            system,
        };
        let own = (call.objects.get(id))
            .and_then(|o| o.owner.as_ref())
            .map(|o| o.trade.clone())
            .unwrap_or_default();
        let defaults = default_trade(&call);
        drop(call);
        let defaults = defaults.map_err(|m| self.stop_with(m))?;
        let section = cp1251::encode(section).unwrap_or_else(|| section.as_bytes().to_vec());
        Ok(trade::item_factors(&own.buy, &defaults.buy, &section).is_none())
    }

    /// The price of item `item` (docs/behavior/trade-transfers.md 1), asked
    /// of character `partner`'s trade with the player character `player`
    /// as its partner: on the partner's side (`partner_side`, the items the
    /// player character buys) by the sell part, else by the buy part, of
    /// the partner's own parameters and the defaults (1.1); the item's
    /// `cost` and condition and the attitude of `player` towards
    /// `partner` (1.3). An item unknown to the inventories costs 0 (ours);
    /// a section without `cost` is a failed check, as the item's loading
    /// (`CI` 7).
    pub fn trade_price(
        &mut self,
        partner: u16,
        player: u16,
        item: u16,
        partner_side: bool,
    ) -> Result<i32, Error> {
        let attitude = self.general_goodwill(player, partner)?;
        let ctx = self.inventory_context()?;
        let system = ctx.system();
        let mut objects = ctx.objects.borrow_mut();
        let mut state = ctx.state.borrow_mut();
        let Some((section, condition)) =
            (state.item(item)).map(|i| (i.config.section.clone(), i.condition))
        else {
            return Ok(0);
        };
        let own = (objects.get(partner))
            .and_then(|o| o.owner.as_ref())
            .map(|o| o.trade.clone())
            .unwrap_or_default();
        let call = Call {
            ctx: &ctx,
            objects: &mut objects,
            state: &mut state,
            system: system.clone(),
        };
        let defaults = default_trade(&call);
        drop(call);
        let defaults = defaults.map_err(|m| self.stop_with(m))?;
        let Some(cost) = system.get(&section, "cost").flatten().map(value::int) else {
            let m = ctx.failed_check("CInventoryItem", &format!("{section}: cost"));
            return Err(self.stop_with(m));
        };
        let bytes = cp1251::encode(&section).unwrap_or_else(|| section.as_bytes().to_vec());
        let factors = if partner_side {
            trade::item_factors(&own.sell, &defaults.sell, &bytes)
        } else {
            trade::item_factors(&own.buy, &defaults.buy, &bytes)
        };
        Ok(trade::price(factors, attitude, condition, cost as u32))
    }

    /// One item handed over in a deal (docs/behavior/trade-transfers.md
    /// 4.1 steps 2 and 3) at the price `price`: `seller` sends event 16
    /// (served as event 3, 4.3) for `item` and gets `price`, then `buyer`
    /// sends event 17 (served as event 1) and pays it, each by the setting
    /// rule of 6 without event 32; the sums wrap (4.2).
    pub fn trade_hand_over(
        &mut self,
        seller: u16,
        buyer: u16,
        item: u16,
        price: i32,
    ) -> Result<(), Error> {
        let ctx = self.inventory_context()?;
        let system = ctx.system();
        let objects = ctx.objects.borrow();
        let mut state = ctx.state.borrow_mut();
        let state = &mut *state;
        let pay = |state: &mut Inventories, id: u16, n: u32| {
            make_owner(&ctx, &objects, state, &system, id).map(|o| {
                let new = o.money.wrapping_add(n);
                o.money = settled_money(o, new);
            })
        };
        state.events.push(Event::Drop {
            holder: seller,
            item,
        });
        let r = pay(state, seller, price as u32);
        r.map_err(|m| self.stop_with(m))?;
        state.events.push(Event::Take { taker: buyer, item });
        let r = pay(state, buyer, (price as u32).wrapping_neg());
        r.map_err(|m| self.stop_with(m))
    }

    /// Owner `id`'s money set to its current value with event 32
    /// (docs/behavior/trade-transfers.md 3.4 steps 2 and 3).
    pub fn trade_send_money(&mut self, id: u16) -> Result<(), Error> {
        let ctx = self.inventory_context()?;
        let mut state = ctx.state.borrow_mut();
        if let Some(money) = state.owner(id).map(|o| o.money) {
            set_money(&mut state, id, money);
        }
        Ok(())
    }

    /// The error of a failed engine call: fatal when it stopped the state.
    fn stop_with(&self, message: String) -> Error {
        let kind = if self.fatal_flag().borrow().is_some() {
            ErrorKind::Fatal
        } else {
            ErrorKind::Api
        };
        Error { kind, message }
    }

    /// Owner `owner`'s inventory takes item `item` (2.2): the outcome of a
    /// granted take, or an item spawned as the owner's child. A section
    /// missing an item's keys is fatal.
    pub fn take_item(&mut self, owner: u16, item: u16) -> Result<(), Error> {
        let ctx = self.inventory_context()?;
        let system = ctx.system();
        let r = take(
            &ctx,
            &mut ctx.objects.borrow_mut(),
            &mut ctx.state.borrow_mut(),
            &system,
            owner,
            item,
        );
        r.map_err(|m| self.stop_with(m))
    }

    /// Item `item`, made, takes the state its spawn data holds (`state`:
    /// a PDA's original owner, a weapon's magazine), in place of its
    /// section's; an ammunition item's rounds are [`Self::spawn_ammunition`]'s.
    pub fn set_item_state(&mut self, item: u16, state: ItemState) -> Result<(), Error> {
        let ctx = self.inventory_context()?;
        if let Some(i) = ctx.state.borrow_mut().item_mut(item) {
            i.state = state;
        }
        Ok(())
    }

    /// Sets owner `owner`'s money (6) to `money` as it is, its inventory
    /// made on first need, with no event: the engine's own value of it
    /// (the player's, its simulation record's).
    pub fn set_owner_money(&mut self, owner: u16, money: u32) -> Result<(), Error> {
        let ctx = self.inventory_context()?;
        let system = ctx.system();
        let objects = ctx.objects.borrow();
        let mut state = ctx.state.borrow_mut();
        let r = make_owner(&ctx, &objects, &mut state, &system, owner).map(|o| o.money = money);
        r.map_err(|m| self.stop_with(m))
    }

    /// Owner `owner` coming online gets its specific character, whose
    /// `money` element's `infinitive` attribute is `infinitive` (6.1 step
    /// 1): before its object comes online, so kept until its inventory is
    /// made when it has none yet.
    pub fn set_owner_infinitive(&mut self, owner: u16, infinitive: bool) -> Result<(), Error> {
        let ctx = self.inventory_context()?;
        let mut state = ctx.state.borrow_mut();
        match state.owners.get_mut(&owner) {
            Some(o) => o.infinite_money = infinitive,
            None => {
                state.infinitive.insert(owner, infinitive);
            }
        }
        Ok(())
    }

    /// Owner `owner`, come online, gets its simulation record's money
    /// `record_money` (6.1 step 3), after its binder's `net_spawn`: by the
    /// setting rule of 6 (with `infinitive`, the larger of the money it
    /// has and the record's), with no event. Its inventory is made on
    /// first need with money 0 (TODO(#1515): the money an owner with
    /// `infinitive` has before this setting when its client data is
    /// empty is unestablished).
    pub fn set_money_coming_online(&mut self, owner: u16, record_money: u32) -> Result<(), Error> {
        let ctx = self.inventory_context()?;
        let system = ctx.system();
        let objects = ctx.objects.borrow();
        let mut state = ctx.state.borrow_mut();
        let r = make_owner(&ctx, &objects, &mut state, &system, owner).map(|o| {
            o.money = if o.infinite_money {
                o.money.max(record_money)
            } else {
                record_money
            };
        });
        r.map_err(|m| self.stop_with(m))
    }

    /// Owner `owner`'s inventory becomes `inventory`, the engine's own (the
    /// player's character state), its inventory made on first need; nothing
    /// when they are the same. Each item new to it is taken as by an
    /// inventory (2.2: its dropped mark cleared, the inventory stamped as
    /// changed, its object's parent the owner), from its earlier holder or
    /// the items no inventory holds; each item gone from it is released
    /// (it lies loose, with no parent), and these are returned in the
    /// order the inventory held them, for the engine to place or destroy.
    /// Its ammunition items' rounds become those the engine's hold.
    pub fn set_owner_inventory(
        &mut self,
        owner: u16,
        inventory: &Inventory,
    ) -> Result<Vec<u16>, Error> {
        let ctx = self.inventory_context()?;
        let system = ctx.system();
        let mut objects = ctx.objects.borrow_mut();
        let mut state = ctx.state.borrow_mut();
        let state = &mut *state;
        let had = make_owner(&ctx, &objects, state, &system, owner)
            .map(|o| (o.inventory == *inventory, o.inventory.items.clone()));
        let (same, had) = had.map_err(|m| self.stop_with(m))?;
        if same {
            return Ok(Vec::new());
        }
        let gone: Vec<u16> = (had.iter())
            .filter(|i| inventory.item(i.id).is_none())
            .map(|i| i.id)
            .collect();
        for &id in &gone {
            release(&mut objects, state, &system, id);
        }
        let new: Vec<u16> = (inventory.items.iter())
            .filter(|i| had.iter().all(|h| h.id != i.id))
            .map(|i| i.id)
            .collect();
        for &id in &new {
            // From its earlier holder, or from the loose items.
            if let Some(holder) = state.holder(id) {
                state
                    .owners
                    .get_mut(&holder)
                    .map(|o| o.inventory.remove(id));
            }
            state.loose.remove(&id);
            state.marks.entry(id).or_default().dropped = false;
            objects.attach(id, owner);
            if let Some(o) = objects.get_mut(id) {
                o.set_enabled(false);
            }
        }
        let o = state.owners.get_mut(&owner).expect("made above");
        o.inventory = inventory.clone();
        o.changed = o.changed.wrapping_add(new.len() as u32);
        // Its ammunition items hold the rounds the engine left them (7.5:
        // reloading takes rounds from them and returns rounds to them,
        // weapon-reloading.md 4).
        for i in &inventory.items {
            if let ItemState::Ammunition { rounds_left } = i.state {
                state.rounds.insert(i.id, rounds_left);
            }
        }
        Ok(gone)
    }

    /// Ammunition item `item` is spawned with `rounds_left` in its spawn
    /// data (7.5): its rounds become that, a value above its box size the
    /// box size. A section without `box_size` is fatal.
    pub fn spawn_ammunition(&mut self, item: u16, rounds_left: u16) -> Result<(), Error> {
        let ctx = self.inventory_context()?;
        let system = ctx.system();
        let section = (ctx.objects.borrow().get(item))
            .and_then(section_of)
            .unwrap_or_default();
        let r = box_size(&ctx, &system, &section).map(|size| {
            let mut state = ctx.state.borrow_mut();
            state.rounds.insert(item, rounds_left.min(size));
        });
        r.map_err(|m| self.stop_with(m))
    }

    /// Serves the take and drop events as the game's server does in
    /// single play, in order, and hands their outcome back (5.1, `use`
    /// 9.2); the other events, and each drop and take served
    /// ([`Event::Dropped`], [`Event::Taken`]), are returned, oldest first,
    /// for the engine.
    pub fn serve_inventory_events(&mut self) -> Result<Vec<Event>, Error> {
        let ctx = self.inventory_context()?;
        let events = ctx.state.borrow_mut().take_events();
        let mut others = Vec::new();
        for event in events {
            let r = match event {
                Event::Drop { holder, item } => serve_drop(&ctx, holder, item),
                Event::Take { taker, item } => serve_take(&ctx, taker, item),
                other => Ok(Some(other)),
            };
            others.extend(r.map_err(|m| self.stop_with(m))?);
        }
        Ok(others)
    }

    /// The inventories' update (4.1, 5.4), each frame: each inventory's
    /// update (docs/behavior/active-slot.md 3; but `engine_updated`'s, the
    /// player's, which its own scheduled update runs), and every marked
    /// item of a slot, the backpack or the belt loses its mark and is
    /// dropped (event 3).
    pub fn update_inventories(&mut self, engine_updated: Option<u16>) -> Result<(), Error> {
        let ctx = self.inventory_context()?;
        let mut state = ctx.state.borrow_mut();
        let state = &mut *state;
        let mut drops = Vec::new();
        for (&id, o) in &mut state.owners {
            if Some(id) != engine_updated {
                o.inventory.update();
            }
            for i in &o.inventory.items {
                if i.place != Place::None
                    && let Some(m) = state.marks.get_mut(&i.id)
                    && m.dropped
                {
                    m.dropped = false;
                    drops.push(Event::Drop {
                        holder: id,
                        item: i.id,
                    });
                }
            }
        }
        state.events.extend(drops);
        Ok(())
    }

    /// Forgets destroyed object `id`'s inventory part.
    pub(crate) fn forget_inventory_object(&mut self, id: u16) {
        if let Ok(ctx) = self.inventory_context() {
            let holder = ctx.state.borrow().holder(id);
            ctx.state.borrow_mut().forget(id);
            // A destroyed item leaves its stalker's item handler
            // (stalker-weapons.md 2.6).
            let mut objects = ctx.objects.borrow_mut();
            let parts = holder.and_then(|h| objects.get_mut(h)?.movement.stalker.as_mut());
            if let Some(s) = parts {
                s.handler.lost(id);
            }
        }
    }
}

fn name_of(objects: &GameObjects, id: u16) -> String {
    (objects.get(id).and_then(|o| o.name.as_deref()))
        .map(cp1251::decode)
        .unwrap_or_default()
}

/// The server's handling of event 3 (5.1): the drop served, if it was.
fn serve_drop(ctx: &Context, holder: u16, item: u16) -> Result<Option<Event>, String> {
    let frame = ctx.services.borrow().device.frame_count();
    let mut objects = ctx.objects.borrow_mut();
    let (p, e) = (name_of(&objects, holder), name_of(&objects, item));
    ctx.log(&format!("sv reject. id_parent {p} id_entity {e} [{frame}]"));
    if objects.get(holder).is_none() || objects.get(item).is_none() {
        return Err(ctx.failed_check("process_event_reject", "the object doesn't exist"));
    }
    let mut state = ctx.state.borrow_mut();
    let current = state
        .holder(item)
        .or(objects.get(item).and_then(|o| o.parent));
    let Some(current) = current else {
        let section = (objects.get(item).and_then(|o| o.section.as_deref()))
            .map(cp1251::decode)
            .unwrap_or_default();
        ctx.log(&format!(
            "~ ERROR: can't detach independant object. entity[{e}:{item}], parent[{p}:{holder}], section[{section}]"
        ));
        return Ok(None);
    };
    if current != holder {
        return Err(ctx.failed_check(
            "process_event_reject",
            "the item's parent is another object",
        ));
    }
    let system = ctx.system();
    release(&mut objects, &mut state, &system, item);
    let unusable = (state.loose.get(&item))
        .is_some_and(|i| of_class(i, &EATABLE_ITEMS) && !useful(&system, &state, i));
    Ok(Some(Event::Dropped {
        holder,
        item,
        unusable,
    }))
}

/// The server's handling of event 1 and its outcome (`use` 9.2): granted
/// when the item has no holder; the taker accepts unless the item is
/// marked for removal. The take served, if it was.
fn serve_take(ctx: &Context, taker: u16, item: u16) -> Result<Option<Event>, String> {
    let frame = ctx.services.borrow().device.frame_count();
    let mut objects = ctx.objects.borrow_mut();
    let (p, e) = (name_of(&objects, taker), name_of(&objects, item));
    ctx.log(&format!(
        "sv ownership id_parent {p} id_entity {e} [{frame}]"
    ));
    let mut state = ctx.state.borrow_mut();
    let current = state
        .holder(item)
        .or(objects.get(item).and_then(|o| o.parent));
    if let Some(current) = current {
        let c = name_of(&objects, current);
        ctx.log(&format!(
            "sv !ownership (entity already has parent) new_parent {p} id_parent {c} id_entity {e} [{frame}]"
        ));
        return Ok(None);
    }
    let Some(object) = objects.get(item) else {
        return Ok(None);
    };
    // What a taker that isn't an owner does is unestablished (5.3):
    // nothing here.
    if object.destroying || !objects.get(taker).is_some_and(is_owner) {
        return Ok(None);
    }
    let system = ctx.system();
    take(ctx, &mut objects, &mut state, &system, taker, item)?;
    Ok(Some(Event::Taken { taker, item }))
}
