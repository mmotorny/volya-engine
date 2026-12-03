// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The measured properties of docs/behavior/level-graph.md 1.3 on the
//! Russian edition's `l01_escape` (BYOA). Skips when `VOLYA_GOG_INSTALLER`
//! is unset. The searches and walks over the graph are checked on
//! synthetic grids (`simulation::level_graph`'s unit tests).

#[path = "../../volya-engine-formats/tests/support/gog_archives.rs"]
mod gog_archives;

use volya_engine_core::simulation::navigation::Navigation;
use volya_engine_core::vfs::db::DbVfs;
use volya_engine_core::vfs::{StdVfs, read};
use volya_engine_formats::game_graph::GameGraph;

/// `l01_escape`'s navigation data, or `None` without the game data.
fn escape() -> Option<Navigation> {
    let archives = gog_archives::archives()?;
    let root = StdVfs::new(archives[0].file.parent().unwrap());
    let tree = DbVfs::open_game(&root, Some("mods")).unwrap();
    let graph = GameGraph::parse(&read(&tree, "gamedata/game.graph").unwrap()).unwrap();
    Some(Navigation::read(&tree, "gamedata\\levels\\l01_escape", &graph, 1).unwrap())
}

/// 1.3 on `l01_escape`: every link that names a vertex is valid, not the
/// vertex itself, one step in its direction; 396 have no link back; every
/// vertex has a link.
#[test]
fn escapes_links() {
    let Some(nav) = escape() else {
        return;
    };
    let g = nav.graph().unwrap();
    let links = nav.links.as_ref().unwrap();
    let r = nav.ai.header.row_length();
    let step: [(i64, i64); 4] = [(-1, 0), (0, 1), (1, 0), (0, -1)];
    let (mut one_way, mut alone) = (0, 0);
    for k in 0..g.len() {
        let l = links.links(k).unwrap();
        let p = i64::from(nav.ai.packed(k).unwrap());
        let mut any = false;
        for (i, &to) in l.iter().enumerate() {
            if to == volya_engine_formats::level_ai::NO_LINK {
                continue;
            }
            any = true;
            assert!(g.valid(to) && to != k, "{k} → {to}");
            let q = i64::from(nav.ai.packed(to).unwrap());
            let r = i64::from(r);
            assert_eq!((q / r - p / r, q % r - p % r), step[i], "{k} → {to}");
            if links.links(to).unwrap()[(i + 2) % 4] != k {
                one_way += 1;
            }
        }
        if !any {
            alone += 1;
        }
    }
    assert_eq!((one_way, alone), (396, 0));
    assert_eq!(g.neighbours(0).count(), 2);
}
