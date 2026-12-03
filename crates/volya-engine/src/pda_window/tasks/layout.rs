// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The tasks tab's files (docs/behavior/pda-tasks.md, cited by section):
//! `pda_events.xml` read in the order of 1, each element at its absolute
//! rectangle (2), the items of `job_item.xml` (3.3, 3.4) and the article
//! item of `encyclopedia_item.xml` (7.2). How the controls are read is
//! pda-controls.md's (cited as PD-2).

use std::io;

use super::super::hint::Animation;
use super::super::layout::Placed;
use volya_engine_formats::lanims::ColourAnimations;
use volya_engine_formats::ui::layout::{Rect, ScrollListDesc, StaticDesc, WindowDesc, require};
use volya_engine_formats::ui::options::ScrollBarProfile;
use volya_engine_formats::ui::{Color, ColorDefs, flag_attr, float_attr, int_attr, read_color};
use volya_engine_formats::xml::{Document, Element};

/// The tab's file (1).
pub const FILE: &str = "pda_events.xml";
/// The list items' file (1, 3.3, 3.4).
pub const ITEMS_FILE: &str = "job_item.xml";
/// The article items' file and element (7.2).
pub const ARTICLES_FILE: &str = "encyclopedia_item.xml";
pub const ARTICLE_ELEMENT: &str = "events_wnd:objective_item";
/// The map pane's element (1; pda-map.md 1.1).
pub const MAP_ELEMENT: &str = "main_wnd:right_frame:map_wnd";

/// A frame window (PD-2 2): its rectangle and base, its `auto_static`
/// children (PD-2 1) and its title, absolute.
#[derive(Clone, Debug, PartialEq)]
pub struct FrameDesc {
    pub rect: Rect,
    pub base: Option<String>,
    pub statics: Vec<Placed>,
    pub title: Option<Placed>,
}

impl FrameDesc {
    fn read(e: &Element, colors: &ColorDefs, parent: (f32, f32)) -> io::Result<Self> {
        let desc = StaticDesc::read(e, colors)?;
        let rect = desc.window.absolute(parent.0, parent.1);
        Ok(Self {
            base: desc.texture.as_ref().map(|t| t.name.clone()),
            statics: placed_all(&desc.window.auto_statics, rect),
            title: title(e, colors, rect)?,
            rect,
        })
    }
}

/// A frame line (PD-2 3): its rectangle, base and title, absolute.
#[derive(Clone, Debug, PartialEq)]
pub struct LineDesc {
    pub rect: Rect,
    pub base: Option<String>,
    /// The `texture` child's colour, given to the three parts.
    pub color: Color,
    pub title: Option<Placed>,
}

impl LineDesc {
    fn read(e: &Element, colors: &ColorDefs, parent: (f32, f32)) -> io::Result<Self> {
        let desc = StaticDesc::read(e, colors)?;
        let rect = desc.window.absolute(parent.0, parent.1);
        Ok(Self {
            base: desc.texture.as_ref().map(|t| t.name.clone()),
            color: desc.texture.as_ref().map_or(Color::WHITE, |t| t.color),
            title: title(e, colors, rect)?,
            rect,
        })
    }
}

/// An animated picture (PD-2 7).
#[derive(Clone, Debug, PartialEq)]
pub struct AnimDesc {
    pub placed: Placed,
    pub offset: (f32, f32),
    pub frames: i64,
    /// Milliseconds.
    pub duration: i64,
    pub columns: i64,
    pub frame_size: (f32, f32),
    pub cyclic: bool,
    pub autoplay: bool,
}

impl AnimDesc {
    fn read(e: &Element, colors: &ColorDefs, parent: Rect) -> io::Result<Self> {
        let desc = StaticDesc::read(e, colors)?;
        let rect = desc.window.absolute(parent.x, parent.y);
        Ok(Self {
            offset: (
                float_attr(e, "x_offset", 0.0),
                float_attr(e, "y_offset", 0.0),
            ),
            frames: int_attr(e, "frames", 0),
            duration: int_attr(e, "duration", 0),
            columns: int_attr(e, "columns", 0),
            frame_size: (
                int_attr(e, "frame_width", 0) as f32,
                int_attr(e, "frame_height", 0) as f32,
            ),
            cyclic: int_attr(e, "cyclic", 0) != 0,
            autoplay: int_attr(e, "autoplay", 0) != 0,
            placed: Placed { desc, rect },
        })
    }

    /// The step *s*: `duration` / `frames` rounded up (PD-2 7).
    pub fn step(&self) -> i64 {
        if self.frames <= 0 {
            return 0;
        }
        (self.duration + self.frames - 1) / self.frames
    }

    /// Frame `k`'s texture rectangle, pixels (PD-2 7).
    pub fn frame_rect(&self, k: i64) -> Rect {
        let columns = self.columns.max(1);
        let (w, h) = self.frame_size;
        Rect::new(
            (k % columns) as f32 * w + self.offset.0,
            (k / columns) as f32 * h + self.offset.1,
            w,
            h,
        )
    }
}

/// A scroll view (PD-2 11; ui-layout.md 9.1) at its absolute rectangle
/// with its profile and the arrows' sizes (their elements').
#[derive(Clone, Debug, PartialEq)]
pub struct ListDesc {
    pub desc: ScrollListDesc,
    pub rect: Rect,
    pub profile: ScrollBarProfile,
    pub up_arrow: (f32, f32),
    pub down_arrow: (f32, f32),
}

impl ListDesc {
    fn read(e: &Element, colors: &ColorDefs, parent: Rect, scroll: &Document) -> io::Result<Self> {
        let desc = ScrollListDesc::read(e, colors)?;
        let rect = desc.window.absolute(parent.x, parent.y);
        let profile = ScrollBarProfile::read(scroll, &desc.scroll_profile)?;
        let arrow = |name: &str| -> io::Result<(f32, f32)> {
            let e = require(scroll, &format!("{}:{name}", desc.scroll_profile), 0)?;
            let w = WindowDesc::read(e, colors)?;
            Ok((w.width, w.height))
        };
        Ok(Self {
            up_arrow: arrow("up_arrow")?,
            down_arrow: arrow("down_arrow")?,
            desc,
            rect,
            profile,
        })
    }

    /// The view the items are clipped to (ui-layout.md 9.1), absolute.
    pub fn view(&self) -> Rect {
        let c = self.desc.clip();
        Rect::new(self.rect.x + c.x, self.rect.y + c.y, c.width, c.height)
    }

    /// The scroll bar's rectangle: at the view's right edge, the profile's
    /// thickness wide (options-screens.md 4.7).
    pub fn bar(&self) -> Rect {
        let (r, t) = (self.rect, self.profile.width);
        Rect::new(r.x + r.width - t, r.y, t, r.height)
    }
}

/// A button (PD-2 4): its static, its looks' texture base and its hint key.
#[derive(Clone, Debug, PartialEq)]
pub struct ButtonDesc {
    pub desc: StaticDesc,
    pub base: Option<String>,
    pub hint: Option<String>,
    /// `check_mode="1"`.
    pub check: bool,
}

impl ButtonDesc {
    fn read(e: &Element, colors: &ColorDefs) -> io::Result<Self> {
        let desc = StaticDesc::read(e, colors)?;
        Ok(Self {
            base: desc.texture.as_ref().map(|t| t.name.clone()),
            hint: e.attr("hint").map(str::to_owned),
            check: e.attr("check_mode") == Some("1"),
            desc,
        })
    }
}

/// A filter button (4; PD-2 5), absolute.
#[derive(Clone, Debug, PartialEq)]
pub struct FilterButton {
    pub desc: StaticDesc,
    pub rect: Rect,
    pub hint: Option<String>,
}

/// `task_root_item` (3.3): positions relative to the item.
#[derive(Clone, Debug, PartialEq)]
pub struct TaskItemDesc {
    pub width: f32,
    pub image: StaticDesc,
    pub caption: StaticDesc,
    pub caption_time: StaticDesc,
    pub rem_time: StaticDesc,
    pub switch: ButtonDesc,
}

/// `task_sub_item` (3.4): positions relative to the item.
#[derive(Clone, Debug, PartialEq)]
pub struct ObjectiveItemDesc {
    pub width: f32,
    pub state_image: StaticDesc,
    pub description: StaticDesc,
    pub active_image: StaticDesc,
    /// `active_objecttive_image`'s colour animation (colour-animations.md
    /// 4.1).
    pub active_animation: Option<Animation>,
    /// `la_texture`: the animation sets the picture's colour.
    pub active_on_texture: bool,
    pub show_descr: ButtonDesc,
    /// `description:text_colors`: `active`, `failed`, `accomplished`.
    pub colors: [Color; 3],
}

/// `events_wnd:objective_item` (7.2).
#[derive(Clone, Debug, PartialEq)]
pub struct ArticleItemDesc {
    pub width: f32,
    pub image: StaticDesc,
    pub text: StaticDesc,
}

/// What the tab reads (1, 2, 3.3, 3.4, 7.2).
#[derive(Clone, Debug, PartialEq)]
pub struct TasksLayout {
    /// `main_wnd`: the tab, absolute.
    pub main: Rect,
    pub left_frame: FrameDesc,
    pub header: LineDesc,
    pub anim: AnimDesc,
    pub right_frame: Rect,
    /// The description view's frame, frame line and scroll view.
    pub descr_frame: FrameDesc,
    pub descr_header: LineDesc,
    pub descr_list: ListDesc,
    pub list: ListDesc,
    pub filter: Vec<FilterButton>,
    pub task_item: TaskItemDesc,
    pub objective_item: ObjectiveItemDesc,
    pub article_item: ArticleItemDesc,
}

fn placed_all(statics: &[StaticDesc], parent: Rect) -> Vec<Placed> {
    statics
        .iter()
        .map(|d| Placed {
            rect: d.window.absolute(parent.x, parent.y),
            desc: d.clone(),
        })
        .collect()
}

/// An optional `title` child as a static, absolute.
fn title(e: &Element, colors: &ColorDefs, parent: Rect) -> io::Result<Option<Placed>> {
    e.child("title")
        .map(|t| {
            let desc = StaticDesc::read(t, colors)?;
            let rect = desc.window.absolute(parent.x, parent.y);
            Ok(Placed { desc, rect })
        })
        .transpose()
}

impl TasksLayout {
    /// Reads `events` (`pda_events.xml`) with the tab's parent at absolute
    /// `origin` (pda-window.md 2.1), `items` (`job_item.xml`), `articles`
    /// (`encyclopedia_item.xml`) and the profiles of `scroll`
    /// (`scroll_bar.xml`); colour animations from `animations`.
    pub fn read(
        events: &Document,
        origin: (f32, f32),
        items: &Document,
        articles: &Document,
        scroll: &Document,
        colors: &ColorDefs,
        animations: &ColourAnimations,
    ) -> io::Result<Self> {
        fn element<'a>(doc: &'a Document, path: &str) -> io::Result<&'a Element> {
            require(doc, path, 0)
        }
        let main = StaticDesc::read(element(events, "main_wnd")?, colors)?
            .window
            .absolute(origin.0, origin.1);
        let at = |r: Rect| (r.x, r.y);
        let left_frame =
            FrameDesc::read(element(events, "main_wnd:left_frame")?, colors, at(main))?;
        let header_element = element(events, "main_wnd:left_frame:left_frame_header")?;
        let header = LineDesc::read(header_element, colors, at(left_frame.rect))?;
        let anim = AnimDesc::read(
            element(events, "main_wnd:left_frame:left_frame_header:anim_static")?,
            colors,
            header.rect,
        )?;
        let right_frame = StaticDesc::read(element(events, "main_wnd:right_frame")?, colors)?
            .window
            .absolute(main.x, main.y);
        // 1: the description view and its parts, each attached to the one
        // before.
        let view = "main_wnd:right_frame:task_descr_view";
        let descr = StaticDesc::read(element(events, view)?, colors)?
            .window
            .absolute(right_frame.x, right_frame.y);
        let descr_frame = FrameDesc::read(
            element(events, &format!("{view}:main_frame"))?,
            colors,
            at(descr),
        )?;
        let descr_header = LineDesc::read(
            element(events, &format!("{view}:main_frame:header_frame_line"))?,
            colors,
            at(descr_frame.rect),
        )?;
        let descr_list = ListDesc::read(
            element(events, &format!("{view}:main_frame:scroll_view"))?,
            colors,
            descr_frame.rect,
            scroll,
        )?;
        let list = ListDesc::read(
            element(events, "main_wnd:left_frame:list")?,
            colors,
            left_frame.rect,
            scroll,
        )?;
        let tab = element(events, "main_wnd:left_frame:filter_tab")?;
        let bar = StaticDesc::read(tab, colors)?
            .window
            .absolute(left_frame.rect.x, left_frame.rect.y);
        // PD-2 5: one button for each child named exactly `button`.
        let filter = tab
            .children_named("button")
            .map(|b| {
                let desc = StaticDesc::read(b, colors)?;
                Ok(FilterButton {
                    rect: desc.window.absolute(bar.x, bar.y),
                    hint: b.attr("hint").map(str::to_owned),
                    desc,
                })
            })
            .collect::<io::Result<_>>()?;
        Ok(Self {
            main,
            left_frame,
            header,
            anim,
            right_frame,
            descr_frame,
            descr_header,
            descr_list,
            list,
            filter,
            task_item: read_task_item(items, colors)?,
            objective_item: read_objective_item(items, colors, animations)?,
            article_item: read_article_item(articles, colors)?,
        })
    }

    /// Every texture id the tab draws besides the items' pictures and the
    /// statics' textures (paths), and its string keys, for checks.
    pub fn references(&self) -> (Vec<String>, Vec<String>) {
        let mut textures = Vec::new();
        let mut strings = Vec::new();
        for f in [&self.left_frame, &self.descr_frame] {
            if let Some(base) = &f.base {
                textures.extend(
                    ["lt", "t", "rt", "l", "back", "r", "lb", "b", "rb"]
                        .map(|p| format!("{base}_{p}")),
                );
            }
        }
        for l in [&self.header, &self.descr_header] {
            if let Some(base) = &l.base {
                textures.extend(["b", "back", "e"].map(|p| format!("{base}_{p}")));
            }
            let key = l
                .title
                .as_ref()
                .and_then(|t| t.desc.text.as_ref()?.key.clone());
            strings.extend(key);
        }
        for l in [&self.list, &self.descr_list] {
            let p = &l.profile;
            textures.extend([&p.up, &p.down, &p.track, &p.thumb].map(|t| t.clone()));
        }
        for b in &self.filter {
            strings.extend(b.desc.text.as_ref().and_then(|t| t.key.clone()));
            strings.extend(b.hint.clone());
        }
        for base in [super::SHOW_TEXT, super::SHOW_MAP] {
            textures.extend(["e", "t", "h"].map(|l| format!("{base}_{l}")));
        }
        let o = &self.objective_item;
        if let Some(base) = &o.show_descr.base {
            textures.extend(["e", "t", "h"].map(|l| format!("{base}_{l}")));
        }
        textures.extend(o.active_image.texture.iter().map(|t| t.name.clone()));
        textures.extend(super::STATE_TEXTURES.map(str::to_owned));
        strings.extend(self.task_item.switch.hint.clone());
        strings.extend(o.show_descr.hint.clone());
        strings.extend(super::REMAINING_KEYS.map(str::to_owned));
        textures.sort();
        textures.dedup();
        strings.sort();
        strings.dedup();
        (textures, strings)
    }
}

fn read_task_item(doc: &Document, colors: &ColorDefs) -> io::Result<TaskItemDesc> {
    let read = |p: &str| StaticDesc::read(require(doc, &format!("task_root_item{p}"), 0)?, colors);
    Ok(TaskItemDesc {
        width: read("")?.window.width,
        image: read(":image")?,
        caption: read(":caption")?,
        caption_time: read(":caption_time")?,
        rem_time: read(":rem_time")?,
        switch: ButtonDesc::read(
            require(doc, "task_root_item:switch_description_btn", 0)?,
            colors,
        )?,
    })
}

fn read_objective_item(
    doc: &Document,
    colors: &ColorDefs,
    animations: &ColourAnimations,
) -> io::Result<ObjectiveItemDesc> {
    let path = |p: &str| format!("task_sub_item{p}");
    let read = |p: &str| StaticDesc::read(require(doc, &path(p), 0)?, colors);
    let active = require(doc, &path(":active_objecttive_image"), 0)?;
    let active_animation = active
        .attr("light_anim")
        .and_then(|name| animations.find(&crate::data::encode(name)))
        .map(|i| Animation {
            entry: animations.entries[i].clone(),
            cyclic: flag_attr(active, "la_cyclic", true),
            text: flag_attr(active, "la_text", true),
            alpha: flag_attr(active, "la_alpha", false),
        });
    // 3.4: a colour element's `color`, else `r`, `g`, `b` (default 0) and
    // `a` (default 255).
    let color = |name: &str| -> io::Result<Color> {
        let e = require(doc, &path(&format!(":description:text_colors:{name}")), 0)?;
        Ok(read_color(e, colors, 0))
    };
    Ok(ObjectiveItemDesc {
        width: read("")?.window.width,
        state_image: read(":state_image")?,
        description: read(":description")?,
        active_image: StaticDesc::read(active, colors)?,
        active_animation,
        active_on_texture: flag_attr(active, "la_texture", true),
        show_descr: ButtonDesc::read(require(doc, &path(":show_descr_btn"), 0)?, colors)?,
        colors: [color("active")?, color("failed")?, color("accomplished")?],
    })
}

fn read_article_item(doc: &Document, colors: &ColorDefs) -> io::Result<ArticleItemDesc> {
    let read =
        |p: &str| StaticDesc::read(require(doc, &format!("{ARTICLE_ELEMENT}{p}"), 0)?, colors);
    Ok(ArticleItemDesc {
        width: read("")?.window.width,
        image: read(":image")?,
        text: read(":text_cont")?,
    })
}
