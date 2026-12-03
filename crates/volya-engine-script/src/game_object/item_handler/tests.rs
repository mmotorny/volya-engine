// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

use super::*;
use crate::inventory::Event;
use volya_engine_core::character::inventory::ItemConfig;
use volya_engine_core::stalker_weapons::NO_ENEMY;
use volya_engine_core::weapons::hand;
use volya_engine_formats::ltx;

const STALKER: u16 = 1;
const RIFLE: u16 = 10;
const PISTOL: u16 = 11;

fn config() -> Config {
    let weapon = "visual = v\nscope_status = 0\nsilencer_status = 0\ngrenade_launcher_status = 0\n\
        hand_dependence = 1\norientation = 0, 0, 0\nposition = 0, 0, 0\n";
    let strap = "strap_bone0 = bip01_spine2\nstrap_bone1 = bip01_spine1\n\
        strap_orientation = 0, 0, 0\nstrap_position = 0, 0, 0\n";
    let text = format!(
        "[rifle]\nclass = WP_BM16\nslot = 2\nanimation_slot = 3\ninv_weight = 3\n\
         ammo_mag_size = 2\n{weapon}{strap}\
         [pistol]\nclass = WP_PM\nslot = 1\nanimation_slot = 1\ninv_weight = 1\n\
         ammo_mag_size = 8\n{weapon}\
         [inventory]\nmax_weight = 50\nmax_belt = 5\n"
    );
    ltx::parse(text.as_bytes()).unwrap()
}

/// A stalker's inventories with `sections` taken (ids from 10), the first
/// in its active slot and idle.
fn inventories(system: &Config, sections: &[&str]) -> (Inventories, ItemHandler) {
    let mut inventories = Inventories::new();
    let mut handler = ItemHandler::new();
    let owner = inventories.make_owner(STALKER, false, system).unwrap();
    for (k, s) in sections.iter().enumerate() {
        let config = ItemConfig::read(system, s).unwrap();
        let item = InventoryItem::create(config, 10 + k as u16, None, 0, "");
        owner.inventory.take(item);
        handler.taken(owner.inventory.items.last().unwrap());
    }
    owner.inventory.update();
    let active = owner.inventory.active_slot;
    for i in &mut owner.inventory.items {
        if let Some(w) = &mut i.weapon {
            w.state = if active == i.config.slot_number() {
                hand::IDLE
            } else {
                hand::HIDDEN
            };
        }
    }
    (inventories, handler)
}

/// Runs `f` with the stalker's hands at clock `now`.
fn with<R>(
    inventories: &mut Inventories,
    system: &Config,
    now: u32,
    f: impl FnOnce(&mut StalkerHands<'_>) -> R,
) -> R {
    let mut no_test = |_: &Inventory| LineOfFire::default();
    let mut hands = StalkerHands {
        id: STALKER,
        now,
        inventories,
        system,
        random: None,
        crt: None,
        script_animations_empty: true,
        line_of_fire: &mut no_test,
        empty: empty_inventory(),
    };
    f(&mut hands)
}

fn inventory(inventories: &mut Inventories) -> &mut Inventory {
    &mut inventories.owner_mut(STALKER).unwrap().inventory
}

/// Stalker-weapons.md 3 over a stalker's inventory: strapping a rifle in
/// its hands, the members' answers (X 10.2) and the motions' item
/// (`SM` 6.2) follow the handler's states and its strapped mark.
#[test]
fn strapping_reaches_the_members_and_the_motions() {
    let system = config();
    let (mut inv, mut h) = inventories(&system, &["rifle"]);
    assert_eq!(strapped(&system, &h, inventory(&mut inv)), (false, true));
    with(&mut inv, &system, 1_000, |hands| {
        h.set_goal(9, Some(RIFLE), NO_ENEMY, hands).unwrap();
        h.update(hands).unwrap();
    });
    assert_eq!(h.state(), Some(3));
    // In the transition states neither answers true.
    assert_eq!(strapped(&system, &h, inventory(&mut inv)), (false, false));
    h.torso_ended();
    with(&mut inv, &system, 1_100, |hands| h.update(hands).unwrap());
    assert_eq!(h.state(), Some(4));
    h.torso_ended();
    with(&mut inv, &system, 1_200, |hands| h.update(hands).unwrap());
    assert_eq!(h.state(), Some(7));
    assert_eq!(strapped(&system, &h, inventory(&mut inv)), (true, false));
    let item = active_item(&system, &h, inventory(&mut inv)).unwrap();
    assert_eq!(
        item,
        ActiveItem::Weapon {
            strapped: true,
            slot: 3,
            state: u32::from(hand::IDLE),
            reload_kind: 0,
        }
    );
    // The mount's mark is fact 2 (weapon-attachment.md 3).
    let w = inventory(&mut inv)
        .item(RIFLE)
        .unwrap()
        .weapon
        .as_ref()
        .unwrap();
    assert!(w.mount.strapped);
}

/// X 10.2: a weapon that can't be strapped answers unstrapped; strapping
/// it idles instead and hides nothing (CH-20 2.2).
#[test]
fn a_weapon_without_strap_keys() {
    let system = config();
    let (mut inv, mut h) = inventories(&system, &["pistol"]);
    with(&mut inv, &system, 1_000, |hands| {
        h.set_goal(9, Some(10), NO_ENEMY, hands).unwrap();
        h.update(hands).unwrap();
    });
    assert_eq!(h.state(), Some(8));
    assert_eq!(strapped(&system, &h, inventory(&mut inv)), (false, true));
    let item = active_item(&system, &h, inventory(&mut inv)).unwrap();
    assert!(matches!(
        item,
        ActiveItem::Weapon {
            strapped: false,
            slot: 1,
            ..
        }
    ));
}

/// CH-20 2.5: the drop action sends event 3 for the item.
#[test]
fn the_drop_reaches_the_inventory_events() {
    let system = config();
    let (mut inv, mut h) = inventories(&system, &["rifle"]);
    with(&mut inv, &system, 1_000, |hands| {
        h.set_goal(10, Some(RIFLE), NO_ENEMY, hands).unwrap();
        h.update(hands).unwrap();
    });
    assert_eq!(h.state(), Some(2));
    assert_eq!(
        inv.events(),
        &[Event::Drop {
            holder: STALKER,
            item: RIFLE
        }]
    );
}

/// CH-20 8: ready to kill with the best weapon in the active slot.
#[test]
fn ready_to_kill_reads_the_best_weapon_in_the_hands() {
    let system = config();
    let (mut inv, _) = inventories(&system, &["rifle", "pistol"]);
    let i = inventory(&mut inv);
    // The rifle's magazine is full (2 rounds), idle in the active slot.
    assert!(ready_to_kill(Some(RIFLE), i, false));
    assert!(ready_to_kill(Some(RIFLE), i, true));
    assert!(!ready_to_kill(Some(PISTOL), i, false));
    assert!(!ready_to_kill(None, i, false));
    let rifle = i.items.iter_mut().find(|x| x.id == RIFLE).unwrap();
    if let ItemState::Weapon(w) = &mut rifle.state {
        w.ammo_in_magazine = 1;
    }
    assert!(ready_to_kill(Some(RIFLE), i, false));
    assert!(!ready_to_kill(Some(RIFLE), i, true));
    rifle_state(i, hand::RELOAD);
    assert!(!ready_to_kill(Some(RIFLE), i, false));
}

fn rifle_state(i: &mut Inventory, state: u8) {
    let rifle = i.items.iter_mut().find(|x| x.id == RIFLE).unwrap();
    rifle.weapon.as_mut().unwrap().state = state;
}

/// A stalker's weapons reach its ammunition with its rounds now (script
/// API S 7.5), and what they leave comes back; a box they emptied gets the
/// dropped mark, which the inventories' update serves (5.4).
#[test]
fn the_weapons_reach_the_ammunition_as_it_is() {
    let text = "[ammo]\nclass = AMMO\ninv_weight = 0.2\nbox_size = 20\n\
        [inventory]\nmax_weight = 50\nmax_belt = 5\n";
    let system = ltx::parse(text.as_bytes()).unwrap();
    let mut inv = Inventories::new();
    let owner = inv.make_owner(STALKER, false, &system).unwrap();
    let config = ItemConfig::read(&system, "ammo").unwrap();
    owner
        .inventory
        .take(InventoryItem::create(config, 30, None, 0, ""));
    let seen = inv.with_ammunition(&system, STALKER, |i| {
        let b = i.items.iter_mut().find(|x| x.id == 30).unwrap();
        let seen = b.state.clone();
        b.state = ItemState::Ammunition { rounds_left: 0 };
        b.drop_marked = true;
        seen
    });
    assert_eq!(seen, Ok(Some(ItemState::Ammunition { rounds_left: 20 })));
    assert!(inv.marks(30).dropped);
    let after = inv.with_ammunition(&system, STALKER, |i| {
        let b = i.item(30).unwrap();
        (b.state.clone(), b.drop_marked)
    });
    assert_eq!(
        after,
        Ok(Some((ItemState::Ammunition { rounds_left: 0 }, false)))
    );
    assert_eq!(inv.with_ammunition(&system, 99, |_| ()), Ok(None));
}
