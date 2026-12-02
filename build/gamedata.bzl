# SPDX-FileCopyrightText: 2026 Maksym Motorny
# SPDX-License-Identifier: BSD-3-Clause

"""Which tests may read the game data (docs/testing.md, Game data;
docs/architecture/build.md, Game data). A test asks for it with
`gamedata(srcs)`, naming its source files; loading a test whose source is not
on the allowlist below fails, and `@gog_installer//:defs.bzl` loads only here,
in `build/browser.bzl` and in the tools that measure (its `visibility()`), so
no test reaches the data around this check. A macro of our own: Bazel's
visibility is per package, and a package holds tests of both kinds.
"""

load("@gog_installer//:defs.bzl", "GAMEDATA_DATA", "GAMEDATA_ENV", "GOG_INSTALLER")

# The allowlist (docs/testing.md, Game data): adding to it needs the user's
# explicit approval.
ALLOWLIST = {
    "crates/volya-engine-core/tests/collision.rs": "checks over the game's files",
    "crates/volya-engine-core/tests/collision_rays.rs": "checks over the game's files",
    "crates/volya-engine-core/tests/config.rs": "checks over the game's files",
    "crates/volya-engine-core/tests/details.rs": "checks over the game's files",
    "crates/volya-engine-core/tests/dialog_conditions.rs": "checks over the game's files",
    "crates/volya-engine-core/tests/dialog_files.rs": "checks over the game's files",
    "crates/volya-engine-core/tests/dialog_flow.rs": "checks over the game's files",
    "crates/volya-engine-core/tests/game_clock.rs": "checks over the game's files",
    "crates/volya-engine-core/tests/gog.rs": "checks over the game's files",
    "crates/volya-engine-core/tests/info_portions.rs": "checks over the game's files",
    "crates/volya-engine-core/tests/level_graph.rs": "checks over the game's files",
    "crates/volya-engine-core/tests/lights.rs": "checks over the game's files",
    "crates/volya-engine-core/tests/movement.rs": "checks over the game's files",
    "crates/volya-engine-core/tests/offline_simulation.rs": "checks over the game's files",
    "crates/volya-engine-core/tests/particle_collision.rs": "checks over the game's files",
    "crates/volya-engine-core/tests/particles.rs": "checks over the game's files",
    "crates/volya-engine-core/tests/particles_cost.rs": "checks over the game's files",
    "crates/volya-engine-core/tests/simulation_cost.rs": "checks over the game's files",
    "crates/volya-engine-core/tests/sound.rs": "checks over the game's files",
    "crates/volya-engine-core/tests/ui_text.rs": "checks over the game's files",
    "crates/volya-engine-core/tests/visibility.rs": "checks over the game's files",
    "crates/volya-engine-formats/tests/audio.rs": "checks over the game's files",
    "crates/volya-engine-formats/tests/bone_physics.rs": "checks over the game's files",
    "crates/volya-engine-formats/tests/dds.rs": "checks over the game's files",
    "crates/volya-engine-formats/tests/gog.rs": "checks over the game's files",
    "crates/volya-engine-formats/tests/sav.rs": "checks over the game's files",
    "crates/volya-engine-formats/tests/video.rs": "checks over the game's files",
    "crates/volya-engine-installer/tests/gog.rs": "the installer's extraction",
    "crates/volya-engine-script/tests/gog.rs": "checks over the game's files",
    "crates/volya-engine-script/tests/gog_action_planner.rs": "checks over the game's files",
    "crates/volya-engine-script/tests/gog_classes.rs": "checks over the game's files",
    "crates/volya-engine-script/tests/gog_data_streams.rs": "checks over the game's files",
    "crates/volya-engine-script/tests/gog_dialogs.rs": "checks over the game's files",
    "crates/volya-engine-script/tests/gog_dialogs_and_trade.rs": "checks over the game's files",
    "crates/volya-engine-script/tests/gog_effects_and_weather.rs": "checks over the game's files",
    "crates/volya-engine-script/tests/gog_entry_points.rs": "checks over the game's files",
    "crates/volya-engine-script/tests/gog_files.rs": "checks over the game's files",
    "crates/volya-engine-script/tests/gog_game_object.rs": "checks over the game's files",
    "crates/volya-engine-script/tests/gog_level.rs": "checks over the game's files",
    "crates/volya-engine-script/tests/gog_movement_sight_and_memory.rs": "checks over the game's files",
    "crates/volya-engine-script/tests/gog_object_binder.rs": "checks over the game's files",
    "crates/volya-engine-script/tests/gog_object_callbacks.rs": "checks over the game's files",
    "crates/volya-engine-script/tests/gog_object_factory.rs": "checks over the game's files",
    "crates/volya-engine-script/tests/gog_physics.rs": "checks over the game's files",
    "crates/volya-engine-script/tests/gog_relations.rs": "checks over the game's files",
    "crates/volya-engine-script/tests/gog_scripted_actions.rs": "checks over the game's files",
    "crates/volya-engine-script/tests/gog_services.rs": "checks over the game's files",
    "crates/volya-engine-script/tests/gog_simulation.rs": "checks over the game's files",
    "crates/volya-engine-script/tests/gog_simulation_objects.rs": "checks over the game's files",
    "crates/volya-engine-script/tests/gog_sound.rs": "checks over the game's files",
    "crates/volya-engine-script/tests/gog_stalker_motions.rs": "checks over the game's files",
    "crates/volya-engine-script/tests/gog_stalker_planner.rs": "checks over the game's files",
    "crates/volya-engine-script/tests/gog_story.rs": "checks over the game's files",
    "crates/volya-engine-script/tests/gog_time.rs": "checks over the game's files",
    "crates/volya-engine-script/tests/gog_values.rs": "checks over the game's files",
    "crates/volya-engine-script/tests/gog_window_files.rs": "checks over the game's files",
    "crates/volya-engine/tests/artefacts.rs": "checks over the game's files",
    "crates/volya-engine/tests/attached_items.rs": "checks over the game's files",
    "crates/volya-engine/tests/autosave.rs": "checks over the game's files",
    "crates/volya-engine/tests/character_identity.rs": "checks over the game's files",
    "crates/volya-engine/tests/character_paths.rs": "checks over the game's files",
    "crates/volya-engine/tests/character_placement.rs": "checks over the game's files",
    "crates/volya-engine/tests/character_talk_state.rs": "checks over the game's files",
    "crates/volya-engine/tests/characters.rs": "checks over the game's files",
    "crates/volya-engine/tests/climbing.rs": "checks over the game's files",
    "crates/volya-engine/tests/crosshair.rs": "checks over the game's files",
    "crates/volya-engine/tests/detector.rs": "checks over the game's files",
    "crates/volya-engine/tests/door_contacts.rs": "checks over the game's files",
    "crates/volya-engine/tests/drawn_shells.rs": "checks over the game's files",
    "crates/volya-engine/tests/footsteps.rs": "checks over the game's files",
    "crates/volya-engine/tests/gog.rs": "checks over the game's files",
    "crates/volya-engine/tests/head_bone_turning.rs": "checks over the game's files",
    "crates/volya-engine/tests/inventory_screen.rs": "checks over the game's files",
    "crates/volya-engine/tests/level.rs": "checks over the game's files",
    "crates/volya-engine/tests/level_maps.rs": "checks over the game's files",
    "crates/volya-engine/tests/level_memory.rs": "a memory benchmark over real levels",
    "crates/volya-engine/tests/level_sound.rs": "checks over the game's files",
    "crates/volya-engine/tests/lights.rs": "checks over the game's files",
    "crates/volya-engine/tests/load_save.rs": "checks over the game's files",
    "crates/volya-engine/tests/loading_memory.rs": "a loading benchmark over real levels",
    "crates/volya-engine/tests/motions.rs": "checks over the game's files",
    "crates/volya-engine/tests/new_game.rs": "checks over the game's files",
    "crates/volya-engine/tests/new_game_save.rs": "checks over the game's files",
    "crates/volya-engine/tests/new_game_scripts.rs": "checks over the game's files",
    "crates/volya-engine/tests/new_game_supplies.rs": "checks over the game's files",
    "crates/volya-engine/tests/objects.rs": "checks over the game's files",
    "crates/volya-engine/tests/options.rs": "checks over the game's files",
    "crates/volya-engine/tests/particle_drawing.rs": "checks over the game's files",
    "crates/volya-engine/tests/player_hits.rs": "checks over the game's files",
    "crates/volya-engine/tests/player_state.rs": "checks over the game's files",
    "crates/volya-engine/tests/presentation.rs": "checks over the game's files",
    "crates/volya-engine/tests/save_command.rs": "checks over the game's files",
    "crates/volya-engine/tests/save_load.rs": "checks over the game's files",
    "crates/volya-engine/tests/scripted_motion_channels.rs": "checks over the game's files",
    "crates/volya-engine/tests/shell_switching.rs": "checks over the game's files",
    "crates/volya-engine/tests/shells.rs": "checks over the game's files",
    "crates/volya-engine/tests/sound.rs": "checks over the game's files",
    "crates/volya-engine/tests/talk.rs": "checks over the game's files",
    "crates/volya-engine/tests/torch.rs": "checks over the game's files",
    "crates/volya-engine/tests/trader_dialogs.rs": "checks over the game's files",
    "crates/volya-engine/tests/trader_door.rs": "checks over the game's files",
    "crates/volya-engine/tests/transcode.rs": "checks over the game's files",
    "crates/volya-engine/tests/ui_image.rs": "checks over the game's files",
    "crates/volya-engine/tests/visuals.rs": "checks over the game's files",
    "crates/volya-engine/tests/xr_frame_cost.rs": "checks over the game's files",
    "crates/volya-engine/tests/zones.rs": "checks over the game's files",
    "tests/browser/audio-fidelity.js": "a comparison with the original",
    "tests/browser/audio.js": "a browser suite on the imported game",
    "tests/browser/draw-calls.js": "a render suite",
    "tests/browser/fidelity.js": "a comparison with the original",
    "tests/browser/game-input.js": "a browser suite on the imported game",
    "tests/browser/game-level.js": "a game suite",
    "tests/browser/game-memory.js": "a memory benchmark over real levels",
    "tests/browser/game-screens.js": "a game suite",
    "tests/browser/game-startup.js": "a browser suite on the imported game",
    "tests/browser/import.js": "a browser suite on the imported game",
    "tests/browser/render-level.js": "a render suite",
    "tests/browser/render-screens.js": "a render suite",
    "tests/browser/render.js": "a browser suite on the imported game",
    "tests/browser/smoke.js": "a browser suite on the imported game",
}

def gamedata(srcs):
    """The game data for a test of the calling package.

    Args:
        srcs: the test's source files, relative to the package; each must be
            on `ALLOWLIST`.

    Returns:
        A struct of a native test's `data` and `env` additions, and a
        browser suite's `installer_data` and `installer_env`.
    """
    package = native.package_name()
    denied = [
        src
        for src in ["{}/{}".format(package, s) for s in srcs]
        if src not in ALLOWLIST
    ]
    if denied:
        fail("{} may not read the game data: only the tests on build/gamedata.bzl's ALLOWLIST may (docs/testing.md, Game data)".format(", ".join(denied)))
    return struct(
        # A native test: the game's files (build/gog.bzl).
        data = GAMEDATA_DATA,
        env = GAMEDATA_ENV,
        # A browser suite: the installer, served to its page.
        installer_data = ["@gog_installer//:fingerprint.txt"],
        installer_env = {"VOLYA_GOG_INSTALLER": GOG_INSTALLER} if GOG_INSTALLER else {},
    )
