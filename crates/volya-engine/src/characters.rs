// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The character descriptions as the program reads them
//! (docs/formats/character-descriptions.md, cited by section;
//! [`volya_engine_formats::character_descriptions`] holds the format): the
//! files of `[profiles]`, opened and their ids registered when the game data
//! is read at startup ([`CharacterFiles`], sections 1, 3.1), and the entries
//! loaded by id ([`Characters`], 3.2).
//!
//! The original keeps each file's document open for the run; we keep only
//! the ids and where their entries are, and a [`Characters`] parses a file
//! again when it first loads one of its entries (a leaner structure with the
//! same behaviour, docs/architecture/memory.md rule 5: the files do not
//! change while the program runs). An entry's contents are read once per
//! [`Characters`]; reading the same entry again gives the same value, so
//! the original's sharing of the first read is not observable.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::io;

use crate::core::character;
use crate::core::character::inventory::Supplies;
use crate::core::character_identity::{Descriptions, owner_trader_like, trader_like};
use crate::core::config::{self, Config, PathAliases};
use crate::core::text::StringTable;
use crate::core::vfs::{self, Vfs};
use crate::data::GameData;
use volya_engine_formats::character_descriptions::{
    self as format, PROFILE, Profile, Registry, SPECIFIC_CHARACTER, SpecificCharacter,
};
use volya_engine_formats::cp1251;
use volya_engine_formats::object::{ObjectRecord, TraderLike};
use volya_engine_formats::xml::{self, Document};

/// The registered ids of both lists (3.1).
#[derive(Clone, Debug, Default)]
pub struct CharacterFiles {
    /// From `[profiles] files`.
    pub profiles: Registry,
    /// From `[profiles] specific_characters_files`.
    pub specific_characters: Registry,
}

/// List item `item`'s document (sections 1, 2): its include lines expanded
/// and parsed. A file that cannot be opened is a fatal error.
fn document(tree: &dyn Vfs, aliases: &PathAliases, item: &str) -> io::Result<Document> {
    let path = aliases.path("$game_config$", &format::file_path(item))?;
    let text = match vfs::read(tree, &path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(format::cannot_open(item)),
        Err(e) => return Err(e),
    };
    let text = xml::preprocess(&text, &mut |include| {
        let path = aliases.path("$game_config$", &cp1251::decode(include))?;
        vfs::read(tree, &path)
    })?;
    xml::parse(&text).map_err(|e| io::Error::new(e.kind(), format!("{path}: {e}")))
}

/// The items of `[profiles] key`. A missing section or key gives none (our
/// choice: the spec reads both from every edition's `system.ltx`).
fn items(system: &Config, key: &str) -> Vec<String> {
    format::list(system.get("profiles", key).flatten())
}

impl CharacterFiles {
    /// Opens the files of both lists and registers their ids, the profiles
    /// first (sections 1, 3.1): the fatal errors of a file that cannot be
    /// opened, an entry without id and a duplicate id.
    pub fn register(tree: &dyn Vfs, aliases: &PathAliases, system: &Config) -> io::Result<Self> {
        let mut files = Self::default();
        for (registry, key, entry) in [
            (&mut files.profiles, "files", PROFILE),
            (
                &mut files.specific_characters,
                "specific_characters_files",
                SPECIFIC_CHARACTER,
            ),
        ] {
            for item in items(system, key) {
                registry.register(&item, &document(tree, aliases, &item)?, entry)?;
            }
        }
        Ok(files)
    }
}

/// `[game_relations] communities` (5.5; player-state.md 2.2): from the
/// system configuration, or `config\creatures\game_relations.ltx` when it
/// does not hold the section.
pub fn communities(tree: &dyn Vfs, data: &GameData) -> io::Result<Vec<(String, i32)>> {
    communities_in(tree, &data.aliases, &data.system)
}

/// [`communities`] from the configuration `system` and the path aliases
/// `aliases`.
pub fn communities_in(
    tree: &dyn Vfs,
    aliases: &PathAliases,
    system: &Config,
) -> io::Result<Vec<(String, i32)>> {
    let loaded;
    let relations = match system.section("game_relations") {
        Some(_) => system,
        None => {
            loaded = config::load(
                tree,
                &aliases.path("$game_config$", "creatures\\game_relations.ltx")?,
            )?;
            &loaded
        }
    };
    Ok(character::communities(
        relations
            .get("game_relations", "communities")
            .flatten()
            .unwrap_or(""),
    ))
}

/// The two lists, as the documents' keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum List {
    Profiles,
    SpecificCharacters,
}

/// What a [`Characters`] reads: the game data's parts it needs.
#[derive(Clone, Copy)]
pub struct CharacterData<'a> {
    pub aliases: &'a PathAliases,
    pub system: &'a Config,
    pub strings: &'a StringTable,
    pub files: &'a CharacterFiles,
}

impl<'a> From<&'a GameData> for CharacterData<'a> {
    fn from(data: &'a GameData) -> Self {
        Self {
            aliases: &data.aliases,
            system: &data.system,
            strings: &data.strings,
            files: &data.characters,
        }
    }
}

/// The entries a [`Characters`] has read, each once, which an owner keeps
/// between its uses of the trees ([`Characters::resume`]).
#[derive(Default)]
pub struct ReadEntries {
    communities: Option<Vec<String>>,
    profiles: HashMap<usize, Profile>,
    specific_characters: HashMap<usize, SpecificCharacter>,
    /// The descriptions' supplies read, by id.
    supplies: HashMap<String, Supplies>,
}

/// Entries loaded by id or registration index (3.2), each read once.
pub struct Characters<'a> {
    tree: &'a dyn Vfs,
    data: CharacterData<'a>,
    documents: HashMap<(List, usize), Document>,
    read: ReadEntries,
}

impl<'a> Characters<'a> {
    pub fn new(tree: &'a dyn Vfs, data: &'a GameData) -> Self {
        Self::resume(tree, data.into(), ReadEntries::default())
    }

    /// Over `tree` and `data`, with the entries `read` already read.
    pub fn resume(tree: &'a dyn Vfs, data: CharacterData<'a>, read: ReadEntries) -> Self {
        Self {
            tree,
            data,
            documents: HashMap::new(),
            read,
        }
    }

    /// The entries read, for [`Characters::resume`]; the parsed files go.
    pub fn into_read(self) -> ReadEntries {
        self.read
    }

    /// The game's file tree.
    pub fn tree(&self) -> &'a dyn Vfs {
        self.tree
    }

    /// The game data's parts it reads.
    pub fn data(&self) -> CharacterData<'a> {
        self.data
    }

    fn registry(&self, list: List) -> &'a Registry {
        let files = &self.data.files;
        match list {
            List::Profiles => &files.profiles,
            List::SpecificCharacters => &files.specific_characters,
        }
    }

    /// The entry element of registration index `index` of `list` (3.2),
    /// its file parsed into `documents` once.
    fn element<'d>(
        &self,
        documents: &'d mut HashMap<(List, usize), Document>,
        list: List,
        index: usize,
    ) -> io::Result<&'d xml::Element> {
        let registry = self.registry(list);
        let at = registry.entry(index);
        let item = &registry.files()[at.file];
        let doc = match documents.entry((list, at.file)) {
            Entry::Occupied(e) => e.into_mut(),
            Entry::Vacant(e) => e.insert(document(self.tree, self.data.aliases, item)?),
        };
        let entry = match list {
            List::Profiles => PROFILE,
            List::SpecificCharacters => SPECIFIC_CHARACTER,
        };
        format::entry_element(doc, entry, at.position).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{item}: entry {} changed since startup", at.position),
            )
        })
    }

    /// The profile `id` (sections 3.2, 4).
    pub fn profile(&mut self, id: &str) -> io::Result<&Profile> {
        let index = self.registry(List::Profiles).find(id)?.index;
        if !self.read.profiles.contains_key(&index) {
            let mut documents = std::mem::take(&mut self.documents);
            let read = self
                .element(&mut documents, List::Profiles, index)
                .map(Profile::read);
            self.documents = documents;
            self.read.profiles.insert(index, read?);
        }
        Ok(&self.read.profiles[&index])
    }

    /// The number of specific characters; the last registration index is
    /// one less (3.1).
    pub fn specific_character_count(&self) -> usize {
        self.registry(List::SpecificCharacters).len()
    }

    /// The specific character `id` (sections 3.2, 5).
    pub fn specific_character(&mut self, id: &str) -> io::Result<&SpecificCharacter> {
        let index = self.registry(List::SpecificCharacters).find(id)?.index;
        self.specific_character_at(index)
    }

    /// The specific character of registration index `index` (3.1, 5).
    pub fn specific_character_at(&mut self, index: usize) -> io::Result<&SpecificCharacter> {
        if !self.read.specific_characters.contains_key(&index) {
            if self.read.communities.is_none() {
                let names = communities_in(self.tree, self.data.aliases, self.data.system)?;
                self.read.communities = Some(names.into_iter().map(|(n, _)| n).collect());
            }
            let mut documents = std::mem::take(&mut self.documents);
            let names = self.read.communities.as_deref().unwrap_or_default();
            let read = self
                .element(&mut documents, List::SpecificCharacters, index)
                .and_then(|e| {
                    SpecificCharacter::read(e, self.data.strings, &|c| names.iter().any(|n| n == c))
                });
            self.documents = documents;
            self.read.specific_characters.insert(index, read?);
        }
        Ok(&self.read.specific_characters[&index])
    }

    /// The character information's start dialog of `record` as it comes
    /// online (docs/behavior/character-talk-state.md 6.2, talk.md 6): its
    /// specific character's `start_dialog` (CH-2 5), stored without being
    /// looked up (6.3); empty for a record without a Trader-like block or
    /// a specific character. A specific character no list registers is an
    /// error (CH-1 3.2).
    pub fn start_dialog(&mut self, record: &ObjectRecord) -> io::Result<String> {
        match trader_like(record).map(|t| t.specific_character.as_str()) {
            Some(id) if !id.is_empty() => Ok(self.specific_character(id)?.start_dialog.clone()),
            _ => Ok(String::new()),
        }
    }

    /// The `crouch_type` of `record`'s specific character
    /// (stalker-motions.md 10), as `start_dialog` finds it; 0 for a record
    /// without one (believed: the value of an absent element).
    pub fn crouch_type(&mut self, record: &ObjectRecord) -> io::Result<i32> {
        match trader_like(record).map(|t| t.specific_character.as_str()) {
            Some(id) if !id.is_empty() => Ok(self.specific_character(id)?.crouch_type),
            _ => Ok(0),
        }
    }

    /// The `panic_threshold` of `record`'s specific character
    /// (stalker-combat.md 1.2: 0 when the element is absent), as
    /// `start_dialog` finds it; 0 for a record without one.
    pub fn panic_threshold(&mut self, record: &ObjectRecord) -> io::Result<f32> {
        match trader_like(record).map(|t| t.specific_character.as_str()) {
            Some(id) if !id.is_empty() => Ok(self.specific_character(id)?.panic_threshold),
            _ => Ok(0.0),
        }
    }

    /// The `hit_probability_factor` of `record`'s specific character
    /// (bullet-flight.md 4.4 step 1; 1 when the element is absent), as
    /// `start_dialog` finds it; 1 for a record without one, as for an
    /// absent element.
    pub fn hit_probability_factor(&mut self, record: &ObjectRecord) -> io::Result<f32> {
        match trader_like(record).map(|t| t.specific_character.as_str()) {
            Some(id) if !id.is_empty() => Ok(self.specific_character(id)?.hit_probability_factor),
            _ => Ok(1.0),
        }
    }

    /// The voice prefix of `record`'s character as it comes online (script
    /// API T 6.5): its specific character's `snd_config`
    /// (character-descriptions.md), as `start_dialog` finds it; empty for
    /// a record without one.
    pub fn voice_prefix(&mut self, record: &ObjectRecord) -> io::Result<String> {
        match trader_like(record).map(|t| t.specific_character.as_str()) {
            Some(id) if !id.is_empty() => Ok(self.specific_character(id)?.snd_config.clone()),
            _ => Ok(String::new()),
        }
    }

    /// Whether the money of `record`'s owner never falls as it comes online
    /// (script API S 6.1 step 1): the `infinitive` attribute of its
    /// specific character's `money` element, as `start_dialog` finds it,
    /// for a stalker, the trader or the player; false for a record without
    /// one.
    pub fn money_infinitive(&mut self, record: &ObjectRecord) -> io::Result<bool> {
        match owner_trader_like(record).map(|t| t.specific_character.as_str()) {
            Some(id) if !id.is_empty() => Ok(self.specific_character(id)?.money.infinitive),
            _ => Ok(false),
        }
    }

    /// The specific character of a Trader-like block (player-state.md
    /// 2.2): the block's own if named, else its profile's; none for a
    /// profile that names none. The choice that sets it in the block is
    /// docs/behavior/character-identity.md's
    /// ([`crate::core::character_identity`], the player's too: section 7).
    pub fn for_trader(&mut self, trader: &TraderLike) -> io::Result<Option<&SpecificCharacter>> {
        let id = if trader.specific_character.is_empty() {
            match &self.profile(&trader.character_profile)?.specific_character {
                Some(id) => id.clone(),
                None => return Ok(None),
            }
        } else {
            trader.specific_character.to_string()
        };
        self.specific_character(&id).map(Some)
    }
}

/// The descriptions of docs/behavior/character-identity.md 1.2: CH-1's
/// profiles and specific characters, by id and registration index.
impl Descriptions for Characters<'_> {
    fn profile(&mut self, id: &str) -> io::Result<&Profile> {
        Characters::profile(self, id)
    }

    fn count(&self) -> usize {
        self.specific_character_count()
    }

    fn at(&mut self, index: usize) -> io::Result<&SpecificCharacter> {
        self.specific_character_at(index)
    }

    fn find(&mut self, id: &str) -> io::Result<&SpecificCharacter> {
        self.specific_character(id)
    }

    /// Read once per description, includes under `$game_config$`
    /// (new-game-supplies.md 1.1: believed the folder itself).
    fn supplies(&mut self, id: &str) -> io::Result<Supplies> {
        if let Some(s) = self.read.supplies.get(id) {
            return Ok(s.clone());
        }
        let text = Supplies::bytes(&self.specific_character(id)?.supplies);
        let base = self.data.aliases.path("$game_config$", "")?;
        let read = Supplies::of(&config::parse_in(self.tree, &text, &base)?);
        self.read.supplies.insert(id.to_owned(), read.clone());
        Ok(read)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture;
    use volya_engine_formats::character_descriptions::FailedCheck;
    use volya_engine_formats::ltx;

    const PROFILES: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<xml>\n;---\n\
        <character id=\"trader\"><class>Trader</class>\
        <specific_character>trader</specific_character></character>\n\
        <character id=\"novice\"><class>Novice</class></character>\n</xml>";
    const SPECIFIC: &str = "<xml>\n<specific_character id=\"trader\" no_random = \"1\">\n\
        <name>trader_name</name><bio>trader_bio</bio>\n\
        #include \"gameplay\\dialogs.xml\"\n\
        <community>Trader</community><rank>330</rank><reputation>23</reputation>\n\
        </specific_character>\n</xml>";
    const SYSTEM: &str = "[profiles]\nfiles =  npc_profile\nspecific_characters_files = a,b\n\
        [game_relations]\ncommunities = stalker, 0, trader, 1\n";

    /// The fixture's tree with `files` in `config\gameplay\`, and its data
    /// with configuration `system` and its character files registered.
    fn game(system: &str, files: &[(&str, &str)]) -> (fixture::MemVfs, io::Result<GameData>) {
        let mut tree = fixture::tree();
        for (name, text) in files {
            tree.insert(&format!("gamedata/config/gameplay/{name}"), *text);
        }
        let mut data = fixture::data(&tree);
        data.system = ltx::parse(system.as_bytes()).unwrap();
        let registered = CharacterFiles::register(&tree, &data.aliases, &data.system);
        let data = registered.map(|c| {
            data.characters = c;
            data
        });
        (tree, data)
    }

    /// A Trader-like block of profile `profile` and no specific character.
    fn trader(profile: &str) -> TraderLike {
        TraderLike {
            money: 0,
            specific_character: String::new().into(),
            trader_flags: 0,
            character_profile: profile.into(),
            community: -1,
            rank: format::NOT_SET,
            reputation: format::NOT_SET,
            character_name: String::new().into(),
        }
    }

    fn check(e: &io::Error) -> &FailedCheck {
        FailedCheck::of(e).expect("a failed check")
    }

    #[test]
    fn the_lists_files_are_registered_and_entries_loaded() {
        let (tree, data) = game(
            SYSTEM,
            &[
                ("npc_profile.xml", PROFILES),
                ("a.xml", SPECIFIC),
                ("b.xml", "<xml></xml>"),
                ("dialogs.xml", "<start_dialog>hello</start_dialog>"),
            ],
        );
        let data = data.unwrap();
        assert_eq!(data.characters.profiles.len(), 2);
        assert_eq!(data.characters.specific_characters.files(), ["a", "b"]);
        let mut characters = Characters::new(&tree, &data);
        assert_eq!(characters.specific_character_count(), 1);
        let novice = characters.profile("novice").unwrap();
        assert_eq!(novice.class.as_deref(), Some("novice"));
        let c = characters.for_trader(&trader("trader")).unwrap().unwrap();
        assert_eq!(
            (c.id.as_str(), c.community.as_str(), c.rank),
            ("trader", "trader", 330)
        );
        assert!(c.no_random);
        assert_eq!(c.start_dialog, "hello");
        // A profile without its own specific character gives none here.
        assert!(characters.for_trader(&trader("novice")).unwrap().is_none());
    }

    #[test]
    fn a_listed_file_that_cannot_be_opened_is_fatal() {
        let (_, data) = game(
            SYSTEM,
            &[
                ("npc_profile.xml", PROFILES),
                ("a.xml", SPECIFIC),
                ("dialogs.xml", ""),
            ],
        );
        let e = data.err().unwrap();
        assert_eq!(check(&e).description, "error while parsing XML file");
        assert_eq!(check(&e).argument.as_deref(), Some("b.xml"));
    }

    #[test]
    fn a_file_listed_twice_is_a_duplicate() {
        let system = "[profiles]\nfiles = npc_profile, npc_profile\n";
        let (_, data) = game(system, &[("npc_profile.xml", PROFILES)]);
        let e = data.err().unwrap();
        assert_eq!(check(&e).description, "duplicate item id");
        assert_eq!(check(&e).argument.as_deref(), Some("trader"));
    }

    #[test]
    fn an_undefined_id_and_an_unlisted_community_are_fatal() {
        let system = "[profiles]\nfiles = npc_profile\nspecific_characters_files = a\n\
            [game_relations]\ncommunities = stalker, 0\n";
        let (tree, data) = game(
            system,
            &[
                ("npc_profile.xml", PROFILES),
                ("a.xml", SPECIFIC),
                ("dialogs.xml", ""),
            ],
        );
        let data = data.unwrap();
        let mut characters = Characters::new(&tree, &data);
        let e = characters.profile("Trader").unwrap_err();
        assert_eq!(check(&e).log, ["[0]=[trader]", "[1]=[novice]"]);
        let e = characters.specific_character("trader").unwrap_err();
        assert_eq!(check(&e).description, "item not found, id");
        assert_eq!(check(&e).argument.as_deref(), Some("trader"));
    }

    #[test]
    fn without_the_lists_nothing_is_read() {
        let (_, data) = game("[other]\n", &[]);
        let data = data.unwrap();
        assert!(data.characters.profiles.is_empty());
        assert!(data.characters.specific_characters.files().is_empty());
    }
}
