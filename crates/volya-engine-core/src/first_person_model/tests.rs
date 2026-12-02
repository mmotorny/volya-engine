// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! docs/behavior/hud-first-person-model.md on synthetic sections and
//! cameras.

use super::*;
use volya_engine_formats::ltx;

fn near(a: f32, b: f32, what: &str) {
    assert!((a - b).abs() < 5e-5, "{what}: {a} != {b}");
}

fn near3(a: Vec3, b: Vec3, what: &str) {
    for i in 0..3 {
        near(a[i], b[i], what);
    }
}

/// Looking along +z from `position`, +x right, +y up.
fn camera(position: Vec3) -> CameraFrame {
    CameraFrame {
        right: [1.0, 0.0, 0.0],
        up: [0.0, 1.0, 0.0],
        direction: [0.0, 0.0, 1.0],
        position,
    }
}

#[test]
fn the_offset_matrix_of_4_3() {
    // 4.3: `wpn_binoc_hud`, position 0.18, 0, 0, orientation 10, 0, −2.
    let o = offset_matrix([0.18, 0.0, 0.0], [10.0, 0.0, -2.0]);
    near3(
        [o[0][0], o[0][1], o[0][2]],
        [0.9842, 0.0349, 0.1735],
        "row 0",
    );
    near3(
        [o[1][0], o[1][1], o[1][2]],
        [-0.0344, 0.9994, -0.0061],
        "row 1",
    );
    near3([o[2][0], o[2][1], o[2][2]], [-0.1736, 0.0, 0.9848], "row 2");
    assert_eq!(o[3], [0.18, 0.0, 0.0, 1.0]);
    assert_eq!([o[0][3], o[1][3], o[2][3]], [0.0; 3]);
}

#[test]
fn the_offset_rotation_is_rz_rx_ry_of_the_negated_angles() {
    // 1.2: Rz(−c) · Rx(−b) · Ry(−a) with WZ 6's Rx, Ry.
    let [a, b, c] = [20.0f32, -35.0, 50.0].map(|d| d * RADIANS);
    let rz = |t: f32| -> Mat4 {
        let (s, c) = t.sin_cos();
        [
            [c, s, 0.0, 0.0],
            [-s, c, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ]
    };
    let rx = |t: f32| -> Mat4 {
        let (s, c) = t.sin_cos();
        [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, c, s, 0.0],
            [0.0, -s, c, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ]
    };
    let ry = |t: f32| -> Mat4 {
        let (s, c) = t.sin_cos();
        [
            [c, 0.0, -s, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [s, 0.0, c, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ]
    };
    let want = multiply(&multiply(&rz(-c), &rx(-b)), &ry(-a));
    let o = offset_matrix([0.0; 3], [20.0, -35.0, 50.0]);
    for r in 0..3 {
        near3(
            [o[r][0], o[r][1], o[r][2]],
            [want[r][0], want[r][1], want[r][2]],
            "rotation",
        );
    }
}

fn system(hud: &str) -> Config {
    ltx::parse(format!("[wpn_x]\nhud = wpn_x_hud\n[wpn_x_hud]\n{hud}").as_bytes()).unwrap()
}

#[test]
fn a_record_reads_its_hud_section() {
    let s = system("visual = w\\hud\nposition = 0, 0, 0.1\norientation = 0, 0, 0\n");
    assert_eq!(hud_section(&s, "wpn_x"), Some("wpn_x_hud"));
    assert_eq!(hud_section(&s, "wpn_x_hud"), None);
    let r = HudRecord::read(&s, "wpn_x_hud").unwrap();
    assert_eq!(r.visual, "w\\hud");
    assert_eq!(r.offset[3], [0.0, 0.0, 0.1, 1.0]);
    assert!(r.allow_inertion, "true when absent");
    let s = system("visual = w\nposition = 0,0,0\norientation = 0,0,0\nallow_inertion = false\n");
    assert!(!HudRecord::read(&s, "wpn_x_hud").unwrap().allow_inertion);
    // Each of the three keys is required (a reading error).
    for missing in [
        "position = 0,0,0\norientation = 0,0,0\n",
        "visual = w\norientation = 0,0,0\n",
        "visual = w\nposition = 0,0,0\n",
    ] {
        assert!(HudRecord::read(&system(missing), "wpn_x_hud").is_err());
    }
    assert!(HudRecord::read(&s, "nothing").is_err());
}

#[test]
fn the_pitch_of_a_direction() {
    let up30 = [0.0, 0.5, 0.866_025_4];
    near(pitch(up30), std::f32::consts::FRAC_PI_6, "30° up");
    near(
        pitch([0.0, -0.5, 0.866_025_4]),
        -std::f32::consts::FRAC_PI_6,
        "30° down",
    );
    near(
        pitch([0.0, 1.0, 0.0]),
        std::f32::consts::FRAC_PI_2,
        "straight up",
    );
    near(
        pitch([0.0, -1.0, 0.0]),
        -std::f32::consts::FRAC_PI_2,
        "straight down",
    );
    assert_eq!(pitch([0.0; 3]), 0.0);
}

#[test]
fn the_inertia_step_lags_behind_by_eleven_twelfths_a_frame() {
    // 4.3: from the start of the program, along +z at 60 frames per
    // second: 0.05 back, then 0.045833, 0.042014.
    let mut inertia = Inertia::default();
    let mut back = Vec::new();
    for _ in 0..3 {
        let mut c = camera([0.0; 3]);
        inertia.step(&mut c, 1.0 / 60.0);
        back.push(-c.position[2]);
        assert_eq!(c.direction, [0.0, 0.0, 1.0], "rows kept");
    }
    near(back[0], 0.05, "first");
    near(back[1], 0.045_833, "second");
    near(back[2], 0.042_014, "third");
}

#[test]
fn looking_up_moves_the_model_down_left_and_back() {
    // 4.3: 30° up, p = 0.5236: −0.00890 r0 − 0.00628 r1 − 0.01047 d. The
    // trailing direction set to the view first, so step 2 adds nothing.
    let d = [0.0, 0.5, 0.866_025_4];
    let mut inertia = Inertia { trailing: d };
    let mut c = CameraFrame {
        right: [1.0, 0.0, 0.0],
        up: [0.0, 0.866_025_4, -0.5],
        direction: d,
        position: [0.0; 3],
    };
    inertia.step(&mut c, 1.0 / 60.0);
    let want = [
        -0.00890,
        -0.00628 * 0.866_025_4 - 0.01047 * 0.5,
        0.00628 * 0.5 - 0.01047 * 0.866_025_4,
    ];
    near3(c.position, want, "pitch offset");
}

#[test]
fn a_trailing_direction_behind_the_view_is_turned_to_its_plane() {
    // Step 1: normalize(L) · d < 10⁻⁵ gives L := d × (L × d).
    let mut inertia = Inertia {
        trailing: [0.0, 0.0, -1.0],
    };
    let mut c = CameraFrame {
        right: [0.0, 0.0, -1.0],
        up: [0.0, 1.0, 0.0],
        direction: [1.0, 0.0, 0.0],
        position: [0.0; 3],
    };
    inertia.step(&mut c, 0.0);
    // L = d × ((0,0,−1) × d) = (0,0,−1) after the projection (d ⊥ L), then
    // with dt_f 0 step 2 leaves it.
    near3(inertia.trailing, [0.0, 0.0, -1.0], "trailing");
    // e = d − L = (1, 0, 1): 0.05 · e against it.
    near3(c.position, [-0.05, 0.0, -0.05], "pushed");
}

/// The translation row of *H*.
fn position(s: &HudState) -> Vec3 {
    let t = s.transform[3];
    assert_eq!(t[3], 1.0);
    [t[0], t[1], t[2]]
}

fn record(allow_inertion: bool) -> Arc<HudRecord> {
    Arc::new(HudRecord {
        section: "h".into(),
        visual: "v".into(),
        offset: offset_matrix([0.18, 0.0, 0.0], [0.0; 3]),
        allow_inertion,
    })
}

#[test]
fn the_state_at_creation() {
    let s = HudState::new();
    assert!(s.hidden && !s.active && !s.first_person && s.draw && s.inertia);
    assert_eq!(s.transform, IDENTITY);
}

#[test]
fn the_marks() {
    let mut s = HudState::new();
    // Played while not active: the hidden mark cleared, nothing started.
    s.play("idle", true);
    assert!(!s.hidden && s.started().is_empty());
    s.taken(true);
    assert!(s.active && !s.first_person);
    s.first_person = true;
    s.hidden = true;
    s.play("draw", false);
    assert!(!s.hidden);
    assert_eq!(
        s.take_started(),
        vec![Played {
            motion: "draw".into(),
            mixing: false
        }]
    );
    assert!(s.started().is_empty());
    // Taken by a holder that is not the player in view: not active.
    s.first_person = true;
    s.taken(false);
    assert!(!s.active && !s.first_person);
    s.taken(true);
    s.first_person = true;
    s.left_holder(false);
    assert!(!s.active && !s.first_person && !s.hidden, "a throwable");
    s.taken(true);
    s.left_holder(true);
    assert!(s.hidden, "a weapon");
    s.taken(true);
    s.first_person = true;
    s.offline();
    assert!(!s.active && !s.first_person);
}

#[test]
fn the_placement_update() {
    let mut s = HudState::new();
    s.record = Some(record(false));
    let mut inertia = Inertia::default();
    // Without the first-person flag nothing changes.
    s.place(
        false,
        Some(camera([1.0, 2.0, 3.0])),
        &mut inertia,
        0.1,
        |_| {},
    );
    assert_eq!(s.transform, IDENTITY);
    // H = O · C: the offset then the camera frame.
    s.first_person = true;
    s.place(
        false,
        Some(camera([1.0, 2.0, 3.0])),
        &mut inertia,
        0.1,
        |_| {},
    );
    near3(position(&s), [1.18, 2.0, 3.0], "H");
    assert_eq!(inertia, Inertia::default(), "not allowed: no inertia step");
    // The aim step changes C before H.
    s.place(false, Some(camera([0.0; 3])), &mut inertia, 0.1, |c| {
        c.position[1] = -1.0;
    });
    near3(position(&s), [0.18, -1.0, 0.0], "H");
    // In its hidden state the flag is cleared and H still placed.
    s.place(
        true,
        Some(camera([5.0, 0.0, 0.0])),
        &mut inertia,
        0.1,
        |_| {},
    );
    assert!(!s.first_person);
    near3(position(&s), [5.18, 0.0, 0.0], "H");
    // Not the player's: the flag handled, H kept.
    s.first_person = true;
    s.place(true, None, &mut inertia, 0.1, |_| {});
    assert!(!s.first_person);
    near3(position(&s), [5.18, 0.0, 0.0], "H");
}

#[test]
fn the_inertia_step_needs_the_key_and_the_switch() {
    let mut s = HudState::new();
    s.record = Some(record(true));
    s.first_person = true;
    let mut inertia = Inertia::default();
    s.inertia = false;
    s.place(
        false,
        Some(camera([0.0; 3])),
        &mut inertia,
        1.0 / 60.0,
        |_| {},
    );
    assert_eq!(inertia, Inertia::default(), "switched off");
    s.inertia = true;
    s.place(
        false,
        Some(camera([0.0; 3])),
        &mut inertia,
        1.0 / 60.0,
        |_| {},
    );
    near(s.transform[3][2], -0.05, "0.05 back");
    near(inertia.trailing[2], 1.0 / 12.0, "trailing");
}

#[test]
fn shown_only_with_the_flag_unhidden_out_of_the_hidden_state_and_drawn() {
    let mut s = HudState::new();
    s.record = Some(record(true));
    s.first_person = true;
    assert!(!s.shown(false), "hidden mark");
    s.hidden = false;
    assert!(s.shown(false));
    assert!(!s.shown(true), "in its hidden state");
    s.draw = false;
    assert!(!s.shown(false), "draw flag");
    s.draw = true;
    s.first_person = false;
    assert!(!s.shown(false), "first-person flag");
    s.first_person = true;
    s.record = None;
    assert!(!s.shown(false), "no record");
}

/// An inventory holding a PM (id 1, slot 1) and the bolt (id 2, slot 5),
/// each with a record whose offset is 0.18 along x and no inertia.
fn inventory() -> Inventory {
    use crate::character::inventory::{InventoryConfig, InventoryItem, ItemConfig};
    let text = "[wpn_pm]\nclass = WP_PM\nslot = 1\ninv_weight = 1\nvisual = v\n\
                ammo_mag_size = 0\nscope_status = 0\nsilencer_status = 0\n\
                grenade_launcher_status = 0\n\
                [bolt]\nclass = II_BOLT\nslot = 5\ninv_weight = 0\nvisual = b\n\
                [inventory]\nmax_weight = 50\nmax_belt = 5\n";
    let system = ltx::parse(text.as_bytes()).unwrap();
    let mut inv = Inventory::new(InventoryConfig::read(&system).unwrap());
    for (id, section) in [(1, "wpn_pm"), (2, "bolt")] {
        let config = ItemConfig::read(&system, section).unwrap();
        let mut item = InventoryItem::create(config, id, None, 0, "");
        item.hud_mut().unwrap().record = Some(record(false));
        inv.take(item);
    }
    inv
}

fn hud(inv: &Inventory, id: u16) -> &HudState {
    inv.item(id).unwrap().hud().unwrap()
}

#[test]
fn the_players_items_are_active_and_placed_in_their_update_order() {
    let mut inv = inventory();
    assert!(
        hud(&inv, 1).active && hud(&inv, 2).active,
        "taken by the player"
    );
    // The PM put into slot 1 requested it; the update takes it out.
    inv.update();
    assert_eq!(inv.in_hands(), Some(1));
    assert!(!hud(&inv, 1).hidden, "take out clears the hidden mark");
    inv.set_first_person(true);
    assert!(hud(&inv, 1).first_person && !hud(&inv, 2).first_person);
    let mut inertia = Inertia::default();
    inv.place_first_person_models(camera([1.0, 0.0, 0.0]), false, &mut inertia, 0.0);
    near3(position(hud(&inv, 1)), [1.18, 0.0, 0.0], "H of the PM");
    assert_eq!(hud(&inv, 2).transform, IDENTITY, "the bolt has no flag");
    // A weapon taken out is idle, not in its hidden state: the flag stays.
    assert!(hud(&inv, 1).first_person);
    // Leaving the holder: no longer active.
    let pm = inv.remove(1).unwrap();
    let h = pm.hud().unwrap();
    assert!(!h.active && !h.first_person && h.hidden);
    let bolt = inv.remove(2).unwrap();
    assert!(!bolt.hud().unwrap().active);
}

#[test]
fn an_item_in_its_hidden_state_loses_its_flag_at_its_placement() {
    let mut inv = inventory();
    // The PM's hand state from its record is idle (0); the bolt starts
    // hidden (throwing-hands.md 2).
    inv.items[0].hud_mut().unwrap().first_person = true;
    inv.items[1].hud_mut().unwrap().first_person = true;
    assert!(inv.items[1].in_hidden_state() && !inv.items[0].in_hidden_state());
    let mut inertia = Inertia::default();
    inv.place_first_person_models(camera([0.0; 3]), false, &mut inertia, 0.0);
    assert!(hud(&inv, 1).first_person && !hud(&inv, 2).first_person);
    near3(position(hud(&inv, 2)), [0.18, 0.0, 0.0], "still placed");
}
