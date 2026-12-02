// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Chunk 9: the registries (docs/formats/sav.md section 9), read and written
//! by part: a flat byte stream of nine parts and the active task. Fields
//! whose meaning the spec leaves unestablished are kept as stored and named
//! by their place; whatever the spec gives no check for is read as stored
//! and written back unchanged (TODO(#1430): what the original does with it).

use std::io;

use crate::packet::{Reader, Writer, count, invalid};

/// The `u16` "none" of object ids and the active objective index.
pub const NONE: u16 = 0xFFFF;

/// Map-location flag bit: only locations with it set are written (section 9).
pub const MAP_LOCATION_SAVED: u32 = 0x01;

/// A registry keyed by object id: (object id, value) entries, read and
/// written in the order held. The game writes them in increasing id order,
/// so a builder holds them that way.
pub type PerObject<T> = Vec<(u16, T)>;

/// Part 1: a known info portion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InfoPortion {
    pub id: String,
    /// Game time received.
    pub received: u64,
}

/// Part 2: an object's relations.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Relations {
    /// Personal goodwill: object id, goodwill.
    pub personal: Vec<(u16, i32)>,
    /// Community goodwill: community index, goodwill.
    pub community: Vec<(i32, i32)>,
}

/// Part 3: a talk contact. Its 6 padding bytes are not kept; they are
/// written as 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TalkContact {
    pub time: u64,
    /// [`NONE`] for none.
    pub object_id: u16,
}

/// Part 4: an encyclopedia article.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Article {
    /// Game time received.
    pub received: u64,
    pub id: String,
    /// The read flag, as stored (its values are not given).
    pub read: u8,
    pub article_type: u32,
}

/// Part 5: a news item.
#[derive(Clone, Debug, PartialEq)]
pub struct News {
    pub news_type: u32,
    pub text: String,
    pub time: u64,
    pub texture: String,
    pub texture_rectangle: [f32; 4],
}

/// Part 6: a named counter: an entry of the in-use registry of specific
/// characters (docs/behavior/character-identity.md 2.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamedCounter {
    pub name: String,
    pub value: i32,
}

/// Part 7: a map location.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapLocation {
    pub object_id: u16,
    pub location_type: String,
    /// The `u8` after the location type, as stored (the game writes 0).
    pub after_type: u8,
    /// The location state's object id.
    pub state_object_id: u16,
    pub hint: String,
    pub flags: u32,
}

/// Part 8: a task objective (section 9.8).
#[derive(Clone, Debug, PartialEq)]
pub struct Objective {
    /// The first `u32` (meaning unestablished).
    pub first: u32,
    /// Objective state (values unestablished).
    pub state: u32,
    pub text: String,
    pub map_location_type: String,
    /// The second state field, as stored (the game writes [`Self::state`]).
    pub state_again: u32,
    /// Target of the map location, [`NONE`] for none.
    pub object_id: u16,
    /// As stored (its values are not given).
    pub map_location_hidden: u8,
    pub map_location_hint: String,
    pub icon_texture: String,
    /// x, y, width, height.
    pub icon_rectangle: [f32; 4],
    pub article: String,
    pub infoportions_complete: Vec<String>,
    pub infoportions_fail: Vec<String>,
    pub infoportions_set_complete: Vec<String>,
    pub infoportions_set_fail: Vec<String>,
    /// "Has functions", as stored: the game writes 1 if any function list
    /// is non-empty; the lists are present when it is not 0.
    pub has_functions: u8,
    pub functions_complete: Vec<String>,
    pub functions_fail: Vec<String>,
    pub functions_call_complete: Vec<String>,
    pub functions_call_fail: Vec<String>,
}

/// Part 8: a task record (section 9.8).
#[derive(Clone, Debug, PartialEq)]
pub struct Task {
    /// Id in `config\gameplay\game_tasks.xml`.
    pub id: String,
    pub received: u64,
    pub finished: u64,
    /// The third game time (meaning unestablished).
    pub third_time: u64,
    pub title: String,
    pub objectives: Vec<Objective>,
}

/// The active task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveTask {
    /// Empty if none.
    pub id: String,
    /// Active objective index, [`NONE`] for none.
    pub objective: u16,
}

impl Default for ActiveTask {
    fn default() -> Self {
        Self {
            id: String::new(),
            objective: NONE,
        }
    }
}

/// Part 9: a statistics detail (section 9.10); the meanings of its values
/// and last string are unestablished.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatisticsDetail {
    pub key: String,
    pub values: [u32; 2],
    /// Read only for a simulation header version above 2.
    pub last: Option<String>,
}

/// What ends a statistics record: the section key, or for simulation header
/// version 2 a `u32` legacy code (section 9.10).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SectionKey {
    Key(String),
    LegacyCode(u32),
}

/// Part 9: a statistics record (section 9.10).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Statistics {
    pub details: Vec<StatisticsDetail>,
    pub section_key: SectionKey,
}

/// Chunk 9 by part (section 9).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Registries {
    pub info_portions: PerObject<Vec<InfoPortion>>,
    pub relations: PerObject<Relations>,
    /// Written as read: nothing fills it in this edition (talk.md 7).
    pub talk_contacts: PerObject<Vec<TalkContact>>,
    pub articles: PerObject<Vec<Article>>,
    pub news: PerObject<Vec<News>>,
    /// Keyed by name; kept in the order read (the order is not defined).
    pub named_counters: Vec<NamedCounter>,
    /// All of an object's locations; only those with [`MAP_LOCATION_SAVED`]
    /// are written.
    pub map_locations: PerObject<Vec<MapLocation>>,
    pub tasks: PerObject<Vec<Task>>,
    pub active_task: ActiveTask,
    pub statistics: PerObject<Vec<Statistics>>,
}

fn strings(r: &mut Reader) -> io::Result<Vec<String>> {
    r.list(|r| r.string())
}

fn write_strings(w: &mut Writer, items: &[String]) -> io::Result<()> {
    w.u32(count(items.len(), "strings")?);
    items.iter().try_for_each(|s| w.string(s))
}

fn rectangle(r: &mut Reader) -> io::Result<[f32; 4]> {
    Ok([r.float()?, r.float()?, r.float()?, r.float()?])
}

/// A per-object map, entries as stored.
fn per_object<T>(
    r: &mut Reader,
    mut value: impl FnMut(&mut Reader) -> io::Result<T>,
) -> io::Result<PerObject<T>> {
    r.list(|r| Ok((r.u16()?, value(r)?)))
}

fn write_per_object<T>(
    w: &mut Writer,
    map: &PerObject<T>,
    what: &str,
    mut value: impl FnMut(&mut Writer, &T) -> io::Result<()>,
) -> io::Result<()> {
    w.u32(count(map.len(), what)?);
    for (id, v) in map {
        let id = *id;
        w.u16(id);
        value(w, v)?;
    }
    Ok(())
}

/// `u32` count, then the items, each of which may fail.
fn write_list<T>(
    w: &mut Writer,
    items: &[T],
    what: &str,
    mut item: impl FnMut(&mut Writer, &T) -> io::Result<()>,
) -> io::Result<()> {
    w.u32(count(items.len(), what)?);
    items.iter().try_for_each(|i| item(w, i))
}

fn read_objective(r: &mut Reader) -> io::Result<Objective> {
    let first = r.u32()?;
    let state = r.u32()?;
    let text = r.string()?;
    let map_location_type = r.string()?;
    let object_id = r.u16()?;
    let state_again = r.u32()?;
    let map_location_hidden = r.u8()?;
    let map_location_hint = r.string()?;
    let icon_texture = r.string()?;
    let icon_rectangle = rectangle(r)?;
    let article = r.string()?;
    let infoportions_complete = strings(r)?;
    let infoportions_fail = strings(r)?;
    let infoportions_set_complete = strings(r)?;
    let infoportions_set_fail = strings(r)?;
    let has_functions = r.u8()?;
    let mut functions: [Vec<String>; 4] = Default::default();
    if has_functions != 0 {
        for list in &mut functions {
            *list = strings(r)?;
        }
    }
    let [
        functions_complete,
        functions_fail,
        functions_call_complete,
        functions_call_fail,
    ] = functions;
    Ok(Objective {
        first,
        state,
        text,
        map_location_type,
        state_again,
        object_id,
        map_location_hidden,
        map_location_hint,
        icon_texture,
        icon_rectangle,
        article,
        infoportions_complete,
        infoportions_fail,
        infoportions_set_complete,
        infoportions_set_fail,
        has_functions,
        functions_complete,
        functions_fail,
        functions_call_complete,
        functions_call_fail,
    })
}

fn write_objective(w: &mut Writer, o: &Objective) -> io::Result<()> {
    w.u32(o.first);
    w.u32(o.state);
    w.string(&o.text)?;
    w.string(&o.map_location_type)?;
    w.u16(o.object_id);
    w.u32(o.state_again);
    w.u8(o.map_location_hidden);
    w.string(&o.map_location_hint)?;
    w.string(&o.icon_texture)?;
    o.icon_rectangle.iter().for_each(|&f| w.float(f));
    w.string(&o.article)?;
    write_strings(w, &o.infoportions_complete)?;
    write_strings(w, &o.infoportions_fail)?;
    write_strings(w, &o.infoportions_set_complete)?;
    write_strings(w, &o.infoportions_set_fail)?;
    let functions = [
        &o.functions_complete,
        &o.functions_fail,
        &o.functions_call_complete,
        &o.functions_call_fail,
    ];
    w.u8(o.has_functions);
    if o.has_functions != 0 {
        functions.iter().try_for_each(|f| write_strings(w, f))?;
    } else if functions.iter().any(|f| !f.is_empty()) {
        return Err(invalid(
            "task objective: function lists without \"has functions\"",
        ));
    }
    Ok(())
}

impl Task {
    /// Reads a task record (section 9.8).
    pub fn read(r: &mut Reader) -> io::Result<Self> {
        Ok(Self {
            id: r.string()?,
            received: r.u64()?,
            finished: r.u64()?,
            third_time: r.u64()?,
            title: r.string()?,
            objectives: r.list(read_objective)?,
        })
    }

    pub fn write(&self, w: &mut Writer) -> io::Result<()> {
        w.string(&self.id)?;
        w.u64(self.received);
        w.u64(self.finished);
        w.u64(self.third_time);
        w.string(&self.title)?;
        write_list(w, &self.objectives, "task objectives", write_objective)
    }
}

impl Statistics {
    /// Reads a statistics record (section 9.10) of a save whose simulation
    /// header has `version`: each detail's last string only above 2, the
    /// section key unless 2 (then a legacy code).
    pub fn read(r: &mut Reader, version: u32) -> io::Result<Self> {
        let details = r.list(|r| {
            Ok(StatisticsDetail {
                key: r.string()?,
                values: [r.u32()?, r.u32()?],
                last: if version > 2 { Some(r.string()?) } else { None },
            })
        })?;
        let section_key = if version == 2 {
            SectionKey::LegacyCode(r.u32()?)
        } else {
            SectionKey::Key(r.string()?)
        };
        Ok(Self {
            details,
            section_key,
        })
    }

    /// Writes the record as [`Self::read`] reads it for `version`; fails
    /// when a field that version reads is missing.
    pub fn write(&self, w: &mut Writer, version: u32) -> io::Result<()> {
        let mismatch = || invalid(format!("statistics record does not fit version {version}"));
        write_list(w, &self.details, "statistics details", |w, d| {
            w.string(&d.key)?;
            d.values.iter().for_each(|&v| w.u32(v));
            match (&d.last, version > 2) {
                (Some(last), true) => w.string(last),
                (None, false) => Ok(()),
                _ => Err(mismatch()),
            }
        })?;
        match (&self.section_key, version == 2) {
            (SectionKey::LegacyCode(code), true) => w.u32(*code),
            (SectionKey::Key(key), false) => w.string(key)?,
            _ => return Err(mismatch()),
        }
        Ok(())
    }
}

impl Registries {
    /// Reads chunk 9's payload for a save whose simulation header has
    /// `version` (section 4). Bytes after the last part are not read.
    pub fn read(payload: &[u8], version: u32) -> io::Result<Self> {
        let r = &mut Reader::new(payload);
        let info_portions = per_object(r, |r| {
            r.list(|r| {
                Ok(InfoPortion {
                    id: r.string()?,
                    received: r.u64()?,
                })
            })
        })?;
        let relations = per_object(r, |r| {
            Ok(Relations {
                personal: r.list(|r| Ok((r.u16()?, r.s32()?)))?,
                community: r.list(|r| Ok((r.s32()?, r.s32()?)))?,
            })
        })?;
        let talk_contacts = per_object(r, |r| {
            r.list(|r| {
                let contact = TalkContact {
                    time: r.u64()?,
                    object_id: r.u16()?,
                };
                r.take(6)?;
                Ok(contact)
            })
        })?;
        let articles = per_object(r, |r| {
            r.list(|r| {
                Ok(Article {
                    received: r.u64()?,
                    id: r.string()?,
                    read: r.u8()?,
                    article_type: r.u32()?,
                })
            })
        })?;
        let news = per_object(r, |r| {
            r.list(|r| {
                Ok(News {
                    news_type: r.u32()?,
                    text: r.string()?,
                    time: r.u64()?,
                    texture: r.string()?,
                    texture_rectangle: rectangle(r)?,
                })
            })
        })?;
        let named_counters = r.list(|r| {
            Ok(NamedCounter {
                name: r.string()?,
                value: r.s32()?,
            })
        })?;
        let map_locations = per_object(r, |r| {
            r.list(|r| {
                let object_id = r.u16()?;
                let location_type = r.string()?;
                Ok(MapLocation {
                    object_id,
                    location_type,
                    after_type: r.u8()?,
                    state_object_id: r.u16()?,
                    hint: r.string()?,
                    flags: r.u32()?,
                })
            })
        })?;
        let tasks = per_object(r, |r| r.list(Task::read))?;
        let active_task = ActiveTask {
            id: r.string()?,
            objective: r.u16()?,
        };
        let statistics = per_object(r, |r| r.list(|r| Statistics::read(r, version)))?;
        Ok(Self {
            info_portions,
            relations,
            talk_contacts,
            articles,
            news,
            named_counters,
            map_locations,
            tasks,
            active_task,
            statistics,
        })
    }

    /// Writes chunk 9's payload for simulation header `version`.
    pub fn write(&self, version: u32) -> io::Result<Vec<u8>> {
        let w = &mut Writer::new();
        write_per_object(w, &self.info_portions, "info portions", |w, list| {
            write_list(w, list, "info portions", |w, i| {
                w.string(&i.id)?;
                w.u64(i.received);
                Ok(())
            })
        })?;
        write_per_object(w, &self.relations, "relations", |w, r| {
            w.list(&r.personal, |w, &(id, goodwill)| {
                w.u16(id);
                w.s32(goodwill);
            })?;
            w.list(&r.community, |w, &(index, goodwill)| {
                w.s32(index);
                w.s32(goodwill);
            })
        })?;
        write_per_object(w, &self.talk_contacts, "talk contacts", |w, list| {
            w.list(list, |w, c| {
                w.u64(c.time);
                w.u16(c.object_id);
                w.bytes(&[0; 6]);
            })
        })?;
        write_per_object(w, &self.articles, "articles", |w, list| {
            write_list(w, list, "articles", |w, a| {
                w.u64(a.received);
                w.string(&a.id)?;
                w.u8(a.read);
                w.u32(a.article_type);
                Ok(())
            })
        })?;
        write_per_object(w, &self.news, "news", |w, list| {
            write_list(w, list, "news", |w, n| {
                w.u32(n.news_type);
                w.string(&n.text)?;
                w.u64(n.time);
                w.string(&n.texture)?;
                n.texture_rectangle.iter().for_each(|&f| w.float(f));
                Ok(())
            })
        })?;
        write_list(w, &self.named_counters, "named counters", |w, c| {
            w.string(&c.name)?;
            w.s32(c.value);
            Ok(())
        })?;
        write_per_object(w, &self.map_locations, "map locations", |w, list| {
            let saved: Vec<_> = list
                .iter()
                .filter(|l| l.flags & MAP_LOCATION_SAVED != 0)
                .collect();
            write_list(w, &saved, "map locations", |w, l| {
                w.u16(l.object_id);
                w.string(&l.location_type)?;
                w.u8(l.after_type);
                w.u16(l.state_object_id);
                w.string(&l.hint)?;
                w.u32(l.flags);
                Ok(())
            })
        })?;
        write_per_object(w, &self.tasks, "tasks", |w, list| {
            write_list(w, list, "tasks", |w, t| t.write(w))
        })?;
        w.string(&self.active_task.id)?;
        w.u16(self.active_task.objective);
        write_per_object(w, &self.statistics, "statistics", |w, list| {
            write_list(w, list, "statistics", |w, s| s.write(w, version))
        })?;
        Ok(std::mem::take(&mut w.data))
    }
}

#[cfg(test)]
mod tests;
