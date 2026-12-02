// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! A camera manager's list of camera effects
//! (docs/behavior/script-api-effects-and-weather.md 6.2, 6.3; applied as
//! view-projection.md 1 step 3): each effect has a number; the list is
//! applied from the last added to the first; an effect added during an
//! update enters the list at the end of that update, after the effect of
//! the same number already there has been removed; searching and removing
//! by number see only the effects already in the list, the first in list
//! order.
//!
//! An effect added between two updates (in the engine's frame order, a
//! shot comes after the player's camera update) enters the list at the end
//! of the next one.

/// The list, with the effects added and not yet in it.
#[derive(Clone, Debug)]
pub struct CameraEffects<E> {
    list: Vec<(u32, E)>,
    added: Vec<(u32, E)>,
}

impl<E> Default for CameraEffects<E> {
    fn default() -> Self {
        Self {
            list: Vec::new(),
            added: Vec::new(),
        }
    }
}

impl<E> CameraEffects<E> {
    /// The first effect of number `n` in the list.
    pub fn find(&self, n: u32) -> Option<&E> {
        self.list.iter().find(|(k, _)| *k == n).map(|(_, e)| e)
    }

    /// The first effect of number `n` in the list, to change.
    pub fn find_mut(&mut self, n: u32) -> Option<&mut E> {
        self.list.iter_mut().find(|(k, _)| *k == n).map(|(_, e)| e)
    }

    /// Adds `effect` as number `n` (6.2): it enters the list at the end of
    /// the update.
    pub fn add(&mut self, n: u32, effect: E) -> &mut E {
        self.added.push((n, effect));
        &mut self.added.last_mut().expect("just added").1
    }

    /// The first effect of number `n` in the list, or else `make()` added
    /// as number `n`.
    pub fn find_or_add(&mut self, n: u32, make: impl FnOnce() -> E) -> &mut E {
        match self.list.iter().position(|(k, _)| *k == n) {
            Some(i) => &mut self.list[i].1,
            None => self.add(n, make()),
        }
    }

    /// Removes and returns the first effect of number `n` in the list
    /// (6.3).
    pub fn remove(&mut self, n: u32) -> Option<E> {
        let i = self.list.iter().position(|(k, _)| *k == n)?;
        Some(self.list.remove(i).1)
    }

    /// An update (6.2): `process` runs on each effect of the list from
    /// the last to the first, and one it answers false for is removed;
    /// then the added effects enter the list, in the order added, each
    /// first removing the effect of its number already there.
    pub fn update(&mut self, mut process: impl FnMut(&mut E) -> bool) {
        for i in (0..self.list.len()).rev() {
            if !process(&mut self.list[i].1) {
                self.list.remove(i);
            }
        }
        for (n, effect) in std::mem::take(&mut self.added) {
            self.remove(n);
            self.list.push((n, effect));
        }
    }

    /// Whether the list is empty (the added effects not counted).
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effects_are_applied_from_the_last_and_enter_at_the_end_of_an_update() {
        let mut effects = CameraEffects::default();
        effects.add(5, "zoom");
        // Not in the list before the update ends.
        assert!(effects.find(5).is_none() && effects.remove(5).is_none());
        let mut seen = Vec::new();
        effects.update(|e| {
            seen.push(*e);
            true
        });
        assert!(seen.is_empty());
        effects.add(4, "shot");
        effects.update(|_| true);
        let mut seen = Vec::new();
        effects.update(|e| {
            seen.push(*e);
            true
        });
        assert_eq!(seen, ["shot", "zoom"]);
    }

    #[test]
    fn an_added_effect_replaces_one_of_its_number_and_the_last_added_remains() {
        let mut effects = CameraEffects::default();
        effects.add(4, 1);
        effects.update(|_| true);
        effects.add(4, 2);
        effects.add(4, 3);
        effects.update(|_| true);
        assert_eq!(effects.find(4), Some(&3));
        assert_eq!(effects.remove(4), Some(3));
        assert!(effects.is_empty());
    }

    #[test]
    fn an_effect_processing_reports_false_is_removed() {
        let mut effects = CameraEffects::default();
        effects.add(1, 1);
        effects.add(2, 2);
        effects.update(|_| true);
        effects.update(|e| *e != 2);
        assert!(effects.find(2).is_none() && effects.find(1).is_some());
        assert_eq!(*effects.find_or_add(1, || 9), 1);
        assert_eq!(*effects.find_or_add(3, || 9), 9);
        assert!(effects.find(3).is_none());
    }
}
