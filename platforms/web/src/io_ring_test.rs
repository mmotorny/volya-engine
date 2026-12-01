// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Browser self-test and `l01_escape` I/O benchmark for [`crate::io_ring`],
//! run directly on `Window` against `static/io-worker.js` (#1261).

use std::io::{Read, Seek, SeekFrom};

use serde_json::json;
use volya_engine::core::diagnostics::{Log, SEGMENT_BYTES, SegmentStore};
use volya_engine::core::vfs::{self, Vfs, conformance};
use wasm_bindgen::{JsCast, JsValue};

use crate::io_ring::{IoRing, MountOptions, READ_AHEAD_BYTES};
use crate::opfs;

fn ensure_window() -> Result<(), JsValue> {
    if !js_sys::global().is_instance_of::<web_sys::Window>() {
        return Err(JsValue::from_str(
            "expected to run on Window (the page thread), not inside a worker",
        ));
    }
    Ok(())
}

fn js_err(context: &str, err: JsValue) -> String {
    let detail = err.as_string().unwrap_or_else(|| format!("{err:?}"));
    format!("{context}: {detail}")
}

async fn run_selftest(ring: &IoRing) -> Result<serde_json::Value, String> {
    // Unwritten pre-opened writable slots report `None` synchronously.
    if ring
        .read_writable("user.ltx")
        .map_err(|e| format!("initial read_writable user.ltx: {e}"))?
        .is_some()
    {
        return Err("fresh user.ltx slot should report None".into());
    }

    for (path, contents) in conformance::FILES {
        ring.write_namespace_file(&format!("game/{path}"), contents)
            .await
            .map_err(|e| js_err(&format!("write {path}"), e))?;
    }
    ring.write_namespace_file(
        &format!("game/{}", conformance::BIG_PATH),
        &conformance::big_contents(),
    )
    .await
    .map_err(|e| js_err("write big.bin", e))?;

    ring.mount_vfs("game", false)
        .await
        .map_err(|e| js_err("mount_vfs", e))?;
    ring.reset_stats();

    // Metadata and seek must not wake the worker.
    if !ring.exists("a.txt") || ring.exists("missing.txt") {
        return Err("exists mismatch".into());
    }
    if ring.file_len("a.txt") != Some(5) {
        return Err("file_len mismatch".into());
    }
    if ring.read_dir("").map_err(|e| e.to_string())?.len() != 3 {
        return Err("read_dir root count mismatch".into());
    }
    let mut f = ring
        .open(conformance::BIG_PATH)
        .map_err(|e| e.to_string())?;
    if f.size() != 256 * 64 {
        return Err("size mismatch".into());
    }
    if f.seek(SeekFrom::Start(512)).map_err(|e| e.to_string())? != 512 {
        return Err("seek mismatch".into());
    }
    drop(f);
    if ring.stats().wakes != 0 {
        return Err(format!("metadata woke worker {} times", ring.stats().wakes));
    }

    conformance::check(ring)?;

    // Add a > 256 KiB file to check read-ahead hits and multi-window reads.
    ring.unmount_files()
        .await
        .map_err(|e| js_err("unmount_files", e))?;
    let large: Vec<u8> = (0..300_000).map(|i| (i % 251) as u8).collect();
    ring.write_namespace_file("large/stream.bin", &large)
        .await
        .map_err(|e| js_err("write stream.bin", e))?;
    ring.mount_vfs("large", false)
        .await
        .map_err(|e| js_err("mount large", e))?;
    ring.reset_stats();

    let mut stream = ring.open("stream.bin").map_err(|e| e.to_string())?;
    let mut chunk = [0u8; 64];
    for i in 0..100 {
        stream
            .read_exact(&mut chunk)
            .map_err(|e| format!("sequential read {i}: {e}"))?;
        if chunk[..] != large[i * 64..(i + 1) * 64] {
            return Err(format!("sequential read {i}: wrong bytes"));
        }
    }
    let seq_stats = ring.stats();
    if (seq_stats.reads, seq_stats.hits, seq_stats.wakes) != (100, 99, 1) {
        return Err(format!("unexpected read-ahead stats: {seq_stats:?}"));
    }
    stream
        .seek(SeekFrom::Start((READ_AHEAD_BYTES - 16) as u64))
        .map_err(|e| e.to_string())?;
    stream
        .read_exact(&mut chunk)
        .map_err(|e| format!("boundary read: {e}"))?;
    if chunk[..] != large[READ_AHEAD_BYTES - 16..READ_AHEAD_BYTES + 48] {
        return Err("boundary read: wrong bytes".into());
    }
    drop(stream);

    let whole = vfs::read(ring, "stream.bin").map_err(|e| format!("whole read: {e}"))?;
    if whole != large {
        return Err("whole multi-window read: wrong bytes".into());
    }
    ring.unmount_files()
        .await
        .map_err(|e| js_err("unmount_files large", e))?;

    // Synchronous pre-opened writable slots: user.ltx multi-window write +
    // truncate shorter, and logs/xray_player.log append.
    ring.write_writable("user.ltx", &large)
        .map_err(|e| format!("write_writable user.ltx: {e}"))?;
    if ring
        .read_writable("user.ltx")
        .map_err(|e| e.to_string())?
        .as_ref()
        != Some(&large)
    {
        return Err("user.ltx large round-trip mismatch".into());
    }
    ring.write_writable("user.ltx", b"rs_stats on\n")
        .map_err(|e| format!("truncate user.ltx: {e}"))?;
    if ring
        .read_writable("user.ltx")
        .map_err(|e| e.to_string())?
        .as_deref()
        != Some(&b"rs_stats on\n"[..])
    {
        return Err("user.ltx truncated round-trip mismatch".into());
    }

    ring.append_writable("logs/xray_player.log", b"* phase 1\n")
        .map_err(|e| e.to_string())?;
    ring.append_writable("logs/xray_player.log", b"* phase 2\n")
        .map_err(|e| e.to_string())?;
    if !ring.has_dirty() {
        return Err("expected dirty flag after write_writable/append_writable".into());
    }
    ring.flush_dirty()
        .await
        .map_err(|e| js_err("flush_dirty", e))?;
    if ring.has_dirty() {
        return Err("expected dirty flag cleared after flush_dirty".into());
    }
    if ring
        .read_writable("logs/xray_player.log")
        .map_err(|e| e.to_string())?
        .as_deref()
        != Some(&b"* phase 1\n* phase 2\n"[..])
    {
        return Err("xray_player.log append mismatch".into());
    }

    // Saved-game .sav byte snapshots held in io-worker.js without SyncAccessHandle locks.
    let mut sav = vec![0xFF, 0xFF, 0xFF, 0xFF, 5, 0, 0, 0];
    sav.extend((0..70_000).map(|i| (i % 199) as u8));
    ring.write_namespace_file("savedgames/quicksave.sav", &sav)
        .await
        .map_err(|e| js_err("write quicksave.sav", e))?;
    ring.write_namespace_file("savedgames/quicksave.dds", b"dds")
        .await
        .map_err(|e| js_err("write quicksave.dds", e))?;
    if ring
        .read_namespace_file("savedgames/quicksave.dds")
        .await
        .map_err(|e| js_err("read quicksave.dds", e))?
        .as_deref()
        != Some(&b"dds"[..])
    {
        return Err("quicksave.dds namespace read mismatch".into());
    }
    let saves = ring
        .saved_games()
        .await
        .map_err(|e| js_err("saved_games", e))?;
    if saves.files().len() != 2 {
        return Err(format!(
            "expected 2 saved files, got {}",
            saves.files().len()
        ));
    }
    let listed = saves
        .files()
        .iter()
        .find(|f| f.path == "quicksave.sav")
        .ok_or("missing quicksave.sav")?;
    if listed.head != sav[..8] {
        return Err("saved-game head mismatch".into());
    }
    let read_sav = saves
        .read("quicksave.sav")
        .ok_or("no SaveFiles reader")?
        .map_err(|e| e.to_string())?;
    if read_sav != sav {
        return Err("saved-game snapshot read mismatch".into());
    }
    ring.delete_saved_file("quicksave.sav")
        .await
        .map_err(|e| js_err("delete_saved_file", e))?;
    if saves.read("quicksave.sav").is_some_and(|r| r.is_ok()) {
        return Err("deleted save still readable".into());
    }
    ring.close_saved_games().map_err(|e| e.to_string())?;

    // Write-behind 6-segment diagnostic log (#1289, #1298, #1311):
    // 1) Legacy un-padded segment upgrades cleanly to 256 KiB on open, valid
    //    session-ring segment 5 is preserved, and leftover segments >= 6 are
    //    removed.
    let meta = "{\"ph\":\"M\",\"name\":\"process_name\",\"pid\":1,\"tid\":0,\"args\":{\"name\":\"selftest\"}}\n";
    let legacy_ev = "{\"ph\":\"i\",\"name\":\"legacy\",\"cat\":\"volya\",\"ts\":1,\"pid\":1,\"tid\":1,\"s\":\"t\"}\n";
    let legacy_seg = format!("volya-engine diagnostic log segment 1\n{meta}{legacy_ev}");
    let seg5 = b"session-open\n";
    ring.write_namespace_file("diagnostic-log/0", legacy_seg.as_bytes())
        .await
        .map_err(|e| js_err("write legacy diag segment", e))?;
    ring.write_namespace_file("diagnostic-log/5", seg5)
        .await
        .map_err(|e| js_err("write diag segment 5", e))?;
    ring.write_namespace_file("diagnostic-log/6", b"stale")
        .await
        .map_err(|e| js_err("write stale diag segment 6", e))?;

    let (mut store, _) = ring
        .open_diagnostics(false, false)
        .await
        .map_err(|e| js_err("open_diagnostics legacy", e))?
        .ok_or("legacy diagnostics store not opened")?;
    if ring
        .exists_in_namespace("diagnostic-log/6")
        .await
        .map_err(|e| js_err("exists stale diag segment 6", e))?
    {
        return Err("stale diagnostic-log/6 was not cleaned up on open".into());
    }
    if !ring
        .exists_in_namespace("diagnostic-log/5")
        .await
        .map_err(|e| js_err("exists diag segment 5", e))?
    {
        return Err("valid diagnostic-log/5 was removed on open".into());
    }
    let mut seg5_read = vec![0u8; seg5.len()];
    if store.len(5).map_err(|e| e.to_string())? != seg5.len() as u64
        || store
            .read_at(5, 0, &mut seg5_read)
            .map_err(|e| e.to_string())?
            != seg5.len()
        || seg5_read != seg5
    {
        return Err("diagnostic-log/5 contents not preserved on open".into());
    }
    let mut log = Log::open(store).map_err(|e| e.to_string())?;
    let initial_trace = log.trace("", "{}").map_err(|e| e.to_string())?;
    if !initial_trace.contains("\"legacy\"") {
        return Err(format!("legacy diagnostic segment lost: {initial_trace}"));
    }

    // 2) Appending past 1 MiB wraps segments with zero synchronous ring wakes
    //    and without marking writable `DIRTY`.
    let wakes_before = ring.stats().wakes;
    let pad = "x".repeat(80);
    for batch in 0..10 {
        let mut chunk = String::with_capacity(1500 * 160);
        for j in 0..1500 {
            let id = batch * 1500 + j;
            chunk.push_str(&format!(
                "{{\"ph\":\"i\",\"name\":\"wrap {id:06}\",\"cat\":\"volya\",\"ts\":{},\"pid\":1,\"tid\":1,\"s\":\"t\",\"args\":{{\"pad\":\"{pad}\"}}}}\n",
                id + 10
            ));
        }
        log.append(&chunk, meta).map_err(|e| e.to_string())?;
    }
    let event = "{\"ph\":\"i\",\"name\":\"engine.end\",\"cat\":\"volya\",\"ts\":99999,\"pid\":1,\"tid\":1,\"s\":\"t\",\"args\":{\"reason\":\"page_closed\"}}\n";
    log.append(event, meta).map_err(|e| e.to_string())?;
    if ring.stats().wakes != wakes_before {
        return Err(format!(
            "diagnostic appends woke sync ring ({} -> {})",
            wakes_before,
            ring.stats().wakes
        ));
    }
    if ring.has_dirty() {
        return Err("diagnostic appends must not set writable dirty flag".into());
    }
    ring.sync_diagnostics()
        .await
        .map_err(|e| js_err("sync_diagnostics", e))?;
    let expected_trace = log.trace("", "{}").map_err(|e| e.to_string())?;
    drop(log);

    // 3) Close without deleting, verify pre-allocated 256 KiB size on OPFS disk,
    //    and reopen to verify NUL sentinel hides stale tail bytes after wrap.
    ring.close_diagnostics(false)
        .await
        .map_err(|e| js_err("close_diagnostics keep", e))?;
    let raw_seg0 = ring
        .read_namespace_file("diagnostic-log/0")
        .await
        .map_err(|e| js_err("read raw diag 0", e))?
        .ok_or("diagnostic-log/0 missing on disk")?;
    if raw_seg0.len() as u64 != SEGMENT_BYTES {
        return Err(format!(
            "expected pre-sized {SEGMENT_BYTES}-byte segment, got {}",
            raw_seg0.len()
        ));
    }
    let (reopened, _) = ring
        .open_diagnostics(false, false)
        .await
        .map_err(|e| js_err("reopen_diagnostics", e))?
        .ok_or("persisted diagnostics store not found")?;
    let mut reopened_log = Log::open(reopened).map_err(|e| e.to_string())?;
    let trace = reopened_log.trace("", "{}").map_err(|e| e.to_string())?;
    if !trace.contains("page_closed") || trace != expected_trace {
        return Err("reopened diagnostic trace mismatch after wrap".into());
    }
    drop(reopened_log);
    if !ring
        .close_diagnostics(true)
        .await
        .map_err(|e| js_err("close_diagnostics", e))?
    {
        return Err("diagnostic log directory not deleted".into());
    }

    ring.write_namespace_file("pending-logs/001.vlog", b"\x0a\x02\x04\x00")
        .await
        .map_err(|e| js_err("write pending log", e))?;
    ring.clear_user_data()
        .await
        .map_err(|e| js_err("clear_user_data", e))?;
    if ring
        .exists_in_namespace("pending-logs")
        .await
        .map_err(|e| js_err("exists pending-logs", e))?
    {
        return Err("clear_user_data left pending-logs".into());
    }
    if ring
        .read_writable("user.ltx")
        .map_err(|e| e.to_string())?
        .is_some()
    {
        return Err("clear_user_data left user.ltx".into());
    }
    if ring
        .read_namespace_file("savedgames/quicksave.dds")
        .await
        .map_err(|e| js_err("read cleared save", e))?
        .is_some()
    {
        return Err("clear_user_data left savedgames".into());
    }

    let stats = ring.stats();
    Ok(json!({
        "thread": "main",
        "reads": stats.reads,
        "hits": stats.hits,
        "wakes": stats.wakes,
        "spin_ms": stats.spin_ms,
    }))
}

fn log_ring(namespace: &str) -> MountOptions {
    MountOptions {
        namespace: namespace.to_owned(),
        require_vfs: false,
        writable_files: vec![LOG.to_owned()],
        ..MountOptions::default()
    }
}

const LOG: &str = "logs/xray_player.log";

fn check_log(ring: &IoRing, expected: &[u8], what: &str) -> Result<(), String> {
    let got = ring
        .read_writable(LOG)
        .map_err(|e| format!("{what}: {e}"))?;
    if got.as_deref() != Some(expected) {
        return Err(format!(
            "{what}: log of {:?} bytes, expected {}",
            got.map(|g| g.len()),
            expected.len()
        ));
    }
    Ok(())
}

/// The game log's kept handle (#1351): after its first flush, writes that
/// keep or grow it within the reserved capacity reach OPFS with no
/// asynchronous flush (`DIRTY` stays clear); a shorter log and one past the
/// reservation flush asynchronously; the file then holds exactly the log,
/// no reserved bytes past it, as a fresh mount reads it.
async fn run_kept_log_test(namespace: &str) -> Result<(), String> {
    let ring = IoRing::mount(log_ring(namespace))
        .await
        .map_err(|e| js_err("mount log ring", e))?;
    let outcome = kept_log_checks(&ring).await;
    ring.close_clean().await;
    let expected = outcome?;

    let reader = IoRing::mount(log_ring(namespace))
        .await
        .map_err(|e| js_err("remount log ring", e))?;
    let read = check_log(&reader, &expected, "log on disk after close");
    let deleted = reader.delete_entry("logs", true, true).await;
    reader.close_clean().await;
    read?;
    deleted.map_err(|e| js_err("delete logs", e))
}

async fn kept_log_checks(ring: &IoRing) -> Result<Vec<u8>, String> {
    let mut log = b"* Detected CPU\r\n".to_vec();
    ring.write_writable(LOG, &log).map_err(|e| e.to_string())?;
    if !ring.has_dirty() {
        return Err("first log write should wait for an asynchronous flush".into());
    }
    ring.flush_dirty()
        .await
        .map_err(|e| js_err("first log flush", e))?;

    // The engine writes the whole log each time; only its new tail goes out.
    for i in 0..50 {
        log.extend_from_slice(format!("line {i}\r\n").as_bytes());
        ring.write_writable(LOG, &log).map_err(|e| e.to_string())?;
        if ring.has_dirty() {
            return Err(format!(
                "growing log write {i} needed an asynchronous flush"
            ));
        }
    }
    check_log(ring, &log, "grown log")?;
    let read = ring
        .read_namespace_file(LOG)
        .await
        .map_err(|e| js_err("read kept log", e))?;
    if read.as_deref() != Some(&log[..]) {
        return Err("read_namespace_file of the kept log mismatch".into());
    }

    // A changed byte inside the log goes out too.
    log[2] = b'X';
    ring.write_writable(LOG, &log).map_err(|e| e.to_string())?;
    if ring.has_dirty() {
        return Err("same-length log write needed an asynchronous flush".into());
    }

    // `clear_log`: shorter, flushed asynchronously.
    log = b"* Log file has been cleaned successfully!\r\n".to_vec();
    ring.write_writable(LOG, &log).map_err(|e| e.to_string())?;
    if !ring.has_dirty() {
        return Err("shorter log write should flush asynchronously".into());
    }
    ring.flush_dirty()
        .await
        .map_err(|e| js_err("shorter log flush", e))?;

    // Past the 1 MiB reservation: asynchronous once, then on the hot path.
    log.extend((0..1_200_000).map(|i| b'a' + (i % 26) as u8));
    ring.write_writable(LOG, &log).map_err(|e| e.to_string())?;
    if !ring.has_dirty() {
        return Err("log past its reservation should flush asynchronously".into());
    }
    ring.flush_dirty()
        .await
        .map_err(|e| js_err("grown log flush", e))?;
    log.extend_from_slice(b"\r\n* tail\r\n");
    ring.append_writable(LOG, b"\r\n* tail\r\n")
        .map_err(|e| e.to_string())?;
    if ring.has_dirty() {
        return Err("append within the new reservation needed an asynchronous flush".into());
    }
    check_log(ring, &log, "log after growth")?;
    Ok(log)
}

/// Runs on `Window` against `static/io-worker.js`: checks pure in-memory
/// metadata/seek (zero wakes), `vfs::conformance::check`, read-ahead hits,
/// multi-window (> 256 KiB) writes and reads, `user.ltx` overwrite/truncate,
/// `logs/xray_player.log` append, `.sav` byte snapshots, the 4-segment OPFS
/// diagnostic log (including disk persistence across re-open), and
/// `clear_user_data`, then cleans up its isolated scratch namespace.
pub async fn selftest() -> Result<serde_json::Value, JsValue> {
    ensure_window()?;
    let scratch_name = format!("selftest-ioring-{}", js_sys::Date::now() as u64);
    let scratch_ns = format!("{}/{scratch_name}", opfs::NAMESPACE);

    let ring = IoRing::mount(MountOptions {
        namespace: scratch_ns.clone(),
        vfs_root: None,
        create_vfs_root: false,
        require_vfs: false,
        writable_files: vec!["user.ltx".to_owned(), "logs/xray_player.log".to_owned()],
        list_saves: false,
        open_diagnostics: None,
        worker_url: None,
    })
    .await?;
    ring.set_measure_spin(true);

    let outcome = match run_selftest(&ring).await {
        Ok(result) => {
            ring.close_clean().await;
            run_kept_log_test(&scratch_ns).await.map(|()| result)
        }
        Err(e) => {
            ring.close_clean().await;
            Err(e)
        }
    };

    // Remove the isolated scratch directory under `volya-engine/`.
    if let Some(live) = crate::io_ring() {
        let _ = live.delete_entry(&scratch_name, true, true).await;
    } else if let Ok(cleaner) = IoRing::mount(MountOptions {
        namespace: opfs::NAMESPACE.to_owned(),
        require_vfs: false,
        ..MountOptions::default()
    })
    .await
    {
        let _ = cleaner.delete_entry(&scratch_name, true, true).await;
        cleaner.close_clean().await;
    }

    outcome.map_err(|m| JsValue::from_str(&m))
}

#[cfg(feature = "test-ops")]
pub mod bench {
    use std::cell::RefCell;
    use std::collections::HashSet;
    use std::rc::Rc;
    use std::sync::Arc;

    use serde::Serialize;
    use serde_json::json;
    use volya_engine::app::{self, App, AppState};
    use volya_engine::audio::Silent;
    use volya_engine::core::file_cache;
    use volya_engine::core::input::{Event, Input, Key};
    use volya_engine::core::vfs::Vfs;
    use volya_engine::core::vfs::db::DbVfs;
    use volya_engine::data::GameData;
    use volya_engine::formats::ui::Resolution;
    use volya_engine::script::loader::Trees;
    use volya_engine_formats::dds::Dds;
    use wasm_bindgen::JsValue;

    use super::ensure_window;
    use crate::game::{self, GAME_DIR};
    use crate::io_ring::{IoRing, IoStats, MountOptions};
    use crate::now;

    fn err(e: impl std::fmt::Display) -> JsValue {
        JsValue::from_str(&e.to_string())
    }

    const SIZE: Resolution = Resolution::new(1024, 768);

    thread_local! {
        /// Scoped `(tree, root)` pointers lent to `BenchTrees` only while
        /// `run_load` executes on the current single-threaded wasm instance.
        static BENCH_TREES: RefCell<Option<(Rc<DbVfs<Box<dyn volya_engine::core::vfs::VfsFile + 'static>>>, Rc<dyn Vfs>)>> =
            const { RefCell::new(None) };
    }

    struct BenchTrees;

    impl Trees for BenchTrees {
        fn with_trees(&self, f: &mut dyn FnMut(&dyn Vfs, &dyn Vfs)) -> std::io::Result<()> {
            BENCH_TREES.with(|slot| {
                let borrow = slot.borrow();
                let (tree, root) = borrow
                    .as_ref()
                    .ok_or_else(|| std::io::Error::other("bench trees closed"))?;
                f(tree.as_ref(), root.as_ref());
                Ok(())
            })
        }
    }

    struct BenchTreesGuard;

    impl Drop for BenchTreesGuard {
        fn drop(&mut self) {
            BENCH_TREES.with(|slot| *slot.borrow_mut() = None);
        }
    }

    #[derive(Serialize)]
    struct PhaseTiming {
        startup_ms: f64,
        l01_escape_ms: f64,
        stages_ms: f64,
        texture_read_ms: f64,
        total_ms: f64,
        textures_read: usize,
        texture_bytes: u64,
        level_draws: usize,
    }

    fn press(input: &mut Input, key: Key) {
        input.handle(Event::Key { key, pressed: true });
        input.handle(Event::Key {
            key,
            pressed: false,
        });
    }

    fn format_stats(stats: IoStats, load_ms: f64) -> serde_json::Value {
        let hit_rate_pct = stats.hit_rate() * 100.0;
        let us_per_wake = if stats.wakes == 0 {
            0.0
        } else {
            stats.spin_ms * 1000.0 / stats.wakes as f64
        };
        json!({
            "load_ms": load_ms,
            "reads": stats.reads,
            "hits": stats.hits,
            "hit_rate_pct": hit_rate_pct,
            "wakes": stats.wakes,
            "bytes_read": stats.bytes_read,
            "bytes_mib": stats.bytes_read as f64 / f64::from(1 << 20),
            "spin_ms": stats.spin_ms,
            "us_per_wake": us_per_wake,
            "spins": stats.spins,
            "notify_retries": stats.notify_retries,
        })
    }

    fn combine_stats(a: IoStats, b: IoStats) -> IoStats {
        IoStats {
            reads: a.reads + b.reads,
            hits: a.hits + b.hits,
            wakes: a.wakes + b.wakes,
            bytes_read: a.bytes_read + b.bytes_read,
            spin_ms: a.spin_ms + b.spin_ms,
            spins: a.spins + b.spins,
            notify_retries: a.notify_retries + b.notify_retries,
        }
    }

    /// Runs the full startup (`DbVfs::open_game`, `splash`, `GameData::load`,
    /// `App::new`, `start_scripts`) and `l01_escape` New Game load (all 17
    /// loading stages plus reading and parsing every prefetched and level
    /// `.dds` texture, matching `textures.rs`), calling `after_startup` right
    /// before starting New Game so callers can split startup vs `l01_escape`
    /// counters.
    fn run_load(
        root_static: &'static dyn Vfs,
        root_rc: Rc<dyn Vfs>,
        after_startup: impl FnOnce(),
    ) -> Result<PhaseTiming, String> {
        let t_startup = now();
        let mods = root_static.read_dir("mods").is_ok().then_some("mods");
        let tree =
            Rc::new(DbVfs::open_game(root_static, mods).map_err(|e| format!("open_game: {e}"))?);
        BENCH_TREES.with(|slot| {
            *slot.borrow_mut() = Some((Rc::clone(&tree), root_rc));
        });
        let _guard = BenchTreesGuard;

        let _ = app::splash(root_static).map_err(|e| format!("splash: {e}"))?;
        let data = GameData::load(tree.as_ref(), Some(root_static), SIZE)
            .map_err(|e| format!("GameData::load: {e}"))?;
        let mut app = App::new(data).map_err(|e| format!("App::new: {e}"))?;
        app.start_scripts(Rc::new(BenchTrees))
            .map_err(|e| format!("start_scripts: {e}"))?;
        app.set_prepare_textures(true);
        app.set_geometry_keeper(Some(Arc::new(|_| None)));
        app.resized(SIZE);

        let mut input = Input::new();
        let mut clock = 0.0;
        let mut step = |app: &mut App, input: &mut Input| {
            clock += 16.0;
            app.update(tree.as_ref(), clock, input, &mut Silent);
            input.end_frame();
        };
        for _ in 0..20 {
            if matches!(app.state(), AppState::Menu { .. }) {
                break;
            }
            press(&mut input, Key::Escape);
            step(&mut app, &mut input);
        }
        if !matches!(app.state(), AppState::Menu { .. }) {
            return Err("did not reach title menu".into());
        }
        let startup_ms = now() - t_startup;

        after_startup();

        let t_level = now();
        // New Game -> first difficulty -> l01_escape.
        press(&mut input, Key::Enter);
        step(&mut app, &mut input);
        press(&mut input, Key::Enter);
        step(&mut app, &mut input);

        let mut kept_textures: HashSet<String> = HashSet::new();
        let mut textures_read = 0usize;
        let mut texture_bytes = 0u64;
        let mut texture_read_ms = 0.0;

        for _ in 0..200 {
            if matches!(app.state(), AppState::Level { .. }) {
                break;
            }
            step(&mut app, &mut input);
            while app.models_to_prefetch() {
                app.prefetch_models(tree.as_ref(), &mut drop);
            }
            if let Some(paths) = app.textures_to_prepare().map(<[String]>::to_vec) {
                let keep = app.prefetching_textures();
                let t_tex = now();
                for path in paths {
                    if kept_textures.contains(&path) {
                        continue;
                    }
                    if let Ok(bytes) = file_cache::read(tree.as_ref(), &path) {
                        texture_bytes += bytes.len() as u64;
                        textures_read += 1;
                        let _ = Dds::parse(&bytes);
                        if keep {
                            kept_textures.insert(path);
                        }
                    }
                }
                texture_read_ms += now() - t_tex;
                app.textures_prepared();
            }
            if app.world_to_prepare().is_some() {
                app.world_prepared();
            }
        }
        let l01_escape_ms = now() - t_level;

        let AppState::Level { level, .. } = app.state() else {
            return Err(format!(
                "l01_escape did not finish loading: {:?}",
                app.state()
            ));
        };
        if level.name != "l01_escape" {
            return Err(format!("expected l01_escape, got {}", level.name));
        }
        let level_draws = level.draws;
        drop(app);
        drop(tree);

        Ok(PhaseTiming {
            startup_ms,
            l01_escape_ms,
            stages_ms: l01_escape_ms - texture_read_ms,
            texture_read_ms,
            total_ms: startup_ms + l01_escape_ms,
            textures_read,
            texture_bytes,
            level_draws,
        })
    }

    /// Mounts `volya-engine/game` on `Window` via [`IoRing`] → `io-worker.js`
    /// and measures startup + `l01_escape` New Game load.
    pub async fn bench_window() -> Result<serde_json::Value, JsValue> {
        ensure_window()?;
        volya_engine::core::perf_counter::install(now);
        game::unmount().await;

        let t_mount = now();
        let ring = IoRing::mount(MountOptions {
            namespace: crate::opfs::NAMESPACE.to_owned(),
            vfs_root: Some(GAME_DIR.to_owned()),
            create_vfs_root: false,
            require_vfs: true,
            writable_files: Vec::new(),
            list_saves: true,
            open_diagnostics: None,
            worker_url: None,
        })
        .await?;
        let mount_ms = now() - t_mount;
        ring.set_measure_spin(true);
        ring.reset_stats();

        // Leaked only as a thin `Rc` handle so `DbVfs` can borrow `&'static dyn Vfs`;
        // `ring.close_clean()` below releases the Worker, SharedArrayBuffer and maps.
        let leaked: &'static IoRing = Box::leak(Box::new(ring.clone()));
        let startup_stats = RefCell::new(IoStats::default());
        let ring_for_split = ring.clone();
        let result = run_load(leaked, Rc::new(ring.clone()), || {
            *startup_stats.borrow_mut() = ring_for_split.stats();
            ring_for_split.reset_stats();
        });
        let level_stats = ring.stats();
        ring.close_clean().await;

        let timing = result.map_err(err)?;
        let startup_s = *startup_stats.borrow();
        let total_s = combine_stats(startup_s, level_stats);

        Ok(json!({
            "backend": "io_ring_window",
            "thread": "main",
            "mount_ms": mount_ms,
            "textures_read": timing.textures_read,
            "texture_bytes": timing.texture_bytes,
            "stages_ms": timing.stages_ms,
            "texture_read_ms": timing.texture_read_ms,
            "level_draws": timing.level_draws,
            "startup": format_stats(startup_s, timing.startup_ms),
            "l01_escape": format_stats(level_stats, timing.l01_escape_ms),
            "total": format_stats(total_s, timing.total_ms),
        }))
    }
}
