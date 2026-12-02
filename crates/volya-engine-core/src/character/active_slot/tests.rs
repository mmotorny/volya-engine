// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! docs/behavior/active-slot.md on synthetic inventories.

use super::*;
use crate::character::inventory::InventoryConfig;
use crate::config::Config;
use volya_engine_formats::ltx;

const EAT: &str = "eat_health = 0.1\neat_power = 0\neat_satiety = 0\neat_radiation = 0\n\
                   wounds_heal_perc = 0\neat_portions_num = 1\n";

fn system() -> Config {
    let weapon = "visual = v\nammo_mag_size = 0\nscope_status = 0\nsilencer_status = 0\n\
                  grenade_launcher_status = 0\n";
    let text = format!(
        "[wpn_knife]\nclass = WP_KNIFE\nslot = 0\ninv_weight = 1\n{weapon}\
         [wpn_pm]\nclass = WP_PM\nslot = 1\ninv_weight = 1\n{weapon}\
         [wpn_ak74]\nclass = WP_AK74\nslot = 2\ninv_weight = 3\n{weapon}\
         [grenade_f1]\nclass = G_F1\nvisual = v\nslot = 3\ninv_weight = 0.5\n\
         [grenade_rgd5]\nclass = G_RGD5\nvisual = v\nslot = 3\ninv_weight = 0.5\n\
         [wpn_binoc]\nclass = WP_BINOC\nslot = 4\ninv_weight = 1\n{weapon}\
         [bolt]\nclass = II_BOLT\nvisual = v\nslot = 5\ninv_weight = 0\n\
         [device_pda]\nclass = D_PDA\nvisual = v\nslot = 7\ninv_weight = 0.3\n\
         [medkit]\nclass = II_MEDKI\nvisual = v\ninv_weight = 0.1\n{EAT}\
         [medkit_army]\nclass = II_MEDKI\nvisual = v\ninv_weight = 0.1\n{EAT}\
         [medkit_fixed]\nclass = II_MEDKI\nvisual = v\ninv_weight = 0.1\ncan_take = false\n{EAT}\
         [bandage]\nclass = II_BANDG\nvisual = v\ninv_weight = 0.05\n{EAT}\
         [inventory]\nmax_weight = 50\nmax_belt = 5\n"
    );
    ltx::parse(text.as_bytes()).unwrap()
}

fn item(system: &Config, section: &str, id: u16) -> InventoryItem {
    InventoryItem::create(ItemConfig::read(system, section).unwrap(), id, None, 0, "")
}

/// An inventory that took `sections`, ids from 1, and was updated.
fn inventory(sections: &[&str]) -> (Config, Inventory) {
    let system = system();
    let mut inv = Inventory::new(InventoryConfig::read(&system).unwrap());
    for (n, s) in sections.iter().enumerate() {
        inv.take(item(&system, s, n as u16 + 1));
    }
    inv.update();
    (system, inv)
}

fn state(inv: &Inventory) -> (Option<u8>, Option<u8>) {
    (inv.active_slot, inv.pending_slot())
}

/// Weapon `id`'s hand state (weapon-states.md 2).
fn weapon_state(inv: &Inventory, id: u16) -> u8 {
    inv.item(id).unwrap().weapon.as_ref().unwrap().state
}

#[test]
fn item_kinds_answer_as_their_class() {
    let system = system();
    let kind = |s| ItemConfig::read(&system, s).unwrap().hand_kind();
    assert_eq!(kind("wpn_knife"), HandKind::Weapon);
    assert_eq!(kind("wpn_binoc"), HandKind::Weapon);
    assert_eq!(kind("grenade_rgd5"), HandKind::Grenade);
    assert_eq!(kind("bolt"), HandKind::Bolt);
    assert_eq!(kind("device_pda"), HandKind::Other);
    // A weapon is free at once when put away; the bolt only once its
    // hiding request came back (3.1).
    let mut pm = item(&system, "wpn_pm", 1);
    pm.take_out();
    let w = pm.weapon.as_ref().unwrap();
    assert_eq!(w.state, hand::IDLE);
    assert_eq!(w.requested().collect::<Vec<_>>(), [hand::SHOWING]);
    assert!(!pm.hand_free());
    pm.put_away();
    assert!(pm.hand_free() && !pm.putting_away());
    let mut bolt = item(&system, "bolt", 2);
    bolt.take_out();
    bolt.hand_request_back();
    assert_eq!(bolt.hand.state, HandState::Idle);
    bolt.put_away();
    assert!(!bolt.hand_free(), "still idle until the request comes back");
    let pda = item(&system, "device_pda", 3);
    assert!(pda.hand_free() && !pda.putting_away());
}

/// 4.3's example.
#[test]
fn slot_keys_switch_the_item_in_the_hands() {
    let (_, mut inv) = inventory(&["wpn_binoc", "bolt"]);
    assert_eq!(state(&inv), (Some(4), Some(4)));
    assert_eq!(inv.in_hands(), Some(1));
    // wpn_5: "no slot" pending, the binoculars put away (free at once).
    inv.slot_key(5);
    assert_eq!(state(&inv), (Some(4), None));
    assert_eq!(weapon_state(&inv, 1), hand::HIDDEN);
    inv.update();
    assert_eq!(state(&inv), (None, None));
    // wpn_5 again: taken out at the update.
    inv.slot_key(5);
    assert_eq!(inv.slot_state.request_kind, RequestKind::SlotKey);
    inv.update();
    assert_eq!(state(&inv), (Some(4), Some(4)));
    assert_eq!(weapon_state(&inv, 1), hand::IDLE);
    // wpn_6: the bolt.
    inv.slot_key(6);
    inv.update();
    assert_eq!((inv.active_slot, inv.in_hands()), (Some(5), Some(2)));
    // wpn_6 again: the bolt stays in the hands until its hiding ends.
    inv.slot_key(6);
    assert_eq!(state(&inv), (Some(5), None));
    inv.update();
    assert_eq!(inv.in_hands(), Some(2), "busy: its hiding has not ended");
    inv.update();
    assert_eq!(state(&inv), (None, None));
    // wpn_1 with no knife: nothing; with an active slot, an empty slot's
    // key does nothing.
    inv.slot_key(1);
    assert_eq!(state(&inv), (None, None));
    inv.slot_key(5);
    inv.update();
    inv.slot_key(2);
    assert_eq!(state(&inv), (Some(4), Some(4)));
    // An empty active slot's key: nothing.
    inv.slots[4] = None;
    inv.slot_key(5);
    assert_eq!(state(&inv), (Some(4), Some(4)));
}

#[test]
fn the_grenade_key_takes_a_backpack_grenade_with_no_active_slot() {
    let system = system();
    let (_, mut inv) = inventory(&["wpn_binoc"]);
    inv.take(item(&system, "grenade_f1", 2));
    inv.take(item(&system, "grenade_rgd5", 3));
    assert_eq!(inv.slots[3], Some(2), "the first grenade into slot 3");
    inv.move_to_backpack(2);
    assert_eq!(inv.item(2).unwrap().place, Place::Backpack);
    // With an active slot, an empty slot 3 is refused.
    inv.slot_key(4);
    assert_eq!(state(&inv), (Some(4), Some(4)));
    inv.slot_key(5);
    inv.update();
    // No active slot: the first backpack grenade is put into slot 3,
    // which requests it.
    inv.slot_key(4);
    assert_eq!(inv.slots[3], Some(2));
    assert_eq!(state(&inv), (None, Some(3)));
    inv.update();
    assert_eq!(inv.in_hands(), Some(2));
}

#[test]
fn requests_follow_the_activation_steps() {
    let (_, mut inv) = inventory(&["wpn_pm", "wpn_ak74", "device_pda"]);
    assert_eq!(state(&inv), (Some(1), Some(1)));
    // Slots that can never be active, and outside the slots.
    assert!(!inv.request(Some(7), RequestKind::Other));
    assert!(!inv.request(Some(11), RequestKind::Other));
    // A blocked slot.
    inv.slot_state.blocks[2] = 1;
    assert!(!inv.request(Some(2), RequestKind::Other));
    inv.slot_state.blocks[2] = 0;
    // Step 4: the active slot again: taken out again, nothing else.
    inv.item_mut(1).unwrap().weapon.as_mut().unwrap().state = hand::HIDDEN;
    assert!(!inv.request(Some(1), RequestKind::Other));
    assert_eq!(weapon_state(&inv, 1), hand::IDLE);
    // Two requests before the update: the last wins.
    assert!(inv.request(Some(2), RequestKind::Other));
    assert!(inv.request(None, RequestKind::Other));
    inv.update();
    assert_eq!(state(&inv), (None, None));
    // With no active slot, "no slot" (unestablished) is refused.
    assert!(!inv.request(None, RequestKind::Other));
}

#[test]
fn cycling_skips_empty_slots_and_the_bolt_without_wrapping() {
    let (_, mut inv) = inventory(&["wpn_knife", "wpn_ak74", "wpn_binoc", "bolt"]);
    assert_eq!(inv.active_slot, Some(0));
    assert_eq!(inv.cycle_slot(false), None, "no wrap");
    assert_eq!(inv.cycle_slot(true), Some(2));
    inv.cycle(true);
    inv.update();
    assert_eq!(inv.active_slot, Some(2));
    // Two presses before the switch select the same slot.
    inv.cycle(true);
    assert_eq!(inv.cycle_slot(true), Some(4));
    inv.cycle(true);
    inv.update();
    assert_eq!(inv.active_slot, Some(4));
    assert_eq!(
        inv.cycle_slot(true),
        None,
        "slot 10 empty, the bolt outside the cycle"
    );
    assert_eq!(inv.cycle_slot(false), Some(2));
    // The bolt in the hands: nothing.
    inv.slot_key(6);
    inv.update();
    assert_eq!(inv.active_slot, Some(5));
    assert_eq!((inv.cycle_slot(true), inv.cycle_slot(false)), (None, None));
    // Nothing in the hands and no restore slot: from the knife's slot.
    inv.slot_key(6);
    inv.update();
    inv.update();
    assert_eq!(inv.active_slot, None);
    assert_eq!(
        (inv.cycle_slot(true), inv.cycle_slot(false)),
        (Some(2), None)
    );
    // With a restore slot, from it.
    inv.slot_state.restore = Some(4);
    assert_eq!(inv.cycle_slot(false), Some(2));
}

#[test]
fn blocking_puts_the_item_away_and_unblocking_takes_it_out() {
    let (_, mut inv) = inventory(&["wpn_pm", "wpn_ak74"]);
    // The inventory screen opens: all slots blocked.
    inv.block_slots(ALL_SLOTS, true);
    assert_eq!(state(&inv), (Some(1), None));
    assert_eq!(inv.slot_state.restore, Some(1));
    inv.update();
    assert_eq!(state(&inv), (None, None));
    // Requests for blocked slots are refused; counts nest.
    assert!(!inv.request(Some(2), RequestKind::Other));
    inv.block_slots(RIFLE_SLOT_MASK, true);
    inv.block_slots(ALL_SLOTS, false);
    assert_eq!(inv.slot_state.blocks[2], 1);
    // Closing: the restore slot is requested and forgotten.
    assert_eq!(state(&inv), (None, Some(1)));
    assert_eq!(inv.slot_state.restore, None);
    inv.update();
    assert_eq!(inv.in_hands(), Some(1));
    inv.block_slots(RIFLE_SLOT_MASK, false);
    // The rifle in the hands while climbing: put away, then taken out.
    inv.slot_key(3);
    inv.update();
    inv.block_slots(RIFLE_SLOT_MASK, true);
    inv.update();
    assert_eq!((inv.active_slot, inv.slot_state.restore), (None, Some(2)));
    // A slot that does not change availability changes nothing.
    inv.block_slots(1 << 7, true);
    assert_eq!(inv.slot_state.restore, Some(2));
    inv.block_slots(RIFLE_SLOT_MASK, false);
    inv.update();
    assert_eq!(inv.active_slot, Some(2));
    // The pistol in the hands: blocking the rifle's slot leaves it.
    inv.slot_key(2);
    inv.update();
    inv.block_slots(RIFLE_SLOT_MASK, true);
    assert_eq!(state(&inv), (Some(1), Some(1)));
    inv.block_slots(RIFLE_SLOT_MASK, false);
    // The restore slot emptied meanwhile: nothing comes back.
    inv.block_slots(ALL_SLOTS, true);
    inv.update();
    inv.move_to_backpack(1);
    inv.block_slots(ALL_SLOTS, false);
    inv.update();
    assert_eq!(state(&inv), (None, None));
    assert_eq!(inv.slot_state.restore, Some(1));
}

#[test]
fn the_item_in_the_hands_leaving_its_slot_is_put_away() {
    let system = system();
    let (_, mut inv) = inventory(&["wpn_pm", "wpn_ak74"]);
    // The pending slot's item leaves: at the update the empty slot is
    // active and nothing is taken out.
    inv.slot_key(3);
    inv.move_to_backpack(2);
    assert_eq!(state(&inv), (Some(1), Some(2)));
    inv.update();
    assert_eq!((inv.active_slot, inv.in_hands()), (Some(2), None));
    // An item put into the empty active slot is requested at once.
    inv.move_to_slot(2);
    inv.update();
    assert_eq!(inv.in_hands(), Some(2));
    // Dropped from the hands.
    assert!(inv.remove(2).is_some());
    inv.update();
    assert_eq!(state(&inv), (None, None));
    // A take with neither an active nor a pending slot is requested.
    inv.take(item(&system, "wpn_ak74", 3));
    inv.update();
    assert_eq!(inv.in_hands(), Some(3));
    inv.go_offline();
    assert_eq!(state(&inv), (None, None));
}

#[test]
fn the_grenade_type_switch() {
    let (_, mut inv) = inventory(&["grenade_f1", "grenade_f1", "grenade_rgd5"]);
    assert_eq!(inv.in_hands(), Some(1));
    assert!(inv.switch_grenade_type());
    assert_eq!(inv.item(1).unwrap().place, Place::Backpack);
    assert_eq!((inv.slots[3], inv.active_slot), (Some(3), None));
    assert_eq!(inv.pending_slot(), Some(3));
    inv.update();
    assert_eq!(inv.in_hands(), Some(3));
    assert_eq!(inv.item(3).unwrap().hand.state, HandState::Idle);
    // Back to the first F1 of the backpack.
    assert!(inv.switch_grenade_type());
    inv.update();
    assert_eq!(inv.in_hands(), Some(1));
    // Without another section, or no grenade in the hands: nothing.
    let (_, mut one) = inventory(&["grenade_f1", "grenade_f1"]);
    assert!(!one.switch_grenade_type());
    let (_, mut none) = inventory(&["wpn_pm", "grenade_f1"]);
    assert!(!none.switch_grenade_type());
}

#[test]
fn a_load_restores_the_saved_slot() {
    let system = system();
    let mut inv = Inventory::new(InventoryConfig::read(&system).unwrap());
    inv.set_frame(7);
    inv.restore_saved_slot(2);
    // In the marked frame the pistol's take cannot activate its slot.
    inv.take(item(&system, "wpn_pm", 1));
    assert_eq!(state(&inv), (None, None));
    // The saved slot holding an item: accepted, which ends the mark.
    inv.take_stored(item(&system, "wpn_ak74", 2), 1);
    assert_eq!(state(&inv), (None, Some(2)));
    assert_eq!(inv.slot_state.recorded, None);
    inv.update();
    assert_eq!(inv.in_hands(), Some(2));
    // In a later frame the restriction is gone.
    inv.restore_saved_slot(4);
    inv.set_frame(8);
    inv.slot_key(2);
    assert_eq!(inv.pending_slot(), Some(1));
    // 0xFF: none active or pending.
    inv.restore_saved_slot(0xFF);
    assert_eq!(state(&inv), (None, None));
}

#[test]
fn quick_use_takes_the_first_usable_item_of_its_class() {
    let (_, mut inv) = inventory(&["bandage", "medkit_fixed", "medkit_army", "medkit"]);
    assert_eq!(
        inv.quick_use_item(MEDKIT_CLASS),
        Some(3),
        "first taken, can_take"
    );
    assert_eq!(inv.quick_use_item(BANDAGE_CLASS), Some(1));
    inv.item_mut(3).unwrap().portions = Some(0);
    assert_eq!(inv.quick_use_item(MEDKIT_CLASS), Some(4));
    inv.remove(4);
    assert_eq!(inv.quick_use_item(MEDKIT_CLASS), None);
}
