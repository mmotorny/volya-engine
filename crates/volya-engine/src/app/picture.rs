// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! A save's picture (docs/formats/save-picture.md 1–5, sav.md 13): the
//! request a console `save` or the periodic automatic save makes, the
//! frame it waits for, and the file written from that frame's image.

use crate::core::display::DisplayColour;
use crate::save_picture;

use super::{App, Phase};

/// A pending picture request (save-picture.md 1, 2).
#[derive(Clone, Debug)]
pub(super) struct PictureRequest {
    /// The file: `<name>.dds` in the saved-games folder, lower-cased.
    file: String,
    /// The frame counter's value at the request plus one: the frame whose
    /// image is captured.
    frame: u64,
    /// The console was shown at the request: it is shown again after the
    /// capture (section 3).
    console: bool,
    /// The menu was shown at the request: until the capture the game view
    /// is drawn instead of it (section 3; save-load-screens.md 8.4).
    pub(super) menu: bool,
}

impl App {
    /// Requests the picture of save `name` (save-picture.md 1, 2): replaces
    /// any pending request; the console is hidden until the capture.
    pub(super) fn request_picture(&mut self, name: &str) {
        let menu = matches!(self.phase, Some(Phase::Level { menu: Some(_), .. }));
        let console = self.window.is_open();
        self.window.close();
        self.picture = Some(PictureRequest {
            file: format!("{name}.dds").to_lowercase(),
            frame: self.frames + 1,
            console,
            menu,
        });
        self.picture_image = None;
    }

    /// Whether this frame's image is the pending picture's (section 2: the
    /// frame after the request's).
    pub(super) fn picture_frame_now(&self) -> bool {
        self.picture
            .as_ref()
            .is_some_and(|r| r.frame == self.frames)
    }

    /// Whether the game view is drawn instead of the menu, until a capture
    /// (section 3).
    pub(super) fn game_view_for_picture(&self) -> bool {
        self.picture.as_ref().is_some_and(|r| r.menu)
    }

    /// The frame update's capture (section 2): once the counter has passed
    /// the request's frame, the request ends and the console shows again if
    /// it was shown; in full screen (`rs_fullscreen`, the page's full
    /// screen here) the frame's image becomes the picture file, otherwise
    /// the log says why there is none. Without an image (the frame was not
    /// drawn) nothing is written (4.5).
    pub(super) fn capture_picture(&mut self) {
        let Some(request) = self.picture.take_if(|r| r.frame < self.frames) else {
            return;
        };
        let image = self.picture_image.take();
        if request.console {
            self.window.open(&mut self.services.console_mut());
        }
        if !self.services.console().on("rs_fullscreen") {
            (self.services.console_mut().log_mut())
                .message("~ Can't capture screen while in windowed mode...");
            return;
        }
        let Some((width, height, rgba)) = image else {
            return;
        };
        let table = DisplayColour::of(&self.services.console()).table();
        if let Some(file) = save_picture::picture(width, height, &rgba, &table) {
            self.screens.write_save(&request.file, file);
        }
    }

    /// The image of the frame just drawn whose scene asked for it
    /// ([`crate::scene::Scene::picture`]): `width` × `height` RGBA, rows top
    /// first, before the display's ramp. Kept for the pending picture.
    pub fn picture_frame(&mut self, width: u32, height: u32, rgba: Vec<u8>) {
        if self.picture.is_some() {
            self.picture_image = Some((width, height, rgba));
        }
    }
}
