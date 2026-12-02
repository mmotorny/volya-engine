// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The gamepad's weapon wheel: a deviation from the original, which has no
//! gamepad (#1834), after the console release's wheel on LB
//! (docs/behavior/gamepad-layout.md section 2). Where that spec leaves it
//! unestablished, the design is ours (docs/architecture/input.md, The
//! level's controls):
//!
//! - **Opening**: LB pressed opens it, and it stays open while LB is held;
//!   it opens only on a press, so a screen taking the gamepad while LB is
//!   held closes it for good.
//! - **Sectors**: six, one per slot key `wpn_1` … `wpn_6`
//!   (docs/behavior/active-slot.md 4), 60° each, the first centred at the
//!   top and the others clockwise ([`sector`]).
//! - **Pointing**: the right stick pushed past [`POINT_DEFLECTION`]
//!   highlights the sector it points at, if its slot holds an item;
//!   otherwise nothing is highlighted. The highlight stays when the stick
//!   springs back.
//! - **Choosing**: releasing LB closes the wheel and presses the
//!   highlighted sector's slot key, so the choice is a slot key's press
//!   (4.2), the active slot's own key putting its item away. Nothing
//!   highlighted, nothing pressed. RS click (night vision with LB held)
//!   closes it without a choice.

use std::f32::consts::TAU;
use std::io;

use crate::core::character::active_slot::SLOT_KEYS;
use crate::core::character::inventory::InvGrid;
use crate::draw::{Ctx, picture_desc};
use crate::inventory_screen::layout::{ICON_PIXELS, ICONS};
use crate::scene::{Scene, Sprite, TextureId};
use volya_engine_formats::ui::Color;
use volya_engine_formats::ui::layout::Rect;

/// The sectors, one per slot key.
pub const SECTORS: usize = SLOT_KEYS as usize;
/// The right stick's deflection past which it points at a sector (our
/// value).
pub const POINT_DEFLECTION: f32 = 0.5;

/// The wheel's outer radius, a fraction of the screen's smaller side.
const OUTER: f32 = 0.3;
/// The inner radius, a fraction of the outer.
const INNER: f32 = 0.3;
/// The gap between sectors, radians.
const GAP: f32 = 0.03;
/// Quads per sector's arc.
const STEPS: usize = 8;

/// The sprites' layers.
pub const LAYER: &str = "weapon wheel";
pub const ICON_LAYER: &str = "weapon wheel icon";

const BACK: Color = Color::rgba(0, 0, 0, 160);
const EMPTY: Color = Color::rgba(0, 0, 0, 80);
const ACTIVE: Color = Color::rgba(240, 217, 182, 70);
const HIGHLIGHT: Color = Color::rgba(240, 217, 182, 150);
const ICON: Color = Color::rgba(255, 255, 255, 230);

/// The slot key (1 … 6) of the sector a stick at `stick` (Standard gamepad
/// axes: up is negative) points at, `None` within [`POINT_DEFLECTION`].
pub fn sector([x, y]: [f32; 2]) -> Option<u8> {
    if x.hypot(y) < POINT_DEFLECTION {
        return None;
    }
    // Clockwise from up, in sectors.
    let turns = x.atan2(-y).rem_euclid(TAU) / TAU * SECTORS as f32;
    let k = (turns + 0.5).floor() as usize % SECTORS;
    Some(k as u8 + 1)
}

/// The wheel's state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WeaponWheel {
    open: bool,
    highlighted: Option<u8>,
}

impl WeaponWheel {
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The highlighted sector's slot key.
    pub fn highlighted(&self) -> Option<u8> {
        self.highlighted
    }

    /// Closes it without a choice.
    pub fn close(&mut self) {
        *self = Self::default();
    }

    /// One frame: LB `pressed` this frame and `held`, the right stick at
    /// `stick`, `cancel` (RS clicked), and which slot keys' slots hold an
    /// item. The slot key chosen, if any.
    pub fn frame(
        &mut self,
        pressed: bool,
        held: bool,
        stick: [f32; 2],
        cancel: bool,
        selectable: [bool; SECTORS],
    ) -> Option<u8> {
        if !self.open {
            if !pressed {
                return None;
            }
            self.open = true;
        }
        if cancel {
            self.close();
            return None;
        }
        let can = |k: u8| selectable[usize::from(k) - 1];
        if let Some(k) = sector(stick) {
            self.highlighted = Some(k).filter(|&k| can(k));
        }
        self.highlighted = self.highlighted.filter(|&k| can(k));
        if held {
            return None;
        }
        let chosen = self.highlighted;
        self.close();
        chosen
    }
}

/// What the wheel shows of one slot key's slot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WheelSlot {
    /// Whether the slot holds an item.
    pub held: bool,
    /// Whether it is the active slot.
    pub active: bool,
    /// The item's icon, when it has one.
    pub icon: Option<InvGrid>,
}

/// The wheel's geometry in output pixels for a `width` × `height` screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geometry {
    pub centre: [f32; 2],
    pub outer: f32,
    pub inner: f32,
}

impl Geometry {
    pub fn new(width: f32, height: f32) -> Self {
        let outer = width.min(height) * OUTER;
        Self {
            centre: [width / 2.0, height / 2.0],
            outer,
            inner: outer * INNER,
        }
    }

    /// The point at `radius` and `angle` (radians clockwise from up).
    fn at(&self, radius: f32, angle: f32) -> [f32; 2] {
        [
            self.centre[0] + radius * angle.sin(),
            self.centre[1] - radius * angle.cos(),
        ]
    }

    /// The quads of sector `k` (0 … 5), each its corners.
    pub fn sector_quads(&self, k: usize) -> Vec<[[f32; 2]; 4]> {
        let width = TAU / SECTORS as f32;
        let start = (k as f32 - 0.5) * width + GAP / 2.0;
        let step = (width - GAP) / STEPS as f32;
        (0..STEPS)
            .map(|i| {
                let (a, b) = (start + i as f32 * step, start + (i + 1) as f32 * step);
                [
                    self.at(self.outer, a),
                    self.at(self.outer, b),
                    self.at(self.inner, b),
                    self.at(self.inner, a),
                ]
            })
            .collect()
    }

    /// The box an item's icon of sector `k` fits in, in output pixels: at
    /// the sector's middle radius.
    pub fn icon_box(&self, k: usize) -> Rect {
        let [x, y] = self.at(
            (self.outer + self.inner) / 2.0,
            k as f32 * TAU / SECTORS as f32,
        );
        let (w, h) = (self.outer * 0.6, self.outer * 0.3);
        Rect::new(x - w / 2.0, y - h / 2.0, w, h)
    }
}

/// The icon of an item of grid `grid` fitted in `area` (never larger than
/// its own size, centred): its texture rectangle in pixels and where it is
/// drawn, in `area`'s units.
pub fn fit(area: Rect, grid: InvGrid) -> (Rect, Rect) {
    let (iw, ih) = (
        grid.width as f32 * ICON_PIXELS,
        grid.height as f32 * ICON_PIXELS,
    );
    let texture = Rect::new(
        grid.x as f32 * ICON_PIXELS,
        grid.y as f32 * ICON_PIXELS,
        iw,
        ih,
    );
    let s = (area.width / iw).min(area.height / ih).min(1.0);
    let (w, h) = (iw * s, ih * s);
    let at = Rect::new(
        area.x + (area.width - w) / 2.0,
        area.y + (area.height - h) / 2.0,
        w,
        h,
    );
    (texture, at)
}

/// Adds the wheel to `scene`: its sectors, the highlighted one and the
/// active slot's lit, those of empty slots faint, and each held item's
/// icon.
pub fn draw(
    ctx: &mut Ctx,
    scene: &mut Scene,
    wheel: &WeaponWheel,
    slots: &[WheelSlot; SECTORS],
) -> io::Result<()> {
    let (sx, sy) = ctx.scale();
    let g = Geometry::new(ctx.resolution.width as f32, ctx.resolution.height as f32);
    for (k, slot) in slots.iter().enumerate() {
        let color = if wheel.highlighted() == Some(k as u8 + 1) {
            HIGHLIGHT
        } else if !slot.held {
            EMPTY
        } else if slot.active {
            ACTIVE
        } else {
            BACK
        };
        for corners in g.sector_quads(k) {
            scene.sprites.push(Sprite {
                layer: LAYER.into(),
                texture: TextureId::White,
                corners: corners.map(|[x, y]| [x - 0.5, y - 0.5]),
                uv_min: [0.0, 0.0],
                uv_max: [1.0, 1.0],
                color,
                corner_colors: None,
            });
        }
    }
    for (k, slot) in slots.iter().enumerate() {
        let Some(grid) = slot.icon.filter(|_| slot.held) else {
            continue;
        };
        let b = g.icon_box(k);
        let (texture, at) = fit(b, grid);
        // Back to UI units, the picture's.
        let at = Rect::new(at.x / sx, at.y / sy, at.width / sx, at.height / sy);
        let mut desc = picture_desc(ICONS, at, Some(texture), ICON);
        desc.stretch = true;
        ctx.picture(scene, ICON_LAYER, &desc, at, 0.0, 0, false, None)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [bool; SECTORS] = [true; SECTORS];

    /// Clockwise from up, 60° each; within the dead zone, none.
    #[test]
    fn the_stick_points_at_six_sectors_clockwise_from_the_top() {
        assert_eq!(sector([0.0, -1.0]), Some(1));
        assert_eq!(sector([0.866, -0.5]), Some(2));
        assert_eq!(sector([0.866, 0.5]), Some(3));
        assert_eq!(sector([0.0, 1.0]), Some(4));
        assert_eq!(sector([-0.866, 0.5]), Some(5));
        assert_eq!(sector([-0.866, -0.5]), Some(6));
        // Sector 1 spans −30° … 30°.
        assert_eq!(sector([-0.45, -0.89]), Some(1));
        assert_eq!(sector([0.45, -0.89]), Some(1));
        assert_eq!(sector([0.55, -0.83]), Some(2));
        assert_eq!(sector([0.3, -0.3]), None);
        assert_eq!(sector([0.0, 0.0]), None);
    }

    /// Hold LB, point, release: the highlighted key; the highlight stays
    /// when the stick springs back.
    #[test]
    fn releasing_lb_chooses_the_highlighted_sector() {
        let mut w = WeaponWheel::default();
        assert_eq!(w.frame(false, false, [0.0, -1.0], false, ALL), None);
        assert!(!w.is_open(), "only a press opens it");
        assert_eq!(w.frame(true, true, [0.0; 2], false, ALL), None);
        assert!(w.is_open());
        assert_eq!(w.highlighted(), None);
        assert_eq!(w.frame(false, true, [0.9, 0.5], false, ALL), None);
        assert_eq!(w.highlighted(), Some(3));
        assert_eq!(w.frame(false, true, [0.0; 2], false, ALL), None);
        assert_eq!(w.highlighted(), Some(3), "kept as the stick springs back");
        assert_eq!(w.frame(false, false, [0.0; 2], false, ALL), Some(3));
        assert!(!w.is_open());
        assert_eq!(w.highlighted(), None);
    }

    /// Released without pointing, nothing; an empty slot's sector is never
    /// highlighted; RS click closes it without a choice, and it stays shut
    /// until LB is pressed again.
    #[test]
    fn nothing_is_chosen_unpointed_empty_or_cancelled() {
        let mut w = WeaponWheel::default();
        w.frame(true, true, [0.0; 2], false, ALL);
        assert_eq!(w.frame(false, false, [0.0; 2], false, ALL), None);
        let mut some = ALL;
        some[1] = false;
        w.frame(true, true, [0.0, -1.0], false, some);
        assert_eq!(w.highlighted(), Some(1));
        w.frame(false, true, [0.866, -0.5], false, some);
        assert_eq!(w.highlighted(), None, "slot 2 is empty");
        assert_eq!(w.frame(false, false, [0.0; 2], false, some), None);
        // A slot emptied while highlighted.
        w.frame(true, true, [0.0, -1.0], false, ALL);
        some[0] = false;
        assert_eq!(w.frame(false, false, [0.0; 2], false, some), None);
        // Cancelled.
        w.frame(true, true, [0.0, -1.0], false, ALL);
        assert_eq!(w.frame(false, true, [0.0, -1.0], true, ALL), None);
        assert!(!w.is_open());
        assert_eq!(w.frame(false, false, [0.0, -1.0], false, ALL), None);
        // Pressed and released in one frame: opened and closed, nothing.
        assert_eq!(w.frame(true, false, [0.0, -1.0], false, ALL), Some(1));
    }

    /// The sectors ring the screen's centre between the radii, the first
    /// at the top; each icon box sits at its sector's middle.
    #[test]
    fn the_sectors_ring_the_centre() {
        let g = Geometry::new(1024.0, 768.0);
        assert_eq!(g.centre, [512.0, 384.0]);
        assert!((g.outer - 230.4).abs() < 1e-3);
        for k in 0..SECTORS {
            for q in g.sector_quads(k) {
                for [x, y] in q {
                    let r = (x - 512.0).hypot(y - 384.0);
                    assert!(r > g.inner - 0.01 && r < g.outer + 0.01);
                    let back = sector([(x - 512.0) / r, (y - 384.0) / r]);
                    assert_eq!(back, Some(k as u8 + 1));
                }
            }
            let b = g.icon_box(k);
            let c = [b.x + b.width / 2.0 - 512.0, b.y + b.height / 2.0 - 384.0];
            assert_eq!(sector([c[0] / 100.0, c[1] / 100.0]), Some(k as u8 + 1));
        }
        let top = g.icon_box(0);
        assert!((top.x + top.width / 2.0 - 512.0).abs() < 1e-3);
        assert!(top.y + top.height / 2.0 < 384.0);
    }

    /// An icon never grows and keeps its proportions, centred.
    #[test]
    fn icons_fit_their_box() {
        let grid = |x, y, width, height| InvGrid {
            x,
            y,
            width,
            height,
        };
        let area = Rect::new(0.0, 0.0, 120.0, 60.0);
        let (t, at) = fit(area, grid(5, 5, 5, 2));
        assert_eq!(t, Rect::new(250.0, 250.0, 250.0, 100.0));
        assert!((at.width - 120.0).abs() < 1e-4 && (at.height - 48.0).abs() < 1e-4);
        assert!((at.y - 6.0).abs() < 1e-4);
        let (_, at) = fit(area, grid(0, 0, 1, 1));
        assert_eq!(at, Rect::new(35.0, 5.0, 50.0, 50.0));
    }
}
