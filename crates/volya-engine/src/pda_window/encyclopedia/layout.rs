// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! What the encyclopedia tab reads (docs/behavior/pda-encyclopedia.md 1,
//! 2, 5.2): `encyclopedia.xml` with each element at its absolute rectangle
//! under the parent pda-controls.md 8 attaches it to, the article item's
//! template of `encyclopedia_item.xml`, and the scroll bars' profiles of
//! `scroll_bar.xml` (pda-controls.md 11).

use std::io;

use crate::pda_window::animated::Animated;
use crate::pda_window::layout::Placed;
use volya_engine_formats::text::font::UiFont;
use volya_engine_formats::ui::layout::{
    FontDesc, Rect, ScrollListDesc, StaticDesc, WindowDesc, require,
};
use volya_engine_formats::ui::options::ScrollBarProfile;
use volya_engine_formats::ui::{Color, ColorDefs, float_attr};
use volya_engine_formats::xml::Document;

fn invalid(m: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, m.into())
}

/// The tab's layout file (1).
pub const FILE: &str = "encyclopedia.xml";
/// The article item's file and template (5.2).
pub const ITEM_FILE: &str = "encyclopedia_item.xml";
pub const ITEM_TEMPLATE: &str = "encyclopedia_wnd:objective_item";

/// A frame window (pda-controls.md 2): its texture base and rectangle.
#[derive(Clone, Debug, PartialEq)]
pub struct FrameWindow {
    pub base: Option<String>,
    pub rect: Rect,
}

/// A frame line (pda-controls.md 3) with its title.
#[derive(Clone, Debug, PartialEq)]
pub struct FrameLine {
    pub base: Option<String>,
    pub color: Color,
    pub rect: Rect,
    pub title: Option<Placed>,
}

/// A list window (pda-controls.md 10): the index.
#[derive(Clone, Debug, PartialEq)]
pub struct ListDesc {
    pub rect: Rect,
    pub item_height: f32,
}

/// A scroll bar's look (pda-controls.md 11): the profile and its arrows'
/// sizes, their own elements'.
#[derive(Clone, Debug, PartialEq)]
pub struct BarLook {
    pub profile: ScrollBarProfile,
    pub up: (f32, f32),
    pub down: (f32, f32),
}

impl BarLook {
    /// Profile `name` of `scroll_bar.xml`.
    pub fn read(scroll: &Document, name: &str, colors: &ColorDefs) -> io::Result<Self> {
        let arrow = |part: &str| -> io::Result<(f32, f32)> {
            let w = WindowDesc::read(require(scroll, &format!("{name}:{part}"), 0)?, colors)?;
            Ok((w.width, w.height))
        };
        Ok(Self {
            profile: ScrollBarProfile::read(scroll, name)?,
            up: arrow("up_arrow")?,
            down: arrow("down_arrow")?,
        })
    }
}

/// The article item's template (5.2): the item window, the `image` and the
/// `text_cont` statics, rectangles relative to the item.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemTemplate {
    pub window: WindowDesc,
    pub image: StaticDesc,
    pub text: StaticDesc,
}

impl ItemTemplate {
    /// Template `path` of `doc` (5.2).
    pub fn read(doc: &Document, path: &str, colors: &ColorDefs) -> io::Result<Self> {
        let read = |p: &str| StaticDesc::read(require(doc, &format!("{path}{p}"), 0)?, colors);
        Ok(Self {
            window: WindowDesc::read(require(doc, path, 0)?, colors)?,
            image: read(":image")?,
            text: read(":text_cont")?,
        })
    }
}

/// What the tab reads (2).
#[derive(Clone, Debug, PartialEq)]
pub struct EncyclopediaLayout {
    /// `main_wnd`: the tab window, absolute.
    pub tab: Rect,
    /// `right_frame_window`: the left one on screen.
    pub right_frame: FrameWindow,
    pub right_line: FrameLine,
    /// `a_static`, attached to `right_frame_line`.
    pub anim: Animated,
    /// `idx_list`: the index.
    pub index: ListDesc,
    pub index_bar: BarLook,
    pub right_auto: Vec<Placed>,
    pub left_frame: FrameWindow,
    /// Its title is the title line (4).
    pub left_line: FrameLine,
    /// `article_header_static` (4).
    pub header: Placed,
    /// `info_list`: the view, its rectangle absolute.
    pub view: ScrollListDesc,
    pub view_rect: Rect,
    pub view_bar: BarLook,
    pub left_auto: Vec<Placed>,
    /// `tree_root_font` and `tree_item_font` (2, pda-controls.md 9).
    pub root_font: (UiFont, Color),
    pub item_font: (UiFont, Color),
    pub item: ItemTemplate,
}

impl EncyclopediaLayout {
    /// Reads `doc` (`encyclopedia.xml`) with the tab under the parent whose
    /// absolute top-left is `parent` (the PDA's background, pda-window.md
    /// 2.1), the item template of `items` and the profiles of `scroll`.
    pub fn read(
        doc: &Document,
        items: &Document,
        scroll: &Document,
        colors: &ColorDefs,
        parent: (f32, f32),
    ) -> io::Result<Self> {
        let element = |name: &str| require(doc, name, 0);
        let at = |name: &str, p: Rect| -> io::Result<Placed> {
            let desc = StaticDesc::read(element(name)?, colors)?;
            let rect = desc.window.absolute(p.x, p.y);
            Ok(Placed { desc, rect })
        };
        let tab = WindowDesc::read(element("main_wnd")?, colors)?.absolute(parent.0, parent.1);
        let frame = |name: &str| -> io::Result<FrameWindow> {
            let p = at(name, tab)?;
            Ok(FrameWindow {
                base: p.desc.texture.map(|t| t.name),
                rect: p.rect,
            })
        };
        let line = |name: &str, p: Rect| -> io::Result<FrameLine> {
            let e = element(name)?;
            let window = WindowDesc::read(e, colors)?;
            let rect = window.absolute(p.x, p.y);
            let texture = e.child("texture");
            let title = (e.child("title"))
                .map(|t| -> io::Result<Placed> {
                    let desc = StaticDesc::read(t, colors)?;
                    let rect = desc.window.absolute(rect.x, rect.y);
                    Ok(Placed { desc, rect })
                })
                .transpose()?;
            Ok(FrameLine {
                base: texture.and_then(|t| t.value()).map(str::to_owned),
                color: texture.map_or(Color::WHITE, |t| {
                    volya_engine_formats::ui::read_color(t, colors, 255)
                }),
                rect,
                title,
            })
        };
        let group = |name: &str, p: Rect| -> io::Result<Vec<Placed>> {
            (doc.root().into_iter())
                .flat_map(|r| r.children_named(name))
                .map(|e| {
                    let desc = StaticDesc::read(e, colors)?;
                    let rect = desc.window.absolute(p.x, p.y);
                    Ok(Placed { desc, rect })
                })
                .collect()
        };
        let font = |name: &str| -> io::Result<(UiFont, Color)> {
            let f = FontDesc::read(element(name)?, colors)?;
            let font = f
                .font
                .ok_or_else(|| invalid(format!("{FILE}: {name} names no font")))?;
            Ok((font, f.color))
        };
        // 2: the fonts are read before the elements; both must name a font.
        let root_font = font("tree_root_font")?;
        let item_font = font("tree_item_font")?;
        let right_frame = frame("right_frame_window")?;
        let right_line = line("right_frame_line", right_frame.rect)?;
        let anim = Animated::read(element("a_static")?, colors, right_line.rect)?;
        let list = element("idx_list")?;
        let list_window = WindowDesc::read(list, colors)?;
        let index = ListDesc {
            rect: list_window.absolute(right_frame.rect.x, right_frame.rect.y),
            item_height: float_attr(list, "item_height", 0.0),
        };
        let index_bar = BarLook::read(
            scroll,
            list.attr("scroll_profile").unwrap_or("default"),
            colors,
        )?;
        let right_auto = group("right_auto_static", right_frame.rect)?;
        let left_frame = frame("left_frame_window")?;
        let left_line = line("left_frame_line", left_frame.rect)?;
        let header = at("article_header_static", left_frame.rect)?;
        let view = ScrollListDesc::read(element("info_list")?, colors)?;
        let view_rect = view.window.absolute(left_frame.rect.x, left_frame.rect.y);
        let view_bar = BarLook::read(scroll, &view.scroll_profile, colors)?;
        let left_auto = group("left_auto_static", left_frame.rect)?;
        Ok(Self {
            tab,
            right_frame,
            right_line,
            anim,
            index,
            index_bar,
            right_auto,
            left_frame,
            left_line,
            header,
            view,
            view_rect,
            view_bar,
            left_auto,
            root_font,
            item_font,
            item: ItemTemplate::read(items, ITEM_TEMPLATE, colors)?,
        })
    }

    /// Every texture id the tab draws and its string keys, for checks.
    pub fn references(&self) -> (Vec<String>, Vec<String>) {
        let mut textures = Vec::new();
        for base in [&self.right_frame.base, &self.left_frame.base]
            .into_iter()
            .flatten()
        {
            textures.extend(
                ["lt", "t", "rt", "l", "back", "r", "lb", "b", "rb"].map(|p| format!("{base}_{p}")),
            );
        }
        for base in [&self.right_line.base, &self.left_line.base]
            .into_iter()
            .flatten()
        {
            textures.extend(["b", "back", "e"].map(|p| format!("{base}_{p}")));
        }
        for look in [&self.index_bar, &self.view_bar] {
            let p = &look.profile;
            textures.extend([&p.up, &p.down, &p.track, &p.thumb].map(|t| t.clone()));
        }
        let strings = (self.right_line.title.iter())
            .flat_map(|t| t.desc.text.as_ref().and_then(|t| t.key.clone()))
            .collect();
        textures.sort();
        textures.dedup();
        (textures, strings)
    }
}
