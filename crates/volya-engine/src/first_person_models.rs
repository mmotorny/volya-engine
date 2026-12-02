// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The level's first-person models (docs/behavior/hud-first-person-model.md,
//! HUD 26, cited by section): one record and one model instance per hud
//! section (1.2), shared by every item naming it, the motions the player's
//! items start on it (3) and the model drawn for the item in the hands
//! (5.1, 5.2). The per-item hud state, the placement and the marks are
//! [`crate::core::first_person_model`]'s.
//!
//! The model instances load with the level, as the level's objects do:
//! those of the hud sections of the player's items and of the items on the
//! level at its load. TODO(#1863): an item that comes later with another
//! hud section has no model to draw. The artefacts' records are not made
//! (believed never in the hands, 1.4: their models are never drawn).

use std::collections::{BTreeSet, HashMap};
use std::io;
use std::sync::Arc;

use crate::core::config::Config;
use crate::core::first_person_model::{HudRecord, Inertia, Mat4, hud_section};
use crate::core::simulation::NO_ID;
use crate::core::weapons::WeaponKind;
use crate::objects::LevelObject;

/// Whether an item of class id `class` is a hud item drawn in the hands
/// (conventions): the 17 weapon class ids, the grenades and the bolt.
pub fn hud_item(class: &str) -> bool {
    WeaponKind::of(class).is_some() || matches!(class, "G_F1" | "G_RGD5" | "II_BOLT")
}

/// The hud sections (1.1) of the item sections `sections` that are hud
/// items, each once, in name order.
pub fn hud_sections<'a>(
    system: &Config,
    sections: impl IntoIterator<Item = &'a str>,
) -> Vec<String> {
    let mut out = BTreeSet::new();
    for section in sections {
        let class = system.get(section, "class").flatten().unwrap_or("");
        if !hud_item(class) {
            continue;
        }
        if let Some(hud) = hud_section(system, section) {
            out.insert(hud.to_owned());
        }
    }
    out.into_iter().collect()
}

/// The model files of hud sections `huds` (1.2: `visual`; a missing key
/// is a reading error).
pub fn hud_visuals(system: &Config, huds: &[String]) -> io::Result<Vec<String>> {
    (huds.iter())
        .map(|hud| Ok(system.read(hud, "visual")?.to_owned()))
        .collect()
}

/// The objects whose visuals are the models of `huds`
/// ([`hud_visuals`]): offline objects of no id with `player`'s record, so
/// placed (and their light inputs computed) at the player's spawn until
/// drawn.
pub fn hud_objects(
    system: &Config,
    player: &LevelObject,
    huds: &[String],
) -> io::Result<Vec<LevelObject>> {
    let visuals = hud_visuals(system, huds)?;
    Ok((visuals.into_iter())
        .map(|visual| LevelObject {
            id: NO_ID,
            index: u32::MAX,
            online: false,
            record: player.record.clone(),
            visual: Some(visual),
        })
        .collect())
}

/// What the level keeps of the first-person models.
#[derive(Debug, Default)]
pub struct FirstPersonModels {
    /// Each hud section's model instance, by hud section.
    instances: HashMap<String, usize>,
    /// Each hud section's record, made when an item first needs it.
    records: HashMap<String, Arc<HudRecord>>,
    /// The trailing direction of the inertia step (4.2).
    pub inertia: Inertia,
}

impl FirstPersonModels {
    /// The models whose instances are `instances`, by hud section.
    pub fn new(instances: HashMap<String, usize>) -> Self {
        Self {
            instances,
            ..Default::default()
        }
    }

    /// Hud section `hud`'s model instance, if loaded.
    pub fn instance(&self, hud: &str) -> Option<usize> {
        self.instances.get(hud).copied()
    }

    /// The model instances.
    pub fn instances(&self) -> impl Iterator<Item = usize> + '_ {
        self.instances.values().copied()
    }

    /// Whether `instance` is a first-person model's.
    pub fn holds(&self, instance: usize) -> bool {
        self.instances.values().any(|&k| k == instance)
    }

    /// Hud section `hud`'s record (1.2): made once, from `system`, and
    /// shared.
    pub fn record(&mut self, system: &Config, hud: &str) -> io::Result<Arc<HudRecord>> {
        if let Some(r) = self.records.get(hud) {
            return Ok(r.clone());
        }
        let r = Arc::new(HudRecord::read(system, hud)?);
        self.records.insert(hud.to_owned(), r.clone());
        Ok(r)
    }
}

/// The first-person model the frame draws (5.1, 5.2): its instance, its
/// transform *H*, the first-person projection (view-projection.md 4) and
/// its light, the player's (5.4): `L_dynamic_props` and, when the player
/// is a receiver of the frame, its slot (element 0), else none (element
/// 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FirstPersonScene {
    pub instance: usize,
    pub transform: Mat4,
    pub projection: Mat4,
    pub dynamic_props: [f32; 4],
    pub slot: Option<crate::projected_light::ReceiverSlot>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use volya_engine_formats::ltx;

    #[test]
    fn the_hud_sections_of_hud_items() {
        let system = ltx::parse(
            b"[wpn_pm]\nclass = WP_PM\nhud = wpn_pm_hud\n\
              [wpn_pm_m1]\nclass = WP_PM\nhud = wpn_pm_hud\n\
              [bolt]\nclass = II_BOLT\nhud = bolt_hud\n\
              [af_x]\nclass = ARTEFACT\nhud = artefact_hud\n\
              [vodka]\nclass = II_FOOD\nhud = wpn_vodka_hud\n\
              [knife]\nclass = WP_KNIFE\n\
              [wpn_pm_hud]\nvisual = weapons\\pm\\wpn_pm_hud\n\
              [bolt_hud]\n",
        )
        .unwrap();
        let sections = [
            "wpn_pm",
            "vodka",
            "af_x",
            "bolt",
            "wpn_pm_m1",
            "knife",
            "nothing",
        ];
        let huds = hud_sections(&system, sections);
        assert_eq!(huds, ["bolt_hud", "wpn_pm_hud"]);
        assert!(hud_item("WP_BINOC") && hud_item("G_RGD5") && !hud_item("ARTEFACT"));
        // `bolt_hud` has no `visual`: a reading error.
        assert!(hud_visuals(&system, &huds).is_err());
        let visuals = hud_visuals(&system, &huds[1..]).unwrap();
        assert_eq!(visuals, ["weapons\\pm\\wpn_pm_hud"]);
    }

    #[test]
    fn a_record_is_made_once_per_hud_section() {
        let system =
            ltx::parse(b"[h]\nvisual = v\nposition = 0, 0, 0.1\norientation = 0, 0, 0\n").unwrap();
        let mut models = FirstPersonModels::new(HashMap::from([("h".to_owned(), 7)]));
        let a = models.record(&system, "h").unwrap();
        let b = models.record(&system, "h").unwrap();
        assert!(Arc::ptr_eq(&a, &b));
        assert!(models.record(&system, "missing").is_err());
        assert_eq!(models.instance("h"), Some(7));
        assert!(models.holds(7) && !models.holds(6));
    }
}
