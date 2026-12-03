// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The sequences on synthetic sequences (docs/behavior/hud-tutorials.md).

use std::sync::Arc;

use super::*;
use crate::fixture::{self, FakeAudio};
use volya_engine_formats::ui::{ColorDefs, Resolution};
use volya_engine_formats::xml::parse;

/// What the sequences asked, in order.
#[derive(Debug, Default)]
struct FakeHost {
    paused: bool,
    calls: Vec<String>,
    windows: Option<bool>,
}

impl FakeHost {
    fn take(&mut self) -> Vec<String> {
        std::mem::take(&mut self.calls)
    }
}

/// The actions the fake knows: 0 `jump` bound to code 57, 1 `use` to 18,
/// 2 `quit` to 1.
const ACTIONS: [(&str, u16); 3] = [("jump", 57), ("use", 18), ("quit", 1)];

impl Host for FakeHost {
    fn clock_paused(&self) -> bool {
        self.paused
    }
    fn set_clock_paused(&mut self, on: bool) {
        self.paused = on;
        self.calls.push(format!("clock {on}"));
    }
    fn pause_sounds(&mut self, on: bool) {
        self.calls.push(format!("sounds {on}"));
    }
    fn place_cursor(&mut self, at: [f32; 2]) {
        self.calls.push(format!("cursor {at:?}"));
    }
    fn pda_section(&mut self, section: &str) {
        self.calls.push(format!("pda {section}"));
    }
    fn close_pda(&mut self) {
        self.calls.push("close pda".into());
    }
    fn windows_open(&self) -> Option<bool> {
        self.windows
    }
    fn item_stopped(&mut self, next: bool) -> Result<(), String> {
        self.calls.push(format!("stopped {next}"));
        Ok(())
    }
    fn action(&mut self, name: &str) -> Option<usize> {
        let a = ACTIONS
            .iter()
            .position(|(n, _)| n.eq_ignore_ascii_case(name));
        if a.is_none() {
            self.calls.push("unknown action".into());
        }
        a
    }
    fn action_key(&self, action: Option<usize>) -> u16 {
        action.map_or(0, |a| ACTIONS[a].1)
    }
}

fn key(code: u16) -> Press {
    let action = ACTIONS.iter().position(|(_, c)| *c == code);
    Press {
        code: Some(code),
        action,
        quit: code == 1,
    }
}

/// A gamepad or touch press acting as action `action`.
fn button(action: usize) -> Press {
    Press {
        code: None,
        action: Some(action),
        quit: action == 2,
    }
}

struct Run {
    tree: fixture::MemVfs,
    data: GameData,
    audio: FakeAudio,
    host: FakeHost,
    seq: Sequences,
}

/// The fixture's data with `sequences` as `game_tutorials.xml`.
fn run(sequences: &str) -> Run {
    let tree = fixture::tree();
    let mut data = fixture::data(&tree);
    data.tutorials = Arc::new(parse(sequences.as_bytes()).unwrap());
    Run {
        tree,
        data,
        audio: FakeAudio::default(),
        host: FakeHost::default(),
        seq: Sequences::new(),
    }
}

impl Run {
    /// Starts `name`, its video items lasting `lengths` seconds.
    fn begin(&mut self, name: &str, lengths: &[f64], now: u64) {
        let e = self.data.tutorials.find(name, 0).unwrap();
        let read = MovieSequence::read(e, &ColorDefs::default()).unwrap();
        let lengths: Vec<f64> = (read.items.iter().enumerate())
            .map(|(i, item)| match &item.kind {
                MovieItemKind::Image { length_sec, .. } => f64::from(*length_sec),
                MovieItemKind::Video { .. } => lengths[i],
            })
            .collect();
        let (data, audio, host) = (&self.data, &mut self.audio, &mut self.host);
        self.seq
            .begin(name.as_bytes(), read, &lengths, data, now, audio, host);
    }

    /// Starts `name` as the app does (picture items only).
    fn start(&mut self, name: &str, now: u64) {
        let (data, audio, host) = (&self.data, &mut self.audio, &mut self.host);
        (self
            .seq
            .start(name.as_bytes(), &self.tree, data, now, audio, host))
        .unwrap();
    }

    fn frame(&mut self, now: u64) {
        let (data, audio, host) = (&self.data, &mut self.audio, &mut self.host);
        self.seq.frame(data, now, audio, host).unwrap();
    }

    fn press(&mut self, press: Press, now: u64) -> Taken {
        let (data, audio, host) = (&self.data, &mut self.audio, &mut self.host);
        self.seq.press(press, data, now, audio, host).unwrap()
    }

    fn state(&self, now: u64) -> Option<SequenceState> {
        self.seq.state(now)
    }

    fn scene(&self, now: u64) -> Scene {
        let r = Resolution::new(1024, 768);
        let mut assets = fixture::assets();
        let mut ctx = Ctx {
            tree: &self.tree,
            data: &self.data,
            assets: &mut assets,
            resolution: r,
            surface: crate::draw::Surface::screen(r),
            clock_ms: now,
        };
        let mut scene = Scene::new(r);
        let animations = ColourAnimations {
            version: 1,
            entries: vec![Entry {
                name: b"fade".to_vec(),
                frame_rate: 10.0,
                frame_count: 11,
                keys: vec![(0, 0x0000_0000), (10, 0xff00_0000)],
            }],
        };
        self.seq.draw(&mut ctx, &mut scene, &animations).unwrap();
        scene
    }
}

const TWO_ITEMS: &str = r#"<window>
<hint>
  <global_wnd x="0" y="0" width="1024" height="768"/>
  <item><length_sec>2</length_sec><sound>v\one</sound><pda_section>pda_map</pda_section>
    <cursor_pos x="512" y="0"/>
    <main_wnd>
      <auto_static start_time="0" length_sec="1" x="10" y="20" width="100" height="50"><texture>ui_asus_01</texture><text>st_hint</text></auto_static>
      <auto_static start_time="1" length_sec="10" x="10" y="20" width="100" height="50" light_anim="fade" la_alpha="1"><texture>ui_asus_02</texture></auto_static>
    </main_wnd></item>
  <item><length_sec>1</length_sec><grab_input>0</grab_input><main_wnd/></item>
</hint>
<empty><global_wnd/></empty>
</window>"#;

/// 2.1, 3.2, 3.4, 2.3, 2.4: the first item starts with the sequence (the
/// cursor, its sound, its PDA section); it plays for `length_sec`, then
/// stops (the PDA closed, then its stop functions and the next item's
/// start functions) and the next starts; after the last the sequence ends
/// in the same frame.
#[test]
fn items_play_for_their_length_one_after_the_other() {
    let mut r = run(TWO_ITEMS);
    r.start("hint", 1000);
    assert_eq!(
        r.host.take(),
        ["cursor [0.0, -1.0]", "pda pda_map"],
        "the cursor at (512, 0) of 1024 × 768"
    );
    let (_, path, playback) = &r.audio.started[0];
    assert_eq!(path, "gamedata\\sounds\\v\\one.ogg");
    assert_eq!(*playback, Playback::default(), "effects, centred, once");
    let st = r.state(1000).unwrap();
    assert_eq!(
        (st.name.as_str(), st.items_left, st.kind),
        ("hint", 2, Some("picture"))
    );
    assert!(st.grabs, "grab_input defaults to 1");
    r.frame(2999);
    assert_eq!(r.state(2999).unwrap().items_left, 2, "still playing");
    r.frame(3000);
    assert_eq!(
        r.host.take(),
        ["close pda", "stopped true", "cursor [1.0, 1.0]", "pda "],
        "stopped, then the next item starts"
    );
    assert!(r.audio.playing.is_empty(), "its sound cut off");
    let st = r.state(3000).unwrap();
    assert_eq!(
        (st.items_left, st.elapsed_ms, st.grabs),
        (1, Some(0), false)
    );
    r.frame(4000);
    assert_eq!(r.host.take(), ["close pda", "stopped true"]);
    assert!(!r.seq.active() && r.state(4000).is_none(), "ended at once");
}

/// A name the file lacks, or a sequence without items, starts nothing
/// (the scripts' start is fatal, script API P 11.1).
#[test]
fn a_sequence_without_items_starts_nothing() {
    let mut r = run(TWO_ITEMS);
    r.start("missing", 0);
    r.start("empty", 0);
    assert!(!r.seq.active());
}

/// 3.3: each picture visible strictly inside its time, its colour
/// animation started when it is shown; the text drawn in its picture.
#[test]
fn pictures_show_in_their_time() {
    let mut r = run(TWO_ITEMS);
    r.start("hint", 0);
    r.frame(0);
    assert!(r.state(0).unwrap().shown.is_empty(), "strictly after 0 s");
    r.frame(500);
    assert_eq!(r.state(500).unwrap().shown, [0]);
    let scene = r.scene(500);
    assert!(scene.first("sequence picture 0").is_some());
    assert!(scene.first("sequence text 0").is_some(), "its text");
    r.frame(1000);
    assert!(
        r.state(1000).unwrap().shown.is_empty(),
        "strictly before 1 s"
    );
    r.frame(1200);
    assert_eq!(r.state(1200).unwrap().shown, [1]);
    // Shown at 1.2 s: 0.5 s later, frame 5 of the fade, half opaque.
    let p = r.scene(1700);
    let alpha = p.first("sequence picture 1").unwrap().color.a;
    assert_eq!(alpha, 127, "the animation from its showing");
}

/// 3.3 step 2: an item without `pda_section` hides its window while one of
/// the windows is open, and draws nothing; one with a value leaves it.
#[test]
fn an_item_without_a_pda_section_hides_under_the_windows() {
    let mut r = run(TWO_ITEMS);
    r.start("hint", 0);
    r.host.windows = Some(true);
    r.frame(500);
    assert!(
        r.state(500).unwrap().window,
        "pda_section given: left as is"
    );
    r.frame(2000);
    r.frame(2001);
    assert!(!r.state(2001).unwrap().window, "hidden");
    r.host.windows = Some(false);
    r.frame(2002);
    assert!(r.state(2002).unwrap().window);
    r.host.windows = Some(true);
    r.frame(2003);
    assert!(r.scene(2003).sprites.is_empty(), "nothing drawn");
}

const GUARDED: &str = r#"<window>
<jump_hint><item><length_sec>1</length_sec><guard_key>JUMP</guard_key><grab_input>0</grab_input>
  <disabled_key>use</disabled_key><disabled_key>no_such_action</disabled_key></item></jump_hint>
<any_hint><play_each_item>1</play_each_item><item><guard_key>any</guard_key></item><item><length_sec>5</length_sec></item></any_hint>
</window>"#;

/// 3.5, 5.2: an item with a guard ends once its time is over and its
/// key was pressed, in either order; the guard is the action's key code
/// (a gamepad or touch press acting as the action too, our design).
#[test]
fn a_guard_key_holds_the_item_until_pressed() {
    let mut r = run(GUARDED);
    r.start("jump_hint", 0);
    assert_eq!(
        r.host.take(),
        ["unknown action", "cursor [1.0, 1.0]", "pda "]
    );
    r.frame(5000);
    assert!(r.seq.active(), "time over, no key yet");
    assert_eq!(
        r.press(key(18), 5000),
        Taken::Kept,
        "use is disabled: dropped"
    );
    // An unknown action is no action: an unbound key is dropped too.
    assert_eq!(r.press(key(99), 5000), Taken::Kept);
    r.frame(5001);
    assert!(r.seq.active());
    assert_eq!(
        r.press(key(57), 5001),
        Taken::Passed,
        "the guard noted, passed on"
    );
    r.frame(5002);
    assert!(!r.seq.active());
    // Pressed first, then the time runs out; by the gamepad.
    let mut r = run(GUARDED);
    r.start("jump_hint", 0);
    r.press(button(0), 100);
    r.frame(999);
    assert!(r.seq.active());
    r.frame(1000);
    assert!(!r.seq.active());
}

/// `any`: any press; with `play_each_item` the quit key advances, which
/// the item refuses until it may stop.
#[test]
fn any_key_and_play_each_item() {
    let mut r = run(GUARDED);
    r.start("any_hint", 0);
    r.host.take();
    // Refused while no key was pressed since its start.
    r.frame(1);
    assert_eq!(r.state(1).unwrap().items_left, 2);
    assert!(r.host.take().is_empty());
    // The quit press is offered to the item first (5.2 step 1): it may
    // stop, and the stop request advances.
    assert_eq!(r.press(key(1), 2), Taken::Kept, "a stop request");
    assert_eq!(
        r.host.take(),
        ["close pda", "stopped true", "cursor [1.0, 1.0]", "pda "]
    );
    // The second item may stop at once: quit advances past it and ends.
    r.press(key(1), 10);
    assert_eq!(r.host.take(), ["close pda", "stopped true"]);
    r.frame(11);
    assert!(!r.seq.active());
}

/// 2.4, 5.2: with `play_each_item` off the quit key stops the current item
/// with force (its stop functions, no next item) and ends the sequence.
#[test]
fn quit_ends_a_sequence_without_play_each_item() {
    let mut r = run(TWO_ITEMS);
    r.start("hint", 0);
    r.host.take();
    assert_eq!(r.press(key(57), 10), Taken::Kept, "grab_input: kept");
    assert_eq!(
        r.press(button(2), 20),
        Taken::Kept,
        "the touch or gamepad Menu"
    );
    assert_eq!(r.host.take(), ["close pda", "stopped false"]);
    assert!(!r.seq.active() && r.audio.playing.is_empty());
    r.frame(30);
    assert!(r.host.take().is_empty(), "nothing more");
    assert_eq!(r.press(key(1), 40), Taken::Passed, "no sequence: passed on");
}

const PAUSES: &str = r#"<window>
<on><item><length_sec>1</length_sec><pause_state>ON</pause_state><pause_sound>on</pause_sound></item></on>
<off><item><length_sec>1</length_sec><pause_state>off</pause_state></item></off>
<movie><play_each_item>1</play_each_item>
  <item type="video"><pause_state>on</pause_state><can_be_stopped>off</can_be_stopped><sound>v\logo</sound><delay>1</delay>
    <video_wnd x="0" y="0" width="1024" height="768"><texture x="0" y="1" width="720" height="484">intro\logo</texture></video_wnd></item>
</movie>
</window>"#;

/// 3.6: `pause_state` `on` pauses a running clock and resumes it at the
/// stop; `pause_sound` pauses sounds; `off` resumes a paused clock and
/// pauses it again at the stop.
#[test]
fn pauses_are_made_and_undone() {
    let mut r = run(PAUSES);
    r.start("on", 0);
    assert_eq!(
        r.host.take(),
        ["clock true", "sounds true", "cursor [1.0, 1.0]", "pda "]
    );
    r.frame(1000);
    assert_eq!(
        r.host.take(),
        ["clock false", "sounds false", "close pda", "stopped true"]
    );
    // Already paused: `on` changes nothing.
    r.host.paused = true;
    r.start("on", 2000);
    r.frame(3000);
    assert!(r.host.take().iter().all(|c| !c.starts_with("clock")));
    r.start("off", 4000);
    assert_eq!(r.host.take()[0], "clock false");
    r.frame(5000);
    assert!(r.host.take().contains(&"clock true".to_owned()));
}

/// 2.5, 2.6: a sequence started over a current one makes it the previous
/// one, ended at the next frame: its item discarded, its sound stopped,
/// its pauses kept, no stop function.
#[test]
fn a_replaced_sequence_is_discarded_unstopped() {
    let both = TWO_ITEMS.replace("</window>", "") + PAUSES.trim_start_matches("<window>");
    let mut r = run(&both);
    r.start("hint", 0);
    r.start("on", 10);
    assert_eq!(r.state(10).unwrap().name, "on");
    assert_eq!(r.audio.playing.len(), 1, "the hint's sound until the frame");
    r.host.take();
    r.frame(20);
    assert!(r.audio.playing.is_empty(), "discarded");
    assert!(
        r.host.take().is_empty(),
        "no stop function, no pause undone"
    );
    assert!(r.host.paused);
}

/// 4: a video item grabs input, refuses quit while it plays without
/// `can_be_stopped`, starts its sound pair after its delay and pauses the
/// clock and sounds together; it ends with its length.
#[test]
fn a_video_item() {
    let mut r = run(PAUSES);
    r.begin("movie", &[3.0], 0);
    assert_eq!(
        r.host.take(),
        ["clock true", "sounds true"],
        "no cursor, no PDA"
    );
    assert!(r.seq.grabs());
    r.frame(999);
    assert!(r.audio.started.is_empty(), "the delay");
    assert!(r.scene(999).first(LAYER_VIDEO).is_none());
    r.frame(1000);
    let sides: Vec<&str> = r.audio.started.iter().map(|(_, p, _)| p.as_str()).collect();
    assert_eq!(
        sides,
        [
            "gamedata\\sounds\\v\\logo_l.ogg",
            "gamedata\\sounds\\v\\logo_r.ogg"
        ]
    );
    assert!(r.scene(1000).first(LAYER_VIDEO).is_some());
    assert_eq!(r.press(key(1), 2000), Taken::Kept);
    assert!(r.seq.active(), "can_be_stopped off: refused while playing");
    r.frame(4000);
    assert_eq!(
        r.host.take(),
        ["clock false", "sounds false", "stopped true"],
        "no PDA"
    );
    assert!(!r.seq.active() && r.audio.playing.is_empty());
}

/// 2.6: leaving the level ends both sequences.
#[test]
fn reset_ends_everything() {
    let mut r = run(TWO_ITEMS);
    r.start("hint", 0);
    r.seq.reset(&mut r.audio);
    assert!(!r.seq.active() && r.audio.playing.is_empty());
}
