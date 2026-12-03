// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The weapons the characters hold, on their bodies
//! (docs/behavior/weapon-attachment.md, WP-18, cited by section): what the
//! level keeps for the transform update (5) of the weapon in each
//! character's active slot, which the holder draws after its own model
//! (character-items.md 8.5), and of the player's weapons, whose
//! transforms give their world points (shot-effects.md 3.2; the player's
//! body is not drawn). The keys of each weapon section and the weapon
//! bones of each holder section are read once; a missing required key is
//! fatal (1.2).

use std::collections::{HashMap, HashSet};
use std::io;
use std::sync::Arc;

use crate::core::config::Config;
use crate::core::torch::Mat4;
use crate::core::weapons::attachment::{Mount, MountKeys, WeaponBones};

/// The weapon in a character's active slot, as the inventories hold it.
#[derive(Clone, Debug, PartialEq)]
pub struct HeldWeapon {
    pub holder: u16,
    /// The holder's section (its weapon bones, 4.1).
    pub holder_section: String,
    pub item: u16,
    pub section: String,
    /// The weapon's mark and last update, given back after the update.
    pub mount: Mount,
    /// Its hand state is reload (4.2).
    pub reloading: bool,
    /// A stalker holder's front script animation's flag *a* (4.1).
    pub front_a: bool,
    /// A stalker holder's object handler's fact 2 (3; stalker-weapons.md
    /// 3: its strapped mark).
    pub fact_2: bool,
}

/// What the level keeps of the held weapons.
#[derive(Debug, Default)]
pub struct HeldWeapons {
    keys: HashMap<String, Arc<MountKeys>>,
    bones: HashMap<String, Arc<WeaponBones>>,
    /// The instances drawn in their holders' hands at the last placement.
    pub drawn: HashSet<usize>,
    /// Each held weapon's mount and transform as last updated (5.4:
    /// leaving its holder starts from them).
    pub mounts: HashMap<u16, Mount>,
    pub transforms: HashMap<u16, Mat4>,
}

impl HeldWeapons {
    /// Weapon section `section`'s keys.
    pub fn keys(&mut self, system: &Config, section: &str) -> io::Result<Arc<MountKeys>> {
        if let Some(k) = self.keys.get(section) {
            return Ok(Arc::clone(k));
        }
        let k = Arc::new(MountKeys::read(system, section)?);
        self.keys.insert(section.to_owned(), Arc::clone(&k));
        Ok(k)
    }

    /// Weapon section `section`'s keys, if read already.
    pub fn cached_keys(&self, section: &str) -> Option<Arc<MountKeys>> {
        self.keys.get(section).cloned()
    }

    /// Holder section `section`'s weapon bones, if read already.
    pub fn cached_bones(&self, section: &str) -> Option<Arc<WeaponBones>> {
        self.bones.get(section).cloned()
    }

    /// Holder section `section`'s weapon bones.
    pub fn bones(&mut self, system: &Config, section: &str) -> Arc<WeaponBones> {
        let b = (self.bones.entry(section.to_owned()))
            .or_insert_with(|| Arc::new(WeaponBones::read(system, section)));
        Arc::clone(b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use volya_engine_formats::ltx;

    #[test]
    fn keys_are_read_once_and_missing_ones_are_fatal() {
        let system = ltx::parse(
            b"[gun]\nhand_dependence = 1\nposition = 0, 0, 0\norientation = 0, 0, 0\n\
              [stalker]\nweapon_bone0 = a\nweapon_bone1 = b\nweapon_bone2 = c\n[bad]\n",
        )
        .unwrap();
        let mut h = HeldWeapons::default();
        let k = h.keys(&system, "gun").unwrap();
        assert!(Arc::ptr_eq(&k, &h.keys(&system, "gun").unwrap()));
        assert!(h.keys(&system, "bad").is_err());
        assert_eq!(h.cached_bones("stalker"), None);
        assert_eq!(h.bones(&system, "stalker").0[2].as_deref(), Some("c"));
        assert!(h.cached_bones("stalker").is_some() && h.cached_keys("gun").is_some());
    }
}
