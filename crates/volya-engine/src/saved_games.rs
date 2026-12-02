// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The saved-games folder (`$game_saves$`, docs/formats/sav.md section 1.1)
//! as the menu and its save and load screens see it
//! (docs/behavior/save-load-screens.md sections 3.4, 7 and 11): every file
//! with its last-modification time, the first bytes of the `.sav` files
//! (all validity needs, sav.md section 2), and the files' contents read on
//! demand ([`SaveFiles`]).
//!
//! The platform lists the folder when the game starts
//! ([`SavedGames::new`]); on the web it is the `savedgames` directory of
//! Volya Engine's OPFS namespace, beside `user.ltx` (`$app_data_root$`).
//! The list changes by the saves the game writes and the player's
//! deletions, which the app hands the platform
//! ([`crate::app::App::take_written_saves`],
//! [`crate::app::App::take_deleted_saves`]); the files written are read
//! from memory until the platform lists the folder again. The platform
//! tells the app how each write went ([`crate::app::App::save_written`]):
//! a file it could not open is listed as before the write (sav.md 1.4
//! step 6).

use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::io;
use std::rc::Rc;

use volya_engine_formats::sav;
use volya_engine_script::files::USER_NAME;

/// The characters a save's name may not contain (sav.md 1.1,
/// save-load-screens.md 8.1).
pub const FORBIDDEN: &[char] = &['/', '\\', ':', '*', '?', '"', '<', '>', '|'];

/// The quick-save name `<user>_quicksave` (save-load-screens.md 9.1), the
/// user being the engine's fixed user name.
pub fn quick_save_name() -> String {
    format!("{USER_NAME}_quicksave")
}

/// The periodic automatic save's name `<user>_autosave` (sav.md 1.1).
pub fn autosave_name() -> String {
    format!("{USER_NAME}_autosave")
}

/// The file of save `name` in the folder: `<name>.sav`, lower-cased
/// (save-load-screens.md 8.2).
pub fn save_path(name: &str) -> String {
    format!("{name}{SAV}").to_lowercase()
}

/// Why the platform could not write a file of the folder (sav.md 1.4):
/// each with the platform's message for the error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WriteFailure {
    /// The file could not be opened for writing (step 6): nothing was
    /// written, and an earlier file of that path is as it was.
    Open(String),
    /// A write failed once the file was open, truncated (step 7): the file
    /// keeps what reached it.
    Write(String),
}

/// Bytes of a `.sav` file kept from the listing: enough for the validity
/// test (sav.md section 2).
pub const HEAD: usize = 8;

/// A local date and time to the minute.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct LocalTime {
    pub year: u32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
}

/// One file of the saved-games folder.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedFile {
    /// Relative to the folder, `\` between folders, as stored.
    pub path: String,
    /// The last-modification time: milliseconds since the Unix epoch, for
    /// ordering, and as local time, for showing.
    pub modified_ms: f64,
    pub modified: LocalTime,
    /// The first [`HEAD`] bytes (fewer for a shorter file) of a `.sav` file
    /// directly in the folder; empty for others.
    pub head: Vec<u8>,
}

/// Reads a file of the folder (relative path as listed).
pub trait SaveFiles {
    fn read(&self, path: &str) -> io::Result<Vec<u8>>;

    /// The modification time of a file written now: milliseconds since
    /// the Unix epoch and local time. Without a clock, the epoch.
    fn now(&self) -> (f64, LocalTime) {
        (0.0, LocalTime::default())
    }
}

/// A row of a save list (section 3.4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveRow {
    /// The file's name without `.sav`, lower case.
    pub name: String,
    /// The file's path as stored.
    pub path: String,
    pub modified: LocalTime,
}

impl SaveRow {
    /// The row's time text: `[DD:MM:YYYY HH:MM]` (section 3.4).
    pub fn time_text(&self) -> String {
        let t = self.modified;
        format!(
            "[{:02}:{:02}:{:04} {:02}:{:02}]",
            t.day, t.month, t.year, t.hour, t.minute
        )
    }
}

/// The folder's files.
#[derive(Clone, Default)]
pub struct SavedGames {
    files: Vec<SavedFile>,
    source: Option<Rc<dyn SaveFiles>>,
    /// The contents of the files written since the folder was listed.
    written: HashMap<String, Rc<Vec<u8>>>,
    /// The folder's full path in lower case, with its final `\`, as the
    /// platform names it (sav.md 1.4: `P`, and the path a write that
    /// cannot open a file logs).
    folder: String,
    /// The files whose writes the platform has not yet reported, by path.
    pending: HashMap<String, Pending>,
}

/// A file as listed, with its contents when held in memory.
#[derive(Clone)]
struct Listed {
    file: SavedFile,
    bytes: Option<Rc<Vec<u8>>>,
}

/// A file's writes not yet reported, in the order the platform takes them.
#[derive(Clone)]
struct Pending {
    /// The file as the folder holds it: as listed before the first of
    /// these writes, then as the latest write reported done left it.
    stored: Option<Listed>,
    writes: VecDeque<Listed>,
}

impl fmt::Debug for SavedGames {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SavedGames")
            .field("files", &self.files)
            .finish()
    }
}

const SAV: &str = ".sav";
const DDS: &str = ".dds";

fn has_ext(path: &str, ext: &str) -> bool {
    path.len() > ext.len()
        && path.is_char_boundary(path.len() - ext.len())
        && path[path.len() - ext.len()..].eq_ignore_ascii_case(ext)
}

fn normal(path: &str) -> String {
    path.replace('/', "\\").to_lowercase()
}

impl SavedGames {
    /// The listed `files`, whose contents `source` reads.
    pub fn new(files: Vec<SavedFile>, source: Option<Rc<dyn SaveFiles>>) -> Self {
        Self {
            files,
            source,
            ..Self::default()
        }
    }

    /// The folder's full path in lower case, with its final `\`, as the
    /// platform names it.
    pub fn with_folder(mut self, folder: &str) -> Self {
        self.folder = folder.to_owned();
        self
    }

    pub fn folder(&self) -> &str {
        &self.folder
    }

    pub fn files(&self) -> &[SavedFile] {
        &self.files
    }

    /// The save list's rows (section 3.4): every `*.sav` file, only those
    /// directly in the folder unless `sub_folders` (the save screen lists
    /// sub-folders' too, with their relative path), names lower case, most
    /// recently modified first. Equal times keep the order of the names
    /// (our choice: the original's order is not established, section 14).
    pub fn rows(&self, sub_folders: bool) -> Vec<SaveRow> {
        let mut files: Vec<&SavedFile> = self
            .files
            .iter()
            .filter(|f| has_ext(&f.path, SAV) && (sub_folders || !f.path.contains(['\\', '/'])))
            .collect();
        files.sort_by(|a, b| {
            b.modified_ms
                .total_cmp(&a.modified_ms)
                .then_with(|| a.path.cmp(&b.path))
        });
        files
            .into_iter()
            .map(|f| SaveRow {
                name: normal(&f.path[..f.path.len() - SAV.len()]),
                path: f.path.clone(),
                modified: f.modified,
            })
            .collect()
    }

    fn file(&self, path: &str) -> Option<&SavedFile> {
        self.files.iter().find(|f| f.path == path)
    }

    /// Whether `<name>.sav` exists (names compared case-insensitively,
    /// section 4.3).
    pub fn exists(&self, name: &str) -> bool {
        let file = normal(&format!("{name}{SAV}"));
        self.files.iter().any(|f| normal(&f.path) == file)
    }

    /// The path of `<name>.sav` as stored (names compared
    /// case-insensitively, as [`Self::exists`]; among files differing only
    /// in case, the one named exactly so, else the first listed, our
    /// choice as for [`Self::picture`]).
    pub fn save_path(&self, name: &str) -> Option<&str> {
        let exact = format!("{name}{SAV}");
        let file = normal(&exact);
        let mut found = self.files.iter().filter(|f| normal(&f.path) == file);
        let first = found.next()?;
        let f = std::iter::once(first)
            .chain(found)
            .find(|f| f.path == exact)
            .unwrap_or(first);
        Some(&f.path)
    }

    /// Whether the file at `path` exists and is a valid save (sav.md
    /// section 2).
    pub fn is_valid(&self, path: &str) -> bool {
        self.file(path).is_some_and(|f| sav::is_valid(&f.head))
    }

    /// The contents of the file at `path`; `None` when it is not listed.
    pub fn read(&self, path: &str) -> Option<io::Result<Vec<u8>>> {
        self.file(path)?;
        if let Some(bytes) = self.written.get(path) {
            return Some(Ok(bytes.to_vec()));
        }
        Some(match &self.source {
            Some(s) => s.read(path),
            None => Err(io::Error::new(io::ErrorKind::NotFound, path.to_owned())),
        })
    }

    /// The picture of save `row`, `<N>.dds` directly in the folder
    /// (save-picture.md 6): its path as stored. Names compare
    /// case-insensitively; among files differing only in case, the one
    /// whose name matches the save's file exactly is taken, else the first
    /// listed (our choice).
    pub fn picture(&self, row: &SaveRow) -> Option<&str> {
        let stem = row.path.get(..row.path.len().checked_sub(SAV.len())?)?;
        let exact = format!("{stem}{DDS}");
        let wanted = normal(&format!("{}{DDS}", row.name));
        let mut found = self
            .files
            .iter()
            .filter(|f| !f.path.contains(['\\', '/']) && normal(&f.path) == wanted);
        let first = found.next()?;
        Some(
            std::iter::once(first)
                .chain(found)
                .find(|f| f.path == exact)
                .unwrap_or(first)
                .path
                .as_str(),
        )
    }

    /// Deletes the save at `path` and its picture, the `.dds` of the same
    /// name (section 3.6); returns the paths removed. Only that save's
    /// files go: a picture differing in case is taken when no exact one
    /// exists, it is the only one, and no listed save has its exact name
    /// (our choice).
    pub fn delete(&mut self, path: &str) -> Vec<String> {
        let Some(stem) = path.get(..path.len().saturating_sub(SAV.len())) else {
            return Vec::new();
        };
        let exact = format!("{stem}{DDS}");
        let pictures: Vec<&SavedFile> = self
            .files
            .iter()
            .filter(|f| normal(&f.path) == normal(&exact))
            .collect();
        // A picture differing in case is another save's when a save of its
        // exact name is listed.
        let owned = |p: &SavedFile| {
            let stem = &p.path[..p.path.len() - DDS.len()];
            self.files.iter().any(|f| {
                f.path != path
                    && has_ext(&f.path, SAV)
                    && &f.path[..f.path.len() - SAV.len()] == stem
            })
        };
        let picture = pictures
            .iter()
            .find(|f| f.path == exact)
            .or_else(|| (pictures.len() == 1 && !owned(pictures[0])).then(|| &pictures[0]))
            .map(|f| f.path.clone());
        let mut removed = Vec::new();
        for doomed in std::iter::once(path.to_owned()).chain(picture) {
            self.written.remove(&doomed);
            self.pending.remove(&doomed);
            if let Some(i) = self.files.iter().position(|f| f.path == doomed) {
                removed.push(self.files.remove(i).path);
            }
        }
        removed
    }

    /// File `path` written with `bytes` now, replacing a file of that
    /// path: listed at once (save-load-screens.md 8.2), modified at the
    /// source's clock, its contents read from memory.
    pub fn write(&mut self, path: &str, bytes: Rc<Vec<u8>>) {
        if !self.pending.contains_key(path) {
            let stored = self.listed(path);
            self.pending.insert(
                path.to_owned(),
                Pending {
                    stored,
                    writes: VecDeque::new(),
                },
            );
        }
        let (modified_ms, modified) =
            (self.source.as_ref()).map_or_else(|| (0.0, LocalTime::default()), |s| s.now());
        let head = if has_ext(path, SAV) && !path.contains(['\\', '/']) {
            bytes[..bytes.len().min(HEAD)].to_vec()
        } else {
            Vec::new()
        };
        let file = SavedFile {
            path: path.to_owned(),
            modified_ms,
            modified,
            head,
        };
        if let Some(p) = self.pending.get_mut(path) {
            p.writes.push_back(Listed {
                file: file.clone(),
                bytes: Some(Rc::clone(&bytes)),
            });
        }
        self.relist(
            path,
            Some(Listed {
                file,
                bytes: Some(bytes),
            }),
        );
    }

    /// The platform's write of `path` (the earliest not yet reported) went
    /// as `outcome` (sav.md 1.4). Once none is pending, the file is listed
    /// as the folder holds it: unchanged by a write that could not open
    /// it (step 6); a write that failed once the file was open, truncating
    /// it, leaves contents not known here, so the file is no longer listed
    /// (the platform's next listing finds it, step 7).
    pub fn written(&mut self, path: &str, outcome: &Result<(), WriteFailure>) {
        let Some(p) = self.pending.get_mut(path) else {
            return;
        };
        let Some(write) = p.writes.pop_front() else {
            return;
        };
        match outcome {
            Ok(()) => p.stored = Some(write),
            Err(WriteFailure::Open(_)) => {}
            Err(WriteFailure::Write(_)) => p.stored = None,
        }
        if p.writes.is_empty()
            && let Some(p) = self.pending.remove(path)
        {
            self.relist(path, p.stored);
        }
    }

    /// File `path` as listed.
    fn listed(&self, path: &str) -> Option<Listed> {
        let file = self.files.iter().find(|f| f.path == path)?;
        Some(Listed {
            file: file.clone(),
            bytes: self.written.get(path).cloned(),
        })
    }

    /// Lists file `path` as `listed`, or not at all.
    fn relist(&mut self, path: &str, listed: Option<Listed>) {
        self.written.remove(path);
        let at = self.files.iter().position(|f| f.path == path);
        let Some(Listed { file, bytes }) = listed else {
            if let Some(i) = at {
                self.files.remove(i);
            }
            return;
        };
        match at {
            Some(i) => self.files[i] = file,
            None => self.files.push(file),
        }
        if let Some(bytes) = bytes {
            self.written.insert(path.to_owned(), bytes);
        }
    }

    /// The remembered last save is valid (title-menu.md section 4.1): the
    /// name `last` (`load_last_save <name>` of the user configuration file)
    /// is non-empty and its file exists and is valid.
    pub fn last_save_valid(&self, last: Option<&str>) -> bool {
        let Some(last) = last.filter(|n| !n.is_empty()) else {
            return false;
        };
        let file = normal(&format!("{last}{SAV}"));
        self.files
            .iter()
            .any(|f| normal(&f.path) == file && sav::is_valid(&f.head))
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::collections::HashMap;

    /// Files held in memory.
    pub struct MemFiles(pub HashMap<String, Vec<u8>>);

    impl SaveFiles for MemFiles {
        fn read(&self, path: &str) -> io::Result<Vec<u8>> {
            self.0
                .get(path)
                .cloned()
                .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, path.to_owned()))
        }
    }

    pub fn file(path: &str, ms: f64, head: &[u8]) -> SavedFile {
        SavedFile {
            path: path.into(),
            modified_ms: ms,
            modified: LocalTime {
                year: 2026,
                month: 11,
                day: 24,
                hour: 14,
                minute: (ms / 60_000.0) as u32 % 60,
            },
            head: head.to_vec(),
        }
    }

    pub const VALID: [u8; 8] = [0xff, 0xff, 0xff, 0xff, 3, 0, 0, 0];

    #[test]
    fn rows_are_sav_files_newest_first_lower_case() {
        let saves = SavedGames::new(
            vec![
                file("Old.sav", 60_000.0, &VALID),
                file("new.SAV", 300_000.0, &[1, 2]),
                file("new.dds", 400_000.0, &[]),
                file("sub\\deep.sav", 200_000.0, &[]),
                file("demo.xrdemo", 500_000.0, &[]),
            ],
            None,
        );
        let names = |rows: Vec<SaveRow>| rows.into_iter().map(|r| r.name).collect::<Vec<_>>();
        assert_eq!(names(saves.rows(false)), ["new", "old"]);
        assert_eq!(names(saves.rows(true)), ["new", "sub\\deep", "old"]);
        assert_eq!(saves.rows(false)[1].path, "Old.sav");
        // Section 13 fact 7.
        let row = SaveRow {
            name: "x".into(),
            path: "x.sav".into(),
            modified: LocalTime {
                year: 2026,
                month: 11,
                day: 24,
                hour: 14,
                minute: 5,
            },
        };
        assert_eq!(row.time_text(), "[24:11:2026 14:05]");
        assert!(saves.exists("OLD") && saves.is_valid("Old.sav"));
        assert_eq!(saves.save_path("OLD"), Some("Old.sav"));
        assert_eq!(saves.save_path("sub\\deep"), Some("sub\\deep.sav"));
        assert_eq!(saves.save_path("demo"), None);
        let twins = SavedGames::new(
            vec![file("a.SAV", 1.0, &VALID), file("A.sav", 1.0, &VALID)],
            None,
        );
        assert_eq!(twins.save_path("A"), Some("A.sav"), "exactly so");
        assert_eq!(twins.save_path("a"), Some("a.SAV"), "the first listed");
        assert!(!saves.is_valid("new.SAV"), "too short");
        assert!(saves.last_save_valid(Some("old")));
        assert!(!saves.last_save_valid(Some("new")));
        assert!(!saves.last_save_valid(Some("")) && !saves.last_save_valid(None));
        // Contents come from the source, only for listed files.
        assert!(saves.read("Old.sav").unwrap().is_err(), "no source");
        assert!(saves.read("gone.sav").is_none());
        let source = MemFiles(HashMap::from([("Old.sav".to_owned(), VALID.to_vec())]));
        let saves = SavedGames::new(saves.files, Some(Rc::new(source)));
        assert_eq!(saves.read("Old.sav").unwrap().unwrap(), VALID);
    }

    /// Files held in memory, written at a fixed time.
    struct Clocked(MemFiles);

    impl SaveFiles for Clocked {
        fn read(&self, path: &str) -> io::Result<Vec<u8>> {
            self.0.read(path)
        }

        fn now(&self) -> (f64, LocalTime) {
            (900_000.0, file("", 900_000.0, &[]).modified)
        }
    }

    #[test]
    fn a_written_save_is_listed_at_once_and_read_from_memory() {
        let source = Clocked(MemFiles(HashMap::from([(
            "old.sav".to_owned(),
            vec![1, 2, 3],
        )])));
        let mut saves = SavedGames::new(
            vec![file("old.sav", 60_000.0, &[1, 2, 3])],
            Some(Rc::new(source)),
        );
        assert_eq!(quick_save_name(), "player_quicksave");
        assert_eq!(autosave_name(), "player_autosave");
        assert_eq!(save_path("My_Save"), "my_save.sav");
        let mut bytes = VALID.to_vec();
        bytes.extend([7; 20]);
        saves.write("new.sav", Rc::new(bytes.clone()));
        // Replacing a file keeps one entry, with the new contents and time.
        saves.write("old.sav", Rc::new(bytes.clone()));
        let rows = saves.rows(false);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].modified.minute, 15);
        assert!(saves.is_valid("new.sav") && saves.is_valid("old.sav"));
        assert_eq!(saves.read("new.sav").unwrap().unwrap(), bytes);
        assert_eq!(saves.read("old.sav").unwrap().unwrap(), bytes);
        assert!(saves.last_save_valid(Some("new")));
        assert_eq!(saves.delete("new.sav"), ["new.sav"]);
        assert!(saves.read("new.sav").is_none());
    }

    /// sav.md 1.4 step 6: a write that cannot open the file leaves the
    /// folder's index as it was (a new name not listed, an existing file
    /// as before); step 7: a write failing once the file is open (and
    /// truncated) leaves contents not known here.
    #[test]
    fn a_write_that_cannot_open_the_file_leaves_the_list_as_it_was() {
        let source = MemFiles(HashMap::from([("old.sav".to_owned(), VALID.to_vec())]));
        let mut saves = SavedGames::new(
            vec![file("old.sav", 60_000.0, &VALID)],
            Some(Rc::new(source)),
        )
        .with_folder("root\\savedgames\\");
        assert_eq!(saves.folder(), "root\\savedgames\\");
        let mut bytes = VALID.to_vec();
        bytes.extend([7; 20]);
        let open = Err(WriteFailure::Open("denied".into()));
        saves.write("new.sav", Rc::new(bytes.clone()));
        saves.write("old.sav", Rc::new(bytes.clone()));
        saves.written("new.sav", &open);
        saves.written("old.sav", &open);
        assert!(saves.read("new.sav").is_none());
        assert_eq!(saves.files().len(), 1);
        assert_eq!(saves.files()[0].modified_ms, 60_000.0);
        assert_eq!(saves.read("old.sav").unwrap().unwrap(), VALID);

        // Two writes of one name: the first written, the second not
        // opened; the first's file stays listed.
        saves.write("new.sav", Rc::new(bytes.clone()));
        saves.write("new.sav", Rc::new(VALID.to_vec()));
        saves.written("new.sav", &Ok(()));
        assert_eq!(saves.read("new.sav").unwrap().unwrap(), VALID);
        saves.written("new.sav", &open);
        assert_eq!(saves.read("new.sav").unwrap().unwrap(), bytes);

        saves.write("old.sav", Rc::new(bytes.clone()));
        saves.written("old.sav", &Err(WriteFailure::Write("full".into())));
        assert!(saves.read("old.sav").is_none());
    }

    #[test]
    fn deleting_removes_only_that_save_and_its_picture() {
        let mut saves = SavedGames::new(
            vec![
                file("a.sav", 1.0, &[]),
                file("A.sav", 1.0, &[]),
                file("A.dds", 1.0, &[]),
                file("b.sav", 1.0, &[]),
                file("b.DDS", 1.0, &[]),
            ],
            None,
        );
        // Names differing in case are distinct rows; each delete takes one.
        // A.dds is A.sav's picture, not a.sav's.
        assert_eq!(saves.rows(false).len(), 3);
        assert_eq!(saves.delete("a.sav"), ["a.sav"]);
        assert_eq!(saves.delete("A.sav"), ["A.sav", "A.dds"]);
        // A picture differing in case, with no save of its exact name.
        assert_eq!(saves.delete("b.sav"), ["b.sav", "b.DDS"]);
        assert!(saves.files().is_empty());
    }

    #[test]
    fn a_save_s_picture_is_its_dds_directly_in_the_folder() {
        let saves = SavedGames::new(
            vec![
                file("Moy.sav", 1.0, &VALID),
                file("moy.DDS", 1.0, &[]),
                file("Moy.dds", 1.0, &[]),
                file("other.sav", 1.0, &VALID),
                file("sub\\other.dds", 1.0, &[]),
                file("third.sav", 1.0, &VALID),
                file("THIRD.dds", 1.0, &[]),
            ],
            None,
        );
        let rows = saves.rows(false);
        let picture = |name: &str| saves.picture(rows.iter().find(|r| r.name == name).unwrap());
        assert_eq!(picture("moy"), Some("Moy.dds"));
        assert_eq!(picture("other"), None, "only directly in the folder");
        assert_eq!(picture("third"), Some("THIRD.dds"));
    }
}
