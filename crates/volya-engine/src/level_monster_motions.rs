// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The level's monsters' motions (docs/behavior/monster-movement.md,
//! CH-12): which online instances are monsters (an `SM_` class id of a
//! kind, conventions), and the ends the frame's tracks updates reached on
//! their models, kept for their next frame (5.4, 5.8).
//!
//! The movement and motion state itself is the scripts' monster's
//! (`volya_engine_script`'s `Monster`); [`crate::scripts::monsters_frame`]
//! runs each frame.

use std::collections::{HashMap, HashSet};

use crate::core::monster_movement::Kind;
use crate::core::motion_playback::Notified;

#[derive(Debug, Default)]
pub struct LevelMonsterMotions {
    online: HashSet<usize>,
    /// By instance: the ends reached since its last frame.
    notified: HashMap<usize, Vec<Notified>>,
}

impl LevelMonsterMotions {
    /// Instance `k` of class `class_id` came online (or was there at the
    /// start).
    pub fn spawned(&mut self, k: usize, class_id: &str) {
        if Kind::of_class_id(class_id).is_some() {
            self.online.insert(k);
            self.notified.remove(&k);
        }
    }

    /// Instance `k` went offline or was removed.
    pub fn destroyed(&mut self, k: usize) {
        self.online.remove(&k);
        self.notified.remove(&k);
    }

    /// The frame's tracks updates' ends, by instance: the online
    /// monsters' kept.
    pub fn tracks_updated(&mut self, notified: &[(usize, Notified)]) {
        for (k, n) in notified {
            if self.online.contains(k) {
                self.notified.entry(*k).or_default().push(*n);
            }
        }
    }

    /// Whether instance `k` is an online monster.
    pub fn is_online(&self, k: usize) -> bool {
        self.online.contains(&k)
    }

    /// The ends reached on instance `k`'s model since they were last
    /// taken.
    pub fn take_notified(&mut self, k: usize) -> Vec<Notified> {
        self.notified.remove(&k).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_online_monsters_are_followed() {
        let mut m = LevelMonsterMotions::default();
        m.spawned(3, "SM_DOG_S");
        m.spawned(4, "AI_RAT");
        m.spawned(5, "AI_STL_S");
        assert!(m.is_online(3) && !m.is_online(4) && !m.is_online(5));
        m.destroyed(3);
        assert!(!m.is_online(3));
    }
}
