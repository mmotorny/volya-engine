// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Grenades and the bolt in the player's hands
//! (docs/behavior/throwing-hands.md, WP-14, cited by section): their data
//! (1), hand states, take out, put away and the holder's take (2), the
//! entries (3), the end handler and the client update (4), the keys, the
//! held object and the throw (5), what comes next into the hands (6),
//! putting a grenade away during a throw (7) and the force indicator's
//! value (9). Motions are played and timed as weapons' are
//! (weapon-states.md 3.2, [`Cycle::delay`]).
//!
//! The holder here is always the player, whose items are local, in single
//! play whose server has a client (1, 12: believed). Event 19 (a hand-state
//! request) and event 3 (the held object's release) come back at the
//! throwable's next client update, in the order sent; event 1 (the held
//! object's arrival) as soon as the level has made it
//! ([`Inventory::held_arrived`]), and the server's event 34 for the next
//! grenade at once: our choices, the spec leaving when they come back
//! unestablished (12). A change of the player's sprint flag does nothing
//! to a throwable (2).
//! The motions played are started on the first-person model through the
//! throwable's hud state ([`HudState`], hud-first-person-model.md), which
//! the level's first-person model takes and places.
// TODO(#1712): the review gaps: a thrown grenade's own physics shell
// deleted before 6.2.

use std::collections::VecDeque;
use std::io;
use std::sync::Arc;

use crate::character::active_slot::HandKind;
use crate::character::inventory::{GRENADE_SLOT, Inventory, InventoryItem, Place};
use crate::collision::geometry::Vec3;
use crate::config::{Config, value};
use crate::first_person_model::HudState;
use crate::physics::launch;

use super::{Cycle, ModelCycles, Played, WeaponAction};

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

/// The hand states (section 2; 7 has no entry).
pub mod state {
    pub const HIDDEN: u8 = 0;
    pub const SHOWING: u8 = 1;
    pub const IDLE: u8 = 2;
    pub const THROW_BEGIN: u8 = 3;
    pub const THROW_IDLE: u8 = 4;
    pub const THROW_ACT: u8 = 5;
    pub const THROW_END: u8 = 6;
    pub const HIDING: u8 = 8;
    pub const PLAYING: u8 = 9;
}

use state::*;

/// Idle longer than this, in milliseconds, plays the playing motion once
/// (4 step 3).
pub const IDLE_PLAYING_AFTER: u32 = 10_000;

/// The hud keys of each state's motion (1, 2), by hand state.
const MOTION_KEYS: [(u8, &str); 8] = [
    (SHOWING, "anim_show"),
    (HIDING, "anim_hide"),
    (IDLE, "anim_idle"),
    (PLAYING, "anim_playing"),
    (THROW_BEGIN, "anim_throw_begin"),
    (THROW_IDLE, "anim_throw_idle"),
    (THROW_ACT, "anim_throw_act"),
    (THROW_END, "anim_throw_end"),
];

/// What a throwable's section and hud section give it (1), with the
/// cycles its hud keys name in its first-person model.
#[derive(Clone, Debug, PartialEq)]
pub struct ThrowConfig {
    pub force_min: f32,
    pub force_const: f32,
    pub force_max: f32,
    pub force_grow_speed: f32,
    /// Milliseconds (PH-17, WP-15).
    pub destroy_time: u32,
    /// Each state's motion: the cycle its key names, when the model has it.
    motions: Vec<(u8, Option<Cycle>)>,
}

impl ThrowConfig {
    /// The keys of throwable section `section` (1): from the item's section
    /// `force_min`, `force_const`, `force_max`, `force_grow_speed`,
    /// `destroy_time` (a grenade's `snd_checkout` too), from its hud
    /// section one motion name per state, looked up in `cycles` (its
    /// first-person model's, motion-playback.md 3.4). A missing key is an
    /// error of reading the configuration.
    // TODO(#141): `snd_checkout` is S18's sound and `snd_playing` (read
    // only when present; no section has it) its key's; neither is played.
    // TODO(#1758, #1764): `grenade_remove_time` and
    // `detonation_threshold_hit` are WP-21's and WP-15's.
    pub fn read(system: &Config, section: &str, cycles: &ModelCycles) -> io::Result<Self> {
        let s =
            (system.section(section)).ok_or_else(|| invalid(format!("no section [{section}]")))?;
        let float = |key: &str| s.read(key).map(value::float);
        if matches!(s.read("class")?, "G_F1" | "G_RGD5") {
            s.read("snd_checkout")?;
        }
        let hud_name = s.read("hud")?;
        let hud = (system.section(hud_name))
            .ok_or_else(|| invalid(format!("no section [{hud_name}]")))?;
        let mut motions = Vec::new();
        for (state, key) in MOTION_KEYS {
            // TODO(#1840): a name the model lacks is unestablished; it plays
            // nothing here.
            motions.push((state, cycles.cycle(hud.read(key)?).cloned()));
        }
        Ok(Self {
            force_min: float("force_min")?,
            force_const: float("force_const")?,
            force_max: float("force_max")?,
            force_grow_speed: float("force_grow_speed")?,
            destroy_time: value::int(s.read("destroy_time")?) as u32,
            motions,
        })
    }

    /// Keys and motions given directly (tests).
    pub fn new(forces: [f32; 4], destroy_time: u32, motions: Vec<(u8, Option<Cycle>)>) -> Self {
        let [force_min, force_const, force_max, force_grow_speed] = forces;
        Self {
            force_min,
            force_const,
            force_max,
            force_grow_speed,
            destroy_time,
            motions,
        }
    }

    fn motion(&self, state: u8) -> Option<&Cycle> {
        (self.motions.iter())
            .find(|(s, _)| *s == state)
            .and_then(|(_, c)| c.as_ref())
    }
}

/// What a throwable reads of its holder, the player, and of the engine:
/// the inventory keeps it for the frame ([`Inventory::set_throw_holder`]).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ThrowHolder {
    /// `time_global()`, milliseconds.
    pub now: u32,
    /// `time_delta`, milliseconds (script-api-engine-services.md).
    pub time_delta: u32,
    /// The player is not alive (health 0 or less; creature-vision.md).
    pub dead: bool,
    /// The player's object id.
    pub id: u16,
    /// The position and direction of the player's camera manager
    /// (weapon-firing.md 6.1), the rotation rows R[0], R[1], R[2] of its
    /// transform and its `missile_throw_offset` (physics-throwing.md 1,
    /// 2).
    pub eye: Vec3,
    pub look: Vec3,
    pub rows: [Vec3; 3],
    pub offset: Vec3,
}

impl ThrowHolder {
    /// The point and direction the player supplies a throwable in its
    /// active slot (physics-throwing.md 2).
    fn aim(&self) -> Aim {
        Aim {
            point: launch::launch_point(self.eye, self.rows, self.offset),
            direction: self.look,
        }
    }
}

/// A launch's point and direction (physics-throwing.md 2).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aim {
    pub point: Vec3,
    /// Not made a unit vector.
    pub direction: Vec3,
}

/// The throwable kinds (1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThrowKind {
    /// `G_F1`, `G_RGD5`.
    Grenade,
    /// `II_BOLT`.
    Bolt,
}

/// An event a throwable sent that comes back at its next client update.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Sent {
    /// Event 19 with a hand state (2).
    HandState(u8),
    /// Event 3 for a held object, with what the throw gave it (5.2 step 3).
    Release(Launch),
}

/// What the throw hands the held object (5.2 steps 1, 2), handed on when
/// it leaves the throwable (step 3): its launch is PH-17's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Launch {
    /// The throwable it leaves.
    pub throwable: u16,
    /// The held object.
    pub object: u16,
    /// Its force: the launch speed (physics-throwing.md 4).
    pub force: f32,
    /// Its destroy time, `time_global()` milliseconds (WP-15, PH-17).
    pub destroy_time: u32,
    /// A grenade's holder, passed to its explosive part (believed the
    /// explosion's initiator, WP-16); none for the bolt.
    pub initiator: Option<u16>,
    /// Its point and direction from the player, the throwable being in
    /// its active slot; none otherwise, the throwable's own position and
    /// third axis giving them (physics-throwing.md 2).
    pub aim: Option<Aim>,
}

/// What the player's throwables hand the level.
#[derive(Clone, Debug, PartialEq)]
pub enum ThrowEvent {
    /// A held object of section `section` is to be spawned with throwable
    /// `throwable` as its parent (5.1); its arrival is
    /// [`Inventory::held_arrived`].
    SpawnHeld { throwable: u16, section: String },
    /// A held object left its throwable (5.2 step 3).
    Launched(Launch),
    /// A grenade's throw begins: its `snd_checkout` starts (3; S18).
    Checkout { throwable: u16 },
    /// A thrown grenade asked for its own destruction (6.2 step 3) and left
    /// the inventory; its log line is `Destroying local grenade[<id>][<frame>]`.
    Destroyed { id: u16 },
}

/// What a throwable's own handling leaves for the inventory and the level.
#[derive(Clone, Debug, PartialEq)]
enum Effect {
    SpawnHeld,
    Launched(Launch),
    Checkout,
    /// A thrown grenade entered hidden (6.2).
    ThrownHidden,
}

/// The armed end report (weapon-states.md 3.2): due time and the state that
/// played the motion; the throwable is always its receiver (2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct EndReport {
    due: u32,
    state: u8,
}

/// A grenade or the bolt and its state in the hands (sections 2–7).
#[derive(Clone, Debug, PartialEq)]
pub struct Throwable {
    pub kind: ThrowKind,
    /// Its object id.
    pub id: u16,
    /// The hand state (2).
    pub state: u8,
    /// The next state, which a request records.
    pub next: u8,
    /// Events sent and not yet come back, oldest first.
    sent: VecDeque<Sent>,
    /// The busy flag (weapon-states.md 4).
    pub busy: bool,
    report: Option<EndReport>,
    /// Milliseconds in the current hand state (2, 4).
    pub state_time: u32,
    pub force: f32,
    /// A release is wanted.
    pub throw_flag: bool,
    pub constant_force: bool,
    /// The object that will fly (5.1).
    pub held: Option<u16>,
    /// A grenade that has been thrown (5.2 step 4).
    pub thrown: bool,
    /// The visible flag.
    pub visible: bool,
    /// The first-person model's hud state and marks
    /// (hud-first-person-model.md 1.3, 2).
    pub hud: HudState,
    /// The motion last played.
    pub played: Option<Played>,
    /// Its keys and motions, once loaded; without them it plays nothing
    /// and its forces are 0.
    pub config: Option<Arc<ThrowConfig>>,
    effects: Vec<Effect>,
}

impl Throwable {
    /// The throwable of class id `class`, `None` for another class (1).
    pub fn of(class: &str, id: u16) -> Option<Self> {
        let kind = match class {
            "G_F1" | "G_RGD5" => ThrowKind::Grenade,
            "II_BOLT" => ThrowKind::Bolt,
            _ => return None,
        };
        Some(Self::new(kind, id))
    }

    /// A throwable as set up and taken by its holder (2): hidden, the
    /// flags cleared, force 0, no held object, invisible, its model marked
    /// hidden.
    pub fn new(kind: ThrowKind, id: u16) -> Self {
        Self {
            kind,
            id,
            state: HIDDEN,
            next: HIDDEN,
            sent: VecDeque::new(),
            busy: false,
            report: None,
            state_time: 0,
            force: 0.0,
            throw_flag: false,
            constant_force: false,
            held: None,
            thrown: false,
            visible: false,
            hud: HudState::new(),
            played: None,
            config: None,
            effects: Vec::new(),
        }
    }

    fn grenade(&self) -> bool {
        self.kind == ThrowKind::Grenade
    }

    fn forces(&self) -> (f32, f32, f32, f32) {
        self.config.as_ref().map_or((0.0, 0.0, 0.0, 0.0), |c| {
            (c.force_min, c.force_const, c.force_max, c.force_grow_speed)
        })
    }

    /// A request (2): the next state recorded and event 19 sent.
    pub fn request(&mut self, state: u8) {
        self.next = state;
        self.sent.push_back(Sent::HandState(state));
    }

    /// The hand states requested and not yet come back, oldest first.
    pub fn requested(&self) -> impl Iterator<Item = u8> + '_ {
        self.sent.iter().filter_map(|s| match s {
            Sent::HandState(state) => Some(*state),
            Sent::Release(_) => None,
        })
    }

    /// Whether an end report is armed, and when it is due.
    pub fn report_due(&self) -> Option<u32> {
        self.report.map(|r| r.due)
    }

    /// Free: hidden (active-slot.md 3.1).
    pub fn free(&self) -> bool {
        self.state == HIDDEN
    }

    /// Putting away: hiding (active-slot.md 3.1).
    pub fn putting_away(&self) -> bool {
        self.state == HIDING
    }

    /// **Take out** (2): a grenade cancels any armed end report, requests
    /// showing, is idle at once (no entry) and clears its model's hidden
    /// mark; the bolt requests showing only.
    pub fn take_out(&mut self) {
        if !self.grenade() {
            self.request(SHOWING);
            return;
        }
        self.report = None;
        self.request(SHOWING);
        self.state = IDLE;
        self.next = IDLE;
        self.hud.hidden = false;
    }

    /// **Put away** (2): a grenade first runs section 7, requests hiding,
    /// is hidden at once (no entry) and marks its model hidden; the bolt
    /// requests hiding only (single play).
    pub fn put_away(&mut self, holder: &ThrowHolder) {
        if !self.grenade() {
            self.request(HIDING);
            return;
        }
        if matches!(self.state, THROW_BEGIN | THROW_IDLE | THROW_ACT) && self.held.is_some() {
            // 7: thrown first, at the force as it is, but 0 and not
            // constant when the player is dead; the end report cancelled.
            self.report = None;
            if holder.dead {
                self.constant_force = false;
                self.force = 0.0;
            }
            // Not the active item: no aim (physics-throwing.md 2).
            self.throw(holder, false);
        }
        self.request(HIDING);
        self.state = HIDDEN;
        self.next = HIDDEN;
        self.hud.hidden = true;
    }

    /// The force indicator's progress (9): in throw idle with the throw
    /// flag clear (held by the player), (force − `force_min`) /
    /// (`force_max` − `force_min`); not drawn otherwise.
    pub fn indicator(&self) -> Option<f32> {
        if self.state != THROW_IDLE || self.throw_flag {
            return None;
        }
        let (min, _, max, _) = self.forces();
        Some((self.force - min) / (max - min))
    }

    /// An action offered to the throwable in the hands (5.1): it takes
    /// `wpn_fire` and `wpn_zoom`, pressed and released; whether it took
    /// `action`.
    pub fn action(&mut self, action: WeaponAction) -> bool {
        match action {
            WeaponAction::FirePress => {
                self.constant_force = true;
                self.throw_flag = true;
                if self.state == IDLE {
                    self.request(THROW_BEGIN);
                }
            }
            WeaponAction::FireRelease => self.constant_force = true,
            WeaponAction::ZoomPress => {
                self.constant_force = false;
                self.throw_flag = false;
                match self.state {
                    IDLE => self.request(THROW_BEGIN),
                    THROW_IDLE => self.throw_flag = true,
                    _ => {}
                }
            }
            WeaponAction::ZoomRelease => {
                self.constant_force = false;
                if matches!(self.state, IDLE | THROW_BEGIN | THROW_IDLE) {
                    self.throw_flag = true;
                    if self.state == THROW_IDLE {
                        self.request(THROW_ACT);
                    }
                }
            }
            _ => return false,
        }
        true
    }

    /// The throwable's **client update** (4) with `holder`: first the
    /// events sent before it come back (event 19 switching the hand state,
    /// event 3 releasing its object); then the state time grows, a due end
    /// report is delivered, a long idle plays the playing motion and throw
    /// idle lets go or grows the force.
    pub fn update(&mut self, holder: &ThrowHolder) {
        for sent in std::mem::take(&mut self.sent) {
            match sent {
                Sent::HandState(state) => self.switch(state, holder),
                Sent::Release(launch) => {
                    // 5.2 step 3: no longer held, if still the held object.
                    if self.held == Some(launch.object) {
                        self.held = None;
                    }
                    self.effects.push(Effect::Launched(launch));
                }
            }
        }
        self.state_time = self.state_time.wrapping_add(holder.time_delta);
        if let Some(r) = self.report
            && holder.now > r.due
        {
            self.report = None;
            self.end(r.state, holder);
        }
        match self.state {
            IDLE if self.state_time > IDLE_PLAYING_AFTER => self.switch(PLAYING, holder),
            THROW_IDLE if self.throw_flag => self.request(THROW_ACT),
            THROW_IDLE => {
                // The holder is the player: the force grows (32-bit floats).
                let (min, _, max, grow) = self.forces();
                let grown = self.force + holder.time_delta as f32 * grow * 0.001;
                self.force = grown.max(min).min(max);
            }
            _ => {}
        }
    }

    /// Event 1: object `object` came to the throwable and is its held
    /// object (5.1).
    pub fn arrive(&mut self, object: u16) {
        self.held = Some(object);
    }

    /// The hand state becomes `state` at once (2): the state time 0, then
    /// its entry (3).
    fn switch(&mut self, state: u8, holder: &ThrowHolder) {
        self.state = state;
        self.state_time = 0;
        self.entry(state, holder.now);
    }

    /// The entries (3) at `time_global()` `now`.
    fn entry(&mut self, state: u8, now: u32) {
        match state {
            HIDDEN => {
                if self.grenade() && self.thrown {
                    self.effects.push(Effect::ThrownHidden);
                }
                self.report = None;
                self.hud.hidden = true;
                // It has a holder: invisible and disabled.
                self.visible = false;
                self.busy = false;
            }
            SHOWING => {
                self.busy = true;
                self.play(false, now);
            }
            IDLE => {
                self.busy = false;
                self.play(true, now);
            }
            THROW_BEGIN => {
                self.busy = true;
                self.force = self.forces().0;
                if self.grenade() {
                    self.effects.push(Effect::Checkout);
                }
                self.play(true, now);
            }
            THROW_IDLE => self.play(true, now),
            THROW_ACT => {
                self.busy = true;
                self.throw_flag = false;
                self.play(true, now);
            }
            THROW_END | HIDING => {
                self.busy = true;
                self.play(true, now);
            }
            // TODO(#141): `snd_playing` at its position (no section has
            // it).
            PLAYING => self.play(true, now),
            _ => {}
        }
    }

    /// The end handler (4) with the reported state.
    fn end(&mut self, reported: u8, holder: &ThrowHolder) {
        match reported {
            SHOWING => {
                self.visible = true;
                self.switch(IDLE, holder);
            }
            PLAYING => self.switch(IDLE, holder),
            THROW_BEGIN => {
                self.spawn_held_if_needed(holder);
                let next = if self.throw_flag {
                    THROW_ACT
                } else {
                    THROW_IDLE
                };
                self.request(next);
            }
            THROW_ACT => {
                self.throw(holder, true);
                self.switch(THROW_END, holder);
            }
            THROW_END => match self.kind {
                // 6.1: the next bolt shown.
                ThrowKind::Bolt => self.switch(SHOWING, holder),
                // 6.2.
                ThrowKind::Grenade => self.request(HIDDEN),
            },
            HIDING => {
                self.visible = false;
                self.switch(HIDDEN, holder);
            }
            _ => {}
        }
    }

    /// 5.1: at the end of throw begin, without a held object, a new one is
    /// spawned when its holder (the player, not a throwable) is alive.
    fn spawn_held_if_needed(&mut self, holder: &ThrowHolder) {
        if self.held.is_none() && !holder.dead {
            self.effects.push(Effect::SpawnHeld);
        }
    }

    /// **The throw** (5.2), the holder being the player, the throwable in
    /// its active slot when `in_hands` (physics-throwing.md 2).
    fn throw(&mut self, holder: &ThrowHolder, in_hands: bool) {
        let Some(object) = self.held else {
            return;
        };
        if self.grenade() && self.thrown {
            return;
        }
        let (min, constant, _, _) = self.forces();
        let destroy_time = (self.config.as_ref()).map_or(0, |c| c.destroy_time);
        // Step 1, divided by a factor that is always 1.
        let destroy_time = holder.now.wrapping_add(destroy_time);
        // Step 2.
        let force = if self.constant_force {
            constant
        } else {
            self.force
        };
        self.force = min;
        // Step 3: event 3.
        self.sent.push_back(Sent::Release(Launch {
            throwable: self.id,
            object,
            force,
            destroy_time,
            initiator: self.grenade().then_some(holder.id),
            aim: in_hands.then(|| holder.aim()),
        }));
        // Step 4; the bolt's spawn tests only the spawn's own conditions
        // (disputed in review), which hold here.
        match self.kind {
            ThrowKind::Grenade => self.thrown = true,
            ThrowKind::Bolt => self.effects.push(Effect::SpawnHeld),
        }
    }

    /// **Playing** the current state's motion (2, weapon-states.md 3.2) at
    /// `now`, `mixing` or not, the throwable the receiver: the state recorded, the
    /// motion started on the first-person model, the end report armed for
    /// its delay (none for 0). Without its configuration, or a motion the
    /// model lacks, nothing.
    fn play(&mut self, mixing: bool, now: u32) {
        let Some(cycle) = (self.config.as_ref()).and_then(|c| c.motion(self.state)) else {
            return;
        };
        let delay = cycle.delay();
        self.hud.play(&cycle.name, mixing);
        self.played = Some(Played {
            motion: cycle.name.clone(),
            mixing,
        });
        self.report = (delay > 0).then_some(EndReport {
            due: now.wrapping_add(delay),
            state: self.state,
        });
    }
}

impl Inventory {
    /// The player as its throwables read it this frame (before its actions
    /// and its client updates).
    pub fn set_throw_holder(&mut self, holder: ThrowHolder) {
        self.slot_state.throw_holder = holder;
    }

    /// The throwable in the hands, if the item in the active slot is one.
    pub fn throwable_in_hands(&self) -> Option<&Throwable> {
        self.item(self.in_hands()?)?.throwable.as_ref()
    }

    /// A weapon action of the player offered to the item in the hands
    /// (active-slot.md 4.1): a throwable takes `wpn_fire` and `wpn_zoom`
    /// (5.1); a `wpn_next` press a grenade did not take switches the
    /// grenade type (active-slot.md 7).
    pub fn throwable_action(&mut self, action: WeaponAction) {
        let Some(id) = self.in_hands() else {
            return;
        };
        let Some(t) = (self.items.iter_mut())
            .find(|i| i.id == id)
            .and_then(|i| i.throwable.as_mut())
        else {
            return;
        };
        if !t.action(action) && action == WeaponAction::NextPress && t.kind == ThrowKind::Grenade {
            self.switch_grenade_type();
        }
    }

    /// The client updates (4) of the player's throwables, every one in the
    /// inventory, with the holder of [`Self::set_throw_holder`]: what they
    /// hand the level. A thrown grenade entering hidden runs 6.2 here: the
    /// after-throw rule ([`Inventory::after_throw`]), then it leaves the
    /// inventory, destroyed.
    pub fn update_throwables(&mut self) -> Vec<ThrowEvent> {
        let holder = self.slot_state.throw_holder;
        let ids: Vec<u16> = (self.items.iter())
            .filter(|i| i.throwable.is_some())
            .map(|i| i.id)
            .collect();
        let mut out = Vec::new();
        for id in ids {
            let Some(item) = self.items.iter_mut().find(|i| i.id == id) else {
                continue;
            };
            let section = item.config.section.clone();
            let Some(t) = item.throwable.as_mut() else {
                continue;
            };
            t.update(&holder);
            for effect in std::mem::take(&mut t.effects) {
                match effect {
                    Effect::SpawnHeld => out.push(ThrowEvent::SpawnHeld {
                        throwable: id,
                        section: section.clone(),
                    }),
                    Effect::Launched(launch) => out.push(ThrowEvent::Launched(launch)),
                    Effect::Checkout => out.push(ThrowEvent::Checkout { throwable: id }),
                    Effect::ThrownHidden => {
                        self.after_throw(id);
                        self.remove(id);
                        out.push(ThrowEvent::Destroyed { id });
                    }
                }
            }
        }
        out
    }

    /// Event 1: held object `object` came to throwable `throwable` (5.1).
    pub fn held_arrived(&mut self, throwable: u16, object: u16) {
        if let Some(t) = (self.items.iter_mut())
            .find(|i| i.id == throwable)
            .and_then(|i| i.throwable.as_mut())
        {
            t.arrive(object);
        }
    }
}

/// The next grenade after a throw of a grenade of section `section`
/// (6.2 step 1): the first backpack grenade of that section, else the first
/// backpack item whose section's slot is 3, if it is a grenade; `thrown`
/// itself excluded.
pub(crate) fn next_grenade(items: &[InventoryItem], section: &str, thrown: u16) -> Option<u16> {
    let backpack = || (items.iter()).filter(move |i| i.place == Place::Backpack && i.id != thrown);
    let grenade = |i: &&InventoryItem| i.config.hand_kind() == HandKind::Grenade;
    (backpack().filter(grenade))
        .find(|i| i.config.section == section)
        .or_else(|| {
            (backpack().find(|i| i.config.slot_number() == Some(GRENADE_SLOT))).filter(grenade)
        })
        .map(|i| i.id)
}

#[cfg(test)]
mod tests;
