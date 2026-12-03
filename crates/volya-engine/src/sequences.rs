// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The sequences scripts start (docs/behavior/hud-tutorials.md, cited by
//! section): tutorial hints, the trader's PDA tutorial, dreams, movies, the
//! credits and `game_over`, read from `game_tutorials.xml` by name when
//! started (2.1) and played over the level: picture items (section 3) and
//! video items (section 4), one after the other, their pauses, sounds and
//! input (section 5). The scripts' side of a sequence (script API P 11:
//! the current and previous sequence, the items' functions) is told when
//! an item stops through [`Host::item_stopped`]; the first item's start
//! functions run when the scripts start it.
//!
//! What the app does for a sequence (the clock's and the sounds' pauses,
//! the menu cursor, the PDA, the in-game windows, the scripts, the key
//! bindings) is [`Host`]'s. The sequence takes the key presses before every
//! in-game window and passes what it does not keep on to the app's usual
//! routing (our reading, TODO(#1920): which receivers capture over a
//! sequence is not stated). The gamepad's and the touch controls' presses
//! reach it as the actions they act as (our design, [`Press`]).
//!
//! **now** is the interface clock (conventions): the app's engine clock,
//! which the pause does not stop.

use std::io;

use crate::audio::{AudioOut, Voice};
use crate::core::audio::Playback;
use crate::core::vfs::Vfs;
use crate::data::GameData;
use crate::draw::Ctx;
use crate::scene::Scene;
use crate::startup::{delay_ms, sound_playback, video_picture};
use volya_engine_formats::lanims::{ColourAnimations, Entry};
use volya_engine_formats::text::layout::TextBox;
use volya_engine_formats::ui::movies::{MovieItem, MovieItemKind, MovieSequence, TimedPicture};
use volya_engine_formats::ui::{Color, UI_HEIGHT, UI_WIDTH};

/// The sprites' layers: the sequence window's pictures, then the current
/// item's (pictures and texts by index) and its video.
pub const LAYER_BACKGROUND: &str = "sequence background";
pub const LAYER_PICTURE: &str = "sequence picture";
pub const LAYER_TEXT: &str = "sequence text";
pub const LAYER_VIDEO: &str = "sequence video";

/// The game sound folder of a picture item's sound (1.4).
const GAME_SOUNDS: &str = "$game_sounds$";

/// What a sequence asks of the app.
pub trait Host {
    /// Whether the clock is paused (`AT` 4).
    fn clock_paused(&self) -> bool;
    /// Pauses (`true`) or resumes the clock.
    fn set_clock_paused(&mut self, on: bool);
    /// Pauses (`true`) or resumes sounds (`SP` 4.5, nested).
    fn pause_sounds(&mut self, on: bool);
    /// Places the menu cursor at a normalised position (3.2 step 3).
    fn place_cursor(&mut self, at: [f32; 2]);
    /// A picture item started with `pda_section` `section`: applied as
    /// pda-window.md 7 says if a level exists (3.2 step 7).
    fn pda_section(&mut self, section: &str);
    /// A picture item stopped: the PDA is closed if a level with the
    /// single-player in-game interface exists and it is open (3.5 step 4).
    fn close_pda(&mut self);
    /// Whether one of the windows that hide a picture item's window is
    /// open (the inventory screen, the PDA, the dialogue, body-search and
    /// level-change windows; 3.3 step 2); `None` without a level with the
    /// single-player in-game interface.
    fn windows_open(&self) -> Option<bool>;
    /// The current item stopped: its stop functions are called, then with
    /// `next` the next item's start functions (script API P 11.2;
    /// [`crate::script::loader::Scripts::sequence_item_stopped`]). An
    /// error is fatal.
    fn item_stopped(&mut self, next: bool) -> Result<(), String>;
    /// The action named `name` (ignoring case), an index into the actions
    /// (`OS` 11.1); `None` for an unknown name, which logs `! cant find
    /// corresponding [id] for action_name` (3.1).
    fn action(&mut self, name: &str) -> Option<usize>;
    /// The key code bound to `action`'s primary slot, or its secondary
    /// one when that is empty; 0 when both are, or for no action (3.1).
    fn action_key(&self, action: Option<usize>) -> u16;
}

/// A press of a key or button (5.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Press {
    /// A keyboard key's or mouse button 4 to 8's code; `None` for a
    /// gamepad or touch press acting as an action (our design).
    pub code: Option<u16>,
    /// The press's action: a key's bound action (`KB`; `None`, no action,
    /// when unbound), or the one a gamepad or touch press acts as.
    pub action: Option<usize>,
    /// The press is the quit key's (5.2 step 3: a key bound to `quit`; the
    /// gamepad's and the touch controls' Menu or back, our design).
    pub quit: bool,
}

/// What happened to a press (5.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taken {
    /// Passed on to the remembered receiver.
    Passed,
    /// Kept, dropped, or a stop request: nothing else gets it.
    Kept,
}

/// When a picture item may stop (3.1, 3.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Guard {
    /// No `guard_key`.
    None,
    /// `any`: any key.
    Any,
    /// The key code read when the sequence started, and the action named
    /// (for gamepad and touch presses).
    Key { code: u16, action: Option<usize> },
}

/// An item as the sequence read it (2.1 step 3).
#[derive(Clone, Debug)]
struct Item {
    def: MovieItem,
    guard: Guard,
    /// The `disabled_key` actions (`None`: no action).
    disabled: Vec<Option<usize>>,
    /// A video item's length after its delay, ms; a picture item's
    /// `length_sec`, ms.
    length_ms: u64,
}

/// The current item while it plays.
#[derive(Clone, Debug)]
struct Started {
    start_ms: u64,
    /// The guard key was pressed (or there is none).
    may_stop: bool,
    /// The pauses its start made, undone when it stops: the clock
    /// (`Some(on)`: paused or resumed), and the sounds' requests in order
    /// (`true` pause, `false` resume).
    clock: Option<bool>,
    sounds: Vec<bool>,
    voices: Vec<Voice>,
    /// A video item's sounds started.
    sound_started: bool,
    /// Per picture: shown since (colour start, ms).
    shown: Vec<Option<u64>>,
    /// Its window is shown (3.3 step 2).
    window: bool,
}

/// A sequence started (2.1).
#[derive(Clone, Debug)]
struct Sequence {
    name: Vec<u8>,
    play_each_item: bool,
    global: Option<volya_engine_formats::ui::layout::StaticDesc>,
    /// The queue: items not yet removed, the current one first.
    items: std::collections::VecDeque<Item>,
    current: Option<Started>,
    active: bool,
}

/// The current and previous sequence (2.6).
#[derive(Clone, Debug, Default)]
pub struct Sequences {
    current: Option<Sequence>,
    previous: Option<Sequence>,
}

/// A sequence as the engine interface reports it.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct SequenceState {
    pub name: String,
    /// Items not yet removed, the current one included.
    pub items_left: usize,
    pub kind: Option<&'static str>,
    pub elapsed_ms: Option<u64>,
    pub may_stop: bool,
    pub grabs: bool,
    pub window: bool,
    /// The pictures shown now, by index.
    pub shown: Vec<usize>,
    pub sounds: Vec<Voice>,
}

impl Sequences {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether there is an active sequence (2.1 step 5).
    pub fn active(&self) -> bool {
        self.current.as_ref().is_some_and(|s| s.active)
    }

    /// The current sequence's state.
    pub fn state(&self, now: u64) -> Option<SequenceState> {
        let s = self.current.as_ref().filter(|s| s.active)?;
        let item = s.items.front();
        let started = s.current.as_ref();
        Some(SequenceState {
            name: String::from_utf8_lossy(&s.name).into_owned(),
            items_left: s.items.len(),
            kind: item.map(|i| match i.def.kind {
                MovieItemKind::Video { .. } => "video",
                MovieItemKind::Image { .. } => "picture",
            }),
            elapsed_ms: started.map(|c| now.saturating_sub(c.start_ms)),
            may_stop: started.is_some_and(|c| c.may_stop),
            grabs: self.grabs(),
            window: started.is_some_and(|c| c.window),
            shown: started.map_or(Vec::new(), |c| {
                (c.shown.iter().enumerate())
                    .filter_map(|(i, s)| s.map(|_| i))
                    .collect()
            }),
            sounds: started.map_or(Vec::new(), |c| c.voices.clone()),
        })
    }

    /// Whether the current item keeps the input it gets (section 5): a
    /// picture item with `grab_input` 1, a video item always.
    pub fn grabs(&self) -> bool {
        let Some(s) = self.current.as_ref().filter(|s| s.active) else {
            return false;
        };
        s.items.front().is_some_and(|i| match &i.def.kind {
            MovieItemKind::Video { .. } => true,
            MovieItemKind::Image { grab_input, .. } => *grab_input,
        })
    }

    /// Starts sequence `name` (2.1, 2.6): a current one becomes the
    /// previous one, ended at the next frame; the new one reads its items
    /// and starts the first, whose start functions the scripts called.
    /// A name with no such sequence, or one without items, starts nothing
    /// (the scripts' start is fatal then, script API P 11.1). An item that
    /// cannot be read is fatal.
    #[allow(clippy::too_many_arguments)]
    pub fn start(
        &mut self,
        name: &[u8],
        tree: &dyn Vfs,
        data: &GameData,
        now: u64,
        audio: &mut dyn AudioOut,
        host: &mut dyn Host,
    ) -> io::Result<()> {
        let decoded = volya_engine_formats::cp1251::decode(name);
        let Some(element) = data.tutorials.find(&decoded, 0) else {
            return Ok(());
        };
        let read = MovieSequence::read(element, &data.colors)
            .map_err(|e| io::Error::new(e.kind(), format!("{decoded}: {e}")))?;
        if read.items.is_empty() {
            return Ok(());
        }
        let lengths = data.lengths(tree, &read)?;
        self.begin(name, read, &lengths, data, now, audio, host);
        Ok(())
    }

    /// Starts sequence `name` read as `read`, its items lasting `lengths`
    /// seconds (after their delays), as [`Sequences::start`] does.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn begin(
        &mut self,
        name: &[u8],
        read: MovieSequence,
        lengths: &[f64],
        data: &GameData,
        now: u64,
        audio: &mut dyn AudioOut,
        host: &mut dyn Host,
    ) {
        let items = (read.items.into_iter().zip(lengths.iter().copied()))
            .map(|(def, length)| {
                let guard = match &def.kind {
                    MovieItemKind::Image {
                        guard_key: Some(g), ..
                    } if g.eq_ignore_ascii_case("any") => Guard::Any,
                    MovieItemKind::Image {
                        guard_key: Some(g), ..
                    } => {
                        let action = host.action(g);
                        Guard::Key {
                            code: host.action_key(action),
                            action,
                        }
                    }
                    _ => Guard::None,
                };
                let disabled = def.disabled_keys.iter().map(|k| host.action(k)).collect();
                Item {
                    def,
                    guard,
                    disabled,
                    length_ms: (length * 1000.0).round() as u64,
                }
            })
            .collect();
        if let Some(current) = self.current.take() {
            // 2.6: an earlier previous one is no longer referred to
            // (believed: never ended); here it is dropped, its sounds
            // stopped.
            if let Some(mut earlier) = self.previous.replace(current) {
                earlier.discard_current(audio);
            }
        }
        let mut sequence = Sequence {
            name: name.to_vec(),
            play_each_item: read.play_each_item,
            global: read.global_wnd,
            items,
            current: None,
            active: true,
        };
        sequence.start_item(data, now, audio, host);
        self.current = Some(sequence);
    }

    /// The frame step (2.2): the previous sequence ended (2.6; whether
    /// before or after the sequence's frame step is disputed, here before,
    /// our choice; an ended current one dropped); then, while the
    /// current one is active, an item not playing advances (2.3), the
    /// current item's frame step runs (3.3, 4), and with no item left the
    /// sequence ends (2.4).
    pub fn frame(
        &mut self,
        data: &GameData,
        now: u64,
        audio: &mut dyn AudioOut,
        host: &mut dyn Host,
    ) -> Result<(), String> {
        if let Some(mut previous) = self.previous.take() {
            previous.end(audio);
        }
        if self.current.as_ref().is_some_and(|s| !s.active) {
            self.current = None;
        }
        let Some(s) = self.current.as_mut() else {
            return Ok(());
        };
        if !s.playing(now) {
            s.advance(data, now, audio, host)?;
        }
        if s.items.is_empty() {
            s.end(audio);
        } else {
            s.item_frame(data, now, audio, host);
        }
        Ok(())
    }

    /// A key press while the current sequence is active (5.2): offered to
    /// the current item (its guard), dropped when its action is one of the
    /// item's disabled actions, a stop request when it is the quit key's
    /// (2.4), kept when the item grabs input, else passed on. Without an
    /// active sequence it is passed on.
    pub fn press(
        &mut self,
        press: Press,
        data: &GameData,
        now: u64,
        audio: &mut dyn AudioOut,
        host: &mut dyn Host,
    ) -> Result<Taken, String> {
        let grabs = self.grabs();
        let Some(s) = self.current.as_mut().filter(|s| s.active) else {
            return Ok(Taken::Passed);
        };
        if let (Some(item), Some(started)) = (s.items.front(), s.current.as_mut()) {
            let guarded = match item.guard {
                Guard::None => false,
                Guard::Any => true,
                Guard::Key { code, action } => match press.code {
                    Some(c) => c == code,
                    None => action.is_some() && press.action == action,
                },
            };
            if guarded {
                started.may_stop = true;
            }
            if item.disabled.contains(&press.action) {
                return Ok(Taken::Kept);
            }
        }
        if press.quit {
            s.stop_request(data, now, audio, host)?;
            return Ok(Taken::Kept);
        }
        Ok(if grabs { Taken::Kept } else { Taken::Passed })
    }

    /// The level is left (2.6, the in-game interface reset): both
    /// sequences ended, their current items discarded.
    pub fn reset(&mut self, audio: &mut dyn AudioOut) {
        for mut s in [self.previous.take(), self.current.take()]
            .into_iter()
            .flatten()
        {
            s.end(audio);
        }
    }

    /// Adds the active sequence's window and the current item's (2.2),
    /// at `ctx.clock_ms`; `animations` the colour animations (`CA`).
    pub fn draw(
        &self,
        ctx: &mut Ctx,
        scene: &mut Scene,
        animations: &ColourAnimations,
    ) -> io::Result<()> {
        let Some(s) = self.current.as_ref().filter(|s| s.active) else {
            return Ok(());
        };
        if let Some(global) = &s.global {
            let wnd = global.window.absolute(0.0, 0.0);
            for st in &global.window.auto_statics {
                let abs = st.window.absolute(wnd.x, wnd.y);
                ctx.picture(scene, LAYER_BACKGROUND, st, abs, 0.0, 0, false, None)?;
            }
        }
        let (Some(item), Some(started)) = (s.items.front(), s.current.as_ref()) else {
            return Ok(());
        };
        if !started.window {
            return Ok(());
        }
        match &item.def.kind {
            MovieItemKind::Video { texture, .. } => {
                let delay = delay_ms(&item.def.kind);
                if ctx.clock_ms >= started.start_ms + delay {
                    video_picture(ctx, scene, LAYER_VIDEO, texture, started.start_ms + delay)?;
                }
            }
            MovieItemKind::Image { pictures, .. } => {
                for (i, (p, shown)) in pictures.iter().zip(&started.shown).enumerate() {
                    let Some(since) = *shown else { continue };
                    draw_picture(ctx, scene, animations, i, p, since)?;
                }
            }
        }
        Ok(())
    }
}

/// A picture's colour animation (`CA` 4.2, as quick_info.rs reads it):
/// the colour `now_ms − start_ms` after its start; played once, past its
/// length the last frame's. Little-endian ARGB.
fn animated(entry: &Entry, cyclic: bool, start_ms: u64, now_ms: u64) -> Color {
    let e = now_ms.saturating_sub(start_ms) as f32 / 1000.0;
    let v = if cyclic || e < entry.length() {
        entry.colour_at(e).0
    } else {
        (entry.colour_at_frame(entry.frame_count - 1)).unwrap_or(0)
    };
    let [b, g, r, a] = v.to_le_bytes();
    Color::rgba(r, g, b, a)
}

/// Picture `i` of a picture item, shown since `since`: its texture and its
/// text (complex mode, 3.1), each in its colour animation's colour when it
/// has one that applies (`la_texture`, `la_text`; only the opacity with
/// `la_alpha`). The text is a string-table key (`TF` 1.4).
fn draw_picture(
    ctx: &mut Ctx,
    scene: &mut Scene,
    animations: &ColourAnimations,
    i: usize,
    p: &TimedPicture,
    since: u64,
) -> io::Result<()> {
    let entry = (p.light_anim.as_deref())
        .and_then(|n| animations.find(&crate::data::encode(n)))
        .map(|i| &animations.entries[i]);
    let now = ctx.clock_ms;
    let colour = |base: Color| match entry {
        Some(e) => {
            let c = animated(e, p.la_cyclic, since, now);
            if p.la_alpha {
                Color { a: c.a, ..base }
            } else {
                c
            }
        }
        None => base,
    };
    let abs = p.desc.window.absolute(0.0, 0.0);
    let texture = (p.desc.texture.as_ref()).map_or(Color::WHITE, |t| t.color);
    let color = (entry.is_some() && p.la_texture).then(|| colour(texture));
    let layer = format!("{LAYER_PICTURE} {i}");
    ctx.picture(scene, &layer, &p.desc, abs, 0.0, 0, false, color)?;
    let Some(key) = p.desc.text.as_ref().and_then(|t| t.key.as_deref()) else {
        return Ok(());
    };
    let (mut text_box, font) = TextBox::of_static(&p.desc, abs);
    if p.la_text {
        text_box.color = colour(text_box.color);
    }
    let text = ctx.data.text(key);
    ctx.text(scene, &format!("{LAYER_TEXT} {i}"), &text, &text_box, font)
}

/// `pause_state` or `pause_sound` `on` (compared ignoring case).
fn on(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.eq_ignore_ascii_case("on"))
}

impl Sequence {
    /// Whether the current item is playing (3.4, 4).
    fn playing(&self, now: u64) -> bool {
        let (Some(item), Some(started)) = (self.items.front(), self.current.as_ref()) else {
            return false;
        };
        let end = started.start_ms + delay_ms(&item.def.kind) + item.length_ms;
        now < end
    }

    /// Starts the queue's first item (3.2; 4), after its start functions
    /// (called by the scripts).
    fn start_item(
        &mut self,
        data: &GameData,
        now: u64,
        audio: &mut dyn AudioOut,
        host: &mut dyn Host,
    ) {
        let Some(item) = self.items.front() else {
            return;
        };
        let def = &item.def;
        let paused = host.clock_paused();
        let video = matches!(def.kind, MovieItemKind::Video { .. });
        // 3.6; for a video item, the clock and sounds together (4). The
        // "game paused" text these switch is hud-visibility's
        // (TODO(#1929)).
        let state = def.pause_state.as_deref();
        let clock = match state {
            Some(v) if v.eq_ignore_ascii_case("on") && !paused => Some(true),
            Some(v) if v.eq_ignore_ascii_case("off") && paused => Some(false),
            _ => None,
        };
        let mut sounds = Vec::new();
        if let Some(on) = clock {
            host.set_clock_paused(on);
            if video {
                sounds.push(on);
            }
        }
        if on(def.pause_sound.as_deref()) {
            sounds.push(true);
        }
        for &request in &sounds {
            host.pause_sounds(request);
        }
        let mut started = Started {
            start_ms: now,
            may_stop: matches!(item.guard, Guard::None),
            clock,
            sounds,
            voices: Vec::new(),
            sound_started: false,
            shown: Vec::new(),
            window: true,
        };
        if let MovieItemKind::Image {
            cursor_pos: [x, y],
            sound,
            pda_section,
            pictures,
            ..
        } = &def.kind
        {
            host.place_cursor([
                (x / (UI_WIDTH / 2.0) - 1.0).clamp(-1.0, 1.0),
                (y / (UI_HEIGHT / 2.0) - 1.0).clamp(-1.0, 1.0),
            ]);
            started.shown = vec![None; pictures.len()];
            if let Some(sound) = sound
                && let Ok(path) = data.aliases.path(GAME_SOUNDS, &format!("{sound}.ogg"))
            {
                // A 2D emitter at the listener, not looped, effects (3.2
                // step 6, `SP` 3.1).
                started
                    .voices
                    .extend(audio.play(&path, Playback::default()));
            }
            host.pda_section(pda_section);
        }
        self.current = Some(started);
    }

    /// The current item's frame step (3.3; 4: its sounds once its delay
    /// has passed).
    fn item_frame(
        &mut self,
        data: &GameData,
        now: u64,
        audio: &mut dyn AudioOut,
        host: &mut dyn Host,
    ) {
        let (Some(item), Some(started)) = (self.items.front(), self.current.as_mut()) else {
            return;
        };
        match &item.def.kind {
            MovieItemKind::Image {
                pictures,
                pda_section,
                ..
            } => {
                let t = now.saturating_sub(started.start_ms) as f32 / 1000.0;
                for (p, shown) in pictures.iter().zip(started.shown.iter_mut()) {
                    match (p.visible_at(t), shown.is_some()) {
                        (true, false) => *shown = Some(now),
                        (false, true) => *shown = None,
                        _ => {}
                    }
                }
                if pda_section.is_empty()
                    && let Some(open) = host.windows_open()
                {
                    started.window = !open;
                }
            }
            MovieItemKind::Video {
                sound: Some(sound), ..
            } if !started.sound_started && now >= started.start_ms + delay_ms(&item.def.kind) => {
                started.sound_started = true;
                if let Ok(files) = data.sound_files(sound) {
                    for (side, file) in files.iter().enumerate() {
                        started
                            .voices
                            .extend(audio.play(file, sound_playback(side)));
                    }
                }
            }
            MovieItemKind::Video { .. } => {}
        }
    }

    /// Asks the current item to stop (3.5, 4): `force`, or it may stop (a
    /// picture item once its guard is pressed, a video item stoppable or
    /// ended). Stopping: its window detached, its sounds stopped, its
    /// pauses undone, the PDA closed (picture items), then its stop
    /// functions, the next item's start functions with `next`.
    fn stop_item(
        &mut self,
        force: bool,
        next: bool,
        now: u64,
        audio: &mut dyn AudioOut,
        host: &mut dyn Host,
    ) -> Result<bool, String> {
        let playing = self.playing(now);
        let (Some(item), Some(started)) = (self.items.front(), self.current.as_ref()) else {
            return Ok(true);
        };
        let may = match &item.def.kind {
            MovieItemKind::Image { .. } => started.may_stop,
            MovieItemKind::Video { can_be_stopped, .. } => *can_be_stopped || !playing,
        };
        if !force && !may {
            return Ok(false);
        }
        let started = self.current.take().expect("checked above");
        for v in started.voices {
            audio.stop(v);
        }
        // 3.6: each pause its start made, undone.
        if let Some(on) = started.clock {
            host.set_clock_paused(!on);
        }
        for &request in started.sounds.iter().rev() {
            host.pause_sounds(!request);
        }
        if matches!(item.def.kind, MovieItemKind::Image { .. }) {
            host.close_pda();
        }
        host.item_stopped(next)?;
        Ok(true)
    }

    /// Advancing (2.3): the current item asked to stop without force; if
    /// it stops, it is removed and the next item, if any, starts.
    fn advance(
        &mut self,
        data: &GameData,
        now: u64,
        audio: &mut dyn AudioOut,
        host: &mut dyn Host,
    ) -> Result<(), String> {
        if self.items.is_empty() || !self.stop_item(false, true, now, audio, host)? {
            return Ok(());
        }
        self.items.pop_front();
        self.start_item(data, now, audio, host);
        Ok(())
    }

    /// A stop request (2.4).
    fn stop_request(
        &mut self,
        data: &GameData,
        now: u64,
        audio: &mut dyn AudioOut,
        host: &mut dyn Host,
    ) -> Result<(), String> {
        if self.items.is_empty() {
            self.end(audio);
        } else if self.play_each_item {
            self.advance(data, now, audio, host)?;
        } else {
            self.stop_item(true, false, now, audio, host)?;
            self.items.pop_front();
            self.end(audio);
        }
        Ok(())
    }

    /// Discards the current item without stopping it (2.5): its pictures
    /// hidden, its sounds stopped; no stop function, no pause changed.
    fn discard_current(&mut self, audio: &mut dyn AudioOut) {
        if let Some(started) = self.current.take() {
            for v in started.voices {
                audio.stop(v);
            }
        }
    }

    /// Ending (2.4): the items still queued discarded, the window gone,
    /// inactive.
    fn end(&mut self, audio: &mut dyn AudioOut) {
        self.discard_current(audio);
        self.items.clear();
        self.global = None;
        self.active = false;
    }
}

#[cfg(test)]
#[path = "sequences_tests.rs"]
mod tests;
