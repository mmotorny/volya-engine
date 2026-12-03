// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The dialog conditions and effects of the Russian edition, against
//! docs/behavior/dialog-conditions.md (cited by section): the lists the
//! listed dialog files carry (1, 2, 7.1). Skips when `VOLYA_GOG_INSTALLER`
//! is unset. The rules of testing and saying phrases are checked on
//! synthetic dialogs (`dialogs::conditions`' unit tests).

#[path = "../../volya-engine-formats/tests/support/gog_archives.rs"]
mod gog_archives;

use std::collections::BTreeSet;

use volya_engine_core::config::{self, Config, PathAliases};
use volya_engine_core::info_portions::Declarations;
use volya_engine_core::vfs::db::DbVfs;
use volya_engine_core::vfs::{self, StdVfs};
use volya_engine_formats::dialog_files::{ConditionsAndEffects, FIRST_PHRASE};
use volya_engine_formats::xml;

const FSGAME: &str = r"$game_data$ =     false| true | $fs_root$      | gamedata\
$game_config$ =   true | false| $game_data$    | config\
";

struct Game {
    vfs: DbVfs<Box<dyn vfs::VfsFile + 'static>>,
    aliases: PathAliases,
    system: Config,
}

fn game() -> Option<Game> {
    let archives = gog_archives::archives()?;
    let root: &'static StdVfs =
        Box::leak(Box::new(StdVfs::new(archives[0].file.parent().unwrap())));
    let vfs = DbVfs::open_game(root, Some("mods")).unwrap();
    let aliases = PathAliases::parse(FSGAME.as_bytes(), "").unwrap();
    let system = config::load_aliased(&vfs, &aliases, "$game_config$", "system.ltx").unwrap();
    Some(Game {
        vfs,
        aliases,
        system,
    })
}

fn names(list: &[Option<String>]) -> impl Iterator<Item = &str> {
    list.iter().map(|v| v.as_deref().unwrap())
}

/// 1, 2 and 7.1: the lists of every dialog and every phrase element of
/// the listed files.
#[test]
fn the_listed_files_conditions_and_effects() {
    let Some(g) = game() else {
        return;
    };
    let declarations = Declarations::read(&g.vfs, &g.aliases, &g.system).unwrap();
    let mut dialog_level = Vec::new();
    let mut phrase_level = Vec::new();
    let mut actions = Vec::new();
    let mut first_phrases = [0; 6];
    let mut first_with_conditions = Vec::new();
    for name in declarations.dialog_files() {
        let path = (g.aliases)
            .path("$game_config$", &format!("gameplay\\{name}.xml"))
            .unwrap();
        let doc = xml::parse(&vfs::read(&g.vfs, &path).unwrap()).unwrap();
        for d in doc.root().unwrap().children_named("dialog") {
            let id = d.attr("id").unwrap();
            let own = ConditionsAndEffects::read(d);
            // 1: no dialog has its own effects.
            assert!(own.action.is_empty(), "{id}");
            assert!(
                own.give_info.is_empty() && own.disable_info.is_empty(),
                "{id}"
            );
            dialog_level.extend(names(&own.precondition).map(str::to_owned));
            let phrases = d.child("phrase_list").into_iter();
            for p in phrases.flat_map(|l| l.children_named("phrase")) {
                let lists = ConditionsAndEffects::read(p);
                // No element without text occurs (`files` 11).
                for list in [
                    &lists.precondition,
                    &lists.action,
                    &lists.has_info,
                    &lists.dont_has_info,
                    &lists.give_info,
                    &lists.disable_info,
                ] {
                    assert!(list.iter().all(Option::is_some), "{id}");
                }
                phrase_level.extend(names(&lists.precondition).map(str::to_owned));
                actions.extend(names(&lists.action).map(str::to_owned));
                if p.attr("id") == Some(FIRST_PHRASE) {
                    let counts = [
                        &lists.has_info,
                        &lists.dont_has_info,
                        &lists.precondition,
                        &lists.give_info,
                        &lists.action,
                        &lists.disable_info,
                    ];
                    for (n, list) in first_phrases.iter_mut().zip(counts) {
                        *n += usize::from(!list.is_empty());
                    }
                    if !lists.precondition.is_empty() {
                        first_with_conditions.push((
                            id.to_owned(),
                            lists.precondition.clone(),
                            name.clone(),
                        ));
                    }
                }
            }
        }
    }
    // 2, 7.1: 51 dialog-level and 83 phrase-level preconditions, 304
    // actions.
    assert_eq!(dialog_level.len(), 51);
    assert_eq!(phrase_level.len(), 83);
    assert_eq!(actions.len(), 304);
    let distinct = |v: &[String]| v.iter().cloned().collect::<BTreeSet<_>>();
    let (by_dialogs, by_phrases) = (distinct(&dialog_level), distinct(&phrase_level));
    assert_eq!(by_dialogs.len(), 21);
    assert_eq!(by_phrases.len(), 52);
    assert_eq!(by_dialogs.intersection(&by_phrases).count(), 8);
    let preconditions: BTreeSet<_> = by_dialogs.union(&by_phrases).cloned().collect();
    let actions = distinct(&actions);
    assert_eq!(preconditions.len(), 65);
    assert_eq!(actions.len(), 78);
    assert_eq!(preconditions.intersection(&actions).count(), 0);
    // 1: phrase 0's lists: none has `has_info`, `dont_has_info` or
    // `disable_info`; 14 have `give_info`, 9 `action`; one a precondition.
    assert_eq!(first_phrases, [0, 0, 1, 14, 9, 0]);
    assert_eq!(
        first_with_conditions,
        [(
            "optional_dialog_test".to_owned(),
            vec![Some("dialogs.dialog_allowed".to_owned())],
            "dialogs_test".to_owned()
        )]
    );
}
