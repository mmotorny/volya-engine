// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The trade window's layout (docs/behavior/trade-window.md, cited by
//! section): `trade.xml` (`trade_16.xml` on wide screens) read once (1),
//! its elements in the window's reading order at their absolute rectangles
//! (2), the character panels of `trade_character.xml` (4) and the two
//! buttons (5). `desc_frame_window` is not read (6).

use std::io;

use crate::core::ui::load_ui_file;
use crate::core::vfs::Vfs;
use crate::data::GameData;
use crate::inventory_screen::layout::ListDesc;
pub use crate::pda_window::layout::Placed;
use crate::talk_window::layout::{PANEL_FILE, PanelLayout};
use volya_engine_formats::ui::layout::{Rect, StaticDesc, TextDesc, WindowDesc, require};
use volya_engine_formats::ui::options::ScrollBarProfile;
use volya_engine_formats::ui::{ColorDefs, Resolution, float_attr};
use volya_engine_formats::xml::{Document, Element};

/// The window's layout file (1).
pub const LAYOUT_FILE: &str = "trade.xml";

/// What the window reads (2), in reading order. Pairs are the player
/// character's, then the partner's.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    /// The window's rectangle, `main`'s.
    pub window: Rect,
    pub top_background: Placed,
    pub bottom_background: Placed,
    /// `static_icon` 0 and 1, the pictures, each carrying its panel (4).
    pub icons: [Placed; 2],
    pub panels: [PanelLayout; 2],
    /// `our_bag_static` and `others_bag_static`.
    pub bags: [Placed; 2],
    /// `our_money_static` and `other_money_static`, attached to the bags.
    pub money: [Placed; 2],
    /// `static` 0 and 1, the offer backgrounds.
    pub offers: [Placed; 2],
    /// The offers' captions, both read from the one `price_mt_static`,
    /// attached to the offer backgrounds.
    pub captions: [Rect; 2],
    /// The captions' phrases (trade-lists.md 8), from the file's first
    /// `price_mt_static`.
    pub phrases: Vec<Phrase>,
    /// `dragdrop_list` 0 … 3: the player character's bag list, the
    /// partner's, the player character's offer, the partner's
    /// (trade-lists.md 1).
    pub lists: [ListDesc; 4],
    /// The lists' scroll bars (`inv` 3.2), `scroll_bar.xml`'s profile.
    pub scroll: ScrollBarProfile,
    /// `desc_static`, carrying the item panel (TR-3).
    pub description: Placed,
    /// `button` 0, the trade button, and 1, the leave button (5).
    pub buttons: [Placed; 2],
}

/// A caption's phrase (trade-lists.md 8): its text drawn with its top-left
/// at the caption's plus (`x`, `y`).
#[derive(Clone, Debug, PartialEq)]
pub struct Phrase {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub text: TextDesc,
}

/// A static attached at `parent`'s top-left.
fn placed(e: &Element, colors: &ColorDefs, parent: Rect) -> io::Result<Placed> {
    let desc = StaticDesc::read(e, colors)?;
    let rect = desc.window.absolute(parent.x, parent.y);
    Ok(Placed { desc, rect })
}

impl Layout {
    /// Loads `trade.xml` and `trade_character.xml`, each with the `_16`
    /// rule of ui-layout.md 1.1 (1). A missing file is an error.
    pub fn load(tree: &dyn Vfs, data: &GameData, resolution: Resolution) -> io::Result<Self> {
        let doc = load_ui_file(tree, &data.aliases, LAYOUT_FILE, resolution)?;
        let panel = load_ui_file(tree, &data.aliases, PANEL_FILE, resolution)?;
        let scroll = load_ui_file(tree, &data.aliases, "scroll_bar.xml", resolution)?;
        Self::read(&doc, &panel, &scroll, &data.colors)
    }

    /// Reads the elements of 2 in the window's order; `scroll` is
    /// `scroll_bar.xml` (the panels' biography list).
    pub fn read(
        doc: &Document,
        panel: &Document,
        scroll: &Document,
        colors: &ColorDefs,
    ) -> io::Result<Self> {
        let window = WindowDesc::read(require(doc, "main", 0)?, colors)?.absolute(0.0, 0.0);
        let at =
            |name: &str, i: usize, parent: Rect| placed(require(doc, name, i)?, colors, parent);
        let top_background = at("top_background", 0, window)?;
        let bottom_background = at("bottom_background", 0, window)?;
        let icons = [at("static_icon", 0, window)?, at("static_icon", 1, window)?];
        let panel_of =
            |icon: &Placed| PanelLayout::read(panel, colors, scroll, &icon.desc, icon.rect);
        let panels = [panel_of(&icons[0])?, panel_of(&icons[1])?];
        let bags = [
            at("our_bag_static", 0, window)?,
            at("others_bag_static", 0, window)?,
        ];
        let money = [
            at("our_money_static", 0, bags[0].rect)?,
            at("other_money_static", 0, bags[1].rect)?,
        ];
        let offers = [at("static", 0, window)?, at("static", 1, window)?];
        let rect = |name: &str, i: usize, parent: Rect| -> io::Result<Rect> {
            Ok(WindowDesc::read(require(doc, name, i)?, colors)?.absolute(parent.x, parent.y))
        };
        // 2: both captions from the file's first `price_mt_static`.
        let captions = [
            rect("price_mt_static", 0, offers[0].rect)?,
            rect("price_mt_static", 0, offers[1].rect)?,
        ];
        let phrases = (require(doc, "price_mt_static", 0)?.children_named("phrase"))
            .map(|e| {
                Ok(Phrase {
                    x: float_attr(e, "x", 0.0),
                    y: float_attr(e, "y", 0.0),
                    width: float_attr(e, "width", 0.0),
                    text: TextDesc::read(e, colors)?,
                })
            })
            .collect::<io::Result<Vec<_>>>()?;
        let list = |i: usize, parent: Rect| -> io::Result<ListDesc> {
            let e = require(doc, "dragdrop_list", i)?;
            Ok(ListDesc::read("dragdrop_list", e, (parent.x, parent.y)))
        };
        let lists = [
            list(0, bags[0].rect)?,
            list(1, bags[1].rect)?,
            list(2, offers[0].rect)?,
            list(3, offers[1].rect)?,
        ];
        let description = at("desc_static", 0, window)?;
        let buttons = [at("button", 0, window)?, at("button", 1, window)?];
        Ok(Self {
            window,
            top_background,
            bottom_background,
            icons,
            panels,
            bags,
            money,
            offers,
            captions,
            phrases,
            lists,
            scroll: ScrollBarProfile::read(scroll, "default")?,
            description,
            buttons,
        })
    }

    /// Every texture id the window draws and its string keys, for checks.
    pub fn references(&self) -> (Vec<String>, Vec<String>) {
        let statics = [
            &self.top_background,
            &self.bottom_background,
            &self.icons[0],
            &self.icons[1],
            &self.bags[0],
            &self.bags[1],
            &self.money[0],
            &self.money[1],
            &self.offers[0],
            &self.offers[1],
            &self.description,
        ];
        let mut textures: Vec<String> = (statics.iter())
            .flat_map(|p| p.desc.texture.iter().map(|t| t.name.clone()))
            .collect();
        let mut strings: Vec<String> = (self.phrases.iter())
            .flat_map(|p| p.text.key.clone())
            .collect();
        for b in &self.buttons {
            textures.extend(crate::dialog::button_textures(&b.desc));
            strings.extend(b.desc.text.iter().flat_map(|t| t.key.clone()));
        }
        textures.sort();
        textures.dedup();
        strings.sort();
        strings.dedup();
        (textures, strings)
    }
}
