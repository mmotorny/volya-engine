// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The game interface's custom statics
//! (docs/behavior/script-api-in-game-interface-hud.md 3, cited as GI):
//! a list of entries, each a name, a text shown in the static of
//! `ui_custom_msgs.xml` with that name, and an end time in global seconds,
//! updated and drawn every frame (GI 3.4). The engine's own entries here:
//! the periodic automatic save's `autosave` (autosave-timing.md 2.4,
//! save-load-screens.md 10) and a manual save's `game_saved`
//! (save-load-screens.md 8.3).

use std::io;

use crate::core::ui::load_ui_file;
use crate::draw::Ctx;
use crate::scene::Scene;
use volya_engine_formats::text::layout::TextBox;
use volya_engine_formats::ui::Resolution;
use volya_engine_formats::ui::layout::{StaticDesc, require};

/// The statics' layout file (GI 2, hud-scope.md 1.3).
pub const FILE: &str = "ui_custom_msgs.xml";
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

/// An entry of the list (GI 3).
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    /// The window's text, as the string table gives it.
    pub text: String,
    /// The end time, global seconds; negative: no end.
    pub end: f32,
}

/// The list (GI 3) and the statics read for it, by name.
#[derive(Debug, Default)]
pub struct CustomStatics {
    entries: Vec<Entry>,
    /// The layout read, and whether for a wide resolution.
    statics: Vec<(String, StaticDesc)>,
    wide: Option<bool>,
}

impl CustomStatics {
    /// Appends entry `name` with `text` ending at global seconds `end` (GI
    /// 3.1 step 2 with the end time the engine then sets, as the save
    /// messages' 3.0 s: a `ttl` of the layout does not change it,
    /// autosave-timing.md 2.4). Not single-instance (GI 3.1 step 1 with
    /// `single_instance` false; our reading for the engine's own adds).
    pub fn add(&mut self, name: &str, text: String, end: f32) {
        self.entries.push(Entry {
            name: name.to_owned(),
            text,
            end,
        });
    }

    /// Entry `name` as a single instance (GI 3.1 step 1 with
    /// `single_instance` true): the list's first entry of that name, else
    /// a new one appended, then given `text` and end time `end`. The save's
    /// message so replaces the previous one and restarts its time
    /// (save-load-screens.md 8.3).
    pub fn set_single(&mut self, name: &str, text: String, end: f32) {
        match self.entries.iter_mut().find(|e| e.name == name) {
            Some(e) => {
                e.text = text;
                e.end = end;
            }
            None => self.add(name, text, end),
        }
    }

    /// The frame's update at global seconds `now` (GI 3.4): an entry stays
    /// while its end time is negative or later than now; the others are
    /// removed.
    pub fn update(&mut self, now: f32) {
        self.entries.retain(|e| e.end < 0.0 || e.end > now);
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Draws every entry in list order (GI 3.4): its text in its static,
    /// the layout read for `resolution` when first needed.
    pub fn draw(
        &mut self,
        ctx: &mut Ctx,
        scene: &mut Scene,
        resolution: Resolution,
    ) -> io::Result<()> {
        if self.entries.is_empty() {
            return Ok(());
        }
        if self.wide != Some(resolution.is_wide()) {
            self.statics.clear();
            self.wide = Some(resolution.is_wide());
        }
        for i in 0..self.entries.len() {
            let name = &self.entries[i].name;
            if !self.statics.iter().any(|(n, _)| n == name) {
                let doc = load_ui_file(ctx.tree, &ctx.data.aliases, FILE, resolution)?;
                let desc = StaticDesc::read(require(&doc, name, 0)?, &ctx.data.colors)?;
                self.statics.push((name.clone(), desc));
            }
            let entry = &self.entries[i];
            let (_, desc) = (self.statics.iter())
                .find(|(n, _)| *n == entry.name)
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

    /// GI 3.4: an entry lasts until its end time; a negative one has no
    /// end. autosave-timing.md 2.4: the save message shows for 3.0 s.
    #[test]
    fn entries_end_at_their_end_time() {
        let mut c = CustomStatics::default();
        c.add(
            AUTOSAVE,
            "Автосохранение...".into(),
            10.0 + SAVE_MESSAGE_SECONDS,
        );
        c.add("main_task", String::new(), -1.0);
        c.update(12.9);
        assert_eq!(c.entries().len(), 2);
        c.update(13.0);
        let names: Vec<&str> = c.entries().iter().map(|e| &*e.name).collect();
        assert_eq!(names, ["main_task"]);
        c.update(1.0e6);
        assert_eq!(c.entries().len(), 1);
    }

    /// save-load-screens.md 8.3: a new save message replaces the previous
    /// one and restarts its 3 s.
    #[test]
    fn a_single_instance_is_replaced() {
        let mut c = CustomStatics::default();
        c.set_single(GAME_SAVED, "игра сохранена: a".into(), 13.0);
        c.add(AUTOSAVE, String::new(), 13.0);
        c.set_single(GAME_SAVED, "игра сохранена: b".into(), 14.0);
        c.update(13.5);
        assert_eq!(c.entries().len(), 1);
        assert_eq!(c.entries()[0].text, "игра сохранена: b");
        c.update(14.0);
        assert!(c.entries().is_empty());
    }
}
