// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The group rating (docs/behavior/stalker-combat.md 4.1), which decides
//! panic (4.2) and the root's anomaly rule (stalker-planner.md 1.2).

use super::super::Stalker;
use crate::game_object::Kinds;
use crate::game_object::evaluation_functions;

/// How long the kept rating is returned, ms (4.1).
const KEPT_MS: u32 = 2_000;
/// The distance within which members count, m (4.1).
const MEMBER_RANGE: f32 = 300.0;

/// The comparison (4.1) of `members` with `enemies` at threshold `t`, with
/// `v(a, b)` member `a`'s value against enemy `b` and `living(x)` whether
/// entry `x` is an object that is alive: whether the members win.
pub(crate) fn members_win(
    members: &[Option<u16>],
    enemies: &[Option<u16>],
    t: f32,
    v: &mut impl FnMut(u16, u16) -> Result<f32, String>,
    living: &impl Fn(Option<u16>) -> bool,
) -> Result<bool, String> {
    let (m, e) = (members.len(), enemies.len());
    let (mut i, mut p, mut j) = (0usize, 0usize, 0usize);
    let member = |i: usize| members.get(i).copied().flatten();
    let enemy = |p: usize| enemies.get(p).copied().flatten();
    // A.
    'a: while j < e && i < m {
        if !living(member(i)) {
            i += 1;
            continue;
        }
        if !living(enemy(p)) {
            j += 1;
            p += 1;
            continue;
        }
        let (a_id, b_id) = (member(i).unwrap_or_default(), enemy(p).unwrap_or_default());
        let x = v(a_id, b_id)?;
        if x > t {
            j += 1;
            let mut a = x;
            while j < e {
                if !living(enemy(p)) {
                    j += 2;
                    p += 1;
                    continue;
                }
                a *= v(member(i).unwrap_or_default(), enemy(p).unwrap_or_default())?;
                if a < t {
                    i += 1;
                    continue 'a;
                }
                j += 1;
            }
        } else {
            let mut a = 1.0 - x;
            i += 1;
            while i < m {
                if !living(member(i)) {
                    i += 2;
                    continue;
                }
                a *= 1.0 - v(member(i).unwrap_or_default(), enemy(p).unwrap_or_default())?;
                if a < 1.0 - t {
                    p += 1;
                    j += 1;
                    continue 'a;
                }
                i += 1;
            }
        }
    }
    Ok(j >= e)
}

/// The group rating of stalker `st` (4.1): 0, 1 or 4 (the last three
/// comparisons are the same), kept per group for 2,000 ms. A group's kept
/// time and rating are both 0 when its entry is made, so before 2,000 ms
/// the rating is 0. A stalker without a group renews it at every ask.
pub(in super::super) fn group_rating(st: &Stalker) -> Result<u8, String> {
    let now = st.now();
    let (key, kept) = {
        let o = st.objects.borrow();
        let key = o.senses.creatures.get(&st.id).and_then(|c| c.group);
        let kept = key.and_then(|k| o.senses.groups.get(&k)).map(|g| g.rating);
        (key, kept)
    };
    if let Some((time, rating)) = kept
        && now.wrapping_sub(time) < KEPT_MS
    {
        return Ok(rating);
    }
    let (members, enemies, threshold) = {
        let o = st.objects.borrow();
        let me = o
            .get(st.id)
            .ok_or("the group rating: the stalker is gone")?;
        let at = super::position(me);
        let group = key.and_then(|k| o.senses.groups.get(&k));
        // Step 1: the flag believed online and not being destroyed.
        let members: Vec<Option<u16>> = (group.map(|g| g.members.as_slice()))
            .unwrap_or_default()
            .iter()
            .copied()
            .filter(|&m| {
                o.get(m).is_some_and(|x| {
                    super::alive(x)
                        && !x.destroying
                        && super::distance(super::position(x), at) < MEMBER_RANGE
                        && (!x.kinds.has(Kinds::STALKER)
                            || group.is_some_and(|g| g.combat.contains(&m))
                            || m == st.id)
                })
            })
            .map(Some)
            .collect();
        // Step 2.
        let enemies: Vec<Option<u16>> = (o.senses.creatures.get(&st.id))
            .map(|c| {
                c.memory
                    .enemy
                    .candidates
                    .iter()
                    .copied()
                    .map(Some)
                    .collect()
            })
            .unwrap_or_default();
        let threshold = me.stalker.as_ref().map_or(0.0, |s| s.panic_threshold);
        (members, enemies, threshold)
    };
    let objects = std::rc::Rc::clone(&st.objects);
    let living = move |x: Option<u16>| {
        x.and_then(|x| objects.borrow().get(x).map(super::alive))
            .unwrap_or(false)
    };
    let evaluations = st.evaluations.clone();
    let mut v = move |a: u16, b: u16| -> Result<f32, String> {
        let e = (evaluations.as_ref())
            .ok_or("the group rating: the evaluation functions aren't registered")?;
        let value = evaluation_functions::online(&e.ctx, &e.store, &e.files, (a, b), 66, None)?;
        Ok(value as f32 * 0.01)
    };
    // Step 3.
    let rating = if members_win(&members, &enemies, threshold, &mut v, &living)? {
        0
    } else if members_win(&members, &enemies, 0.0, &mut v, &living)? {
        1
    } else {
        4
    };
    // Step 4.
    if let Some(k) = key
        && let Some(g) = st.objects.borrow_mut().senses.groups.get_mut(&k)
    {
        g.rating = (now, rating);
    }
    Ok(rating)
}
