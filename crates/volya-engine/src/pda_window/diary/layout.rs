// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The diary tab's layout (docs/behavior/pda-diary.md, cited by section):
//! the elements of `events_new.xml`, `news.xml` and
//! `encyclopedia_item.xml` it reads when it is built (1), each at its
//! absolute rectangle (2), the filter laid out again (3.1), and the `pda`
//! scroll-bar profile (pda-controls.md 11).

use std::io;

use crate::pda_window::layout::{Separator, TabButton, lay_out};
use volya_engine_formats::text::font::UiFont;
use volya_engine_formats::ui::layout::{FontDesc, Rect, ScrollListDesc, StaticDesc, require};
use volya_engine_formats::ui::options::ScrollBarProfile;
use volya_engine_formats::ui::{Color, ColorDefs, float_attr, int_attr};
use volya_engine_formats::xml::{Document, Element};

fn invalid(m: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, m.into())
}

/// The tab's files (1).
pub const FILE: &str = "events_new.xml";
pub const NEWS_FILE: &str = "news.xml";
pub const ARTICLE_FILE: &str = "encyclopedia_item.xml";
pub const SCROLL_FILE: &str = "scroll_bar.xml";
/// The scroll-bar profile of the list and the views (2).
pub const SCROLL_PROFILE: &str = "pda";
/// The filter's two buttons (3.1): the journal, then the news.
pub const FILTER_BUTTONS: usize = 2;

/// A frame window or frame line (pda-controls.md 2, 3): its texture base
/// and absolute rectangle.
#[derive(Clone, Debug, PartialEq)]
pub struct Framed {
    pub base: Option<String>,
    pub rect: Rect,
}

/// A tree font (pda-controls.md 9): required to name a font.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TreeFont {
    pub font: UiFont,
    pub color: Color,
}

/// The journal list (2; pda-controls.md 10).
#[derive(Clone, Debug, PartialEq)]
pub struct ListDesc {
    pub rect: Rect,
    pub item_height: f32,
    /// `always_show_scroll` exactly 1 (default 0 for this list type,
    /// ui-layout.md 9.2).
    pub always_show_scroll: bool,
    /// `tree_root_font` (groups) and `tree_item_font` (leaves) (4.2).
    pub root_font: TreeFont,
    pub item_font: TreeFont,
}

/// The corner animation (pda-controls.md 7).
#[derive(Clone, Debug, PartialEq)]
pub struct AnimDesc {
    pub desc: StaticDesc,
    pub rect: Rect,
    pub frames: u32,
    /// Milliseconds.
    pub duration: u64,
    pub columns: u32,
    pub frame_size: (f32, f32),
    pub offset: (f32, f32),
    pub cyclic: bool,
    pub autoplay: bool,
}

/// A scroll view (2; `layout` 9.1) at its absolute rectangle.
#[derive(Clone, Debug, PartialEq)]
pub struct ViewDesc {
    pub desc: ScrollListDesc,
    pub rect: Rect,
}

/// An item template (4.4, 5.2): the item window and its statics, relative
/// to the item.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemDesc {
    pub window: Rect,
    pub image: StaticDesc,
    pub text: StaticDesc,
    /// `date_text_cont`: the news items' only.
    pub date: Option<StaticDesc>,
}

/// The `pda` profile with its arrows' sizes (pda-controls.md 11).
#[derive(Clone, Debug, PartialEq)]
pub struct ScrollLook {
    pub profile: ScrollBarProfile,
    pub up: (f32, f32),
    pub down: (f32, f32),
}

/// What the diary reads (1, 2).
#[derive(Clone, Debug, PartialEq)]
pub struct DiaryLayout {
    pub left_frame: Framed,
    pub left_header: Framed,
    pub right_frame: Framed,
    pub right_header: Framed,
    /// The filter's buttons laid out again (3.1), journal then news.
    pub filter: Vec<TabButton>,
    pub separators: Vec<Separator>,
    pub anim: AnimDesc,
    pub list: ListDesc,
    /// The article pane (4.4) and the news view's scroll view (5).
    pub article_view: ViewDesc,
    pub news_view: ViewDesc,
    pub news_item: ItemDesc,
    pub talk_item: ItemDesc,
    pub article_item: ItemDesc,
    /// The diary's two marks (6.2).
    pub updated_mark: StaticDesc,
    pub old_mark: StaticDesc,
    pub scroll: ScrollLook,
}

impl DiaryLayout {
    /// Reads the files of 1 with the window placed under the PDA's
    /// background at absolute `origin` (`pda` 2.2); the filter's captions
    /// by `text` (through the string table) and `width` (3.1).
    #[allow(clippy::too_many_arguments)]
    pub fn read(
        events: &Document,
        news: &Document,
        article: &Document,
        scroll: &Document,
        colors: &ColorDefs,
        origin: (f32, f32),
        text: &dyn Fn(&str) -> Vec<u8>,
        width: &dyn Fn(UiFont, &[u8]) -> f32,
    ) -> io::Result<Self> {
        let element = |doc: &Document, path: &str| -> io::Result<StaticDesc> {
            StaticDesc::read(require(doc, path, 0)?, colors)
        };
        let at = |r: Rect| (r.x, r.y);
        let placed = |doc: &Document, path: &str, parent: (f32, f32)| -> io::Result<Rect> {
            Ok(element(doc, path)?.window.absolute(parent.0, parent.1))
        };
        let framed = |path: &str, parent: (f32, f32)| -> io::Result<Framed> {
            let desc = element(events, path)?;
            Ok(Framed {
                rect: desc.window.absolute(parent.0, parent.1),
                base: desc.texture.map(|t| t.name),
            })
        };
        let main = placed(events, "main_wnd", origin)?;
        let left_frame = framed("main_wnd:left_frame", at(main))?;
        let left_header = framed("main_wnd:left_frame:left_frame_header", at(left_frame.rect))?;
        let filter_path = "main_wnd:left_frame:left_frame_header:filter_tab";
        let tab = require(events, filter_path, 0)?;
        let bar = StaticDesc::read(tab, colors)?
            .window
            .absolute(left_header.rect.x, left_header.rect.y);
        let buttons: Vec<StaticDesc> = (tab.children_named("button"))
            .map(|b| StaticDesc::read(b, colors))
            .collect::<io::Result<_>>()?;
        if buttons.len() != FILTER_BUTTONS {
            return Err(invalid(format!(
                "{FILE}: the filter has {} buttons, not {FILTER_BUTTONS}",
                buttons.len()
            )));
        }
        // 3.1: laid out from the first button's x with y = 0.
        let dy = -buttons[0].window.rect().y;
        let hints = (tab.children_named("button"))
            .map(|b| b.attr("hint").map(str::to_owned))
            .collect();
        let (mut filter, mut separators) = lay_out(bar, buttons, hints, text, width);
        for b in &mut filter {
            b.rect.y += dy;
            b.mark.1 += dy;
        }
        for s in &mut separators {
            s.rect.y += dy;
        }
        let anim_path = "main_wnd:left_frame:left_frame_header:anim_static";
        let anim = AnimDesc::read(require(events, anim_path, 0)?, colors, at(left_header.rect))?;
        let work = placed(events, "main_wnd:left_frame:work_area", at(left_frame.rect))?;
        let list = ListDesc::read(
            require(events, "main_wnd:left_frame:work_area:src_list", 0)?,
            colors,
            at(work),
        )?;
        let right_frame = framed("main_wnd:right_frame", at(main))?;
        let right_header = framed(
            "main_wnd:right_frame:right_frame_header",
            at(right_frame.rect),
        )?;
        let right_work = placed(
            events,
            "main_wnd:right_frame:work_area",
            at(right_frame.rect),
        )?;
        let view = |doc: &Document, path: &str, parent: Rect| -> io::Result<ViewDesc> {
            let desc = ScrollListDesc::read(require(doc, path, 0)?, colors)?;
            let rect = desc.window.absolute(parent.x, parent.y);
            Ok(ViewDesc { desc, rect })
        };
        let article_view = view(
            events,
            "main_wnd:right_frame:work_area:scroll_view",
            right_work,
        )?;
        // 2: the news view is a window from `list`, holding its scroll
        // view read from `list` again.
        let news_window = placed(news, "list", at(right_work))?;
        let news_view = view(news, "list", news_window)?;
        let item = |doc: &Document, root: &str, date: bool| -> io::Result<ItemDesc> {
            Ok(ItemDesc {
                window: element(doc, root)?.window.rect(),
                image: element(doc, &format!("{root}:image"))?,
                text: element(doc, &format!("{root}:text_cont"))?,
                date: date
                    .then(|| element(doc, &format!("{root}:date_text_cont")))
                    .transpose()?,
            })
        };
        let arrow = |name: &str| -> io::Result<(f32, f32)> {
            let w = element(scroll, &format!("{SCROLL_PROFILE}:{name}"))?.window;
            Ok((w.width, w.height))
        };
        Ok(Self {
            left_frame,
            left_header,
            right_frame,
            right_header,
            filter,
            separators,
            anim,
            list,
            article_view,
            news_view,
            news_item: item(news, "news_item", true)?,
            talk_item: item(news, "talk_item", true)?,
            article_item: item(article, "encyclopedia_wnd:objective_item", false)?,
            updated_mark: element(events, "updated_section_static")?,
            old_mark: element(events, "old_section_static")?,
            scroll: ScrollLook {
                profile: ScrollBarProfile::read(scroll, SCROLL_PROFILE)?,
                up: arrow("up_arrow")?,
                down: arrow("down_arrow")?,
            },
        })
    }

    /// Every texture id the tab draws and its string keys, for checks.
    pub fn references(&self) -> (Vec<String>, Vec<String>) {
        let mut textures = Vec::new();
        for f in [&self.left_frame, &self.right_frame] {
            if let Some(base) = &f.base {
                textures.extend(
                    ["lt", "t", "rt", "l", "back", "r", "lb", "b", "rb"]
                        .map(|p| format!("{base}_{p}")),
                );
            }
        }
        for f in [&self.left_header, &self.right_header] {
            if let Some(base) = &f.base {
                textures.extend(["b", "back", "e"].map(|p| format!("{base}_{p}")));
            }
        }
        for m in [&self.updated_mark, &self.old_mark] {
            textures.extend(m.texture.iter().map(|t| t.name.clone()));
        }
        let s = &self.scroll.profile;
        textures.extend([&s.up, &s.down, &s.track, &s.thumb].map(|t| t.clone()));
        let strings = (self.filter.iter())
            .flat_map(|b| {
                (b.desc.text.iter())
                    .flat_map(|t| t.key.clone())
                    .chain(b.hint.clone())
            })
            .collect();
        textures.sort();
        textures.dedup();
        (textures, strings)
    }
}

impl TreeFont {
    /// A tree font element (pda-controls.md 9): one naming no font is an
    /// error (1).
    fn read(e: &Element, colors: &ColorDefs) -> io::Result<Self> {
        let d = FontDesc::read(e, colors)?;
        let font = d
            .font
            .ok_or_else(|| invalid(format!("{FILE}: {} names no font", e.name)))?;
        Ok(Self {
            font,
            color: d.color,
        })
    }
}

impl ListDesc {
    /// `src_list` under absolute `parent` (pda-controls.md 10) with its
    /// tree fonts (9).
    fn read(e: &Element, colors: &ColorDefs, parent: (f32, f32)) -> io::Result<Self> {
        let w = StaticDesc::read(e, colors)?.window;
        let font = |name: &str| {
            let f = e
                .child(name)
                .ok_or_else(|| invalid(format!("{FILE}: src_list has no {name}")))?;
            TreeFont::read(f, colors)
        };
        Ok(Self {
            rect: w.absolute(parent.0, parent.1),
            item_height: float_attr(e, "item_height", 0.0),
            always_show_scroll: int_attr(e, "always_show_scroll", 0) == 1,
            root_font: font("tree_root_font")?,
            item_font: font("tree_item_font")?,
        })
    }
}

impl AnimDesc {
    /// An animated picture under absolute `parent` (pda-controls.md 7).
    fn read(e: &Element, colors: &ColorDefs, parent: (f32, f32)) -> io::Result<Self> {
        let desc = StaticDesc::read(e, colors)?;
        let int = |name| int_attr(e, name, 0).max(0);
        Ok(Self {
            rect: desc.window.absolute(parent.0, parent.1),
            desc,
            frames: int("frames") as u32,
            duration: int("duration") as u64,
            columns: int("columns") as u32,
            frame_size: (int("frame_width") as f32, int("frame_height") as f32),
            offset: (
                float_attr(e, "x_offset", 0.0),
                float_attr(e, "y_offset", 0.0),
            ),
            cyclic: int("cyclic") != 0,
            autoplay: int("autoplay") != 0,
        })
    }
}
