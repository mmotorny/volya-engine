// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The diagnostic log on the web (#346, #1289, #1298, #1300, #1311;
//! `volya_engine::core::diagnostics`, docs/architecture/diagnostics.md). The
//! page turns it on as the engine starts (always, #669). While on, the
//! session's recorder is the global `tracing` subscriber and its events are
//! appended once per period to the log kept in wasm memory and mirrored
//! write-behind to OPFS (`volya-engine/diagnostic-log/0` … `5`, held by
//! `static/io-worker.js` behind [`crate::io_ring::WebDiagStore`]). Where those
//! files can't be opened (another copy of the app holds them, or shared memory
//! is unavailable), the log is kept in memory alone for the session. While off
//! (a moment, as Delete saves and settings deletes it, and in tests),
//! recording's callsites are disabled and nothing runs per frame beyond
//! `tracing`'s check of them. Turning it off deletes the log (#536).
//!
//! Every way the engine or a game ends records an `engine.end` event and
//! stores the period at once ([`end`], and after a frame whose engine
//! recorded one), before the context can go away.

use std::cell::{Cell, RefCell};

use volya_engine::core::console::SessionLogDelta;
use volya_engine::core::diagnostics::{
    self, Diagnostics, Log, MemoryStore, RecordedEnd, SegmentStore, SessionRing, Value,
};
use wasm_bindgen::prelude::*;

use crate::io_ring::WebDiagStore;

/// The period while the game runs, ms.
const PERIOD_MS: f64 = 1000.0;
/// The period otherwise (the app's own screens), ms.
const IDLE_PERIOD_MS: f64 = 10_000.0;

enum Store {
    WriteBehind(WebDiagStore),
    Memory(MemoryStore),
}

impl SegmentStore for Store {
    fn len(&mut self, segment: usize) -> std::io::Result<u64> {
        match self {
            Store::WriteBehind(s) => s.len(segment),
            Store::Memory(m) => m.len(segment),
        }
    }

    fn read_at(&mut self, segment: usize, offset: u64, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Store::WriteBehind(s) => s.read_at(segment, offset, buf),
            Store::Memory(m) => m.read_at(segment, offset, buf),
        }
    }

    fn write_at(&mut self, segment: usize, offset: u64, bytes: &[u8]) -> std::io::Result<()> {
        match self {
            Store::WriteBehind(s) => s.write_at(segment, offset, bytes),
            Store::Memory(m) => m.write_at(segment, offset, bytes),
        }
    }

    fn truncate(&mut self, segment: usize, len: u64) -> std::io::Result<()> {
        match self {
            Store::WriteBehind(s) => s.truncate(segment, len),
            Store::Memory(m) => m.truncate(segment, len),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Store::WriteBehind(s) => s.flush(),
            Store::Memory(m) => m.flush(),
        }
    }
}

struct Session {
    diagnostics: Diagnostics,
    /// Set once the store is open while logging is on; events wait in the
    /// recorder until then.
    log: Option<Log<Store>>,
    /// Compressed `<= 62 KiB` gameplay session ring (`chunks[0]` + rolling tail,
    /// backed by segments `4..6` of `log`'s [`Store`]).
    session_ring: SessionRing,
    /// Incremental `xray_player.log` deltas waiting to be flushed with the
    /// period's trace events.
    pending_log_deltas: Vec<SessionLogDelta>,
    /// Whether the log is kept in OPFS (else in memory).
    stored: bool,
    /// What the page told of the session (a JSON object).
    page: serde_json::Value,
    /// When the period began (`performance.now()`, ms).
    period_start: f64,
}

fn merge_log_deltas(deltas: &mut Vec<SessionLogDelta>) -> Option<SessionLogDelta> {
    if deltas.is_empty() {
        return None;
    }
    let mut out = SessionLogDelta::default();
    for d in deltas.drain(..) {
        out.file_set_up |= d.file_set_up;
        if d.cleared {
            out.cleared = true;
            out.appended.clear();
        }
        out.appended.extend_from_slice(&d.appended);
    }
    Some(out)
}

/// Queues an incremental `xray_player.log` delta from `App` to be persisted in
/// the active gameplay session's current chunk alongside its trace events.
pub fn record_game_log_delta(delta: SessionLogDelta) {
    if !on() {
        return;
    }
    let _ = SESSION.try_with(|s| {
        if let Ok(mut s) = s.try_borrow_mut()
            && let Some(s) = s.as_mut()
        {
            s.pending_log_deltas.push(delta);
        }
    });
}

thread_local! {
    /// Made when logging is first turned on in this run.
    static SESSION: RefCell<Option<Session>> = const { RefCell::new(None) };
    /// Whether logging is on: off until the page turns it on.
    static ON: Cell<bool> = const { Cell::new(false) };
    /// Whether graphics are set up (the session event can be made).
    static STARTED: Cell<bool> = const { Cell::new(false) };
    /// Active gameplay session `pid` (from [`begin_game_session`] until its
    /// terminal end).
    static GAME_SESSION_PID: Cell<Option<u32>> = const { Cell::new(None) };
    /// Latest gameplay session `pid` started in this wasm instance, so
    /// [`clear_session`] skips wiping raw logs if a newer game has already
    /// launched.
    static LAST_GAME_SESSION_PID: Cell<Option<u32>> = const { Cell::new(None) };
    /// Gameplay session `pid` that just ended with a terminal reason, taken once
    /// by `main.js` to seal and queue the session's log archive.
    static ENDED_GAME_SESSION: Cell<Option<u32>> = const { Cell::new(None) };
    /// Settles once the last op on the log's store is done ([`exclusive`]).
    static STORE_OPS: RefCell<Option<js_sys::Promise>> = const { RefCell::new(None) };
}

fn note_game_session_ended() {
    if let Some(pid) = GAME_SESSION_PID.take() {
        ENDED_GAME_SESSION.set(Some(pid));
    }
}

/// Runs `f` once the ops on the log's store before it are done, so one
/// can't open the store's handles while another holds them (#428): the
/// log is reported on, and read, only once its store is open.
async fn exclusive<T>(f: impl Future<Output = T>) -> T {
    let mut done = None;
    let mine = js_sys::Promise::new(&mut |resolve, _| done = Some(resolve));
    let before = STORE_OPS.with(|o| o.borrow_mut().replace(mine));
    if let Some(before) = before {
        let _ = wasm_bindgen_futures::JsFuture::from(before).await;
    }
    let result = f.await;
    if let Some(done) = done {
        let _ = done.call0(&JsValue::UNDEFINED);
    }
    result
}

/// Microseconds since the Unix epoch, at `performance.now()`'s resolution:
/// the time origin plus the page's clock.
fn clock() -> f64 {
    crate::epoch_now() * 1000.0
}

/// Whether logging is on.
pub fn on() -> bool {
    ON.with(Cell::get)
}

/// The `diagnostics_set` op: turns logging on or off (on as the engine
/// starts; off and on again to delete it, and in tests). On, the session's
/// recorder starts (the first time in this run: `page` is what the page tells
/// of it, a JSON object: `version`, `user_agent`, `screen`, `dpr`, `cores`,
/// `navigation`, `restored_reload`, `display_mode`) and the log's store opens,
/// and `previous_end` (the `engine.end` an earlier session's page kept as it
/// closed: `{pid, cat, ts, reason, message}`) is added to the log unless that
/// session stored its own. Off, recording stops, the events waiting are
/// dropped, the store closes and the log is deleted (#536; also a log left
/// from before while already off). Answers the log's status after ([`status`]),
/// off with `deleted`: whether no log is left.
pub async fn set(
    on: bool,
    page: &serde_json::Value,
    previous_end: &serde_json::Value,
) -> serde_json::Value {
    exclusive(async {
        let deleted = if on {
            switch_on(page, previous_end).await;
            None
        } else {
            Some(switch_off_and_delete().await)
        };
        let mut status = status_now().await;
        if let Some(deleted) = deleted {
            status["deleted"] = deleted.into();
        }
        status
    })
    .await
}

async fn switch_off_and_delete() -> bool {
    GAME_SESSION_PID.set(None);
    LAST_GAME_SESSION_PID.set(None);
    ENDED_GAME_SESSION.set(None);
    let mut old_log = None;
    if self::on() {
        ON.with(|o| o.set(false));
        SESSION.with(|s| {
            if let Some(s) = s.borrow_mut().as_mut() {
                // Dropped, not stored: the log is deleted next.
                s.diagnostics.take_ended();
                s.diagnostics.summarize();
                s.diagnostics.take_pending();
                s.pending_log_deltas.clear();
                s.session_ring = SessionRing::default();
                old_log = s.log.take();
                s.stored = false;
            }
        });
        diagnostics::set_recording(false);
    }
    let deleted = match crate::io_ring() {
        Some(ring) => match ring.close_diagnostics(true).await {
            Ok(deleted) => deleted,
            Err(e) => {
                web_sys::console::warn_2(&"diagnostic log: not deleted".into(), &e);
                false
            }
        },
        None => true,
    };
    drop(old_log);
    deleted
}

async fn switch_on(page: &serde_json::Value, previous_end: &serde_json::Value) {
    if self::on() {
        return;
    }
    ON.with(|o| o.set(true));
    diagnostics::set_recording(true);
    let first = SESSION.with(|s| s.borrow().is_none());
    if first {
        begin(page);
    } else {
        SESSION.with(|s| {
            if let Some(s) = s.borrow_mut().as_mut() {
                reset_session_state(s);
            }
        });
        tracing::info!("diagnostic log on");
    }
    if STARTED.with(Cell::get) {
        session_event().await;
    }
    let end = recorded_end(previous_end);
    // A page closed before this one (a reload) ends its worker as it goes,
    // but the browser lets go of the worker's files a little later (#633).
    let closed = end.as_ref().is_some_and(|e| e.reason == "page_closed");
    let (mut log, mut session_ring, stored) = open_log(closed).await;
    let prefix = SESSION
        .with(|s| {
            s.borrow()
                .as_ref()
                .map(|s| s.diagnostics.session_metadata())
        })
        .unwrap_or_default();
    if let Some(end) = &end {
        if let Err(e) = log.add_recorded_end(end, &prefix) {
            tracing::error!(error = %e, "diagnostic log write failed");
        }
        if let Err(e) = session_ring.add_recorded_end(log.store_mut(), end) {
            tracing::error!(error = %e, "session ring recorded end failed");
        }
    }
    SESSION.with(|s| {
        if let Some(s) = s.borrow_mut().as_mut()
            && self::on()
        {
            s.log = Some(log);
            s.session_ring = session_ring;
            s.stored = stored;
            if !first {
                append_pending(s);
            }
        }
    });
    if stored && let Some(ring) = crate::io_ring() {
        let _ = ring.sync_diagnostics().await;
    }
}

/// The `engine.end` a page kept as it closed (main.js), if `value` is one.
fn recorded_end(value: &serde_json::Value) -> Option<RecordedEnd> {
    let text = |key: &str| value.get(key)?.as_str().map(str::to_owned);
    Some(RecordedEnd {
        pid: u32::try_from(value.get("pid")?.as_u64()?).ok()?,
        cat: text("cat")?,
        ts: value.get("ts")?.as_f64()?,
        tid: 1,
        reason: text("reason")?,
        message: text("message").unwrap_or_default(),
    })
}

/// The session's recorder, as the global `tracing` subscriber.
fn begin(page: &serde_json::Value) {
    let version = page
        .get("version")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown");
    // Sessions show as processes: one number each (its start, in seconds).
    let pid = (js_sys::Date::now() / 1000.0) as u32;
    let d = Diagnostics::new(clock, version, pid, &format!("Volya Engine {version}"));
    for (tid, name) in [(1, "page"), (2, "audio worklet")] {
        d.metadata("thread_name", tid, &[("name", Value::Text(name.into()))]);
    }
    use tracing_subscriber::layer::SubscriberExt;
    let _ = tracing::subscriber::set_global_default(tracing_subscriber::registry().with(d.layer()));
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // Recorded and stored at once: the engine stops here.
        let payload = info.payload();
        let message = payload
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| info.to_string());
        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_default();
        end(1, "panic", &message, &[("location", Value::Text(location))]);
        previous(info);
    }));
    SESSION.with(|s| {
        *s.borrow_mut() = Some(Session {
            diagnostics: d,
            log: None,
            session_ring: SessionRing::default(),
            pending_log_deltas: Vec::new(),
            stored: false,
            page: page.clone(),
            period_start: crate::now(),
        })
    });
}

/// The log, from OPFS where its files can be opened, else in memory; and
/// whether it is in OPFS. `closed`: the copy of the app before this one
/// was closed, so the files it held are waited for.
async fn open_log(closed: bool) -> (Log<Store>, SessionRing, bool) {
    let problem = match crate::io_ring() {
        Some(ring) => {
            let opened = match ring.take_initial_diagnostics() {
                Some(pair) => Ok(Some(pair)),
                None => ring.open_diagnostics(true, closed).await,
            };
            match opened {
                Ok(Some((store, waited_ms))) => {
                    if waited_ms > 0 {
                        tracing::info!(waited_ms, "diagnostic log's files waited for");
                    }
                    match Log::open(Store::WriteBehind(store)).and_then(|mut log| {
                        let ring = SessionRing::open(log.store_mut())?;
                        Ok((log, ring))
                    }) {
                        Ok((log, sring)) => return (log, sring, true),
                        Err(e) => e.to_string(),
                    }
                }
                Ok(None) => "diagnostic store not opened".to_owned(),
                Err(e) => format!("{e:?}"),
            }
        }
        None => "shared memory unavailable".to_owned(),
    };
    tracing::warn!(error = %problem, "diagnostic log kept in memory");
    match Log::open(Store::Memory(MemoryStore::default())) {
        Ok(log) => (log, SessionRing::default(), false),
        // A memory store never fails.
        Err(_) => unreachable!(),
    }
}

/// Graphics are set up: the session's event, if logging is on.
pub async fn started() {
    STARTED.with(|s| s.set(true));
    if on() {
        session_event().await;
    }
}

fn reset_session_state(s: &mut Session) -> u32 {
    let version = s
        .page
        .get("version")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown");
    let old_pid = s.diagnostics.pid();
    let pid = ((js_sys::Date::now() / 1000.0) as u32).max(old_pid.saturating_add(1));
    s.diagnostics
        .reset_session(pid, &format!("Volya Engine {version}"));
    for (tid, name) in [(1, "page"), (2, "audio worklet")] {
        s.diagnostics
            .metadata("thread_name", tid, &[("name", Value::Text(name.into()))]);
    }
    s.period_start = crate::now();
    pid
}

/// Resets the diagnostic log to a fresh gameplay session (new `pid`, cleared
/// segments, fresh `session` instant) when a game launches, so the archive at
/// the end of that gameplay session contains only that game.
pub async fn begin_game_session() {
    if !on() {
        GAME_SESSION_PID.set(None);
        LAST_GAME_SESSION_PID.set(Some(0));
        ENDED_GAME_SESSION.set(None);
        return;
    }
    exclusive(async {
        if !on() {
            LAST_GAME_SESSION_PID.set(Some(0));
            return;
        }
        SESSION.with(|s| {
            let mut guard = s.borrow_mut();
            let Some(s) = guard.as_mut() else {
                return;
            };
            let pid = reset_session_state(s);
            let cat = s.diagnostics.cat();
            s.pending_log_deltas.clear();
            if let Some(log) = s.log.as_mut() {
                let res = log
                    .clear()
                    .and_then(|()| s.session_ring.begin_session(log.store_mut(), pid, &cat));
                if let Err(e) = res {
                    let mut mem = Log::open(Store::Memory(MemoryStore::default())).unwrap();
                    let _ = s.session_ring.begin_session(mem.store_mut(), pid, &cat);
                    s.log = Some(mem);
                    s.stored = false;
                    tracing::error!(error = %e, "diagnostic log reset failed");
                }
            }
            GAME_SESSION_PID.set(Some(pid));
            LAST_GAME_SESSION_PID.set(Some(pid));
            ENDED_GAME_SESSION.set(None);
        });
        if STARTED.with(Cell::get) {
            session_event().await;
            SESSION.with(|s| {
                if let Some(s) = s.borrow_mut().as_mut() {
                    append_pending(s);
                }
            });
        }
    })
    .await;
}

/// Clears the raw game and performance logs on disk once gameplay session `pid`
/// has been sealed into `pending-logs/` (#1300), skipping cleanup (`Ok(false)`)
/// if a newer gameplay session has already started in the meantime.
pub async fn clear_session(pid: u32) -> Result<bool, JsValue> {
    exclusive(async move {
        if LAST_GAME_SESSION_PID
            .get()
            .is_some_and(|latest| latest != pid)
        {
            return Ok(false);
        }
        LAST_GAME_SESSION_PID.set(None);
        if GAME_SESSION_PID.get() == Some(pid) {
            GAME_SESSION_PID.set(None);
        }
        if ENDED_GAME_SESSION.get() == Some(pid) {
            ENDED_GAME_SESSION.set(None);
        }
        let mut reset_idle = false;
        let mut had_open_log = false;
        let mut should_sync = false;
        SESSION.with(|s| {
            let mut guard = s.borrow_mut();
            let Some(s) = guard.as_mut() else {
                return;
            };
            if s.diagnostics.pid() == pid {
                reset_session_state(s);
                reset_idle = true;
            } else {
                s.period_start = crate::now();
            }
            s.pending_log_deltas.clear();
            if let Some(log) = s.log.as_mut() {
                had_open_log = true;
                let res = log.clear().and_then(|()| {
                    if s.session_ring.pid() == Some(pid) {
                        s.session_ring.clear(log.store_mut())
                    } else {
                        Ok(())
                    }
                });
                if let Err(e) = res {
                    s.log = Log::open(Store::Memory(MemoryStore::default())).ok();
                    s.session_ring = SessionRing::default();
                    s.stored = false;
                    tracing::error!(error = %e, "diagnostic log clear failed");
                } else {
                    should_sync = s.stored;
                }
            }
        });
        if reset_idle && self::on() && STARTED.with(Cell::get) {
            session_event().await;
        }
        if should_sync && let Some(ring) = crate::io_ring() {
            let _ = ring.sync_diagnostics().await;
        } else if !had_open_log && let Some(ring) = crate::io_ring() {
            let _ = ring.close_diagnostics(true).await;
        }
        crate::game::clear_log_file().await?;
        Ok(true)
    })
    .await
}

/// Current `{pid, cat}` JSON string while logging is on (`main.js`).
#[wasm_bindgen]
pub fn diagnostics_current_session() -> Option<String> {
    if !on() {
        return None;
    }
    SESSION.with(|s| {
        let s = s.borrow();
        let d = &s.as_ref()?.diagnostics;
        Some(serde_json::json!({ "pid": d.pid(), "cat": d.cat() }).to_string())
    })
}

/// Active gameplay session `pid` (`Some` from `launch` until its terminal end).
#[wasm_bindgen]
pub fn diagnostics_active_game_session() -> Option<u32> {
    GAME_SESSION_PID.get()
}

/// Takes the `pid` of a gameplay session that just ended, once (`main.js`).
#[wasm_bindgen]
pub fn diagnostics_take_ended_game_session() -> Option<u32> {
    ENDED_GAME_SESSION.take()
}

/// The `debug_session_event` op (tests): the session's event again, as a
/// new session would make it now, if logging is on.
#[cfg(feature = "test-ops")]
pub async fn repeat_session_event() {
    if on() {
        session_event().await;
    }
}

/// The session's event: what the page told, the engine's graphics (WebGL
/// 2's renderer string and the texture path), and the imported game (`game::identity`).
async fn session_event() {
    let game = crate::game::identity().await;
    let gpu = serde_json::to_value(crate::gpu::status()).unwrap_or_default();
    let page = SESSION.with(|s| s.borrow().as_ref().map(|s| s.page.clone()));
    let mut args = args_of(&page.unwrap_or_default());
    for key in ["state", "renderer", "textures", "message"] {
        if let Some(v) = gpu.get(key).and_then(|v| v.as_str()) {
            args.push((format!("gpu_{key}"), Value::Text(v.into())));
        }
    }
    args.extend(args_of(&game.into()));
    instant("session", 1, &args);
}

/// A JSON object's members as event arguments (other values as text).
fn args_of(value: &serde_json::Value) -> Vec<(String, Value)> {
    let Some(map) = value.as_object() else {
        return Vec::new();
    };
    map.iter()
        .map(|(k, v)| {
            let v = match v {
                serde_json::Value::String(s) => Value::Text(s.clone()),
                serde_json::Value::Number(n) => Value::Number(n.as_f64().unwrap_or(0.0)),
                serde_json::Value::Bool(b) => Value::Bool(*b),
                other => Value::Text(other.to_string()),
            };
            (k.clone(), v)
        })
        .collect()
}

/// Records how the engine or a game ended (an `engine.end` event on
/// thread `tid`, 1: the page and engine, 2: the audio worklet) and
/// stores the period at once, while logging is on. Safe in a panic hook
/// (skipped where the session is in use: the panic came from inside it).
pub fn end(tid: u32, reason: &str, message: &str, more: &[(&str, Value)]) {
    let terminal = !matches!(reason, "page_hidden" | "page_closed");
    if !on() {
        if terminal {
            GAME_SESSION_PID.set(None);
        }
        return;
    }
    let _ = SESSION.try_with(|s| {
        if let Ok(mut s) = s.try_borrow_mut()
            && let Some(s) = s.as_mut()
        {
            s.diagnostics.end(tid, reason, message, more);
            store(s);
        }
    });
    if terminal {
        note_game_session_ended();
    }
}

/// Stores the period at once if an `engine.end` was recorded since the
/// last store (by the engine, through `tracing`).
pub fn store_if_ended() {
    if !on() {
        GAME_SESSION_PID.set(None);
        return;
    }
    let mut ended = false;
    let _ = SESSION.try_with(|s| {
        if let Ok(mut s) = s.try_borrow_mut()
            && let Some(s) = s.as_mut()
            && s.diagnostics.take_ended()
        {
            store(s);
            ended = true;
        }
    });
    if ended {
        note_game_session_ended();
    }
}

/// The JS bridge: how the engine or a game ended (`engine.end`, on thread
/// `tid`), stored at once: an uncaught error or rejection in the page or the
/// audio worklet, the page hidden or closed.
#[wasm_bindgen]
pub fn diagnostics_end(reason: &str, message: &str, tid: u32) {
    end(tid, reason, message, &[]);
}

/// Runs `f` on the recorder while logging is on.
fn with<T>(f: impl FnOnce(&Diagnostics) -> T) -> Option<T> {
    if !on() {
        return None;
    }
    SESSION.with(|s| s.borrow().as_ref().map(|s| f(&s.diagnostics)))
}

/// An instant event `name` on thread `tid` with `args`, while logging is on.
pub fn instant(name: &str, tid: u32, args: &[(String, Value)]) {
    let args: Vec<(&str, Value)> = args.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
    with(|d| d.instant(name, tid, &args));
}

/// A step of a level's GPU work about to run (#443): an instant event
/// `name` on the engine's thread with `args` and the bytes handed to the
/// GPU so far by kind, stored at once, so the last record before the page
/// dies names the step (the byte totals left out without `renderer`).
/// While logging is on.
pub fn gpu_step(
    name: &str,
    renderer: Option<&volya_engine::render::Renderer>,
    args: &[(&str, Value)],
) {
    if !on() {
        return;
    }
    let mib = |b: u64| Value::Number(b as f64 / f64::from(1 << 20));
    let mut all: Vec<(&str, Value)> = args.to_vec();
    if let Some(r) = renderer {
        all.push(("texture_MiB", mib(r.texture_bytes_written())));
        all.push(("geometry_MiB", mib(r.geometry_bytes_written())));
        all.push(("particle_buffer_MiB", mib(r.particle_buffer_size())));
        let live = r.gpu_live();
        all.push(("live_texture_MiB", mib(live.texture_bytes)));
        all.push(("live_buffer_MiB", mib(live.buffer_bytes)));
    }
    all.push(("heap_MiB", mib(crate::heap_bytes() as u64)));
    let _ = SESSION.try_with(|s| {
        if let Ok(mut s) = s.try_borrow_mut()
            && let Some(s) = s.as_mut()
        {
            s.diagnostics.instant(name, 1, &all);
            append_pending(s);
        }
    });
}

/// Appends `pending` trace events and any queued `xray_player.log` deltas to
/// both the 1 MiB raw [`Log`] and (when a gameplay session is active) the
/// compressed [`SessionRing`], falling back to memory if OPFS fails.
fn flush_into_stores(s: &mut Session, pending: &str) {
    if let Some(d) = crate::engine::drain_log_delta() {
        s.pending_log_deltas.push(d);
    }
    let Some(log) = s.log.as_mut() else {
        return;
    };
    let merged_delta = merge_log_deltas(&mut s.pending_log_deltas);
    let prefix = s.diagnostics.session_metadata();
    let res = log.append(pending, &prefix).and_then(|()| {
        s.session_ring
            .append(log.store_mut(), pending, merged_delta.as_ref())
    });
    if let Err(e) = res {
        let mut mem = Log::open(Store::Memory(MemoryStore::default())).unwrap();
        if let Some(pid) = s.session_ring.pid() {
            let cat = s.diagnostics.cat();
            let _ = s.session_ring.begin_session(mem.store_mut(), pid, &cat);
            let _ = s
                .session_ring
                .append(mem.store_mut(), pending, merged_delta.as_ref());
        } else {
            s.session_ring = SessionRing::default();
        }
        let _ = mem.append(pending, &prefix);
        s.log = Some(mem);
        s.stored = false;
        tracing::error!(error = %e, "diagnostic log write failed");
    }
}

/// Appends the events recorded so far to the log (one write), leaving the
/// period running: unlike [`store`], no summary, so a step's record costs
/// only its own event.
fn append_pending(s: &mut Session) {
    if s.log.is_none() {
        return;
    }
    let pending = s.diagnostics.take_pending();
    flush_into_stores(s, &pending);
}

/// The JS bridge: an instant event `name` on thread `tid` (1: the page, 2:
/// the audio worklet) with `args`, a JSON object.
#[wasm_bindgen]
pub fn diagnostics_event(name: &str, tid: u32, args: &str) {
    if on() {
        let args = serde_json::from_str(args).unwrap_or_default();
        instant(name, tid, &args_of(&args));
    }
}

/// The JS bridge: `count` values of the metric `name` aggregated by the
/// page (their minimum, sum and maximum).
#[wasm_bindgen]
pub fn diagnostics_metrics(name: &str, count: f64, min: f64, sum: f64, max: f64) {
    with(|d| d.metrics(name, count as u64, min, sum, max));
}

/// The JS bridge: adds `n` to the count `name`.
#[wasm_bindgen]
pub fn diagnostics_count(name: &str, n: f64) {
    with(|d| d.count(name, n.max(0.0) as u64));
}

/// The audio worker's numbers since its last report (#354), in frames at
/// `rate`: the frames the AudioWorklet played as silence for want of mixed
/// ones; the ring of mixed frames' fill each time the audio worker woke
/// (least, sum, greatest, count); its mixing time per block, ms (the same);
/// and how long command batches waited for their files, ms (#1335).
pub struct AudioRing {
    pub underrun: f64,
    pub fill: [f64; 4],
    pub mix: [f64; 4],
    /// Services woken by the audio worker's own timeout with the ring
    /// under half its target (#452), and the time between services (ms).
    pub missed: f64,
    pub gap: [f64; 4],
    pub pending: [f64; 4],
    pub rate: f64,
}

/// Records [`AudioRing`] while the log is on.
pub fn audio_ring(a: &AudioRing) {
    with(|d| {
        let ms = 1000.0 / a.rate.max(1.0);
        let n = |v: f64| v.max(0.0) as u64;
        d.count("audio.underrun_frames", n(a.underrun));
        if a.fill[3] > 0.0 {
            let [min, sum, max, count] = a.fill;
            d.metrics("audio.fill_ms", n(count), min * ms, sum * ms, max * ms);
        }
        if a.mix[3] > 0.0 {
            let [min, sum, max, count] = a.mix;
            d.metrics("audio.mix_ms", n(count), min, sum, max);
        }
        d.count("audio.missed_wakes", n(a.missed));
        if a.gap[3] > 0.0 {
            let [min, sum, max, count] = a.gap;
            d.metrics("audio.service_gap_ms", n(count), min, sum, max);
        }
        if a.pending[3] > 0.0 {
            let [min, sum, max, count] = a.pending;
            d.metrics("audio.pending_cmd_ms", n(count), min, sum, max);
        }
    });
}

/// Ends the period and appends its events to the log (one write).
fn store(s: &mut Session) {
    s.diagnostics.take_ended();
    let heap = crate::heap_bytes() / f64::from(1 << 20);
    s.diagnostics.counter("wasm heap", 1, &[("MiB", heap)]);
    s.diagnostics.summarize();
    s.period_start = crate::now();
    if s.log.is_none() {
        // The store isn't open yet: the events wait.
        return;
    }
    let start = crate::now();
    let pending = s.diagnostics.take_pending();
    flush_into_stores(s, &pending);
    diagnostics::metric("diagnostics.write_ms", crate::now() - start);
}

/// After each frame: ends the period when it is over (1 s while the game
/// runs, 10 s otherwise), or now with `force` (the page hiding).
pub fn tick(force: bool) {
    if !on() {
        return;
    }
    let period = if crate::engine::active() {
        PERIOD_MS
    } else {
        IDLE_PERIOD_MS
    };
    SESSION.with(|s| {
        if let Some(s) = s.borrow_mut().as_mut()
            && (force || crate::now() - s.period_start >= period)
        {
            store(s);
        }
    });
    // The engine recorded how it or the game ended: stored now, not at the
    // period's end.
    store_if_ended();
}

/// The trace's `otherData`.
fn other_data(stored: bool) -> String {
    serde_json::json!({
        "downloaded": js_sys::Date::new_0().to_iso_string().as_string(),
        "cap_bytes": diagnostics::CAP_BYTES,
        "stored": stored,
        "on": on(),
    })
    .to_string()
}

fn io_error(e: std::io::Error) -> JsValue {
    JsValue::from_str(&e.to_string())
}

/// The `diagnostic_log` op: the whole log as a trace (Trace Event Format,
/// JSON Object Format), `{text, bytes}`, after storing the period so far
/// (unless `stored_only`, for tests: what is in storage now); while logging
/// is off, a log left from before (not deleted, or kept by earlier versions).
pub async fn trace(stored_only: bool) -> Result<serde_json::Value, JsValue> {
    exclusive(async move {
        trace_now(None, stored_only)
            .await?
            .ok_or_else(|| JsValue::from_str("no diagnostic log here"))
    })
    .await
}

/// As [`trace`], optionally restricted to session `pid` (returning `Ok(None)`
/// when `pid` is `Some` and no events match it).
pub async fn trace_for_pid(
    pid: Option<u32>,
    stored_only: bool,
) -> Result<Option<serde_json::Value>, JsValue> {
    exclusive(trace_now(pid, stored_only)).await
}

async fn trace_now(
    pid: Option<u32>,
    stored_only: bool,
) -> Result<Option<serde_json::Value>, JsValue> {
    let mut should_sync = false;
    let open = SESSION.with(|s| {
        let mut s = s.borrow_mut();
        let s = s.as_mut()?;
        s.log.as_ref()?;
        let pending = if stored_only || pid.is_some_and(|p| p != s.diagnostics.pid()) {
            should_sync = s.stored;
            String::new()
        } else {
            store(s);
            should_sync = s.stored;
            s.diagnostics.take_pending()
        };
        let stored = s.stored;
        let log = s.log.as_mut()?;
        Some(
            log.trace_filtered(pid, &pending, &other_data(stored))
                .map(|opt| opt.map(|t| (t, log.bytes()))),
        )
    });
    if should_sync && let Some(ring) = crate::io_ring() {
        let _ = ring.sync_diagnostics().await;
    }
    let pair = match open {
        Some(result) => result.map_err(io_error)?,
        None => {
            let ring =
                crate::io_ring().ok_or_else(|| JsValue::from_str("no diagnostic log here"))?;
            let (store, _) = ring
                .open_diagnostics(false, false)
                .await
                .ok()
                .flatten()
                .ok_or_else(|| JsValue::from_str("no diagnostic log here"))?;
            let read = Log::open(Store::WriteBehind(store)).and_then(|mut log| {
                log.trace_filtered(pid, "", &other_data(true))
                    .map(|opt| opt.map(|t| (t, log.bytes())))
            });
            let _ = ring.close_diagnostics(false).await;
            read.map_err(io_error)?
        }
    };
    Ok(pair.map(|(text, bytes)| serde_json::json!({ "text": text, "bytes": bytes })))
}

/// Builds the compressed `<= 62 KiB` gameplay session bundle from
/// [`SessionRing`] when `pid` (or the latest gameplay session when `pid` is
/// `None`) is held there, returning `Ok(None)` otherwise so callers can fall
/// back to `encode_capped_bundle`.
pub async fn bundle_for_session(
    pid: Option<u32>,
    stored_only: bool,
    fallback_game_log: Option<&[u8]>,
) -> Result<Option<Vec<u8>>, JsValue> {
    exclusive(async move {
        let mut should_sync = false;
        let open = SESSION.with(|s| {
            let mut s = s.borrow_mut();
            let s = s.as_mut()?;
            s.log.as_ref()?;
            let ring_pid = s.session_ring.pid()?;
            if pid.is_some_and(|p| p != ring_pid) {
                return Some(Ok(None));
            }
            let (extra_trace, extra_delta) = if stored_only || ring_pid != s.diagnostics.pid() {
                should_sync = s.stored;
                (String::new(), None)
            } else {
                store(s);
                should_sync = s.stored;
                let extra_t = s.diagnostics.take_pending();
                if let Some(d) = crate::engine::drain_log_delta() {
                    s.pending_log_deltas.push(d);
                }
                let extra_d = merge_log_deltas(&mut s.pending_log_deltas);
                (extra_t, extra_d)
            };
            let other = other_data(s.stored);
            Some(s.session_ring.build_bundle(
                Some(ring_pid),
                &extra_trace,
                extra_delta.as_ref(),
                fallback_game_log,
                &other,
            ))
        });
        if should_sync && let Some(ring) = crate::io_ring() {
            let _ = ring.sync_diagnostics().await;
        }
        match open {
            Some(res) => res.map_err(|e| JsValue::from_str(&e)),
            None => {
                let Some(ring) = crate::io_ring() else {
                    return Ok(None);
                };
                let Ok(Some((store, _))) = ring.open_diagnostics(false, false).await else {
                    return Ok(None);
                };
                let mut wrapped = Store::WriteBehind(store);
                let built = SessionRing::open(&mut wrapped)
                    .map_err(|e| e.to_string())
                    .and_then(|sring| {
                        sring.build_bundle(pid, "", None, fallback_game_log, &other_data(true))
                    });
                let _ = ring.close_diagnostics(false).await;
                built.map_err(|e| JsValue::from_str(&e))
            }
        }
    })
    .await
}

/// The `diagnostic_log_status` op: `{on, entries, bytes, session}`:
/// whether logging is on, whether there is a log to download (stored, or
/// waiting to be), the stored log's size and, once logging was on in this
/// run, the session's `{pid, cat}` (for the page's record of how it ended,
/// main.js).
pub async fn status() -> serde_json::Value {
    exclusive(status_now()).await
}

async fn status_now() -> serde_json::Value {
    let open = SESSION.with(|s| Some(s.borrow().as_ref()?.log.as_ref()?.bytes()));
    let bytes = match open {
        Some(bytes) => bytes,
        None => match crate::io_ring() {
            Some(ring) => match ring.open_diagnostics(false, false).await {
                Ok(Some((store, _))) => {
                    let b = Log::open(Store::WriteBehind(store)).map_or(0, |l| l.bytes());
                    let _ = ring.close_diagnostics(false).await;
                    b
                }
                _ => 0,
            },
            None => 0,
        },
    };
    let waiting = on() && SESSION.with(|s| s.borrow().is_some());
    let session = SESSION.with(|s| {
        let s = s.borrow();
        let d = &s.as_ref()?.diagnostics;
        Some(serde_json::json!({ "pid": d.pid(), "cat": d.cat() }))
    });
    serde_json::json!({
        "on": on(),
        "entries": bytes > 0 || waiting,
        "bytes": bytes,
        "session": session,
    })
}

/// The `debug_diagnostics_bench` op (tests): the recording a frame makes
/// (a root span with four inside, a metric, a count), `frames` times; the
/// time per frame, microseconds, and whether logging was on.
#[cfg(feature = "test-ops")]
pub fn bench(frames: u32) -> serde_json::Value {
    let begin = crate::now();
    for i in 0..frames {
        let _frame = tracing::info_span!("bench.frame").entered();
        tracing::info_span!("bench.engine").in_scope(|| ());
        tracing::info_span!("bench.sound").in_scope(|| ());
        tracing::info_span!("bench.render").in_scope(|| ());
        tracing::info_span!("bench.textures").in_scope(|| ());
        diagnostics::metric("bench.interval_ms", 16.7);
        diagnostics::count("bench.late", u64::from(i % 100 == 0));
    }
    let total = crate::now() - begin;
    serde_json::json!({
        "frames": frames,
        "us_per_frame": total * 1000.0 / f64::from(frames.max(1)),
        "on": on(),
    })
}

/// The `debug_diagnostics_fill` op (tests): `events` numbered instant
/// events (`fill 0000000` …, about 200 bytes each) stored as they come,
/// 2,000 a period; the log's size after.
#[cfg(feature = "test-ops")]
pub fn fill(events: u32) -> Result<serde_json::Value, JsValue> {
    SESSION.with(|s| {
        let mut s = s.borrow_mut();
        let s = s
            .as_mut()
            .filter(|_| on())
            .ok_or_else(|| JsValue::from_str("the diagnostic log is off"))?;
        let pad = Value::Text("x".repeat(60));
        for i in 0..events {
            s.diagnostics
                .instant(&format!("fill {i:07}"), 1, &[("pad", pad.clone())]);
            if i % 2000 == 1999 {
                store(s);
            }
        }
        store(s);
        Ok(serde_json::json!({ "bytes": s.log.as_ref().map(|l| l.bytes()) }))
    })
}

/// The `debug_session_fill` op (tests): drives `periods` gameplay periods
/// (`events_per_period` high-entropy trace instants + matching `console::Log`
/// lines per period, with an optional `clear_log` before `clear_at_period`)
/// through [`SessionRing`] so browser tests can verify multi-MiB chunk sealing,
/// immutable `chunks[0]`, atomic middle-chunk eviction, and `<= 62 KiB`
/// keepalive bounds without game data.
#[cfg(feature = "test-ops")]
pub fn session_fill(
    periods: u32,
    events_per_period: u32,
    clear_at_period: Option<u32>,
) -> Result<serde_json::Value, JsValue> {
    use volya_engine::core::console::Log as ConsoleLog;

    SESSION.with(|s| {
        let mut s = s.borrow_mut();
        let s = s
            .as_mut()
            .filter(|_| on())
            .ok_or_else(|| JsValue::from_str("the diagnostic log is off"))?;

        let mut clog = ConsoleLog::default();
        clog.set_up_file();
        clog.write("* Detected CPU: WebAssembly\nInitializing File System...");
        let mut raw_trace_approx = 0usize;
        let mut raw_log_bytes = 0usize;

        let mut rng = 0x9e37_79b9_7f4a_7c15_u64;
        let mut next_tok = || {
            rng = rng
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            let a = rng;
            rng = rng
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            format!("{a:016x}{rng:016x}")
        };

        for p in 0..periods {
            if clear_at_period == Some(p) {
                clog.clear();
                clog.write("* Log file has been cleaned successfully!");
            }
            for step in 0..events_per_period {
                let tok = next_tok();
                s.diagnostics.instant(
                    &format!("sfill_{step:02}"),
                    1,
                    &[
                        ("period", Value::Number(f64::from(p))),
                        ("tok", Value::Text(tok.clone())),
                    ],
                );
                raw_trace_approx += 130;
                clog.write(&format!("* period={p:04} step={step:02} tok={tok}"));
            }
            if let Some(delta) = clog.take_session_delta() {
                raw_log_bytes += delta.appended.len();
                s.pending_log_deltas.push(delta);
            }
            store(s);
        }

        Ok(serde_json::json!({
            "periods": periods,
            "raw_trace_approx": raw_trace_approx,
            "raw_log_bytes": raw_log_bytes,
            "pid": s.session_ring.pid(),
        }))
    })
}
