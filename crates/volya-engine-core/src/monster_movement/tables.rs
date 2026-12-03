// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The kinds' motion tables (monster-movement.md 4.2): each kind's roles in
//! the order it adds them, its actions → roles, replacements, speed chains
//! and transitions.

use super::velocity::{
    CODE_DRAG, CODE_RUN, CODE_RUN_DAMAGED, CODE_STAND, CODE_STEAL, CODE_WALK, CODE_WALK_DAMAGED,
};

/// A monster's kind: its class id (conventions).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Dog,
    /// The pseudo-dog, and the psy dog and its phantom, which load as it
    /// does [MM-7].
    PseudoDog,
    Boar,
    Flesh,
    Bloodsucker,
    Burer,
    Cat,
    Chimera,
    Controller,
    Giant,
    Fracture,
    Poltergeist,
    Snork,
    Tushkano,
    Zombie,
}

impl Kind {
    /// The kind of class id `class_id`; `None` for a class that is not a
    /// monster's (conventions).
    pub fn of_class_id(class_id: &str) -> Option<Kind> {
        Some(match class_id.trim_end() {
            "SM_DOG_S" => Kind::Dog,
            "SM_P_DOG" | "SM_DOG_P" | "SM_DOG_F" => Kind::PseudoDog,
            "SM_BOARW" => Kind::Boar,
            "SM_FLESH" => Kind::Flesh,
            "SM_BLOOD" => Kind::Bloodsucker,
            "SM_BURER" => Kind::Burer,
            "SM_CAT_S" => Kind::Cat,
            "SM_CHIMS" => Kind::Chimera,
            "SM_CONTR" => Kind::Controller,
            "SM_GIANT" => Kind::Giant,
            "SM_IZLOM" => Kind::Fracture,
            "SM_POLTR" => Kind::Poltergeist,
            "SM_SNORK" => Kind::Snork,
            "SM_TUSHK" => Kind::Tushkano,
            "SM_ZOMBI" => Kind::Zombie,
            _ => return None,
        })
    }

    /// Its motion table (4.2).
    pub fn table(self) -> &'static KindTable {
        match self {
            Kind::Dog => &DOG,
            Kind::PseudoDog => &PSEUDO_DOG,
            Kind::Boar => &BOAR,
            Kind::Flesh => &FLESH,
            Kind::Bloodsucker => &BLOODSUCKER,
            Kind::Burer => &BURER,
            Kind::Cat => &CAT,
            Kind::Chimera => &CHIMERA,
            Kind::Controller => &CONTROLLER,
            Kind::Giant => &GIANT,
            Kind::Fracture => &FRACTURE,
            Kind::Poltergeist => &POLTERGEIST,
            Kind::Snork => &SNORK,
            Kind::Tushkano => &TUSHKANO,
            Kind::Zombie => &ZOMBIE,
        }
    }
}

/// A role's position (4.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Position {
    Standing,
    Sitting,
    Lying,
    /// The chimera's stance on its hind legs.
    Upright,
}

/// A role's variant (4.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    Random,
    Fixed(u32),
}

/// The velocity entry a role copies (4.2's velocity column).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Velocity {
    /// The zero entry (2.1).
    Zero,
    /// The entry of this code (2.1).
    Code(u32),
    /// The chimera's `Velocity_Walk_Upper` (2.3).
    WalkUpper,
}

/// A role of a kind's table (4.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Role {
    pub role: u8,
    pub prefix: &'static str,
    pub variant: Variant,
    pub position: Position,
    pub velocity: Velocity,
}

/// The flag of a replacement (4.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flag {
    Damaged,
    RunLookLeft,
    RunLookRight,
}

/// A transition's *from* or *to* (4.1): a role or a position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Role(u8),
    Position(Position),
}

/// A transition (4.1): from, to, via, chained.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Transition {
    pub from: End,
    pub to: End,
    pub via: u8,
    pub chained: bool,
}

/// A kind's motion table (4.1).
#[derive(Debug, PartialEq, Eq)]
pub struct KindTable {
    /// Its roles in the order the kind adds them.
    pub roles: &'static [Role],
    /// The role each action 0 … 12 plays.
    pub actions: [u8; 13],
    /// (*a*, *b*, flag), in order.
    pub replacements: &'static [(u8, u8, Flag)],
    pub chains: &'static [[u8; 2]],
    pub transitions: &'static [Transition],
}

impl KindTable {
    /// Role `role`: of a role set twice, the later (4.1).
    pub fn role(&self, role: u8) -> Option<&Role> {
        self.roles.iter().rev().find(|r| r.role == role)
    }
}

use Position::{Lying as L, Sitting as SI, Standing as S, Upright as U};
use Variant::{Fixed, Random as R};

const Z: Velocity = Velocity::Zero;
const VS: Velocity = Velocity::Code(CODE_STAND);
const VW: Velocity = Velocity::Code(CODE_WALK);
const VR: Velocity = Velocity::Code(CODE_RUN);
const VWD: Velocity = Velocity::Code(CODE_WALK_DAMAGED);
const VRD: Velocity = Velocity::Code(CODE_RUN_DAMAGED);
const VST: Velocity = Velocity::Code(CODE_STEAL);
const VDR: Velocity = Velocity::Code(CODE_DRAG);
const WU: Velocity = Velocity::WalkUpper;

const D: Flag = Flag::Damaged;
const LL: Flag = Flag::RunLookLeft;
const LR: Flag = Flag::RunLookRight;

const fn r(
    role: u8,
    prefix: &'static str,
    variant: Variant,
    position: Position,
    velocity: Velocity,
) -> Role {
    Role {
        role,
        prefix,
        variant,
        position,
        velocity,
    }
}

const fn t(from: End, to: End, via: u8, chained: bool) -> Transition {
    Transition {
        from,
        to,
        via,
        chained,
    }
}

const fn p(position: Position) -> End {
    End::Position(position)
}

const fn o(role: u8) -> End {
    End::Role(role)
}

pub static DOG: KindTable = KindTable {
    roles: &[
        r(0, "stand_idle_", R, S, Z),
        r(1, "stand_turn_ls_", R, S, VS),
        r(2, "stand_turn_rs_", R, S, VS),
        r(26, "stand_eat_", R, S, Z),
        r(27, "lie_sleep_", R, L, Z),
        r(4, "lie_idle_", R, L, Z),
        r(3, "sit_idle_", R, SI, Z),
        r(23, "stand_attack_", R, S, VS),
        r(15, "stand_walk_fwd_", R, S, VW),
        r(42, "stand_walk_dmg_", R, S, VWD),
        r(19, "stand_run_", R, S, VR),
        r(43, "stand_run_dmg_", R, S, VRD),
        r(20, "stand_run_turn_left_", R, S, VR),
        r(21, "stand_run_turn_right_", R, S, VR),
        r(30, "stand_check_corpse_", R, S, Z),
        r(29, "stand_drag_", R, S, VDR),
        r(35, "stand_steal_", R, S, VST),
        r(46, "stand_threaten_", R, S, Z),
        r(12, "sit_lie_down_", R, SI, Z),
        r(7, "stand_sit_down_", R, S, Z),
        r(10, "sit_stand_up_", R, SI, Z),
        r(13, "lie_to_sit_", R, L, Z),
        r(39, "stand_jump_left_", R, S, Z),
        r(40, "stand_jump_right_", R, S, Z),
    ],
    actions: [0, 3, 4, 15, 15, 19, 26, 27, 3, 29, 23, 35, 0],
    replacements: &[(19, 43, D), (15, 42, D), (19, 20, LL), (19, 21, LR)],
    chains: &[[15, 19], [15, 20], [15, 21], [42, 43]],
    transitions: &[
        t(p(SI), p(L), 12, false),
        t(p(S), p(SI), 7, false),
        t(p(SI), p(S), 10, false),
        t(p(L), p(SI), 13, false),
    ],
};

pub static PSEUDO_DOG: KindTable = KindTable {
    roles: &[
        r(0, "stand_idle_", R, S, Z),
        r(1, "stand_turn_ls_", R, S, VS),
        r(2, "stand_turn_rs_", R, S, VS),
        r(26, "stand_eat_", R, S, Z),
        r(27, "lie_sleep_", R, L, Z),
        r(4, "lie_idle_", R, L, Z),
        r(3, "sit_idle_", R, SI, Z),
        r(23, "stand_attack_", R, S, VS),
        r(15, "stand_walk_fwd_", R, S, VW),
        r(42, "stand_walk_dmg_", R, S, VWD),
        r(19, "stand_run_", R, S, VR),
        r(43, "stand_run_dmg_", R, S, VRD),
        r(30, "stand_check_corpse_", R, S, Z),
        r(29, "stand_drag_", R, S, VDR),
        r(44, "stand_sniff_", R, S, Z),
        r(45, "stand_howling_", R, S, Z),
        r(37, "jump_glide_", R, S, Z),
        r(35, "stand_steal_", R, S, VST),
        r(28, "stand_die_", R, S, Z),
        r(12, "sit_lie_down_", R, SI, Z),
        r(7, "stand_sit_down_", R, S, Z),
        r(10, "sit_stand_up_", R, SI, Z),
        r(6, "lie_to_sleep_", R, L, Z),
        r(14, "lie_to_stand_up_", R, L, Z),
        r(57, "stand_psi_attack_", R, S, VS),
        r(46, "stand_howling_", R, S, Z),
        r(20, "stand_run_turn_left_", R, S, VR),
        r(21, "stand_run_turn_right_", R, S, VR),
    ],
    actions: [0, 3, 4, 15, 16, 19, 26, 27, 3, 29, 23, 15, 44],
    replacements: &[(19, 43, D), (15, 42, D), (19, 20, LL), (19, 21, LR)],
    chains: &[[15, 19], [42, 43]],
    transitions: &[
        t(o(4), o(27), 6, false),
        t(o(27), p(S), 14, false),
        t(p(SI), p(L), 12, false),
        t(p(S), p(SI), 7, false),
        t(p(SI), p(S), 10, false),
    ],
};

pub static BOAR: KindTable = KindTable {
    roles: &[
        r(0, "stand_idle_", R, S, Z),
        r(1, "stand_turn_ls_", R, S, VS),
        r(2, "stand_turn_rs_", R, S, VS),
        r(4, "lie_sleep_", R, L, Z),
        r(27, "lie_sleep_", R, L, Z),
        r(15, "stand_walk_fwd_", R, S, VW),
        r(42, "stand_walk_fwd_dmg_", R, S, VWD),
        r(19, "stand_run_fwd_", R, S, VR),
        r(43, "stand_run_dmg_", R, S, VRD),
        r(30, "stand_check_corpse_", R, S, Z),
        r(26, "stand_eat_", R, S, Z),
        r(23, "stand_attack_", R, S, VS),
        r(8, "stand_lie_down_", R, S, Z),
        r(9, "lie_stand_up_", R, L, Z),
        r(6, "lie_to_sleep_", R, L, Z),
        r(29, "stand_drag_", R, S, VDR),
        r(33, "stand_idle_", Fixed(2), S, Z),
        r(35, "stand_steal_", R, S, VST),
        r(28, "stand_idle_", R, S, Z),
        r(39, "stand_jump_left_", R, S, VS),
        r(40, "stand_jump_right_", R, S, VS),
        r(20, "stand_run_look_left_", R, S, VR),
        r(21, "stand_run_look_right_", R, S, VR),
    ],
    actions: [0, 4, 4, 15, 29, 19, 26, 27, 4, 29, 23, 35, 33],
    replacements: &[(19, 43, D), (15, 42, D), (19, 20, LL), (19, 21, LR)],
    chains: &[[15, 19], [15, 20], [15, 21], [42, 43]],
    transitions: &[
        t(o(8), o(27), 6, false),
        t(p(S), o(27), 8, true),
        t(p(S), p(L), 8, false),
        t(p(L), p(S), 9, false),
    ],
};

pub static FLESH: KindTable = KindTable {
    roles: &[
        r(0, "stand_idle_", R, S, Z),
        r(1, "stand_turn_ls_", R, S, VS),
        r(2, "stand_turn_rs_", R, S, VS),
        r(4, "lie_idle_", R, L, Z),
        r(27, "lie_idle_", R, L, Z),
        r(15, "stand_walk_fwd_", R, S, VW),
        r(42, "stand_walk_fwd_dmg_", R, S, VWD),
        r(19, "stand_run_", R, S, VR),
        r(43, "stand_run_dmg_", R, S, VRD),
        r(23, "stand_attack_", R, S, VS),
        r(24, "stand_attack_back_", R, S, Z),
        r(30, "stand_eat_", Fixed(1), S, Z),
        r(26, "stand_eat_", R, S, Z),
        r(28, "stand_die_", R, S, Z),
        r(8, "stand_lie_down_", R, S, Z),
        r(9, "lie_stand_up_", R, L, Z),
        r(35, "stand_crawl_", R, S, VST),
        r(29, "stand_drag_", R, S, VDR),
        r(31, "stand_scared_", R, S, Z),
        r(46, "stand_threaten_", R, S, Z),
    ],
    actions: [0, 4, 4, 15, 16, 19, 26, 27, 4, 29, 23, 35, 31],
    replacements: &[(19, 43, D), (15, 42, D)],
    chains: &[[15, 19], [42, 43]],
    transitions: &[t(p(S), p(L), 8, false), t(p(L), p(S), 9, false)],
};

pub static BLOODSUCKER: KindTable = KindTable {
    roles: &[
        r(0, "stand_idle_", R, S, Z),
        r(41, "stand_damaged_", R, S, Z),
        r(1, "stand_turn_ls_", R, S, VS),
        r(2, "stand_turn_rs_", R, S, VS),
        r(27, "lie_sleep_", R, L, Z),
        r(15, "stand_walk_fwd_", R, S, VW),
        r(42, "stand_walk_fwd_dmg_", R, S, VWD),
        r(19, "stand_run_", R, S, VR),
        r(43, "stand_run_dmg_", R, S, VRD),
        r(20, "stand_run_turn_left_", R, S, VR),
        r(21, "stand_run_turn_right_", R, S, VR),
        r(31, "stand_scared_", R, S, Z),
        r(30, "stand_check_corpse_", R, S, Z),
        r(26, "sit_eat_", R, SI, Z),
        r(28, "stand_idle_", R, S, Z),
        r(23, "stand_attack_", R, S, VS),
        r(25, "stand_attack_run_", R, S, VR),
        r(33, "stand_look_around_", R, S, Z),
        r(3, "sit_idle_", R, SI, Z),
        r(10, "sit_stand_up_", R, SI, Z),
        r(5, "sit_sleep_down_", R, SI, Z),
        r(7, "stand_sit_down_", R, S, Z),
        r(35, "stand_steal_", R, S, VST),
        r(46, "stand_threaten_", R, S, Z),
        r(47, "stand_to_aggressive_", R, S, Z),
    ],
    actions: [0, 3, 3, 15, 16, 19, 26, 27, 3, 16, 23, 35, 33],
    replacements: &[
        (19, 43, D),
        (15, 42, D),
        (0, 41, D),
        (19, 20, LL),
        (19, 21, LR),
    ],
    chains: &[[15, 19], [15, 20], [15, 21], [42, 43]],
    transitions: &[
        t(o(7), o(27), 5, false),
        t(p(S), o(27), 7, true),
        t(p(S), p(SI), 7, false),
        t(p(S), p(L), 7, false),
        t(p(SI), p(S), 10, false),
        t(p(L), p(S), 10, false),
    ],
};

pub static BURER: KindTable = KindTable {
    roles: &[
        r(0, "stand_idle_", R, S, Z),
        r(1, "stand_turn_ls_", R, S, VS),
        r(2, "stand_turn_rs_", R, S, VS),
        r(41, "stand_idle_dmg_", R, S, Z),
        r(15, "stand_walk_fwd_", R, S, VW),
        r(42, "stand_walk_fwd_dmg_", R, S, VWD),
        r(19, "stand_run_fwd_", R, S, VR),
        r(43, "stand_run_dmg_", R, S, VRD),
        r(23, "stand_attack_", R, S, VS),
        r(28, "stand_die_", R, S, Z),
        r(31, "stand_scared_", R, S, Z),
        r(35, "stand_steal_", R, S, VST),
        r(26, "sit_eat_", R, SI, Z),
        r(3, "sit_idle_", R, SI, Z),
        r(30, "sit_check_corpse_", R, SI, Z),
        r(10, "sit_stand_up_", R, SI, Z),
        r(7, "stand_sit_down_", R, S, Z),
    ],
    actions: [0, 3, 3, 15, 15, 19, 26, 3, 3, 15, 23, 35, 31],
    replacements: &[(0, 41, D), (19, 43, D), (15, 42, D)],
    chains: &[[15, 19]],
    transitions: &[t(p(SI), p(S), 10, false), t(p(S), p(SI), 7, false)],
};

pub static CAT: KindTable = KindTable {
    roles: &[
        r(0, "stand_idle_", R, S, Z),
        r(41, "stand_idle_dmg_", R, S, Z),
        r(1, "stand_turn_ls_", R, S, VS),
        r(2, "stand_turn_rs_", R, S, VS),
        r(15, "stand_walk_fwd_", R, S, VW),
        r(42, "stand_walk_dmg_", R, S, VWD),
        r(19, "stand_run_fwd_", R, S, VR),
        r(43, "stand_run_dmg_", R, S, VRD),
        r(30, "stand_check_corpse_", R, S, Z),
        r(26, "stand_eat_", R, S, Z),
        r(23, "stand_attack_", R, S, VS),
        r(33, "stand_look_around_", R, S, Z),
        r(4, "lie_idle_", R, L, Z),
        r(9, "lie_stand_up_", R, L, Z),
        r(29, "stand_drag_", R, S, VDR),
        r(35, "stand_steal_", R, S, VST),
        r(8, "stand_lie_down_", R, S, Z),
        r(39, "stand_jump_ls_", R, S, Z),
        r(40, "stand_jump_rs_", R, S, Z),
    ],
    actions: [0, 0, 4, 15, 15, 19, 26, 4, 4, 29, 23, 35, 33],
    replacements: &[(0, 41, D), (19, 43, D), (15, 42, D)],
    chains: &[[15, 19], [42, 43]],
    transitions: &[t(p(L), p(S), 9, false), t(p(S), p(L), 8, false)],
};

pub static CHIMERA: KindTable = KindTable {
    roles: &[
        r(0, "stand_idle_", R, S, Z),
        r(1, "stand_turn_ls_", R, S, VS),
        r(2, "stand_turn_rs_", R, S, VS),
        r(4, "lie_sleep_", R, L, Z),
        r(27, "lie_sleep_", R, L, Z),
        r(15, "stand_walk_fwd_", R, S, VW),
        r(42, "stand_walk_fwd_dmg_", R, S, VWD),
        r(19, "stand_run_fwd_", R, S, VR),
        r(43, "stand_run_dmg_", R, S, VRD),
        r(30, "stand_check_corpse_", R, S, Z),
        r(26, "stand_eat_", R, S, Z),
        r(23, "stand_attack_", R, S, VS),
        r(29, "stand_drag_", R, S, VDR),
        r(33, "stand_idle_", Fixed(2), S, Z),
        r(35, "stand_steal_", R, S, VST),
        r(28, "stand_idle_", R, S, Z),
        r(46, "stand_threaten_", R, S, Z),
        r(25, "stand_run_attack_", R, S, VR),
        r(49, "stand_up_idle_", R, U, Z),
        r(50, "stand_up_turn_ls_", R, U, VS),
        r(51, "stand_up_turn_rs_", R, U, VS),
        r(52, "stand_upper_", R, S, Z),
        r(53, "stand_up_to_down_", R, U, Z),
        r(54, "stand_up_walk_fwd_", R, U, WU),
        r(55, "stand_up_threaten_", R, U, Z),
        r(56, "stand_up_attack_", R, U, VS),
    ],
    actions: [0, 4, 4, 15, 29, 19, 26, 27, 4, 29, 23, 35, 33],
    replacements: &[(19, 43, D), (15, 42, D)],
    chains: &[[15, 19], [42, 43]],
    transitions: &[t(p(S), p(U), 52, false), t(p(U), p(S), 53, false)],
};

pub static CONTROLLER: KindTable = KindTable {
    roles: &[
        r(0, "stand_idle_", R, S, Z),
        r(1, "stand_turn_ls_", R, S, VS),
        r(2, "stand_turn_rs_", R, S, VS),
        r(41, "stand_idle_dmg_", R, S, Z),
        r(3, "sit_idle_", R, SI, Z),
        r(26, "sit_eat_", R, SI, Z),
        r(15, "stand_walk_fwd_", R, S, VW),
        r(42, "stand_walk_fwd_", R, S, VW),
        r(19, "stand_walk_fwd_", R, S, VW),
        r(43, "stand_walk_fwd_", R, S, VW),
        r(23, "stand_attack_", R, S, VS),
        r(35, "stand_steal_", R, S, VST),
        r(30, "stand_check_corpse_", R, S, Z),
        r(28, "stand_die_", R, S, Z),
        r(7, "stand_sit_down_", R, S, Z),
        r(10, "sit_stand_up_", R, SI, Z),
        r(27, "sit_sleep_", R, SI, Z),
    ],
    actions: [0, 3, 3, 15, 15, 19, 26, 27, 3, 0, 23, 35, 0],
    replacements: &[(0, 41, D), (19, 43, D), (15, 42, D)],
    chains: &[],
    transitions: &[t(p(S), p(SI), 7, false), t(p(SI), p(S), 10, false)],
};

pub static GIANT: KindTable = KindTable {
    roles: &[
        r(0, "stand_idle_", R, S, Z),
        r(1, "stand_turn_ls_", R, S, VS),
        r(2, "stand_turn_rs_", R, S, VS),
        r(4, "stand_sleep_", R, L, Z),
        r(3, "sit_idle_", R, SI, Z),
        r(27, "stand_sleep_", R, L, Z),
        r(15, "stand_walk_fwd_", R, S, VW),
        r(42, "stand_walk_fwd_dmg_", R, S, VWD),
        r(19, "stand_walk_fwd_", R, S, VW),
        r(43, "stand_walk_fwd_dmg_", R, S, VWD),
        r(26, "stand_eat_", R, S, Z),
        r(23, "stand_attack_", R, S, Z),
        r(33, "stand_idle_", R, S, Z),
        r(35, "stand_steal_", R, S, VST),
        r(28, "stand_idle_", R, S, Z),
        r(8, "stand_lie_down_", R, S, Z),
        r(6, "lie_to_sleep_", R, L, Z),
        r(20, "stand_run_left_", R, S, VR),
        r(21, "stand_run_right_", R, S, VR),
    ],
    actions: [0, 3, 4, 15, 15, 19, 26, 27, 27, 15, 23, 35, 0],
    replacements: &[(19, 43, D), (15, 42, D)],
    chains: &[],
    transitions: &[
        t(o(8), o(27), 6, false),
        t(p(S), o(27), 8, true),
        t(p(S), p(L), 8, false),
    ],
};

pub static FRACTURE: KindTable = KindTable {
    roles: &[
        r(0, "stand_idle_", R, S, Z),
        r(41, "stand_idle_dmg_", R, S, Z),
        r(1, "stand_turn_ls_", R, S, VS),
        r(2, "stand_turn_rs_", R, S, VS),
        r(15, "stand_walk_fwd_", R, S, VW),
        r(42, "stand_walk_fwd_dmg_", R, S, VWD),
        r(19, "stand_run_", R, S, VR),
        r(43, "stand_run_dmg_", R, S, VRD),
        r(23, "stand_attack_", R, S, VS),
        r(28, "stand_die_", Fixed(0), S, Z),
        r(30, "stand_check_corpse_", R, S, Z),
        r(35, "stand_crawl_", R, S, VST),
        r(3, "sit_idle_", R, SI, Z),
        r(10, "sit_stand_up_", R, SI, Z),
        r(7, "stand_sit_down_", R, S, Z),
        r(33, "stand_look_around_", R, S, Z),
        r(26, "sit_eat_", R, SI, Z),
    ],
    actions: [0, 3, 3, 15, 15, 19, 26, 3, 3, 0, 23, 35, 33],
    replacements: &[(19, 43, D), (15, 42, D)],
    chains: &[[15, 19], [42, 43]],
    transitions: &[t(p(S), p(SI), 7, false), t(p(SI), p(S), 10, false)],
};

pub static POLTERGEIST: KindTable = KindTable {
    roles: &[
        r(0, "stand_idle_", R, S, Z),
        r(1, "stand_turn_ls_", R, S, VS),
        r(2, "stand_turn_rs_", R, S, VS),
        r(15, "stand_walk_fwd_", R, S, VW),
        r(19, "stand_run_fwd_", R, S, VR),
        r(23, "stand_attack_", R, S, VS),
        r(28, "stand_idle_", Fixed(0), S, Z),
        r(47, "fall_down_", R, S, Z),
        r(48, "fly_", R, S, Z),
        r(30, "stand_check_corpse_", R, S, Z),
        r(26, "stand_eat_", R, S, Z),
        r(33, "stand_look_around_", R, S, Z),
        r(42, "stand_walk_dmg_", R, S, VWD),
        r(43, "stand_walk_dmg_", R, S, VRD),
    ],
    actions: [0, 0, 0, 15, 15, 19, 26, 0, 0, 0, 23, 15, 33],
    replacements: &[(15, 42, D), (19, 43, D)],
    chains: &[[15, 19]],
    transitions: &[],
};

pub static SNORK: KindTable = KindTable {
    roles: &[
        r(0, "stand_idle_", R, S, Z),
        r(41, "stand_idle_damaged_", R, S, Z),
        r(42, "stand_walk_damaged_", R, S, VWD),
        r(43, "stand_run_damaged_", R, S, VRD),
        r(1, "stand_turn_ls_", R, S, VS),
        r(2, "stand_turn_rs_", R, S, VS),
        r(15, "stand_walk_fwd_", R, S, VW),
        r(19, "stand_run_", R, S, VR),
        r(23, "stand_attack_", R, S, VS),
        r(28, "stand_die_", Fixed(0), S, Z),
        r(33, "stand_look_around_", R, S, Z),
        r(35, "stand_steal_", R, S, VST),
        r(26, "stand_eat_", R, S, Z),
        r(30, "stand_check_corpse_", R, S, Z),
    ],
    actions: [0, 0, 0, 15, 15, 19, 26, 0, 0, 0, 23, 35, 33],
    replacements: &[(0, 41, D), (19, 43, D), (15, 42, D)],
    chains: &[],
    transitions: &[],
};

pub static TUSHKANO: KindTable = KindTable {
    roles: &[
        r(0, "stand_idle_", R, S, Z),
        r(1, "stand_turn_left_", R, S, VS),
        r(2, "stand_turn_right_", R, S, VS),
        r(15, "stand_walk_fwd_", R, S, VW),
        r(19, "stand_run_", R, S, VR),
        r(23, "stand_attack_", R, S, VS),
    ],
    actions: [0, 0, 0, 15, 15, 19, 0, 0, 0, 0, 23, 0, 0],
    replacements: &[],
    chains: &[[15, 19]],
    transitions: &[],
};

pub static ZOMBIE: KindTable = KindTable {
    roles: &[
        r(0, "stand_idle_", R, S, Z),
        r(1, "stand_turn_ls_", R, S, VS),
        r(2, "stand_turn_rs_", R, S, VS),
        r(15, "stand_walk_fwd_", R, S, VW),
        r(19, "stand_run_", R, S, VR),
        r(23, "stand_attack_", R, S, VS),
        r(28, "stand_die_", Fixed(0), S, Z),
    ],
    actions: [0, 0, 0, 15, 15, 19, 0, 0, 0, 0, 23, 15, 0],
    replacements: &[],
    chains: &[[15, 19]],
    transitions: &[],
};
