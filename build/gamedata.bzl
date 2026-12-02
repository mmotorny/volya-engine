# SPDX-FileCopyrightText: 2026 Maksym Motorny
# SPDX-License-Identifier: BSD-3-Clause

"""Which tests may read the game data (docs/testing.md, Game data;
docs/architecture/build.md, Game data). A test asks for it with
`gamedata(srcs)`, naming its source files; loading a test whose source is on
neither list below fails, and `@gog_installer//:defs.bzl` loads only here,
in `build/browser.bzl` and in the tools that measure (its `visibility()`), so
no test reaches the data around this check. A macro of our own: Bazel's
visibility is per package, and a package holds tests of both kinds.
"""

load("@gog_installer//:defs.bzl", "GAMEDATA_DATA", "GAMEDATA_ENV", "GOG_INSTALLER")

# The allowlist (docs/testing.md, Game data): adding to it needs the user's
# explicit approval.
ALLOWLIST = {
    "crates/volya-engine-installer/tests/gog.rs": "the installer's extraction",
    "crates/volya-engine/tests/level_memory.rs": "a memory benchmark over real levels",
    "crates/volya-engine/tests/loading_memory.rs": "a loading benchmark over real levels",
    "tests/browser/audio-fidelity.js": "a comparison with the original",
    "tests/browser/draw-calls.js": "a render suite",
    "tests/browser/fidelity.js": "a comparison with the original",
    "tests/browser/game-level.js": "a game suite",
    "tests/browser/game-memory.js": "a memory benchmark over real levels",
    "tests/browser/game-screens.js": "a game suite",
    "tests/browser/render-level.js": "a render suite",
    "tests/browser/render-screens.js": "a render suite",
}

# Tests that read the game data and are being moved to synthetic inputs
# (#1539), each with its issue's number. Only shrinks: an entry leaves when its
# issue is done, and none is added.
TO_MIGRATE = {
    "crates/volya-engine-core/tests/collision.rs": 1593,
    "crates/volya-engine-core/tests/collision_rays.rs": 1592,
    "crates/volya-engine-core/tests/config.rs": 1594,
    "crates/volya-engine-core/tests/details.rs": 1595,
    "crates/volya-engine-core/tests/dialog_conditions.rs": 1596,
    "crates/volya-engine-core/tests/dialog_files.rs": 1597,
    "crates/volya-engine-core/tests/dialog_flow.rs": 1598,
    "crates/volya-engine-core/tests/game_clock.rs": 1599,
    "crates/volya-engine-core/tests/gog.rs": 1600,
    "crates/volya-engine-core/tests/info_portions.rs": 1601,
    "crates/volya-engine-core/tests/level_graph.rs": 1602,
    "crates/volya-engine-core/tests/lights.rs": 1603,
    "crates/volya-engine-core/tests/movement.rs": 1604,
    "crates/volya-engine-core/tests/offline_simulation.rs": 1605,
    "crates/volya-engine-core/tests/particle_collision.rs": 1606,
    "crates/volya-engine-core/tests/particles.rs": 1608,
    "crates/volya-engine-core/tests/particles_cost.rs": 1607,
    "crates/volya-engine-core/tests/simulation_cost.rs": 1609,
    "crates/volya-engine-core/tests/sound.rs": 1610,
    "crates/volya-engine-core/tests/ui_text.rs": 1611,
    "crates/volya-engine-core/tests/visibility.rs": 1612,
    "crates/volya-engine-formats/tests/audio.rs": 1613,
    "crates/volya-engine-formats/tests/bone_physics.rs": 1614,
    "crates/volya-engine-formats/tests/dds.rs": 1615,
    "crates/volya-engine-formats/tests/gog.rs": 1616,
    "crates/volya-engine-formats/tests/sav.rs": 1617,
    "crates/volya-engine-formats/tests/video.rs": 1618,
    "crates/volya-engine-script/tests/gog.rs": 1648,
    "crates/volya-engine-script/tests/gog_action_planner.rs": 1619,
    "crates/volya-engine-script/tests/gog_classes.rs": 1620,
    "crates/volya-engine-script/tests/gog_data_streams.rs": 1621,
    "crates/volya-engine-script/tests/gog_dialogs.rs": 1623,
    "crates/volya-engine-script/tests/gog_dialogs_and_trade.rs": 1622,
    "crates/volya-engine-script/tests/gog_effects_and_weather.rs": 1624,
    "crates/volya-engine-script/tests/gog_entry_points.rs": 1625,
    "crates/volya-engine-script/tests/gog_files.rs": 1626,
    "crates/volya-engine-script/tests/gog_game_object.rs": 1627,
    "crates/volya-engine-script/tests/gog_inventory.rs": 1628,
    "crates/volya-engine-script/tests/gog_level.rs": 1629,
    "crates/volya-engine-script/tests/gog_movement_sight_and_memory.rs": 1630,
    "crates/volya-engine-script/tests/gog_object_binder.rs": 1631,
    "crates/volya-engine-script/tests/gog_object_callbacks.rs": 1632,
    "crates/volya-engine-script/tests/gog_object_factory.rs": 1633,
    "crates/volya-engine-script/tests/gog_physics.rs": 1634,
    "crates/volya-engine-script/tests/gog_relations.rs": 1635,
    "crates/volya-engine-script/tests/gog_scripted_actions.rs": 1636,
    "crates/volya-engine-script/tests/gog_services.rs": 1637,
    "crates/volya-engine-script/tests/gog_simulation.rs": 1639,
    "crates/volya-engine-script/tests/gog_simulation_objects.rs": 1638,
    "crates/volya-engine-script/tests/gog_sound.rs": 1640,
    "crates/volya-engine-script/tests/gog_stalker_motions.rs": 1641,
    "crates/volya-engine-script/tests/gog_stalker_planner.rs": 1642,
    "crates/volya-engine-script/tests/gog_story.rs": 1643,
    "crates/volya-engine-script/tests/gog_time.rs": 1644,
    "crates/volya-engine-script/tests/gog_values.rs": 1646,
    "crates/volya-engine-script/tests/gog_window_files.rs": 1647,
    "crates/volya-engine/tests/artefacts.rs": 1543,
    "crates/volya-engine/tests/attached_items.rs": 1544,
    "crates/volya-engine/tests/autosave.rs": 1545,
    "crates/volya-engine/tests/character_identity.rs": 1546,
    "crates/volya-engine/tests/character_paths.rs": 1547,
    "crates/volya-engine/tests/character_placement.rs": 1548,
    "crates/volya-engine/tests/character_talk_state.rs": 1549,
    "crates/volya-engine/tests/characters.rs": 1550,
    "crates/volya-engine/tests/climbing.rs": 1551,
    "crates/volya-engine/tests/crosshair.rs": 1553,
    "crates/volya-engine/tests/detector.rs": 1554,
    "crates/volya-engine/tests/door_contacts.rs": 1555,
    "crates/volya-engine/tests/drawn_shells.rs": 1556,
    "crates/volya-engine/tests/footsteps.rs": 1557,
    "crates/volya-engine/tests/gog.rs": 1558,
    "crates/volya-engine/tests/head_bone_turning.rs": 1559,
    "crates/volya-engine/tests/inventory_screen.rs": 1560,
    "crates/volya-engine/tests/level.rs": 1563,
    "crates/volya-engine/tests/level_maps.rs": 1561,
    "crates/volya-engine/tests/level_sound.rs": 1562,
    "crates/volya-engine/tests/lights.rs": 1564,
    "crates/volya-engine/tests/load_save.rs": 1565,
    "crates/volya-engine/tests/motions.rs": 1566,
    "crates/volya-engine/tests/new_game.rs": 1570,
    "crates/volya-engine/tests/new_game_save.rs": 1567,
    "crates/volya-engine/tests/new_game_scripts.rs": 1568,
    "crates/volya-engine/tests/new_game_supplies.rs": 1569,
    "crates/volya-engine/tests/objects.rs": 1571,
    "crates/volya-engine/tests/options.rs": 1572,
    "crates/volya-engine/tests/particle_drawing.rs": 1573,
    "crates/volya-engine/tests/player_hits.rs": 1574,
    "crates/volya-engine/tests/player_state.rs": 1575,
    "crates/volya-engine/tests/presentation.rs": 1576,
    "crates/volya-engine/tests/save_command.rs": 1577,
    "crates/volya-engine/tests/save_load.rs": 1578,
    "crates/volya-engine/tests/scripted_motion_channels.rs": 1579,
    "crates/volya-engine/tests/shell_switching.rs": 1580,
    "crates/volya-engine/tests/shells.rs": 1581,
    "crates/volya-engine/tests/sound.rs": 1582,
    "crates/volya-engine/tests/talk.rs": 1583,
    "crates/volya-engine/tests/torch.rs": 1584,
    "crates/volya-engine/tests/trader_dialogs.rs": 1585,
    "crates/volya-engine/tests/trader_door.rs": 1586,
    "crates/volya-engine/tests/transcode.rs": 1587,
    "crates/volya-engine/tests/ui_image.rs": 1588,
    "crates/volya-engine/tests/visuals.rs": 1589,
    "crates/volya-engine/tests/xr_frame_cost.rs": 1590,
    "crates/volya-engine/tests/zones.rs": 1591,
    "tests/browser/audio.js": 1652,
    "tests/browser/game-input.js": 1654,
    "tests/browser/game-startup.js": 1653,
    "tests/browser/import.js": 1651,
    "tests/browser/render.js": 1650,
    "tests/browser/smoke.js": 1649,
}

def _check():
    both = [src for src in ALLOWLIST if src in TO_MIGRATE]
    if both:
        fail("build/gamedata.bzl: on both lists: " + ", ".join(both))

_check()

def gamedata(srcs):
    """The game data for a test of the calling package.

    Args:
        srcs: the test's source files, relative to the package; each must be
            on `ALLOWLIST` or `TO_MIGRATE`.

    Returns:
        A struct of a native test's `data` and `env` additions, and a
        browser suite's `installer_data` and `installer_env`.
    """
    package = native.package_name()
    denied = [
        src
        for src in ["{}/{}".format(package, s) for s in srcs]
        if src not in ALLOWLIST and src not in TO_MIGRATE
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
