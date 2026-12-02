// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The action planner's world states and search
//! (docs/behavior/script-api-action-planner.md 2, 3, 7), shared by the
//! planners scripts reach (`volya-engine-script`'s `action_planner`) and
//! the engine's own (the stalker's item handler,
//! [`crate::stalker_weapons::item_handler`]).

pub mod search;
pub mod world;
