// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The game interface's custom statics
//! (docs/behavior/script-api-in-game-interface-hud.md 3, cited as GI), the
//! list of the shared [`Hud`]'s game interface: each entry a name, a text
//! shown in the static of `ui_custom_msgs.xml` with that name, and an end
//! time in global seconds, updated and drawn every frame while the
//! indicators switch is on (GI 3.4, 6.2). The engine's own entries here:
//! the periodic automatic save's `autosave` (autosave-timing.md 2.4,
//! save-load-screens.md 10), a manual save's `game_saved`
//! (save-load-screens.md 8.3) and quick use's `item_used`
//! (active-slot.md 9).

use std::io;

use crate::core::ui::load_ui_file;
use crate::draw::Ctx;
use crate::scene::Scene;
use crate::script::hud::{CustomStatic, Hud};
use volya_engine_formats::text::layout::TextBox;
use volya_engine_formats::ui::Resolution;
use volya_engine_formats::ui::layout::{StaticDesc, require};

/// The statics' layout file (GI 2, hud-scope.md 1.3).
pub const FILE: &str = crate::script::hud::CUSTOM_STATICS_FILE;
/// The sprites' layer.
pub const LAYER: &str = "hud custom statics";
/// The periodic automatic save's static (save-load-screens.md 10).
pub const AUTOSAVE: &str = "autosave";
/// Its text's string-table id (save-load-screens.md 10).
pub const AUTOSAVE_TEXT: &str = "st_autosave";
/// A manual save's static (save-load-screens.md 8.3).
pub const GAME_SAVED: &str = "game_saved";
/// Its text's string-table id, followed by `: <N>` (8.3).
pub const GAME_SAVED_TEXT: &str = "st_game_saved";
/// How long the save messages show, global seconds (autosave-timing.md
/// 2.4; save-picture.md 1; save-load-screens.md 8.3).
pub const SAVE_MESSAGE_SECONDS: f32 = 3.0;
/// Quick use's static (active-slot.md 9 step 5).
pub const ITEM_USED: &str = "item_used";
/// Its text's string-table id, followed by `: ` and the item's name.
pub const ITEM_USED_TEXT: &str = "st_item_used";
/// How long it shows, global seconds (active-slot.md 9 step 5).
pub const ITEM_USED_SECONDS: f32 = 3.0;

/// The engine's own entry `name` (GI 3.1 steps 1, 2 and 4, without `ttl`:
/// the engine then sets the end time, as the save messages' 3.0 s,
/// autosave-timing.md 2.4) given `text` and end time `end`, on the level's
/// game interface if there is one. With `single_instance` the list's first
/// entry of that name, if any, is given them instead of a new one, so a
/// save's message replaces the previous one and restarts its time
/// (save-load-screens.md 8.3).
pub fn add(hud: &mut Hud, name: &str, single_instance: bool, text: String, end: f32) {
    if let Some(g) = hud.game_interface() {
        let i = g.add_custom_static(name, single_instance);
        let entry = &mut g.custom_statics[i];
        entry.text = text;
        entry.end = end;
    }
}

/// The level's game interface's entries, in list order.
pub fn entries(hud: &mut Hud) -> Vec<CustomStatic> {
    hud.game_interface()
        .map(|g| g.custom_statics.clone())
        .unwrap_or_default()
}

/// The statics read from the layout for drawing, by name.
#[derive(Debug, Default)]
pub struct CustomStatics {
    /// The layout read, and whether for a wide resolution.
    statics: Vec<(String, StaticDesc)>,
    wide: Option<bool>,
}

impl CustomStatics {
    /// Draws every entry of `hud`'s game interface in list order (GI 3.4)
    /// while the indicators switch is on (GI 6.2): its text in its static,
    /// the layout read for `resolution` when first needed.
    pub fn draw(
        &mut self,
        ctx: &mut Ctx,
        scene: &mut Scene,
        resolution: Resolution,
        hud: &mut Hud,
    ) -> io::Result<()> {
        if !hud.indicators() {
            return Ok(());
        }
        let entries = entries(hud);
        if entries.is_empty() {
            return Ok(());
        }
        if self.wide != Some(resolution.is_wide()) {
            self.statics.clear();
            self.wide = Some(resolution.is_wide());
        }
        for entry in &entries {
            let name = &entry.name;
            if !self.statics.iter().any(|(n, _)| n == name) {
                let doc = load_ui_file(ctx.tree, &ctx.data.aliases, FILE, resolution)?;
                let desc = StaticDesc::read(require(&doc, name, 0)?, &ctx.data.colors)?;
                self.statics.push((name.clone(), desc));
            }
            let (_, desc) = (self.statics.iter())
                .find(|(n, _)| n == name)
                .expect("read above");
            let (text_box, font) = TextBox::of_static(desc, desc.window.rect());
            let text = crate::data::encode(&entry.text);
            ctx.text(scene, LAYER, &text, &text_box, font)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loaded() -> Hud {
        let mut hud = Hud::new();
        hud.load();
        hud
    }

    fn names(hud: &mut Hud) -> Vec<String> {
        entries(hud).into_iter().map(|e| e.name).collect()
    }

    /// GI 3.4: an entry lasts until its end time; a negative one has no
    /// end. autosave-timing.md 2.4: the save message shows for 3.0 s.
    #[test]
    fn entries_end_at_their_end_time() {
        let mut hud = loaded();
        let end = 10.0 + SAVE_MESSAGE_SECONDS;
        add(&mut hud, AUTOSAVE, false, "Автосохранение...".into(), end);
        add(&mut hud, "main_task", false, String::new(), -1.0);
        hud.frame(12.9);
        assert_eq!(entries(&mut hud).len(), 2);
        hud.frame(13.0);
        assert_eq!(names(&mut hud), ["main_task"]);
        hud.frame(1.0e6);
        assert_eq!(entries(&mut hud).len(), 1);
    }

    /// save-load-screens.md 8.3: a new save message replaces the previous
    /// one and restarts its 3 s.
    #[test]
    fn a_single_instance_is_replaced() {
        let mut hud = loaded();
        add(&mut hud, GAME_SAVED, true, "игра сохранена: a".into(), 13.0);
        add(&mut hud, AUTOSAVE, false, String::new(), 13.0);
        add(&mut hud, GAME_SAVED, true, "игра сохранена: b".into(), 14.0);
        hud.frame(13.5);
        let e = entries(&mut hud);
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].text, "игра сохранена: b");
        hud.frame(14.0);
        assert!(entries(&mut hud).is_empty());
    }

    /// GI 3.4, 6.2: hidden indicators stop the update; the end times run
    /// on, so an entry past its end goes at the first update shown.
    #[test]
    fn hidden_indicators_stop_the_update() {
        let mut hud = loaded();
        add(&mut hud, AUTOSAVE, false, String::new(), 2.0);
        hud.level_interface.as_mut().unwrap().indicators = false;
        hud.frame(5.0);
        assert_eq!(names(&mut hud), [AUTOSAVE]);
        hud.level_interface.as_mut().unwrap().indicators = true;
        hud.frame(5.1);
        assert!(names(&mut hud).is_empty());
    }

    /// Without a level's HUD the engine's statics have no list to join.
    #[test]
    fn nothing_is_added_without_a_hud() {
        let mut hud = Hud::new();
        add(&mut hud, AUTOSAVE, false, String::new(), 2.0);
        assert!(entries(&mut hud).is_empty());
        let mut hud = loaded();
        add(&mut hud, AUTOSAVE, false, String::new(), 2.0);
        hud.unload();
        assert!(entries(&mut hud).is_empty());
    }
}
