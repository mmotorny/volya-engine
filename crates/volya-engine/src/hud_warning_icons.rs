// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The HUD's warning column (docs/behavior/hud-warning-icons.md, cited by
//! section): the condition icons at the right edge of the in-level HUD,
//! child 7 of the main window (hud-visibility.md 2.4). Which value drives
//! which icon (4.1), the thresholds of `[main_ingame_indicators_thresholds]`
//! (2) and the colour each gives (4.2), when the icons are updated (3), and
//! the column's layout and drawing (5).
//!
//! In single play the artefact icon is never read (1.2), and the
//! invulnerability icon is off once the client game holds the server's game
//! state (4.3), which ours does from the start: the app passes `false`.

use std::io;

use crate::core::character::CharacterState;
use crate::core::config::Config;
use crate::core::ui::load_ui_file;
use crate::draw::{Ctx, pixels};
use crate::scene::Scene;
use volya_engine_formats::ltx::value;
use volya_engine_formats::ui::layout::{Rect, ScrollListDesc, StaticDesc, require};
use volya_engine_formats::ui::{Color, ColorDefs, Resolution};
use volya_engine_formats::xml::Document;

/// The layout file (1.1, 1.2; `_16` at wide resolutions, ui-layout.md 1.1).
pub const FILE: &str = "maingame.xml";
/// The column's element (1.1).
pub const COLUMN: &str = "icons_scroll_view";
/// The thresholds' section of `system.ltx` (2).
pub const SECTION: &str = "main_ingame_indicators_thresholds";
/// The icons' sprites' layer.
pub const LAYER: &str = "hud warning icons";

/// The colour of an icon with no threshold (4.2 step 2).
pub const NO_THRESHOLD: Color = Color::rgba(255, 255, 255, 0);
/// The invulnerability icon's colour while on (4.3).
pub const WHITE: Color = Color::rgba(255, 255, 255, 255);

/// An icon read in single play (1.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Weapon,
    Radiation,
    Bleeding,
    Hunger,
    PsyHealth,
    Invulnerability,
}

impl Icon {
    /// The measured icons in their update order (3 step 4).
    pub const MEASURED: [Icon; 5] = [
        Icon::Weapon,
        Icon::Radiation,
        Icon::Bleeding,
        Icon::Hunger,
        Icon::PsyHealth,
    ];
    /// Every icon read in single play (1.2).
    pub const ALL: [Icon; 6] = [
        Icon::Weapon,
        Icon::Radiation,
        Icon::Bleeding,
        Icon::Hunger,
        Icon::PsyHealth,
        Icon::Invulnerability,
    ];

    /// Its static of the layout file (1.2).
    pub fn static_name(self) -> &'static str {
        match self {
            Icon::Weapon => "weapon_jammed_static",
            Icon::Radiation => "radiation_static",
            Icon::Bleeding => "wound_static",
            Icon::Hunger => "starvation_static",
            Icon::PsyHealth => "psy_health_static",
            Icon::Invulnerability => "invincible_static",
        }
    }

    /// Its key of the thresholds' section (2); the invulnerability icon
    /// has none.
    pub fn key(self) -> Option<&'static str> {
        Some(match self {
            Icon::Weapon => "jammed",
            Icon::Radiation => "radiation",
            Icon::Bleeding => "wounds",
            Icon::Hunger => "starvation",
            Icon::PsyHealth => "fatigue",
            Icon::Invulnerability => return None,
        })
    }

    fn index(self) -> usize {
        Self::ALL.iter().position(|&i| i == self).expect("listed")
    }
}

/// The five measured icons' threshold lists (2), in [`Icon::MEASURED`]
/// order.
#[derive(Clone, Debug, PartialEq)]
pub struct Thresholds(pub [Vec<f32>; 5]);

impl Thresholds {
    /// Read from `system` when the main window is made (2): a missing key
    /// is a configuration read error.
    pub fn read(system: &Config) -> io::Result<Self> {
        let list = |icon: Icon| {
            let key = icon.key().expect("a measured icon");
            let text = system.get(SECTION, key).flatten().ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("[{SECTION}] {key} is missing"),
                )
            })?;
            parse(text).map_err(|e| io::Error::new(e.kind(), format!("[{SECTION}] {key}: {e}")))
        };
        let [a, b, c, d, e] = Icon::MEASURED.map(list);
        Ok(Self([a?, b?, c?, d?, e?]))
    }

    /// The list of measured icon `icon`.
    pub fn of(&self, icon: Icon) -> &[f32] {
        &self.0[icon.index()]
    }
}

/// A threshold list (2): the value split at commas, each item trimmed and
/// read as a number (C `%f`), in the file's order. An item that is no
/// number leaves the read value unspecified: an error here (unestablished).
pub fn parse(value_text: &str) -> io::Result<Vec<f32>> {
    value::list(value_text)
        .map(|item| {
            let item = item.trim();
            value::scan_double(item)
                .map(|(v, _)| v as f32)
                .ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!("unestablished: {item:?} is no number"),
                    )
                })
        })
        .collect()
}

/// 4.2 step 1: the threshold value `v` reaches in `list`: from the last
/// item to the first, the first equal to `v`; else, again from the last,
/// the first below it; `None` when neither finds one.
pub fn threshold(v: f32, list: &[f32]) -> Option<f32> {
    let from_last = || list.iter().rev().copied();
    from_last()
        .find(|&t| t == v)
        .or_else(|| from_last().find(|&t| t < v))
}

/// 4.2 step 3: the colour of threshold `t` of `list` (one of its items):
/// *f* = ((*t* − first) / (last − first)) × 2 in f32, green the integer
/// part of 255 × (2 − *f*), red that of 255 × *f*, each capped at 255,
/// blue 0, opaque. An *f* outside 0 … 2 (a list whose chosen threshold
/// lies below its first item or beyond its last, or with first = last) is
/// unestablished (4.2's dispute, section 7): an error.
pub fn colour(t: f32, list: &[f32]) -> io::Result<Color> {
    let (Some(&first), Some(&last)) = (list.first(), list.last()) else {
        return Err(io::Error::other("an empty threshold list has no threshold"));
    };
    let f = ((t - first) / (last - first)) * 2.0;
    if !(0.0..=2.0).contains(&f) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("unestablished: the colour of threshold {t} of {list:?}"),
        ));
    }
    // Computed on the x87 unit; for the shipped lists every result is the
    // same in single and extended precision (4.2): here in double.
    let channel = |x: f64| (x.trunc() as u32).min(255) as u8;
    let f = f64::from(f);
    let (green, red) = (channel(255.0 * (2.0 - f)), channel(255.0 * f));
    Ok(Color::rgba(red, green, 0, 255))
}

/// 4.1: the measured icons' values *v* for the player `character`, in
/// [`Icon::MEASURED`] order: 1 − the condition of the weapon in the hands
/// (every weapon class, 0 when the hands hold no weapon), the radiation,
/// the total bleeding, 1 − the satiety and 1 − the psy health.
pub fn values(character: &CharacterState) -> [f32; 5] {
    let inventory = &character.inventory;
    let weapon = (inventory.in_hands())
        .and_then(|id| inventory.item(id))
        .filter(|item| item.weapon.is_some())
        .map_or(0.0, |item| 1.0 - item.condition);
    let c = &character.conditions;
    [
        weapon,
        c.radiation,
        c.total_bleeding(),
        1.0 - c.satiety,
        1.0 - c.psy_health,
    ]
}

/// The column's state (3, 4, 5): the icons shown, in the order they were
/// appended, and each icon's texture colour.
#[derive(Clone, Debug, PartialEq)]
pub struct Column {
    thresholds: Thresholds,
    shown: Vec<Icon>,
    colours: [Color; 6],
}

impl Column {
    /// Made with the main window: every icon hidden, every texture colour
    /// white (1.2, 3).
    pub fn new(thresholds: Thresholds) -> Self {
        Self {
            thresholds,
            shown: Vec::new(),
            colours: [WHITE; 6],
        }
    }

    /// The icons shown, first appended first (5).
    pub fn shown(&self) -> &[Icon] {
        &self.shown
    }

    /// The texture colour of `icon`.
    pub fn colour(&self, icon: Icon) -> Color {
        self.colours[icon.index()]
    }

    /// One update of the main window that found the player the current
    /// view object, at the device's frame number `frame` (3): nothing
    /// unless `frame` is a multiple of 5; at multiples of 30 first the
    /// invulnerability icon, on when `invulnerable` (4.3); then the
    /// measured icons with `values` ([`values`]) in their order (4.2).
    pub fn update(&mut self, frame: u64, values: [f32; 5], invulnerable: bool) -> io::Result<()> {
        if !frame.is_multiple_of(5) {
            return Ok(());
        }
        if frame.is_multiple_of(30) {
            let icon = Icon::Invulnerability;
            if invulnerable {
                self.colours[icon.index()] = WHITE;
                self.show(icon);
            } else {
                self.hide(icon);
            }
        }
        for (icon, v) in Icon::MEASURED.into_iter().zip(values) {
            let list = self.thresholds.of(icon);
            match threshold(v, list) {
                None => {
                    self.colours[icon.index()] = NO_THRESHOLD;
                    self.hide(icon);
                }
                Some(t) => {
                    self.colours[icon.index()] = colour(t, list)?;
                    self.show(icon);
                }
            }
        }
        Ok(())
    }

    /// A hidden icon is appended at the end and shown (5).
    fn show(&mut self, icon: Icon) {
        if !self.shown.contains(&icon) {
            self.shown.push(icon);
        }
    }

    /// A shown icon is taken out, the others closing up (5).
    fn hide(&mut self, icon: Icon) {
        self.shown.retain(|&i| i != icon);
    }
}

/// The column's layout (1.1, 1.2): the scroll list and the icons' statics.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub list: ScrollListDesc,
    /// In [`Icon::ALL`] order.
    pub icons: [StaticDesc; 6],
}

impl Layout {
    /// Read for `resolution` (`maingame_16.xml` when wide).
    pub fn load(ctx: &Ctx, resolution: Resolution) -> io::Result<Self> {
        let doc = load_ui_file(ctx.tree, &ctx.data.aliases, FILE, resolution)?;
        Self::read(&doc, &ctx.data.colors)
    }

    pub fn read(doc: &Document, colors: &ColorDefs) -> io::Result<Self> {
        let list = ScrollListDesc::read(require(doc, COLUMN, 0)?, colors)?;
        let [a, b, c, d, e, f] =
            Icon::ALL.map(|i| StaticDesc::read(require(doc, i.static_name(), 0)?, colors));
        Ok(Self {
            list,
            icons: [a?, b?, c?, d?, e?, f?],
        })
    }

    /// The column's rectangle in UI space: the main window covers it all
    /// from (0, 0) (1.1).
    pub fn rect(&self) -> Rect {
        self.list.window.absolute(0.0, 0.0)
    }

    /// 5: each shown icon's rectangle in UI space, in list order: the
    /// scroll list's layout of their heights (ui-layout.md 9.1), the
    /// statics' own `x` and `y` replaced by it.
    pub fn places(&self, shown: &[Icon]) -> Vec<(Icon, Rect)> {
        let heights: Vec<f32> = (shown.iter())
            .map(|&i| self.icons[i.index()].window.height)
            .collect();
        let (positions, _) = self.list.layout(&heights);
        let r = self.rect();
        (shown.iter().zip(positions))
            .map(|(&icon, (x, y))| {
                let w = &self.icons[icon.index()].window;
                (icon, Rect::new(r.x + x, r.y + y, w.width, w.height))
            })
            .collect()
    }

    /// 5: the shown icons of `column`, each its static's picture in its
    /// texture colour, clipped to the column's rectangle. The scroll bar
    /// shows only with six or more icons, never in single play (5).
    pub fn draw(&self, ctx: &mut Ctx, scene: &mut Scene, column: &Column) -> io::Result<()> {
        let start = scene.sprites.len();
        for (icon, rect) in self.places(column.shown()) {
            let desc = &self.icons[icon.index()];
            let colour = Some(column.colour(icon));
            ctx.picture(scene, LAYER, desc, rect, 0.0, 0, false, colour)?;
        }
        scene.clip_from(start, pixels(self.rect(), ctx.scale()));
        Ok(())
    }
}

/// The warning column as the main window holds it: made with the main
/// window, so its layout and thresholds read then and every icon hidden,
/// and made again when the screen-ratio change remakes it
/// (hud-visibility.md 2.6).
#[derive(Clone, Debug, PartialEq)]
pub struct WarningIcons {
    pub column: Column,
    pub layout: Layout,
    /// The layout's resolution class it was read for (wide or not).
    wide: bool,
}

impl WarningIcons {
    pub fn new(ctx: &Ctx, resolution: Resolution) -> io::Result<Self> {
        Ok(Self {
            column: Column::new(Thresholds::read(&ctx.data.system)?),
            layout: Layout::load(ctx, resolution)?,
            wide: resolution.is_wide(),
        })
    }

    /// Whether it was made for `resolution`'s layout.
    pub fn fits(&self, resolution: Resolution) -> bool {
        self.wide == resolution.is_wide()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use volya_engine_formats::xml;

    /// The shipped lists (2), written here.
    pub const SECTION_LTX: &str = "[main_ingame_indicators_thresholds]\n\
        jammed = 0.5, 0.6, 0.7, 0.8, 0.9\n\
        radiation = 0.1, 0.25, 0.4, 0.55, 0.7\n\
        wounds = 0.01, 0.2, 0.4, 0.6, 0.8\n\
        starvation = 0.5, 0.6, 0.7, 0.8, 0.9\n\
        fatigue = 0.3, 0.6, 0.7, 0.8, 0.9\n";

    /// A layout with 1.1's and 1.2's attributes for `maingame.xml`.
    pub const LAYOUT: &str = r#"<w>
        <icons_scroll_view x="955" y="100" width="65" height="455" right_ident="2" vert_interval="18" inverse_dir="1" flip_vert="0" always_show_scroll="0"/>
        <weapon_jammed_static x="0" y="0" width="64" height="64"><texture>ui_hud_icon_weapon</texture></weapon_jammed_static>
        <radiation_static x="0" y="0" width="64" height="64"><texture>ui_hud_icon_radiation</texture></radiation_static>
        <wound_static x="0" y="0" width="64" height="64"><texture>ui_hud_icon_drop</texture></wound_static>
        <starvation_static x="0" y="0" width="64" height="64"><texture>ui_hud_icon_eat</texture></starvation_static>
        <psy_health_static x="0" y="0" width="64" height="64"><texture>ui_hud_icon_psycho</texture></psy_health_static>
        <invincible_static x="0" y="0" width="64" height="64"><texture>ui_hud_icon_goodmode</texture></invincible_static>
        </w>"#;

    fn thresholds() -> Thresholds {
        let system = volya_engine_formats::ltx::parse(SECTION_LTX.as_bytes()).unwrap();
        Thresholds::read(&system).unwrap()
    }

    fn rg(c: Color) -> (u8, u8) {
        assert_eq!((c.b, c.a), (0, 255));
        (c.r, c.g)
    }

    #[test]
    fn reads_the_lists_in_file_order() {
        let t = thresholds();
        assert_eq!(t.of(Icon::Radiation), &[0.1, 0.25, 0.4, 0.55, 0.7]);
        assert_eq!(t.of(Icon::PsyHealth), &[0.3, 0.6, 0.7, 0.8, 0.9]);
        assert_eq!(parse(" 0.5 ,0.75").unwrap(), vec![0.5, 0.75]);
        assert!(parse("0.5, x").is_err());
    }

    #[test]
    fn a_missing_key_is_an_error() {
        let system = volya_engine_formats::ltx::parse(
            b"[main_ingame_indicators_thresholds]\njammed = 0.5, 0.9\n",
        )
        .unwrap();
        assert!(Thresholds::read(&system).is_err());
    }

    /// 4.2 step 1: the last equal item, else the last item below.
    #[test]
    fn chooses_the_threshold_from_the_last_item() {
        let list = [0.1, 0.25, 0.4, 0.55, 0.7];
        assert_eq!(threshold(0.0999, &list), None);
        assert_eq!(threshold(0.1, &list), Some(0.1));
        assert_eq!(threshold(0.3, &list), Some(0.25));
        assert_eq!(threshold(1.0, &list), Some(0.7));
        assert_eq!(threshold(0.5, &[]), None);
        // Unordered: an equal item wins over a later one below.
        assert_eq!(threshold(0.5, &[0.5, 0.2]), Some(0.5));
        assert_eq!(threshold(0.4, &[0.3, 0.9, 0.2]), Some(0.2));
    }

    /// 4.2's table: the colours by threshold reached for the shipped data.
    #[test]
    fn colours_by_threshold_match_the_table() {
        let t = thresholds();
        let want: [(Icon, [(u8, u8); 5]); 5] = [
            (
                Icon::Weapon,
                [(0, 255), (127, 255), (255, 255), (255, 127), (255, 0)],
            ),
            (
                Icon::Radiation,
                [(0, 255), (127, 255), (255, 254), (255, 127), (255, 0)],
            ),
            (
                Icon::Bleeding,
                [(0, 255), (122, 255), (251, 255), (255, 129), (255, 0)],
            ),
            (
                Icon::Hunger,
                [(0, 255), (127, 255), (255, 255), (255, 127), (255, 0)],
            ),
            (
                Icon::PsyHealth,
                [(0, 255), (255, 254), (255, 169), (255, 84), (255, 0)],
            ),
        ];
        for (icon, colours) in want {
            let list = t.of(icon);
            for (k, want) in colours.into_iter().enumerate() {
                assert_eq!(rg(colour(list[k], list).unwrap()), want, "{icon:?} {k}");
            }
        }
    }

    /// 4.2's dispute and section 7: a colour outside the established range
    /// is an error, not a guess.
    #[test]
    fn an_unestablished_colour_is_an_error() {
        assert!(colour(0.5, &[0.5]).is_err());
        assert!(colour(0.2, &[0.5, 0.2, 0.9]).is_err());
        assert!(colour(0.95, &[0.9, 0.95, 0.1]).is_err());
        // A descending list's own items lie within it.
        assert_eq!(rg(colour(0.9, &[0.9, 0.1]).unwrap()), (0, 255));
    }

    /// 4.2: when each icon shows with the shipped data (each bound exact
    /// in f32).
    #[test]
    fn icons_show_from_their_first_threshold() {
        let t = thresholds();
        let shows = |icon: Icon, v: f32| threshold(v, t.of(icon)).is_some();
        assert!(shows(Icon::Weapon, 1.0 - 0.5) && !shows(Icon::Weapon, 1.0 - 0.51));
        assert!(shows(Icon::Radiation, 0.1) && !shows(Icon::Radiation, 0.0999));
        assert!(shows(Icon::Bleeding, 0.01) && !shows(Icon::Bleeding, 0.0099));
        assert!(shows(Icon::Hunger, 1.0 - 0.5) && !shows(Icon::Hunger, 1.0 - 0.51));
        assert!(shows(Icon::PsyHealth, 1.0 - 0.7) && !shows(Icon::PsyHealth, 1.0 - 0.71));
    }

    /// 3: only every fifth frame; the invulnerability icon every 30th.
    #[test]
    fn updates_on_qualifying_frames_only() {
        let mut c = Column::new(thresholds());
        let radiation = [0.0, 0.3, 0.0, 0.0, 0.0];
        c.update(4, radiation, true).unwrap();
        assert!(c.shown().is_empty());
        c.update(5, radiation, true).unwrap();
        assert_eq!(c.shown(), &[Icon::Radiation]);
        assert_eq!(rg(c.colour(Icon::Radiation)), (127, 255));
        c.update(30, radiation, true).unwrap();
        assert_eq!(c.shown(), &[Icon::Radiation, Icon::Invulnerability]);
        assert_eq!(c.colour(Icon::Invulnerability), WHITE);
        // Not tested again until the next multiple of 30.
        c.update(35, radiation, false).unwrap();
        assert_eq!(c.shown(), &[Icon::Radiation, Icon::Invulnerability]);
        c.update(60, [0.0; 5], false).unwrap();
        assert!(c.shown().is_empty());
        assert_eq!(c.colour(Icon::Radiation), NO_THRESHOLD);
    }

    /// Section 6: a pistol of condition 0.45, radiation 0.3, no wounds,
    /// satiety 0.6, psy health 1: the weapon (green) above the radiation
    /// icon; the pistol put away, the radiation icon moves down.
    #[test]
    fn the_worked_example() {
        let t = thresholds();
        let layout = Layout::read(
            &xml::parse(LAYOUT.as_bytes()).unwrap(),
            &ColorDefs::default(),
        )
        .unwrap();
        let mut c = Column::new(t);
        let v = [1.0 - 0.45, 0.3, 0.0, 1.0 - 0.6, 1.0 - 1.0];
        c.update(5, v, false).unwrap();
        assert_eq!(c.shown(), &[Icon::Weapon, Icon::Radiation]);
        assert_eq!(rg(c.colour(Icon::Weapon)), (0, 255));
        assert_eq!(rg(c.colour(Icon::Radiation)), (127, 255));
        let tops = |c: &Column| {
            (layout.places(c.shown()).iter())
                .map(|(_, r)| (r.x, r.y, r.width, r.height))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            tops(&c),
            [(957.0, 409.0, 64.0, 64.0), (957.0, 491.0, 64.0, 64.0)]
        );
        let v = [0.0, 0.3, 0.0, 1.0 - 0.6, 0.0];
        c.update(10, v, false).unwrap();
        assert_eq!(c.shown(), &[Icon::Radiation]);
        assert_eq!(tops(&c), [(957.0, 491.0, 64.0, 64.0)]);
    }

    /// 5: the column fills from the bottom up, newest at the bottom; an
    /// icon that disappears closes the gap and one that reappears goes to
    /// the end.
    #[test]
    fn the_column_fills_from_the_bottom() {
        let layout = Layout::read(
            &xml::parse(LAYOUT.as_bytes()).unwrap(),
            &ColorDefs::default(),
        )
        .unwrap();
        let mut c = Column::new(thresholds());
        c.update(5, [0.6, 0.3, 0.5, 0.6, 0.5], false).unwrap();
        let ys = |c: &Column| {
            (layout.places(c.shown()).iter())
                .map(|(_, r)| r.y)
                .collect::<Vec<_>>()
        };
        assert_eq!(ys(&c), [163.0, 245.0, 327.0, 409.0, 491.0]);
        c.update(10, [0.6, 0.0, 0.5, 0.6, 0.5], false).unwrap();
        c.update(15, [0.6, 0.3, 0.5, 0.6, 0.5], false).unwrap();
        assert_eq!(
            c.shown(),
            &[
                Icon::Weapon,
                Icon::Bleeding,
                Icon::Hunger,
                Icon::PsyHealth,
                Icon::Radiation
            ]
        );
        assert_eq!(ys(&c), [163.0, 245.0, 327.0, 409.0, 491.0]);
    }
}
