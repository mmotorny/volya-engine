// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The HUD's game log (docs/behavior/hud-game-log.md, cited by section):
//! the log list of `messages_window.xml` (2.1), one news line for each
//! news item delivered (3), stacked from the list's bottom (4.3), fading
//! out after its show time and then removed (4.1, 4.2), with the list's
//! scroll bar while the lines are taller than the list (4.4). The log
//! outlives the level (2.4).

use std::io;

use crate::core::news::NewsItem;
use crate::core::ui::load_ui_file;
use crate::draw::{Ctx, pixels};
use crate::options::widgets::ScrollBar;
use crate::scene::Scene;
use volya_engine_formats::cp1251;
use volya_engine_formats::lanims::{ColourAnimations, Entry};
use volya_engine_formats::text::layout::{TextBox, layout_text_on_surface};
use volya_engine_formats::text::string_table::StringTable;
use volya_engine_formats::ui::layout::{Rect, ScrollListDesc, StaticDesc, TextureRef, require};
use volya_engine_formats::ui::options::ScrollBarProfile;
use volya_engine_formats::ui::{Color, ColorDefs, Resolution};
use volya_engine_formats::xml::Document;

/// The log list's file and element (1.1, 2.1).
pub const LIST_FILE: &str = "messages_window.xml";
pub const LIST: &str = "sp_log_list";
/// The layout of one line (1.1, 3.3).
pub const LINE_FILE: &str = "maingame_pda_msg.xml";
/// The scroll bar's profiles (2.1, 4.4).
pub const SCROLL_FILE: &str = "scroll_bar.xml";
/// The lines' colour animation (1.3, 3.4).
pub const ANIMATION: &[u8] = b"ui_main_msgs_short";
/// The sprites' layer.
pub const LAYER: &str = "hud game log";
/// The single nearest to 0.001 (colour-animations.md 4.2).
const MS: f32 = f32::from_bits(0x3A83_126F);

/// The log's layout (1.1): the list's attributes and its absolute
/// rectangle in the messages window at (0, 0) (2.1), and a line's icon
/// and text statics (3.3). The line file has no `name_static`, so a
/// line's name is hidden (3.3 item 2). The list's scroll bar in its
/// profile (2.1, 4.4).
#[derive(Clone, Debug, PartialEq)]
pub struct LogLayout {
    pub list: ScrollListDesc,
    pub rect: Rect,
    pub icon: StaticDesc,
    pub text: StaticDesc,
    pub scroll: ScrollBarProfile,
    /// The layout's resolution class it was read for (wide or not).
    wide: bool,
}

impl LogLayout {
    pub fn load(ctx: &Ctx, resolution: Resolution) -> io::Result<Self> {
        let ui = |file| load_ui_file(ctx.tree, &ctx.data.aliases, file, resolution);
        let (list, line, scroll) = (ui(LIST_FILE)?, ui(LINE_FILE)?, ui(SCROLL_FILE)?);
        Self::read(
            &list,
            &line,
            &scroll,
            &ctx.data.colors,
            resolution.is_wide(),
        )
    }

    pub fn read(
        list: &Document,
        line: &Document,
        scroll: &Document,
        colors: &ColorDefs,
        wide: bool,
    ) -> io::Result<Self> {
        let list = ScrollListDesc::read(require(list, LIST, 0)?, colors)?;
        let rect = list.window.absolute(0.0, 0.0);
        let icon = StaticDesc::read(require(line, "icon_static", 0)?, colors)?;
        let text = StaticDesc::read(require(line, "text_static", 0)?, colors)?;
        let scroll = ScrollBarProfile::read(scroll, &list.scroll_profile)?;
        Ok(Self {
            list,
            rect,
            icon,
            text,
            scroll,
            wide,
        })
    }

    /// The scroll bar's rectangle, absolute (2.1): as high as the list, as
    /// wide as the profile's `height`, at the list's right edge.
    fn bar_rect(&self) -> Rect {
        let (r, w) = (self.rect, self.scroll.width);
        Rect::new(r.x + r.width - w, r.y, w, r.height)
    }

    /// The scroll bar's value model for a block `content` high (4.4):
    /// maximum trunc(*B*), page trunc(*H*), the position how far the block
    /// reaches above the list's top, kept within its range.
    fn bar(&self, content: f32) -> ScrollBar {
        let height = self.list.window.height;
        let mut bar = ScrollBar::new(content, height, self.scroll.width);
        bar.set(if content > height {
            (content - height) as i32
        } else {
            0
        });
        bar
    }

    /// Whether it was read for `resolution`'s layout.
    pub fn fits(&self, resolution: Resolution) -> bool {
        self.wide == resolution.is_wide()
    }

    /// The text static's box for a line at absolute (`x`, `y`) whose text
    /// is `height` high (3.3): moved to x = the icon's width, keeping its
    /// y, 540 wide.
    fn text_box(
        &self,
        x: f32,
        y: f32,
        height: f32,
    ) -> (TextBox, volya_engine_formats::text::font::UiFont) {
        let w = &self.text.window;
        let rect = Rect::new(x + self.icon.window.width, y + w.rect().y, w.width, height);
        TextBox::of_static(&self.text, rect)
    }
}

/// A news line (3.2, 3.3).
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// The text shown: the string-table lookup of the line text (3.2),
    /// Windows-1251.
    pub text: Vec<u8>,
    /// The icon's texture name and its texture rectangle (3.2).
    pub icon: (String, Rect),
    /// The show time *S*, ms (3.2), the colour animation's delay (3.4).
    pub show_ms: u32,
    /// The width *W* (3.3).
    pub width: f32,
    /// The height: max(icon's height, *H*) (3.3).
    pub height: f32,
    /// The text static's height *H* (3.3).
    pub text_height: f32,
    /// The colour start, seconds; none before the first update (4.1).
    pub colour_start: Option<f32>,
    /// The animation's alpha set by the last update; none: the layout's
    /// colours (4.1).
    pub alpha: Option<u8>,
}

impl Line {
    /// The update of the line's colour animation at interface clock `ms`
    /// (4.1; colour-animations.md 4.2, 4.3: played once, alpha only).
    fn update(&mut self, animation: &Entry, ms: u64) {
        let start = *(self.colour_start).get_or_insert((ms + u64::from(self.show_ms)) as f32 * MS);
        let now = ms as f32 * MS;
        if now < start {
            return;
        }
        let e = now - start;
        if e < animation.length() {
            self.alpha = Some((animation.colour_at(e).0 >> 24) as u8);
        }
    }

    /// Whether the line's animation has ended at `ms` (4.2 step 2): the
    /// colour start set and *ms* × *M* − colour start ≥ the animation's
    /// length, without rounding to single precision (believed, 4.2).
    fn ended(&self, animation: &Entry, ms: u64) -> bool {
        let length = f64::from(animation.frame_count) / f64::from(animation.frame_rate);
        (self.colour_start).is_some_and(|s| ms as f64 * f64::from(MS) - f64::from(s) >= length)
    }

    /// The colour of the icon and of the text (4.1): the line's opaque
    /// white with the animation's alpha, or `layout` before it applies.
    fn color(&self, layout: Color) -> Color {
        self.alpha.map_or(layout, |a| Color::rgba(255, 255, 255, a))
    }
}

/// The log: news items delivered whose lines are still to be made, and
/// the log list's lines in delivery order, the oldest first (3.4).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GameLog {
    delivered: Vec<NewsItem>,
    pub lines: Vec<Line>,
    layout: Option<LogLayout>,
}

impl GameLog {
    /// A news item delivered to the player (3.1 step 3): its line is made
    /// at the log's next frame ([`GameLog::frame`]).
    pub fn deliver(&mut self, item: NewsItem) {
        self.delivered.push(item);
    }

    /// The line of news item `item` (3.2, 3.3) in `layout`: its text the
    /// string-table lookup of the line text in `strings`, `text_height`
    /// the height *H* of a text in the text static; `bar_shown` whether
    /// the list's scroll bar shows for the lines laid out now.
    ///
    /// A news item without a texture name is an error, which ends the game
    /// (3.2: on hardware with pixel shader model 2.0 or higher, as every
    /// WebGL 2 device is, the icon's texture set-up reads the absent name
    /// through a null pointer; the message is ours).
    pub fn make_line(
        layout: &LogLayout,
        strings: &StringTable,
        item: &NewsItem,
        bar_shown: bool,
        text_height: impl FnOnce(&[u8]) -> io::Result<f32>,
    ) -> io::Result<Line> {
        if item.texture.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "access violation: a game log line's icon has no texture name",
            ));
        }
        let line_text = cp1251::decode(&item.one_line_text());
        let text = crate::data::encode(strings.get(&line_text));
        let [x, y, w, h] = item.rect;
        let icon = (cp1251::decode(&item.texture), Rect::new(x, y, w, h));
        // 3.3: W less the scroll bar's width while it shows, less
        // right_ident and left_ident.
        let l = &layout.list;
        let bar = if bar_shown { layout.scroll.width } else { 0.0 };
        let width = l.window.width - bar - l.right_ident - l.left_ident;
        let h = text_height(&text)?;
        Ok(Line {
            text,
            icon,
            show_ms: item.show_time,
            width,
            height: layout.icon.window.height.max(h),
            text_height: h,
            colour_start: None,
            alpha: None,
        })
    }

    /// Appends `line` after the list's lines (3.4).
    pub fn push(&mut self, line: Line) {
        self.lines.push(line);
    }

    /// The lines' top-lefts relative to the list (`UL` 9.1, 4.3).
    pub fn positions(&self, list: &ScrollListDesc) -> Vec<(f32, f32)> {
        self.laid_out(list).0
    }

    /// The lines' top-lefts and the block's height *B* (`UL` 9.1, 4.3).
    fn laid_out(&self, list: &ScrollListDesc) -> (Vec<(f32, f32)>, f32) {
        let heights: Vec<f32> = self.lines.iter().map(|l| l.height).collect();
        list.layout(&heights)
    }

    /// Whether the list's scroll bar shows (2.2, 4.4): always_show_scroll
    /// set or the block taller than the list.
    pub fn bar_shown(&self, list: &ScrollListDesc) -> bool {
        list.shows_scroll_bar(self.laid_out(list).1)
    }

    /// The log list's update at interface clock `ms` (4.2) with the lines'
    /// colour animation `animation` (none when the library lacks it: no
    /// line then fades or ends by time).
    pub fn update(&mut self, list: &ScrollListDesc, animation: Option<&Entry>, ms: u64) {
        // Steps 2 and 3 (the layout follows the lines).
        if let Some(a) = animation {
            self.lines.retain_mut(|l| {
                l.update(a, ms);
                !l.ended(a, ms)
            });
        }
        // Step 4: a line not wholly inside the list's rectangle, the edges
        // counting as inside.
        let (w, h) = (list.window.width, list.window.height);
        let inside: Vec<bool> = (self.positions(list).iter().zip(&self.lines))
            .map(|(&(x, y), l)| x >= 0.0 && y >= 0.0 && x + l.width <= w && y + l.height <= h)
            .collect();
        let mut inside = inside.into_iter();
        self.lines.retain(|_| inside.next().unwrap_or(true));
    }

    /// The log's frame on the HUD (2.2, 2.3): the lines of the items
    /// delivered made, the list updated at the interface clock, then drawn
    /// when `drawn`; `animations` the colour animation library.
    pub fn frame(
        &mut self,
        ctx: &mut Ctx,
        scene: &mut Scene,
        animations: &ColourAnimations,
        drawn: bool,
    ) -> io::Result<()> {
        if self.lines.is_empty() && self.delivered.is_empty() {
            return Ok(());
        }
        let resolution = ctx.resolution;
        if !self.layout.as_ref().is_some_and(|l| l.fits(resolution)) {
            self.layout = Some(LogLayout::load(ctx, resolution)?);
        }
        let layout = self.layout.take().expect("loaded above");
        let animation = animations.find(ANIMATION).map(|i| &animations.entries[i]);
        let result = self.make_delivered(ctx, &layout).and_then(|()| {
            self.update(&layout.list, animation, ctx.clock_ms);
            if drawn {
                self.draw(ctx, scene, &layout)
            } else {
                Ok(())
            }
        });
        self.layout = Some(layout);
        result
    }

    fn make_delivered(&mut self, ctx: &mut Ctx, layout: &LogLayout) -> io::Result<()> {
        let data = ctx.data;
        for item in std::mem::take(&mut self.delivered) {
            let height = |text: &[u8]| text_height(ctx, layout, text);
            let bar = self.bar_shown(&layout.list);
            let line = Self::make_line(layout, &data.strings, &item, bar, height)?;
            self.push(line);
        }
        Ok(())
    }

    /// Draws the lines (2.2): each its icon, then its text, clipped to the
    /// list's rectangle (`UL` 9.1); then, over them, the scroll bar while
    /// it shows (2.2, 4.4).
    fn draw(&self, ctx: &mut Ctx, scene: &mut Scene, layout: &LogLayout) -> io::Result<()> {
        let start = scene.sprites.len();
        let r = layout.rect;
        let (positions, content) = self.laid_out(&layout.list);
        for (line, (x, y)) in self.lines.iter().zip(positions) {
            let (x, y) = (r.x + x, r.y + y);
            let (name, texture_rect) = &line.icon;
            let mut desc = layout.icon.clone();
            let at = desc.window.absolute(x, y);
            desc.texture = Some(TextureRef {
                name: name.clone(),
                rect: Some(*texture_rect),
                color: Color::WHITE,
            });
            let color = line.color(Color::WHITE);
            ctx.picture(scene, LAYER, &desc, at, 0.0, 0, false, Some(color))?;
            let (mut text_box, font) = layout.text_box(x, y, line.text_height);
            text_box.color = line.color(text_box.color);
            ctx.text(scene, LAYER, &line.text, &text_box, font)?;
        }
        if layout.list.shows_scroll_bar(content) {
            let bar = layout.bar(content);
            ctx.scroll_bar(scene, LAYER, &layout.scroll, &bar, layout.bar_rect())?;
        }
        scene.clip_from(start, pixels(r, ctx.scale()));
        Ok(())
    }
}

/// The text static's height for `text` (3.3): *n* · (*t* + *g*) − *g* for
/// the *n* lines it wraps to in the static's width.
fn text_height(ctx: &mut Ctx, layout: &LogLayout, text: &[u8]) -> io::Result<f32> {
    let (text_box, font) = layout.text_box(0.0, 0.0, layout.text.window.height);
    let fonts = (ctx.assets).fonts(ctx.tree, ctx.data, ctx.resolution.height)?;
    let font = fonts.get(font);
    let laid = layout_text_on_surface(font, text, &text_box, ctx.surface, &ctx.data.colors)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let t = font.line_height() / ctx.surface.scale().1;
    let (n, g) = (laid.lines as f32, text_box.line_gap);
    Ok(n * (t + g) - g)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use volya_engine_formats::xml;

    /// 1.1's elements as the spec quotes them.
    pub(crate) const LIST_XML: &str = r#"<w><sp_log_list x="15" y="365" width="800" height="270" always_show_scroll="0" vert_interval="3" inverse_dir="1"/></w>"#;
    pub(crate) const LINE_XML: &str = r#"<w><icon_static x="0" y="3" width="49" height="29" stretch="1"/><text_static x="0" y="0" width="540" height="29" complex_mode="1"><text x="10" y="0" font="letterica16" r="255" g="255" b="255"/></text_static></w>"#;

    fn layout() -> LogLayout {
        let list = xml::parse(LIST_XML.as_bytes()).unwrap();
        let line = xml::parse(LINE_XML.as_bytes()).unwrap();
        // `scroll_bar.xml`'s `default` profile, 16 wide (2.1, 4.4).
        let scroll = xml::parse(crate::pda_window::map_tests::SCROLL.as_bytes()).unwrap();
        LogLayout::read(&list, &line, &scroll, &ColorDefs::default(), false).unwrap()
    }

    /// 1.3: `ui_main_msgs_short`.
    fn animation() -> Entry {
        Entry {
            name: ANIMATION.to_vec(),
            frame_rate: 15.0,
            frame_count: 36,
            keys: vec![(0, 0xFFFF_FFFF), (35, 0x00FF_FFFF)],
        }
    }

    fn item(text: &str, show: u32) -> NewsItem {
        let mut item = NewsItem::news(
            crate::data::encode(text),
            b"ui\\ui_iconsTotal".to_vec(),
            [0.0, 94.0, 83.0, 47.0],
            show,
        );
        item.time = 63_471_533_400_000;
        item
    }

    /// A line of item `item` whose text is `h` high.
    fn line(item: &NewsItem, h: f32) -> Line {
        GameLog::make_line(&layout(), &StringTable::default(), item, false, |_| Ok(h)).unwrap()
    }

    /// 2.1, 3.3: the list's rectangle and attributes, the line's statics.
    #[test]
    fn reads_the_layout() {
        let l = layout();
        assert_eq!(l.rect, Rect::new(15.0, 365.0, 800.0, 270.0));
        assert!(l.list.inverse_dir && !l.list.always_show_scroll);
        assert_eq!(l.list.vert_interval, 3.0);
        assert!(l.icon.stretch);
        assert_eq!(l.icon.window.rect(), Rect::new(0.0, 3.0, 49.0, 29.0));
        assert!(l.text.text_complex());
        let (b, _) = l.text_box(15.0, 603.0, 32.0);
        assert_eq!(b.rect, Rect::new(64.0, 603.0, 540.0, 32.0));
        assert_eq!(b.offset, (10.0, 0.0));
    }

    /// 3.2, 3.3 and 7's worked example: the line text `05:30 ` + the news
    /// text, the icon's texture rectangle x, y, width, height, the show
    /// time, width 800 and height max(29, H).
    #[test]
    fn makes_the_line() {
        let news = item(
            "%c[255,160,160,160]Информация о схроне\\n%c[default]x",
            3000,
        );
        let l = line(&news, 32.0);
        let text = "05:30 %c[255,160,160,160]Информация о схроне\\n%c[default]x";
        assert_eq!(l.text, crate::data::encode(text));
        let (name, rect) = &l.icon;
        assert_eq!(name, "ui\\ui_iconsTotal");
        assert_eq!(*rect, Rect::new(0.0, 94.0, 83.0, 47.0));
        assert_eq!((l.show_ms, l.width, l.height), (3000, 800.0, 32.0));
        assert_eq!(line(&news, 16.0).height, 29.0);
        assert_eq!(line(&news, 48.0).height, 48.0);
    }

    /// 3.2: a news item without a texture name is an access violation,
    /// which ends the game.
    #[test]
    fn a_line_without_a_texture_name_is_fatal() {
        let mut bare = item("a", 0);
        bare.texture.clear();
        let strings = StringTable::default();
        let made = GameLog::make_line(&layout(), &strings, &bare, false, |_| Ok(32.0));
        assert_eq!(made.unwrap_err().kind(), io::ErrorKind::InvalidData);
    }

    /// 3.3, 4.3, 4.4: the block taller than the list (three lines of 29
    /// and five of 32: 271) shows the scroll bar, and a line made then is
    /// 784 wide; the bar at the list's right edge, its value model with
    /// maximum trunc(B), page 270, step 27 and position trunc(B - 270).
    #[test]
    fn the_scroll_bar_shows_while_the_lines_are_taller_than_the_list() {
        let l = layout();
        let mut log = GameLog::default();
        for h in [29.0, 29.0, 29.0, 32.0, 32.0, 32.0, 32.0] {
            log.push(line(&item("x", 0), h));
        }
        assert!(!log.bar_shown(&l.list), "236 high");
        log.push(line(&item("x", 0), 32.0));
        assert!(log.bar_shown(&l.list), "271 high");
        let strings = StringTable::default();
        let made = |log: &GameLog| {
            let bar = log.bar_shown(&l.list);
            GameLog::make_line(&l, &strings, &item("y", 0), bar, |_| Ok(32.0)).unwrap()
        };
        assert_eq!(made(&log).width, 784.0);
        assert_eq!(made(&GameLog::default()).width, 800.0);
        assert_eq!(l.bar_rect(), Rect::new(799.0, 365.0, 16.0, 270.0));
        let bar = l.bar(273.0);
        assert_eq!(
            (bar.max, bar.page(), bar.step(), bar.pos),
            (273, 270, 27, 3)
        );
        assert_eq!(bar.limit(), 4);
        assert_eq!(l.bar(200.0).pos, 0);
    }

    /// 3.2: the line text is looked up in the string table.
    #[test]
    fn the_line_text_is_looked_up() {
        let strings = StringTable::new([("05:30 abc".to_owned(), "found".to_owned())]);
        let l =
            GameLog::make_line(&layout(), &strings, &item("abc", 0), false, |_| Ok(32.0)).unwrap();
        assert_eq!(l.text, b"found");
    }

    /// 4.3 and 7: the newest line's bottom at the list's bottom, each older
    /// line 3 above the next newer one.
    #[test]
    fn stacks_from_the_bottom() {
        let list = layout().list;
        let mut log = GameLog::default();
        log.push(line(&item("a", 0), 32.0));
        assert_eq!(log.positions(&list), [(0.0, 238.0)]);
        log.push(line(&item("b", 0), 48.0));
        assert_eq!(log.positions(&list), [(0.0, 187.0), (0.0, 222.0)]);
    }

    /// 4.2 step 4, 4.3: with every line 32 high at most 7 are shown, the
    /// oldest dropped; three of 29 and five of 32 (271) all stay.
    #[test]
    fn drops_the_oldest_lines_that_leave_the_list() {
        let list = layout().list;
        let mut log = GameLog::default();
        for i in 0..8 {
            log.push(line(&item(&i.to_string(), 0), 32.0));
        }
        log.update(&list, None, 0);
        assert_eq!(log.lines.len(), 7);
        assert_eq!(log.lines[0].text, b"05:30 1");
        let mut log = GameLog::default();
        for h in [29.0, 29.0, 29.0, 32.0, 32.0, 32.0, 32.0, 32.0] {
            log.push(line(&item("x", 0), h));
        }
        log.update(&list, None, 0);
        assert_eq!(log.lines.len(), 8);
        log.push(line(&item("y", 0), 29.0));
        log.update(&list, None, 0);
        assert_eq!(log.lines.len(), 8);
        assert_eq!(log.lines[0].height, 29.0);
    }

    /// 4.1, 4.2: fully visible for S ms after the first update, then
    /// fading by 1.3's alphas over 2.4 s, then removed; the clock runs on
    /// from the first update whatever the updates' rate.
    #[test]
    fn fades_out_after_its_show_time_and_is_removed() {
        let (list, a) = (layout().list, animation());
        let mut log = GameLog::default();
        log.push(line(&item("a", 0), 32.0));
        let t0 = 100_000;
        log.update(&list, Some(&a), t0);
        assert_eq!(log.lines[0].colour_start, Some(105_000.0 * MS));
        let alpha = |log: &GameLog| log.lines[0].alpha;
        assert_eq!(alpha(&log), None);
        log.update(&list, Some(&a), t0 + 4_999);
        assert_eq!(alpha(&log), None, "still the layout's colours");
        log.update(&list, Some(&a), t0 + 5_000);
        assert_eq!(alpha(&log), Some(255));
        let at = |frame: u64| t0 + 5_000 + frame * 1000 / 15 + 10;
        for (frame, value) in [(5, 218), (10, 182), (20, 109), (30, 36), (34, 7)] {
            log.update(&list, Some(&a), at(frame));
            assert_eq!(alpha(&log), Some(value), "frame {frame}");
        }
        log.update(&list, Some(&a), t0 + 5_000 + 2_390);
        assert_eq!(log.lines.len(), 1);
        log.update(&list, Some(&a), t0 + 5_000 + 2_401);
        assert!(log.lines.is_empty());
    }

    /// 4.1: without the animation (the library lacks it) a line keeps its
    /// colours and stays.
    #[test]
    fn without_the_animation_a_line_stays() {
        let list = layout().list;
        let mut log = GameLog::default();
        log.push(line(&item("a", 0), 32.0));
        log.update(&list, None, 0);
        log.update(&list, None, 1_000_000);
        assert_eq!((log.lines.len(), log.lines[0].alpha), (1, None));
    }

    /// 4.1: the line's white with the animation's alpha.
    #[test]
    fn colours() {
        let mut l = line(&item("a", 0), 32.0);
        let grey = Color::rgba(200, 200, 200, 255);
        assert_eq!(l.color(grey), grey);
        l.alpha = Some(109);
        assert_eq!(l.color(grey), Color::rgba(255, 255, 255, 109));
    }
}
