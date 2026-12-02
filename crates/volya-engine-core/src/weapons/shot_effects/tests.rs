// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! docs/behavior/shot-effects.md on synthetic sections and effects.

use std::sync::Arc;

use volya_engine_formats::ltx;
use volya_engine_formats::particles::{Group, Library, Member, effect_flags};

use super::*;
use crate::particles::IDENTITY;
use crate::particles::fixture::{effect, muhi};
use crate::particles::placed::LOOPED_AUTO_REMOVE;

fn close(a: f32, b: f32, tolerance: f32) -> bool {
    (a - b).abs() <= tolerance
}

fn close3(a: Vec3, b: Vec3) -> bool {
    (0..3).all(|i| close(a[i], b[i], 1e-6))
}

#[test]
fn the_basis_follows_the_test_vectors() {
    // 3.3 [X1c].
    assert_eq!(basis([0.0, 0.0, 1.0]), IDENTITY);
    let up = basis([0.0, 1.0, 0.0]);
    assert!(close3([up[0][0], up[0][1], up[0][2]], [-1.0, 0.0, 0.0]));
    assert!(close3([up[1][0], up[1][1], up[1][2]], [0.0, 0.0, 1.0]));
    let b = basis([0.6, 0.0, 0.8]);
    assert!(close3([b[0][0], b[0][1], b[0][2]], [0.8, 0.0, -0.6]));
    assert!(close3([b[1][0], b[1][1], b[1][2]], [0.0, 1.0, 0.0]));
    assert!(close3([b[2][0], b[2][1], b[2][2]], [0.6, 0.0, 0.8]));
    // A direction not of unit length is normalised first.
    assert_eq!(basis([0.0, 0.0, 3.0]), IDENTITY);
}

#[test]
fn the_holder_transform_is_not_normalised() {
    // 3.4 [X1c].
    let m = holder_transform([0.0, -0.6, 0.8], [1.0, 2.0, 3.0]);
    assert!(close3([m[0][0], m[0][1], m[0][2]], [0.8, 0.0, 0.0]));
    assert!(close3([m[1][0], m[1][1], m[1][2]], [0.0, 0.64, 0.48]));
    assert_eq!(m[2], [0.0, -0.6, 0.8, 0.0]);
    assert_eq!(m[3], [1.0, 2.0, 3.0, 1.0]);
}

/// `wpn_ak74`'s light keys (9).
fn ak74_light() -> LightKeys {
    LightKeys {
        colour: [0.6, 0.5, 0.3],
        range: 5.0,
        var_colour: 0.05,
        var_range: 0.5,
        time: 0.2,
    }
}

#[test]
fn the_light_varies_its_colour_and_range_by_the_draws() {
    // 6.1 [X1].
    let k = ak74_light();
    assert!(close(varied(0.6, k.var_colour, 0), 0.55, 1e-6));
    assert!(close(varied(0.6, k.var_colour, 16384), 0.600_002, 1e-6));
    assert!(close(varied(0.6, k.var_colour, 32767), 0.65, 1e-6));
    assert!(close(varied(5.0, k.var_range, 0), 4.5, 1e-6));
    assert!(close(varied(5.0, k.var_range, 32767), 5.5, 1e-6));
}

const WEAPON: &str = "\
[w_hud]
fire_bone = wpn_body
fire_point = 0.09, 0.02, -0.06
fire_point2 = 0.30, 0, 0.05
shell_point = -0.065, 0, -0.045

[w]
hud = w_hud
light_color = 0.6, 0.5, 0.3
light_range = 5
light_var_color = 0.05
light_var_range = 0.5
light_time = 0.2
shell_particles = t\\shells
shell_point = 0, 0.216, 0.174
flame_particles = t\\flame
smoke_particles = t\\smoke
fire_point = 0, 0.216, 0.638
fire_point2 = 0, 0.216, 0.730
";

fn keys(extra: &str, kind: WeaponKind) -> EffectKeys {
    let system = ltx::parse(format!("{WEAPON}{extra}").as_bytes()).unwrap();
    EffectKeys::read(&system, "w", kind).unwrap()
}

#[test]
fn the_keys_follow_the_weapon_and_hud_sections() {
    // 2.1, 2.2, 2.4 with the example of section 9.
    let k = keys("", WeaponKind::Magazine);
    assert_eq!(k.light, Some(ak74_light()));
    assert_eq!(k.silencer_light, None);
    assert_eq!(k.shell.as_deref(), Some("t\\shells"));
    assert_eq!(k.flame.as_deref(), Some("t\\flame"));
    assert_eq!(k.smoke.as_deref(), Some("t\\smoke"));
    assert_eq!((k.shot.clone(), k.second_flame.clone()), (None, None));
    assert_eq!(k.fire_point, [0.0, 0.216, 0.638]);
    assert_eq!(k.fire_point2, [0.0, 0.216, 0.730]);
    assert_eq!(k.shell_point, [0.0, 0.216, 0.174]);
    assert_eq!(k.hud.fire_bone, "wpn_body");
    assert_eq!(k.hud.fire_point, [0.09, 0.02, -0.06]);
    assert_eq!(k.hud.fire_point2, [0.30, 0.0, 0.05]);
    assert_eq!(k.hud.shell_point, [-0.065, 0.0, -0.045]);
}

#[test]
fn absent_and_disabled_keys_take_their_defaults() {
    let text = "\
[h]
fire_bone = b
fire_point = 1, 2
shell_point = 9, 9, 9

[w]
hud = h
light_disabled = true
shell_point = 1
flame_particles =
fire_point = 0, 1, 2
";
    let system = ltx::parse(text.as_bytes()).unwrap();
    let k = EffectKeys::read(&system, "w", WeaponKind::Knife).unwrap();
    // 2.1: disabled, no light keys read; fire_point2 is fire_point.
    assert_eq!(k.light, None);
    assert_eq!(k.fire_point2, [0.0, 1.0, 2.0]);
    // A three-number key's missing numbers are 0 (2.1).
    assert_eq!(k.shell_point, [1.0, 0.0, 0.0]);
    assert_eq!(k.hud.fire_point, [1.0, 2.0, 0.0]);
    assert_eq!(k.hud.fire_point2, [1.0, 2.0, 0.0]);
    // 2.4: no shell_particles, so the hud shell point is not read.
    assert_eq!(k.hud.shell_point, [0.0; 3]);
    // Present but empty (section 9's six sections): no flame shows (5.2).
    assert_eq!(k.flame.as_deref(), Some(""));
    assert_eq!(k.smoke, None);
}

#[test]
fn a_missing_required_key_is_an_error() {
    let system = ltx::parse(
        b"[h]\nfire_bone = b\nfire_point = 0\n[w]\nhud = h\nlight_disabled = 1\nshell_point = 0\n",
    )
    .unwrap();
    // `fire_point` is required (2.1).
    assert!(EffectKeys::read(&system, "w", WeaponKind::Magazine).is_err());
}

#[test]
fn the_silencer_and_launcher_keys_are_read_by_kind() {
    let silencer = "\
silencer_status = 2
silencer_smoke_particles = t\\smoke2
silencer_light_color = 0.58
silencer_light_range = 0.01
silencer_light_var_color = 0.05
silencer_light_var_range = 0.5
silencer_light_time = 0.2
grenade_flame_particles = t\\grenade
";
    let k = keys(silencer, WeaponKind::LauncherCapableRifle);
    // 2.1, 2.3; `wpn_lr300`'s single number reads as 0.58, 0, 0 (9).
    assert_eq!(k.silencer_smoke.as_deref(), Some("t\\smoke2"));
    assert_eq!(k.silencer_flame, None);
    let l = k.silencer_light.as_ref().unwrap();
    assert_eq!((l.colour, l.range), ([0.58, 0.0, 0.0], 0.01));
    assert_eq!(k.second_flame.as_deref(), Some("t\\grenade"));
    // The current names (2.3).
    assert_eq!((k.flame(true), k.smoke(true)), (None, Some("t\\smoke2")));
    assert_eq!(k.light(true).unwrap().range, 0.01);
    // The knife reads no silencer keys; no launcher, no grenade flame.
    let k = keys(silencer, WeaponKind::Knife);
    assert_eq!((k.silencer_smoke, k.silencer_light), (None, None));
    assert_eq!(k.second_flame, None);
}

/// A time-limited effect of `seconds` that makes particles.
fn timed(name: &str, seconds: f32) -> volya_engine_formats::particles::Effect {
    let mut e = effect(
        name,
        7,
        muhi().flags | effect_flags::TIME_LIMIT,
        seconds,
        muhi().actions,
    );
    e.sprite = None;
    e
}

/// The effects of [`WEAPON`]: a 0.2 s flame, a 1 s smoke as a group, a
/// 1 s shell, and a looped flame.
fn library() -> Arc<Library> {
    let member = |effect: &str| Member {
        effect: effect.into(),
        per_particle_child: String::new(),
        birth_child: String::new(),
        death_child: String::new(),
        start_time: 0.0,
        stop_time: 0.0,
        flags: 0,
    };
    let smoke = Group {
        id: 0,
        name: "t\\smoke".into(),
        flags: 0,
        members: vec![member("t\\puff")],
        time_limit: 1.0,
    };
    let looped = effect("t\\looped", 7, muhi().flags, 0.0, muhi().actions);
    Arc::new(Library::new(
        vec![
            timed("t\\flame", 0.2),
            timed("t\\puff", 1.0),
            timed("t\\shells", 1.0),
            looped,
        ],
        vec![smoke],
    ))
}

struct World {
    effects: PlacedEffects,
    lights: Lights,
    frame: u64,
    mount: Mount,
    camera: Vec3,
    draws: u32,
}

impl World {
    fn new() -> Self {
        let mut effects = PlacedEffects::new(library(), &[], 0).unwrap();
        effects.set_perf_counter(|| 0.0);
        // The player's view along +z at the origin: the first-person
        // model at the camera, its fire bone at the identity.
        Self {
            effects,
            lights: Lights::default(),
            frame: 1,
            mount: Mount {
                hud: Some((IDENTITY, IDENTITY)),
                transform: None,
                held: true,
            },
            camera: [0.0; 3],
            draws: 0,
        }
    }

    fn run(&mut self, s: &mut ShotEffects, keys: &EffectKeys) -> Result<(), String> {
        let draws = &mut self.draws;
        let mut draw = || {
            *draws += 1;
            16384
        };
        let mut scene = Scene {
            effects: &mut self.effects,
            lights: &mut self.lights,
            frame: self.frame,
            mount: self.mount,
            camera: self.camera,
            dt: f32::from_bits(0x3C88_8889),
            velocity: [0.0; 3],
            draw: &mut draw,
        };
        let r = s.run(keys, &mut scene);
        s.draw_step(keys, &mut scene);
        r
    }

    /// The next frame, `ms` later: the objects' scheduler pass.
    fn next_frame(&mut self, ms: u64) {
        self.frame += 1;
        self.effects.frame(ms, self.camera);
    }

    fn names(&self) -> Vec<&str> {
        self.effects.effects().map(|p| p.name.as_str()).collect()
    }
}

fn first_person() -> ShotEffects {
    ShotEffects {
        first_person: true,
        ..ShotEffects::default()
    }
}

const FORWARD: Vec3 = [0.0, 0.0, 1.0];

fn shoot(s: &mut ShotEffects, pistol: bool) {
    s.push(Step::ClientUpdate);
    s.push(Step::Shot {
        pistol,
        direction: FORWARD,
    });
    s.push(Step::Trace { origin: [0.0; 3] });
}

#[test]
fn a_shot_makes_shells_a_flame_and_smoke_in_first_person() {
    // 5.1, 10.
    let k = keys("", WeaponKind::Magazine);
    let mut w = World::new();
    let mut s = first_person();
    shoot(&mut s, false);
    w.run(&mut s, &k).unwrap();
    assert_eq!(w.names(), ["t\\shells", "t\\flame", "t\\smoke"]);
    let flame = s.flame().unwrap();
    let f = w.effects.get(flame).unwrap();
    // The flame: life 200 ms, held, not auto-remove, at the hud fire
    // point, by the basis of the hud direction.
    assert_eq!(f.life.map(|l| (l.ms, l.auto_remove)), Some((200, false)));
    assert_eq!(f.transform()[3], [0.09, 0.02, -0.06, 1.0]);
    assert_eq!(f.transform()[2], [0.0, 0.0, 1.0, 0.0]);
    assert!(f.instance.is_playing());
    // The smoke: auto-remove, 1000 ms (a group's time limit).
    let smoke = w
        .effects
        .indexed()
        .find(|(_, p)| p.name == "t\\smoke")
        .unwrap();
    assert_eq!(
        smoke.1.life.map(|l| (l.ms, l.auto_remove)),
        Some((1000, true))
    );
    // The shells: world mode at the shell point; their transform stays
    // the identity.
    let shells = w.effects.effects().next().unwrap();
    assert_eq!(*shells.transform(), IDENTITY);
    assert!(shells.life.is_some_and(|l| l.auto_remove));
    // The light: started, its colour varied by four draws.
    assert_eq!(w.draws, 4);
    let id = s.light.record.unwrap();
    let r = w.lights.get(id).unwrap();
    assert!(r.active && !r.shadow);
    assert_eq!(r.position, [0.09, 0.02, -0.06]);
    assert!(close(r.colour[0], 0.600_002, 1e-6));
}

#[test]
fn shells_beyond_two_metres_are_not_shown() {
    // 5.4.
    let k = keys("", WeaponKind::Magazine);
    let mut w = World::new();
    w.camera = [0.0, 0.0, 2.01];
    let mut s = first_person();
    shoot(&mut s, false);
    w.run(&mut s, &k).unwrap();
    assert_eq!(w.names(), ["t\\flame", "t\\smoke"]);
}

#[test]
fn the_flame_follows_the_muzzle_and_ends_with_its_life() {
    // 5.2, 4.1.
    let k = keys("", WeaponKind::Magazine);
    let mut w = World::new();
    let mut s = first_person();
    shoot(&mut s, false);
    w.run(&mut s, &k).unwrap();
    let flame = s.flame().unwrap();
    // The model moves: the next client update places the flame again.
    let mut h = IDENTITY;
    h[3] = [1.0, 0.0, 0.0, 1.0];
    w.mount.hud = Some((IDENTITY, h));
    for _ in 0..400 {
        w.next_frame(16);
        s.push(Step::ClientUpdate);
        w.run(&mut s, &k).unwrap();
        if s.flame().is_none() {
            break;
        }
        assert_eq!(w.effects.get(flame).unwrap().transform()[3][0], 1.09);
    }
    // Its group stopped and its 200 ms ran out: stopped and destroyed.
    assert_eq!(s.flame(), None);
    w.next_frame(16);
    assert!(w.effects.get(flame).is_none());
}

#[test]
fn a_later_shot_replaces_a_held_flame() {
    // 5.2: the held one is let go (auto-remove, stopped).
    let k = keys("", WeaponKind::Magazine);
    let mut w = World::new();
    let mut s = first_person();
    shoot(&mut s, false);
    w.run(&mut s, &k).unwrap();
    let first = s.flame().unwrap();
    w.next_frame(16);
    shoot(&mut s, false);
    w.run(&mut s, &k).unwrap();
    assert_ne!(s.flame(), Some(first));
    let old = w.effects.get(first).unwrap();
    assert!(old.life.unwrap().auto_remove);
    assert!(old.instance.is_playing());
}

#[test]
fn auto_remove_effects_end_with_their_life() {
    // 4.1: the scheduler lowers the life by at least 1 and at most 1000
    // ms a run.
    let k = keys("", WeaponKind::Magazine);
    let mut w = World::new();
    let mut s = first_person();
    s.push(Step::Shot {
        pistol: false,
        direction: FORWARD,
    });
    w.run(&mut s, &k).unwrap();
    let smoke = w
        .effects
        .indexed()
        .find(|(_, p)| p.name == "t\\smoke")
        .unwrap()
        .0;
    let mut frames = 0;
    while w.effects.get(smoke).is_some() {
        w.next_frame(100);
        frames += 1;
        assert!(frames < 100);
    }
    // 1000 ms of life: destroyed at the run that leaves it below 1, then
    // deleted at the next frame's start.
    assert!((10..=13).contains(&frames), "{frames}");
}

#[test]
fn a_looped_effect_cannot_be_auto_remove() {
    // 4.1.
    let mut w = World::new();
    assert_eq!(
        w.effects.add_with_life("t\\looped", Origin::Weapon, true),
        Err(LOOPED_AUTO_REMOVE.to_owned())
    );
    let i = (w.effects)
        .add_with_life("t\\looped", Origin::Weapon, false)
        .unwrap();
    let life = w.effects.get(i).unwrap().life.unwrap();
    assert!(life.looped && life.ms == 0);
}

#[test]
fn a_pistol_with_a_looped_flame_fails() {
    // 5.1 [S2].
    let mut k = keys("", WeaponKind::Pistol);
    k.flame = Some("t\\looped".into());
    k.shell = None;
    let mut w = World::new();
    let mut s = first_person();
    shoot(&mut s, true);
    assert_eq!(w.run(&mut s, &k), Err(LOOPED_PISTOL_FLAME.to_owned()));
    // Firing ends stops a looped flame (5.2, WF 3.3).
    let mut s = first_person();
    shoot(&mut s, false);
    w.run(&mut s, &k).unwrap();
    let flame = s.flame().unwrap();
    s.push(Step::FiringEnds);
    w.run(&mut s, &k).unwrap();
    assert_eq!(s.flame(), None);
    assert!(w.effects.get(flame).unwrap().life.unwrap().auto_remove);
}

#[test]
fn an_empty_flame_name_shows_no_flame() {
    // 5.2, 2.3: and the silencer case's flame is none.
    let mut k = keys("", WeaponKind::Magazine);
    k.flame = Some(String::new());
    let mut w = World::new();
    let mut s = first_person();
    shoot(&mut s, false);
    w.run(&mut s, &k).unwrap();
    assert_eq!(s.flame(), None);
    let k = keys(
        "light_disabled = true\nsilencer_status = 2\n",
        WeaponKind::Magazine,
    );
    let mut s = first_person();
    s.silencer = true;
    w.next_frame(16);
    shoot(&mut s, false);
    w.run(&mut s, &k).unwrap();
    assert_eq!(s.flame(), None);
}

#[test]
fn seen_from_outside_the_smoke_takes_the_holder_transform() {
    // 3.2 world, 3.4, 5.3, 10.
    let k = keys("", WeaponKind::Magazine);
    let mut w = World::new();
    let mut x = IDENTITY;
    x[3] = [10.0, 0.0, 0.0, 1.0];
    w.mount = Mount {
        hud: None,
        transform: Some(x),
        held: true,
    };
    w.camera = [10.0, 0.216, 0.0];
    let mut s = ShotEffects::default();
    s.push(Step::Shot {
        pistol: false,
        direction: [0.0, -0.6, 0.8],
    });
    w.run(&mut s, &k).unwrap();
    // The flame by X at the world fire point.
    let flame = w.effects.get(s.flame().unwrap()).unwrap();
    assert_eq!(flame.transform()[3], [10.0, 0.216, 0.638, 1.0]);
    assert_eq!(flame.transform()[0], [1.0, 0.0, 0.0, 0.0]);
    // The smoke by the holder transform (rows not normalised).
    let smoke = w.effects.effects().find(|p| p.name == "t\\smoke").unwrap();
    let t = smoke.transform();
    assert!(close3([t[1][0], t[1][1], t[1][2]], [0.0, 0.64, 0.48]));
    assert_eq!(t[3], [10.0, 0.216, 0.638, 1.0]);
    // The shell at the world shell point.
    assert_eq!(w.names()[0], "t\\shells");
}

#[test]
fn without_known_transforms_nothing_is_placed() {
    let k = keys("", WeaponKind::Magazine);
    let mut w = World::new();
    w.mount.hud = None;
    let mut s = first_person();
    shoot(&mut s, false);
    w.run(&mut s, &k).unwrap();
    assert!(w.names().is_empty());
    // The light starts; it is drawn once the fire point is known.
    assert!(s.light.remaining > 0.0);
}

#[test]
fn the_light_fades_over_its_time() {
    // 6.2 [X1b]: drawn with f = 1, 0.9167, …; the 12th update after the
    // shot leaves t = 1.1e-8, the 13th switches it off.
    let k = keys("", WeaponKind::Magazine);
    let mut w = World::new();
    let mut s = first_person();
    shoot(&mut s, false);
    w.run(&mut s, &k).unwrap();
    let id = s.light.record.unwrap();
    let range = s.light.range;
    assert_eq!(w.lights.get(id).unwrap().range, range);
    for n in 1..=13 {
        w.frame += 1;
        s.push(Step::ClientUpdate);
        w.run(&mut s, &k).unwrap();
        if n == 1 {
            let f = s.light.remaining / 0.2;
            assert!(close(f, 0.9167, 1e-4));
        }
        if n == 12 {
            assert!(s.light.remaining > 0.0 && s.light.remaining < 2e-8);
            assert!(w.lights.get(id).unwrap().active);
        }
    }
    assert!(s.light.remaining <= 0.0);
    assert!(!w.lights.get(id).unwrap().active);
    // The record is kept until the weapon goes offline (8).
    s.offline(&mut w.effects, &mut w.lights);
    assert!(w.lights.get(id).is_none());
    assert_eq!(s.light.record, None);
}

#[test]
fn the_light_starts_once_a_frame() {
    // 6.1 step 2: a second shot in the same frame draws nothing.
    let k = keys("", WeaponKind::Magazine);
    let mut w = World::new();
    let mut s = first_person();
    s.push(Step::Trace { origin: [0.0; 3] });
    s.push(Step::Trace { origin: [0.0; 3] });
    w.run(&mut s, &k).unwrap();
    assert_eq!(w.draws, 4);
}

#[test]
fn a_disabled_light_never_starts() {
    let k = keys("light_disabled = true\n", WeaponKind::Magazine);
    let mut w = World::new();
    let mut s = first_person();
    shoot(&mut s, false);
    w.run(&mut s, &k).unwrap();
    assert_eq!((s.light.record, w.draws), (None, 0));
}

#[test]
fn going_offline_lets_the_flame_go_and_clears_the_flag() {
    // 8.
    let k = keys("", WeaponKind::Magazine);
    let mut w = World::new();
    let mut s = first_person();
    shoot(&mut s, false);
    w.run(&mut s, &k).unwrap();
    let flame = s.flame().unwrap();
    s.offline(&mut w.effects, &mut w.lights);
    assert!(!s.first_person);
    assert_eq!(s.flame(), None);
    assert!(w.effects.get(flame).unwrap().life.unwrap().auto_remove);
}

#[test]
fn the_second_flame_is_held_at_fire_point_2() {
    // 5.5: a launcher's second flame, placed again at each client update;
    // the second trigger's release removes only a looped one.
    let mut k = keys("", WeaponKind::Magazine);
    k.second_flame = Some("t\\flame".into());
    let mut w = World::new();
    let mut s = first_person();
    s.push(Step::SecondFlame);
    w.run(&mut s, &k).unwrap();
    let i = s.second_flame().unwrap();
    let o = w.effects.get(i).unwrap();
    assert_eq!(o.transform()[3], [0.30, 0.0, 0.05, 1.0]);
    assert!(!o.life.unwrap().auto_remove);
    // Started again while held: only placed.
    s.push(Step::SecondFlame);
    s.push(Step::SecondTriggerReleased);
    w.run(&mut s, &k).unwrap();
    assert_eq!(s.second_flame(), Some(i));
    assert_eq!(w.effects.effects().count(), 1);
    // Its life runs out: the placement ends it.
    for _ in 0..30 {
        w.next_frame(16);
        s.push(Step::ClientUpdate);
        w.run(&mut s, &k).unwrap();
    }
    assert_eq!(s.second_flame(), None);
}
