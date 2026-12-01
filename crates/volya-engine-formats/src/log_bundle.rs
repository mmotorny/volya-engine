// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Structural columnar Protobuf + raw DEFLATE-9 codec for in-flight session
//! log bundles and [`EncryptedLogEnvelope`] (#1303, #1311, #1317;
//! docs/architecture/diagnostics.md).
//!
//! Packs `xray_player.log` (byte-for-byte) and Chrome Trace Event Format
//! `performance-log.json` (losslessly reconstructed in original event order
//! using lexicographically sorted front-coded strings, GCD divisor extraction
//! on timestamps and scaled numeric columns, mixed int/float bitmaps, and
//! cross-column deduplication) into one DEFLATE-9 stream so gameplay sessions
//! stay well below Fetch's 64 KiB `keepalive` ceiling.

use std::collections::HashMap;

use prost::Message as _;
use serde_json::{Map, Number, Value};

/// Maximum serialized byte size of a keepalive-ready session `LogBundle`
/// (`62 KiB` = `63,488 B`, so adding the `<= 101 B` [`EncryptedLogEnvelope`]
/// Protobuf wrapper + AES-256-GCM tag stays strictly below `63 KiB` = `64,512 B`
/// and Fetch's `64 KiB` `keepalive` ceiling).
pub const MAX_KEEPALIVE_BUNDLE_BYTES: usize = 62 * 1024;
/// Maximum compressed byte size of a single [`LogChunk`] (`24 KiB`), ensuring
/// `chunks[0]` plus at least the newest tail chunk always fit inside
/// [`MAX_KEEPALIVE_BUNDLE_BYTES`].
pub const MAX_CHUNK_COMPRESSED_BYTES: usize = 24 * 1024;

/// Maximum inflated Protobuf size accepted by [`decode_bundle`] (16 MiB, over
/// ten times the 1 MiB trace + 256 KiB game log session caps).
const MAX_INFLATED_BYTES: usize = 16 * 1024 * 1024;
/// Maximum trace event count accepted when decoding an untrusted bundle.
const MAX_TRACE_EVENTS: usize = 500_000;
/// Maximum interned string count accepted when decoding `TraceBundle`.
const MAX_STRING_TABLE_ENTRIES: usize = 500_000;
/// Maximum number of chunks accepted when decoding a multi-chunk `LogBundle`.
const MAX_CHUNKS_PER_BUNDLE: usize = 4_096;
/// Streaming inflate chunk size.
const INFLATE_CHUNK_BYTES: usize = 32 * 1024;
/// Bound for scaled `i64` values (`2^52`, leaving room for `scale = 1000`
/// within IEEE-754 `f64`'s `2^53` exact-integer mantissa).
const MAX_SCALED_INT: f64 = (1_i64 << 52) as f64;

/// End-to-end encrypted Protobuf envelope (`#1317`;
/// `docs/architecture/diagnostics.md`) wrapping a compressed session `LogBundle`
/// with zero magic or manual version bytes.
#[derive(Clone, PartialEq, prost::Message)]
pub struct EncryptedLogEnvelope {
    #[prost(bytes = "vec", tag = "1")]
    pub p256_ephemeral_public_key: Vec<u8>,
    #[prost(bytes = "vec", tag = "2")]
    pub aes256_gcm_iv: Vec<u8>,
    #[prost(bytes = "vec", tag = "3")]
    pub ciphertext_and_tag: Vec<u8>,
}

/// Encodes an [`EncryptedLogEnvelope`] Protobuf message with `prost::Message`.
pub fn encode_envelope(envelope: &EncryptedLogEnvelope) -> Vec<u8> {
    envelope.encode_to_vec()
}

/// Decodes an [`EncryptedLogEnvelope`] Protobuf message with `prost::Message`.
pub fn decode_envelope(bytes: &[u8]) -> Result<EncryptedLogEnvelope, String> {
    EncryptedLogEnvelope::decode(bytes).map_err(|e| format!("envelope protobuf decode: {e}"))
}

/// Decoded contents of a session log bundle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnpackedBundle {
    pub xray_player_log: Option<Vec<u8>>,
    pub performance_log_json: Option<String>,
}

#[derive(Clone, PartialEq, prost::Message)]
struct LogBundle {
    /// Single-chunk `xray_player.log` payload (`#1303`; kept for backward compatibility).
    #[prost(bytes = "vec", optional, tag = "1")]
    xray_player_log: Option<Vec<u8>>,
    /// Single-chunk trace payload (`#1303`; kept for backward compatibility).
    #[prost(message, optional, tag = "2")]
    trace: Option<TraceBundle>,
    /// Uniform raw-DEFLATE-9 compressed [`LogChunk`]s (`#1311`):
    /// `[chunks[0], chunks[k], ..., chunks[N]]`, where `chunks[0]` is never
    /// evicted and middle chunks are evicted at index `1` when exceeding
    /// [`MAX_KEEPALIVE_BUNDLE_BYTES`].
    #[prost(bytes = "vec", repeated, tag = "3")]
    chunks: Vec<Vec<u8>>,
    /// Number of leading `chunks` whose `xray_player.log` bytes were cleared
    /// by `clear_log`.
    #[prost(uint32, tag = "4")]
    xray_cleared_before_chunk: u32,
    /// Whether `xray_player.log` is present in a multi-chunk bundle
    /// (distinguishing an empty `0`-byte log file after `set_up_file` /
    /// `clear_log` from `None`).
    #[prost(bool, tag = "5")]
    has_xray_player_log: bool,
    #[prost(string, optional, tag = "6")]
    display_time_unit: Option<String>,
    #[prost(string, optional, tag = "7")]
    other_data_json: Option<String>,
}

#[derive(Clone, PartialEq, prost::Message)]
struct LogChunk {
    #[prost(bytes = "vec", tag = "1")]
    xray_player_log: Vec<u8>,
    #[prost(message, optional, tag = "2")]
    trace: Option<TraceBundle>,
}

#[derive(Clone, PartialEq, prost::Message)]
struct TraceBundle {
    #[prost(string, optional, tag = "1")]
    display_time_unit: Option<String>,
    #[prost(string, optional, tag = "2")]
    other_data_json: Option<String>,
    #[prost(string, optional, tag = "3")]
    extra_top_fields_json: Option<String>,
    #[prost(bytes = "vec", tag = "4")]
    front_coded_strings: Vec<u8>,
    /// First-order deltas of table indices (`0..tables.len()`) in original
    /// `traceEvents` array order.
    #[prost(sint32, repeated, packed = "true", tag = "5")]
    delta_table_ids: Vec<i32>,
    #[prost(message, repeated, tag = "6")]
    tables: Vec<EventTable>,
}

#[derive(Clone, PartialEq, prost::Message)]
struct EventTable {
    #[prost(uint32, tag = "1")]
    row_count: u32,
    #[prost(uint32, tag = "2")]
    ph_id: u32,
    #[prost(uint32, tag = "3")]
    name_id: u32,
    #[prost(uint32, optional, tag = "4")]
    cat_id: Option<u32>,
    #[prost(sint64, tag = "5")]
    pid: i64,
    #[prost(sint64, tag = "6")]
    tid: i64,
    #[prost(uint32, optional, tag = "7")]
    scope_id: Option<u32>,
    #[prost(message, optional, tag = "8")]
    ts: Option<TimestampColumn>,
    #[prost(bool, tag = "9")]
    all_have_dur: bool,
    #[prost(bytes = "vec", tag = "10")]
    dur_present_bits: Vec<u8>,
    #[prost(message, optional, tag = "11")]
    dur: Option<NumericColumn>,
    #[prost(message, repeated, tag = "12")]
    columns: Vec<ArgColumn>,
    /// Rows that explicitly carried `"args": {}` (with zero keys).
    #[prost(uint32, repeated, packed = "true", tag = "13")]
    empty_args_rows: Vec<u32>,
    /// Rows with additional non-standard top-level event keys.
    #[prost(uint32, repeated, packed = "true", tag = "14")]
    extra_field_rows: Vec<u32>,
    #[prost(uint32, repeated, packed = "true", tag = "15")]
    extra_field_json_ids: Vec<u32>,
}

#[derive(Clone, PartialEq, prost::Message)]
struct TimestampColumn {
    #[prost(uint32, tag = "1")]
    gcd: u32,
    #[prost(sint64, repeated, packed = "true", tag = "2")]
    delta_of_delta_us: Vec<i64>,
    #[prost(uint32, repeated, packed = "true", tag = "3")]
    override_indices: Vec<u32>,
    #[prost(uint32, repeated, packed = "true", tag = "4")]
    override_json_ids: Vec<u32>,
}

#[derive(Clone, PartialEq, prost::Message)]
struct ArgColumn {
    #[prost(uint32, tag = "1")]
    key_id: u32,
    #[prost(bool, tag = "2")]
    all_present: bool,
    #[prost(bytes = "vec", tag = "3")]
    present_bits: Vec<u8>,
    #[prost(message, optional, tag = "4")]
    numeric: Option<NumericColumn>,
    #[prost(message, optional, tag = "5")]
    string: Option<StringColumn>,
    #[prost(message, optional, tag = "6")]
    boolean: Option<BoolColumn>,
    #[prost(message, optional, tag = "7")]
    json: Option<JsonColumn>,
    #[prost(uint32, optional, tag = "8")]
    same_as_col: Option<u32>,
}

#[derive(Clone, PartialEq, prost::Message)]
struct NumericColumn {
    /// `0`: exact integers (`scale = 1`, `Number::from(val)`).
    /// `1`: milli-scaled (`scale = 1000`, `int_bits` omitted; multiples of 1000
    ///      decode as JSON integers and non-multiples as `f64`).
    /// `2`: milli-scaled (`scale = 1000`) with explicit `int_bits` (`bit = 1`
    ///      decodes as integer `val / 1000`, `bit = 0` as `f64`).
    #[prost(uint32, tag = "1")]
    num_kind: u32,
    #[prost(uint32, tag = "2")]
    gcd: u32,
    #[prost(bytes = "vec", tag = "3")]
    int_bits: Vec<u8>,
    #[prost(sint64, repeated, packed = "true", tag = "4")]
    delta_values: Vec<i64>,
    #[prost(uint32, repeated, packed = "true", tag = "5")]
    override_indices: Vec<u32>,
    #[prost(uint32, repeated, packed = "true", tag = "6")]
    override_json_ids: Vec<u32>,
}

#[derive(Clone, PartialEq, prost::Message)]
struct StringColumn {
    #[prost(sint64, repeated, packed = "true", tag = "1")]
    delta_string_ids: Vec<i64>,
}

#[derive(Clone, PartialEq, prost::Message)]
struct BoolColumn {
    #[prost(bytes = "vec", tag = "1")]
    true_bits: Vec<u8>,
}

#[derive(Clone, PartialEq, prost::Message)]
struct JsonColumn {
    #[prost(sint64, repeated, packed = "true", tag = "1")]
    delta_json_ids: Vec<i64>,
}

#[derive(Default)]
struct StringInterner {
    strings: Vec<String>,
    by_str: HashMap<String, u32>,
}

impl StringInterner {
    fn intern(&mut self, s: &str) -> u32 {
        if let Some(&id) = self.by_str.get(s) {
            return id;
        }
        let id = self.strings.len() as u32;
        let owned = s.to_owned();
        self.strings.push(owned.clone());
        self.by_str.insert(owned, id);
        id
    }

    /// Sorts all interned strings lexicographically, returning `(front_coded_bytes, old_to_new_id)`.
    fn into_sorted_front_coded(self) -> (Vec<u8>, Vec<u32>) {
        let n = self.strings.len();
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by(|&a, &b| self.strings[a].cmp(&self.strings[b]));
        let mut remap = vec![0u32; n];
        let mut sorted_refs = Vec::with_capacity(n);
        for (sorted_idx, &old_idx) in order.iter().enumerate() {
            remap[old_idx] = sorted_idx as u32;
            sorted_refs.push(self.strings[old_idx].as_bytes());
        }
        (encode_front_coded(&sorted_refs), remap)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct TableKey {
    ph_id: u32,
    name_id: u32,
    cat_id: Option<u32>,
    pid: i64,
    tid: i64,
    scope_id: Option<u32>,
}

struct TableBuilder {
    key: TableKey,
    ts_numbers: Vec<Number>,
    durs: Vec<Option<Number>>,
    columns: Vec<ColumnBuilder>,
    col_by_key: HashMap<u32, usize>,
    empty_args_rows: Vec<u32>,
    extra_field_rows: Vec<u32>,
    extra_field_json_ids: Vec<u32>,
}

struct ColumnBuilder {
    key_id: u32,
    /// `(row_index, value)` for rows where this key was present.
    entries: Vec<(u32, Value)>,
}

/// Encodes `xray_player.log` bytes and/or `performance-log.json` text into a
/// structural columnar Protobuf message compressed with raw DEFLATE at level 9.
pub fn encode_bundle(
    xray_player_log: Option<&[u8]>,
    performance_log_json: Option<&str>,
) -> Result<Vec<u8>, String> {
    let trace = match performance_log_json {
        Some(json_text) => Some(encode_trace(json_text)?),
        None => None,
    };
    let bundle = LogBundle {
        xray_player_log: xray_player_log.map(<[u8]>::to_vec),
        trace,
        chunks: Vec::new(),
        xray_cleared_before_chunk: 0,
        has_xray_player_log: false,
        display_time_unit: None,
        other_data_json: None,
    };
    let proto_bytes = bundle.encode_to_vec();
    raw_deflate_level9(&proto_bytes)
}

/// Encodes one uniform chunk of `xray_player.log` bytes and self-contained JSON
/// trace event lines into a raw-DEFLATE-9 compressed [`LogChunk`] blob.
pub fn encode_chunk(xray_player_log: &[u8], trace_event_lines: &[&str]) -> Result<Vec<u8>, String> {
    let trace = if trace_event_lines.is_empty() {
        None
    } else {
        let mut events = Vec::with_capacity(trace_event_lines.len());
        for &line in trace_event_lines {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let val: Value = serde_json::from_str(trimmed)
                .map_err(|e| format!("invalid traceEvent line: {e}"))?;
            events.push(val);
        }
        Some(encode_trace_events(events, None, None, None)?)
    };
    let chunk = LogChunk {
        xray_player_log: xray_player_log.to_vec(),
        trace,
    };
    raw_deflate_level9(&chunk.encode_to_vec())
}

fn split_log_midpoint(bytes: &[u8]) -> usize {
    let mid = bytes.len() / 2;
    if let Some(rel) = bytes[mid..].iter().position(|&b| b == b'\n')
        && mid + rel + 1 < bytes.len()
    {
        return mid + rel + 1;
    }
    if let Some(pos) = bytes[..mid].iter().rposition(|&b| b == b'\n')
        && pos > 0
    {
        return pos + 1;
    }
    let mut cut = mid.max(1);
    while cut < bytes.len() && cut - mid < 3 && (bytes[cut] & 0b1100_0000) == 0b1000_0000 {
        cut += 1;
    }
    cut.min(bytes.len() - 1).max(1)
}

/// Encodes `(xray_player_log, trace_event_lines)` into one or more uniform
/// compressed [`LogChunk`] blobs, recursively halving whenever a single chunk
/// exceeds `max_chunk_compressed_bytes` so `chunks[0]` + `chunks[last]` always
/// fit within [`MAX_KEEPALIVE_BUNDLE_BYTES`].
pub fn encode_bounded_chunks(
    xray_player_log: &[u8],
    trace_event_lines: &[&str],
    max_chunk_compressed_bytes: usize,
) -> Result<Vec<Vec<u8>>, String> {
    if xray_player_log.is_empty() && trace_event_lines.is_empty() {
        return Ok(Vec::new());
    }
    let compressed = encode_chunk(xray_player_log, trace_event_lines)?;
    if compressed.len() <= max_chunk_compressed_bytes {
        return Ok(vec![compressed]);
    }
    let can_split_events = trace_event_lines.len() >= 2;
    let can_split_log = xray_player_log.len() >= 256;
    if !can_split_events && !can_split_log {
        return Ok(vec![compressed]);
    }
    let (ev_left, ev_right) = if can_split_events {
        trace_event_lines.split_at(trace_event_lines.len() / 2)
    } else {
        (trace_event_lines, &[][..])
    };
    let (log_left, log_right) = if can_split_log {
        xray_player_log.split_at(split_log_midpoint(xray_player_log))
    } else if can_split_events {
        (&[][..], xray_player_log)
    } else {
        (xray_player_log, &[][..])
    };
    let mut out = encode_bounded_chunks(log_left, ev_left, max_chunk_compressed_bytes)?;
    out.extend(encode_bounded_chunks(
        log_right,
        ev_right,
        max_chunk_compressed_bytes,
    )?);
    Ok(out)
}

/// Exact byte length of [`raw_deflate_stored`] over `raw_len` uncompressed bytes.
pub fn stored_deflate_len(raw_len: usize) -> usize {
    let blocks = if raw_len == 0 {
        1
    } else {
        raw_len.div_ceil(65_535)
    };
    raw_len + blocks * 5
}

fn raw_deflate_stored(bytes: &[u8]) -> Vec<u8> {
    if bytes.is_empty() {
        return vec![0x01, 0x00, 0x00, 0xff, 0xff];
    }
    let chunks = bytes.len().div_ceil(65_535);
    let mut out = Vec::with_capacity(bytes.len() + chunks * 5);
    for (i, chunk) in bytes.chunks(65_535).enumerate() {
        let is_last = i + 1 == chunks;
        out.push(u8::from(is_last));
        let len = chunk.len() as u16;
        let nlen = !len;
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&nlen.to_le_bytes());
        out.extend_from_slice(chunk);
    }
    out
}

fn proto_varint_len(mut n: usize) -> usize {
    let mut len = 1usize;
    while n >= 0x80 {
        len += 1;
        n >>= 7;
    }
    len
}

fn proto_bytes_field_len(bytes_len: usize) -> usize {
    // Tags 3, 6, 7 all fit in a 1-byte field key (`(tag << 3) | 2 < 128`).
    1 + proto_varint_len(bytes_len) + bytes_len
}

/// Computes the exact serialized byte size (including outer RFC 1951 stored
/// DEFLATE framing) of a multi-chunk `LogBundle` without cloning chunks.
pub fn chunked_bundle_len(
    chunks: &[Vec<u8>],
    xray_cleared_before_chunk: u32,
    has_xray_player_log: bool,
    display_time_unit: Option<&str>,
    other_data_json: Option<&str>,
) -> usize {
    let mut proto_len = 0usize;
    for c in chunks {
        proto_len += proto_bytes_field_len(c.len());
    }
    if xray_cleared_before_chunk != 0 {
        proto_len += 1 + proto_varint_len(xray_cleared_before_chunk as usize);
    }
    if has_xray_player_log {
        proto_len += 2;
    }
    if let Some(u) = display_time_unit {
        proto_len += proto_bytes_field_len(u.len());
    }
    if let Some(o) = other_data_json {
        proto_len += proto_bytes_field_len(o.len());
    }
    stored_deflate_len(proto_len)
}

/// Evicts middle chunks at index `1` (`chunks[0]` is never evicted!) from
/// `chunks` in place until [`chunked_bundle_len`] fits within `max_bundle_bytes`,
/// updating `xray_cleared_before_chunk` accordingly. Returns the number of
/// evicted middle chunks.
pub fn evict_middle_chunks_to_budget(
    chunks: &mut Vec<Vec<u8>>,
    xray_cleared_before_chunk: &mut usize,
    has_xray_player_log: bool,
    display_time_unit: Option<&str>,
    other_data_json: Option<&str>,
    max_bundle_bytes: usize,
) -> usize {
    let mut evicted = 0usize;
    while chunks.len() >= 2
        && chunked_bundle_len(
            chunks,
            *xray_cleared_before_chunk as u32,
            has_xray_player_log,
            display_time_unit,
            other_data_json,
        ) > max_bundle_bytes
    {
        chunks.remove(1);
        if *xray_cleared_before_chunk > 1 {
            *xray_cleared_before_chunk -= 1;
        }
        evicted += 1;
    }
    evicted
}

/// Assembles uniform pre-compressed `chunks` into a valid raw-DEFLATE
/// `LogBundle` strictly `<= max_bundle_bytes` (`MAX_KEEPALIVE_BUNDLE_BYTES`),
/// never evicting `chunks[0]` and evicting `chunks[1]` (the oldest middle
/// chunk) as needed. Returns `(bundle_bytes, evicted_middle_chunks)`.
pub fn assemble_chunked_bundle(
    chunks: &[Vec<u8>],
    xray_cleared_before_chunk: usize,
    has_xray_player_log: bool,
    display_time_unit: Option<&str>,
    other_data_json: Option<&str>,
    max_bundle_bytes: usize,
) -> Result<(Vec<u8>, usize), String> {
    let mut kept = chunks.to_vec();
    let mut cleared = xray_cleared_before_chunk;
    let evicted = evict_middle_chunks_to_budget(
        &mut kept,
        &mut cleared,
        has_xray_player_log,
        display_time_unit,
        other_data_json,
        max_bundle_bytes,
    );
    let total = chunked_bundle_len(
        &kept,
        cleared as u32,
        has_xray_player_log,
        display_time_unit,
        other_data_json,
    );
    if total > max_bundle_bytes {
        return Err(format!(
            "chunk[0] alone ({total} bytes) exceeds {max_bundle_bytes}-byte bundle budget"
        ));
    }
    let bundle = LogBundle {
        xray_player_log: None,
        trace: None,
        chunks: kept,
        xray_cleared_before_chunk: cleared as u32,
        has_xray_player_log,
        display_time_unit: display_time_unit.map(str::to_owned),
        other_data_json: other_data_json.map(str::to_owned),
    };
    let proto = bundle.encode_to_vec();
    let framed = raw_deflate_stored(&proto);
    debug_assert_eq!(framed.len(), total);
    Ok((framed, evicted))
}

/// Encodes `xray_player.log` and/or `performance-log.json` into a bundle
/// guaranteed `<= MAX_KEEPALIVE_BUNDLE_BYTES`: uses [`encode_bundle`] directly
/// when it fits, or splits into uniform chunks (`chunks[0]` immutable, middle
/// chunks evicted at index `1`) when oversized.
pub fn encode_capped_bundle(
    xray_player_log: Option<&[u8]>,
    performance_log_json: Option<&str>,
) -> Result<Vec<u8>, String> {
    if let Ok(mono) = encode_bundle(xray_player_log, performance_log_json)
        && mono.len() <= MAX_KEEPALIVE_BUNDLE_BYTES
    {
        return Ok(mono);
    }

    let has_xray = xray_player_log.is_some();
    let mut event_lines: Vec<String> = Vec::new();
    let mut display_time_unit: Option<String> = None;
    let mut other_data_json: Option<String> = None;

    if let Some(json_text) = performance_log_json {
        let root: Value =
            serde_json::from_str(json_text).map_err(|e| format!("invalid trace JSON: {e}"))?;
        let Value::Object(mut top) = root else {
            return Err("trace JSON root must be an object".into());
        };
        let Some(Value::Array(events)) = top.remove("traceEvents") else {
            return Err("trace JSON missing traceEvents array".into());
        };
        if let Some(Value::String(u)) = top.remove("displayTimeUnit") {
            display_time_unit = Some(u);
        }
        if let Some(o) = top.remove("otherData") {
            other_data_json = Some(serde_json::to_string(&o).map_err(|e| e.to_string())?);
        }
        event_lines.reserve(events.len());
        for ev in events {
            event_lines.push(serde_json::to_string(&ev).map_err(|e| e.to_string())?);
        }
    }

    let refs: Vec<&str> = event_lines.iter().map(String::as_str).collect();
    // Use ~12 KiB target per chunk when slicing a pre-built session so chunk[0]
    // takes ~10–12 KiB and 4–5 tail chunks fit inside 62 KiB.
    let chunks = encode_bounded_chunks(xray_player_log.unwrap_or(&[]), &refs, 12 * 1024)?;
    let (framed, _) = assemble_chunked_bundle(
        &chunks,
        0,
        has_xray,
        display_time_unit.as_deref(),
        other_data_json.as_deref(),
        MAX_KEEPALIVE_BUNDLE_BYTES,
    )?;
    Ok(framed)
}

/// Inflates and decodes a single-chunk or multi-chunk bundle produced by
/// [`encode_bundle`], [`encode_capped_bundle`], or [`assemble_chunked_bundle`].
pub fn decode_bundle(compressed: &[u8]) -> Result<UnpackedBundle, String> {
    let proto_bytes = raw_inflate_bounded(compressed, MAX_INFLATED_BYTES)?;
    let bundle =
        LogBundle::decode(proto_bytes.as_slice()).map_err(|e| format!("protobuf decode: {e}"))?;

    let is_chunked = !bundle.chunks.is_empty()
        || bundle.has_xray_player_log
        || bundle.display_time_unit.is_some()
        || bundle.other_data_json.is_some();

    if !is_chunked {
        let performance_log_json = match &bundle.trace {
            Some(tb) => Some(decode_trace(tb)?),
            None => None,
        };
        return Ok(UnpackedBundle {
            xray_player_log: bundle.xray_player_log,
            performance_log_json,
        });
    }

    if bundle.chunks.len() > MAX_CHUNKS_PER_BUNDLE {
        return Err(format!(
            "multi-chunk bundle exceeds {MAX_CHUNKS_PER_BUNDLE} chunks"
        ));
    }

    let mut remaining_bytes = MAX_INFLATED_BYTES.saturating_sub(proto_bytes.len());
    let mut total_events = 0usize;
    let mut events_json: Vec<String> = Vec::new();
    let mut has_trace = bundle.display_time_unit.is_some() || bundle.other_data_json.is_some();
    let mut xray_out: Vec<u8> = Vec::new();

    let cleared_before = bundle.xray_cleared_before_chunk as usize;
    for (idx, chunk_compressed) in bundle.chunks.iter().enumerate() {
        let inflated = raw_inflate_bounded(chunk_compressed, remaining_bytes)?;
        remaining_bytes = remaining_bytes.saturating_sub(inflated.len());
        let chunk = LogChunk::decode(inflated.as_slice())
            .map_err(|e| format!("chunk {idx} decode: {e}"))?;
        if idx >= cleared_before && !chunk.xray_player_log.is_empty() {
            if xray_out.len() + chunk.xray_player_log.len() > MAX_INFLATED_BYTES {
                return Err(format!(
                    "reconstructed xray_player.log exceeds {MAX_INFLATED_BYTES} bytes"
                ));
            }
            xray_out.extend_from_slice(&chunk.xray_player_log);
        }
        if let Some(tb) = &chunk.trace {
            has_trace = true;
            decode_trace_events_into(tb, &mut events_json, &mut total_events)?;
        }
    }

    let performance_log_json = if has_trace {
        Some(format_trace_document(
            &events_json,
            bundle.display_time_unit.as_deref(),
            bundle.other_data_json.as_deref(),
            None,
        )?)
    } else {
        None
    };

    let xray_player_log = if bundle.has_xray_player_log || !xray_out.is_empty() {
        Some(xray_out)
    } else {
        None
    };

    Ok(UnpackedBundle {
        xray_player_log,
        performance_log_json,
    })
}

fn push_varint(out: &mut Vec<u8>, mut n: usize) {
    while n >= 0x80 {
        out.push((n as u8) | 0x80);
        n >>= 7;
    }
    out.push(n as u8);
}

fn read_varint(buf: &[u8], pos: &mut usize) -> Result<usize, String> {
    let mut val = 0u64;
    let mut shift = 0u32;
    loop {
        if *pos >= buf.len() {
            return Err("truncated varint in front-coded string table".into());
        }
        let b = buf[*pos];
        *pos += 1;
        let low = u64::from(b & 0x7f);
        if shift >= 64 || (shift == 63 && low > 1) {
            return Err("varint overflow in front-coded string table".into());
        }
        val |= low << shift;
        if b & 0x80 == 0 {
            return usize::try_from(val).map_err(|_| "varint exceeds usize".into());
        }
        shift += 7;
    }
}

fn encode_front_coded(items: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::new();
    push_varint(&mut out, items.len());
    let mut prev: &[u8] = &[];
    for &bytes in items {
        let lcp = prev
            .iter()
            .zip(bytes.iter())
            .take(usize::from(u8::MAX))
            .take_while(|(a, b)| a == b)
            .count();
        out.push(lcp as u8);
        push_varint(&mut out, bytes.len() - lcp);
        out.extend_from_slice(&bytes[lcp..]);
        prev = bytes;
    }
    out
}

fn decode_front_coded_strings(
    buf: &[u8],
    max_items: usize,
    max_total_bytes: usize,
) -> Result<Vec<String>, String> {
    let mut pos = 0usize;
    let count = read_varint(buf, &mut pos)?;
    if count > max_items {
        return Err(format!(
            "front-coded string table exceeds {max_items} entries"
        ));
    }
    let mut out: Vec<String> = Vec::with_capacity(count.min(4096));
    let mut total_bytes = 0usize;
    for _ in 0..count {
        if pos >= buf.len() {
            return Err("truncated lcp byte in front-coded string table".into());
        }
        let lcp = usize::from(buf[pos]);
        pos += 1;
        let prev_len = out.last().map_or(0, String::len);
        if lcp > prev_len {
            return Err("front-coded lcp exceeds previous string length".into());
        }
        let suffix_len = read_varint(buf, &mut pos)?;
        if buf.len() - pos < suffix_len {
            return Err("truncated suffix in front-coded string table".into());
        }
        let item_len = lcp
            .checked_add(suffix_len)
            .ok_or_else(|| "front-coded string length overflow".to_owned())?;
        total_bytes = total_bytes
            .checked_add(item_len)
            .ok_or_else(|| "front-coded total string bytes overflow".to_owned())?;
        if total_bytes > max_total_bytes {
            return Err(format!(
                "front-coded string table exceeds {max_total_bytes} total bytes"
            ));
        }
        let mut item = Vec::with_capacity(item_len);
        if lcp > 0
            && let Some(prev) = out.last()
        {
            item.extend_from_slice(&prev.as_bytes()[..lcp]);
        }
        item.extend_from_slice(&buf[pos..pos + suffix_len]);
        pos += suffix_len;
        let s =
            String::from_utf8(item).map_err(|e| format!("invalid UTF-8 in string table: {e}"))?;
        out.push(s);
    }
    if pos != buf.len() {
        return Err("trailing bytes in front-coded string table".into());
    }
    Ok(out)
}

fn gcd_u64(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}

/// Computes a non-zero `u32` common divisor across `values` (`1` when empty or all zero).
fn compute_gcd_u32(values: impl IntoIterator<Item = i64>) -> u32 {
    let mut g = 0u64;
    for v in values {
        g = gcd_u64(g, v.unsigned_abs());
        if g == 1 {
            return 1;
        }
    }
    if g == 0 {
        return 1;
    }
    if let Ok(g32) = u32::try_from(g) {
        g32
    } else {
        // `gcd_u64(g, 1_000_000_000)` divides `g` (and therefore every value)
        // and is guaranteed `<= 1_000_000_000 <= u32::MAX`.
        (gcd_u64(g, 1_000_000_000) as u32).max(1)
    }
}

fn raw_deflate_level9(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut deflate = zlib_rs::Deflate::new(9, false, 15);
    let mut out = vec![0u8; bytes.len() + (bytes.len() >> 3) + 64];
    let mut in_pos = 0usize;
    loop {
        let out_pos = deflate.total_out() as usize;
        if out_pos == out.len() {
            out.resize(out.len() * 2 + 64, 0);
        }
        let flush = if in_pos == bytes.len() {
            zlib_rs::DeflateFlush::Finish
        } else {
            zlib_rs::DeflateFlush::NoFlush
        };
        let prev_in = deflate.total_in() as usize;
        let status = deflate
            .compress(&bytes[in_pos..], &mut out[out_pos..], flush)
            .map_err(|e| format!("deflate failed: {e:?}"))?;
        in_pos += (deflate.total_in() as usize) - prev_in;
        if status == zlib_rs::Status::StreamEnd {
            out.truncate(deflate.total_out() as usize);
            return Ok(out);
        }
    }
}

fn raw_inflate_bounded(compressed: &[u8], max_bytes: usize) -> Result<Vec<u8>, String> {
    if compressed.is_empty() {
        return Err("empty compressed bundle".into());
    }
    let mut inflate = zlib_rs::Inflate::new(false, 15);
    let mut out = Vec::with_capacity(compressed.len().saturating_mul(4).min(max_bytes));
    let mut chunk = vec![0u8; INFLATE_CHUNK_BYTES];
    let mut in_pos = 0usize;
    loop {
        let prev_in = inflate.total_in() as usize;
        let prev_out = inflate.total_out() as usize;
        let status = inflate
            .decompress(
                &compressed[in_pos..],
                &mut chunk,
                zlib_rs::InflateFlush::NoFlush,
            )
            .map_err(|e| format!("inflate failed: {e:?}"))?;
        let used = (inflate.total_in() as usize) - prev_in;
        let made = (inflate.total_out() as usize) - prev_out;
        in_pos += used;
        if out.len() + made > max_bytes {
            return Err(format!("inflated bundle exceeds {max_bytes} bytes"));
        }
        out.extend_from_slice(&chunk[..made]);
        match status {
            zlib_rs::Status::StreamEnd => {
                if in_pos != compressed.len() {
                    return Err("trailing bytes after deflate stream".into());
                }
                return Ok(out);
            }
            _ if used == 0 && made == 0 => {
                return Err("truncated deflate stream".into());
            }
            _ => {}
        }
    }
}

fn encode_trace(json_text: &str) -> Result<TraceBundle, String> {
    let root: Value =
        serde_json::from_str(json_text).map_err(|e| format!("invalid trace JSON: {e}"))?;
    let Value::Object(mut top) = root else {
        return Err("trace JSON root must be an object".into());
    };

    let events_val = top
        .remove("traceEvents")
        .ok_or_else(|| "trace JSON missing traceEvents".to_owned())?;
    let Value::Array(events) = events_val else {
        return Err("traceEvents must be an array".into());
    };
    if events.len() > MAX_TRACE_EVENTS {
        return Err(format!("traceEvents exceeds {MAX_TRACE_EVENTS} events"));
    }

    let display_time_unit = match top.remove("displayTimeUnit") {
        Some(Value::String(s)) => Some(s),
        Some(other) => {
            top.insert("displayTimeUnit".into(), other);
            None
        }
        None => None,
    };
    let other_data_json = match top.remove("otherData") {
        Some(v) => Some(serde_json::to_string(&v).map_err(|e| e.to_string())?),
        None => None,
    };
    let extra_top_fields_json = if top.is_empty() {
        None
    } else {
        Some(serde_json::to_string(&top).map_err(|e| e.to_string())?)
    };

    encode_trace_events(
        events,
        display_time_unit,
        other_data_json,
        extra_top_fields_json,
    )
}

fn encode_trace_events(
    events: Vec<Value>,
    display_time_unit: Option<String>,
    other_data_json: Option<String>,
    extra_top_fields_json: Option<String>,
) -> Result<TraceBundle, String> {
    if events.len() > MAX_TRACE_EVENTS {
        return Err(format!("traceEvents exceeds {MAX_TRACE_EVENTS} events"));
    }

    let mut interner = StringInterner::default();
    let mut tables: Vec<TableBuilder> = Vec::new();
    let mut table_by_key: HashMap<TableKey, usize> = HashMap::new();
    let mut delta_table_ids = Vec::with_capacity(events.len());
    let mut prev_table_id = 0i32;

    for event in events {
        let Value::Object(mut obj) = event else {
            return Err("each traceEvent must be an object".into());
        };
        let ph = take_required_str(&mut obj, "ph")?;
        let name = take_required_str(&mut obj, "name")?;
        let cat = take_optional_str(&mut obj, "cat")?;
        let pid = take_required_i64(&mut obj, "pid")?;
        let tid = take_required_i64(&mut obj, "tid")?;
        let scope = take_optional_str(&mut obj, "s")?;
        let ts = match obj.remove("ts") {
            Some(Value::Number(n)) => n,
            _ => return Err("traceEvent missing numeric ts".into()),
        };
        let dur = match obj.remove("dur") {
            Some(Value::Number(n)) => Some(n),
            Some(other) => {
                obj.insert("dur".into(), other);
                None
            }
            None => None,
        };
        let args = match obj.remove("args") {
            Some(Value::Object(map)) => Some(map),
            Some(other) => {
                obj.insert("args".into(), other);
                None
            }
            None => None,
        };

        let key = TableKey {
            ph_id: interner.intern(&ph),
            name_id: interner.intern(&name),
            cat_id: cat.as_deref().map(|c| interner.intern(c)),
            pid,
            tid,
            scope_id: scope.as_deref().map(|s| interner.intern(s)),
        };
        let table_idx = match table_by_key.get(&key) {
            Some(&idx) => idx,
            None => {
                let idx = tables.len();
                tables.push(TableBuilder {
                    key,
                    ts_numbers: Vec::new(),
                    durs: Vec::new(),
                    columns: Vec::new(),
                    col_by_key: HashMap::new(),
                    empty_args_rows: Vec::new(),
                    extra_field_rows: Vec::new(),
                    extra_field_json_ids: Vec::new(),
                });
                table_by_key.insert(key, idx);
                idx
            }
        };

        let tid_i32 = i32::try_from(table_idx).map_err(|_| "too many event tables")?;
        delta_table_ids.push(tid_i32 - prev_table_id);
        prev_table_id = tid_i32;

        let builder = &mut tables[table_idx];
        let row = builder.ts_numbers.len() as u32;
        builder.ts_numbers.push(ts);
        builder.durs.push(dur);

        if let Some(args_map) = args {
            if args_map.is_empty() {
                builder.empty_args_rows.push(row);
            } else {
                for (arg_key, arg_val) in args_map {
                    let arg_key_id = interner.intern(&arg_key);
                    let col_idx = match builder.col_by_key.get(&arg_key_id) {
                        Some(&idx) => idx,
                        None => {
                            let idx = builder.columns.len();
                            builder.columns.push(ColumnBuilder {
                                key_id: arg_key_id,
                                entries: Vec::new(),
                            });
                            builder.col_by_key.insert(arg_key_id, idx);
                            idx
                        }
                    };
                    builder.columns[col_idx].entries.push((row, arg_val));
                }
            }
        }

        if !obj.is_empty() {
            let extra_json = serde_json::to_string(&obj).map_err(|e| e.to_string())?;
            builder.extra_field_rows.push(row);
            builder
                .extra_field_json_ids
                .push(interner.intern(&extra_json));
        }
    }

    let mut encoded_tables: Vec<EventTable> = tables
        .into_iter()
        .map(|b| finish_table(b, &mut interner))
        .collect();

    let (front_coded_strings, remap) = interner.into_sorted_front_coded();
    for table in &mut encoded_tables {
        remap_and_dedup_table(table, &remap);
    }

    Ok(TraceBundle {
        display_time_unit,
        other_data_json,
        extra_top_fields_json,
        front_coded_strings,
        delta_table_ids,
        tables: encoded_tables,
    })
}

fn remap_delta_ids(deltas: &mut [i64], remap: &[u32]) {
    let mut old_cur = 0i64;
    let mut new_prev = 0i64;
    for d in deltas {
        old_cur += *d;
        let new_id = i64::from(remap[old_cur as usize]);
        *d = new_id - new_prev;
        new_prev = new_id;
    }
}

fn remap_and_dedup_table(table: &mut EventTable, remap: &[u32]) {
    table.ph_id = remap[table.ph_id as usize];
    table.name_id = remap[table.name_id as usize];
    table.cat_id = table.cat_id.map(|id| remap[id as usize]);
    table.scope_id = table.scope_id.map(|id| remap[id as usize]);
    if let Some(ts) = &mut table.ts {
        for id in &mut ts.override_json_ids {
            *id = remap[*id as usize];
        }
    }
    if let Some(dur) = &mut table.dur {
        for id in &mut dur.override_json_ids {
            *id = remap[*id as usize];
        }
    }
    for id in &mut table.extra_field_json_ids {
        *id = remap[*id as usize];
    }
    for col in &mut table.columns {
        col.key_id = remap[col.key_id as usize];
        if let Some(num) = &mut col.numeric {
            for id in &mut num.override_json_ids {
                *id = remap[*id as usize];
            }
        }
        if let Some(sc) = &mut col.string {
            remap_delta_ids(&mut sc.delta_string_ids, remap);
        }
        if let Some(jc) = &mut col.json {
            remap_delta_ids(&mut jc.delta_json_ids, remap);
        }
    }

    for col_idx in 1..table.columns.len() {
        let mut match_idx = None;
        for prev_idx in 0..col_idx {
            let prev = &table.columns[prev_idx];
            let cur = &table.columns[col_idx];
            if prev.same_as_col.is_none()
                && prev.all_present == cur.all_present
                && prev.present_bits == cur.present_bits
                && prev.numeric == cur.numeric
                && prev.string == cur.string
                && prev.boolean == cur.boolean
                && prev.json == cur.json
            {
                match_idx = Some(prev_idx as u32);
                break;
            }
        }
        if let Some(prev_col) = match_idx {
            let key_id = table.columns[col_idx].key_id;
            table.columns[col_idx] = ArgColumn {
                key_id,
                all_present: false,
                present_bits: Vec::new(),
                numeric: None,
                string: None,
                boolean: None,
                json: None,
                same_as_col: Some(prev_col),
            };
        }
    }
}

fn take_required_str(obj: &mut Map<String, Value>, key: &str) -> Result<String, String> {
    match obj.remove(key) {
        Some(Value::String(s)) => Ok(s),
        _ => Err(format!("traceEvent missing string field {key:?}")),
    }
}

fn take_optional_str(obj: &mut Map<String, Value>, key: &str) -> Result<Option<String>, String> {
    match obj.remove(key) {
        Some(Value::String(s)) => Ok(Some(s)),
        Some(other) => {
            obj.insert(key.into(), other);
            Ok(None)
        }
        None => Ok(None),
    }
}

fn take_required_i64(obj: &mut Map<String, Value>, key: &str) -> Result<i64, String> {
    match obj.remove(key) {
        Some(Value::Number(n)) => {
            if let Some(i) = n.as_i64() {
                Ok(i)
            } else if let Some(u) = n.as_u64() {
                i64::try_from(u).map_err(|_| format!("traceEvent {key:?} overflows i64"))
            } else if let Some(f) = n.as_f64()
                && f.is_finite()
                && f.fract() == 0.0
                && f >= i64::MIN as f64
                && f < i64::MAX as f64
            {
                Ok(f as i64)
            } else {
                Err(format!("traceEvent field {key:?} must be an integer"))
            }
        }
        _ => Err(format!("traceEvent missing integer field {key:?}")),
    }
}

fn finish_table(builder: TableBuilder, interner: &mut StringInterner) -> EventTable {
    let row_count = builder.ts_numbers.len() as u32;
    let ts = encode_timestamps(&builder.ts_numbers, interner);

    let dur_count = builder.durs.iter().filter(|d| d.is_some()).count();
    let (all_have_dur, dur_present_bits, dur) = if dur_count == 0 {
        (false, Vec::new(), None)
    } else {
        let all_have = dur_count == row_count as usize;
        let mut bits = if all_have {
            Vec::new()
        } else {
            vec![0u8; (row_count as usize).div_ceil(8)]
        };
        let mut present_durs = Vec::with_capacity(dur_count);
        for (row, maybe_dur) in builder.durs.into_iter().enumerate() {
            if let Some(d) = maybe_dur {
                if !all_have {
                    bits[row >> 3] |= 1 << (row & 7);
                }
                present_durs.push(d);
            }
        }
        (
            all_have,
            bits,
            Some(encode_numeric_column(&present_durs, interner)),
        )
    };

    let columns = builder
        .columns
        .into_iter()
        .map(|col| finish_arg_column(col, row_count, interner))
        .collect();

    EventTable {
        row_count,
        ph_id: builder.key.ph_id,
        name_id: builder.key.name_id,
        cat_id: builder.key.cat_id,
        pid: builder.key.pid,
        tid: builder.key.tid,
        scope_id: builder.key.scope_id,
        ts: Some(ts),
        all_have_dur,
        dur_present_bits,
        dur,
        columns,
        empty_args_rows: builder.empty_args_rows,
        extra_field_rows: builder.extra_field_rows,
        extra_field_json_ids: builder.extra_field_json_ids,
    }
}

fn encode_timestamps(numbers: &[Number], interner: &mut StringInterner) -> TimestampColumn {
    let gcd = compute_gcd_u32(numbers.iter().filter_map(Number::as_i64));
    let div = i64::from(gcd);

    let mut delta_of_delta_us = Vec::with_capacity(numbers.len());
    let mut override_indices = Vec::new();
    let mut override_json_ids = Vec::new();
    let mut prev_ts = 0i64;
    let mut prev_delta = 0i64;

    for (idx, num) in numbers.iter().enumerate() {
        if let Some(ts_i64) = num.as_i64() {
            debug_assert_eq!(ts_i64 % div, 0);
            let q = ts_i64 / div;
            let delta = q.wrapping_sub(prev_ts);
            let dd = delta.wrapping_sub(prev_delta);
            delta_of_delta_us.push(dd);
            prev_ts = q;
            prev_delta = delta;
        } else {
            let delta = 0i64;
            let dd = delta.wrapping_sub(prev_delta);
            delta_of_delta_us.push(dd);
            prev_delta = delta;
            override_indices.push(idx as u32);
            override_json_ids.push(interner.intern(&num.to_string()));
        }
    }

    TimestampColumn {
        gcd,
        delta_of_delta_us,
        override_indices,
        override_json_ids,
    }
}

fn finish_arg_column(
    col: ColumnBuilder,
    row_count: u32,
    interner: &mut StringInterner,
) -> ArgColumn {
    let all_present = col.entries.len() == row_count as usize;
    let mut present_bits = if all_present {
        Vec::new()
    } else {
        vec![0u8; (row_count as usize).div_ceil(8)]
    };
    if !all_present {
        for &(row, _) in &col.entries {
            let r = row as usize;
            present_bits[r >> 3] |= 1 << (r & 7);
        }
    }

    let all_numbers = col.entries.iter().all(|(_, v)| v.is_number());
    let all_strings = col.entries.iter().all(|(_, v)| v.is_string());
    let all_bools = col.entries.iter().all(|(_, v)| v.is_boolean());

    let mut arg_col = ArgColumn {
        key_id: col.key_id,
        all_present,
        present_bits,
        numeric: None,
        string: None,
        boolean: None,
        json: None,
        same_as_col: None,
    };

    if all_numbers {
        let nums: Vec<Number> = col
            .entries
            .into_iter()
            .map(|(_, v)| match v {
                Value::Number(n) => n,
                _ => unreachable!(),
            })
            .collect();
        arg_col.numeric = Some(encode_numeric_column(&nums, interner));
    } else if all_strings {
        let mut delta_string_ids = Vec::with_capacity(col.entries.len());
        let mut prev_id = 0i64;
        for (_, v) in col.entries {
            if let Value::String(s) = v {
                let id = i64::from(interner.intern(&s));
                delta_string_ids.push(id - prev_id);
                prev_id = id;
            }
        }
        arg_col.string = Some(StringColumn { delta_string_ids });
    } else if all_bools {
        let mut true_bits = vec![0u8; col.entries.len().div_ceil(8)];
        for (idx, (_, v)) in col.entries.into_iter().enumerate() {
            if v.as_bool() == Some(true) {
                true_bits[idx >> 3] |= 1 << (idx & 7);
            }
        }
        arg_col.boolean = Some(BoolColumn { true_bits });
    } else {
        let mut delta_json_ids = Vec::with_capacity(col.entries.len());
        let mut prev_id = 0i64;
        for (_, v) in col.entries {
            let raw = serde_json::to_string(&v).unwrap_or_else(|_| "null".into());
            let id = i64::from(interner.intern(&raw));
            delta_json_ids.push(id - prev_id);
            prev_id = id;
        }
        arg_col.json = Some(JsonColumn { delta_json_ids });
    }

    arg_col
}

/// Returns `Some(i)` iff `num` is a JSON integer in `i64` (`Number::from(i) == *num`).
fn exact_int_value(num: &Number) -> Option<i64> {
    let i = num.as_i64()?;
    (&Number::from(i) == num).then_some(i)
}

/// Returns `Some(scaled)` iff `num` is a JSON `f64` float whose `v * 1000`
/// rounds to an integer `scaled` in `[-MAX_SCALED_INT..=MAX_SCALED_INT]` that
/// divides back to the identical IEEE-754 bit pattern and `serde_json::Number`.
fn exact_milli_float_value(num: &Number) -> Option<i64> {
    let v = num.as_f64()?;
    if !v.is_finite() {
        return None;
    }
    let scaled_f = (v * 1000.0).round();
    if !scaled_f.is_finite() || scaled_f.abs() > MAX_SCALED_INT {
        return None;
    }
    let scaled = scaled_f as i64;
    let reconstructed = (scaled as f64) / 1000.0;
    if reconstructed.to_bits() == v.to_bits()
        && Number::from_f64(reconstructed).as_ref() == Some(num)
    {
        Some(scaled)
    } else {
        None
    }
}

fn encode_numeric_column(nums: &[Number], interner: &mut StringInterner) -> NumericColumn {
    if nums.iter().all(|n| exact_int_value(n).is_some()) {
        let raw_vals: Vec<i64> = nums.iter().map(|n| exact_int_value(n).unwrap()).collect();
        let gcd = compute_gcd_u32(raw_vals.iter().copied());
        let div = i64::from(gcd);
        let mut delta_values = Vec::with_capacity(raw_vals.len());
        let mut prev = 0i64;
        for v in raw_vals {
            debug_assert_eq!(v % div, 0);
            let q = v / div;
            delta_values.push(q.wrapping_sub(prev));
            prev = q;
        }
        return NumericColumn {
            num_kind: 0,
            gcd,
            int_bits: Vec::new(),
            delta_values,
            override_indices: Vec::new(),
            override_json_ids: Vec::new(),
        };
    }

    let mut scaled_vals: Vec<Option<i64>> = Vec::with_capacity(nums.len());
    let mut int_bits = vec![0u8; nums.len().div_ceil(8)];
    let mut has_whole_float = false;
    let mut override_indices = Vec::new();
    let mut override_json_ids = Vec::new();

    for (idx, num) in nums.iter().enumerate() {
        if let Some(iv) = exact_int_value(num)
            && let Some(sv) = iv.checked_mul(1000)
        {
            int_bits[idx >> 3] |= 1 << (idx & 7);
            scaled_vals.push(Some(sv));
        } else if let Some(sv) = exact_milli_float_value(num) {
            if sv % 1000 == 0 {
                has_whole_float = true;
            }
            scaled_vals.push(Some(sv));
        } else {
            scaled_vals.push(None);
            override_indices.push(idx as u32);
            override_json_ids.push(interner.intern(&num.to_string()));
        }
    }

    let gcd = compute_gcd_u32(scaled_vals.iter().filter_map(|&v| v));
    let div = i64::from(gcd);
    let mut delta_values = Vec::with_capacity(nums.len());
    let mut prev = 0i64;
    for maybe_sv in scaled_vals {
        if let Some(sv) = maybe_sv {
            debug_assert_eq!(sv % div, 0);
            let q = sv / div;
            delta_values.push(q.wrapping_sub(prev));
            prev = q;
        } else {
            delta_values.push(0);
        }
    }

    let (num_kind, kept_int_bits) = if has_whole_float {
        (2, int_bits)
    } else {
        (1, Vec::new())
    };

    NumericColumn {
        num_kind,
        gcd,
        int_bits: kept_int_bits,
        delta_values,
        override_indices,
        override_json_ids,
    }
}

struct DecodedTable<'a> {
    ph: &'a str,
    name: &'a str,
    cat: Option<&'a str>,
    pid: i64,
    tid: i64,
    scope: Option<&'a str>,
    ts: Vec<Number>,
    durs: Vec<Option<Number>>,
    columns: Vec<DecodedArgColumn<'a>>,
    empty_args: Vec<bool>,
    extra_fields: HashMap<usize, Map<String, Value>>,
    next_row: usize,
}

struct DecodedArgColumn<'a> {
    key: &'a str,
    all_present: bool,
    present_bits: &'a [u8],
    values: Vec<Value>,
    next_val: usize,
}

fn get_str(strings: &[String], id: u32) -> Result<&str, String> {
    strings
        .get(id as usize)
        .map(String::as_str)
        .ok_or_else(|| format!("string id {id} out of bounds ({})", strings.len()))
}

fn decode_trace(tb: &TraceBundle) -> Result<String, String> {
    let mut total_events = 0usize;
    let mut events_json = Vec::with_capacity(tb.delta_table_ids.len().min(MAX_TRACE_EVENTS));
    decode_trace_events_into(tb, &mut events_json, &mut total_events)?;
    format_trace_document(
        &events_json,
        tb.display_time_unit.as_deref(),
        tb.other_data_json.as_deref(),
        tb.extra_top_fields_json.as_deref(),
    )
}

fn decode_trace_events_into(
    tb: &TraceBundle,
    events_json: &mut Vec<String>,
    cumulative_events: &mut usize,
) -> Result<(), String> {
    let slice_events = tb.delta_table_ids.len();
    *cumulative_events = cumulative_events
        .checked_add(slice_events)
        .ok_or_else(|| "trace event count overflow".to_owned())?;
    if *cumulative_events > MAX_TRACE_EVENTS {
        return Err(format!("bundle exceeds {MAX_TRACE_EVENTS} trace events"));
    }

    let strings = decode_front_coded_strings(
        &tb.front_coded_strings,
        MAX_STRING_TABLE_ENTRIES,
        MAX_INFLATED_BYTES,
    )?;

    let mut table_order = Vec::with_capacity(slice_events);
    let mut table_counts = vec![0usize; tb.tables.len()];
    let mut cur_tid = 0i64;
    for &delta in &tb.delta_table_ids {
        cur_tid += i64::from(delta);
        let idx = usize::try_from(cur_tid)
            .ok()
            .filter(|&i| i < tb.tables.len())
            .ok_or_else(|| format!("table id {cur_tid} out of bounds"))?;
        table_counts[idx] += 1;
        table_order.push(idx);
    }

    let mut decoded_tables = Vec::with_capacity(tb.tables.len());
    for (idx, table) in tb.tables.iter().enumerate() {
        let row_count = table.row_count as usize;
        if row_count != table_counts[idx] {
            return Err(format!(
                "table {idx} row_count {row_count} != referenced count {}",
                table_counts[idx]
            ));
        }
        decoded_tables.push(decode_event_table(table, &strings)?);
    }

    events_json.reserve(slice_events);
    for table_idx in table_order {
        let dt = &mut decoded_tables[table_idx];
        let row = dt.next_row;
        dt.next_row += 1;

        let mut obj = Map::new();
        obj.insert("ph".into(), Value::String(dt.ph.to_owned()));
        obj.insert("name".into(), Value::String(dt.name.to_owned()));
        if let Some(cat) = dt.cat {
            obj.insert("cat".into(), Value::String(cat.to_owned()));
        }
        obj.insert("ts".into(), Value::Number(dt.ts[row].clone()));
        if let Some(dur) = dt.durs[row].clone() {
            obj.insert("dur".into(), Value::Number(dur));
        }
        obj.insert("pid".into(), Value::Number(Number::from(dt.pid)));
        obj.insert("tid".into(), Value::Number(Number::from(dt.tid)));
        if let Some(scope) = dt.scope {
            obj.insert("s".into(), Value::String(scope.to_owned()));
        }

        let mut args_map = Map::new();
        for col in &mut dt.columns {
            let present = col.all_present || ((col.present_bits[row >> 3] >> (row & 7)) & 1) != 0;
            if present {
                let val = col
                    .values
                    .get(col.next_val)
                    .cloned()
                    .ok_or_else(|| format!("column {:?} value underflow", col.key))?;
                col.next_val += 1;
                args_map.insert(col.key.to_owned(), val);
            }
        }
        if !args_map.is_empty() || dt.empty_args[row] {
            obj.insert("args".into(), Value::Object(args_map));
        }

        if let Some(extra) = dt.extra_fields.remove(&row) {
            for (k, v) in extra {
                obj.insert(k, v);
            }
        }

        events_json.push(serde_json::to_string(&obj).map_err(|e| e.to_string())?);
    }
    Ok(())
}

fn format_trace_document(
    events_json: &[String],
    display_time_unit: Option<&str>,
    other_data_json: Option<&str>,
    extra_top_fields_json: Option<&str>,
) -> Result<String, String> {
    let approx_len: usize = events_json.iter().map(|s| s.len() + 2).sum();
    let mut out = String::with_capacity(approx_len + 128);
    out.push_str("{\"traceEvents\":[\n");
    for (i, line) in events_json.iter().enumerate() {
        if i > 0 {
            out.push_str(",\n");
        }
        out.push_str(line);
    }
    out.push_str("\n]");
    if let Some(unit) = display_time_unit {
        out.push_str(",\"displayTimeUnit\":");
        out.push_str(&serde_json::to_string(unit).map_err(|e| e.to_string())?);
    }
    if let Some(other_json) = other_data_json {
        let validated: Value =
            serde_json::from_str(other_json).map_err(|e| format!("invalid otherData JSON: {e}"))?;
        out.push_str(",\"otherData\":");
        out.push_str(&serde_json::to_string(&validated).map_err(|e| e.to_string())?);
    }
    if let Some(extra_top_json) = extra_top_fields_json {
        let extra_map: Map<String, Value> = serde_json::from_str(extra_top_json)
            .map_err(|e| format!("invalid extra top-level JSON: {e}"))?;
        for (k, v) in extra_map {
            out.push(',');
            out.push_str(&serde_json::to_string(&k).map_err(|e| e.to_string())?);
            out.push(':');
            out.push_str(&serde_json::to_string(&v).map_err(|e| e.to_string())?);
        }
    }
    out.push_str("}\n");
    Ok(out)
}

fn decode_event_table<'a>(
    table: &'a EventTable,
    strings: &'a [String],
) -> Result<DecodedTable<'a>, String> {
    let row_count = table.row_count as usize;
    let ph = get_str(strings, table.ph_id)?;
    let name = get_str(strings, table.name_id)?;
    let cat = match table.cat_id {
        Some(id) => Some(get_str(strings, id)?),
        None => None,
    };
    let scope = match table.scope_id {
        Some(id) => Some(get_str(strings, id)?),
        None => None,
    };

    let ts_col = table
        .ts
        .as_ref()
        .ok_or_else(|| "event table missing timestamps".to_owned())?;
    let ts = decode_timestamps(ts_col, row_count, strings)?;

    let durs = match &table.dur {
        None => {
            if table.all_have_dur || !table.dur_present_bits.is_empty() {
                return Err("event table dur metadata without dur column".into());
            }
            vec![None; row_count]
        }
        Some(dur_col) => {
            let present_count =
                count_present(row_count, table.all_have_dur, &table.dur_present_bits)?;
            let decoded_durs = decode_numeric_column(dur_col, present_count, strings)?;
            let mut durs = Vec::with_capacity(row_count);
            let mut di = 0usize;
            for row in 0..row_count {
                let has = table.all_have_dur
                    || ((table.dur_present_bits[row >> 3] >> (row & 7)) & 1) != 0;
                if has {
                    durs.push(Some(decoded_durs[di].clone()));
                    di += 1;
                } else {
                    durs.push(None);
                }
            }
            durs
        }
    };

    let mut columns: Vec<DecodedArgColumn<'a>> = Vec::with_capacity(table.columns.len());
    for (col_idx, col) in table.columns.iter().enumerate() {
        if let Some(ref_idx_u32) = col.same_as_col {
            if col.all_present
                || !col.present_bits.is_empty()
                || col.numeric.is_some()
                || col.string.is_some()
                || col.boolean.is_some()
                || col.json.is_some()
            {
                return Err("same_as_col column must not carry its own payload".into());
            }
            let ref_idx = ref_idx_u32 as usize;
            if ref_idx >= col_idx || table.columns[ref_idx].same_as_col.is_some() {
                return Err(format!(
                    "invalid same_as_col reference {ref_idx} at {col_idx}"
                ));
            }
            let key = get_str(strings, col.key_id)?;
            let src = &columns[ref_idx];
            columns.push(DecodedArgColumn {
                key,
                all_present: src.all_present,
                present_bits: src.present_bits,
                values: src.values.clone(),
                next_val: 0,
            });
        } else {
            columns.push(decode_arg_column(col, row_count, strings)?);
        }
    }

    let mut empty_args = vec![false; row_count];
    for &r in &table.empty_args_rows {
        let idx = r as usize;
        if idx >= row_count {
            return Err("empty_args_rows index out of bounds".into());
        }
        empty_args[idx] = true;
    }

    if table.extra_field_rows.len() != table.extra_field_json_ids.len() {
        return Err("extra_field_rows length mismatch".into());
    }
    let mut extra_fields = HashMap::new();
    for (&r, &json_id) in table
        .extra_field_rows
        .iter()
        .zip(&table.extra_field_json_ids)
    {
        let idx = r as usize;
        if idx >= row_count {
            return Err("extra_field_rows index out of bounds".into());
        }
        let raw = get_str(strings, json_id)?;
        let parsed: Map<String, Value> =
            serde_json::from_str(raw).map_err(|e| format!("invalid extra event fields: {e}"))?;
        extra_fields.insert(idx, parsed);
    }

    Ok(DecodedTable {
        ph,
        name,
        cat,
        pid: table.pid,
        tid: table.tid,
        scope,
        ts,
        durs,
        columns,
        empty_args,
        extra_fields,
        next_row: 0,
    })
}

fn count_present(row_count: usize, all_present: bool, bits: &[u8]) -> Result<usize, String> {
    if all_present {
        if !bits.is_empty() {
            return Err("all_present set alongside non-empty present_bits".into());
        }
        return Ok(row_count);
    }
    if bits.len() != row_count.div_ceil(8) {
        return Err(format!(
            "present_bits length {} != expected {}",
            bits.len(),
            row_count.div_ceil(8)
        ));
    }
    let mut n = 0usize;
    for row in 0..row_count {
        if ((bits[row >> 3] >> (row & 7)) & 1) != 0 {
            n += 1;
        }
    }
    Ok(n)
}

fn decode_timestamps(
    col: &TimestampColumn,
    row_count: usize,
    strings: &[String],
) -> Result<Vec<Number>, String> {
    if col.gcd == 0 {
        return Err("timestamp column gcd cannot be 0".into());
    }
    if col.delta_of_delta_us.len() != row_count {
        return Err("timestamp delta_of_delta_us length mismatch".into());
    }
    if col.override_indices.len() != col.override_json_ids.len() {
        return Err("timestamp override length mismatch".into());
    }
    let div = i64::from(col.gcd);
    let mut ts_nums = Vec::with_capacity(row_count);
    let mut cur_ts = 0i64;
    let mut cur_delta = 0i64;
    for &dd in &col.delta_of_delta_us {
        cur_delta = cur_delta.wrapping_add(dd);
        cur_ts = cur_ts.wrapping_add(cur_delta);
        let ts_us = cur_ts
            .checked_mul(div)
            .ok_or_else(|| "timestamp gcd multiply overflow".to_owned())?;
        ts_nums.push(Number::from(ts_us));
    }
    for (&idx_u32, &json_id) in col.override_indices.iter().zip(&col.override_json_ids) {
        let idx = idx_u32 as usize;
        if idx >= row_count {
            return Err("timestamp override index out of bounds".into());
        }
        let raw = get_str(strings, json_id)?;
        let parsed: Number =
            serde_json::from_str(raw).map_err(|e| format!("invalid timestamp override: {e}"))?;
        ts_nums[idx] = parsed;
    }
    Ok(ts_nums)
}

fn decode_numeric_column(
    col: &NumericColumn,
    expected_len: usize,
    strings: &[String],
) -> Result<Vec<Number>, String> {
    if col.gcd == 0 {
        return Err("numeric column gcd cannot be 0".into());
    }
    if col.num_kind > 2 {
        return Err(format!("invalid numeric column num_kind {}", col.num_kind));
    }
    if col.delta_values.len() != expected_len {
        return Err("numeric column delta_values length mismatch".into());
    }
    if col.override_indices.len() != col.override_json_ids.len() {
        return Err("numeric column override length mismatch".into());
    }
    if col.num_kind == 2 {
        if col.int_bits.len() != expected_len.div_ceil(8) {
            return Err("numeric column int_bits length mismatch".into());
        }
    } else if !col.int_bits.is_empty() {
        return Err("numeric column unexpected int_bits".into());
    }

    let div = i64::from(col.gcd);
    let mut out = Vec::with_capacity(expected_len);
    let mut cur = 0i64;
    for (idx, &delta) in col.delta_values.iter().enumerate() {
        cur = cur.wrapping_add(delta);
        let val = cur
            .checked_mul(div)
            .ok_or_else(|| "numeric column gcd multiply overflow".to_owned())?;
        let num = match col.num_kind {
            0 => Number::from(val),
            1 => {
                if val % 1000 == 0 {
                    Number::from(val / 1000)
                } else {
                    Number::from_f64((val as f64) / 1000.0)
                        .ok_or_else(|| "non-finite scaled number".to_owned())?
                }
            }
            2 => {
                let is_int = ((col.int_bits[idx >> 3] >> (idx & 7)) & 1) != 0;
                if is_int {
                    if val % 1000 != 0 {
                        return Err(
                            "numeric column int_bits set on non-integer scaled value".into()
                        );
                    }
                    Number::from(val / 1000)
                } else {
                    Number::from_f64((val as f64) / 1000.0)
                        .ok_or_else(|| "non-finite scaled number".to_owned())?
                }
            }
            _ => unreachable!(),
        };
        out.push(num);
    }

    for (&idx_u32, &json_id) in col.override_indices.iter().zip(&col.override_json_ids) {
        let idx = idx_u32 as usize;
        if idx >= expected_len {
            return Err("numeric override index out of bounds".into());
        }
        let raw = get_str(strings, json_id)?;
        let parsed: Number =
            serde_json::from_str(raw).map_err(|e| format!("invalid numeric override: {e}"))?;
        out[idx] = parsed;
    }
    Ok(out)
}

fn decode_arg_column<'a>(
    col: &'a ArgColumn,
    row_count: usize,
    strings: &'a [String],
) -> Result<DecodedArgColumn<'a>, String> {
    let key = get_str(strings, col.key_id)?;
    let present_count = count_present(row_count, col.all_present, &col.present_bits)?;

    let values = if let Some(num_col) = &col.numeric {
        decode_numeric_column(num_col, present_count, strings)?
            .into_iter()
            .map(Value::Number)
            .collect()
    } else if let Some(str_col) = &col.string {
        if str_col.delta_string_ids.len() != present_count {
            return Err("string column length mismatch".into());
        }
        let mut vals = Vec::with_capacity(present_count);
        let mut cur_id = 0i64;
        for &delta in &str_col.delta_string_ids {
            cur_id = cur_id.wrapping_add(delta);
            let id = u32::try_from(cur_id).map_err(|_| "string id negative or overflow")?;
            vals.push(Value::String(get_str(strings, id)?.to_owned()));
        }
        vals
    } else if let Some(bool_col) = &col.boolean {
        if bool_col.true_bits.len() != present_count.div_ceil(8) {
            return Err("bool column true_bits length mismatch".into());
        }
        (0..present_count)
            .map(|i| Value::Bool(((bool_col.true_bits[i >> 3] >> (i & 7)) & 1) != 0))
            .collect()
    } else if let Some(json_col) = &col.json {
        if json_col.delta_json_ids.len() != present_count {
            return Err("json column length mismatch".into());
        }
        let mut vals = Vec::with_capacity(present_count);
        let mut cur_id = 0i64;
        for &delta in &json_col.delta_json_ids {
            cur_id = cur_id.wrapping_add(delta);
            let id = u32::try_from(cur_id).map_err(|_| "json string id negative or overflow")?;
            let raw = get_str(strings, id)?;
            let v: Value =
                serde_json::from_str(raw).map_err(|e| format!("invalid json arg value: {e}"))?;
            vals.push(v);
        }
        vals
    } else {
        return Err(format!("column {key:?} missing typed payload"));
    };

    Ok(DecodedArgColumn {
        key,
        all_present: col.all_present,
        present_bits: &col.present_bits,
        values,
        next_val: 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zip::{self, Entry, Modified};

    fn fmt_num(v: f64) -> String {
        if v == v.trunc() && v.abs() < 1e15 {
            format!("{}", v as i64)
        } else {
            let s = format!("{v:.3}");
            s.trim_end_matches('0').trim_end_matches('.').to_owned()
        }
    }

    fn next_u64(state: &mut u64) -> u64 {
        *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = *state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn rand_signed(state: &mut u64, span: i64) -> i64 {
        let r = (next_u64(state) % (span as u64 * 2 + 1)) as i64;
        r - span
    }

    fn build_realistic_trace(periods: usize) -> String {
        let pid = 1_764_460_000_i64;
        let cat = "volya,v:8fad304c";
        // Browser performance.now() timestamps quantized to 20 µs.
        let base_ts = 1_764_460_000_123_440_i64;

        let mut lines = Vec::new();
        lines.push(format!(
            r#"{{"ph":"M","name":"process_name","cat":"{cat}","ts":0,"pid":{pid},"tid":0,"args":{{"name":"Volya Engine 2026-11-30 · 8fad304c"}}}}"#
        ));
        lines.push(format!(
            r#"{{"ph":"M","name":"thread_name","cat":"{cat}","ts":0,"pid":{pid},"tid":1,"args":{{"name":"page"}}}}"#
        ));
        lines.push(format!(
            r#"{{"ph":"M","name":"thread_name","cat":"{cat}","ts":0,"pid":{pid},"tid":2,"args":{{"name":"audio worklet"}}}}"#
        ));
        lines.push(format!(
            r#"{{"ph":"i","name":"session","cat":"{cat}","ts":{base_ts},"pid":{pid},"tid":1,"s":"t","args":{{"version":"2026-11-30 · 8fad304c","user_agent":"Mozilla/5.0 (iPhone; CPU iPhone OS 18_7 like Mac OS X) AppleWebKit/605.1.15","screen":"393x852","dpr":3,"cores":6,"navigation":"navigate","restored_reload":false,"display_mode":"standalone","gpu_state":"ready","gpu_renderer":"Apple GPU","gpu_textures":"etc2","game":"imported","game_version":"ver. 1.0006","game_language":"en-US"}}}}"#
        ));
        lines.push(format!(
            r#"{{"ph":"i","name":"game started","cat":"{cat}","ts":{},"pid":{pid},"tid":1,"s":"t","args":{{"loading_ms":412.625}}}}"#,
            base_ts + 412_620
        ));
        lines.push(format!(
            r#"{{"ph":"i","name":"settings","cat":"{cat}","ts":{},"pid":{pid},"tid":1,"s":"t","args":{{"renderer":"renderer_r1","vid_mode":"1179x2556","r__supersample":"1","_preset":"Medium","r__detail_density":"0.3","r__geometry_lod":"0.75","texture_lod":"1","r__tf_aniso":"4","r1_tf_mipbias":"0","r1_dlights":"on","r1_dlights_clip":"30","r1_glows_per_frame":"16","r2_sun_lumscale":"1","r1_pps_u":"0","r1_pps_v":"0","rs_c_gamma":"1","rs_c_contrast":"1","rs_c_brightness":"1","rs_vis_distance":"1","r1_ssa_lod_a":"64","r1_ssa_lod_b":"48","r1_lmodel_lerp":"0.1","rs_stats":"off"}}}}"#,
            base_ts + 413_000
        ));
        lines.push(format!(
            r#"{{"ph":"i","name":"video mode","cat":"{cat}","ts":{},"pid":{pid},"tid":1,"s":"t","args":{{"width":1179,"height":2556,"canvas_width":1179,"canvas_height":2556}}}}"#,
            base_ts + 413_200
        ));
        lines.push(format!(
            r#"{{"ph":"i","name":"level loading","cat":"{cat}","ts":{},"pid":{pid},"tid":1,"s":"t","args":{{"level":"l01_escape"}}}}"#,
            base_ts + 800_000
        ));

        let mut rng = 0x9e37_79b9_7f4a_7c15_u64;

        let folders = [
            r"act\\act_stalker_soldier",
            r"crete\\crete_walls_old",
            r"detail\\detail_grnd_grass",
            r"door\\door_metal_gate",
            r"fx\\fx_rainsplash_drop",
            r"glas\\glas_dirt_window",
            r"grnd\\grnd_earth_road",
            r"item\\item_medkit_army",
            r"mtl\\mtl_garage_roof",
            r"prop\\prop_wooden_box",
            r"sky\\sky_escape_clouds",
            r"ston\\ston_brick_wall",
            r"trees\\trees_bark_oak",
            r"ui\\ui_icon_equipment",
            r"wood\\wood_plank_old",
            r"wpn\\wpn_ak74_body",
        ];
        let suffixes = [
            "bump", "bump#", "iov", "mask", "diff", "spec", "norm", "lod0",
        ];
        let dims = [
            (512, 512, 171_i64),
            (1024, 1024, 683),
            (256, 256, 43),
            (1024, 512, 341),
            (2048, 2048, 2731),
            (128, 128, 11),
        ];
        let mut tex_kib = 0_i64;
        let mut tex_ts = base_ts + 1_200_000;
        let mut cur_heap_milli = 92_500_i64;
        for i in 0..615usize {
            let r1 = next_u64(&mut rng) as usize;
            let r2 = next_u64(&mut rng) as usize;
            let r3 = next_u64(&mut rng) as usize;
            let r4 = (next_u64(&mut rng) % 225) * 20;
            let folder = folders[r1 % folders.len()];
            let suffix = suffixes[r2 % suffixes.len()];
            let (w, h, step_milli_mib) = dims[r3 % dims.len()];
            tex_kib += step_milli_mib;
            tex_ts += 3_800 + r4 as i64;
            cur_heap_milli += rand_signed(&mut rng, 120).max(-20);
            let tex_mib = fmt_num(tex_kib as f64 / 1000.0);
            let heap_mib = fmt_num(cur_heap_milli as f64 / 1000.0);
            lines.push(format!(
                r#"{{"ph":"i","name":"gpu.texture","cat":"{cat}","ts":{tex_ts},"pid":{pid},"tid":1,"s":"t","args":{{"path":"gamedata\\textures\\{folder}_{i:03}_{suffix}.dds","width":{w},"height":{h},"texture_MiB":{tex_mib},"geometry_MiB":0,"particle_buffer_MiB":0.5,"live_texture_MiB":{tex_mib},"live_buffer_MiB":0.5,"heap_MiB":{heap_mib}}}}}"#
            ));
        }

        for g in 0..16usize {
            tex_ts += 3_500 + ((next_u64(&mut rng) % 60) * 20) as i64;
            let geom_val = (g as f64 + 1.0) * 1.375;
            let geom_mib = fmt_num(geom_val);
            let tex_mib = fmt_num(tex_kib as f64 / 1000.0);
            let live_buf = fmt_num(0.5 + geom_val);
            lines.push(format!(
                r#"{{"ph":"i","name":"gpu.geometry","cat":"{cat}","ts":{tex_ts},"pid":{pid},"tid":1,"s":"t","args":{{"step":{g},"texture_MiB":{tex_mib},"geometry_MiB":{geom_mib},"particle_buffer_MiB":0.5,"live_texture_MiB":{tex_mib},"live_buffer_MiB":{live_buf},"heap_MiB":108.25}}}}"#
            ));
        }
        lines.push(format!(
            r#"{{"ph":"i","name":"level made","cat":"{cat}","ts":{},"pid":{pid},"tid":1,"s":"t","args":{{"level":"l01_escape","load_ms":4812.5}}}}"#,
            tex_ts + 50_000
        ));

        let span_names = [
            ("frame", 4820_i64, 8450_i64),
            ("engine", 1950, 3800),
            ("sound", 310, 720),
            ("render", 2410, 4550),
            ("render.poll", 14, 45),
            ("render.scene", 580, 1120),
            ("render.app_scene", 240, 490),
            ("render.draw_list", 330, 630),
            ("render.upload_world", 19, 85),
            ("render.acquire", 8, 22),
            ("render.encode", 1620, 3150),
            ("render.world", 1280, 2500),
            ("render.details", 310, 640),
            ("render.post", 140, 290),
            ("render.submit", 190, 410),
            ("render.submit_fit", 25, 68),
            ("render.present", 12, 31),
        ];
        let mut period_ts = base_ts + 6_000_000;
        for p in 0..periods {
            period_ts += 1_000_000 + rand_signed(&mut rng, 32) * 20;
            let n_frames = 60 + rand_signed(&mut rng, 1).min(0);

            let mut time_args = Vec::new();
            for (si, &(sname, base_mean_us, base_max_us)) in span_names.iter().enumerate() {
                let jitter_mean = rand_signed(&mut rng, (base_mean_us / 5).max(3));
                let jitter_max = rand_signed(&mut rng, (base_max_us / 3).max(8));
                let spike = if p % 29 == 0 && si < 6 { 18_400 } else { 0 };
                let mean_us = (base_mean_us + jitter_mean).max(1);
                let max_us = (base_max_us + jitter_max + spike).max(mean_us);
                let mean = fmt_num(mean_us as f64 / 1000.0);
                let max = fmt_num(max_us as f64 / 1000.0);
                time_args.push(format!(r#""{sname} mean":{mean}"#));
                time_args.push(format!(r#""{sname} max":{max}"#));
                time_args.push(format!(r#""{sname} n":{n_frames}"#));
            }
            if p < 3 {
                time_args.push(
                    r#""prepare.texture mean":3.412,"prepare.texture max":9.875,"prepare.texture n":205"#
                        .into(),
                );
            }
            lines.push(format!(
                r#"{{"ph":"C","name":"time ms","cat":"{cat}","ts":{period_ts},"pid":{pid},"tid":1,"args":{{{}}}}}"#,
                time_args.join(",")
            ));

            let dt_min = fmt_num((15_900 + rand_signed(&mut rng, 450)) as f64 / 1000.0);
            let dt_mean = fmt_num((16_667 + rand_signed(&mut rng, 120)) as f64 / 1000.0);
            let dt_max = fmt_num(if p % 29 == 0 {
                (54_250 + rand_signed(&mut rng, 2_500)) as f64 / 1000.0
            } else {
                (17_800 + rand_signed(&mut rng, 1_100)) as f64 / 1000.0
            });
            let late = i32::from(p % 29 == 0);
            let draws_min = 380 + rand_signed(&mut rng, 40);
            let draws_mean =
                fmt_num(draws_min as f64 + (next_u64(&mut rng) % 25000) as f64 / 1000.0);
            let draws_max = draws_min + 25 + (next_u64(&mut rng) % 20) as i64;
            let pipe = 18 + (next_u64(&mut rng) % 5) as i64;
            let bg = 94 + rand_signed(&mut rng, 12);
            let bufs = 142 + rand_signed(&mut rng, 18);
            let gpu_done = fmt_num((6_125 + rand_signed(&mut rng, 1_400)) as f64 / 1000.0);
            let fill_min_us = 68_500 + rand_signed(&mut rng, 4_000);
            let fill_str = fmt_num(fill_min_us as f64 / 1000.0);
            let fill_mean =
                fmt_num((fill_min_us + 11_000 + rand_signed(&mut rng, 1_500)) as f64 / 1000.0);
            let fill_max =
                fmt_num((fill_min_us + 21_500 + rand_signed(&mut rng, 2_000)) as f64 / 1000.0);
            let mix_min = fmt_num((285 + rand_signed(&mut rng, 40)) as f64 / 1000.0);
            let mix_mean_us = 412 + rand_signed(&mut rng, 65);
            let mix_mean = fmt_num(mix_mean_us as f64 / 1000.0);
            let mix_max = fmt_num((mix_mean_us + 325 + rand_signed(&mut rng, 110)) as f64 / 1000.0);
            let gap_min = fmt_num((9_950 + rand_signed(&mut rng, 300)) as f64 / 1000.0);
            let gap_mean_us = 10_667 + rand_signed(&mut rng, 250);
            let gap_mean = fmt_num(gap_mean_us as f64 / 1000.0);
            let gap_max =
                fmt_num((gap_mean_us + 4_125 + rand_signed(&mut rng, 900)) as f64 / 1000.0);
            let write_ms = fmt_num((42 + rand_signed(&mut rng, 18).max(-30)) as f64 / 1000.0);

            let mut metric_args = format!(
                r#""frame.interval_ms min":{dt_min},"frame.interval_ms mean":{dt_mean},"frame.interval_ms max":{dt_max},"frame.late":{late},"gpu.done_ms min":{gpu_done},"gpu.done_ms mean":{gpu_done},"gpu.done_ms max":{gpu_done},"render.draws min":{draws_min},"render.draws mean":{draws_mean},"render.draws max":{draws_max},"render.pipelines min":{pipe},"render.pipelines mean":{pipe},"render.pipelines max":{pipe},"render.bind_groups min":{bg},"render.bind_groups mean":{bg},"render.bind_groups max":{bg},"render.buffers min":{bufs},"render.buffers mean":{bufs},"render.buffers max":{bufs},"audio.underrun_frames":0,"audio.missed_wakes":0,"audio.fill_ms min":{fill_str},"audio.fill_ms mean":{fill_mean},"audio.fill_ms max":{fill_max},"audio.mix_ms min":{mix_min},"audio.mix_ms mean":{mix_mean},"audio.mix_ms max":{mix_max},"audio.service_gap_ms min":{gap_min},"audio.service_gap_ms mean":{gap_mean},"audio.service_gap_ms max":{gap_max},"diagnostics.write_ms min":{write_ms},"diagnostics.write_ms mean":{write_ms},"diagnostics.write_ms max":{write_ms}"#
            );
            if next_u64(&mut rng) & 1 == 0 {
                let in_min = fmt_num((25 + (next_u64(&mut rng) % 20)) as f64 / 1000.0);
                let in_ms = fmt_num((85 + (next_u64(&mut rng) % 90)) as f64 / 1000.0);
                let in_max = fmt_num((210 + (next_u64(&mut rng) % 180)) as f64 / 1000.0);
                let in_ev = 2 + (next_u64(&mut rng) % 14);
                metric_args.push_str(&format!(
                    r#","page.input_ms min":{in_min},"page.input_ms mean":{in_ms},"page.input_ms max":{in_max},"page.input_events":{in_ev}"#
                ));
            }
            lines.push(format!(
                r#"{{"ph":"C","name":"metrics","cat":"{cat}","ts":{period_ts},"pid":{pid},"tid":1,"args":{{{metric_args}}}}}"#
            ));

            cur_heap_milli += rand_signed(&mut rng, 60);
            let heap = fmt_num(cur_heap_milli as f64 / 1000.0);
            lines.push(format!(
                r#"{{"ph":"C","name":"wasm heap","cat":"{cat}","ts":{period_ts},"pid":{pid},"tid":1,"args":{{"MiB":{heap}}}}}"#
            ));

            if p % 29 == 0 {
                let frame_ts = period_ts - 400_000;
                lines.push(format!(
                    r#"{{"ph":"X","name":"frame","cat":"{cat}","ts":{frame_ts},"dur":54240,"pid":{pid},"tid":1}}"#
                ));
                lines.push(format!(
                    r#"{{"ph":"X","name":"engine","cat":"{cat}","ts":{},"dur":24100,"pid":{pid},"tid":1}}"#,
                    frame_ts + 100
                ));
                lines.push(format!(
                    r#"{{"ph":"X","name":"render","cat":"{cat}","ts":{},"dur":29800,"pid":{pid},"tid":1}}"#,
                    frame_ts + 24_300
                ));
            }
        }

        lines.push(format!(
            r#"{{"ph":"i","name":"engine.end","cat":"{cat}","ts":{},"pid":{pid},"tid":1,"s":"t","args":{{"reason":"quit","message":"left the game"}}}}"#,
            period_ts + 250_000
        ));

        format!(
            "{{\"traceEvents\":[\n{}\n],\"displayTimeUnit\":\"ms\",\"otherData\":{{\"stored\":true,\"cap_bytes\":1048576}}}}\n",
            lines.join(",\n")
        )
    }

    #[test]
    fn realistic_session_shrinks_well_under_26_kib_and_round_trips_losslessly() {
        let trace_json = build_realistic_trace(211);
        assert!(
            trace_json.len() > 700 * 1024,
            "realistic fixture should exceed 700 KiB raw JSON, got {} B",
            trace_json.len()
        );

        let mut game_log = String::new();
        game_log.push_str("* Detected CPU: Generic, F6/M0/S0\r\n");
        game_log.push_str("Initializing File System...\r\n");
        for i in 0..45 {
            game_log.push_str(&format!(
                "* phase time: {} ms\r\n* phase cmem: {} K\r\n",
                12 + i * 7,
                64_200 + i * 310
            ));
        }
        game_log.push_str("- Disconnect\r\n* Destroying Direct3D...\r\n");
        assert!(game_log.len() > 2_000);

        let zip_baseline = zip::deflate(
            &[
                Entry {
                    name: "xray_player.log",
                    bytes: game_log.as_bytes(),
                },
                Entry {
                    name: "performance-log.json",
                    bytes: trace_json.as_bytes(),
                },
            ],
            Modified::default(),
        );

        let encoded = encode_bundle(Some(game_log.as_bytes()), Some(&trace_json)).unwrap();
        println!(
            "3.5-min session: raw trace={} B, raw game_log={} B, zip_deflate={} B, v2_bundle={} B ({:.2}x smaller)",
            trace_json.len(),
            game_log.len(),
            zip_baseline.len(),
            encoded.len(),
            zip_baseline.len() as f64 / encoded.len() as f64,
        );
        assert!(
            encoded.len() < 26 * 1024,
            "bundle must be < 26 KiB, got {} bytes (zip baseline {} bytes)",
            encoded.len(),
            zip_baseline.len()
        );

        let unpacked = decode_bundle(&encoded).unwrap();
        assert_eq!(
            unpacked.xray_player_log.as_deref(),
            Some(game_log.as_bytes())
        );

        let orig_val: Value = serde_json::from_str(&trace_json).unwrap();
        let decoded_val: Value =
            serde_json::from_str(unpacked.performance_log_json.as_deref().unwrap()).unwrap();
        assert_eq!(decoded_val, orig_val);
    }

    #[test]
    fn mixed_int_float_columns_and_same_as_col_dedup_round_trip_without_overrides() {
        let trace = serde_json::json!({
            "traceEvents": [
                {
                    "ph": "C",
                    "name": "metrics",
                    "cat": "volya,v:test",
                    "ts": 1_000_020,
                    "pid": 7,
                    "tid": 1,
                    "args": {
                        "mixed_no_dot_zero": 0,
                        "mixed_with_dot_zero": 16,
                        "dup_a": 60,
                        "dup_b": 60,
                        "const_half_a": 0.5,
                        "const_half_b": 0.5
                    }
                },
                {
                    "ph": "C",
                    "name": "metrics",
                    "cat": "volya,v:test",
                    "ts": 2_000_060,
                    "pid": 7,
                    "tid": 1,
                    "args": {
                        "mixed_no_dot_zero": 0.56,
                        "mixed_with_dot_zero": 16.0,
                        "dup_a": 59,
                        "dup_b": 59,
                        "const_half_a": 0.5,
                        "const_half_b": 0.5
                    }
                },
                {
                    "ph": "C",
                    "name": "metrics",
                    "cat": "volya,v:test",
                    "ts": 3_000_060,
                    "pid": 7,
                    "tid": 1,
                    "args": {
                        "mixed_no_dot_zero": 1,
                        "mixed_with_dot_zero": 0.5,
                        "dup_a": 60,
                        "dup_b": 60,
                        "const_half_a": 0.5,
                        "const_half_b": 0.5
                    }
                },
                {
                    "ph": "C",
                    "name": "metrics",
                    "cat": "volya,v:test",
                    "ts": 4_000_080,
                    "pid": 7,
                    "tid": 1,
                    "args": {
                        "mixed_no_dot_zero": 13.04,
                        "mixed_with_dot_zero": 0,
                        "dup_a": 60,
                        "dup_b": 60,
                        "const_half_a": 0.5,
                        "const_half_b": 0.5
                    }
                },
                {
                    "ph": "C",
                    "name": "metrics",
                    "cat": "volya,v:test",
                    "ts": 5_000_100,
                    "pid": 7,
                    "tid": 1,
                    "args": {
                        "mixed_no_dot_zero": 2,
                        "mixed_with_dot_zero": 0.0,
                        "dup_a": 58,
                        "dup_b": 58,
                        "const_half_a": 0.5,
                        "const_half_b": 0.5
                    }
                }
            ]
        });

        let raw_json = serde_json::to_string(&trace).unwrap();
        let tb = encode_trace(&raw_json).unwrap();
        assert_eq!(tb.tables.len(), 1);
        let table = &tb.tables[0];
        assert_eq!(table.ts.as_ref().unwrap().gcd, 20);

        // Zero numeric override strings across all columns, and both duplicate column pairs use `same_as_col`.
        let mut same_as_count = 0usize;
        for col in &table.columns {
            if col.same_as_col.is_some() {
                same_as_count += 1;
            }
            if let Some(num) = &col.numeric {
                assert!(
                    num.override_indices.is_empty(),
                    "expected zero override strings, got {:?}",
                    num.override_indices
                );
            }
        }
        assert_eq!(
            same_as_count, 2,
            "expected dup_b and const_half_b to deduplicate via same_as_col"
        );

        let encoded = encode_bundle(None, Some(&raw_json)).unwrap();
        let unpacked = decode_bundle(&encoded).unwrap();
        let decoded_text = unpacked.performance_log_json.unwrap();
        let round_tripped: Value = serde_json::from_str(&decoded_text).unwrap();
        assert_eq!(round_tripped, trace);
        assert!(decoded_text.contains(r#""mixed_with_dot_zero":16"#));
        assert!(decoded_text.contains(r#""mixed_with_dot_zero":16.0"#));
        assert!(decoded_text.contains(r#""mixed_with_dot_zero":0.0"#));
    }

    #[test]
    fn edge_cases_mixed_args_exotic_numbers_and_single_files_round_trip() {
        // Game log alone (diagnostics disabled), including Windows-1251 0x80..0xFF and NUL bytes.
        let mut raw_log: Vec<u8> = b"line 1\r\n\xff\x00binary\r\n".to_vec();
        raw_log.extend(0x80u8..=0xff);
        let only_game = encode_bundle(Some(&raw_log), None).unwrap();
        assert_eq!(
            decode_bundle(&only_game).unwrap(),
            UnpackedBundle {
                xray_player_log: Some(raw_log),
                performance_log_json: None,
            }
        );

        // Empty game log vs absent game log stay distinct.
        let empty_game = encode_bundle(Some(b""), None).unwrap();
        assert_eq!(
            decode_bundle(&empty_game).unwrap(),
            UnpackedBundle {
                xray_player_log: Some(Vec::new()),
                performance_log_json: None,
            }
        );

        // Exotic JSON numbers, mixed-type arg columns, empty args `{}`, fractional ts, extra keys.
        let tricky = serde_json::json!({
            "traceEvents": [
                {
                    "ph": "i",
                    "name": "mixed",
                    "cat": "volya,v:test",
                    "ts": 100.25,
                    "pid": 42,
                    "tid": 1,
                    "s": "g",
                    "cname": "good",
                    "args": {
                        "poly": "auto",
                        "precise": 0.123456789012345,
                        "big_u64": 18_446_744_073_709_551_600_u64,
                        "flag": true,
                        "nested": { "a": [1, null, false] }
                    }
                },
                {
                    "ph": "i",
                    "name": "mixed",
                    "cat": "volya,v:test",
                    "ts": 200,
                    "pid": 42,
                    "tid": 1,
                    "s": "g",
                    "args": {
                        "poly": 99,
                        "precise": 16.0,
                        "flag": false
                    }
                },
                {
                    "ph": "i",
                    "name": "empty_args_event",
                    "ts": 300,
                    "pid": 42,
                    "tid": 1,
                    "args": {}
                },
                {
                    "ph": "X",
                    "name": "no_args_span",
                    "ts": 400,
                    "dur": 12.75,
                    "pid": 42,
                    "tid": 1
                }
            ],
            "displayTimeUnit": "ms",
            "otherData": { "stored": false },
            "customTop": [1, 2, 3]
        });
        let tricky_str = serde_json::to_string(&tricky).unwrap();
        let encoded = encode_bundle(None, Some(&tricky_str)).unwrap();
        let unpacked = decode_bundle(&encoded).unwrap();
        assert_eq!(unpacked.xray_player_log, None);
        let round_tripped: Value =
            serde_json::from_str(unpacked.performance_log_json.as_deref().unwrap()).unwrap();
        assert_eq!(round_tripped, tricky);

        // Corrupted / truncated inputs return Err cleanly without panicking.
        assert!(decode_bundle(b"").is_err());
        assert!(decode_bundle(&encoded[..encoded.len() / 2]).is_err());
        let mut flipped = encoded.clone();
        let mid = flipped.len() / 2;
        flipped[mid] ^= 0xff;
        let _ = decode_bundle(&flipped);
    }

    #[test]
    fn chunked_bundle_keeps_chunk_zero_evicts_middle_chunks_atomically_and_respects_clear_log() {
        let pid = 99_i64;
        let cat = "volya,v:chunk01";
        let mut rng = 0x1234_5678_9abc_def0_u64;
        let mut chunks = Vec::new();

        for c in 0..16usize {
            let mut chunk_events = Vec::new();
            let mut chunk_log = String::new();
            if c == 0 {
                chunk_events.push(format!(
                    r#"{{"ph":"M","name":"process_name","cat":"{cat}","ts":0,"pid":{pid},"tid":0,"args":{{"name":"Volya Engine chunk01"}}}}"#
                ));
                chunk_events.push(format!(
                    r#"{{"ph":"M","name":"thread_name","cat":"{cat}","ts":0,"pid":{pid},"tid":1,"args":{{"name":"page"}}}}"#
                ));
                chunk_events.push(format!(
                    r#"{{"ph":"i","name":"session","cat":"{cat}","ts":1000,"pid":{pid},"tid":1,"s":"t","args":{{"version":"2026-11-30 · chunk01","gpu_renderer":"Apple GPU","game":"imported","game_version":"ver. 1.0006"}}}}"#
                ));
                chunk_events.push(format!(
                    r#"{{"ph":"i","name":"settings","cat":"{cat}","ts":2000,"pid":{pid},"tid":1,"s":"t","args":{{"vid_mode":"1920x1080","_preset":"High"}}}}"#
                ));
                chunk_events.push(format!(
                    r#"{{"ph":"i","name":"video mode","cat":"{cat}","ts":2100,"pid":{pid},"tid":1,"s":"t","args":{{"width":1920,"height":1080}}}}"#
                ));
                chunk_log.push_str("* Detected CPU: Generic\r\nInitializing File System...\r\n");
            }
            for j in 0..180usize {
                let ts = (c * 1_000 + j + 10) as i64 * 1_000;
                let noise = format!("{:016x}{:016x}", next_u64(&mut rng), next_u64(&mut rng));
                chunk_events.push(format!(
                    r#"{{"ph":"i","name":"chunk_ev","cat":"{cat}","ts":{ts},"pid":{pid},"tid":1,"s":"t","args":{{"chunk":{c},"idx":{j},"tok":"{noise}"}}}}"#
                ));
                chunk_log.push_str(&format!("* chunk={c:02} idx={j:03} tok={noise}\r\n"));
            }
            let refs: Vec<&str> = chunk_events.iter().map(String::as_str).collect();
            let encoded =
                encode_bounded_chunks(chunk_log.as_bytes(), &refs, MAX_CHUNK_COMPRESSED_BYTES)
                    .unwrap();
            assert_eq!(encoded.len(), 1);
            chunks.extend(encoded);
        }

        let total_untrimmed: usize = chunks.iter().map(Vec::len).sum();
        assert!(
            total_untrimmed > MAX_KEEPALIVE_BUNDLE_BYTES,
            "16 noisy chunks must exceed 62 KiB before eviction, got {total_untrimmed} B"
        );

        let (framed, evicted) = assemble_chunked_bundle(
            &chunks,
            0,
            true,
            Some("ms"),
            Some(r#"{"stored":true,"cap_bytes":1048576}"#),
            MAX_KEEPALIVE_BUNDLE_BYTES,
        )
        .unwrap();
        assert!(evicted > 0, "expected oldest middle chunks to be evicted");
        assert!(
            framed.len() <= MAX_KEEPALIVE_BUNDLE_BYTES,
            "framed bundle {} B > {} B",
            framed.len(),
            MAX_KEEPALIVE_BUNDLE_BYTES
        );

        let unpacked = decode_bundle(&framed).unwrap();
        let log_text = String::from_utf8(unpacked.xray_player_log.unwrap()).unwrap();
        let trace_doc: Value =
            serde_json::from_str(&unpacked.performance_log_json.unwrap()).unwrap();
        let evs = trace_doc["traceEvents"].as_array().unwrap();

        // chunk[0] survived intact in BOTH logs!
        assert_eq!(evs[0]["name"], "process_name");
        assert_eq!(evs[1]["name"], "thread_name");
        assert_eq!(evs[2]["name"], "session");
        assert_eq!(evs[2]["args"]["gpu_renderer"], "Apple GPU");
        assert_eq!(evs[3]["name"], "settings");
        assert_eq!(evs[3]["args"]["vid_mode"], "1920x1080");
        assert_eq!(evs[4]["name"], "video mode");
        assert!(log_text.starts_with(
            "* Detected CPU: Generic\r\nInitializing File System...\r\n* chunk=00 idx=000 "
        ));

        // Collect the distinct chunk indices present in traceEvents vs xray_player.log:
        // both MUST equal `[0, 1 + evicted, ..., 15]`!
        let mut trace_chunks: Vec<usize> = evs
            .iter()
            .filter_map(|e| e.get("args")?.get("chunk")?.as_u64().map(|n| n as usize))
            .collect();
        trace_chunks.dedup();

        let mut log_chunks: Vec<usize> = log_text
            .lines()
            .filter_map(|l| l.strip_prefix("* chunk=")?.get(..2)?.parse::<usize>().ok())
            .collect();
        log_chunks.dedup();

        let mut expected_chunks = vec![0usize];
        expected_chunks.extend((1 + evicted)..16);
        assert_eq!(trace_chunks, expected_chunks);
        assert_eq!(
            log_chunks, expected_chunks,
            "both logs cover the exact same [t_0, t_1] U [t_k, t_end] chunks"
        );

        // Verify `clear_log` (`xray_cleared_before_chunk = 14`, i.e. cleared before chunk 14):
        // traceEvents still include chunk 0 + tail, while `xray_player.log` starts cleanly at chunk 14
        // (even chunk 0's startup log lines were cleared by `clear_log`, per console-log.md 3.6).
        let (framed_cleared, evicted2) = assemble_chunked_bundle(
            &chunks,
            14,
            true,
            Some("ms"),
            None,
            MAX_KEEPALIVE_BUNDLE_BYTES,
        )
        .unwrap();
        assert_eq!(evicted2, evicted);
        let unpacked_cleared = decode_bundle(&framed_cleared).unwrap();
        let cleared_log = String::from_utf8(unpacked_cleared.xray_player_log.unwrap()).unwrap();
        assert!(cleared_log.starts_with("* chunk=14 idx=000 "));
        assert!(cleared_log.contains("* chunk=15 idx=179 "));
        assert!(!cleared_log.contains("* Detected CPU"));
        assert!(!cleared_log.contains("* chunk=00 "));
        assert!(!cleared_log.contains("* chunk=13 "));

        // Verify `clear_log` right after chunk 0 (`xray_cleared_before_chunk = 1`):
        // chunk 0's game log stays cleared across middle-chunk evictions while surviving tail chunks stay!
        let (framed_cleared_c0, _) = assemble_chunked_bundle(
            &chunks,
            1,
            true,
            Some("ms"),
            None,
            MAX_KEEPALIVE_BUNDLE_BYTES,
        )
        .unwrap();
        let unpacked_c0 = decode_bundle(&framed_cleared_c0).unwrap();
        let c0_log = String::from_utf8(unpacked_c0.xray_player_log.unwrap()).unwrap();
        assert!(c0_log.starts_with(&format!("* chunk={:02} idx=000 ", 1 + evicted)));
        assert!(!c0_log.contains("* chunk=00 "));

        // Empty game log after `clear_log` at chunk 16 (`has_xray_player_log = true`) stays `Some(b"")`.
        let (framed_empty_log, _) = assemble_chunked_bundle(
            &chunks,
            16,
            true,
            Some("ms"),
            None,
            MAX_KEEPALIVE_BUNDLE_BYTES,
        )
        .unwrap();
        let unpacked_empty_log = decode_bundle(&framed_empty_log).unwrap();
        assert_eq!(unpacked_empty_log.xray_player_log, Some(Vec::new()));
    }

    #[test]
    fn encode_capped_bundle_bounds_oversized_inputs_under_62_kib_keeping_chunk_zero_and_tail() {
        let mut rng = 0xfeed_face_cafe_beef_u64;
        let mut events = vec![
            r#"{"ph":"M","name":"process_name","cat":"volya,v:cap","ts":0,"pid":1,"tid":0,"args":{"name":"Volya"}}"#.to_owned(),
            r#"{"ph":"i","name":"session","cat":"volya,v:cap","ts":10,"pid":1,"tid":1,"s":"t","args":{"version":"v1","gpu_renderer":"WebGL"}}"#.to_owned(),
            r#"{"ph":"i","name":"settings","cat":"volya,v:cap","ts":20,"pid":1,"tid":1,"s":"t","args":{"vid_mode":"2560x1440"}}"#.to_owned(),
        ];
        let mut log_bytes = String::from("* Detected CPU: Generic\r\n");
        for i in 0..3_500usize {
            let tok = format!(
                "{:016x}{:016x}{:016x}",
                next_u64(&mut rng),
                next_u64(&mut rng),
                next_u64(&mut rng)
            );
            events.push(format!(
                r#"{{"ph":"i","name":"burst_{i}","cat":"volya,v:cap","ts":{},"pid":1,"tid":1,"s":"t","args":{{"tok":"{tok}"}}}}"#,
                1_000 + i * 20
            ));
            log_bytes.push_str(&format!("! line {i} {tok}\r\n"));
        }
        let raw_trace = format!(
            "{{\"traceEvents\":[\n{}\n],\"displayTimeUnit\":\"ms\"}}\n",
            events.join(",\n")
        );
        let uncapped = encode_bundle(Some(log_bytes.as_bytes()), Some(&raw_trace)).unwrap();
        assert!(
            uncapped.len() > MAX_KEEPALIVE_BUNDLE_BYTES,
            "fixture must exceed 62 KiB uncapped, got {} B",
            uncapped.len()
        );

        let capped = encode_capped_bundle(Some(log_bytes.as_bytes()), Some(&raw_trace)).unwrap();
        assert!(capped.len() <= MAX_KEEPALIVE_BUNDLE_BYTES);
        let unpacked = decode_bundle(&capped).unwrap();
        let doc: Value = serde_json::from_str(&unpacked.performance_log_json.unwrap()).unwrap();
        let evs = doc["traceEvents"].as_array().unwrap();
        assert_eq!(evs[0]["name"], "process_name");
        assert_eq!(evs[1]["name"], "session");
        assert_eq!(evs[2]["name"], "settings");
        assert_eq!(evs.last().unwrap()["name"], "burst_3499");
        let kept_log = String::from_utf8(unpacked.xray_player_log.unwrap()).unwrap();
        assert!(kept_log.starts_with("* Detected CPU: Generic\r\n! line 0 "));
        assert!(kept_log.contains("! line 3499 "));
    }

    #[test]
    fn encrypted_log_envelope_round_trip_has_zero_magic_or_version_bytes() {
        let mut pub_key = vec![0x04];
        pub_key.extend((0..64u8).map(|i| i.wrapping_mul(7)));
        let iv: Vec<u8> = (0..12u8).map(|i| i ^ 0xa5).collect();
        let ct: Vec<u8> = vec![0xee; MAX_KEEPALIVE_BUNDLE_BYTES + 16];

        let env = EncryptedLogEnvelope {
            p256_ephemeral_public_key: pub_key.clone(),
            aes256_gcm_iv: iv.clone(),
            ciphertext_and_tag: ct.clone(),
        };
        let wire = encode_envelope(&env);
        assert!(
            !wire.starts_with(&[0x56, 0x4c, 0x4f, 0x47]),
            "envelope must carry zero magic header bytes"
        );
        // Tag 1 length-delimited key byte `(1 << 3) | 2 == 0x0a`, followed by varint 65 (`0x41`).
        assert_eq!(&wire[..2], &[0x0a, 65]);
        assert!(
            wire.len() < 63 * 1024,
            "62 KiB bundle wrapped in EncryptedLogEnvelope must stay < 63 KiB, got {} B",
            wire.len()
        );

        let decoded = decode_envelope(&wire).unwrap();
        assert_eq!(decoded, env);

        // Truncated length-delimited wire bytes fail cleanly.
        assert!(decode_envelope(&wire[..wire.len() - 1]).is_err());
        assert!(decode_envelope(&[0x00]).is_err());
    }
}
