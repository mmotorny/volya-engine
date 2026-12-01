// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

use std::cell::Cell;

use serde_json::Value as Json;
use tracing_subscriber::layer::SubscriberExt;

use super::*;

/// An event line of about 100 bytes, numbered.
fn entry(i: usize) -> String {
    format!(
        "{{\"ph\":\"i\",\"name\":\"test {i:08}\",\"cat\":\"volya,v:abc1234\",\"ts\":{i},\"pid\":1,\"tid\":1,\"s\":\"t\",\"args\":{{\"pad\":\"{}\"}}}}\n",
        "x".repeat(10)
    )
}

fn number(line: &str) -> usize {
    line.split("test ").nth(1).unwrap()[..8].parse().unwrap()
}

const META: &str = "{\"ph\":\"M\",\"name\":\"process_name\",\"pid\":1,\"tid\":0,\"ts\":0,\"args\":{\"name\":\"s\"}}\n";

#[test]
fn drops_the_oldest_and_holds_the_cap() {
    let mut log = Log::open(MemoryStore::default()).unwrap();
    let total = 40_000; // about 5 MiB: more than twice the cap
    for i in 0..total {
        log.append(&entry(i), META).unwrap();
        assert!(log.bytes() <= CAP_BYTES);
    }
    let lines = log.lines().unwrap();
    let events: Vec<&String> = lines.iter().filter(|l| l.contains("test ")).collect();
    assert_eq!(number(events.last().unwrap()), total - 1);
    // In order, without gaps, the oldest gone.
    let first = number(events[0]);
    assert!(first > 0);
    for (k, line) in events.iter().enumerate() {
        assert_eq!(number(line), first + k);
    }
    // More than all but one segment is kept; the oldest surviving segment
    // carries the session's metadata once.
    let kept: usize = lines.iter().map(|l| l.len() + 1).sum();
    assert!(kept as u64 > CAP_BYTES - SEGMENT_BYTES);
    assert_eq!(
        lines.iter().filter(|l| l.contains("process_name")).count(),
        1
    );
}

#[test]
fn persists_and_reloads() {
    let mut log = Log::open(MemoryStore::default()).unwrap();
    for i in 0..5000 {
        log.append(&entry(i), META).unwrap();
    }
    let before = log.lines().unwrap();
    let mut log = Log::open(log.into_store()).unwrap();
    assert_eq!(log.lines().unwrap(), before);
    // Appending goes on after the reload's last event, past rotations.
    for i in 5000..30_000 {
        log.append(&entry(i), META).unwrap();
    }
    let mut log = Log::open(log.into_store()).unwrap();
    assert!(log.bytes() <= CAP_BYTES);
    let lines = log.lines().unwrap();
    let events: Vec<&String> = lines.iter().filter(|l| l.contains("test ")).collect();
    assert_eq!(number(events.last().unwrap()), 29_999);
    assert_eq!(events.len(), 30_000 - number(events[0]));
}

#[test]
fn damaged_segments_count_as_empty() {
    let mut store = MemoryStore::default();
    store.write_at(0, 0, b"someone else's file\n").unwrap();
    // A write cut short: its partial line goes.
    store
        .write_at(
            1,
            0,
            format!("{HEADER}3\n{{\"kept\":1}}\n{{\"cut").as_bytes(),
        )
        .unwrap();
    let mut log = Log::open(store).unwrap();
    assert_eq!(log.lines().unwrap(), ["{\"kept\":1}"]);
    log.append("{\"next\":2}\n", "").unwrap();
    assert_eq!(log.lines().unwrap(), ["{\"kept\":1}", "{\"next\":2}"]);
    let mut store = log.into_store();
    assert_eq!(store.len(0).unwrap(), 0);
}

thread_local! {
    static NOW: Cell<f64> = const { Cell::new(1_795_516_503_000_000.0) };
}

fn clock() -> f64 {
    NOW.with(Cell::get)
}

fn advance(us: f64) {
    NOW.with(|n| n.set(n.get() + us));
}

/// The trace assembled from `d`'s pending events.
fn trace(d: &Diagnostics) -> Json {
    let mut log = Log::open(MemoryStore::default()).unwrap();
    log.append(&d.take_pending(), &d.session_metadata())
        .unwrap();
    let text = log.trace("", "{\"version\":\"test\"}").unwrap();
    // A trace to open elsewhere (Perfetto's trace processor).
    if let Some(path) = std::env::var_os("VOLYA_DUMP_TRACE") {
        std::fs::write(path, &text).unwrap();
    }
    serde_json::from_str(&text).unwrap()
}

fn events<'a>(trace: &'a Json, ph: &str) -> Vec<&'a Json> {
    trace["traceEvents"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["ph"] == ph)
        .collect()
}

#[test]
fn records_spans_metrics_and_events() {
    let d = Diagnostics::new(clock, "2026-11-24 00:47 · b0fa5b8", 7, "Volya Engine");
    let subscriber = tracing_subscriber::registry().with(d.layer());
    tracing::subscriber::with_default(subscriber, || {
        // A short frame and a long one, each with a subsystem inside.
        for ms in [5.0, 60.0] {
            let frame = tracing::info_span!(target: "volya", "frame").entered();
            advance(1000.0);
            tracing::info_span!(target: "volya", "sound").in_scope(|| advance(ms * 1000.0));
            drop(frame);
        }
        metric("audio.fill_ms", 10.0);
        metric("audio.fill_ms", 30.0);
        count("audio.underruns", 2);
        count("audio.underruns", 1);
        for i in 0..EVENTS_PER_NAME + 3 {
            tracing::error!(target: "volya", error = %format!("bad \"thing\" {i}\n"), "fatal error");
        }
        // Not ours: not recorded.
        tracing::error!(target: "other_crate", "ignored");
    });
    d.instant(
        "AudioContext state",
        2,
        &[("state", Value::Text("running".into()))],
    );
    d.summarize();
    let t = trace(&d);
    assert_eq!(t["otherData"]["version"], "test");
    let meta = events(&t, "M");
    assert_eq!(meta[0]["name"], "process_name");
    assert_eq!(meta[0]["args"]["name"], "Volya Engine");
    // Only the long frame is written whole, with what ran inside.
    let complete = events(&t, "X");
    assert_eq!(complete.len(), 2);
    assert_eq!(complete[0]["name"], "frame");
    assert_eq!(complete[0]["dur"], 61_000);
    assert_eq!(complete[1]["name"], "sound");
    assert_eq!(complete[1]["dur"], 60_000);
    assert_eq!(complete[0]["cat"], "volya,v:b0fa5b8");
    assert_eq!(complete[0]["pid"], 7);
    let instants = events(&t, "i");
    let fatal: Vec<_> = instants
        .iter()
        .filter(|e| e["name"] == "fatal error")
        .collect();
    assert_eq!(fatal.len(), EVENTS_PER_NAME as usize);
    assert_eq!(fatal[0]["args"]["error"], "bad \"thing\" 0\n");
    assert!(
        instants
            .iter()
            .any(|e| e["name"] == "AudioContext state" && e["tid"] == 2)
    );
    let over = instants
        .iter()
        .find(|e| e["name"] == "events over the limit")
        .unwrap();
    assert_eq!(over["args"]["fatal error"], 3);
    assert!(!instants.iter().any(|e| e["name"] == "ignored"));
    let counter = |name: &str| {
        events(&t, "C")
            .into_iter()
            .find(|e| e["name"] == name)
            .unwrap_or_else(|| panic!("no counter {name}"))["args"]
            .clone()
    };
    let times = counter("time ms");
    assert_eq!(
        [&times["frame mean"], &times["frame max"], &times["frame n"]],
        [33.5, 61.0, 2.0]
    );
    assert_eq!(times["sound max"], 60);
    assert_eq!(
        counter("metrics"),
        serde_json::json!({"audio.fill_ms min": 10, "audio.fill_ms mean": 20, "audio.fill_ms max": 30, "audio.underruns": 3})
    );
    // The next period: counts go on (0), the rest only with values.
    d.summarize();
    let next = d.take_pending();
    assert_eq!(next.lines().count(), 1);
    assert!(next.contains("{\"audio.underruns\":0}"));
}

#[test]
fn long_text_is_cut() {
    let d = Diagnostics::new(clock, "v", 1, "p");
    let long = Value::Text("y".repeat(MAX_TEXT_CHARS + 100));
    d.instant("x", 1, &[("text", long)]);
    let t = trace(&d);
    let text = events(&t, "i")[0]["args"]["text"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(text.chars().count(), MAX_TEXT_CHARS + 1);
}

#[test]
fn an_end_is_recorded_whole_and_asks_for_a_store() {
    let d = Diagnostics::new(clock, "v abc1234", 3, "p");
    let subscriber = tracing_subscriber::registry().with(d.layer());
    let message = format!("sound file not found: {}", "x".repeat(1000));
    tracing::subscriber::with_default(subscriber, || {
        tracing::info!(target: "volya", level = "l01_escape", "level loading");
        assert!(!d.take_ended());
        // Never limited per period.
        for _ in 0..EVENTS_PER_NAME + 5 {
            end("fatal", &message);
        }
    });
    assert!(d.take_ended());
    assert!(!d.take_ended());
    d.end(2, "page_hidden", "the page was hidden", &[]);
    d.end(
        1,
        "panic",
        "boom",
        &[("location", Value::Text("src/x.rs:1:2".into()))],
    );
    assert!(d.take_ended());
    // The period's counters, after the ends were recorded.
    d.count("frame.late", 1);
    d.summarize();
    let t = trace(&d);
    let all = t["traceEvents"].as_array().unwrap();
    assert_eq!(all.last().unwrap()["name"], END, "the batch's last event");
    let instants = events(&t, "i");
    assert_eq!(instants[0]["args"]["level"], "l01_escape");
    let ends: Vec<_> = instants.iter().filter(|e| e["name"] == END).collect();
    assert_eq!(ends.len(), EVENTS_PER_NAME as usize + 7);
    assert_eq!(ends[0]["args"]["reason"], "fatal");
    assert_eq!(ends[0]["args"]["message"], message.as_str());
    assert_eq!(ends[0]["tid"], 1);
    let hidden = ends[ends.len() - 2];
    assert_eq!(hidden["args"]["reason"], "page_hidden");
    assert_eq!(hidden["tid"], 2);
    let panic = ends[ends.len() - 1];
    assert_eq!(panic["args"]["location"], "src/x.rs:1:2");
    assert_eq!((d.pid(), d.cat().as_str()), (3, "volya,v:abc1234"));
}

#[test]
fn a_recorded_end_is_added_only_when_its_session_ended_without_one() {
    let d = Diagnostics::new(clock, "v abc1234", 5, "p");
    d.instant("frame", 1, &[]);
    let mut log = Log::open(MemoryStore::default()).unwrap();
    log.append(&d.take_pending(), &d.session_metadata())
        .unwrap();
    let end = RecordedEnd {
        pid: 5,
        cat: d.cat(),
        ts: d.now_us() + 1000.0,
        tid: 2,
        reason: "page_closed".into(),
        message: "the page was closed".into(),
    };
    // Older than the session's last stored event: kept from an earlier
    // hide, not this end.
    let stale = RecordedEnd {
        ts: d.now_us() - 1000.0,
        ..end.clone()
    };
    assert!(!log.add_recorded_end(&stale, "").unwrap());
    assert!(log.add_recorded_end(&end, "").unwrap());
    // Once there, not again.
    assert!(!log.add_recorded_end(&end, "").unwrap());
    let lines = log.lines().unwrap();
    let last: Json = serde_json::from_str(lines.last().unwrap()).unwrap();
    assert_eq!(last["name"], END);
    assert_eq!(last["pid"], 5);
    assert_eq!(last["cat"], "volya,v:abc1234");
    assert_eq!(last["args"]["reason"], "page_closed");
    assert_eq!(last["args"]["recorded_by"], "page");
    // An earlier end stored (the session went on): the page's is added.
    let d = Diagnostics::new(clock, "v abc1234", 7, "p");
    d.end(1, "device_lost", "lost", &[]);
    let mut log = Log::open(MemoryStore::default()).unwrap();
    log.append(&d.take_pending(), "").unwrap();
    advance(2_000_000.0);
    let closed = RecordedEnd {
        pid: 7,
        ts: d.now_us(),
        ..end.clone()
    };
    assert!(log.add_recorded_end(&closed, "").unwrap());
    // A session that stored its own end for the same cause (after the
    // page kept its own) gets none from the page.
    advance(500.0);
    d.end(2, "page_closed", "the page was closed", &[]);
    let mut log = Log::open(MemoryStore::default()).unwrap();
    log.append(&d.take_pending(), "").unwrap();
    assert!(!log.add_recorded_end(&closed, "").unwrap());
    // A session nothing of which was stored gets it.
    let other = RecordedEnd { pid: 6, ..end };
    assert!(log.add_recorded_end(&other, "").unwrap());
}

#[test]
fn preserves_session_settings_and_video_mode_across_ring_wraps_and_isolates_reset() {
    let d = Diagnostics::new(clock, "2026-11-30 00:00 · deadbeef", 10, "Volya Engine 10");
    d.metadata("thread_name", 1, &[("name", Value::Text("page".into()))]);
    d.instant(
        "session",
        1,
        &[
            ("gpu_renderer", Value::Text("ANGLE Metal".into())),
            ("user_agent", Value::Text("TestBrowser".into())),
        ],
    );
    advance(1000.0);
    d.instant(
        "settings",
        1,
        &[("vid_mode", Value::Text("1024x768".into()))],
    );
    advance(1000.0);
    d.instant("video mode", 1, &[("width", Value::Number(1024.0))]);

    let mut log = Log::open(MemoryStore::default()).unwrap();
    log.append(&d.take_pending(), &d.session_metadata())
        .unwrap();

    // Update settings mid-session, then append > 2.5 MiB (more than twice CAP_BYTES)
    // so all 4 segments wrap multiple times.
    advance(5000.0);
    d.instant(
        "settings",
        1,
        &[("vid_mode", Value::Text("1920x1080".into()))],
    );
    log.append(&d.take_pending(), &d.session_metadata())
        .unwrap();

    let pad = Value::Text("z".repeat(80));
    for batch in 0..12 {
        for j in 0..1000 {
            advance(100.0);
            d.instant(
                &format!("wrap {:06}", batch * 1000 + j),
                1,
                &[("pad", pad.clone())],
            );
        }
        log.append(&d.take_pending(), &d.session_metadata())
            .unwrap();
        assert!(log.bytes() <= CAP_BYTES);
    }

    // Reopen from store (as after a crash) and verify pinned headers survived once.
    let mut reopened = Log::open(log.into_store()).unwrap();
    let parsed: Json = serde_json::from_str(&reopened.trace("", "{}").unwrap()).unwrap();
    let evs = parsed["traceEvents"].as_array().unwrap();
    let count_name = |n: &str| evs.iter().filter(|e| e["name"] == n).count();
    assert_eq!(count_name("process_name"), 1);
    assert_eq!(count_name("thread_name"), 1);
    assert_eq!(count_name("session"), 1);
    assert_eq!(count_name("settings"), 1);
    assert_eq!(count_name("video mode"), 1);
    let kept_settings = evs.iter().find(|e| e["name"] == "settings").unwrap();
    assert_eq!(kept_settings["args"]["vid_mode"], "1920x1080");
    assert_eq!(evs.last().unwrap()["name"], "wrap 011999");

    // Resetting to a new gameplay session clears prior events and starts fresh.
    d.reset_session(20, "Volya Engine 20");
    reopened.clear().unwrap();
    assert_eq!(reopened.bytes(), 0);
    advance(1000.0);
    d.instant(
        "session",
        1,
        &[("gpu_renderer", Value::Text("ANGLE Metal".into()))],
    );
    d.instant("game started", 1, &[("loading_ms", Value::Number(42.0))]);
    reopened
        .append(&d.take_pending(), &d.session_metadata())
        .unwrap();
    assert!(
        reopened
            .trace_filtered(Some(10), "", "{}")
            .unwrap()
            .is_none()
    );
    let fresh_text = reopened
        .trace_filtered(Some(20), "", "{}")
        .unwrap()
        .unwrap();
    let fresh: Json = serde_json::from_str(&fresh_text).unwrap();
    let fresh_evs = fresh["traceEvents"].as_array().unwrap();
    assert!(fresh_evs.iter().all(|e| e["pid"] == 20));
    assert!(
        !fresh_evs
            .iter()
            .any(|e| e["name"].as_str().unwrap_or("").starts_with("wrap "))
    );
}

#[test]
fn tail_cap_cuts_at_newline_or_utf8_boundary() {
    assert_eq!(tail_cap_bytes(b"short\r\n", 16), b"short\r\n");
    let lines = b"first line\r\nsecond line\r\nthird line\r\n";
    assert_eq!(tail_cap_bytes(lines, 26), b"second line\r\nthird line\r\n");
    // Multi-byte UTF-8 without newlines: never slices inside a codepoint.
    let utf8 = "яблоко".as_bytes(); // 12 bytes, 2 bytes per Cyrillic letter
    let capped = tail_cap_bytes(utf8, 5);
    assert!(capped.len() <= 5);
    assert_eq!(std::str::from_utf8(capped).unwrap(), "ко");
}

#[test]
fn session_ring_keeps_chunk_zero_evicts_middle_chunks_persists_crash_recovery_and_honors_clear_log()
{
    use crate::console::Log as ConsoleLog;
    use volya_engine_formats::log_bundle::{MAX_KEEPALIVE_BUNDLE_BYTES, decode_bundle};

    let d = Diagnostics::new(clock, "2026-11-30 06:00 · 1a91ef46", 42, "Volya Engine 42");
    d.metadata("thread_name", 1, &[("name", Value::Text("page".into()))]);
    d.instant(
        "session",
        1,
        &[
            ("version", Value::Text("2026-11-30 · 1a91ef46".into())),
            ("gpu_renderer", Value::Text("Apple M3 Max".into())),
            ("game", Value::Text("imported".into())),
            ("game_version", Value::Text("ver. 1.0006".into())),
        ],
    );
    d.instant(
        "settings",
        1,
        &[("vid_mode", Value::Text("2560x1440".into()))],
    );
    d.instant("video mode", 1, &[("width", Value::Number(2560.0))]);

    let mut store = MemoryStore::default();
    let mut ring = SessionRing::open(&mut store).unwrap();
    assert_eq!(ring.pid(), None);
    ring.begin_session(&mut store, d.pid(), &d.cat()).unwrap();

    let mut clog = ConsoleLog::default();
    clog.set_up_file();
    clog.write("* Detected CPU: Apple Silicon\nInitializing File System...");

    // Feed > 3 MiB of raw trace + game log with pseudo-random payloads so ~18 chunks
    // seal and middle chunks (index 1..) get evicted while chunk 0 stays immutable.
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

    for period in 0..320usize {
        for step in 0..45usize {
            advance(20_000.0);
            let tok = next_tok();
            d.instant(
                &format!("step_{step}"),
                1,
                &[
                    ("period", Value::Number(period as f64)),
                    ("tok", Value::Text(tok.clone())),
                ],
            );
            clog.write(&format!("* period={period:04} step={step:02} tok={tok}"));
        }
        d.summarize();
        let delta = clog.take_session_delta();
        ring.append(&mut store, &d.take_pending(), delta.as_ref())
            .unwrap();
        // Both OPFS-mirrored segments stay strictly <= 256 KiB and free of NUL bytes.
        for seg in [SESSION_SEALED_SEGMENT, SESSION_OPEN_SEGMENT] {
            let len = store.len(seg).unwrap();
            assert!(len <= SEGMENT_BYTES);
            let mut raw = vec![0u8; len as usize];
            store.read_at(seg, 0, &mut raw).unwrap();
            assert!(!raw.contains(&0u8), "segment {seg} must not contain 0x00");
        }
    }

    // Simulate an interrupted write in the open segment followed by crash recovery + `RecordedEnd`.
    let valid_open_len = store.len(SESSION_OPEN_SEGMENT).unwrap();
    store
        .write_at(SESSION_OPEN_SEGMENT, valid_open_len, b"T\t{\"truncated")
        .unwrap();

    let mut recovered = SessionRing::open(&mut store).unwrap();
    assert_eq!(recovered.pid(), Some(42));
    assert!(recovered.has_app_log());
    let rec_end = RecordedEnd {
        pid: 42,
        cat: d.cat(),
        ts: d.now_us() + 50_000.0,
        tid: 1,
        reason: "page_closed".into(),
        message: "the page was closed".into(),
    };
    assert!(recovered.add_recorded_end(&mut store, &rec_end).unwrap());
    assert!(!recovered.add_recorded_end(&mut store, &rec_end).unwrap());

    let bundle = recovered
        .build_bundle(Some(42), "", None, None, r#"{"stored":true}"#)
        .unwrap()
        .unwrap();
    assert!(
        bundle.len() <= MAX_KEEPALIVE_BUNDLE_BYTES,
        "recovered bundle {} B > {} B",
        bundle.len(),
        MAX_KEEPALIVE_BUNDLE_BYTES
    );

    let unpacked = decode_bundle(&bundle).unwrap();
    let log_text = String::from_utf8(unpacked.xray_player_log.unwrap()).unwrap();
    let trace_doc: Json = serde_json::from_str(&unpacked.performance_log_json.unwrap()).unwrap();
    let evs = trace_doc["traceEvents"].as_array().unwrap();

    // 1. Device, version, settings and video mode in chunk 0 survived intact!
    assert_eq!(evs[0]["name"], "process_name");
    assert_eq!(evs[1]["name"], "thread_name");
    assert_eq!(evs[2]["name"], "session");
    assert_eq!(evs[2]["args"]["gpu_renderer"], "Apple M3 Max");
    assert_eq!(evs[2]["args"]["version"], "2026-11-30 · 1a91ef46");
    assert_eq!(evs[3]["name"], "settings");
    assert_eq!(evs[4]["name"], "video mode");
    assert!(log_text.starts_with(
        "* Detected CPU: Apple Silicon\r\nInitializing File System...\r\n* period=0000 step=00 "
    ));
    assert_eq!(evs.last().unwrap()["name"], END);
    assert_eq!(evs.last().unwrap()["args"]["recorded_by"], "page");

    // 2. Both logs cover the EXACT same surviving period numbers `[0..=c0_end] U [tail_start..=319]`!
    let mut trace_periods: Vec<usize> = evs
        .iter()
        .filter_map(|e| e.get("args")?.get("period")?.as_f64().map(|p| p as usize))
        .collect();
    trace_periods.dedup();
    let mut log_periods: Vec<usize> = log_text
        .lines()
        .filter_map(|l| l.strip_prefix("* period=")?.get(..4)?.parse::<usize>().ok())
        .collect();
    log_periods.dedup();
    assert_eq!(trace_periods[0], 0);
    assert_eq!(*trace_periods.last().unwrap(), 319);
    // Confirm middle chunks were evicted (`trace_periods.len() < 320`) and both logs match identically!
    assert!(
        trace_periods.len() < 260,
        "expected middle chunks to be evicted, kept {} of 320 periods",
        trace_periods.len()
    );
    assert_eq!(trace_periods, log_periods);

    // 3. Now run `clear_log` on the live session, write one post-clear period, and check!
    clog.clear();
    clog.write("* Log file has been cleaned successfully!");
    advance(20_000.0);
    d.instant("after_clear", 1, &[]);
    let clear_delta = clog.take_session_delta();
    recovered
        .append(&mut store, &d.take_pending(), clear_delta.as_ref())
        .unwrap();
    let post_clear_bundle = recovered
        .build_bundle(Some(42), "", None, None, "{}")
        .unwrap()
        .unwrap();
    assert!(post_clear_bundle.len() <= MAX_KEEPALIVE_BUNDLE_BYTES);
    let post_clear = decode_bundle(&post_clear_bundle).unwrap();
    assert_eq!(
        String::from_utf8(post_clear.xray_player_log.unwrap()).unwrap(),
        "* Log file has been cleaned successfully!\r\n"
    );
    let post_clear_evs = serde_json::from_str::<Json>(&post_clear.performance_log_json.unwrap())
        .unwrap()["traceEvents"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(post_clear_evs[2]["name"], "session");
    assert_eq!(post_clear_evs.last().unwrap()["name"], "after_clear");
}

#[test]
fn long_ms_threshold_covers_frame_and_xr_frame() {
    assert_eq!(long_ms("frame"), 50.0);
    assert_eq!(long_ms("xr_frame"), 50.0);
    assert_eq!(long_ms("audio"), 10.0);
    assert_eq!(long_ms("textures"), 10.0);
    assert_eq!(long_ms(""), 10.0);

    let d = Diagnostics::new(clock, "2026-11-30 08:00 · cafe1234", 11, "Volya Engine");
    let subscriber = tracing_subscriber::registry().with(d.layer());
    tracing::subscriber::with_default(subscriber, || {
        // 25 ms `xr_frame` (> 10 ms, < 50 ms) is counted in `time ms` without emitting `X`.
        let xr_short = tracing::info_span!(target: "volya", "xr_frame").entered();
        tracing::info_span!(target: "volya", "engine").in_scope(|| {
            tracing::info_span!(target: "volya", "engine.physics").in_scope(|| advance(25_000.0));
        });
        drop(xr_short);

        // 55 ms `xr_frame` (>= 50 ms) is emitted whole with its nested spans.
        let xr_long = tracing::info_span!(target: "volya", "xr_frame").entered();
        tracing::info_span!(target: "volya", "engine").in_scope(|| {
            tracing::info_span!(target: "volya", "engine.physics").in_scope(|| advance(55_000.0));
        });
        drop(xr_long);

        // 15 ms non-frame root span (>= 10 ms) still emits whole at the 10 ms threshold.
        tracing::info_span!(target: "volya", "prepare.world").in_scope(|| advance(15_000.0));
    });
    d.summarize();
    let t = trace(&d);
    let complete = events(&t, "X");
    let names: Vec<&str> = complete
        .iter()
        .map(|e| e["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        ["xr_frame", "engine.physics", "engine", "prepare.world"]
    );
    assert_eq!(complete[0]["dur"], 55_000);
    let times = &events(&t, "C")
        .into_iter()
        .find(|e| e["name"] == "time ms")
        .unwrap()["args"];
    assert_eq!(
        [
            &times["xr_frame mean"],
            &times["xr_frame max"],
            &times["xr_frame n"]
        ],
        [40.0, 55.0, 2.0]
    );
    assert_eq!(times["engine.physics n"], 2);
}
