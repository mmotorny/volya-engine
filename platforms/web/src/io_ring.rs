// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Shared-memory [`Vfs`], saved-game snapshot reader, synchronous user-data
//! writer and write-behind diagnostic-log [`SegmentStore`] backed by the parked
//! OPFS worker (`static/io-worker.js`; docs/architecture/web-platform.md,
//! #1259, #1261, #1289).
//!
//! Designed to run on `Window`, where `FileSystemSyncAccessHandle`,
//! `FileReaderSync` and `Atomics.wait` are unavailable, and where WebKit
//! routes async OPFS Promises, `FileReaderSync` on OPFS `File` blobs, and
//! `FileSystemSyncAccessHandle` quota/lifetime IPC (`write` growing capacity,
//! `truncate`, `close`) through the WebContent main-thread RunLoop (measured
//! on the iOS Simulator: spinning `Window` while the worker executes any of
//! those deadlocks, whereas `handle.read` and `handle.write` within capacity
//! run directly on the worker's fd):
//!
//! - [`IoRing::mount`] asynchronously allocates one `SharedArrayBuffer` (16
//!   `Int32` control words + 256 KiB data window), starts `io-worker.js`,
//!   pre-opens read-only game handles, optional read-write handles (`user.ltx`,
//!   `logs/xray_player.log`) and pre-sized 256 KiB diagnostic-log segments, and
//!   awaits its `"mounted"` message before any synchronous engine code runs.
//! - [`Vfs::read_dir`], [`Vfs::exists`], [`Vfs::open`], [`VfsFile::size`] and
//!   [`Seek`] are pure in-memory operations on the caller thread (zero wakes).
//! - Each open [`VfsFile`] keeps a lazy [`READ_AHEAD_BYTES`] (64 KiB) buffer in
//!   wasm memory so sequential small reads and nearby archive entries share one
//!   cross-thread wake; reads of at least [`READ_AHEAD_BYTES`] transfer in
//!   [`DATA_BYTES`] (256 KiB) slices directly into the caller's buffer.
//! - Synchronous ring calls (`OP_READ`, `OP_READ_SNAPSHOT`, `OP_WRITE`,
//!   `OP_APPEND`, `OP_READ_WRITABLE`, `OP_CLOSE_SAVES`) execute on
//!   already-open file descriptors or JS memory in `io-worker.js` with zero
//!   RunLoop IPC.
//! - Diagnostic-log [`IoDiagStore`] keeps its 6 segments in wasm memory
//!   ([`MemoryStore`]) and streams append/wrap deltas via fire-and-forget
//!   `postMessage` (`diag_batch`) to the pre-sized 256 KiB handles in
//!   `io-worker.js`, using a trailing `0x00` sentinel byte so steady-state
//!   appends and wraps never call `truncate()` or spin `Window`.
//! - Directory-level mutations, re-mounts and handle closes (`mount_vfs`,
//!   `unmount_files`, `saved_games`, `delete_saved_file`, `clear_user_data`,
//!   `open_diagnostics`, `close_diagnostics`, `sync_diagnostics`,
//!   `close_clean`) wake the worker out of `Atomics.wait` on `WAKE_SEQ` and run
//!   on its `postMessage` queue while yielding `Window`.

#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::io::{self, Read, Seek, SeekFrom};
use std::rc::Rc;

use serde::{Deserialize, Serialize};
use volya_engine::core::diagnostics::{
    MemoryStore, SEGMENT_BYTES, SegmentStore, TOTAL_DIAG_SEGMENTS,
};
use volya_engine::core::vfs::{DirEntry, EntryKind, Vfs, VfsFile, normalize};
use volya_engine::saved_games::{LocalTime, SaveFiles, SavedFile, SavedGames};

/// Control words (`Int32Array` at byte 0).
pub const CONTROL_WORDS: usize = 16;
/// Byte length of the control header.
pub const CONTROL_BYTES: usize = CONTROL_WORDS * 4;
/// Byte length of the shared data window (256 KiB).
pub const DATA_BYTES: usize = 256 * 1024;
/// Total `SharedArrayBuffer` byte length.
pub const RING_BYTES: usize = CONTROL_BYTES + DATA_BYTES;
/// Per-`VfsFile` read-ahead window in caller memory (64 KiB).
pub const READ_AHEAD_BYTES: usize = 64 * 1024;
/// Spin iterations between defensive `Atomics.notify` retries.
pub const NOTIFY_RETRY_SPINS: u32 = 4096;

// Control word indices (must match `static/io-worker.js`).
const STATE: usize = 0;
const OP: usize = 1;
const STATUS: usize = 2;
const ARG0: usize = 3;
const ARG1: usize = 4;
const ARG2: usize = 5;
const OFFSET_LO: usize = 6;
const OFFSET_HI: usize = 7;
const RESULT_LEN: usize = 8;
const RESULT_LO: usize = 9;
const RESULT_HI: usize = 10;
const WORKER_STAGE: usize = 11;
const DIRTY: usize = 12;
#[cfg(target_arch = "wasm32")]
const ASYNC_PENDING: usize = 13;
const DIAG_PENDING: usize = 14;
const WAKE_SEQ: usize = 15;

// STATE values.
const STATE_IDLE: i32 = 0;
const STATE_BUSY: i32 = 1;
const STATE_DONE: i32 = 2;

// STATUS values.
const STATUS_OK: i32 = 0;
const STATUS_NOT_FOUND: i32 = 1;
const STATUS_LOCKED: i32 = 2;
const STATUS_IO_ERR: i32 = 3;
const STATUS_INVALID: i32 = 4;

// Synchronous ring OP values.
const OP_READ: i32 = 1;
const OP_READ_SNAPSHOT: i32 = 2;
const OP_WRITE: i32 = 3;
const OP_APPEND: i32 = 4;
const OP_READ_WRITABLE: i32 = 5;
const OP_CLOSE_SAVES: i32 = 9;
const OP_CLOSE: i32 = 18;

// Flags.
const WRITE_TRUNCATE: i32 = 1;
const WRITE_FLUSH: i32 = 2;

/// Instrumentation counters for [`IoRing`] VFS reads and worker wakes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct IoStats {
    /// Non-empty `VfsFile::read` calls made by the engine.
    pub reads: u64,
    /// `VfsFile::read` calls answered wholly without waking the worker.
    pub hits: u64,
    /// Cross-thread `OP_READ` round-trips to `io-worker.js`.
    pub wakes: u64,
    /// Bytes delivered to `VfsFile::read` callers.
    pub bytes_read: u64,
    /// Total spin wait time across ring calls while `measure_spin` is on (ms).
    pub spin_ms: f64,
    /// Total `spin_loop` iterations across ring calls.
    pub spins: u64,
    /// Periodic `Atomics.notify` retries triggered during long spins.
    pub notify_retries: u64,
}

impl IoStats {
    /// Fraction of `reads` served without waking the worker (`0.0..=1.0`).
    pub fn hit_rate(&self) -> f64 {
        if self.reads == 0 {
            0.0
        } else {
            self.hits as f64 / self.reads as f64
        }
    }
}

/// Write-behind delta for one pre-sized diagnostic segment in `io-worker.js`.
pub struct DiagWrite<'a> {
    pub segment: usize,
    pub at: u64,
    pub bytes: &'a [u8],
    /// Whether `io-worker.js` writes a trailing `0x00` sentinel byte immediately
    /// after `bytes` (true whenever logical segment length `< SEGMENT_BYTES`).
    pub append_nul: bool,
}

/// Underlying shared-memory and wake primitive (`SharedArrayBuffer` + `Worker`
/// on `wasm32`, atomic buffers + `std::thread` in native unit tests).
pub trait Transport: 'static {
    fn load(&self, word: usize) -> i32;
    fn store(&self, word: usize, value: i32);
    fn notify(&self, word: usize);
    fn write_data(&self, offset: usize, src: &[u8]);
    fn read_data(&self, offset: usize, dst: &mut [u8]);
    fn now_ms(&self) -> f64;
    /// Sends a fire-and-forget write-behind diagnostic batch to `io-worker.js`.
    fn send_diag_batch(&self, writes: &[DiagWrite<'_>]) -> io::Result<()>;
    /// Non-blocking diagnostic-handle close hook for `Drop` (used on `wasm32`
    /// so `Window` never spins on `FileSystemSyncAccessHandle.close()`).
    fn notify_diag_close(&self) -> bool {
        false
    }
    /// Non-blocking worker shutdown hook for `Drop` / `close()`.
    fn notify_shutdown(&mut self) -> bool {
        false
    }
    fn terminate(&mut self) {}
}

#[derive(Clone, Copy, Debug)]
struct FileMeta {
    id: u32,
    size: u64,
}

#[derive(Clone, Copy, Debug)]
struct SnapshotMeta {
    id: u32,
    size: u64,
}

#[derive(Default, Deserialize, Serialize)]
struct WireVfsTree {
    files: Vec<(u32, String, u64)>,
    dirs: Vec<String>,
}

#[derive(Deserialize, Serialize)]
struct WireWritableSlot {
    slot: u32,
    path: String,
    existed: bool,
    size: u64,
}

#[derive(Deserialize, Serialize)]
struct WireSavedFile {
    path: String,
    modified_ms: f64,
    year: u32,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
    head: Vec<u8>,
    snapshot_id: u32,
    size: u64,
}

#[derive(Deserialize, Serialize)]
struct WireDiagOpen {
    waited_ms: u32,
}

#[derive(Default, Deserialize, Serialize)]
struct MountedPayload {
    vfs: Option<WireVfsTree>,
    vfs_error: Option<String>,
    #[serde(default)]
    writables: Vec<WireWritableSlot>,
    namespace_entries: Vec<String>,
    saves: Option<Vec<WireSavedFile>>,
    saves_error: Option<String>,
    diagnostics: Option<WireDiagOpen>,
    diagnostics_error: Option<String>,
}

#[derive(Clone, Copy, Default)]
struct Request {
    op: i32,
    arg0: i32,
    arg1: i32,
    arg2: i32,
    offset: u64,
}

#[derive(Clone, Copy, Debug)]
struct Reply {
    len: usize,
    value: u64,
}

fn split_u64(v: u64) -> (i32, i32) {
    (v as u32 as i32, (v >> 32) as u32 as i32)
}

fn join_u64(lo: i32, hi: i32) -> u64 {
    u64::from(lo as u32) | (u64::from(hi as u32) << 32)
}

struct Inner<T: Transport> {
    transport: RefCell<Option<T>>,
    closed: Cell<bool>,
    async_ops: Cell<u32>,
    measure_spin: Cell<bool>,
    reads: Cell<u64>,
    hits: Cell<u64>,
    wakes: Cell<u64>,
    bytes_read: Cell<u64>,
    spin_ms: Cell<f64>,
    spins: Cell<u64>,
    notify_retries: Cell<u64>,
    files: RefCell<BTreeMap<String, FileMeta>>,
    dirs: RefCell<BTreeMap<String, Vec<DirEntry>>>,
    writable_slots: RefCell<HashMap<String, u32>>,
    snapshots: RefCell<HashMap<String, SnapshotMeta>>,
    initial_saves: RefCell<Option<Vec<SavedFile>>>,
    initial_diag: RefCell<Option<([Vec<u8>; TOTAL_DIAG_SEGMENTS], u32)>>,
    diag_open: Cell<bool>,
    namespace_entries: RefCell<Vec<String>>,
}

impl<T: Transport> Inner<T> {
    fn new(transport: T) -> Self {
        Self {
            transport: RefCell::new(Some(transport)),
            closed: Cell::new(false),
            async_ops: Cell::new(0),
            measure_spin: Cell::new(false),
            reads: Cell::new(0),
            hits: Cell::new(0),
            wakes: Cell::new(0),
            bytes_read: Cell::new(0),
            spin_ms: Cell::new(0.0),
            spins: Cell::new(0),
            notify_retries: Cell::new(0),
            files: RefCell::new(BTreeMap::new()),
            dirs: RefCell::new(BTreeMap::new()),
            writable_slots: RefCell::new(HashMap::new()),
            snapshots: RefCell::new(HashMap::new()),
            initial_saves: RefCell::new(None),
            initial_diag: RefCell::new(None),
            diag_open: Cell::new(false),
            namespace_entries: RefCell::new(Vec::new()),
        }
    }

    /// Executes one synchronous request/response round-trip over the shared
    /// control header and data window.
    ///
    /// # Panics
    ///
    /// While an asynchronous request is queued or running: in WebKit that
    /// request may wait on `Window`'s RunLoop, which this spin blocks, so the
    /// call would deadlock (#1350). Callers yield first: the frame loop skips
    /// frames while [`IoRingCore::is_async_busy`], async code awaits
    /// `IoRing::idle`.
    fn call<R>(
        &self,
        req: Request,
        input: &[(usize, &[u8])],
        on_ok: impl FnOnce(&T, Reply) -> R,
    ) -> io::Result<R> {
        assert!(
            self.async_ops.get() == 0,
            "I/O ring: synchronous op {} while {} asynchronous operation(s) pending",
            req.op,
            self.async_ops.get()
        );
        if self.closed.get() {
            return Err(io::Error::other("I/O ring is closed"));
        }
        let guard = self.transport.borrow();
        let Some(t) = guard.as_ref() else {
            return Err(io::Error::other("I/O ring is closed"));
        };
        debug_assert_eq!(t.load(STATE), STATE_IDLE);
        for &(offset, bytes) in input {
            if !bytes.is_empty() {
                t.write_data(offset, bytes);
            }
        }
        let (lo, hi) = split_u64(req.offset);
        t.store(OP, req.op);
        t.store(ARG0, req.arg0);
        t.store(ARG1, req.arg1);
        t.store(ARG2, req.arg2);
        t.store(OFFSET_LO, lo);
        t.store(OFFSET_HI, hi);
        t.store(STATE, STATE_BUSY);
        t.notify(WAKE_SEQ);

        let timing = self.measure_spin.get();
        let start = if timing { t.now_ms() } else { 0.0 };
        let mut deadline_start = start;
        let mut spins: u32 = 0;
        let mut retries: u64 = 0;
        while t.load(STATE) != STATE_DONE {
            core::hint::spin_loop();
            spins = spins.wrapping_add(1);
            if spins.is_multiple_of(NOTIFY_RETRY_SPINS) {
                t.notify(WAKE_SEQ);
                retries += 1;
                if deadline_start == 0.0 {
                    deadline_start = t.now_ms();
                } else if t.now_ms() - deadline_start > 5_000.0 {
                    let st = t.load(STATE);
                    let wstage = t.load(WORKER_STAGE);
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        format!(
                            "io-worker spin timed out after 5s on op {} (arg0={}, state={st}, worker_stage={wstage}, retries={retries})",
                            req.op, req.arg0
                        ),
                    ));
                }
            }
        }
        if timing {
            self.spin_ms.set(self.spin_ms.get() + (t.now_ms() - start));
        }
        self.spins.set(self.spins.get() + u64::from(spins));
        if retries > 0 {
            self.notify_retries.set(self.notify_retries.get() + retries);
        }

        let status = t.load(STATUS);
        let len = (t.load(RESULT_LEN).max(0) as usize).min(DATA_BYTES);
        let value = join_u64(t.load(RESULT_LO), t.load(RESULT_HI));
        let reply = Reply { len, value };
        if status == STATUS_OK {
            let out = on_ok(t, reply);
            t.store(STATE, STATE_IDLE);
            Ok(out)
        } else {
            let mut msg_bytes = vec![0u8; len];
            if len > 0 {
                t.read_data(0, &mut msg_bytes);
            }
            t.store(STATE, STATE_IDLE);
            let msg = String::from_utf8_lossy(&msg_bytes).into_owned();
            let kind = match status {
                STATUS_NOT_FOUND => io::ErrorKind::NotFound,
                STATUS_LOCKED => io::ErrorKind::PermissionDenied,
                STATUS_INVALID => io::ErrorKind::InvalidInput,
                STATUS_IO_ERR => io::ErrorKind::Other,
                _ => io::ErrorKind::Other,
            };
            Err(io::Error::new(
                kind,
                if msg.is_empty() {
                    format!("OPFS op {} failed (status {status})", req.op)
                } else {
                    msg
                },
            ))
        }
    }

    fn read_positional(&self, file_id: u32, offset: u64, dst: &mut [u8]) -> io::Result<usize> {
        debug_assert!(dst.len() <= DATA_BYTES);
        self.wakes.set(self.wakes.get() + 1);
        self.call(
            Request {
                op: OP_READ,
                arg0: file_id as i32,
                arg1: dst.len() as i32,
                offset,
                ..Request::default()
            },
            &[],
            |t, reply| {
                let n = reply.len.min(dst.len());
                if n > 0 {
                    t.read_data(0, &mut dst[..n]);
                }
                n
            },
        )
    }

    fn writable_slot(&self, path: &str) -> io::Result<u32> {
        let normalized = normalize(path)?;
        self.writable_slots
            .borrow()
            .get(&normalized)
            .copied()
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("writable handle not pre-opened for {path:?}"),
                )
            })
    }

    fn install_writables(&self, slots: Vec<WireWritableSlot>) -> io::Result<()> {
        let mut map = HashMap::with_capacity(slots.len());
        for entry in slots {
            map.insert(normalize(&entry.path)?, entry.slot);
        }
        *self.writable_slots.borrow_mut() = map;
        Ok(())
    }

    fn install_vfs_tree(&self, tree: WireVfsTree) -> io::Result<()> {
        let (files, dirs) = build_vfs_tree(tree)?;
        *self.files.borrow_mut() = files;
        *self.dirs.borrow_mut() = dirs;
        Ok(())
    }

    fn install_saves(&self, saves: Vec<WireSavedFile>) -> Vec<SavedFile> {
        let (files, snaps) = build_save_list(saves);
        *self.snapshots.borrow_mut() = snaps;
        files
    }

    fn close_now(&self) {
        if self.closed.replace(true) {
            return;
        }
        self.diag_open.set(false);
        self.files.borrow_mut().clear();
        self.dirs.borrow_mut().clear();
        self.writable_slots.borrow_mut().clear();
        self.snapshots.borrow_mut().clear();
        self.namespace_entries.borrow_mut().clear();
        if let Some(mut t) = self.transport.borrow_mut().take() {
            if t.notify_shutdown() {
                return;
            }
            if t.load(STATE) == STATE_IDLE {
                t.store(OP, OP_CLOSE);
                t.store(ARG0, 0);
                t.store(ARG1, 0);
                t.store(ARG2, 0);
                t.store(STATE, STATE_BUSY);
                t.notify(WAKE_SEQ);
                let start = t.now_ms();
                let mut spins: u32 = 0;
                while t.load(STATE) != STATE_DONE {
                    core::hint::spin_loop();
                    spins = spins.wrapping_add(1);
                    if spins.is_multiple_of(NOTIFY_RETRY_SPINS) {
                        t.notify(WAKE_SEQ);
                        if t.now_ms() - start > 2_000.0 {
                            break;
                        }
                    }
                }
                t.store(STATE, STATE_IDLE);
            }
            t.terminate();
        }
    }
}

impl<T: Transport> Drop for Inner<T> {
    fn drop(&mut self) {
        self.close_now();
    }
}

/// Shared-memory OPFS client parameterized over [`Transport`].
pub struct IoRingCore<T: Transport> {
    inner: Rc<Inner<T>>,
}

impl<T: Transport> Clone for IoRingCore<T> {
    fn clone(&self) -> Self {
        Self {
            inner: Rc::clone(&self.inner),
        }
    }
}

impl<T: Transport> IoRingCore<T> {
    pub(crate) fn from_transport(transport: T) -> Self {
        Self {
            inner: Rc::new(Inner::new(transport)),
        }
    }

    /// Synchronously closes every handle held by `io-worker.js` and terminates
    /// the worker. Idempotent; also runs automatically when the last clone drops.
    pub fn close(&self) {
        self.inner.close_now();
    }

    /// Enables or disables `performance.now()` timing around spin waits.
    pub fn set_measure_spin(&self, on: bool) {
        self.inner.measure_spin.set(on);
    }

    /// Resets the instrumentation counters to zero.
    pub fn reset_stats(&self) {
        self.inner.reads.set(0);
        self.inner.hits.set(0);
        self.inner.wakes.set(0);
        self.inner.bytes_read.set(0);
        self.inner.spin_ms.set(0.0);
        self.inner.spins.set(0);
        self.inner.notify_retries.set(0);
    }

    /// Current instrumentation counters.
    pub fn stats(&self) -> IoStats {
        IoStats {
            reads: self.inner.reads.get(),
            hits: self.inner.hits.get(),
            wakes: self.inner.wakes.get(),
            bytes_read: self.inner.bytes_read.get(),
            spin_ms: self.inner.spin_ms.get(),
            spins: self.inner.spins.get(),
            notify_retries: self.inner.notify_retries.get(),
        }
    }

    /// Top-level entry names in the OPFS namespace directory as observed at mount.
    pub fn namespace_entries(&self) -> Vec<String> {
        self.inner.namespace_entries.borrow().clone()
    }

    /// Size of `path` in the mounted VFS tree, without opening a `VfsFile` or
    /// waking the worker.
    pub fn file_len(&self, path: &str) -> Option<u64> {
        let key = normalize(path).ok()?;
        self.inner.files.borrow().get(&key).map(|f| f.size)
    }

    /// Whether an asynchronous `postMessage` OPFS request is currently queued
    /// or running on `io-worker.js` (during which `Window` must yield rather
    /// than spin in `Atomics.load`; a synchronous call then panics).
    pub fn is_async_busy(&self) -> bool {
        self.inner.async_ops.get() > 0
    }

    /// Whether `io-worker.js` holds synchronous `write_writable` or
    /// `append_writable` bytes not yet flushed to OPFS.
    pub fn has_dirty(&self) -> bool {
        self.inner
            .transport
            .borrow()
            .as_ref()
            .is_some_and(|t| t.load(DIRTY) != 0)
    }

    /// Whether fire-and-forget diagnostic segment writes are still queued for
    /// `io-worker.js`.
    pub fn has_pending_diagnostics(&self) -> bool {
        self.inner
            .transport
            .borrow()
            .as_ref()
            .is_some_and(|t| t.load(DIAG_PENDING) != 0)
    }

    /// Synchronously overwrites and flushes a pre-opened writable file (such as
    /// `user.ltx` or `logs/xray_player.log`), truncating it to `bytes.len()`.
    pub fn write_writable(&self, path: &str, bytes: &[u8]) -> io::Result<()> {
        let slot = self.inner.writable_slot(path)? as i32;
        if bytes.is_empty() {
            return self.inner.call(
                Request {
                    op: OP_WRITE,
                    arg0: slot,
                    arg1: WRITE_TRUNCATE | WRITE_FLUSH,
                    arg2: 0,
                    offset: 0,
                },
                &[],
                |_, _| (),
            );
        }
        let mut offset = 0usize;
        while offset < bytes.len() {
            let end = (offset + DATA_BYTES).min(bytes.len());
            let chunk = &bytes[offset..end];
            let flags = if end == bytes.len() {
                WRITE_TRUNCATE | WRITE_FLUSH
            } else {
                0
            };
            self.inner.call(
                Request {
                    op: OP_WRITE,
                    arg0: slot,
                    arg1: flags,
                    arg2: chunk.len() as i32,
                    offset: offset as u64,
                },
                &[(0, chunk)],
                |_, _| (),
            )?;
            offset = end;
        }
        Ok(())
    }

    /// Synchronously appends `bytes` to a pre-opened writable file (such as
    /// `logs/xray_player.log`), flushes it, and returns the new file size.
    pub fn append_writable(&self, path: &str, bytes: &[u8]) -> io::Result<u64> {
        let slot = self.inner.writable_slot(path)? as i32;
        if bytes.is_empty() {
            return self.inner.call(
                Request {
                    op: OP_APPEND,
                    arg0: slot,
                    arg1: WRITE_FLUSH,
                    arg2: 0,
                    offset: 0,
                },
                &[],
                |_, reply| reply.value,
            );
        }
        let mut offset = 0usize;
        let mut new_size = 0u64;
        while offset < bytes.len() {
            let end = (offset + DATA_BYTES).min(bytes.len());
            let chunk = &bytes[offset..end];
            let flags = if end == bytes.len() { WRITE_FLUSH } else { 0 };
            new_size = self.inner.call(
                Request {
                    op: OP_APPEND,
                    arg0: slot,
                    arg1: flags,
                    arg2: chunk.len() as i32,
                    offset: 0,
                },
                &[(0, chunk)],
                |_, reply| reply.value,
            )?;
            offset = end;
        }
        Ok(new_size)
    }

    /// Synchronously reads the whole contents of a pre-opened writable file, or
    /// `Ok(None)` if it neither existed before mount nor was written yet.
    pub fn read_writable(&self, path: &str) -> io::Result<Option<Vec<u8>>> {
        let slot = self.inner.writable_slot(path)? as i32;
        let mut out = Vec::new();
        let mut offset = 0u64;
        loop {
            let step = self.inner.call(
                Request {
                    op: OP_READ_WRITABLE,
                    arg0: slot,
                    arg1: DATA_BYTES as i32,
                    offset,
                    ..Request::default()
                },
                &[],
                |t, reply| {
                    let total = reply.value as usize;
                    if offset == 0 && total > 0 {
                        out.reserve_exact(total);
                    }
                    if reply.len > 0 {
                        let start = out.len();
                        out.resize(start + reply.len, 0);
                        t.read_data(0, &mut out[start..]);
                    }
                    (reply.len, reply.value)
                },
            );
            match step {
                Ok((n, size)) => {
                    offset += n as u64;
                    if offset >= size || n == 0 {
                        return Ok(Some(out));
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
                Err(e) => return Err(e),
            }
        }
    }

    /// Synchronously drops a single `.sav` snapshot from caller memory so
    /// subsequent [`SaveFiles::read`] calls immediately fail with `NotFound`.
    pub fn forget_saved_snapshot(&self, path: &str) {
        self.inner.snapshots.borrow_mut().remove(path);
    }

    /// Takes the saved-games listing collected during [`IoRing::mount`], if
    /// `list_saves` was enabled on mount.
    pub fn take_initial_saved_games(&self) -> Option<SavedGames> {
        let files = self.inner.initial_saves.borrow_mut().take()?;
        let reader: Rc<dyn SaveFiles> = Rc::new(SaveReader {
            inner: Rc::clone(&self.inner),
        });
        Some(SavedGames::new(files, Some(reader)))
    }

    /// Synchronously releases all `.sav` `File` snapshots held in `io-worker.js`.
    pub fn close_saved_games(&self) -> io::Result<()> {
        self.inner.snapshots.borrow_mut().clear();
        self.inner.call(
            Request {
                op: OP_CLOSE_SAVES,
                ..Request::default()
            },
            &[],
            |_, _| (),
        )
    }

    /// Takes the diagnostic-log [`SegmentStore`] opened during
    /// [`IoRing::mount`] (with its wait time in ms), if requested on mount.
    pub fn take_initial_diagnostics(&self) -> Option<(IoDiagStore<T>, u32)> {
        let (segments, waited_ms) = self.inner.initial_diag.borrow_mut().take()?;
        self.inner.diag_open.set(true);
        Some((
            IoDiagStore::new(Rc::clone(&self.inner), segments),
            waited_ms,
        ))
    }
}

impl<T: Transport> Vfs for IoRingCore<T> {
    fn open(&self, path: &str) -> io::Result<Box<dyn VfsFile + '_>> {
        let normalized = normalize(path)?;
        let meta = self
            .inner
            .files
            .borrow()
            .get(&normalized)
            .copied()
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::NotFound, format!("no such file: {path:?}"))
            })?;
        Ok(Box::new(IoFile {
            inner: &self.inner,
            file_id: meta.id,
            size: meta.size,
            pos: 0,
            buf_start: 0,
            buf: Vec::new(),
        }))
    }

    fn read_dir(&self, path: &str) -> io::Result<Vec<DirEntry>> {
        let normalized = normalize(path)?;
        self.inner
            .dirs
            .borrow()
            .get(&normalized)
            .cloned()
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::NotFound, format!("no such dir: {path:?}"))
            })
    }

    fn exists(&self, path: &str) -> bool {
        normalize(path).is_ok_and(|p| self.inner.files.borrow().contains_key(&p))
    }
}

struct IoFile<'a, T: Transport> {
    inner: &'a Inner<T>,
    file_id: u32,
    size: u64,
    pos: u64,
    buf_start: u64,
    buf: Vec<u8>,
}

impl<T: Transport> Read for IoFile<'_, T> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        self.inner.reads.set(self.inner.reads.get() + 1);
        if self.pos >= self.size {
            self.inner.hits.set(self.inner.hits.get() + 1);
            return Ok(0);
        }
        let want = (out.len() as u64).min(self.size - self.pos) as usize;
        let mut copied = 0usize;

        // Serve any prefix already sitting in this VfsFile's read-ahead buffer.
        let buf_end = self.buf_start + self.buf.len() as u64;
        if self.pos >= self.buf_start && self.pos < buf_end {
            let from = (self.pos - self.buf_start) as usize;
            let avail = (self.buf.len() - from).min(want);
            out[..avail].copy_from_slice(&self.buf[from..from + avail]);
            self.pos += avail as u64;
            copied += avail;
            if copied == want {
                self.inner.hits.set(self.inner.hits.get() + 1);
                self.inner
                    .bytes_read
                    .set(self.inner.bytes_read.get() + copied as u64);
                return Ok(copied);
            }
        }

        let rest = &mut out[copied..want];
        if rest.len() >= READ_AHEAD_BYTES {
            // Large read: stream directly in 256 KiB window slices without
            // copying through the 64 KiB read-ahead buffer.
            self.buf.clear();
            let mut at = 0usize;
            while at < rest.len() {
                let slice_len = (rest.len() - at).min(DATA_BYTES);
                let n = self.inner.read_positional(
                    self.file_id,
                    self.pos,
                    &mut rest[at..at + slice_len],
                )?;
                self.pos += n as u64;
                copied += n;
                at += n;
                if n < slice_len {
                    break;
                }
            }
        } else {
            // Small miss: fill up to 64 KiB from `self.pos` in one wake.
            let fetch = (self.size - self.pos).min(READ_AHEAD_BYTES as u64) as usize;
            if self.buf.capacity() < fetch {
                let cap = READ_AHEAD_BYTES.min(self.size as usize).max(fetch);
                self.buf
                    .reserve_exact(cap.saturating_sub(self.buf.capacity()));
            }
            self.buf.resize(fetch, 0);
            let n = self
                .inner
                .read_positional(self.file_id, self.pos, &mut self.buf)?;
            self.buf.truncate(n);
            self.buf_start = self.pos;
            let take = rest.len().min(n);
            rest[..take].copy_from_slice(&self.buf[..take]);
            self.pos += take as u64;
            copied += take;
        }

        self.inner
            .bytes_read
            .set(self.inner.bytes_read.get() + copied as u64);
        Ok(copied)
    }
}

impl<T: Transport> Seek for IoFile<'_, T> {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let (base, offset) = match pos {
            SeekFrom::Start(n) => (0, n as i64),
            SeekFrom::Current(n) => (self.pos, n),
            SeekFrom::End(n) => (self.size, n),
        };
        let new = base
            .checked_add_signed(offset)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "seek before start"))?;
        self.pos = new;
        Ok(new)
    }
}

impl<T: Transport> VfsFile for IoFile<'_, T> {
    fn size(&self) -> u64 {
        self.size
    }
}

struct SaveReader<T: Transport> {
    inner: Rc<Inner<T>>,
}

impl<T: Transport> SaveFiles for SaveReader<T> {
    fn read(&self, path: &str) -> io::Result<Vec<u8>> {
        let meta = self
            .inner
            .snapshots
            .borrow()
            .get(path)
            .copied()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, path.to_owned()))?;
        let mut out = Vec::with_capacity(meta.size as usize);
        let mut offset = 0u64;
        while offset < meta.size {
            let ask = ((meta.size - offset) as usize).min(DATA_BYTES);
            let n = self.inner.call(
                Request {
                    op: OP_READ_SNAPSHOT,
                    arg0: meta.id as i32,
                    arg1: ask as i32,
                    offset,
                    ..Request::default()
                },
                &[],
                |t, reply| {
                    let start = out.len();
                    out.resize(start + reply.len, 0);
                    if reply.len > 0 {
                        t.read_data(0, &mut out[start..]);
                    }
                    reply.len
                },
            )?;
            if n == 0 {
                break;
            }
            offset += n as u64;
        }
        Ok(out)
    }

    /// The browser's clock, local time as the folder's listing gives it.
    #[cfg(target_arch = "wasm32")]
    fn now(&self) -> (f64, LocalTime) {
        let d = js_sys::Date::new_0();
        (
            d.get_time(),
            LocalTime {
                year: d.get_full_year(),
                month: d.get_month() + 1,
                day: d.get_date(),
                hour: d.get_hours(),
                minute: d.get_minutes(),
            },
        )
    }
}

/// Write-behind [`SegmentStore`] keeping the 6 diagnostic segments in wasm
/// memory ([`MemoryStore`]) and streaming append/wrap deltas asynchronously via
/// `postMessage` to pre-sized 256 KiB handles in `io-worker.js`.
///
/// Every `len`, `read_at`, `write_at` and `truncate` operates on wasm memory
/// with zero `Atomics` wakes; `flush` posts one coalesced batch per touched
/// segment with a trailing `0x00` sentinel byte when logical length is below
/// [`SEGMENT_BYTES`], so `io-worker.js` never calls `truncate()` after open.
pub struct IoDiagStore<T: Transport> {
    inner: Rc<Inner<T>>,
    memory: MemoryStore,
    dirty: [bool; TOTAL_DIAG_SEGMENTS],
    dirty_start: [usize; TOTAL_DIAG_SEGMENTS],
}

impl<T: Transport> IoDiagStore<T> {
    fn new(inner: Rc<Inner<T>>, segments: [Vec<u8>; TOTAL_DIAG_SEGMENTS]) -> Self {
        Self {
            inner,
            memory: MemoryStore(Vec::from(segments)),
            dirty: [false; TOTAL_DIAG_SEGMENTS],
            dirty_start: [usize::MAX; TOTAL_DIAG_SEGMENTS],
        }
    }
}

impl<T: Transport> Drop for IoDiagStore<T> {
    fn drop(&mut self) {
        if self.inner.closed.get() || !self.inner.diag_open.replace(false) {
            return;
        }
        let _ = self.flush();
        if let Some(t) = self.inner.transport.borrow().as_ref() {
            t.notify_diag_close();
        }
    }
}

impl<T: Transport> SegmentStore for IoDiagStore<T> {
    fn len(&mut self, segment: usize) -> io::Result<u64> {
        if segment >= TOTAL_DIAG_SEGMENTS {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "segment out of range",
            ));
        }
        self.memory.len(segment)
    }

    fn read_at(&mut self, segment: usize, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
        if segment >= TOTAL_DIAG_SEGMENTS {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "segment out of range",
            ));
        }
        self.memory.read_at(segment, offset, buf)
    }

    fn write_at(&mut self, segment: usize, offset: u64, bytes: &[u8]) -> io::Result<()> {
        if segment >= TOTAL_DIAG_SEGMENTS {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "segment out of range",
            ));
        }
        if bytes.is_empty() {
            return Ok(());
        }
        let end = offset.saturating_add(bytes.len() as u64);
        if end > SEGMENT_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "diagnostic write exceeds segment cap",
            ));
        }
        let old_len = self.memory.len(segment)? as usize;
        let touched_from = (offset as usize).min(old_len);
        self.memory.write_at(segment, offset, bytes)?;
        self.dirty[segment] = true;
        self.dirty_start[segment] = self.dirty_start[segment].min(touched_from);
        Ok(())
    }

    fn truncate(&mut self, segment: usize, len: u64) -> io::Result<()> {
        if segment >= TOTAL_DIAG_SEGMENTS || len > SEGMENT_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "segment out of range",
            ));
        }
        self.memory.truncate(segment, len)?;
        self.dirty[segment] = true;
        self.dirty_start[segment] = self.dirty_start[segment].min(len as usize);
        Ok(())
    }

    fn flush(&mut self) -> io::Result<()> {
        if self.inner.closed.get() {
            return Err(io::Error::other("I/O ring is closed"));
        }
        if !self.dirty.iter().any(|&d| d) {
            return Ok(());
        }
        let guard = self.inner.transport.borrow();
        let Some(t) = guard.as_ref() else {
            return Err(io::Error::other("I/O ring is closed"));
        };
        let mut writes = Vec::new();
        for s in 0..TOTAL_DIAG_SEGMENTS {
            if !self.dirty[s] {
                continue;
            }
            let data = self.memory.0.get(s).map_or(&[][..], Vec::as_slice);
            let len = data.len();
            let start = self.dirty_start[s].min(len);
            writes.push(DiagWrite {
                segment: s,
                at: start as u64,
                bytes: &data[start..len],
                append_nul: (len as u64) < SEGMENT_BYTES,
            });
        }
        t.send_diag_batch(&writes)?;
        self.dirty = [false; TOTAL_DIAG_SEGMENTS];
        self.dirty_start = [usize::MAX; TOTAL_DIAG_SEGMENTS];
        Ok(())
    }
}

type BuiltVfsTree = (BTreeMap<String, FileMeta>, BTreeMap<String, Vec<DirEntry>>);

fn build_vfs_tree(tree: WireVfsTree) -> io::Result<BuiltVfsTree> {
    let mut dirs: BTreeMap<String, Vec<DirEntry>> = BTreeMap::new();
    let mut normalized_dirs = Vec::with_capacity(tree.dirs.len());
    for raw in tree.dirs {
        let path = normalize(&raw)?;
        dirs.entry(path.clone()).or_default();
        normalized_dirs.push(path);
    }
    for dir in normalized_dirs {
        if dir.is_empty() {
            continue;
        }
        let (parent, name) = dir.rsplit_once('/').unwrap_or(("", &dir));
        dirs.entry(parent.to_owned()).or_default().push(DirEntry {
            name: name.to_owned(),
            kind: EntryKind::Dir,
            size: 0,
        });
    }

    let mut files = BTreeMap::new();
    for (id, raw_path, size) in tree.files {
        let path = normalize(&raw_path)?;
        let (parent, name) = path.rsplit_once('/').unwrap_or(("", &path));
        files.insert(path.clone(), FileMeta { id, size });
        dirs.entry(parent.to_owned()).or_default().push(DirEntry {
            name: name.to_owned(),
            kind: EntryKind::File,
            size,
        });
    }

    for entries in dirs.values_mut() {
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        entries.dedup_by(|a, b| a.name == b.name);
    }
    Ok((files, dirs))
}

fn build_save_list(raw: Vec<WireSavedFile>) -> (Vec<SavedFile>, HashMap<String, SnapshotMeta>) {
    let mut files = Vec::with_capacity(raw.len());
    let mut snapshots = HashMap::new();
    for entry in raw {
        if entry.snapshot_id != 0 {
            snapshots.insert(
                entry.path.clone(),
                SnapshotMeta {
                    id: entry.snapshot_id,
                    size: entry.size,
                },
            );
        }
        files.push(SavedFile {
            path: entry.path,
            modified_ms: entry.modified_ms,
            modified: LocalTime {
                year: entry.year,
                month: entry.month,
                day: entry.day,
                hour: entry.hour,
                minute: entry.minute,
            },
            head: entry.head,
        });
    }
    (files, snapshots)
}

#[cfg(target_arch = "wasm32")]
mod wasm {
    use super::*;
    use js_sys::{
        Array, Atomics, Int32Array, Object, Promise, Reflect, SharedArrayBuffer, Uint8Array,
    };
    use volya_engine::saved_games::WriteFailure;
    use wasm_bindgen::closure::Closure;
    use wasm_bindgen::{JsCast, JsValue};
    use wasm_bindgen_futures::JsFuture;
    use web_sys::{ErrorEvent, MessageEvent, Performance, Worker, WorkerOptions, WorkerType};

    pub struct JsTransport {
        control: Int32Array,
        data: Uint8Array,
        performance: Option<Performance>,
        worker: Option<Worker>,
        next_req_id: Cell<u32>,
        async_queue: RefCell<Option<Promise>>,
    }

    impl JsTransport {
        fn wake_for_message(&self) {
            let _ = Atomics::add(&self.control, ASYNC_PENDING as u32, 1);
            self.notify(WAKE_SEQ);
        }

        fn wake_for_diag(&self) {
            let _ = Atomics::add(&self.control, DIAG_PENDING as u32, 1);
            self.notify(WAKE_SEQ);
        }
    }

    impl Transport for JsTransport {
        fn load(&self, word: usize) -> i32 {
            Atomics::load(&self.control, word as u32).unwrap_or(0)
        }

        fn store(&self, word: usize, value: i32) {
            let _ = Atomics::store(&self.control, word as u32, value);
        }

        fn notify(&self, word: usize) {
            let _ = Atomics::add(&self.control, word as u32, 1);
            let _ = Atomics::notify_with_count(&self.control, word as u32, 1);
        }

        fn write_data(&self, offset: usize, src: &[u8]) {
            self.data
                .subarray(offset as u32, (offset + src.len()) as u32)
                .copy_from(src);
        }

        fn read_data(&self, offset: usize, dst: &mut [u8]) {
            self.data
                .subarray(offset as u32, (offset + dst.len()) as u32)
                .copy_to(dst);
        }

        fn now_ms(&self) -> f64 {
            self.performance
                .as_ref()
                .map_or_else(js_sys::Date::now, Performance::now)
        }

        fn send_diag_batch(&self, writes: &[DiagWrite<'_>]) -> io::Result<()> {
            if writes.is_empty() {
                return Ok(());
            }
            let Some(worker) = &self.worker else {
                return Err(io::Error::other("I/O worker is terminated"));
            };
            let ops = Array::new();
            let transfer = Array::new();
            for w in writes {
                let extra = usize::from(w.append_nul);
                let arr = Uint8Array::new_with_length((w.bytes.len() + extra) as u32);
                if !w.bytes.is_empty() {
                    arr.subarray(0, w.bytes.len() as u32).copy_from(w.bytes);
                }
                let buf = arr.buffer();
                let op = Object::new();
                let _ = Reflect::set(&op, &"segment".into(), &(w.segment as u32).into());
                let _ = Reflect::set(&op, &"at".into(), &(w.at as f64).into());
                let _ = Reflect::set(&op, &"bytes".into(), &arr);
                ops.push(&op);
                transfer.push(&buf);
            }
            let msg = Object::new();
            let _ = Reflect::set(&msg, &"type".into(), &"diag_batch".into());
            let _ = Reflect::set(&msg, &"ops".into(), &ops);
            worker
                .post_message_with_transfer(&msg, &transfer)
                .map_err(|e| io::Error::other(format!("{e:?}")))?;
            self.wake_for_diag();
            Ok(())
        }

        fn notify_diag_close(&self) -> bool {
            if let Some(worker) = &self.worker {
                let msg = Object::new();
                let _ = Reflect::set(&msg, &"type".into(), &"diag_close".into());
                if worker.post_message(&msg).is_ok() {
                    self.wake_for_message();
                }
            }
            true
        }

        fn notify_shutdown(&mut self) -> bool {
            if let Some(worker) = self.worker.take() {
                worker.set_onmessage(None);
                worker.set_onerror(None);
                let msg = Object::new();
                let _ = Reflect::set(&msg, &"type".into(), &"shutdown".into());
                if worker.post_message(&msg).is_ok() {
                    self.wake_for_message();
                }
            }
            true
        }

        fn terminate(&mut self) {
            if let Some(worker) = self.worker.take() {
                worker.set_onmessage(None);
                worker.set_onerror(None);
                worker.terminate();
            }
        }
    }

    /// Options for [`IoRing::mount`].
    pub struct MountOptions {
        /// OPFS directory under origin root (defaults to `"volya-engine"`).
        pub namespace: String,
        /// Subpath under `namespace` to walk and open read-only as [`Vfs`]
        /// (`Some("game")` for the imported game, `None` when mounting before
        /// game files exist).
        pub vfs_root: Option<String>,
        /// Whether to create `vfs_root` when missing.
        pub create_vfs_root: bool,
        /// Whether a failure to open `vfs_root` fails [`IoRing::mount`].
        pub require_vfs: bool,
        /// Paths under `namespace` pre-opened read-write for synchronous
        /// [`IoRing::write_writable`] / [`IoRing::append_writable`] calls
        /// (e.g. `["user.ltx", "logs/xray_player.log"]`).
        pub writable_files: Vec<String>,
        /// Whether to list `savedgames/` and capture `.sav` snapshots during mount.
        pub list_saves: bool,
        /// When `Some(wait_closed)`, opens `diagnostic-log/0` … `5` during mount.
        pub open_diagnostics: Option<bool>,
        /// Override URL for `io-worker.js` (`None` resolves relative to the site root).
        pub worker_url: Option<String>,
    }

    impl Default for MountOptions {
        fn default() -> Self {
            Self {
                namespace: crate::opfs::NAMESPACE.to_owned(),
                vfs_root: None,
                create_vfs_root: false,
                require_vfs: true,
                writable_files: Vec::new(),
                list_saves: false,
                open_diagnostics: None,
                worker_url: None,
            }
        }
    }

    pub type IoRing = IoRingCore<JsTransport>;
    pub type WebDiagStore = IoDiagStore<JsTransport>;

    pub(crate) fn global_performance() -> Option<Performance> {
        Reflect::get(&js_sys::global(), &"performance".into())
            .ok()?
            .dyn_into()
            .ok()
    }

    fn set_timeout(cb: &js_sys::Function, ms: i32) -> i32 {
        Reflect::get(&js_sys::global(), &"setTimeout".into())
            .ok()
            .and_then(|f| f.dyn_into::<js_sys::Function>().ok())
            .and_then(|f| f.call2(&JsValue::UNDEFINED, cb, &ms.into()).ok())
            .and_then(|v| v.as_f64())
            .map_or(0, |n| n as i32)
    }

    fn clear_timeout(id: i32) {
        if id == 0 {
            return;
        }
        if let Some(f) = Reflect::get(&js_sys::global(), &"clearTimeout".into())
            .ok()
            .and_then(|f| f.dyn_into::<js_sys::Function>().ok())
        {
            let _ = f.call1(&JsValue::UNDEFINED, &id.into());
        }
    }

    /// Resolves `io-worker.js` at the site root both on the app page
    /// (`/volya-engine/`) and on suite pages (`/volya-engine/__test/...`).
    fn default_worker_url() -> String {
        let pathname = Reflect::get(&js_sys::global(), &"location".into())
            .ok()
            .and_then(|loc| Reflect::get(&loc, &"pathname".into()).ok())
            .and_then(|p| p.as_string())
            .unwrap_or_default();
        if let Some(idx) = pathname.find("/__test/") {
            format!("{}io-worker.js", &pathname[..idx + 1])
        } else {
            "./io-worker.js".to_owned()
        }
    }

    fn extract_diag_segments(val: &JsValue) -> Result<[Vec<u8>; TOTAL_DIAG_SEGMENTS], JsValue> {
        let arr: Array = val
            .clone()
            .dyn_into()
            .map_err(|_| JsValue::from_str("expected diagnostic segment array"))?;
        if arr.length() as usize != TOTAL_DIAG_SEGMENTS {
            return Err(JsValue::from_str("unexpected diagnostic segment count"));
        }
        let mut out: [Vec<u8>; TOTAL_DIAG_SEGMENTS] = Default::default();
        for (i, slot) in out.iter_mut().enumerate() {
            let bytes: Uint8Array = arr
                .get(i as u32)
                .dyn_into()
                .map_err(|_| JsValue::from_str("expected Uint8Array diagnostic segment"))?;
            *slot = bytes.to_vec();
        }
        Ok(out)
    }

    impl IoRing {
        /// Allocates the shared ring, spawns `static/io-worker.js`, and awaits
        /// its `"mounted"` reply before returning.
        pub async fn mount(options: MountOptions) -> Result<Self, JsValue> {
            let buffer = SharedArrayBuffer::new(RING_BYTES as u32);
            let control =
                Int32Array::new_with_byte_offset_and_length(&buffer, 0, CONTROL_WORDS as u32);
            let data = Uint8Array::new_with_byte_offset_and_length(
                &buffer,
                CONTROL_BYTES as u32,
                DATA_BYTES as u32,
            );

            let url = options.worker_url.unwrap_or_else(default_worker_url);
            let worker_opts = WorkerOptions::new();
            worker_opts.set_type(WorkerType::Module);
            let worker = Worker::new_with_options(&url, &worker_opts)?;

            let init_msg = Object::new();
            let set = |k: &str, v: &JsValue| {
                let _ = Reflect::set(&init_msg, &k.into(), v);
            };
            set("type", &"mount".into());
            set("buffer", &buffer);
            set("namespace", &options.namespace.into());
            match &options.vfs_root {
                Some(root) => set("vfsRoot", &root.as_str().into()),
                None => set("vfsRoot", &JsValue::NULL),
            }
            set("createVfsRoot", &options.create_vfs_root.into());
            let writables = Array::new();
            for p in &options.writable_files {
                writables.push(&p.as_str().into());
            }
            set("writableFiles", &writables);
            set("listSaves", &options.list_saves.into());
            if let Some(wait_closed) = options.open_diagnostics {
                let diag = Object::new();
                let _ = Reflect::set(&diag, &"create".into(), &JsValue::TRUE);
                let _ = Reflect::set(&diag, &"waitClosed".into(), &wait_closed.into());
                set("diagnostics", &diag);
            } else {
                set("diagnostics", &JsValue::NULL);
            }

            let mut on_message_slot = None;
            let mut on_error_slot = None;
            let mut on_timeout_slot = None;
            let mut timer_id = 0;
            let worker_for_post = worker.clone();
            let promise = Promise::new(&mut |resolve, reject| {
                let resolve_msg = resolve.clone();
                let reject_msg = reject.clone();
                let reject_to = reject.clone();
                let on_msg = Closure::once(move |event: MessageEvent| {
                    let payload = event.data();
                    let kind = Reflect::get(&payload, &"type".into())
                        .ok()
                        .and_then(|v| v.as_string())
                        .unwrap_or_default();
                    if kind == "mounted" {
                        let _ = resolve_msg.call1(&JsValue::UNDEFINED, &payload);
                    } else {
                        let msg = Reflect::get(&payload, &"message".into())
                            .ok()
                            .and_then(|v| v.as_string())
                            .unwrap_or_else(|| "io-worker failed to mount".to_owned());
                        let _ = reject_msg.call1(&JsValue::UNDEFINED, &JsValue::from_str(&msg));
                    }
                });
                let on_err = Closure::once(move |event: ErrorEvent| {
                    event.prevent_default();
                    let msg = format!("io-worker error: {}", event.message());
                    let _ = reject.call1(&JsValue::UNDEFINED, &JsValue::from_str(&msg));
                });
                let ctrl_to = control.clone();
                let on_timeout = Closure::once(move || {
                    let state = Atomics::load(&ctrl_to, STATE as u32).unwrap_or(-1);
                    let stage = Atomics::load(&ctrl_to, WORKER_STAGE as u32).unwrap_or(-1);
                    let msg = format!(
                        "io-worker mount timed out after 10s (state={state}, worker_stage={stage})"
                    );
                    let _ = reject_to.call1(&JsValue::UNDEFINED, &JsValue::from_str(&msg));
                });
                timer_id = set_timeout(on_timeout.as_ref().unchecked_ref(), 10_000);
                worker_for_post.set_onmessage(Some(on_msg.as_ref().unchecked_ref()));
                worker_for_post.set_onerror(Some(on_err.as_ref().unchecked_ref()));
                on_message_slot = Some(on_msg);
                on_error_slot = Some(on_err);
                on_timeout_slot = Some(on_timeout);
            });

            if let Err(e) = worker.post_message(&init_msg) {
                clear_timeout(timer_id);
                worker.set_onmessage(None);
                worker.set_onerror(None);
                worker.terminate();
                return Err(e);
            }

            let (mounted_json, mounted_diag_segments) = match JsFuture::from(promise).await {
                Ok(payload) => {
                    clear_timeout(timer_id);
                    worker.set_onmessage(None);
                    worker.set_onerror(None);
                    drop((on_message_slot, on_error_slot, on_timeout_slot));
                    let json = Reflect::get(&payload, &"json".into())
                        .ok()
                        .and_then(|v| v.as_string())
                        .unwrap_or_default();
                    let diag_segs =
                        Reflect::get(&payload, &"diagSegments".into()).unwrap_or(JsValue::NULL);
                    (json, diag_segs)
                }
                Err(e) => {
                    clear_timeout(timer_id);
                    worker.set_onmessage(None);
                    worker.set_onerror(None);
                    drop((on_message_slot, on_error_slot, on_timeout_slot));
                    worker.terminate();
                    return Err(e);
                }
            };

            let ring = IoRingCore::from_transport(JsTransport {
                control,
                data,
                performance: global_performance(),
                worker: Some(worker),
                next_req_id: Cell::new(1),
                async_queue: RefCell::new(None),
            });

            let mounted: MountedPayload = serde_json::from_str(&mounted_json).map_err(|e| {
                ring.close();
                JsValue::from_str(&format!("io-worker mount payload: {e}"))
            })?;

            if let Some(err) = mounted.vfs_error
                && options.require_vfs
            {
                ring.close();
                return Err(JsValue::from_str(&err));
            }

            ring.inner
                .install_writables(mounted.writables)
                .map_err(|e| {
                    ring.close();
                    JsValue::from_str(&e.to_string())
                })?;

            if let Some(tree) = mounted.vfs {
                ring.inner.install_vfs_tree(tree).map_err(|e| {
                    ring.close();
                    JsValue::from_str(&e.to_string())
                })?;
            }

            *ring.inner.namespace_entries.borrow_mut() = mounted.namespace_entries;

            if let Some(saves) = mounted.saves {
                let files = ring.inner.install_saves(saves);
                *ring.inner.initial_saves.borrow_mut() = Some(files);
            }

            if let Some(diag) = mounted.diagnostics
                && let Ok(segments) = extract_diag_segments(&mounted_diag_segments)
            {
                *ring.inner.initial_diag.borrow_mut() = Some((segments, diag.waited_ms));
                ring.inner.diag_open.set(true);
            }

            Ok(ring)
        }

        /// Wakes `io-worker.js` out of `Atomics.wait` with `OP_YIELD`, posts
        /// `msg` (`{ type: "req", id, kind, ... }`) with optional `transfer`,
        /// and awaits `{ type: "reply", id, ok | error }` while keeping
        /// `Window`'s RunLoop completely unblocked.
        async fn call_async(
            &self,
            kind: &str,
            build: impl FnOnce(&Object),
            transfer: Option<&Array>,
        ) -> Result<JsValue, JsValue> {
            struct BusyGuard<'a, T: Transport> {
                inner: &'a Inner<T>,
                done: Option<js_sys::Function>,
            }
            impl<T: Transport> Drop for BusyGuard<'_, T> {
                fn drop(&mut self) {
                    self.inner.async_ops.set(self.inner.async_ops.get() - 1);
                    if let Some(done) = self.done.take() {
                        let _ = done.call0(&JsValue::UNDEFINED);
                    }
                }
            }

            if self.inner.closed.get() {
                return Err(JsValue::from_str("I/O ring is closed"));
            }
            let mut release = None;
            let gate = Promise::new(&mut |resolve, _| release = Some(resolve));
            let prev = {
                let guard = self.inner.transport.borrow();
                let t = guard
                    .as_ref()
                    .ok_or_else(|| JsValue::from_str("I/O ring is closed"))?;
                t.async_queue.borrow_mut().replace(gate)
            };
            self.inner.async_ops.set(self.inner.async_ops.get() + 1);
            let _busy_guard = BusyGuard {
                inner: &self.inner,
                done: release,
            };
            if let Some(prev) = prev {
                let _ = JsFuture::from(prev).await;
            }
            if self.inner.closed.get() {
                return Err(JsValue::from_str("I/O ring is closed"));
            }
            let (worker, id, ctrl_for_timeout) = {
                let guard = self.inner.transport.borrow();
                let t = guard
                    .as_ref()
                    .ok_or_else(|| JsValue::from_str("I/O ring is closed"))?;
                let worker = t
                    .worker
                    .clone()
                    .ok_or_else(|| JsValue::from_str("I/O worker is terminated"))?;
                let id = t.next_req_id.get();
                t.next_req_id.set(id.wrapping_add(1));
                (worker, id, t.control.clone())
            };

            let msg = Object::new();
            let _ = Reflect::set(&msg, &"type".into(), &"req".into());
            let _ = Reflect::set(&msg, &"id".into(), &id.into());
            let _ = Reflect::set(&msg, &"kind".into(), &kind.into());
            build(&msg);

            let mut on_msg_slot = None;
            let mut on_err_slot = None;
            let mut on_timeout_slot = None;
            let mut timer_id = 0;
            let worker_for_cb = worker.clone();
            let promise = Promise::new(&mut |resolve, reject| {
                let reject_msg = reject.clone();
                let reject_to = reject.clone();
                let ctrl_to = ctrl_for_timeout.clone();
                let kind_to = kind.to_owned();
                let on_msg = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
                    let payload = event.data();
                    let ty = Reflect::get(&payload, &"type".into())
                        .ok()
                        .and_then(|v| v.as_string())
                        .unwrap_or_default();
                    let got_id = Reflect::get(&payload, &"id".into())
                        .ok()
                        .and_then(|v| v.as_f64())
                        .map(|n| n as u32);
                    if ty != "reply" || got_id != Some(id) {
                        return;
                    }
                    if let Some(err) = Reflect::get(&payload, &"error".into())
                        .ok()
                        .and_then(|v| v.as_string())
                    {
                        let _ = reject_msg.call1(&JsValue::UNDEFINED, &JsValue::from_str(&err));
                    } else {
                        let ok = Reflect::get(&payload, &"ok".into()).unwrap_or(JsValue::UNDEFINED);
                        let _ = resolve.call1(&JsValue::UNDEFINED, &ok);
                    }
                });
                let on_err = Closure::once(move |event: ErrorEvent| {
                    event.prevent_default();
                    let text = format!("io-worker error: {}", event.message());
                    let _ = reject.call1(&JsValue::UNDEFINED, &JsValue::from_str(&text));
                });
                let on_timeout = Closure::once(move || {
                    let state = Atomics::load(&ctrl_to, STATE as u32).unwrap_or(-1);
                    let stage = Atomics::load(&ctrl_to, WORKER_STAGE as u32).unwrap_or(-1);
                    let text = format!(
                        "io-worker async {kind_to} (id={id}) timed out after 5s (state={state}, worker_stage={stage})"
                    );
                    let _ = reject_to.call1(&JsValue::UNDEFINED, &JsValue::from_str(&text));
                });
                timer_id = set_timeout(on_timeout.as_ref().unchecked_ref(), 5_000);
                worker_for_cb.set_onmessage(Some(on_msg.as_ref().unchecked_ref()));
                worker_for_cb.set_onerror(Some(on_err.as_ref().unchecked_ref()));
                on_msg_slot = Some(on_msg);
                on_err_slot = Some(on_err);
                on_timeout_slot = Some(on_timeout);
            });

            let posted = match transfer {
                Some(list) => worker.post_message_with_transfer(&msg, list),
                None => worker.post_message(&msg),
            };
            if let Err(e) = posted {
                clear_timeout(timer_id);
                worker.set_onmessage(None);
                worker.set_onerror(None);
                return Err(e);
            }

            {
                let guard = self.inner.transport.borrow();
                if let Some(t) = guard.as_ref() {
                    t.wake_for_message();
                }
            }

            let result = JsFuture::from(promise).await;
            clear_timeout(timer_id);
            worker.set_onmessage(None);
            worker.set_onerror(None);
            drop((on_msg_slot, on_err_slot, on_timeout_slot));
            result
        }

        /// Resolves once no asynchronous request is queued or running, so the
        /// synchronous code that follows it (with no `await` between) may make
        /// synchronous ring calls.
        pub async fn idle(&self) {
            while self.is_async_busy() {
                let tail = {
                    let guard = self.inner.transport.borrow();
                    guard.as_ref().and_then(|t| t.async_queue.borrow().clone())
                };
                let Some(gate) = tail else {
                    return;
                };
                let _ = JsFuture::from(gate).await;
            }
        }

        /// Mounts (or re-mounts) `subpath` under the namespace as the read-only
        /// VFS tree without restarting `io-worker.js`.
        pub async fn mount_vfs(&self, subpath: &str, create: bool) -> Result<(), JsValue> {
            let normalized = normalize(subpath).map_err(|e| JsValue::from_str(&e.to_string()))?;
            let ok = self
                .call_async(
                    "mount_vfs",
                    |m| {
                        let _ = Reflect::set(m, &"subpath".into(), &normalized.into());
                        let _ = Reflect::set(m, &"create".into(), &create.into());
                    },
                    None,
                )
                .await?;
            let json = Reflect::get(&ok, &"json".into())?
                .as_string()
                .unwrap_or_default();
            let tree: WireVfsTree =
                serde_json::from_str(&json).map_err(|e| JsValue::from_str(&e.to_string()))?;
            self.inner
                .install_vfs_tree(tree)
                .map_err(|e| JsValue::from_str(&e.to_string()))
        }

        /// Closes all read-only VFS handles without stopping `io-worker.js` or
        /// closing the diagnostic-log store.
        pub async fn unmount_files(&self) -> Result<(), JsValue> {
            self.inner.files.borrow_mut().clear();
            self.inner.dirs.borrow_mut().clear();
            self.call_async("unmount_files", |_| {}, None)
                .await
                .map(drop)
        }

        /// Flushes any dirty writable-slot buffers held in `io-worker.js` to
        /// OPFS while `Window`'s RunLoop is unblocked.
        pub async fn flush_dirty(&self) -> Result<(), JsValue> {
            if !self.has_dirty() {
                return Ok(());
            }
            self.call_async("flush", |_| {}, None).await.map(drop)
        }

        /// Awaits OPFS durability of any fire-and-forget diagnostic segment
        /// writes posted so far.
        pub async fn sync_diagnostics(&self) -> Result<(), JsValue> {
            if !self.has_pending_diagnostics() {
                return Ok(());
            }
            self.call_async("diag_sync", |_| {}, None).await.map(drop)
        }

        /// Writes an arbitrary file under the OPFS namespace asynchronously.
        pub async fn write_namespace_file(&self, path: &str, bytes: &[u8]) -> Result<(), JsValue> {
            let normalized = normalize(path).map_err(|e| JsValue::from_str(&e.to_string()))?;
            let copy = Uint8Array::from(bytes);
            let buf = copy.buffer();
            let transfer = Array::of1(&buf);
            self.call_async(
                "write_file",
                |m| {
                    let _ = Reflect::set(m, &"path".into(), &normalized.into());
                    let _ = Reflect::set(m, &"bytes".into(), &copy);
                },
                Some(&transfer),
            )
            .await
            .map(drop)
        }

        /// Reads an arbitrary file under the OPFS namespace asynchronously, or
        /// `Ok(None)` if it does not exist.
        pub async fn read_namespace_file(&self, path: &str) -> Result<Option<Vec<u8>>, JsValue> {
            let normalized = normalize(path).map_err(|e| JsValue::from_str(&e.to_string()))?;
            let ok = self
                .call_async(
                    "read_file",
                    |m| {
                        let _ = Reflect::set(m, &"path".into(), &normalized.into());
                    },
                    None,
                )
                .await?;
            let present = Reflect::get(&ok, &"present".into())?
                .as_bool()
                .unwrap_or(false);
            if !present {
                return Ok(None);
            }
            let arr: Uint8Array = Reflect::get(&ok, &"bytes".into())?.dyn_into()?;
            Ok(Some(arr.to_vec()))
        }

        /// Checks asynchronously whether file or directory `path` exists under
        /// the OPFS namespace (flushing any dirty writable slot at or under it).
        pub async fn exists_in_namespace(&self, path: &str) -> Result<bool, JsValue> {
            let normalized = normalize(path).map_err(|e| JsValue::from_str(&e.to_string()))?;
            let ok = self
                .call_async(
                    "exists",
                    |m| {
                        let _ = Reflect::set(m, &"path".into(), &normalized.into());
                    },
                    None,
                )
                .await?;
            Ok(Reflect::get(&ok, &"present".into())?
                .as_bool()
                .unwrap_or(false))
        }

        /// Deletes `path` under the OPFS namespace asynchronously.
        pub async fn delete_entry(
            &self,
            path: &str,
            recursive: bool,
            ignore_missing: bool,
        ) -> Result<(), JsValue> {
            let normalized = normalize(path).map_err(|e| JsValue::from_str(&e.to_string()))?;
            self.call_async(
                "delete",
                |m| {
                    let _ = Reflect::set(m, &"path".into(), &normalized.into());
                    let _ = Reflect::set(m, &"recursive".into(), &recursive.into());
                    let _ = Reflect::set(m, &"fileOnly".into(), &JsValue::FALSE);
                    let _ = Reflect::set(m, &"ignoreMissing".into(), &ignore_missing.into());
                },
                None,
            )
            .await
            .map(drop)
        }

        /// Drops any held `.sav` snapshot immediately and deletes file `path`
        /// (relative to `savedgames/`, `\` between folders) in OPFS.
        pub async fn delete_saved_file(&self, path: &str) -> Result<(), JsValue> {
            self.forget_saved_snapshot(path);
            let joined = format!("savedgames/{path}");
            let normalized = normalize(&joined).map_err(|e| JsValue::from_str(&e.to_string()))?;
            self.call_async(
                "delete",
                |m| {
                    let _ = Reflect::set(m, &"path".into(), &normalized.into());
                    let _ = Reflect::set(m, &"recursive".into(), &JsValue::FALSE);
                    let _ = Reflect::set(m, &"fileOnly".into(), &JsValue::TRUE);
                    let _ = Reflect::set(m, &"ignoreMissing".into(), &JsValue::FALSE);
                },
                None,
            )
            .await
            .map(drop)
        }

        /// Drops any held snapshot of file `path` (relative to
        /// `savedgames/`, `\` between folders), whose contents change, and
        /// writes it in OPFS with `bytes` as the original's writer does
        /// (docs/formats/sav.md 1.4): the folder made if missing, the file
        /// opened and truncated, then written. A failure to open it leaves
        /// it as it was; a write failing once it is open leaves what
        /// reached it. Each failure carries the browser's message.
        pub async fn write_saved_file(&self, path: &str, bytes: &[u8]) -> Result<(), WriteFailure> {
            self.forget_saved_snapshot(path);
            let text = |e: JsValue| {
                Reflect::get(&e, &"message".into())
                    .ok()
                    .and_then(|m| m.as_string())
                    .or_else(|| e.as_string())
                    .unwrap_or_default()
            };
            let path = normalize(&format!("savedgames/{path}"))
                .map_err(|e| WriteFailure::Open(e.to_string()))?;
            let copy = Uint8Array::from(bytes);
            let buf = copy.buffer();
            let transfer = Array::of1(&buf);
            let ok = self
                .call_async(
                    "write_save",
                    |m| {
                        let _ = Reflect::set(m, &"path".into(), &path.into());
                        let _ = Reflect::set(m, &"bytes".into(), &copy);
                    },
                    Some(&transfer),
                )
                .await
                .map_err(|e| WriteFailure::Open(text(e)))?;
            let field = |name: &str| {
                Reflect::get(&ok, &name.into())
                    .ok()
                    .and_then(|v| v.as_string())
            };
            match (field("failed").as_deref(), field("error")) {
                (Some("open"), error) => Err(WriteFailure::Open(error.unwrap_or_default())),
                (Some(_), error) => Err(WriteFailure::Write(error.unwrap_or_default())),
                (None, _) => Ok(()),
            }
        }

        /// Deletes `user.ltx`, `savedgames/` and `logs/` under the OPFS
        /// namespace, re-opening any configured writable slots cleanly.
        pub async fn clear_user_data(&self) -> Result<(), JsValue> {
            self.inner.snapshots.borrow_mut().clear();
            let ok = self.call_async("clear_user_data", |_| {}, None).await?;
            let json = Reflect::get(&ok, &"json".into())?
                .as_string()
                .unwrap_or_default();
            let reopened: Vec<WireWritableSlot> =
                serde_json::from_str(&json).map_err(|e| JsValue::from_str(&e.to_string()))?;
            self.inner
                .install_writables(reopened)
                .map_err(|e| JsValue::from_str(&e.to_string()))
        }

        /// Lists `savedgames/`, refreshing `.sav` `File` snapshots in
        /// `io-worker.js`, and returns [`SavedGames`] backed by synchronous
        /// `OP_READ_SNAPSHOT` reads.
        pub async fn saved_games(&self) -> Result<SavedGames, JsValue> {
            let ok = self.call_async("list_saves", |_| {}, None).await?;
            let json = Reflect::get(&ok, &"json".into())?
                .as_string()
                .unwrap_or_default();
            let raw: Vec<WireSavedFile> =
                serde_json::from_str(&json).map_err(|e| JsValue::from_str(&e.to_string()))?;
            let files = self.inner.install_saves(raw);
            let reader: Rc<dyn SaveFiles> = Rc::new(SaveReader {
                inner: Rc::clone(&self.inner),
            });
            Ok(SavedGames::new(files, Some(reader)))
        }

        /// Opens `diagnostic-log/0` … `5` in `io-worker.js` (pre-sizing each
        /// segment to 256 KiB) and returns a write-behind [`WebDiagStore`]
        /// seeded with their logical contents. Returns `Ok(None)` when
        /// `!create` and the directory does not exist.
        pub async fn open_diagnostics(
            &self,
            create: bool,
            wait_closed: bool,
        ) -> Result<Option<(WebDiagStore, u32)>, JsValue> {
            let ok = self
                .call_async(
                    "open_diagnostics",
                    |m| {
                        let _ = Reflect::set(m, &"create".into(), &create.into());
                        let _ = Reflect::set(m, &"waitClosed".into(), &wait_closed.into());
                    },
                    None,
                )
                .await?;
            let found = Reflect::get(&ok, &"found".into())?
                .as_bool()
                .unwrap_or(false);
            if !found {
                return Ok(None);
            }
            let waited_ms = Reflect::get(&ok, &"waited_ms".into())?
                .as_f64()
                .unwrap_or(0.0) as u32;
            let seg_val = Reflect::get(&ok, &"segments".into())?;
            let segments = extract_diag_segments(&seg_val)?;
            self.inner.diag_open.set(true);
            Ok(Some((
                IoDiagStore::new(Rc::clone(&self.inner), segments),
                waited_ms,
            )))
        }

        /// Closes the diagnostic-log handles and optionally deletes
        /// `diagnostic-log/`, returning whether none is left.
        pub async fn close_diagnostics(&self, delete_dir: bool) -> Result<bool, JsValue> {
            self.inner.diag_open.set(false);
            let ok = self
                .call_async(
                    "close_diagnostics",
                    |m| {
                        let _ = Reflect::set(m, &"deleteDir".into(), &delete_dir.into());
                    },
                    None,
                )
                .await?;
            Ok(Reflect::get(&ok, &"deleted".into())?
                .as_bool()
                .unwrap_or(false))
        }

        /// Closes all handles, deletes any newly created writable placeholders
        /// that were never written, and terminates `io-worker.js`.
        pub async fn close_clean(&self) {
            if self.inner.closed.get() {
                return;
            }
            let _ = self.call_async("close_clean", |_| {}, None).await;
            self.inner.closed.set(true);
            self.inner.diag_open.set(false);
            self.inner.files.borrow_mut().clear();
            self.inner.dirs.borrow_mut().clear();
            self.inner.writable_slots.borrow_mut().clear();
            self.inner.snapshots.borrow_mut().clear();
            self.inner.namespace_entries.borrow_mut().clear();
            if let Some(mut t) = self.inner.transport.borrow_mut().take() {
                t.terminate();
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
pub(crate) use wasm::global_performance;
#[cfg(target_arch = "wasm32")]
pub use wasm::{IoRing, JsTransport, MountOptions, WebDiagStore};

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, Ordering};
    use std::sync::{Arc, Condvar, Mutex};
    use std::thread::{self, JoinHandle};
    use std::time::Instant;
    use volya_engine::core::diagnostics::Log;
    use volya_engine::core::vfs::{conformance, read};

    struct SharedRing {
        control: [AtomicI32; CONTROL_WORDS],
        data: Vec<AtomicU8>,
        diag_disk: Mutex<[Vec<u8>; TOTAL_DIAG_SEGMENTS]>,
        wake_lock: Mutex<u64>,
        wake_cv: Condvar,
        parked: AtomicBool,
        drop_next_notify: AtomicBool,
    }

    /// Mirrors `openDiagnosticsStore` in `static/io-worker.js`: determines
    /// logical length at the first `0x00` byte, pre-allocates each segment on
    /// disk to `SEGMENT_BYTES`, and writes a `0x00` sentinel at `len` when
    /// `len < SEGMENT_BYTES`.
    fn open_mock_diag_disk(
        disk: &mut [Vec<u8>; TOTAL_DIAG_SEGMENTS],
    ) -> [Vec<u8>; TOTAL_DIAG_SEGMENTS] {
        std::array::from_fn(|i| {
            let file = &mut disk[i];
            let disk_size = file.len() as u64;
            let len = if disk_size > 0 && disk_size <= SEGMENT_BYTES {
                file.iter().position(|&b| b == 0).unwrap_or(file.len())
            } else {
                0
            };
            let logical = file[..len].to_vec();
            let resized = disk_size != SEGMENT_BYTES;
            if resized {
                file.resize(SEGMENT_BYTES as usize, 0);
            }
            if disk_size > SEGMENT_BYTES || (resized && (len as u64) < SEGMENT_BYTES) {
                file[len] = 0;
            }
            logical
        })
    }

    impl SharedRing {
        fn new(diag: [Vec<u8>; TOTAL_DIAG_SEGMENTS]) -> Arc<Self> {
            let mut data = Vec::with_capacity(DATA_BYTES);
            data.resize_with(DATA_BYTES, || AtomicU8::new(0));
            Arc::new(Self {
                control: std::array::from_fn(|_| AtomicI32::new(0)),
                data,
                diag_disk: Mutex::new(diag),
                wake_lock: Mutex::new(0),
                wake_cv: Condvar::new(),
                parked: AtomicBool::new(false),
                drop_next_notify: AtomicBool::new(false),
            })
        }

        fn load(&self, word: usize) -> i32 {
            self.control[word].load(Ordering::SeqCst)
        }

        fn store(&self, word: usize, value: i32) {
            self.control[word].store(value, Ordering::SeqCst);
        }

        fn write_bytes(&self, offset: usize, src: &[u8]) {
            for (slot, &b) in self.data[offset..offset + src.len()].iter().zip(src) {
                slot.store(b, Ordering::Relaxed);
            }
        }

        fn read_bytes(&self, offset: usize, dst: &mut [u8]) {
            let end = offset + dst.len();
            for (d, slot) in dst.iter_mut().zip(&self.data[offset..end]) {
                *d = slot.load(Ordering::Relaxed);
            }
        }
    }

    struct AtomicTransport {
        ring: Arc<SharedRing>,
        epoch: Instant,
        worker: Option<JoinHandle<()>>,
    }

    impl Transport for AtomicTransport {
        fn load(&self, word: usize) -> i32 {
            self.ring.load(word)
        }

        fn store(&self, word: usize, value: i32) {
            self.ring.store(word, value);
        }

        fn notify(&self, word: usize) {
            self.ring.control[word].fetch_add(1, Ordering::SeqCst);
            if self.ring.drop_next_notify.swap(false, Ordering::SeqCst) {
                return;
            }
            let mut guard = self.ring.wake_lock.lock().unwrap();
            *guard += 1;
            self.ring.wake_cv.notify_one();
        }

        fn write_data(&self, offset: usize, src: &[u8]) {
            self.ring.write_bytes(offset, src);
        }

        fn read_data(&self, offset: usize, dst: &mut [u8]) {
            self.ring.read_bytes(offset, dst);
        }

        fn now_ms(&self) -> f64 {
            self.epoch.elapsed().as_secs_f64() * 1000.0
        }

        fn send_diag_batch(&self, writes: &[DiagWrite<'_>]) -> io::Result<()> {
            let mut disk = self.ring.diag_disk.lock().unwrap();
            for w in writes {
                let seg = &mut disk[w.segment];
                assert_eq!(
                    seg.len() as u64,
                    SEGMENT_BYTES,
                    "segment must stay pre-sized"
                );
                let start = w.at as usize;
                let end = start + w.bytes.len();
                let sentinel = usize::from(w.append_nul);
                assert!(
                    end + sentinel <= SEGMENT_BYTES as usize,
                    "write-behind batch must never grow past pre-allocated 256 KiB"
                );
                seg[start..end].copy_from_slice(w.bytes);
                if w.append_nul {
                    seg[end] = 0;
                }
            }
            Ok(())
        }

        fn notify_diag_close(&self) -> bool {
            true
        }

        fn terminate(&mut self) {
            if let Some(handle) = self.worker.take() {
                let _ = handle.join();
            }
        }
    }

    struct WritableBuf {
        path: String,
        bytes: Vec<u8>,
        written: bool,
    }

    #[derive(Default)]
    struct MockOpfs {
        namespace: BTreeMap<String, Vec<u8>>,
        dirs: Vec<String>,
        vfs_handles: Vec<Vec<u8>>,
        writables: Vec<WritableBuf>,
        snapshots: HashMap<u32, Vec<u8>>,
        diag: [Vec<u8>; TOTAL_DIAG_SEGMENTS],
        sparse_huge: bool,
    }

    fn mount_vfs_in_mock(opfs: &mut MockOpfs, subpath: &str) -> WireVfsTree {
        opfs.vfs_handles.clear();
        let prefix = if subpath.is_empty() {
            String::new()
        } else {
            format!("{subpath}/")
        };
        let mut dir_set = std::collections::BTreeSet::new();
        dir_set.insert(String::new());
        for d in &opfs.dirs {
            if let Some(rel) = if prefix.is_empty() {
                Some(d.as_str())
            } else {
                d.strip_prefix(&prefix)
            } {
                let mut cur = String::new();
                for part in rel.split('/').filter(|p| !p.is_empty()) {
                    cur = if cur.is_empty() {
                        part.to_owned()
                    } else {
                        format!("{cur}/{part}")
                    };
                    dir_set.insert(cur.clone());
                }
            }
        }
        let mut files = Vec::new();
        for (path, bytes) in &opfs.namespace {
            let Some(rel) = (if prefix.is_empty() {
                Some(path.as_str())
            } else {
                path.strip_prefix(&prefix)
            }) else {
                continue;
            };
            if let Some((parent, _)) = rel.rsplit_once('/') {
                let mut cur = String::new();
                for part in parent.split('/') {
                    cur = if cur.is_empty() {
                        part.to_owned()
                    } else {
                        format!("{cur}/{part}")
                    };
                    dir_set.insert(cur.clone());
                }
            }
            let id = opfs.vfs_handles.len() as u32;
            opfs.vfs_handles.push(bytes.clone());
            files.push((id, rel.to_owned(), bytes.len() as u64));
        }
        WireVfsTree {
            files,
            dirs: dir_set.into_iter().collect(),
        }
    }

    fn spawn_mock_worker(
        mut opfs: MockOpfs,
        vfs_subpath: Option<&str>,
        writable_paths: &[&str],
        saves: Vec<WireSavedFile>,
        open_diag: bool,
    ) -> IoRingCore<AtomicTransport> {
        let initial_vfs = vfs_subpath.map(|s| mount_vfs_in_mock(&mut opfs, s));
        let mut wire_writables = Vec::new();
        for &p in writable_paths {
            let slot = opfs.writables.len() as u32;
            let existing = opfs.namespace.get(p).cloned();
            let existed = existing.is_some();
            let bytes = existing.unwrap_or_default();
            let size = bytes.len() as u64;
            opfs.writables.push(WritableBuf {
                path: p.to_owned(),
                bytes,
                written: existed,
            });
            wire_writables.push(WireWritableSlot {
                slot,
                path: p.to_owned(),
                existed,
                size,
            });
        }
        let mut diag_disk = std::mem::take(&mut opfs.diag);
        let initial_diag = open_diag.then(|| open_mock_diag_disk(&mut diag_disk));

        let ring = SharedRing::new(diag_disk);
        let worker_ring = Arc::clone(&ring);
        let worker = thread::spawn(move || {
            loop {
                {
                    let mut guard = worker_ring.wake_lock.lock().unwrap();
                    while worker_ring.load(STATE) != STATE_BUSY {
                        worker_ring.parked.store(true, Ordering::SeqCst);
                        guard = worker_ring.wake_cv.wait(guard).unwrap();
                    }
                    worker_ring.parked.store(false, Ordering::SeqCst);
                }
                let op = worker_ring.load(OP);
                let arg0 = worker_ring.load(ARG0);
                let arg1 = worker_ring.load(ARG1);
                let arg2 = worker_ring.load(ARG2);
                let offset = join_u64(worker_ring.load(OFFSET_LO), worker_ring.load(OFFSET_HI));

                let ok = |len: usize, val: u64| {
                    let (lo, hi) = split_u64(val);
                    worker_ring.store(RESULT_LEN, len as i32);
                    worker_ring.store(RESULT_LO, lo);
                    worker_ring.store(RESULT_HI, hi);
                    worker_ring.store(STATUS, STATUS_OK);
                };
                let err = |status: i32, msg: &str| {
                    let bytes = msg.as_bytes();
                    worker_ring.write_bytes(0, bytes);
                    worker_ring.store(RESULT_LEN, bytes.len() as i32);
                    worker_ring.store(RESULT_LO, 0);
                    worker_ring.store(RESULT_HI, 0);
                    worker_ring.store(STATUS, status);
                };

                let mut closing = false;
                match op {
                    OP_READ => {
                        let id = arg0 as u32;
                        let len = arg1 as usize;
                        if opfs.sparse_huge && id == 9999 {
                            let mut out = vec![0u8; len];
                            for (i, b) in out.iter_mut().enumerate() {
                                *b = ((offset + i as u64) % 251) as u8;
                            }
                            worker_ring.write_bytes(0, &out);
                            ok(len, offset);
                        } else if let Some(data) = opfs.vfs_handles.get(id as usize) {
                            let start = (offset as usize).min(data.len());
                            let end = (start + len).min(data.len());
                            worker_ring.write_bytes(0, &data[start..end]);
                            ok(end - start, 0);
                        } else {
                            err(STATUS_NOT_FOUND, "bad file id");
                        }
                    }
                    OP_READ_SNAPSHOT => {
                        let id = arg0 as u32;
                        let len = arg1 as usize;
                        if let Some(data) = opfs.snapshots.get(&id) {
                            let start = (offset as usize).min(data.len());
                            let end = (start + len).min(data.len());
                            worker_ring.write_bytes(0, &data[start..end]);
                            ok(end - start, data.len() as u64);
                        } else {
                            err(STATUS_NOT_FOUND, "missing snapshot");
                        }
                    }
                    OP_WRITE => {
                        let slot = arg0 as usize;
                        let flags = arg1;
                        let data_len = arg2 as usize;
                        let mut payload = vec![0u8; data_len];
                        worker_ring.read_bytes(0, &mut payload);
                        let entry = &mut opfs.writables[slot];
                        let pos = offset as usize;
                        if entry.bytes.len() < pos + data_len {
                            entry.bytes.resize(pos + data_len, 0);
                        }
                        entry.bytes[pos..pos + data_len].copy_from_slice(&payload);
                        if flags & WRITE_TRUNCATE != 0 {
                            entry.bytes.truncate(pos + data_len);
                        }
                        entry.written = true;
                        ok(data_len, entry.bytes.len() as u64);
                    }
                    OP_APPEND => {
                        let slot = arg0 as usize;
                        let data_len = arg2 as usize;
                        let mut payload = vec![0u8; data_len];
                        worker_ring.read_bytes(0, &mut payload);
                        let entry = &mut opfs.writables[slot];
                        entry.bytes.extend_from_slice(&payload);
                        entry.written = true;
                        ok(data_len, entry.bytes.len() as u64);
                    }
                    OP_READ_WRITABLE => {
                        let slot = arg0 as usize;
                        let max_len = arg1 as usize;
                        let entry = &opfs.writables[slot];
                        if !entry.written {
                            err(STATUS_NOT_FOUND, "not written");
                        } else {
                            let start = (offset as usize).min(entry.bytes.len());
                            let end = (start + max_len).min(entry.bytes.len());
                            worker_ring.write_bytes(0, &entry.bytes[start..end]);
                            ok(end - start, entry.bytes.len() as u64);
                        }
                    }
                    OP_CLOSE_SAVES => {
                        opfs.snapshots.clear();
                        ok(0, 0);
                    }
                    OP_CLOSE => {
                        opfs.vfs_handles.clear();
                        opfs.snapshots.clear();
                        ok(0, 0);
                        closing = true;
                    }
                    _ => err(STATUS_INVALID, "unknown op"),
                }
                worker_ring.store(STATE, STATE_DONE);
                if closing {
                    return;
                }
            }
        });

        let client = IoRingCore::from_transport(AtomicTransport {
            ring,
            epoch: Instant::now(),
            worker: Some(worker),
        });
        client.inner.install_writables(wire_writables).unwrap();
        if let Some(tree) = initial_vfs {
            client.inner.install_vfs_tree(tree).unwrap();
        }
        if !saves.is_empty() {
            let files = client.inner.install_saves(saves);
            *client.inner.initial_saves.borrow_mut() = Some(files);
        }
        if let Some(segments) = initial_diag {
            *client.inner.initial_diag.borrow_mut() = Some((segments, 0));
            client.inner.diag_open.set(true);
        }
        client
    }

    #[test]
    fn conforms_to_vfs_contract_with_zero_metadata_wakes() {
        let mut opfs = MockOpfs::default();
        for (path, contents) in conformance::FILES {
            opfs.namespace
                .insert(format!("game/{path}"), contents.to_vec());
        }
        opfs.namespace.insert(
            format!("game/{}", conformance::BIG_PATH),
            conformance::big_contents(),
        );
        let ring = spawn_mock_worker(opfs, Some("game"), &[], Vec::new(), false);
        ring.set_measure_spin(true);

        assert!(ring.exists("a.txt"));
        assert!(!ring.exists("missing.txt"));
        assert_eq!(ring.file_len("a.txt"), Some(5));
        assert_eq!(ring.read_dir("").unwrap().len(), 3);
        let mut f = ring.open(conformance::BIG_PATH).unwrap();
        assert_eq!(f.size(), 256 * 64);
        assert_eq!(f.seek(SeekFrom::Start(512)).unwrap(), 512);
        drop(f);
        assert_eq!(ring.stats().wakes, 0);

        conformance::check(&ring).unwrap();
        assert!(ring.stats().wakes > 0);
        ring.close();
    }

    #[test]
    fn read_ahead_serves_sequential_and_nearby_seeks_in_one_wake_and_slices_large_reads() {
        let mut opfs = MockOpfs::default();
        let total = 600 * 1024 + 137;
        let expected: Vec<u8> = (0..total).map(|i| (i % 251) as u8).collect();
        opfs.namespace
            .insert("game/archive.db0".to_owned(), expected.clone());
        let ring = spawn_mock_worker(opfs, Some("game"), &[], Vec::new(), false);

        let mut file = ring.open("archive.db0").unwrap();
        let mut small = [0u8; 64];
        for i in 0..100 {
            file.read_exact(&mut small).unwrap();
            assert_eq!(&small[..], &expected[i * 64..(i + 1) * 64]);
        }
        let s = ring.stats();
        assert_eq!((s.reads, s.hits, s.wakes), (100, 99, 1));

        file.seek(SeekFrom::Start(16)).unwrap();
        file.read_exact(&mut small).unwrap();
        assert_eq!(&small[..], &expected[16..80]);
        file.seek(SeekFrom::Start(60 * 1024)).unwrap();
        file.read_exact(&mut small).unwrap();
        assert_eq!(&small[..], &expected[60 * 1024..60 * 1024 + 64]);
        assert_eq!(ring.stats().wakes, 1);
        assert_eq!(ring.stats().hits, 101);

        file.seek(SeekFrom::Start((READ_AHEAD_BYTES - 30) as u64))
            .unwrap();
        let mut cross = [0u8; 100];
        file.read_exact(&mut cross).unwrap();
        assert_eq!(
            &cross[..],
            &expected[READ_AHEAD_BYTES - 30..READ_AHEAD_BYTES + 70]
        );
        assert_eq!(ring.stats().wakes, 2);

        ring.reset_stats();
        let mut whole = vec![0u8; expected.len()];
        ring.open("archive.db0")
            .unwrap()
            .read_exact(&mut whole)
            .unwrap();
        assert_eq!(whole, expected);
        assert_eq!(ring.stats().wakes, 3);
        assert_eq!(read(&ring, "archive.db0").unwrap(), expected);
        ring.close();
    }

    #[test]
    fn retries_notify_when_initial_wake_is_missed() {
        let mut opfs = MockOpfs::default();
        opfs.namespace
            .insert("game/hello.txt".to_owned(), b"volya".to_vec());
        let ring = spawn_mock_worker(opfs, Some("game"), &[], Vec::new(), false);
        ring.set_measure_spin(true);

        let shared = Arc::clone(&ring.inner.transport.borrow().as_ref().unwrap().ring);
        while !shared.parked.load(Ordering::SeqCst) {
            thread::yield_now();
        }
        drop(shared.wake_lock.lock().unwrap());

        shared.drop_next_notify.store(true, Ordering::SeqCst);

        let bytes = read(&ring, "hello.txt").unwrap();
        assert_eq!(bytes, b"volya");
        let stats = ring.stats();
        assert!(stats.notify_retries >= 1, "{stats:?}");
        assert!(stats.spins >= u64::from(NOTIFY_RETRY_SPINS), "{stats:?}");
        ring.close();
    }

    #[test]
    fn synchronous_call_while_asynchronous_pending_panics_without_waking() {
        let mut opfs = MockOpfs::default();
        opfs.namespace
            .insert("game/hello.txt".to_owned(), b"volya".to_vec());
        let ring = spawn_mock_worker(opfs, Some("game"), &[], Vec::new(), false);

        ring.inner.async_ops.set(1);
        assert!(ring.is_async_busy());
        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = read(&ring, "hello.txt");
        }));
        assert!(panicked.is_err());
        let state = ring.inner.transport.borrow().as_ref().unwrap().load(STATE);
        assert_eq!(state, STATE_IDLE);

        ring.inner.async_ops.set(0);
        assert_eq!(read(&ring, "hello.txt").unwrap(), b"volya");
        ring.close();
    }

    #[test]
    fn encodes_offsets_past_four_gibibytes() {
        let opfs = MockOpfs {
            sparse_huge: true,
            ..MockOpfs::default()
        };
        let ring = spawn_mock_worker(opfs, None, &[], Vec::new(), false);
        let huge_size = 5_000_000_000u64;
        ring.inner.files.borrow_mut().insert(
            "huge.bin".to_owned(),
            FileMeta {
                id: 9999,
                size: huge_size,
            },
        );

        let offset = 4_500_000_123u64;
        let mut f = ring.open("huge.bin").unwrap();
        assert_eq!(f.seek(SeekFrom::Start(offset)).unwrap(), offset);
        let mut buf = [0u8; 32];
        f.read_exact(&mut buf).unwrap();
        for (i, &b) in buf.iter().enumerate() {
            assert_eq!(b, ((offset + i as u64) % 251) as u8);
        }
        ring.close();
    }

    #[test]
    fn synchronous_writables_snapshots_and_diagnostics_segments() {
        let mut opfs = MockOpfs::default();
        let mut sav = vec![0xFF, 0xFF, 0xFF, 0xFF, 5, 0, 0, 0];
        sav.extend((0..70_000).map(|i| (i % 199) as u8));
        opfs.snapshots.insert(1, sav.clone());
        let wire_saves = vec![WireSavedFile {
            path: "quicksave.sav".to_owned(),
            modified_ms: 1_700_000_000_000.0,
            year: 2026,
            month: 11,
            day: 29,
            hour: 6,
            minute: 30,
            head: sav[..8].to_vec(),
            snapshot_id: 1,
            size: sav.len() as u64,
        }];

        let ring = spawn_mock_worker(
            opfs,
            None,
            &["user.ltx", "logs/xray_player.log"],
            wire_saves,
            true,
        );

        // Fresh writable slot reports None before first write, then supports > 256 KiB write + truncate.
        assert_eq!(ring.read_writable("user.ltx").unwrap(), None);
        let large: Vec<u8> = (0..300_000).map(|i| (i % 253) as u8).collect();
        ring.write_writable("user.ltx", &large).unwrap();
        assert_eq!(ring.read_writable("user.ltx").unwrap(), Some(large));
        ring.write_writable("user.ltx", b"bind jump kSPACE\n")
            .unwrap();
        assert_eq!(
            ring.read_writable("user.ltx").unwrap().as_deref(),
            Some(&b"bind jump kSPACE\n"[..])
        );

        // Synchronous game log append.
        assert_eq!(
            ring.append_writable("logs/xray_player.log", b"* line 1\n")
                .unwrap(),
            9
        );
        assert_eq!(
            ring.append_writable("logs/xray_player.log", b"* line 2\n")
                .unwrap(),
            18
        );
        assert_eq!(
            ring.read_writable("logs/xray_player.log")
                .unwrap()
                .as_deref(),
            Some(&b"* line 1\n* line 2\n"[..])
        );

        // Saved-game snapshots (`SaveFiles::read`) and synchronous forgetting.
        let saves = ring.take_initial_saved_games().unwrap();
        assert_eq!(saves.files().len(), 1);
        assert_eq!(saves.files()[0].head, sav[..8]);
        assert_eq!(saves.read("quicksave.sav").unwrap().unwrap(), sav);
        ring.forget_saved_snapshot("quicksave.sav");
        assert!(saves.read("quicksave.sav").unwrap().is_err());
        ring.close_saved_games().unwrap();

        // Write-behind diagnostic log (`IoDiagStore`): zero synchronous ring wakes,
        // pre-sized 256 KiB disk segments with NUL sentinel across rotation and reopen,
        // and backward compatibility with legacy un-padded segments.
        ring.reset_stats();
        let (store, _) = ring.take_initial_diagnostics().unwrap();
        let mut log = Log::open(store).unwrap();
        let meta = "{\"ph\":\"M\",\"name\":\"process_name\",\"pid\":1,\"tid\":0,\"args\":{\"name\":\"test\"}}\n";
        for i in 0..15_000 {
            let line = format!(
                "{{\"ph\":\"i\",\"name\":\"ev {i:06}\",\"cat\":\"volya\",\"ts\":{i},\"pid\":1,\"tid\":1,\"s\":\"t\",\"args\":{{\"pad\":\"{}\"}}}}\n",
                "x".repeat(80)
            );
            log.append(&line, meta).unwrap();
        }
        let end_event = "{\"ph\":\"i\",\"name\":\"engine.end\",\"cat\":\"volya\",\"ts\":99999,\"pid\":1,\"tid\":1,\"s\":\"t\",\"args\":{\"reason\":\"page_closed\"}}\n";
        log.append(end_event, meta).unwrap();
        assert_eq!(ring.stats().wakes, 0, "diagnostics must not wake sync ring");
        assert_eq!(ring.stats().spins, 0, "diagnostics must not spin caller");
        let expected_trace = log.trace("", "{}").unwrap();
        assert!(expected_trace.contains("page_closed"), "{expected_trace}");
        drop(log);

        // Simulate reload: re-open from the pre-sized 256 KiB disk segments (which
        // retain stale tail bytes past each segment's NUL sentinel after rotation).
        let persisted_disk = ring
            .inner
            .transport
            .borrow()
            .as_ref()
            .unwrap()
            .ring
            .diag_disk
            .lock()
            .unwrap()
            .clone();
        ring.close();

        let reopened_ring = spawn_mock_worker(
            MockOpfs {
                diag: persisted_disk,
                ..MockOpfs::default()
            },
            None,
            &[],
            Vec::new(),
            true,
        );
        let (reopened_store, _) = reopened_ring.take_initial_diagnostics().unwrap();
        let mut reopened_log = Log::open(reopened_store).unwrap();
        assert_eq!(reopened_log.trace("", "{}").unwrap(), expected_trace);
        drop(reopened_log);
        reopened_ring.close();

        // Legacy un-padded segment (< 256 KiB without a NUL byte) upgrades cleanly on open.
        let mut legacy = MockOpfs::default();
        legacy.diag[0] =
            format!("volya-engine diagnostic log segment 1\n{meta}{end_event}").into_bytes();
        let legacy_ring = spawn_mock_worker(legacy, None, &[], Vec::new(), true);
        let (legacy_store, _) = legacy_ring.take_initial_diagnostics().unwrap();
        let mut legacy_log = Log::open(legacy_store).unwrap();
        let legacy_trace = legacy_log.trace("", "{}").unwrap();
        assert!(legacy_trace.contains("page_closed"), "{legacy_trace}");
        drop(legacy_log);
        legacy_ring.close();
    }
}
