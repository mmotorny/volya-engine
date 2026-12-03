// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! docs/behavior/script-api-inventory.md on every target, one check per
//! section, over owners, items and configuration sections of our own.

use std::cell::RefCell;
use std::rc::Rc;

use volya_engine_core::console::{Console, ConsoleFiles};
use volya_engine_formats::ltx;
use volya_engine_formats::model::transform;

use super::ensure;
use super::files::Tree;
use super::services::run;
use crate::dialogs::DialogsAndTrade;
use crate::files::FileSystem;
use crate::game_object::{GameObjects, ObjectClass, SpawnData};
use crate::inventory::{Event, Inventories, NO_SLOT, rounded};
use crate::loader::{Prefix, Scripts};
use crate::object_factory::class_id;
use crate::services::EngineServices;
use crate::story::Story;
use crate::{Error, Value};

/// A section's check: `Err` lists its failures.
pub type Check = fn() -> Result<(), String>;

/// The sections' checks, by section.
pub const SECTIONS: &[(&str, Check)] = &[
    ("1 registered", registered),
    ("3.1 3.2 items", items),
    ("3.3 iterate_inventory", iterate_inventory),
    ("3.4 inventory_for_each", inventory_for_each),
    ("4 slots", slots),
    ("4.1 activate_slot", activate_slot),
    ("5.1 5.3 drop and transfer", drop_and_transfer),
    ("5.4 dropped marks", dropped_marks),
    ("5.5 eat", eat),
    ("5.6 buy_supplies", buy_supplies),
    ("6 money", money),
    ("6.1 money coming online", money_coming_online),
    ("trade-transfers 4: a deal's hand-over", trade_hand_over),
    ("2.2 the engine's inventory", engine_inventory),
    ("7 ammunition", ammunition),
    ("8 other item members", other_items),
    ("8.4 best_weapon", best_weapon),
    ("8.3 the item memory", item_memory),
    ("8.3 best_item", best_item),
    ("8.5 the weapon rating", weapon_rating),
    (
        "8.4 best_weapon against an enemy",
        best_weapon_against_an_enemy,
    ),
    ("8.4 seen weapons", seen_weapons),
    ("8.6 the campfire novice", campfire_novice),
    ("SZ 5.2.1 a dropped item's enabling", dropped_enabling),
    ("9 worked example", worked_example),
];

/// Runs every check; `Err` lists the failures.
pub fn check() -> Result<(), String> {
    let failures: Vec<String> = SECTIONS
        .iter()
        .filter_map(|(what, f)| f().err().map(|e| format!("inventory {what}: {e}")))
        .collect();
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("\n"))
    }
}

/// The 29 names of 1.1.
pub const NAMES: [&str; 29] = [
    "object_count",
    "object",
    "iterate_inventory",
    "inventory_for_each",
    "item_in_slot",
    "active_slot",
    "active_item",
    "activate_slot",
    "get_current_outfit",
    "get_current_outfit_protection",
    "drop_item",
    "drop_item_and_teleport",
    "transfer_item",
    "mark_item_dropped",
    "marked_dropped",
    "eat",
    "buy_supplies",
    "money",
    "give_money",
    "transfer_money",
    "get_ammo_in_magazine",
    "get_ammo_total",
    "set_ammo_elapsed",
    "unload_magazine",
    "enable_attachable_item",
    "attachable_item_enabled",
    "is_inv_box_empty",
    "best_item",
    "best_weapon",
];

const PLAYER: u16 = 0;
const STALKER: u16 = 30;
const DOG: u16 = 40;
const TRADER: u16 = 60;
const BOX: u16 = 70;

/// Items: id, section.
const ITEMS: &[(u16, &str)] = &[
    (100, "medkit"),
    (101, "bread"),
    (102, "device_pda"),
    (103, "bolt"),
    (104, "dar_document4"),
    (105, "quest"),
    (106, "notrade"),
    (107, "wpn_ak74"),
    (108, "wpn_knife"),
    (109, "ammo_545"),
    (110, "grenade"),
    (111, "outfit"),
    (112, "artefact"),
    (113, "medkit"),
    (114, "listed"),
];

const SYSTEM: &str = concat!(
    "[inventory]\r\nmax_weight = 50\r\nmax_belt = 5\r\n\
slot_persistent_1 = true\r\nslot_persistent_2 = false\r\nslot_persistent_3 = false\r\n\
slot_persistent_4 = true\r\nslot_persistent_5 = true\r\nslot_persistent_6 = true\r\n\
slot_persistent_7 = false\r\nslot_persistent_8 = true\r\nslot_persistent_9 = true\r\n\
slot_persistent_10 = true\r\n\
[trade]\r\nbuy_price_factor_hostile = 1\r\nbuy_price_factor_friendly = 2\r\n\
sell_price_factor_hostile = 3\r\nsell_price_factor_friendly = 4\r\n\
[eatable]\r\ninv_weight = 0.1\r\neat_health = 0.5\r\neat_power = 0\r\neat_satiety = 0\r\n\
eat_radiation = 0\r\nwounds_heal_perc = 0\r\neat_portions_num = 1\r\n\
[medkit]:eatable\r\nclass = II_MEDKI\r\n\
[bread]:eatable\r\nclass = II_FOOD\r\neat_portions_num = 2\r\n\
[device_pda]\r\nclass = D_PDA\r\ninv_weight = 0.1\r\n\
[bolt]\r\nclass = II_BOLT\r\ninv_weight = 0.1\r\nslot = 5\r\n\
[dar_document4]\r\nclass = II_DOC\r\ninv_weight = 0.1\r\n\
[quest]\r\nclass = II_DOC\r\ninv_weight = 0.1\r\nquest_item = true\r\n\
[notrade]\r\nclass = II_DOC\r\ninv_weight = 0.1\r\ncan_trade = false\r\n\
[listed]\r\nclass = II_DOC\r\ninv_weight = 0.1\r\n\
[weapon]\r\ninv_weight = 3\r\nscope_status = 0\r\ngrenade_launcher_status = 0\r\n\
cam_max_angle = 10\r\ncam_relax_speed = 5\r\ncam_max_angle_horz = 20\r\ncam_step_angle_horz = 1\r\ncam_dispersion = 0.15\r\n\
silencer_status = 0\r\n\
[wpn_ak74]:weapon\r\nclass = WP_PM\r\nslot = 2\r\nammo_mag_size = 30\r\nammo_class = ammo_545, ammo_545_ap\r\n\
ef_weapon_type = 6\r\n\
[wpn_knife]:weapon\r\nclass = W_KNIFE\r\nslot = 1\r\nef_weapon_type = 1\r\n\
[ammo_545]\r\nclass = AMMO\r\ninv_weight = 0.2\r\nbox_size = 30\r\n\
[wpn_pm]:weapon\r\nclass = WP_PM\r\nslot = 1\r\nammo_mag_size = 8\r\n\
ammo_class = ammo_9x18_fmj, ammo_9x18_pmm\r\nef_weapon_type = 5\r\n\
[wpn_bm16]:weapon\r\nclass = WP_BM16\r\nslot = 2\r\nammo_mag_size = 2\r\n\
ammo_class = ammo_12x70_buck,ammo_12x76_zhekan,ammo_12x76_dart\r\nef_weapon_type = 7\r\n\
[ammo_9x18_fmj]\r\nclass = AMMO\r\ninv_weight = 0.2\r\nbox_size = 20\r\n\
[ammo_12x70_buck]\r\nclass = AMMO\r\ninv_weight = 0.2\r\nbox_size = 10\r\n\
[grenade]\r\nclass = G_F1\r\ninv_weight = 0.3\r\nslot = 3\r\n\
[artefact]\r\nclass = ARTEFACT\r\ninv_weight = 0.5\r\nbelt = true\r\ndefault_to_ruck = false\r\n\
[outfit]\r\nclass = EQU_STLK\r\ninv_weight = 5\r\nslot = 6\r\n\
additional_inventory_weight = 0\r\nadditional_inventory_weight2 = 0\r\n\
burn_protection = 0.1\r\nshock_protection = 0.2\r\nstrike_protection = 0.3\r\n\
wound_protection = 0.4\r\nradiation_protection = 0.5\r\ntelepatic_protection = 0.6\r\n\
chemical_burn_protection = 0.7\r\nexplosion_protection = 0.8\r\nfire_wound_protection = 0.25\r\n\
immunities_sect = outfit_immunities\r\n\
[outfit_immunities]\r\nburn_immunity = 1\r\nshock_immunity = 1\r\nstrike_immunity = 1\r\n\
wound_immunity = 1\r\nradiation_immunity = 1\r\ntelepatic_immunity = 1\r\n\
chemical_burn_immunity = 1\r\nexplosion_immunity = 1\r\nfire_wound_immunity = 1\r\n\
[inventory_box]\r\nclass = O_INVBOX\r\n\
[trader]\r\nmax_item_mass = 20\r\n\
[dog]\r\npanic_threshold = 0.1\r\nef_weapon_type = 2\r\n\
[rank_0]\r\navailable_items = wpn_pm, wpn_bm16\r\n\
[rank_1]\r\navailable_items = mp_wpn_ak74\r\n\
[rank_2]\r\navailable_items = \r\n[rank_3]\r\navailable_items = \r\n\
[rank_4]\r\navailable_items = \r\n",
    stalker_section!()
);

/// A test state: the scripts and the objects.
struct State {
    s: Scripts,
    objects: Rc<RefCell<GameObjects>>,
    services: Rc<RefCell<EngineServices>>,
}

impl State {
    fn inventories(&self) -> Rc<RefCell<Inventories>> {
        self.objects.borrow().inventories()
    }

    fn take(&mut self, owner: u16, item: u16) -> Result<(), String> {
        self.s.take_item(owner, item).map_err(message)
    }

    /// Serves the events; the other events.
    fn serve(&mut self) -> Result<Vec<Event>, String> {
        self.s.serve_inventory_events().map_err(message)
    }

    fn lua(&mut self, name: &str, body: &str) -> Result<(), String> {
        run(&mut self.s, name, &format!("{PRELUDE}{body}"))
    }

    fn parent(&self, id: u16) -> Option<u16> {
        self.objects.borrow().get(id).and_then(|o| o.parent)
    }
}

const PRELUDE: &str = "local actor, stalker, dog, trader, box = obj(0), obj(30), obj(40), obj(60), obj(70)\n\
local function names(list) local t = {} for i, o in ipairs(list) do t[i] = o:section() end return table.concat(t, ' ') end\n";

fn data(id: u16, section: &str, class: &str) -> SpawnData {
    SpawnData {
        id,
        name: format!("{section}{id}").into_bytes(),
        section: section.as_bytes().to_vec(),
        class_id: class_id(class.as_bytes()),
        story_id: -1,
        custom_data: Vec::new(),
        parent: None,
        placement: transform([0.0; 3], [0.0; 3]),
        level_vertex: 0,
        game_vertex: 0,
        health: None,
        server: None,
    }
}

fn message(e: Error) -> String {
    e.message
}

/// A state with everything up to the inventory registered, `_G` loaded,
/// a global `obj(id)` giving handles, the owners, a box and the items
/// lying in the world.
fn state() -> Result<State, String> {
    // The evaluation functions' files for the weapon rating (8.5).
    let tree = Rc::new(Tree(
        [("gamedata/scripts/_g.script".to_owned(), Vec::new())]
            .into_iter()
            .chain(super::evaluation_functions::files())
            .collect(),
    ));
    let aliases = super::evaluation_functions::aliases()?;
    let mut s = Scripts::new(tree.clone(), &aliases, Prefix::Default).map_err(message)?;
    let console = Console::new(ConsoleFiles {
        default_controls: Vec::new(),
        presets: Default::default(),
    });
    let system = ltx::parse(SYSTEM.as_bytes()).map_err(|e| e.to_string())?;
    let services = Rc::new(RefCell::new(EngineServices::new(console, system.clone())));
    s.register_engine_services(Rc::clone(&services))
        .map_err(message)?;
    let files = Rc::new(RefCell::new(FileSystem::new(
        tree,
        aliases,
        Rc::new(system.clone()),
        Rc::new(system),
    )));
    s.register_configuration_and_files(Rc::clone(&files), Rc::clone(&services))
        .map_err(message)?;
    let objects = Rc::new(RefCell::new(GameObjects::new()));
    s.register_game_object_basics(Rc::clone(&objects), Rc::clone(&services), files)
        .map_err(message)?;
    s.register_story(Rc::new(RefCell::new(Story::new())), Rc::default())
        .map_err(message)?;
    s.register_dialogs_and_trade(Rc::new(RefCell::new(DialogsAndTrade::new())))
        .map_err(message)?;
    s.register_inventory().map_err(message)?;
    let shared = Rc::clone(&objects);
    s.lua_mut()
        .register_object_function("obj", move |args| {
            let Some(Value::Number(id)) = args.first() else {
                return Ok(None);
            };
            Ok(shared.borrow().get(*id as u16).and_then(|o| o.handle()))
        })
        .map_err(message)?;
    crate::entry_points::install(s.lua_mut()).map_err(message)?;
    s.load_globals().map_err(message)?;
    let mut spawned = vec![
        (ObjectClass::Player, data(PLAYER, "actor", "O_ACTOR")),
        (
            ObjectClass::Named("CAI_Stalker"),
            data(STALKER, "stalker", "AI_STL_S"),
        ),
        (ObjectClass::Named("CAI_Dog"), data(DOG, "dog", "AI_DOG_R")),
        (
            ObjectClass::Named("CAI_Trader"),
            data(TRADER, "trader", "AI_TRADE"),
        ),
        (
            ObjectClass::Unnamed(class_id(b"O_INVBOX")),
            data(BOX, "inventory_box", "O_INVBOX"),
        ),
    ];
    for &(id, section) in ITEMS {
        let class = match section {
            "wpn_ak74" => ObjectClass::Named("CWeaponAK74"),
            "wpn_knife" => ObjectClass::Named("CWeaponKnife"),
            "outfit" => ObjectClass::Named("CStalkerOutfit"),
            "grenade" => ObjectClass::Named("CF1"),
            _ => ObjectClass::Unnamed(class_id(b"II_DOC")),
        };
        spawned.push((class, data(id, section, "II_DOC")));
    }
    for (class, data) in spawned {
        s.spawn_engine_object(class, data)
            .map_err(|e| e.error.message)?;
    }
    Ok(State {
        s,
        objects,
        services,
    })
}

/// 1.1, 1.2: the 29 names are functions of `game_object`; rounding.
pub fn registered() -> Result<(), String> {
    let mut t = state()?;
    let list = NAMES.map(|n| format!("'{n}'")).join(", ");
    t.lua(
        "registered",
        &format!(
            "for _, n in ipairs({{{list}}}) do eq(type(game_object[n]), 'function', n) end\n\
"
        ),
    )?;
    ensure(rounded(-1.0) == NO_SLOT, || "-1 rounds to no slot".into())?;
    ensure(
        rounded(2.5) == 2 && rounded(3.5) == 4 && rounded(1.4) == 1,
        || "round half even".into(),
    )
}

/// 3.1, 3.2.
pub fn items() -> Result<(), String> {
    let mut t = state()?;
    for item in [100, 113, 104] {
        t.take(STALKER, item)?;
    }
    t.lua(
        "items",
        "eq(stalker:object_count(), 3, 'count')\n\
         eq(stalker:object(0):id(), 100, 'first taken')\n\
         eq(stalker:object(2):id(), 104, 'third')\n\
         eq(stalker:object(3), nil, 'past the end')\n\
         eq(stalker:object(-1), nil, 'negative')\n\
         eq(stalker:object(1.9):id(), 113, 'truncated')\n\
         eq(stalker:object('medkit'):id(), 100, 'the first of its section')\n\
         eq(stalker:object('bread'), nil, 'none')\n\
         eq(box:object_count(), 0, 'not an owner')\n\
         eq(box:object('medkit'), nil, 'not an owner')\n\
         eq(actor:object_count(), 0, 'empty')",
    )
}

/// 3.3: two arguments, list order, failures fatal.
pub fn iterate_inventory() -> Result<(), String> {
    let mut t = state()?;
    for item in [104, 100, 107] {
        t.take(STALKER, item)?;
    }
    t.lua(
        "iterate",
        "local seen = {}\n\
         stalker:iterate_inventory(function(a, item) table.insert(seen, a .. ':' .. item:id()) end, 'x')\n\
         eq(table.concat(seen, ' '), 'x:104 x:100 x:107', 'order and arguments')\n\
         seen = {}\n\
         box:iterate_inventory(function() table.insert(seen, 1) end, 1)\n\
         eq(#seen, 0, 'not an owner')\n\
         actor:iterate_inventory(nil, 1)\n\
         raises(function() stalker:iterate_inventory(5, 1) end, 'no form', 'not a function')",
    )?;
    let r = t.s.exec(
        "=fails",
        b"obj(30):iterate_inventory(function() error('boom', 0) end, nil)",
    );
    ensure(
        r.is_err_and(|e| e.message.contains("LUA error: boom")),
        || "a failing function is fatal".into(),
    )
}

/// 3.4: the order and the owners' rules.
pub fn inventory_for_each() -> Result<(), String> {
    let mut t = state()?;
    // The player: backpack, belt, then the slots that aren't persistent.
    for item in [107, 112, 100, 105, 106, 103, 110, 111] {
        t.take(PLAYER, item)?;
    }
    t.lua(
        "player",
        "local seen = {}\n\
         actor:inventory_for_each(function(item, owner) table.insert(seen, item:section() .. ':' .. owner:id()) end)\n\
         eq(table.concat(seen, ' '), 'medkit:0 artefact:0 wpn_ak74:0 grenade:0 outfit:0', 'player')",
    )?;
    // A stalker's belt doesn't count; its slots do until the engine clears
    // them; a dead one offers what its show list doesn't hold.
    for item in [113, 108, 104] {
        t.take(STALKER, item)?;
    }
    t.lua(
        "stalker",
        "local seen = {}\n\
         stalker:inventory_for_each(function(item) table.insert(seen, item:section()) end)\n\
         eq(table.concat(seen, ' '), 'medkit dar_document4 wpn_knife', 'stalker')",
    )?;
    (t.inventories().borrow_mut().owner_mut(STALKER))
        .ok_or("no stalker inventory")?
        .slots_count = false;
    t.objects
        .borrow_mut()
        .get_mut(STALKER)
        .and_then(|o| o.entity.as_mut())
        .ok_or("no stalker")?
        .health = 0.0;
    t.lua(
        "dead stalker",
        "local seen = {}\n\
         stalker:inventory_for_each(function(item) table.insert(seen, item:section()) end)\n\
         eq(table.concat(seen, ' '), 'medkit dar_document4', 'no slot items')",
    )?;
    // The trader alive: never the PDA, nor an item of an item list.
    for item in [102, 101, 114] {
        t.take(TRADER, item)?;
    }
    t.lua(
        "trader",
        "sell_condition(create_ini_file('[s]\\r\\nlisted\\r\\n'), 's')\n\
         local seen = {}\n\
         trader:inventory_for_each(function(item) table.insert(seen, item:section()) end)\n\
         eq(table.concat(seen, ' '), 'bread', 'trader')\n\
         seen = {}\n\
         box:inventory_for_each(function(item) table.insert(seen, 1) end)\n\
         eq(#seen, 0, 'not an owner')",
    )?;
    t.objects
        .borrow_mut()
        .get_mut(TRADER)
        .and_then(|o| o.entity.as_mut())
        .ok_or("no trader")?
        .health = 0.0;
    t.lua(
        "dead trader",
        "local seen = {}\n\
         trader:inventory_for_each(function(item) table.insert(seen, item:section()) end)\n\
         eq(table.concat(seen, ' '), 'device_pda bread listed', 'every item')",
    )
}

/// What the trade window reads (docs/behavior/trade-lists.md 2.2, 3.1):
/// the items an owner offers, as 3.4 gives them; whether a section is in a
/// buy item list; the maximum weight (character-items.md 4).
pub fn trade_window() -> Result<(), String> {
    let mut t = state()?;
    for item in [102, 101, 114] {
        t.take(TRADER, item)?;
    }
    let offered = t.s.trade_offered(TRADER).map_err(message)?;
    eq_len(&offered, 2, "not the PDA")?;
    t.lua(
        "lists",
        "sell_condition(create_ini_file('[s]\\r\\nlisted\\r\\n'), 's')\n\
         buy_condition(create_ini_file('[b]\\r\\nbread\\r\\n'), 'b')",
    )?;
    let offered = t.s.trade_offered(TRADER).map_err(message)?;
    eq_len(&offered, 1, "the sell list's item left out")?;
    let listed = |t: &mut State, section| t.s.trade_buy_listed(TRADER, section).map_err(message);
    if !listed(&mut t, "bread")? || listed(&mut t, "listed")? {
        return Err("the default buy list".into());
    }
    let weights = [
        t.s.trade_max_weight(TRADER).map_err(message)?,
        t.s.trade_max_weight(STALKER).map_err(message)?,
    ];
    if weights != [20_000.0, 50.0] {
        return Err(format!("maximum weights {weights:?}"));
    }
    Ok(())
}

fn eq_len(v: &[u16], n: usize, what: &str) -> Result<(), String> {
    if v.len() == n {
        Ok(())
    } else {
        Err(format!("{what}: {v:?}"))
    }
}

/// 4: the slot members and the outfit.
pub fn slots() -> Result<(), String> {
    let mut t = state()?;
    t.lua(
        "empty",
        "eq(actor:active_slot(), 4294967295, 'no active slot')\n\
         eq(actor:active_item(), nil, 'nothing in the hands')\n\
         eq(box:active_slot(), 0, 'not an owner')\n\
         eq(box:get_current_outfit_protection(0), 0, 'not an owner')",
    )?;
    for item in [107, 111] {
        t.take(PLAYER, item)?;
    }
    // The first slot taken is pending, active at the update
    // (docs/behavior/active-slot.md 3, 7).
    t.s.update_inventories(None).map_err(message)?;
    t.lua(
        "slots",
        "eq(actor:item_in_slot(2):id(), 107, 'slot 2')\n\
         eq(actor:item_in_slot(1.6):id(), 107, 'rounded')\n\
         eq(actor:item_in_slot(1), nil, 'empty slot')\n\
         eq(actor:item_in_slot(11), nil, 'outside')\n\
         eq(actor:item_in_slot(-1), nil, 'no slot')\n\
         eq(actor:active_slot(), 2, 'the first active slot')\n\
         eq(actor:active_item():id(), 107, 'in the hands')\n\
         eq(actor:get_current_outfit():id(), 111, 'worn outfit')\n\
         eq(math.abs(actor:get_current_outfit_protection(1) - 0.2) < 1e-6, true, 'p times c')\n\
         eq(math.abs(actor:get_current_outfit_protection(10.7)) < 1e-6, true, 'absent key, truncated')\n\
         eq(stalker:get_current_outfit(), nil, 'none')",
    )?;
    t.take(STALKER, 100)?;
    let r =
        t.s.exec("=crash", b"obj(30):get_current_outfit_protection(0)");
    ensure(r.is_err(), || "slot 6 empty is fatal".into())
}

/// 4.1.
pub fn activate_slot() -> Result<(), String> {
    let mut t = state()?;
    for item in [108, 107, 110] {
        t.take(PLAYER, item)?;
    }
    t.s.update_inventories(None).map_err(message)?;
    t.lua(
        "pending",
        "eq(actor:active_slot(), 1, 'the knife first')\n\
         actor:activate_slot(2)\n\
         eq(actor:active_slot(), 1, 'pending until the update')",
    )?;
    t.s.update_inventories(None).map_err(message)?;
    t.lua(
        "after update",
        "eq(actor:active_slot(), 2, 'active')\n\
         actor:activate_slot(7) actor:activate_slot(4)",
    )?;
    t.s.update_inventories(None).map_err(message)?;
    t.lua(
        "refused",
        "eq(actor:active_slot(), 2, 'inactive and empty slots refused')\n\
         actor:activate_slot(-1)",
    )?;
    t.s.update_inventories(None).map_err(message)?;
    (t.inventories().borrow_mut().owner_mut(PLAYER))
        .ok_or("no player inventory")?
        .inventory
        .move_to_backpack(110);
    t.lua(
        "put away",
        "eq(actor:active_slot(), 4294967295, 'no slot')\n\
         eq(actor:item_in_slot(3), nil, 'the grenade in the backpack')\n\
         actor:activate_slot(3)",
    )?;
    t.s.update_inventories(None).map_err(message)?;
    t.lua(
        "grenade",
        "eq(actor:active_slot(), 3, 'the grenade slot')\n\
         eq(actor:item_in_slot(3):id(), 110, 'the first grenade of the backpack')",
    )?;
    let r = t.s.exec("=fatal", b"obj(0):activate_slot(11)");
    ensure(r.is_err(), || "a slot outside the slots is fatal".into())
}

/// 5.1, 5.2, 5.3: the events and the server's handling.
pub fn drop_and_transfer() -> Result<(), String> {
    let mut t = state()?;
    t.take(TRADER, 104)?;
    t.lua(
        "transfer",
        "trader:transfer_item(trader:object('dar_document4'), actor)\n\
         trader:transfer_item(nil, actor)\n\
         trader:transfer_item(stalker, actor)",
    )?;
    let events = t.inventories().borrow().events().to_vec();
    ensure(
        events
            == [
                Event::Drop {
                    holder: TRADER,
                    item: 104,
                },
                Event::Take {
                    taker: PLAYER,
                    item: 104,
                },
            ],
        || format!("transfer events {events:?}"),
    )?;
    ensure(t.parent(104) == Some(TRADER), || "nothing at once".into())?;
    let served = t.serve()?;
    ensure(t.parent(104) == Some(PLAYER), || {
        "the player holds it".into()
    })?;
    ensure(
        served
            == [
                Event::Dropped {
                    holder: TRADER,
                    item: 104,
                    unusable: false,
                },
                Event::Taken {
                    taker: PLAYER,
                    item: 104,
                },
            ],
        || format!("served {served:?}"),
    )?;
    t.lua(
        "player",
        "eq(actor:object('dar_document4'):id(), 104, 'taken')\n\
                     eq(trader:object_count(), 0, 'given')",
    )?;
    // A loose item: the error line, then taken.
    t.lua("loose", "trader:transfer_item(obj(100), stalker)")?;
    let served = t.serve()?;
    ensure(
        served
            == [Event::Taken {
                taker: STALKER,
                item: 100,
            }],
        || format!("only the take served: {served:?}"),
    )?;
    ensure(t.parent(100) == Some(STALKER), || {
        "a loose item is taken".into()
    })?;
    let log = t.services.borrow().console.log().to_vec();
    ensure(
        log.iter()
            .any(|l| l.starts_with("~ ERROR: can't detach independant object."))
            && log
                .iter()
                .any(|l| l.starts_with("sv ownership id_parent stalker30 id_entity medkit100")),
        || format!("log {log:?}"),
    )?;
    // drop_item and drop_item_and_teleport.
    t.lua(
        "drop",
        "stalker:drop_item(obj(100))\n\
         actor:drop_item_and_teleport(obj(104), vector():set(1, 2, 3))",
    )?;
    let others = t.serve()?;
    ensure(t.parent(100).is_none() && t.parent(104).is_none(), || {
        "dropped".into()
    })?;
    ensure(
        others
            == [
                Event::Dropped {
                    holder: STALKER,
                    item: 100,
                    unusable: false,
                },
                Event::Dropped {
                    holder: PLAYER,
                    item: 104,
                    unusable: false,
                },
                Event::PutAt {
                    item: 104,
                    position: [1.0, 2.0, 3.0],
                },
            ],
        || format!("put at {others:?}"),
    )?;
    // Another owner's item: fatal.
    t.take(STALKER, 113)?;
    t.lua("other", "actor:drop_item(obj(113))")?;
    ensure(t.serve().is_err(), || {
        "another owner's item is fatal".into()
    })
}

/// 5.4.
pub fn dropped_marks() -> Result<(), String> {
    let mut t = state()?;
    t.take(STALKER, 100)?;
    t.lua(
        "marks",
        "eq(stalker:marked_dropped(obj(100)), false, 'clear')\n\
         stalker:mark_item_dropped(obj(100))\n\
         eq(stalker:marked_dropped(obj(100)), true, 'set')\n\
         eq(box:marked_dropped(obj(100)), false, 'not an owner')\n\
         actor:mark_item_dropped(obj(101))\n\
         eq(actor:marked_dropped(obj(101)), true, 'a loose item keeps it')",
    )?;
    t.s.update_inventories(None).map_err(message)?;
    t.serve()?;
    ensure(t.parent(100).is_none(), || "dropped at the update".into())?;
    t.take(PLAYER, 101)?;
    t.lua(
        "cleared",
        "eq(stalker:marked_dropped(obj(100)), false, 'mark cleared')\n\
         eq(actor:marked_dropped(obj(101)), false, 'a take clears it')",
    )
}

/// 5.5.
pub fn eat() -> Result<(), String> {
    let mut t = state()?;
    t.take(PLAYER, 101)?;
    t.take(PLAYER, 100)?;
    t.lua("eat", "actor:eat(obj(101)) actor:eat(nil)")?;
    let events = t.inventories().borrow().events().to_vec();
    ensure(
        matches!(
            events.as_slice(),
            [
                Event::Eat {
                    eater: PLAYER,
                    item: 101,
                    ..
                },
                Event::UseObject {
                    player: PLAYER,
                    item: 101
                }
            ]
        ),
        || format!("two portions: {events:?}"),
    )?;
    t.serve()?;
    t.lua("eat again", "actor:eat(obj(101))")?;
    let events = t.inventories().borrow().events().to_vec();
    ensure(
        matches!(
            events.as_slice(),
            [
                Event::Eat { .. },
                Event::UseObject { .. },
                Event::Drop {
                    holder: PLAYER,
                    item: 101
                },
                Event::Destroy { object: 101 }
            ]
        ),
        || format!("used up: {events:?}"),
    )?;
    let served = t.serve()?;
    ensure(
        matches!(
            served.as_slice(),
            [
                Event::Eat { .. },
                Event::UseObject { .. },
                Event::Dropped {
                    holder: PLAYER,
                    item: 101,
                    unusable: true
                },
                Event::Destroy { object: 101 }
            ]
        ),
        || format!("a used-up eatable's drop: {served:?}"),
    )?;
    let r = t.s.exec("=not held", b"obj(30):eat(obj(100))");
    ensure(r.is_err(), || {
        "an item not in the inventory is fatal".into()
    })
}

/// 5.6.
pub fn buy_supplies() -> Result<(), String> {
    let mut t = state()?;
    for item in [100, 103, 104] {
        t.take(TRADER, item)?;
    }
    t.inventories().borrow_mut().performance_counter = 1;
    t.lua(
        "buy",
        "local ini = create_ini_file('[supplies]\\r\\nmedkit = 2, 1\\r\\nbread = 3, 0\\r\\ndevice_pda = 0, 1\\r\\n')\n\
         trader:buy_supplies(ini, 'supplies')\n\
         box:buy_supplies(ini, 'supplies')",
    )?;
    let events = t.inventories().borrow().events().to_vec();
    let create = |s: &str| Event::Create {
        section: s.as_bytes().to_vec(),
        holder: TRADER,
    };
    ensure(
        events
            == [
                Event::Destroy { object: 100 },
                Event::Destroy { object: 104 },
                create("medkit"),
                create("medkit"),
            ],
        || format!("events {events:?}"),
    )?;
    let record = (t.inventories().borrow().owner(TRADER))
        .map(|o| o.restock.clone())
        .unwrap_or_default();
    let want: Vec<(Vec<u8>, f32)> = [("bread", 0.0), ("device_pda", 0.0), ("medkit", 1.0)]
        .iter()
        .map(|(s, v)| (s.as_bytes().to_vec(), *v))
        .collect();
    ensure(record == want, || {
        format!("record {record:?}, sorted lines")
    })?;
    let r = t.s.exec(
        "=missing",
        b"obj(60):buy_supplies(create_ini_file(''), 'absent')",
    );
    ensure(r.is_err(), || "a missing section is fatal".into())
}

/// 6.
pub fn money() -> Result<(), String> {
    let mut t = state()?;
    t.lua(
        "money",
        "actor:give_money(100.9)\n\
         eq(actor:money(), 100, 'given, truncated')\n\
         actor:transfer_money(30, trader)\n\
         eq(actor:money(), 70, 'from')\n\
         eq(trader:money(), 30, 'to')\n\
         actor:transfer_money(80, trader)\n\
         eq(actor:money(), 4294967286, 'wraps')\n\
         actor:transfer_money(1, nil)\n\
         eq(actor:money(), 4294967286, 'nil changes nothing')",
    )?;
    (t.inventories().borrow_mut().owner_mut(TRADER))
        .ok_or("no trader inventory")?
        .infinite_money = true;
    t.lua(
        "infinitive",
        "trader:give_money(-20)\n\
         eq(trader:money(), 110, 'never falls')\n\
         trader:give_money(5)\n\
         eq(trader:money(), 115, 'rises')",
    )?;
    let events = t.inventories().borrow().events().to_vec();
    ensure(
        events.first()
            == Some(&Event::Money {
                owner: PLAYER,
                money: 100,
            }),
        || format!("event 32: {events:?}"),
    )?;
    // The engine's setting as an owner comes online sends no event.
    let sent = events.len();
    t.s.set_owner_money(STALKER, 500).map_err(message)?;
    t.lua("set", "eq(stalker:money(), 500, 'set by the engine')")?;
    ensure(t.inventories().borrow().events().len() == sent, || {
        "the engine's setting sent an event".into()
    })?;
    let r = t.s.exec("=crash", b"obj(70):money()");
    ensure(r.is_err(), || "money on a non-owner is fatal".into())
}

/// 6.1: the engine's settings as an owner comes online.
pub fn money_coming_online() -> Result<(), String> {
    let mut t = state()?;
    // Step 1 before the owner's inventory is made or after; step 2's
    // money as the client data would give it, then step 3's setting.
    t.s.set_owner_infinitive(TRADER, true).map_err(message)?;
    t.s.set_owner_money(TRADER, 700).map_err(message)?;
    t.s.set_money_coming_online(TRADER, 500).map_err(message)?;
    t.lua("kept", "eq(trader:money(), 700, 'infinitive: the larger')")?;
    t.s.set_money_coming_online(TRADER, 900).map_err(message)?;
    t.lua(
        "record",
        "eq(trader:money(), 900, 'infinitive: the record')",
    )?;
    t.s.set_owner_money(STALKER, 700).map_err(message)?;
    t.s.set_owner_infinitive(STALKER, false).map_err(message)?;
    t.s.set_money_coming_online(STALKER, 500).map_err(message)?;
    t.lua(
        "stalker",
        "eq(stalker:money(), 500, 'the record')\n\
         stalker:give_money(-100)\n\
         eq(stalker:money(), 400, 'falls')\n\
         trader:give_money(-100)\n\
         eq(trader:money(), 900, 'never falls')",
    )?;
    let events = t.inventories().borrow().events().to_vec();
    ensure(events.len() == 2, || {
        format!("only the members' event 32: {events:?}")
    })
}

/// docs/behavior/trade-transfers.md 4.1, 4.2, 3.4: each item handed over
/// as the seller's drop and the buyer's take, the seller paid first, by
/// the setting rule without event 32 (`infinitive` never falls, the sums
/// wrap); the money then sent with event 32.
pub fn trade_hand_over() -> Result<(), String> {
    let mut t = state()?;
    t.s.set_owner_money(PLAYER, 500).map_err(message)?;
    t.s.set_owner_money(TRADER, 100_000).map_err(message)?;
    t.s.set_owner_money(STALKER, 10).map_err(message)?;
    (t.inventories().borrow_mut().owner_mut(TRADER))
        .ok_or("no trader inventory")?
        .infinite_money = true;
    t.inventories().borrow_mut().take_events();
    t.s.trade_hand_over(PLAYER, TRADER, 70, 56)
        .map_err(message)?;
    t.s.trade_hand_over(TRADER, PLAYER, 71, 40)
        .map_err(message)?;
    t.s.trade_hand_over(PLAYER, STALKER, 72, 30)
        .map_err(message)?;
    t.lua(
        "paid",
        "eq(actor:money(), 546, 'sold, bought, sold')
         eq(trader:money(), 100040, 'infinitive: paid nothing, got 40')
         eq(stalker:money(), 4294967276, 'wraps')",
    )?;
    let events = t.inventories().borrow_mut().take_events();
    let want = [
        Event::Drop {
            holder: PLAYER,
            item: 70,
        },
        Event::Take {
            taker: TRADER,
            item: 70,
        },
        Event::Drop {
            holder: TRADER,
            item: 71,
        },
        Event::Take {
            taker: PLAYER,
            item: 71,
        },
        Event::Drop {
            holder: PLAYER,
            item: 72,
        },
        Event::Take {
            taker: STALKER,
            item: 72,
        },
    ];
    ensure(events == want, || format!("events 16, 17: {events:?}"))?;
    t.s.trade_send_money(TRADER).map_err(message)?;
    t.s.trade_send_money(PLAYER).map_err(message)?;
    let events = t.inventories().borrow_mut().take_events();
    let want = [
        Event::Money {
            owner: TRADER,
            money: 100_040,
        },
        Event::Money {
            owner: PLAYER,
            money: 546,
        },
    ];
    ensure(events == want, || format!("event 32: {events:?}"))
}

/// 2.2: an owner's inventory set to the engine's own (the player's
/// character state).
pub fn engine_inventory() -> Result<(), String> {
    let mut t = state()?;
    t.take(PLAYER, 101)?;
    t.take(PLAYER, 100)?;
    t.take(STALKER, 107)?;
    t.lua("mark", "actor:mark_item_dropped(obj(107))")?;
    let (mut inventory, rifle) = {
        let inventories = t.inventories();
        let inventories = inventories.borrow();
        let player = inventories.owner(PLAYER).ok_or("no player inventory")?;
        let rifle = inventories.item(107).ok_or("no rifle")?.clone();
        (player.inventory.clone(), rifle)
    };
    let changed = |t: &State| t.inventories().borrow().owner(PLAYER).map(|o| o.changed);
    let before = changed(&t);
    inventory.remove(100);
    inventory.take(rifle);
    let gone =
        t.s.set_owner_inventory(PLAYER, &inventory)
            .map_err(message)?;
    ensure(gone == [100], || format!("gone {gone:?}"))?;
    ensure(
        t.parent(100).is_none() && t.parent(107) == Some(PLAYER),
        || format!("parents {:?} {:?}", t.parent(100), t.parent(107)),
    )?;
    ensure(changed(&t) != before, || "not stamped as changed".into())?;
    t.lua(
        "seen",
        "eq(actor:object_count(), 2, 'the engine items')\n\
         eq(actor:object(1):section(), 'wpn_ak74', 'in its order')\n\
         eq(stalker:object_count(), 0, 'taken from its holder')\n\
         eq(actor:marked_dropped(obj(107)), false, 'the mark cleared')",
    )?;
    let again =
        t.s.set_owner_inventory(PLAYER, &inventory)
            .map_err(message)?;
    ensure(again.is_empty(), || format!("the same again: {again:?}"))
}

/// 7.
pub fn ammunition() -> Result<(), String> {
    let mut t = state()?;
    for item in [107, 109, 108] {
        t.take(STALKER, item)?;
    }
    t.lua(
        "ammo",
        "local rifle, knife = obj(107), obj(108)\n\
         eq(rifle:get_ammo_in_magazine(), 30, 'a full magazine')\n\
         eq(rifle:get_ammo_total(), 60, 'a box of its type at its box size')\n\
         eq(knife:get_ammo_total(), 0, 'no box of its type: the magazine')\n\
         eq(stalker:get_ammo_total(), 0, 'not a weapon')\n\
         rifle:set_ammo_elapsed(45)\n\
         eq(rifle:get_ammo_in_magazine(), 45, 'not limited')\n\
         rifle:unload_magazine()\n\
         eq(rifle:get_ammo_in_magazine(), 0, 'unloaded')\n\
         knife:unload_magazine()\n\
         eq(box:get_ammo_in_magazine(), 0, 'other objects')",
    )?;
    // 7.5: the spawn data's rounds, at most the box size.
    t.s.spawn_ammunition(109, 12).map_err(message)?;
    t.lua(
        "spawned",
        "eq(obj(107):get_ammo_total(), 12, 'the spawn data rounds')",
    )?;
    t.s.spawn_ammunition(109, 31).map_err(message)?;
    t.lua(
        "above",
        "eq(obj(107):get_ammo_total(), 30, 'at most the box size')",
    )?;
    // The player's boxes hold the rounds the engine's reloading left them
    // (weapon-reloading.md 4).
    t.take(PLAYER, 107)?;
    t.take(PLAYER, 109)?;
    let mut inventory = {
        let inventories = t.inventories();
        let inventories = inventories.borrow();
        let player = inventories.owner(PLAYER).ok_or("no player inventory")?;
        player.inventory.clone()
    };
    for i in inventory.items.iter_mut().filter(|i| i.id == 109) {
        i.state = volya_engine_core::character::inventory::ItemState::Ammunition { rounds_left: 7 };
    }
    t.s.set_owner_inventory(PLAYER, &inventory)
        .map_err(message)?;
    t.lua(
        "reloaded",
        "eq(obj(107):get_ammo_total(), 7, 'the rounds the engine left')",
    )
}

/// script-api-script-and-smart-zones.md 5.2.1: a dropped item is enabled
/// again unless it is not useful as it is dropped: an eaten-up eatable
/// item stays disabled and invisible, an empty local ammunition box asks
/// for its own destruction.
pub fn dropped_enabling() -> Result<(), String> {
    let mut t = state()?;
    let shown = |t: &State, id: u16| {
        let o = t.objects.borrow();
        let o = o.get(id).expect("listed");
        (
            o.enabled,
            o.visible,
            t.inventories().borrow().marks(id).kept_disabled,
        )
    };
    // A useful medkit: enabled again.
    t.take(STALKER, 100)?;
    ensure(shown(&t, 100) == (false, true, false), || {
        "attached: disabled".into()
    })?;
    t.lua("medkit", "stalker:drop_item(obj(100))")?;
    t.serve()?;
    ensure(shown(&t, 100) == (true, true, false), || {
        format!("a useful item dropped: {:?}", shown(&t, 100))
    })?;
    // Bread of two portions eaten up: dropped not useful.
    t.take(PLAYER, 101)?;
    t.lua("bread", "actor:eat(obj(101)) actor:eat(obj(101))")?;
    t.serve()?;
    ensure(shown(&t, 101) == (false, false, true), || {
        format!("an eaten-up item dropped: {:?}", shown(&t, 101))
    })?;
    // An empty ammunition box, local or not.
    t.s.spawn_ammunition(109, 0).map_err(message)?;
    t.take(STALKER, 109)?;
    t.lua("box", "stalker:drop_item(obj(109))")?;
    t.serve()?;
    let others = t.serve()?;
    ensure(
        shown(&t, 109) == (false, true, true) && others.is_empty(),
        || format!("an empty box dropped: {:?} {others:?}", shown(&t, 109)),
    )?;
    if let Some(o) = t.objects.borrow_mut().get_mut(109) {
        o.local = true;
    }
    t.take(STALKER, 109)?;
    t.lua("local box", "stalker:drop_item(obj(109))")?;
    t.serve()?;
    let others = t.serve()?;
    ensure(others == [Event::Destroy { object: 109 }], || {
        format!("a local empty box asks for its destruction: {others:?}")
    })?;
    ensure(!shown(&t, 109).0, || "the box stays disabled".into())
}

/// 8.4: with no enemy, the carried weapons by type, kept while usable.
pub fn best_weapon() -> Result<(), String> {
    let mut t = state()?;
    t.lua("none", "eq(stalker:best_weapon(), nil, 'no weapon')")?;
    t.take(STALKER, 107)?;
    t.lua(
        "rifle",
        "eq(stalker:best_weapon():id(), 107, 'its only weapon')",
    )?;
    t.take(STALKER, 108)?;
    t.lua(
        "kept",
        "eq(stalker:best_weapon():id(), 107, 'kept while usable')\n\
         obj(107):unload_magazine()\n\
         eq(stalker:best_weapon():id(), 108, 'no rounds: chosen again')",
    )?;
    t.take(STALKER, 109)?;
    t.lua(
        "rounds",
        "eq(obj(107):get_ammo_total(), 30, 'a box')\n\
         eq(stalker:best_weapon():id(), 108, 'the knife is kept')",
    )?;
    let mut u = state()?;
    for item in [108, 107] {
        u.take(STALKER, item)?;
    }
    u.lua(
        "type",
        "eq(stalker:best_weapon():id(), 107, 'the greater type')",
    )?;
    if let Some(e) = (u.objects.borrow_mut().get_mut(STALKER)).and_then(|o| o.entity.as_mut()) {
        e.health = 0.0;
    }
    u.lua("dead", "eq(stalker:best_weapon(), nil, 'health 0')")
}

/// 8.6 with no enemy: a novice's pistol with one full box counts its
/// magazine and the box (7.2, 7.5) and becomes its best weapon; a shotgun
/// with a buckshot box, of the greater type, is not chosen while the
/// pistol stays usable (8.4 step 1).
pub fn campfire_novice() -> Result<(), String> {
    let mut t = state()?;
    let ammo = ObjectClass::Unnamed(class_id(b"AMMO"));
    let shotgun = ObjectClass::Named("CWeaponBM16");
    let items = [
        (120, ObjectClass::Named("CWeaponPM"), "wpn_pm", "WP_PM"),
        (121, ammo, "ammo_9x18_fmj", "AMMO"),
        (122, shotgun, "wpn_bm16", "WP_BM16"),
        (123, ammo, "ammo_12x70_buck", "AMMO"),
    ];
    for (id, class, section, class_name) in items {
        (t.s.spawn_engine_object(class, data(id, section, class_name)))
            .map_err(|e| e.error.message)?;
    }
    t.take(STALKER, 120)?;
    t.s.spawn_ammunition(121, 20).map_err(message)?;
    t.take(STALKER, 121)?;
    t.lua(
        "pistol",
        "eq(obj(120):get_ammo_total(), 28, '8 in the magazine, 20 in the box')\n\
         eq(stalker:best_weapon():id(), 120, 'the pistol, type 5')",
    )?;
    t.take(STALKER, 122)?;
    t.s.spawn_ammunition(123, 10).map_err(message)?;
    t.take(STALKER, 123)?;
    t.lua(
        "shotgun",
        "eq(obj(122):get_ammo_total(), 12, '2 in the magazine, 10 in the buckshot box')\n\
         eq(stalker:best_weapon():id(), 120, 'kept while usable')",
    )
}

/// 8.
pub fn other_items() -> Result<(), String> {
    let mut t = state()?;
    t.take(STALKER, 107)?;
    t.lua(
        "attachable",
        "eq(obj(100):attachable_item_enabled(), false, 'initially')\n\
         obj(100):enable_attachable_item(true)\n\
         eq(obj(100):attachable_item_enabled(), true, 'no holder: the flag')\n\
         obj(107):enable_attachable_item(true)\n\
         eq(obj(107):attachable_item_enabled(), true, 'a stalker carries it')\n\
         eq(box:attachable_item_enabled(), false, 'not an item')\n\
         eq(box:is_inv_box_empty(), true, 'an empty box')\n\
         eq(stalker:is_inv_box_empty(), false, 'not a box')\n\
         eq(stalker:best_item(), nil, 'a fighter: an empty item memory')\n\
         eq(box:best_item(), nil, 'not a fighter')\n\
         eq(dog:best_weapon(), nil, 'not a stalker')",
    )?;
    let events = t.inventories().borrow().events().to_vec();
    ensure(
        events
            == [Event::Attachment {
                item: 107,
                holder: STALKER,
                attached: true,
            }],
        || format!("{events:?}"),
    )?;
    if let Some(o) = t.objects.borrow_mut().get_mut(100) {
        o.parent = Some(BOX);
    }
    t.lua(
        "box",
        "eq(box:is_inv_box_empty(), false, 'it holds an item')",
    )
}

/// 9: a dead character's items, as `death_manager` walks them.
pub fn worked_example() -> Result<(), String> {
    let mut t = state()?;
    for item in [100, 107, 108] {
        t.take(STALKER, item)?;
    }
    t.lua(
        "worked example",
        "local seen = {}\n\
         local function keep_item(npc, item)\n\
           if item:id() == npc:item_in_slot(1):id() or item:id() == npc:item_in_slot(2):id() then\n\
             item:unload_magazine()\n\
           end\n\
           table.insert(seen, item:section())\n\
         end\n\
         stalker:iterate_inventory(keep_item, stalker)\n\
         eq(table.concat(seen, ' '), 'medkit wpn_ak74 wpn_knife', 'list order')\n\
         eq(obj(107):get_ammo_in_magazine(), 0, 'slot 2 unloaded')\n\
         eq(stalker:object('wpn_ak74'):id(), 107, 'object(k)')\n\
         eq(stalker:marked_dropped(obj(107)), false, 'not marked')",
    )
}

/// Makes object `id` lie where the item memory finds it (8.3): seen by
/// creatures, its spawn data's state flags `flags`, on vertex 0 of a
/// level graph.
fn lying(t: &State, id: u16, flags: u32) {
    let mut objects = t.objects.borrow_mut();
    if objects.level_graph.is_none() {
        objects.level_graph = Some(super::level::grid());
    }
    if let Some(o) = objects.get_mut(id) {
        o.seen_by_creatures = true;
        o.state_flags = flags;
        o.level_vertex = 0;
    }
}

/// Both state-flag bits the item memory reads (8.3): useful, AI locations.
const FOUND: u32 = 0x20 | 0x80;

fn item_test(t: &State, id: u16) -> Result<bool, String> {
    let ctx = t.s.inventory_context().map_err(message)?;
    crate::inventory::stalker_item_test(&ctx, STALKER, id)
}

/// 8.3: the stalker's item test of a rifle lying in the world: the common
/// test's flags, covering by a comparable carried weapon (ammunition,
/// condition, type, rank) and a weapon in no rank.
pub fn item_memory() -> Result<(), String> {
    let mut t = state()?;
    let rifle = ObjectClass::Named("CWeaponAK74");
    for id in [115, 116] {
        (t.s.spawn_engine_object(rifle, data(id, "wpn_ak74", "WP_AK74")))
            .map_err(|e| e.error.message)?;
    }
    ensure(!item_test(&t, 115)?, || "not seen by creatures".into())?;
    lying(&t, 115, 0x80);
    ensure(!item_test(&t, 115)?, || "the useful flag clear".into())?;
    lying(&t, 115, 0x20);
    ensure(!item_test(&t, 115)?, || "no AI locations".into())?;
    lying(&t, 115, FOUND);
    ensure(item_test(&t, 115)?, || "nothing carried".into())?;
    // A pistol (type 5) is not comparable with a rifle (type 6).
    let pistol = ObjectClass::Named("CWeaponPM");
    (t.s.spawn_engine_object(pistol, data(120, "wpn_pm", "WP_PM"))).map_err(|e| e.error.message)?;
    t.take(STALKER, 120)?;
    ensure(item_test(&t, 115)?, || {
        "a pistol doesn't cover a rifle".into()
    })?;
    // A carried rifle of the same rank covers it.
    t.take(STALKER, 116)?;
    ensure(!item_test(&t, 115)?, || "a carried rifle covers it".into())?;
    // Conditions within 0.05: the same type and rank, so it covers; a
    // worse one doesn't.
    let set_condition = |t: &State, id: u16, condition: f32| {
        let inventories = t.inventories();
        let mut inventories = inventories.borrow_mut();
        let owner = inventories.owner_mut(STALKER).expect("an owner");
        if let Some(i) = owner.inventory.items.iter_mut().find(|i| i.id == id) {
            i.condition = condition;
        }
    };
    set_condition(&t, 116, 0.97);
    ensure(!item_test(&t, 115)?, || "within 0.05: covered".into())?;
    set_condition(&t, 116, 0.5);
    ensure(item_test(&t, 115)?, || "a worse carried rifle".into())?;
    // Not a weapon, or the bolt: no.
    lying(&t, 103, FOUND);
    ensure(!item_test(&t, 103)?, || "the bolt".into())?;
    // A weapon in no rank fails a check.
    lying(&t, 108, FOUND);
    let failed = item_test(&t, 108);
    ensure(failed.is_err(), || {
        format!("the knife has no rank: {failed:?}")
    })?;
    let log = t.services.borrow().console.log().join("\n");
    ensure(log.contains("cannot find rank for"), || log.clone())
}

/// 8.5: the rating of synthetic `WeaponEffectiveness` (value *k* at index
/// *k*): a pistol (type 5, index 4) against a dog (type 2, index 1) at 10
/// m (index 1), at 2 m (index 0), and against the player carrying a rifle
/// (type 6, index 5) with enough rounds at 0 m, then without; against the
/// stalker itself.
pub fn weapon_rating() -> Result<(), String> {
    let t = state()?;
    let pistol = ObjectClass::Named("CWeaponPM");
    let mut s = t.s;
    (s.spawn_engine_object(pistol, data(120, "wpn_pm", "WP_PM"))).map_err(|e| e.error.message)?;
    s.take_item(STALKER, 120).map_err(message)?;
    let ctx = s.inventory_context().map_err(message)?;
    let at = |id: u16, x: f32| {
        if let Some(o) = t.objects.borrow_mut().get_mut(id) {
            o.placement = transform([x, 0.0, 0.0], [0.0; 3]);
        }
    };
    let rate = |enemy| crate::inventory::weapon_rating(&ctx, STALKER, enemy, 120);
    at(DOG, 10.0);
    ensure(rate(DOG)? == 148.0, || format!("10 m: {:?}", rate(DOG)))?;
    at(DOG, 2.0);
    ensure(rate(DOG)? == 147.0, || format!("2 m: {:?}", rate(DOG)))?;
    s.take_item(PLAYER, 107).map_err(message)?;
    ensure(rate(PLAYER)? == 159.0, || {
        format!("the player: {:?}", rate(PLAYER))
    })?;
    run(
        &mut s,
        "unload",
        &format!("{PRELUDE}obj(107):unload_magazine()"),
    )?;
    ensure(rate(PLAYER)? == 144.0, || {
        format!("no rounds: {:?}", rate(PLAYER))
    })?;
    // Against itself: its pistol in slot 1 has 8 rounds, above 8 / 10.
    ensure(rate(STALKER)? == 156.0, || {
        format!("itself: {:?}", rate(STALKER))
    })
}

/// Gives stalker `STALKER` the enemy `enemy` and the item memory's list
/// `items`.
fn remember(t: &mut State, enemy: Option<u16>, items: &[u16]) -> Result<(), String> {
    if !t.objects.borrow().senses.creatures.contains_key(&STALKER) {
        t.s.senses_come_online(STALKER).map_err(message)?;
    }
    let mut objects = t.objects.borrow_mut();
    let s = (objects.senses.creatures.get_mut(&STALKER)).ok_or("no senses")?;
    s.memory.enemy.enemy = enemy;
    s.memory.items.candidates = items.to_vec();
    Ok(())
}

/// 8.4 with an enemy: the carried weapons by their rating, kept while the
/// rating stays, chosen again when the enemy changes.
pub fn best_weapon_against_an_enemy() -> Result<(), String> {
    let mut t = state()?;
    let pistol = ObjectClass::Named("CWeaponPM");
    let ammo = ObjectClass::Unnamed(class_id(b"AMMO"));
    (t.s.spawn_engine_object(pistol, data(120, "wpn_pm", "WP_PM"))).map_err(|e| e.error.message)?;
    (t.s.spawn_engine_object(ammo, data(121, "ammo_9x18_fmj", "AMMO")))
        .map_err(|e| e.error.message)?;
    t.take(STALKER, 120)?;
    t.s.spawn_ammunition(121, 20).map_err(message)?;
    t.take(STALKER, 121)?;
    if let Some(o) = t.objects.borrow_mut().get_mut(DOG) {
        o.placement = transform([10.0, 0.0, 0.0], [0.0; 3]);
    }
    t.lua(
        "no enemy",
        "eq(stalker:best_weapon():id(), 120, 'the pistol')",
    )?;
    remember(&mut t, Some(DOG), &[])?;
    // Stored 5 (its type); rated 148 now: chosen again, stored 148.
    t.lua(
        "a dog",
        "eq(stalker:best_weapon():id(), 120, 'the pistol again')",
    )?;
    // The rifle rates 184, but the pistol's rating stays: kept.
    t.take(STALKER, 107)?;
    t.lua(
        "kept",
        "eq(stalker:best_weapon():id(), 120, 'kept while rated the same')",
    )?;
    t.inventories().borrow_mut().enemy_changed(STALKER);
    t.lua(
        "changed",
        "eq(stalker:best_weapon():id(), 107, 'the rifle, rated higher')",
    )?;
    let ctx = t.s.inventory_context().map_err(message)?;
    let choice = crate::inventory::weapon_choice(&ctx, STALKER);
    ensure(
        choice.killing == Some(107) && choice.to_take.is_none(),
        || format!("{choice:?}"),
    )
}

/// 8.4 steps 3 and 4: with nothing usable carried, a ready rifle the
/// stalker has seen becomes the weapon to take and `best_weapon()` nil; an
/// empty one, with its ammunition seen, the weapon and the ammunition to
/// take.
pub fn seen_weapons() -> Result<(), String> {
    let mut t = state()?;
    lying(&t, 107, FOUND);
    lying(&t, 109, FOUND);
    remember(&mut t, None, &[107])?;
    t.lua("seen", "eq(stalker:best_weapon(), nil, 'nothing carried')")?;
    let ctx = t.s.inventory_context().map_err(message)?;
    let choice = crate::inventory::weapon_choice(&ctx, STALKER);
    ensure(
        choice.to_take == Some(107) && choice.ammo_to_take.is_none(),
        || format!("a ready rifle: {choice:?}"),
    )?;
    t.lua("empty", "obj(107):unload_magazine()")?;
    remember(&mut t, None, &[107])?;
    t.lua("seen", "eq(stalker:best_weapon(), nil, 'nothing carried')")?;
    let choice = crate::inventory::weapon_choice(&ctx, STALKER);
    ensure(choice.to_take.is_none(), || {
        format!("not ready: {choice:?}")
    })?;
    remember(&mut t, None, &[107, 109])?;
    t.lua("seen", "eq(stalker:best_weapon(), nil, 'nothing carried')")?;
    let choice = crate::inventory::weapon_choice(&ctx, STALKER);
    ensure(
        choice.to_take == Some(107) && choice.ammo_to_take == Some(109),
        || format!("its ammunition seen: {choice:?}"),
    )
}

/// 8.3: `best_item()` gives a fighter's selection.
pub fn best_item() -> Result<(), String> {
    let mut t = state()?;
    remember(&mut t, None, &[107])?;
    if let Some(s) = t.objects.borrow_mut().senses.creatures.get_mut(&STALKER) {
        s.memory.items.chosen = Some(107);
    }
    t.lua(
        "chosen",
        "eq(stalker:best_item():id(), 107, 'its selection')\n\
         eq(box:best_item(), nil, 'not a fighter')",
    )
}
