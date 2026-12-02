// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Activated shells against physics-shells.md 2, 3.3, 3.5 and 5.1,
//! physics-joints.md and physics-resting.md, on a synthetic door.

use volya_engine_formats::model::transform;

use super::*;
use crate::physics::shell::tests::{door, materials, record};
use crate::physics::shell::{SKELETON_ACTIVE, physics_object};
use crate::physics::{INITIAL_STEP, LIBRARY_ITERATIONS, World};

fn params() -> Params {
    Params::new(INITIAL_STEP, LIBRARY_ITERATIONS)
}

fn door_shell(flags: u8) -> Shell {
    let mut r = record(3, "frame", None);
    r.skeleton_flags = flags;
    r.transform = transform([10.0, 0.0, 5.0], [0.0, std::f32::consts::FRAC_PI_2, 0.0]);
    physics_object(&door(), &r, &materials()).unwrap().unwrap()
}

fn close(a: Vec3, b: Vec3, e: f32) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() < e)
}

#[test]
fn activation_2_1_places_bodies_at_their_mass_centres() {
    let shell = door_shell(0);
    let mut solver = OdeSolver::new();
    let s = solver.activate_shell(&params(), &shell);
    assert_eq!(s.elements(), 2);
    // The leaf's body: its mass centre (0.4, 0, 0) of its frame, 1 m above
    // the record's position, the record turned a quarter about y.
    let x = &shell.transform;
    let leaf = s.body(&solver, 1).unwrap();
    let want = transform_point(&multiply(&shell.elements[1].frame, x), [0.4, 0.0, 0.0]);
    assert!(
        close(leaf.position, want, 1e-5),
        "{:?} {want:?}",
        leaf.position
    );
    assert!((leaf.mass - 50.0).abs() < 1e-3, "{}", leaf.mass);
    assert_eq!((leaf.linear, leaf.angular), ([0.0; 3], [0.0; 3]));
    // Reading back, the frame is the element's (the bone's origin).
    let frame = s.frame(&solver, 1).unwrap();
    let want = multiply(&shell.elements[1].frame, x);
    for r in 0..4 {
        assert!(close(
            [frame[r][0], frame[r][1], frame[r][2]],
            [want[r][0], want[r][1], want[r][2]],
            1e-5
        ));
    }
    // physics-shells.md 5.1: the shapeless frame is fixed, 10⁸, gravity off.
    let f = s.body(&solver, 0).unwrap();
    assert!(s.fixed(0) && !s.fixed(1));
    assert_eq!((f.mass, f.gravity), (FIXED_MASS, false));
    assert!(leaf.gravity);
    // physics-resting.md 1: skeleton flags 0, switched off.
    assert!(!leaf.enabled && !f.enabled && !s.any_switched_on(&solver));
    // `resting` 5.1, 5.2: the default values, counter N + W (W = 0).
    assert_eq!(s.rest_state(1).unwrap().counter, 64);
}

#[test]
fn hinge_root_2_joins_the_leaf_to_the_static_environment() {
    let shell = door_shell(0);
    let mut solver = OdeSolver::new();
    let s = solver.activate_shell(&params(), &shell);
    let joints: Vec<_> = s.joints().collect();
    assert_eq!(joints.len(), 1);
    let j = joints[0].1;
    // 2.1: the stops as the bone's (−1.5 … 0); 2.3: no motor at creation.
    let p = |n| solver.hinge_param(j, n).unwrap();
    assert_eq!((p(param::LO_STOP), p(param::HI_STOP)), (-1.5, 0.0));
    assert_eq!((p(param::F_MAX), p(param::VEL)), (0.0, 0.0));
    // `bone` 3.3 with factors 1: as stiff as the world.
    let world = params();
    assert!((p(param::STOP_ERP) - world.erp).abs() < 1e-6);
    assert!((p(param::CFM) / world.cfm - 1.0).abs() < 1e-5);
    assert_eq!(solver.hinge_angle(j), Some(0.0));
    // physics-shells.md 3.5: naming a fixed bone requests the exact solver.
    assert!(solver.marked_exact(s.group()));
}

#[test]
fn waking_root_3_1_and_the_motor_root_2_2() {
    let shell = door_shell(0);
    let mut world: World<OdeShell, OdeSolver> =
        World::new(OdeSolver::new(), INITIAL_STEP, LIBRARY_ITERATIONS, -100.0);
    let params = *world.params();
    let s = world.solver_mut().activate_shell(&params, &shell);
    let joint = s.joints().next().unwrap().1;
    let id = world.add(s);
    assert!(!world.is_active(id));
    let before = world.get(id).unwrap().frame(world.solver(), 1).unwrap();
    // Resting, it is not stepped.
    for _ in 0..10 {
        world.step(0, 0);
    }
    // Woken by the closing motor, held at its closed stop.
    let wake = |world: &mut World<OdeShell, OdeSolver>, force, velocity| {
        let (s, solver) = world.with_solver(id);
        s.unwrap().wake(solver);
        solver.set_hinge_motor(joint, force, velocity);
        world.activate(id).unwrap();
    };
    wake(&mut world, 10_000.0, 1.0);
    for _ in 0..200 {
        world.step(0, 0);
    }
    let solver = world.solver();
    let s = world.get(id).unwrap();
    let after = s.frame(solver, 1).unwrap();
    let angle = solver.hinge_angle(joint).unwrap();
    assert!(angle.abs() < 1e-3, "{angle}");
    for r in 0..4 {
        let (a, b) = (after[r], before[r]);
        assert!(
            close([a[0], a[1], a[2]], [b[0], b[1], b[2]], 2e-3),
            "{after:?} {before:?}"
        );
    }
    assert!(world.resting_count(id).is_some() || s.any_switched_on(solver));
    // The frame's body does not move.
    let f = s.body(solver, 0).unwrap();
    assert_eq!(f.linear, [0.0; 3]);
    // The opening motor (velocity −3) turns it toward its open stop: the
    // angle φ grows to 1.5.
    wake(&mut world, 2100.0, -3.0);
    for _ in 0..200 {
        world.step(0, 0);
    }
    let solver = world.solver();
    let angle = solver.hinge_angle(joint).unwrap();
    assert!((angle - 1.5).abs() < 0.05, "{angle}");
}

#[test]
fn motion_2_4_divisors_and_drags_slow_a_falling_shell() {
    // A free leaf (no fixed bone, awake): it falls, slower than freely.
    let mut r = record(3, "", None);
    r.skeleton_flags = SKELETON_ACTIVE;
    let mut model = door();
    model.bones[1].physics.joint = volya_engine_formats::bone_physics::JointType::None;
    let shell = physics_object(&model, &r, &materials()).unwrap().unwrap();
    let mut world: World<OdeShell, OdeSolver> =
        World::new(OdeSolver::new(), INITIAL_STEP, LIBRARY_ITERATIONS, -100.0);
    let params = *world.params();
    let s = world.solver_mut().activate_shell(&params, &shell);
    assert!(!world.solver_mut().marked_exact(s.group()));
    let id = world.add(s);
    world.activate(id).unwrap();
    for _ in 0..10 {
        world.step(0, 0);
    }
    let solver = world.solver();
    let v = world.get(id).unwrap().body(solver, 1).unwrap().linear[1];
    let free = -19.62 * 0.01 * 10.0;
    assert!(v < 0.0 && v > free + 1e-3, "{v} vs {free}");
    // `resting` 5.6: after each step gravity's 0.1962 is added, the
    // velocity divided by 1.01.
    let mut want = 0.0f32;
    for _ in 0..10 {
        want = (want - 0.1962) / 1.01;
    }
    assert!((v - want).abs() < 0.01, "{v} vs {want}");
}

#[test]
fn drawing_8_2_blends_the_last_two_steps() {
    // A falling leaf, as above.
    let mut r = record(3, "", None);
    r.skeleton_flags = SKELETON_ACTIVE;
    let mut model = door();
    model.bones[1].physics.joint = volya_engine_formats::bone_physics::JointType::None;
    let shell = physics_object(&model, &r, &materials()).unwrap().unwrap();
    let mut world: World<OdeShell, OdeSolver> =
        World::new(OdeSolver::new(), INITIAL_STEP, LIBRARY_ITERATIONS, -100.0);
    let params = *world.params();
    let s = world.solver_mut().activate_shell(&params, &shell);
    let id = world.add(s);
    world.activate(id).unwrap();
    // No step yet: read from the body.
    let (s, solver) = world.with_solver(id);
    let s = s.unwrap();
    let start = s.drawn_frame(solver, 1, 0.5).unwrap();
    assert_eq!(start, s.frame(solver, 1).unwrap());
    world.step(0, 0);
    let first = world.get(id).unwrap().frame(world.solver(), 1).unwrap();
    world.step(0, 0);
    let (s, solver) = world.with_solver(id);
    let s = s.unwrap();
    let last = s.frame(solver, 1).unwrap();
    // Steps ran: halfway between the last two steps' states.
    let blended = s.drawn_frame(solver, 1, 0.5).unwrap();
    let mid = 0.5 * (first[3][1] + last[3][1]);
    assert!((blended[3][1] - mid).abs() < 1e-5, "{blended:?}");
    assert!(blended[3][1] > last[3][1] && blended[3][1] < first[3][1]);
    // Read since: from the body again.
    assert_eq!(s.drawn_frame(solver, 1, 0.5).unwrap(), last);
}

#[test]
fn the_blend_turns_along_the_shorter_arc() {
    let near =
        |x: &Mat4, y: &Mat4| (0..4).all(|r| (0..4).all(|c| (x[r][c] - y[r][c]).abs() < 1e-5));
    let a = transform([0.0; 3], [0.0, 0.2, 0.0]);
    let b = transform([2.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
    assert!(near(&blend(&a, &b, 0.0), &a));
    assert!(near(&blend(&a, &b, 1.0), &b));
    let half = transform([1.0, 0.0, 0.0], [0.0, 0.6, 0.0]);
    assert!(near(&blend(&a, &b, 0.5), &half), "{:?}", blend(&a, &b, 0.5));
    // Every branch of the rotation's reading.
    for angles in [
        [2.5, -1.2, 3.0],
        [3.1, 0.0, 0.0],
        [0.0, 3.1, 0.0],
        [0.0, 0.0, 3.1],
    ] {
        let c = transform([0.0; 3], angles);
        assert!(near(&blend(&c, &c, 0.3), &c), "{angles:?}");
    }
}

/// script-api-object-binders.md 6 and physics-world.md 4.3, 4.4: a
/// destroyed object's shell is deleted, its bodies and joint with it, its
/// per-step actions and its place on the resting list too; the world steps
/// on, and a shell built again from the same record is as the first was.
#[test]
fn a_destroyed_objects_shell_is_deleted_with_its_actions() {
    let shell = door_shell(SKELETON_ACTIVE);
    let mut world: World<OdeShell, OdeSolver> =
        World::new(OdeSolver::new(), INITIAL_STEP, LIBRARY_ITERATIONS, -100.0);
    let params = *world.params();
    let s = world.solver_mut().activate_shell(&params, &shell);
    let joint = s.joints().next().unwrap().1;
    let first = s.body(world.solver(), 1).unwrap();
    let id = world.add(s);
    world.activate(id).unwrap();
    world.constant_force(id, [0.0, 1.0, 0.0], 10.0, 1000);
    world.step(0, 0);
    let s = world.remove(id).unwrap();
    assert_eq!(world.resting_count(id), None);
    world.solver_mut().delete_shell(s);
    assert_eq!(world.solver().hinge_param(joint, param::LO_STOP), None);
    // The constant force went with it: stepping on acts on nothing.
    for _ in 0..3 {
        world.step(0, 0);
    }
    assert!(world.get(id).is_none() && !world.is_active(id));
    let again = world.solver_mut().activate_shell(&params, &shell);
    let body = again.body(world.solver(), 1).unwrap();
    assert_eq!(
        (body.position, body.mass, body.enabled),
        (first.position, first.mass, first.enabled)
    );
}

/// A door awake from its spawn, its leaf hanging on its hinge.
fn awake_door() -> (World<OdeShell, OdeSolver>, crate::physics::ObjectId) {
    let shell = door_shell(SKELETON_ACTIVE);
    let mut world: World<OdeShell, OdeSolver> =
        World::new(OdeSolver::new(), INITIAL_STEP, LIBRARY_ITERATIONS, -100.0);
    let params = *world.params();
    let mut s = world.solver_mut().activate_shell(&params, &shell);
    s.set_owner();
    let id = world.add(s);
    world.activate(id).unwrap();
    (world, id)
}

/// Steps until the shell rests; the steps taken.
fn until_rest(world: &mut World<OdeShell, OdeSolver>, id: crate::physics::ObjectId) -> u32 {
    for k in 1..=2000 {
        world.step(0, 0);
        if !world.is_active(id) {
            return k;
        }
    }
    panic!("never at rest");
}

/// `resting` 3, 5.5 – 5.7, 6.1, 6.2: an awake shell whose bodies come to
/// rest leaves the active objects, listed with 10; its bodies are off and
/// drawn at their last poses; its object stops being processed at its next
/// full transform.
#[test]
fn resting_6_1_a_still_shell_comes_to_rest() {
    let (mut world, id) = awake_door();
    let steps = until_rest(&mut world, id);
    assert!(steps > 1, "{steps}");
    assert_eq!(world.resting_count(id), Some(crate::physics::RESTING_COUNT));
    let (s, solver) = world.with_solver(id);
    let s = s.unwrap();
    assert!(!s.any_switched_on(solver));
    for e in 0..2 {
        assert!(s.rest_state(e).unwrap().flag);
        let body = s.frame(solver, e).unwrap();
        let drawn = s.drawn_frame(solver, e, 0.3).unwrap();
        assert!(
            (0..4).all(|r| (0..4).all(|c| (drawn[r][c] - body[r][c]).abs() < 1e-5)),
            "{drawn:?} {body:?}"
        );
    }
    // 6.2: activation −1, joining +1, leaving −1; the owner still holds its
    // reference until the transform is taken.
    assert_eq!(s.processing(), -1);
    assert!(s.processed());
    s.transform_taken();
    assert!(!s.processed() && s.processing() == 0);
    // Not stepped: the counters stay.
    let counter = s.rest_state(1).unwrap().counter;
    world.step(0, 0);
    let s = world.get(id).unwrap();
    assert_eq!(s.rest_state(1).unwrap().counter, counter);
}

/// `resting` 7.1, 7.4: woken as a whole, its flags still set, a shell left
/// still rests again after the next step; made active, its object is
/// processed again.
#[test]
fn resting_7_1_woken_and_left_still_it_rests_after_one_step() {
    let (mut world, id) = awake_door();
    until_rest(&mut world, id);
    let (s, solver) = world.with_solver(id);
    let s = s.unwrap();
    s.transform_taken();
    s.wake(solver);
    assert!(s.any_switched_on(solver));
    world.activate(id).unwrap();
    assert_eq!(world.resting_count(id), None);
    let s = world.get(id).unwrap();
    assert!(s.processed() && s.processing() == 0);
    world.step(0, 0);
    assert!(!world.is_active(id));
    assert_eq!(world.resting_count(id), Some(crate::physics::RESTING_COUNT));
}

/// `resting` 7.3: a force on a resting shell switches the element's body
/// on, and the shell is made active; a push too fast for the rest test
/// keeps it awake. A fixed element takes no force.
#[test]
fn resting_7_3_a_force_wakes_the_shell() {
    let (mut world, id) = awake_door();
    until_rest(&mut world, id);
    let (s, solver) = world.with_solver(id);
    let s = s.unwrap();
    assert!(!s.apply_element_force(solver, 0, [0.0, 0.0, 100.0]));
    assert!(!s.any_switched_on(solver));
    assert!(!s.apply_force(solver, [0.0, 0.0, 1e-8]));
    assert!(s.apply_force(solver, [400.0, 0.0, 0.0]));
    assert!(s.body(solver, 1).unwrap().enabled && !s.body(solver, 0).unwrap().enabled);
    world.activate(id).unwrap();
    for _ in 0..5 {
        world.step(0, 0);
        assert!(world.is_active(id));
    }
}

/// collision-damage.md 2.1: the shell routine of a shell geometry meeting
/// the level; 4.2 – 4.4: the receiver's hit by the level.
#[test]
fn a_falling_leaf_strikes_the_level_and_its_receiver_is_hit() {
    use crate::collision::test_world::Builder;
    use crate::physics::collision_damage::{NO_OBJECT, Receiver};
    use crate::physics::contact_events::Routine;
    let mut r = record(3, "", None);
    r.skeleton_flags = SKELETON_ACTIVE;
    let mut model = door();
    model.bones[1].physics.joint = volya_engine_formats::bone_physics::JointType::None;
    let shell = physics_object(&model, &r, &materials()).unwrap().unwrap();
    let mut level = Builder::default();
    level.floor([0.0, 20.0], [-5.0, 15.0], -2.0, true);
    let mut world: World<OdeShell, OdeSolver> =
        World::new(OdeSolver::new(), INITIAL_STEP, LIBRARY_ITERATIONS, -100.0);
    world
        .solver_mut()
        .set_level(std::sync::Arc::new(level.world()));
    let params = *world.params();
    let mut s = world.solver_mut().activate_shell(&params, &shell);
    let receiver = Receiver {
        factors: vec![(1, 1.0)],
    };
    s.set_receiver(&receiver, &shell);
    let id = world.add(s);
    world.activate(id).unwrap();
    let (mut strikes, mut hits) = (Vec::new(), Vec::new());
    for _ in 0..100 {
        world.step(0, 0);
        strikes.extend(world.solver_mut().take_strikes());
        hits.extend(world.solver_mut().take_hits());
    }
    let first = strikes.first().expect("a strike").1;
    assert!(strikes.iter().all(|(o, _)| *o == id));
    assert_eq!(first.routine, Routine::Shell);
    // √50 × the leaf's speed of about 8 m/s; the particles' direction is
    // the floor's up (the reverse of the library normal).
    assert!(first.strength > 30.0, "{}", first.strength);
    assert!(first.direction[1] > 0.99, "{:?}", first.direction);
    assert!(!first.pass_through);
    // A box: once per triangle that gave contacts.
    let step: Vec<u32> = (strikes.iter())
        .take_while(|(_, s)| s.strength == first.strength)
        .map(|(_, s)| s.triangle)
        .collect();
    for (k, t) in step.iter().enumerate() {
        assert!(!step[..k].contains(t), "{step:?}");
    }
    let h = hits.first().expect("a hit");
    assert_eq!((h.object, h.other), (id, None));
    assert_eq!(h.hit.bone, 1);
    assert_eq!(h.hit.weapon, NO_OBJECT);
    assert!(h.hit.power >= 5.0);
    // The library normal: from the leaf towards the level.
    assert!(h.hit.direction[1] < -0.99, "{:?}", h.hit.direction);
}

/// A one-box shell of half sizes `half`, lying flat with its centre at
/// `at` and moving at `velocity`, over a flat two-triangle floor at y = 0:
/// after each of `steps` steps, the box's centre height, its speed and
/// whether its geometry holds a crossed-triangle record.
fn flat_box_drop(half: Vec3, at: Vec3, velocity: Vec3, steps: usize) -> Vec<(f32, f32, bool)> {
    use crate::collision::test_world::Builder;
    use crate::physics::shell::ShellModel;
    use crate::physics::shell::tests::{bone, header, physics};
    use volya_engine_formats::bone_physics::{JointType, ShapeType};
    let mut p = physics(ShapeType::Box, JointType::None, 1.0);
    p.shape.cuboid.centre = [0.0; 3];
    p.shape.cuboid.half_size = half;
    p.centre_of_mass = [0.0; 3];
    let model = ShellModel {
        header: header(10),
        bones: vec![bone("item", None, [0.0; 3], p)],
        user_data: None,
    };
    let mut r = record(3, "", None);
    r.skeleton_flags = SKELETON_ACTIVE;
    r.transform = transform(at, [0.0; 3]);
    let shell = physics_object(&model, &r, &materials()).unwrap().unwrap();
    let mut level = Builder::default();
    level.floor([-5.0, 5.0], [-5.0, 5.0], 0.0, true);
    let mut world: World<OdeShell, OdeSolver> =
        World::new(OdeSolver::new(), INITIAL_STEP, LIBRARY_ITERATIONS, -100.0);
    world
        .solver_mut()
        .set_level(std::sync::Arc::new(level.world()));
    let params = *world.params();
    let mut s = world.solver_mut().activate_shell(&params, &shell);
    s.set_linear_velocity(world.solver(), velocity);
    let id = world.add(s);
    world.activate(id).unwrap();
    (0..steps)
        .map(|_| {
            world.step(0, 0);
            let s = world.get(id).unwrap();
            let b = s.body(world.solver(), 0).unwrap();
            let inside = s.level.iter().any(LevelState::inside);
            (
                b.position[1],
                crate::collision::geometry::length(b.linear),
                inside,
            )
        })
        .collect()
}

/// physics-contacts.md 3.3's example (#1775): a box 0.044 m thick lying
/// flat, falling at 5 m/s with steps of 0.01 s, whose centre passes the
/// floor's plane within one step, gets a crossed-triangle record and
/// push-out contacts; holding the record, its contacts have infinite
/// friction (2.3, item 6), which the library's friction bounds and
/// non-finite guard turn into no force (physics-library.md), so it falls
/// through the floor, never thrown up. One whose contacts catch it before
/// its centre crosses lands and rests.
#[test]
fn a_thin_box_whose_centre_crosses_the_floor_falls_through_it() {
    let half = [0.15, 0.022, 0.08];
    let t = flat_box_drop(half, [0.13, 0.03, 0.27], [0.0, -5.0, 0.0], 150);
    // Step 1 moves the centre to about 0.02 m below; step 2's collision
    // finds the crossing.
    assert!(t[0].0 < 0.0 && !t[0].2, "{:?}", &t[..3]);
    assert!(t.iter().skip(1).all(|x| x.2), "the record is kept");
    assert!(t.windows(2).all(|w| w[1].0 < w[0].0), "never pushed up");
    let (y, v, _) = *t.last().unwrap();
    assert!(y < -10.0 && v > 10.0, "{y} {v}");
    // Slower, it meets the floor with its centre in front: it rests.
    let t = flat_box_drop(half, [0.13, 0.05, 0.27], [0.0, -1.0, 0.0], 150);
    assert!(t.iter().all(|x| !x.2 && x.0 > 0.0));
    let (y, v, _) = *t.last().unwrap();
    assert!((y - 0.022).abs() < 0.005 && v < 0.01, "{y} {v}");
}

/// item-physics.md 5.3.1 items 4.5 and 5: the kept states given back
/// through `resting` 7.5's application, the frame fixed, the leaf not.
#[test]
fn the_free_place_search_gives_back_the_kept_states() {
    let shell = door_shell(0);
    let mut solver = OdeSolver::new();
    let p = params();
    let mut s = solver.activate_shell(&p, &shell);
    assert!(s.fixed(0) && !s.fixed(1));
    // Kept switched off, then woken: each body on is switched off, so the
    // shell is put to rest.
    let off = s.keep(&solver);
    assert_eq!(off.len(), 2);
    assert!(off.iter().all(|k| !k.on));
    s.wake(&solver);
    assert_eq!(s.give_back(&solver, &p, &off), Some(false));
    assert!(!s.any_switched_on(&solver));
    // Kept on and moving: its velocities back, switched on, made active;
    // its position as the steps left it.
    s.wake(&solver);
    let leaf = s.body(&solver, 1).unwrap();
    let mut kept = s.keep(&solver);
    kept[1].linear = [1.0, 2.0, 3.0];
    kept[1].angular = [0.0, 0.5, 0.0];
    assert_eq!(s.give_back(&solver, &p, &kept), Some(true));
    let now = s.body(&solver, 1).unwrap();
    assert_eq!(
        (now.linear, now.angular, now.enabled, now.position),
        ([1.0, 2.0, 3.0], [0.0, 0.5, 0.0], true, leaf.position)
    );
    // The fixed frame kept off and the leaf on: the last element decides.
    kept[0].on = false;
    assert_eq!(s.give_back(&solver, &p, &kept), Some(true));
    assert!(!s.body(&solver, 0).unwrap().enabled);
}

/// A one-box shell of half sizes `half`, its centre at `at`, built as
/// [`flat_box_drop`]'s.
fn box_shell(half: Vec3, at: Vec3) -> Shell {
    use crate::physics::shell::ShellModel;
    use crate::physics::shell::tests::{bone, header, physics};
    use volya_engine_formats::bone_physics::{JointType, ShapeType};
    let mut p = physics(ShapeType::Box, JointType::None, 1.0);
    p.shape.cuboid.centre = [0.0; 3];
    p.shape.cuboid.half_size = half;
    p.centre_of_mass = [0.0; 3];
    let model = ShellModel {
        header: header(10),
        bones: vec![bone("item", None, [0.0; 3], p)],
        user_data: None,
    };
    let mut r = record(3, "", None);
    r.skeleton_flags = SKELETON_ACTIVE;
    r.transform = transform(at, [0.0; 3]);
    physics_object(&model, &r, &materials()).unwrap().unwrap()
}

/// physics-throwing.md 4.1: a shell whose holder rule ignores another
/// object passes through it, leaving it untouched; without the rule it
/// pushes it. The launch's angular velocity reaches every body (4 step 6).
#[test]
fn the_holder_rule_drops_the_contacts_with_the_ignored_object() {
    let pushed = |ignore: bool| {
        let mut world: World<OdeShell, OdeSolver> =
            World::new(OdeSolver::new(), INITIAL_STEP, LIBRARY_ITERATIONS, -100.0);
        let mut m = materials();
        for g in &mut m {
            (g.friction, g.spring, g.damping) = (1.0, 1.0, 1.0);
        }
        world.solver_mut().set_materials(m);
        let params = *world.params();
        let holder = (world.solver_mut()).activate_shell(&params, &box_shell([0.3; 3], [0.0; 3]));
        let holder = world.add(holder);
        world.activate(holder).unwrap();
        let thrown = box_shell([0.05; 3], [-0.5, 0.0, 0.0]);
        let mut s = world.solver_mut().activate_shell(&params, &thrown);
        s.set_linear_velocity(world.solver(), [10.0, 0.0, 0.0]);
        s.set_angular_velocity(world.solver(), [0.0, 7.0, 0.0]);
        assert_eq!(s.body(world.solver(), 0).unwrap().angular, [0.0, 7.0, 0.0]);
        s.set_ray_mark();
        assert!(s.ray_mark());
        if ignore {
            s.set_ignored(Some(holder));
        }
        let thrown = world.add(s);
        world.activate(thrown).unwrap();
        for _ in 0..20 {
            world.step(0, 0);
        }
        let (h, solver) = world.with_solver(holder);
        let h = h.unwrap().body(solver, 0).unwrap();
        let (t, solver) = world.with_solver(thrown);
        let t = t.unwrap().body(solver, 0).unwrap();
        (h.linear[0], t.position[0])
    };
    let (holder_v, thrown_x) = pushed(true);
    assert_eq!(holder_v, 0.0);
    assert!(thrown_x > 1.0, "passed through: {thrown_x}");
    let (holder_v, thrown_x) = pushed(false);
    assert!(holder_v > 0.1, "pushed: {holder_v}");
    assert!(thrown_x < 1.0, "{thrown_x}");
}
