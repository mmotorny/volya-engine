// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Time-sliced compressed session circular buffer (`#1311`;
//! `docs/architecture/diagnostics.md`).
//!
//! Packs each gameplay session's trace events and `xray_player.log` deltas into
//! uniform raw-DEFLATE-9 compressed [`volya_engine_formats::log_bundle`] chunks
//! persisted across two 256 KiB [`SegmentStore`] slots (`4` for sealed chunks,
//! `5` for the open chunk):
//!
//! - `chunks[0]` (the first ~160 KiB of the session: `process_name`,
//!   `thread_name`, `session` device/OS/GPU/installer/version, initial
//!   `settings` and `video mode`, and initial startup/level load in both logs)
//!   is never evicted.
//! - Whenever sealed chunks exceed [`MAX_KEEPALIVE_BUNDLE_BYTES`] (`62 KiB`),
//!   `chunks[1]` (the oldest middle chunk) is evicted atomically for both
//!   `performance-log.json` and `xray_player.log`, keeping both logs aligned to
//!   the exact same `[t_0, t_1] ∪ [t_k, t_end]` intervals.

use std::fmt::Write as _;
use std::io;

use volya_engine_formats::log_bundle::{
    MAX_CHUNK_COMPRESSED_BYTES, MAX_KEEPALIVE_BUNDLE_BYTES, assemble_chunked_bundle,
    encode_bounded_chunks, evict_middle_chunks_to_budget,
};

use crate::console::SessionLogDelta;

use super::{At, END, RecordedEnd, SEGMENT_BYTES, SegmentStore, Value, event_line};

/// [`SegmentStore`] index holding the active gameplay session's sealed
/// compressed chunks (`<= ~85 KiB` base64 ASCII, well within 256 KiB).
pub const SESSION_SEALED_SEGMENT: usize = 4;
/// [`SegmentStore`] index holding the active gameplay session's open (unsealed)
/// chunk lines, appended incrementally once per period.
pub const SESSION_OPEN_SEGMENT: usize = 5;
/// Total [`SegmentStore`] slots: `0..4` for [`super::Log`] (1 MiB raw trace)
/// plus `4..6` for [`SessionRing`].
pub const TOTAL_DIAG_SEGMENTS: usize = 6;
/// Raw byte threshold (`trace` JSON lines + `xray_player.log` bytes) at which
/// the open chunk is compressed and sealed (~160 KiB raw -> ~8–11 KiB compressed).
pub const CHUNK_SEAL_RAW_BYTES: usize = 160 * 1024;

/// Headroom reserved for `displayTimeUnit` and `otherData` when evicting middle
/// chunks mid-session; exact budget enforcement runs again in [`SessionRing::build_bundle`].
const SEALED_BUDGET_HEADROOM_BYTES: usize = 512;

const SEALED_HEADER_PREFIX: &str = "volya-engine session chunks v1 ";
const OPEN_HEADER_PREFIX: &str = "volya-engine session open v1 ";

#[derive(Clone, Debug)]
struct ActiveSession {
    pid: u32,
    cat: String,
    sealed_gen: u64,
    last_ts: f64,
    chunks: Vec<Vec<u8>>,
    xray_cleared_before_chunk: usize,
    has_xray_log: bool,
    has_app_log: bool,
    open_trace_lines: Vec<String>,
    open_trace_bytes: usize,
    open_xray_bytes: Vec<u8>,
    open_seg_len: u64,
}

/// Compressed circular session buffer backed by segments `4` and `5` of a
/// [`SegmentStore`].
#[derive(Clone, Debug, Default)]
pub struct SessionRing {
    active: Option<ActiveSession>,
}

impl SessionRing {
    /// Opens or recovers a persisted gameplay session from `store` segments
    /// [`SESSION_SEALED_SEGMENT`] and [`SESSION_OPEN_SEGMENT`]. Damaged or
    /// mismatched segments are repaired cleanly.
    pub fn open(store: &mut impl SegmentStore) -> io::Result<Self> {
        let sealed_len = store.len(SESSION_SEALED_SEGMENT)?;
        let open_len = store.len(SESSION_OPEN_SEGMENT)?;
        if sealed_len == 0 {
            if open_len > 0 {
                store.truncate(SESSION_OPEN_SEGMENT, 0)?;
                store.flush()?;
            }
            return Ok(Self { active: None });
        }
        if sealed_len > SEGMENT_BYTES {
            store.truncate(SESSION_SEALED_SEGMENT, 0)?;
            if open_len > 0 {
                store.truncate(SESSION_OPEN_SEGMENT, 0)?;
            }
            store.flush()?;
            return Ok(Self { active: None });
        }

        let mut sealed_buf = vec![0u8; sealed_len as usize];
        let n = store.read_at(SESSION_SEALED_SEGMENT, 0, &mut sealed_buf)?;
        sealed_buf.truncate(n);

        let Some(mut active) = parse_sealed_segment(&sealed_buf) else {
            store.truncate(SESSION_SEALED_SEGMENT, 0)?;
            if open_len > 0 {
                store.truncate(SESSION_OPEN_SEGMENT, 0)?;
            }
            store.flush()?;
            return Ok(Self { active: None });
        };

        let mut repaired = false;
        if open_len > 0 {
            if open_len > SEGMENT_BYTES {
                store.truncate(SESSION_OPEN_SEGMENT, 0)?;
                repaired = true;
            } else {
                let mut open_buf = vec![0u8; open_len as usize];
                let m = store.read_at(SESSION_OPEN_SEGMENT, 0, &mut open_buf)?;
                open_buf.truncate(m);
                let whole = open_buf
                    .iter()
                    .rposition(|&b| b == b'\n')
                    .map_or(0, |i| i + 1);
                if (whole as u64) < open_len {
                    store.truncate(SESSION_OPEN_SEGMENT, whole as u64)?;
                    open_buf.truncate(whole);
                    repaired = true;
                }
                if !replay_open_segment(&open_buf, &mut active) {
                    write_open_header(
                        store,
                        active.pid,
                        active.sealed_gen,
                        &mut active.open_seg_len,
                    )?;
                    repaired = true;
                }
            }
        }

        if repaired {
            store.flush()?;
        }
        Ok(Self {
            active: Some(active),
        })
    }

    /// Active or crash-recovered gameplay session `pid`, if any.
    pub fn pid(&self) -> Option<u32> {
        self.active.as_ref().map(|a| a.pid)
    }

    /// Whether the active gameplay session received incremental `console::Log`
    /// deltas from `App`.
    pub fn has_app_log(&self) -> bool {
        self.active.as_ref().is_some_and(|a| a.has_app_log)
    }

    /// Starts a fresh gameplay session `pid` (`cat`), clearing any previous
    /// session chunks in segments `4` and `5`.
    pub fn begin_session(
        &mut self,
        store: &mut impl SegmentStore,
        pid: u32,
        cat: &str,
    ) -> io::Result<()> {
        let mut active = ActiveSession {
            pid,
            cat: cat.to_owned(),
            sealed_gen: 1,
            last_ts: 0.0,
            chunks: Vec::new(),
            xray_cleared_before_chunk: 0,
            has_xray_log: false,
            has_app_log: false,
            open_trace_lines: Vec::new(),
            open_trace_bytes: 0,
            open_xray_bytes: Vec::new(),
            open_seg_len: 0,
        };
        write_sealed_segment(store, &active)?;
        write_open_header(
            store,
            active.pid,
            active.sealed_gen,
            &mut active.open_seg_len,
        )?;
        self.active = Some(active);
        store.flush()
    }

    /// Clears all persisted gameplay session state in segments `4` and `5`.
    pub fn clear(&mut self, store: &mut impl SegmentStore) -> io::Result<()> {
        self.active = None;
        let mut touched = false;
        for seg in [SESSION_SEALED_SEGMENT, SESSION_OPEN_SEGMENT] {
            if store.len(seg)? > 0 {
                store.truncate(seg, 0)?;
                touched = true;
            }
        }
        if touched {
            store.flush()?;
        }
        Ok(())
    }

    /// Appends trace JSON lines and/or incremental `xray_player.log` deltas to
    /// the active gameplay session (sealing and compressing a ~160 KiB chunk
    /// when full, and evicting `chunks[1]` if sealed chunks pass 62 KiB).
    /// No-op when no gameplay session is active.
    pub fn append(
        &mut self,
        store: &mut impl SegmentStore,
        trace_lines: &str,
        log_delta: Option<&SessionLogDelta>,
    ) -> io::Result<()> {
        let Some(active) = &mut self.active else {
            return Ok(());
        };

        let mut open_record = String::new();
        let mut sealed_dirty = false;

        for line in trace_lines.lines() {
            if !(line.starts_with('{') && line.ends_with('}')) {
                continue;
            }
            if !line_matches_session_pid(line, active.pid) {
                continue;
            }
            if let Some(ts) = extract_line_ts(line) {
                active.last_ts = active.last_ts.max(ts);
            }
            open_record.push_str("T\t");
            open_record.push_str(line);
            open_record.push('\n');
            active.open_trace_bytes += line.len() + 1;
            active.open_trace_lines.push(line.to_owned());
        }

        if let Some(delta) = log_delta {
            active.has_app_log = true;
            if delta.file_set_up {
                if !active.has_xray_log {
                    active.has_xray_log = true;
                    sealed_dirty = true;
                }
                open_record.push_str("F\n");
            }
            if delta.cleared {
                active.open_xray_bytes.clear();
                let new_cleared = active.chunks.len();
                if active.xray_cleared_before_chunk != new_cleared {
                    active.xray_cleared_before_chunk = new_cleared;
                    sealed_dirty = true;
                }
                active.has_xray_log = true;
                open_record.push_str("K\n");
            }
            if !delta.appended.is_empty() {
                active.has_xray_log = true;
                active.open_xray_bytes.extend_from_slice(&delta.appended);
                open_record.push_str("L\t");
                base64_encode_into(&delta.appended, &mut open_record);
                open_record.push('\n');
            }
        }

        if open_record.is_empty() && !sealed_dirty {
            return Ok(());
        }

        let open_raw = active.open_trace_bytes + active.open_xray_bytes.len();
        let would_overflow_open_seg =
            active.open_seg_len + (open_record.len() as u64) > SEGMENT_BYTES;

        if open_raw >= CHUNK_SEAL_RAW_BYTES || would_overflow_open_seg {
            seal_open_chunk(store, active)?;
            return store.flush();
        }

        if active.open_seg_len == 0 {
            write_open_header(
                store,
                active.pid,
                active.sealed_gen,
                &mut active.open_seg_len,
            )?;
        }
        if !open_record.is_empty() {
            store.write_at(
                SESSION_OPEN_SEGMENT,
                active.open_seg_len,
                open_record.as_bytes(),
            )?;
            active.open_seg_len += open_record.len() as u64;
        }
        if sealed_dirty {
            write_sealed_segment(store, active)?;
        }
        store.flush()
    }

    /// Appends a page-recorded [`RecordedEnd`] to the recovered gameplay
    /// session if `end.pid` matches and no event at or after `end.ts` was
    /// already stored.
    pub fn add_recorded_end(
        &mut self,
        store: &mut impl SegmentStore,
        end: &RecordedEnd,
    ) -> io::Result<bool> {
        let Some(active) = &self.active else {
            return Ok(false);
        };
        if active.pid != end.pid || active.last_ts >= end.ts {
            return Ok(false);
        }
        let at = At {
            cat: &end.cat,
            pid: end.pid,
            tid: end.tid,
        };
        let args = [
            ("reason", Value::Text(end.reason.clone())),
            ("message", Value::Text(end.message.clone())),
            ("recorded_by", Value::Text("page".into())),
        ];
        let mut line = event_line(at, 'i', END, end.ts, None, &args);
        line.push('\n');
        self.append(store, &line, None)?;
        Ok(true)
    }

    /// Builds the session's `<= 62 KiB` (`MAX_KEEPALIVE_BUNDLE_BYTES`)
    /// `LogBundle` without mutating persisted state (so interrupted uploads can
    /// safely retry before `clear_session_logs`). Returns `Ok(None)` when no
    /// gameplay session matches `target_pid`.
    pub fn build_bundle(
        &self,
        target_pid: Option<u32>,
        extra_trace: &str,
        extra_delta: Option<&SessionLogDelta>,
        fallback_game_log: Option<&[u8]>,
        other_data_json: &str,
    ) -> Result<Option<Vec<u8>>, String> {
        let Some(active) = &self.active else {
            return Ok(None);
        };
        if target_pid.is_some_and(|p| p != active.pid) {
            return Ok(None);
        }

        let mut working_chunks = active.chunks.clone();
        let mut cleared = active.xray_cleared_before_chunk;
        let mut has_xray = active.has_xray_log;

        let mut tail_trace: Vec<&str> =
            active.open_trace_lines.iter().map(String::as_str).collect();
        for line in extra_trace.lines() {
            if line.starts_with('{')
                && line.ends_with('}')
                && line_matches_session_pid(line, active.pid)
            {
                tail_trace.push(line);
            }
        }

        let mut tail_xray = active.open_xray_bytes.clone();
        let mut has_app_log = active.has_app_log;
        if let Some(delta) = extra_delta {
            has_app_log = true;
            if delta.file_set_up {
                has_xray = true;
            }
            if delta.cleared {
                tail_xray.clear();
                cleared = working_chunks.len();
                has_xray = true;
            }
            if !delta.appended.is_empty() {
                has_xray = true;
                tail_xray.extend_from_slice(&delta.appended);
            }
        }
        if !has_app_log && let Some(ext_bytes) = fallback_game_log {
            has_xray = true;
            tail_xray.extend_from_slice(ext_bytes);
        }

        if !tail_trace.is_empty() || !tail_xray.is_empty() {
            let tail_chunks =
                encode_bounded_chunks(&tail_xray, &tail_trace, MAX_CHUNK_COMPRESSED_BYTES)?;
            working_chunks.extend(tail_chunks);
        }

        if working_chunks.is_empty() && !has_xray {
            return Ok(None);
        }

        let (framed, _) = assemble_chunked_bundle(
            &working_chunks,
            cleared,
            has_xray,
            Some("ms"),
            Some(other_data_json),
            MAX_KEEPALIVE_BUNDLE_BYTES,
        )?;
        Ok(Some(framed))
    }
}

fn seal_open_chunk(store: &mut impl SegmentStore, active: &mut ActiveSession) -> io::Result<()> {
    if !active.open_trace_lines.is_empty() || !active.open_xray_bytes.is_empty() {
        let refs: Vec<&str> = active.open_trace_lines.iter().map(String::as_str).collect();
        let new_chunks =
            encode_bounded_chunks(&active.open_xray_bytes, &refs, MAX_CHUNK_COMPRESSED_BYTES)
                .map_err(io::Error::other)?;
        active.chunks.extend(new_chunks);
        evict_middle_chunks_to_budget(
            &mut active.chunks,
            &mut active.xray_cleared_before_chunk,
            active.has_xray_log,
            Some("ms"),
            None,
            MAX_KEEPALIVE_BUNDLE_BYTES.saturating_sub(SEALED_BUDGET_HEADROOM_BYTES),
        );
        active.open_trace_lines.clear();
        active.open_trace_bytes = 0;
        active.open_xray_bytes.clear();
    }
    active.sealed_gen = active.sealed_gen.wrapping_add(1).max(1);
    write_sealed_segment(store, active)?;
    write_open_header(
        store,
        active.pid,
        active.sealed_gen,
        &mut active.open_seg_len,
    )
}

fn write_sealed_segment(store: &mut impl SegmentStore, active: &ActiveSession) -> io::Result<()> {
    let approx_b64: usize = active.chunks.iter().map(|c| c.len() * 4 / 3 + 8).sum();
    let mut out = String::with_capacity(approx_b64 + 256);
    let _ = writeln!(
        out,
        "{SEALED_HEADER_PREFIX}{} {} {} {} {} {:016x}",
        active.pid,
        active.sealed_gen,
        active.xray_cleared_before_chunk,
        u8::from(active.has_xray_log),
        u8::from(active.has_app_log),
        active.last_ts.to_bits(),
    );
    out.push_str("C\t");
    out.push_str(&active.cat);
    out.push('\n');
    for chunk in &active.chunks {
        out.push_str("S\t");
        base64_encode_into(chunk, &mut out);
        out.push('\n');
    }
    if (out.len() as u64) > SEGMENT_BYTES {
        return Err(io::Error::other("sealed session ring exceeds segment size"));
    }
    store.truncate(SESSION_SEALED_SEGMENT, 0)?;
    store.write_at(SESSION_SEALED_SEGMENT, 0, out.as_bytes())
}

fn parse_sealed_segment(bytes: &[u8]) -> Option<ActiveSession> {
    let text = std::str::from_utf8(bytes).ok()?;
    let mut lines = text.lines();
    let head = lines.next()?.strip_prefix(SEALED_HEADER_PREFIX)?;
    let mut parts = head.split_whitespace();
    let pid = parts.next()?.parse::<u32>().ok()?;
    let sealed_gen = parts.next()?.parse::<u64>().ok()?;
    let xray_cleared_before_chunk = parts.next()?.parse::<usize>().ok()?;
    let has_xray_log = parts.next()? == "1";
    let has_app_log = parts.next()? == "1";
    let last_ts_bits = u64::from_str_radix(parts.next()?, 16).ok()?;
    if parts.next().is_some() {
        return None;
    }
    let last_ts = f64::from_bits(last_ts_bits);
    let last_ts = if last_ts.is_finite() { last_ts } else { 0.0 };

    let mut cat = String::new();
    let mut chunks = Vec::new();
    for line in lines {
        if let Some(c) = line.strip_prefix("C\t") {
            cat = c.to_owned();
        } else if let Some(b64) = line.strip_prefix("S\t") {
            chunks.push(base64_decode(b64)?);
        } else if !line.is_empty() {
            return None;
        }
    }

    Some(ActiveSession {
        pid,
        cat,
        sealed_gen,
        last_ts,
        xray_cleared_before_chunk: xray_cleared_before_chunk.min(chunks.len()),
        chunks,
        has_xray_log,
        has_app_log,
        open_trace_lines: Vec::new(),
        open_trace_bytes: 0,
        open_xray_bytes: Vec::new(),
        open_seg_len: 0,
    })
}

fn write_open_header(
    store: &mut impl SegmentStore,
    pid: u32,
    sealed_gen: u64,
    open_seg_len: &mut u64,
) -> io::Result<()> {
    let head = format!("{OPEN_HEADER_PREFIX}{pid} {sealed_gen}\n");
    store.truncate(SESSION_OPEN_SEGMENT, 0)?;
    store.write_at(SESSION_OPEN_SEGMENT, 0, head.as_bytes())?;
    *open_seg_len = head.len() as u64;
    Ok(())
}

fn replay_open_segment(bytes: &[u8], active: &mut ActiveSession) -> bool {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    let mut lines = text.lines();
    let Some(head) = lines
        .next()
        .and_then(|l| l.strip_prefix(OPEN_HEADER_PREFIX))
    else {
        return false;
    };
    let mut parts = head.split_whitespace();
    let Some(pid) = parts.next().and_then(|s| s.parse::<u32>().ok()) else {
        return false;
    };
    let Some(open_gen) = parts.next().and_then(|s| s.parse::<u64>().ok()) else {
        return false;
    };
    if parts.next().is_some() || pid != active.pid || open_gen != active.sealed_gen {
        return false;
    }

    for line in lines {
        if let Some(ev) = line.strip_prefix("T\t") {
            if ev.starts_with('{') && ev.ends_with('}') {
                if let Some(ts) = extract_line_ts(ev) {
                    active.last_ts = active.last_ts.max(ts);
                }
                active.open_trace_bytes += ev.len() + 1;
                active.open_trace_lines.push(ev.to_owned());
            }
        } else if line == "F" {
            active.has_app_log = true;
            active.has_xray_log = true;
        } else if line == "K" {
            active.has_app_log = true;
            active.has_xray_log = true;
            active.open_xray_bytes.clear();
            active.xray_cleared_before_chunk = active.chunks.len();
        } else if let Some(b64) = line.strip_prefix("L\t") {
            let Some(decoded) = base64_decode(b64) else {
                return false;
            };
            active.has_app_log = true;
            active.has_xray_log = true;
            active.open_xray_bytes.extend_from_slice(&decoded);
        } else if !line.is_empty() {
            return false;
        }
    }
    active.open_seg_len = bytes.len() as u64;
    true
}

fn line_matches_session_pid(line: &str, pid: u32) -> bool {
    let head = line.split(",\"args\":").next().unwrap_or(line);
    let needle = format!("\"pid\":{pid}");
    head.split(',')
        .any(|part| part.trim_start_matches('{').trim_end_matches('}') == needle)
}

fn extract_line_ts(line: &str) -> Option<f64> {
    let head = line.split(",\"args\":").next().unwrap_or(line);
    head.split_once(",\"ts\":")?
        .1
        .split([',', '}'])
        .next()?
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
}

const B64_ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64_encode_into(bytes: &[u8], out: &mut String) {
    out.reserve(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |acc, (i, &b)| acc | (u32::from(b) << (16 - 8 * i)));
        for i in 0..4 {
            out.push(if i <= chunk.len() {
                B64_ALPHABET[((n >> (18 - 6 * i)) & 63) as usize] as char
            } else {
                '='
            });
        }
    }
}

fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let b = s.as_bytes();
    if !b.len().is_multiple_of(4) {
        return None;
    }
    let val = |c: u8| -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some(u32::from(c - b'A')),
            b'a'..=b'z' => Some(u32::from(c - b'a' + 26)),
            b'0'..=b'9' => Some(u32::from(c - b'0' + 52)),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity(b.len() / 4 * 3);
    for group in b.as_chunks::<4>().0 {
        let pad = usize::from(group[3] == b'=') + usize::from(group[2] == b'=');
        if group[2] == b'=' && group[3] != b'=' {
            return None;
        }
        let v0 = val(group[0])?;
        let v1 = val(group[1])?;
        let v2 = if pad >= 2 { 0 } else { val(group[2])? };
        let v3 = if pad >= 1 { 0 } else { val(group[3])? };
        let triple = (v0 << 18) | (v1 << 12) | (v2 << 6) | v3;
        out.push((triple >> 16) as u8);
        if pad < 2 {
            out.push((triple >> 8) as u8);
        }
        if pad < 1 {
            out.push(triple as u8);
        }
    }
    Some(out)
}
