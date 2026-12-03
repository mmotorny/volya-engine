// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The trade window's item panel (docs/behavior/trade-item-panel.md, cited
//! by section; TR-3): read from `trade_item.xml` (`trade_item_16.xml` on
//! wide screens) into `desc_static` (1, 2, 8), filled with the selected
//! item (3.2): its name, weight, condition bar (3.4) and `descr_list` with
//! the weapon block (4), the artefact block (5) and the description (3.5);
//! drawn only while it holds an item (3.1).
//!
//! The price in `static_cost` (3.3) is the window's to write
//! ([`ItemPanel::set_cost`]).
//!
//! **What waits for other systems**: scrolling `descr_list` (#1942).

use std::io;

use crate::core::character::inventory::InventoryItem;
use crate::core::ui::load_ui_file;
use crate::core::vfs::Vfs;
use crate::data::{GameData, encode};
use crate::draw::{Ctx, pixels};
use crate::inventory_screen::layout::BarDesc;
use crate::inventory_screen::{Bar, draw_bar, read_text, section_float, section_text};
use crate::pda_window::layout::Placed;
use crate::scene::Scene;
use volya_engine_formats::text::font::UiFont;
use volya_engine_formats::text::layout::TextBox;
use volya_engine_formats::ui::layout::{HAlign, Rect, ScrollListDesc, StaticDesc, VAlign};
use volya_engine_formats::ui::options::ScrollBarProfile;
use volya_engine_formats::ui::{Color, ColorDefs, Resolution};
use volya_engine_formats::xml::{Document, Element};

/// The panel's layout file (1).
pub const PANEL_FILE: &str = "trade_item.xml";
/// The weapon test's key and the sections it leaves out (conventions,
/// `EP` 2.5).
const WEAPON_KEY: &str = "fire_dispersion_base";
const NOT_WEAPONS: [&str; 3] = ["wpn_addon_silencer", "wpn_binoc", "mp_wpn_binoc"];
/// The artefact block's key (3.5 item 2).
const ARTEFACT_KEY: &str = "af_actor_properties";
/// The section naming the absorption section (5).
const ABSORPTION: &str = "hit_absorbation_sect";
/// `[actor_condition]`, holding the divisors (5).
const ACTOR_CONDITION: &str = "actor_condition";

/// Where an artefact line's value comes from (5).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Source {
    /// The item section, divided by this `[actor_condition]` key.
    Item(&'static str),
    /// The absorption section.
    Absorption,
}

/// The 14 lines of 5, in order: key, value source, caption.
pub(crate) const LINES: [(&str, Source, &str); 14] = [
    (
        "health_restore_speed",
        Source::Item("satiety_health_v"),
        "ui_inv_health",
    ),
    (
        "radiation_restore_speed",
        Source::Item("radiation_v"),
        "ui_inv_radiation",
    ),
    (
        "satiety_restore_speed",
        Source::Item("satiety_v"),
        "ui_inv_satiety",
    ),
    (
        "power_restore_speed",
        Source::Item("satiety_power_v"),
        "ui_inv_power",
    ),
    (
        "bleeding_restore_speed",
        Source::Item("wound_incarnation_v"),
        "ui_inv_bleeding",
    ),
    (
        "burn_immunity",
        Source::Absorption,
        "ui_inv_outfit_burn_protection",
    ),
    (
        "strike_immunity",
        Source::Absorption,
        "ui_inv_outfit_strike_protection",
    ),
    (
        "shock_immunity",
        Source::Absorption,
        "ui_inv_outfit_shock_protection",
    ),
    (
        "wound_immunity",
        Source::Absorption,
        "ui_inv_outfit_wound_protection",
    ),
    (
        "radiation_immunity",
        Source::Absorption,
        "ui_inv_outfit_radiation_protection",
    ),
    (
        "telepatic_immunity",
        Source::Absorption,
        "ui_inv_outfit_telepatic_protection",
    ),
    (
        "chemical_burn_immunity",
        Source::Absorption,
        "ui_inv_outfit_chemical_burn_protection",
    ),
    (
        "explosion_immunity",
        Source::Absorption,
        "ui_inv_outfit_explosion_protection",
    ),
    (
        "fire_wound_immunity",
        Source::Absorption,
        "ui_inv_outfit_fire_wound_protection",
    ),
];

/// The weapon block's parts in attachment order (4): the captions, then
/// the bars, each list accuracy, damage, handling, rate of fire.
const WEAPON_PARTS: [&str; 4] = ["accuracy", "damage", "handling", "rpm"];

fn invalid(m: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, m.into())
}

/// A bar of the weapon block (4): its bar and its `background` child,
/// drawn first and unclipped.
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponBar {
    pub bar: BarDesc,
    pub background: Option<StaticDesc>,
}

/// The weapon block (4), its parts relative to the block's top-left.
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponLayout {
    /// (0, 0) and the block's size, as read.
    pub size: (f32, f32),
    /// In [`WEAPON_PARTS`] order.
    pub captions: [Placed; 4],
    pub bars: [WeaponBar; 4],
}

/// The artefact block (5): its lines in [`LINES`] order, each relative to
/// the block.
#[derive(Clone, Debug, PartialEq)]
pub struct ArtefactLayout {
    pub width: f32,
    pub lines: Vec<Placed>,
}

/// `descr_list` (3.5): its view at its absolute rectangle, its font and
/// colour.
#[derive(Clone, Debug, PartialEq)]
pub struct DescrList {
    pub desc: ScrollListDesc,
    pub rect: Rect,
    pub font: UiFont,
    pub color: Color,
}

/// What the panel reads (1, 2), at absolute rectangles.
#[derive(Clone, Debug, PartialEq)]
pub struct PanelLayout {
    /// The panel: `desc_static`'s rectangle, or `main_frame`'s.
    pub rect: Rect,
    pub name: Option<Placed>,
    pub weight: Option<Placed>,
    pub cost: Option<Placed>,
    pub condition: Option<Placed>,
    pub condition_bar: Option<BarDesc>,
    pub descr: Option<DescrList>,
    pub weapon: Option<WeaponLayout>,
    pub artefact: Option<ArtefactLayout>,
    /// The `auto_static` children of `auto`.
    pub captions: Vec<Placed>,
    /// `descr_list`'s scroll bar, `scroll_bar.xml`'s profile.
    pub scroll: ScrollBarProfile,
}

fn placed(e: &Element, colors: &ColorDefs, at: (f32, f32)) -> io::Result<Placed> {
    let desc = StaticDesc::read(e, colors)?;
    let rect = desc.window.absolute(at.0, at.1);
    Ok(Placed { desc, rect })
}

impl PanelLayout {
    /// Loads the panel's file with the `_16` rule (1); a missing file is an
    /// error, as the original's "xml file not found".
    pub fn load(
        tree: &dyn Vfs,
        data: &GameData,
        resolution: Resolution,
        description: Rect,
    ) -> io::Result<Self> {
        let doc = load_ui_file(tree, &data.aliases, PANEL_FILE, resolution)?;
        let scroll = load_ui_file(tree, &data.aliases, "scroll_bar.xml", resolution)?;
        Self::read(&doc, &scroll, &data.colors, description)
    }

    /// Reads the parts the file has, in the reader's order (1), the panel
    /// attached to `description` (`desc_static`'s absolute rectangle) at
    /// (0, 0) with its size.
    pub fn read(
        doc: &Document,
        scroll: &Document,
        colors: &ColorDefs,
        description: Rect,
    ) -> io::Result<Self> {
        let mut rect = Rect::new(
            description.x,
            description.y,
            description.width,
            description.height,
        );
        if let Some(frame) = doc.find("main_frame", 0) {
            rect = StaticDesc::read(frame, colors)?
                .window
                .absolute(description.x, description.y);
        }
        let at = (rect.x, rect.y);
        let part = |name: &str| -> io::Result<Option<Placed>> {
            doc.find(name, 0).map(|e| placed(e, colors, at)).transpose()
        };
        let name = part("static_name")?;
        let weight = part("static_weight")?;
        let cost = part("static_cost")?;
        let condition = part("static_condition")?;
        let condition_bar = (doc.find("condition_progress", 0))
            .map(|e| BarDesc::read(e, colors, at))
            .transpose()?;
        let (mut descr, mut weapon, mut artefact) = (None, None, None);
        if let Some(e) = doc.find("descr_list", 0) {
            let desc = ScrollListDesc::read(e, colors)?;
            let list_rect = desc.window.absolute(at.0, at.1);
            let font = desc.window.font.as_ref();
            descr = Some(DescrList {
                rect: list_rect,
                font: font.and_then(|f| f.font).unwrap_or(UiFont::DEFAULT),
                color: font.map_or(Color::WHITE, |f| f.color),
                desc,
            });
            weapon = doc
                .find("wpn_params", 0)
                .map(|e| read_weapon(doc, e, colors))
                .transpose()?;
            artefact = doc
                .find("af_params", 0)
                .map(|e| read_artefact(doc, e, colors))
                .transpose()?;
        }
        let mut captions = Vec::new();
        if let Some(auto) = doc.find("auto", 0) {
            for e in auto.children_named("auto_static") {
                captions.push(placed(e, colors, at)?);
            }
        }
        Ok(Self {
            rect,
            name,
            weight,
            cost,
            condition,
            condition_bar,
            descr,
            weapon,
            artefact,
            captions,
            scroll: ScrollBarProfile::read(scroll, "default")?,
        })
    }
}

/// 4: the block and its eight parts; every bar's range 0–100.
fn read_weapon(doc: &Document, e: &Element, colors: &ColorDefs) -> io::Result<WeaponLayout> {
    let size = StaticDesc::read(e, colors)?.window;
    let find = |name: String| {
        doc.find(&format!("wpn_params:{name}"), 0)
            .ok_or_else(|| invalid(format!("wpn_params has no {name}")))
    };
    let mut captions = Vec::new();
    for p in WEAPON_PARTS {
        captions.push(placed(find(format!("cap_{p}"))?, colors, (0.0, 0.0))?);
    }
    let mut bars = Vec::new();
    for p in WEAPON_PARTS {
        let e = find(format!("progress_{p}"))?;
        let mut bar = BarDesc::read(e, colors, (0.0, 0.0))?;
        (bar.min, bar.max) = (0.0, 100.0);
        let background = (e.child("background"))
            .map(|b| StaticDesc::read(b, colors))
            .transpose()?;
        bars.push(WeaponBar { bar, background });
    }
    Ok(WeaponLayout {
        size: (size.width, size.height),
        captions: captions.try_into().map_err(|_| invalid("wpn_params"))?,
        bars: bars.try_into().map_err(|_| invalid("wpn_params"))?,
    })
}

/// 5: the block's width and its 14 line statics.
fn read_artefact(doc: &Document, e: &Element, colors: &ColorDefs) -> io::Result<ArtefactLayout> {
    let width = StaticDesc::read(e, colors)?.window.width;
    let lines = LINES
        .iter()
        .map(|(key, ..)| {
            let name = format!("af_params:static_{key}");
            let e = doc
                .find(&name, 0)
                .ok_or_else(|| invalid(format!("{name} not found")))?;
            placed(e, colors, (0.0, 0.0))
        })
        .collect::<io::Result<Vec<_>>>()?;
    Ok(ArtefactLayout { width, lines })
}

/// Whether the item passes the weapon test (conventions).
pub fn is_weapon(data: &GameData, section: &str) -> bool {
    data.system.get(section, WEAPON_KEY).is_some() && !NOT_WEAPONS.contains(&section)
}

/// The artefact block's shown lines (5), each with its line index and
/// text; empty for an item without `af_actor_properties`. A missing value
/// is fatal (believed, `ltx-config`).
pub fn artefact_lines(data: &GameData, section: &str) -> io::Result<Vec<(usize, String)>> {
    if data.system.get(section, ARTEFACT_KEY).is_none() {
        return Ok(Vec::new());
    }
    let mut absorption: Option<String> = None;
    let mut out = Vec::new();
    for (k, (key, source, caption)) in LINES.iter().enumerate() {
        let mut n = match *source {
            Source::Item(divisor) => {
                let v = section_float(data, section, key)?;
                if v.abs() < 0.000_000_1 {
                    continue;
                }
                v / section_float(data, ACTOR_CONDITION, divisor)? * 100.0
            }
            Source::Absorption => {
                let a = match &absorption {
                    Some(a) => a.clone(),
                    None => {
                        let a = read_text(data, section, ABSORPTION)?.to_owned();
                        absorption = Some(a.clone());
                        a
                    }
                };
                let v = section_float(data, &a, key)?;
                if (v - 1.0).abs() < 0.000_01 {
                    continue;
                }
                (1.0 - v) * 100.0
            }
        };
        // Keys 2 and 4 (indices 1 and 3): × 0.01, no unit.
        let unit = if k == 1 || k == 3 {
            n *= 0.01;
            ""
        } else {
            "%"
        };
        let good = match k {
            4 => {
                n = -n;
                n <= 0.0
            }
            1 => n <= 0.0,
            _ => n > 0.0,
        };
        let code = if good { "%c[green]" } else { "%c[red]" };
        let text = format!("{} {code} {n:+.0} {unit}", data.strings.get(caption));
        out.push((k, text));
    }
    Ok(out)
}

/// What the panel holds once given an item (3.2).
#[derive(Clone, Debug, PartialEq)]
struct Filled {
    item: u16,
    name: String,
    weight: String,
    cost: String,
    /// The condition bar's value (3.4).
    condition: f32,
    /// The weapon block's bar values in [`WEAPON_PARTS`] order, for a
    /// weapon (4).
    weapon: Option<[f32; 4]>,
    /// The artefact block's shown lines (5).
    artefact: Vec<(usize, String)>,
    description: String,
}

/// The panel: what it was last given and its bars' drawn values.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ItemPanel {
    filled: Option<Filled>,
    condition: Bar,
    weapon: [Bar; 4],
}

impl ItemPanel {
    /// The item the panel holds.
    pub fn item(&self) -> Option<u16> {
        self.filled.as_ref().map(|f| f.item)
    }

    /// Given no item (3.2): not drawn (3.1); nothing else changes.
    pub fn clear(&mut self) {
        self.filled = None;
    }

    /// Given `item` (3.2), in order: name, weight, cost, condition bar,
    /// `descr_list`. `weapon` gives a weapon's four parameters for its
    /// section (`EP` 2.5: rate of fire, accuracy, damage, handling).
    /// `inv_name` is read, so a missing one is fatal (`inv` 4.6).
    pub fn fill(
        &mut self,
        data: &GameData,
        item: &InventoryItem,
        weapon: &mut dyn FnMut(&str) -> io::Result<[f32; 4]>,
    ) -> io::Result<()> {
        let section = &item.config.section;
        let name = data
            .strings
            .get(read_text(data, section, "inv_name")?)
            .to_owned();
        let weight = format!("{:3.2} kg", item.config.inv_weight);
        // 3.3: the panel's own `cost` text is replaced at once by the
        // window's price ([`Self::set_cost`]), so it never shows.
        let cost = String::new();
        let condition = (item.condition * 100.0 + 1.0 - 0.000_01).clamp(0.0, 100.0);
        let weapon = if is_weapon(data, section) {
            let [rpm, accuracy, damage, handling] = weapon(section)?;
            Some([accuracy, damage, handling, rpm].map(|v| v.clamp(0.0, 100.0)))
        } else {
            None
        };
        let artefact = artefact_lines(data, section)?;
        let description = section_text(data, section, "description")
            .map_or(String::new(), |k| data.strings.get(k).to_owned());
        self.filled = Some(Filled {
            item: item.id,
            name,
            weight,
            cost,
            condition,
            weapon,
            artefact,
            description,
        });
        Ok(())
    }

    /// `static_cost`'s text (3.3): the window's "*n* RU".
    pub fn set_cost(&mut self, text: String) {
        if let Some(f) = &mut self.filled {
            f.cost = text;
        }
    }

    /// The bars after `dt` seconds (3.4, 4): toward their values while
    /// drawn, jumping when not drawn the frame before.
    pub fn update(&mut self, layout: &PanelLayout, dt: f32) {
        let Some(f) = &self.filled else {
            self.condition = Bar::default();
            self.weapon = Default::default();
            return;
        };
        if let Some(d) = &layout.condition_bar {
            self.condition.set(d, f.condition, dt);
        }
        match (&layout.weapon, f.weapon) {
            (Some(w), Some(values)) => {
                for (i, v) in values.into_iter().enumerate() {
                    self.weapon[i].set(&w.bars[i].bar, v, dt);
                }
            }
            _ => self.weapon = Default::default(),
        }
    }

    /// The description's width (3.5): the list's less its idents, less
    /// the scroll bar's when the blocks above already overflow it.
    fn description_width(&self, layout: &PanelLayout, list: &DescrList) -> f32 {
        let blocks = self.blocks_height(layout);
        let d = &list.desc;
        // TODO(#1937): a description that itself makes the content overflow
        // is disputed; it keeps the full width here.
        let bar = if d.always_show_scroll || blocks > list.rect.height {
            layout.scroll.width
        } else {
            0.0
        };
        list.rect.width - bar - d.right_ident - d.left_ident
    }

    /// The weapon and artefact blocks' heights together (3.5).
    fn blocks_height(&self, layout: &PanelLayout) -> f32 {
        let Some(f) = &self.filled else { return 0.0 };
        let mut h = 0.0;
        if let (Some(w), Some(_)) = (&layout.weapon, f.weapon) {
            h += w.size.1;
        }
        if let Some(a) = &layout.artefact {
            h += f
                .artefact
                .iter()
                .map(|&(k, _)| a.lines[k].desc.window.height)
                .sum::<f32>();
        }
        h
    }

    /// Draws the panel while it holds an item (3.1): its parts in reading
    /// order, then the captions of `auto`.
    pub fn draw(&self, ctx: &mut Ctx, s: &mut Scene, layout: &PanelLayout) -> io::Result<()> {
        let Some(f) = &self.filled else {
            return Ok(());
        };
        let text = |ctx: &mut Ctx, s: &mut Scene, layer: &str, p: &Option<Placed>, t: &str| match p
        {
            Some(p) => crate::talk_window::draw_static(ctx, s, layer, p, Some(t), None),
            None => Ok(()),
        };
        text(ctx, s, "trade panel name", &layout.name, &f.name)?;
        text(ctx, s, "trade panel weight", &layout.weight, &f.weight)?;
        text(ctx, s, "trade panel cost", &layout.cost, &f.cost)?;
        if let Some(p) = &layout.condition {
            crate::talk_window::draw_static(ctx, s, "trade panel condition", p, None, None)?;
        }
        if let Some(d) = &layout.condition_bar {
            draw_bar(
                ctx,
                s,
                "trade panel condition_progress",
                d,
                self.condition.drawn,
            )?;
        }
        if let Some(list) = &layout.descr {
            self.draw_descr(ctx, s, layout, list, f)?;
        }
        for (i, c) in layout.captions.iter().enumerate() {
            let layer = format!("trade panel caption {i}");
            crate::talk_window::draw_static(ctx, s, &layer, c, None, None)?;
        }
        Ok(())
    }

    /// `descr_list` (3.5; ui-layout.md 9.1): the blocks and the
    /// description stacked from the top at x `right_ident`, clipped to the
    /// view; its scroll bar while the content is taller.
    fn draw_descr(
        &self,
        ctx: &mut Ctx,
        s: &mut Scene,
        layout: &PanelLayout,
        list: &DescrList,
        f: &Filled,
    ) -> io::Result<()> {
        let d = &list.desc;
        let r = list.rect;
        let start = s.sprites.len();
        let x = r.x + d.right_ident;
        let mut y = r.y + d.top_indent + d.vert_interval;
        let mut content = d.top_indent + d.bottom_indent;
        if let (Some(w), Some(_)) = (&layout.weapon, f.weapon) {
            for (i, c) in w.captions.iter().enumerate() {
                let p = Placed {
                    desc: c.desc.clone(),
                    rect: Rect::new(x + c.rect.x, y + c.rect.y, c.rect.width, c.rect.height),
                };
                let layer = format!("trade panel weapon caption {i}");
                crate::talk_window::draw_static(ctx, s, &layer, &p, None, None)?;
            }
            for (i, b) in w.bars.iter().enumerate() {
                let mut bar = b.bar.clone();
                bar.rect.x += x;
                bar.rect.y += y;
                if let Some(bg) = &b.background {
                    let layer = format!("trade panel weapon background {i}");
                    ctx.picture(s, &layer, bg, bar.rect, 0.0, 0, false, None)?;
                }
                let layer = format!("trade panel weapon bar {i}");
                draw_bar(ctx, s, &layer, &bar, self.weapon[i].drawn)?;
            }
            y += w.size.1 + d.vert_interval;
            content += w.size.1 + d.vert_interval;
        }
        if let Some(a) = &layout.artefact {
            let mut h = 0.0;
            for (k, t) in &f.artefact {
                let l = &a.lines[*k];
                let p = Placed {
                    desc: l.desc.clone(),
                    rect: Rect::new(x + l.rect.x, y + h, l.rect.width, l.rect.height),
                };
                let layer = format!("trade panel artefact line {k}");
                crate::talk_window::draw_static(ctx, s, &layer, &p, Some(t), None)?;
                h += l.desc.window.height;
            }
            if !f.artefact.is_empty() {
                y += h + d.vert_interval;
                content += h + d.vert_interval;
            }
        }
        if !f.description.is_empty() {
            let width = self.description_width(layout, list);
            let bytes = encode(&f.description);
            let b = TextBox {
                rect: Rect::new(x, y, width, 10_000.0),
                offset: (0.0, 0.0),
                align: HAlign::Left,
                vert_align: VAlign::Top,
                complex: true,
                color: list.color,
                line_gap: 0.0,
            };
            content += text_height(ctx, &bytes, &b, list.font)? + d.vert_interval;
            ctx.text(s, "trade panel description", &bytes, &b, list.font)?;
        }
        let view = Rect::new(
            r.x,
            r.y + d.top_indent,
            r.width,
            r.height - d.top_indent - d.bottom_indent,
        );
        s.clip_from(start, pixels(view, ctx.scale()));
        // TODO(#1942): scrolling it; the bar stays at the top.
        if d.always_show_scroll || content > r.height {
            let p = &layout.scroll;
            let bar = crate::options::widgets::ScrollBar::new(content, r.height, p.width);
            let br = Rect::new(r.x + r.width - p.width, r.y, p.width, r.height);
            ctx.scroll_bar(s, "trade panel descr_list bar", p, &bar, br)?;
        }
        Ok(())
    }

    /// What tests observe.
    pub fn state(&self) -> Option<PanelState> {
        self.filled.as_ref().map(|f| PanelState {
            item: f.item,
            name: f.name.clone(),
            weight: f.weight.clone(),
            cost: f.cost.clone(),
            condition: f.condition,
            weapon: f.weapon,
            artefact: f.artefact.iter().map(|(_, t)| t.clone()).collect(),
            description: f.description.clone(),
        })
    }
}

/// A complex text's height in box `b` (ui-layout.md 7.4): its lines at
/// the font's line height.
fn text_height(ctx: &mut Ctx, text: &[u8], b: &TextBox, font: UiFont) -> io::Result<f32> {
    let fonts = (ctx.assets).fonts(ctx.tree, ctx.data, ctx.resolution.height)?;
    let font = fonts.get(font);
    let laid = volya_engine_formats::text::layout::layout_text_on_surface(
        font,
        text,
        b,
        ctx.surface,
        &ctx.data.colors,
    )
    .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    Ok(laid.lines as f32 * font.line_height() / ctx.surface.scale().1)
}

/// The panel as tests see it.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct PanelState {
    pub item: u16,
    pub name: String,
    pub weight: String,
    pub cost: String,
    pub condition: f32,
    pub weapon: Option<[f32; 4]>,
    pub artefact: Vec<String>,
    pub description: String,
}
