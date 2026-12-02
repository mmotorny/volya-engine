// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! A Metal System Trace of the tethered iPhone (`xcrun xctrace`; #1391,
//! docs/architecture/web-platform.md, Tethered iPhone): recorded while a
//! the runner's commands run, its GPU intervals exported as XML.

use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use quick_xml::events::Event;
use quick_xml::{Reader, XmlVersion};
use volya_engine_common::{Result, cmd, run};

/// How long `xctrace` may take to start recording.
const START_TIMEOUT: Duration = Duration::from_secs(120);
/// How long a stopped `xctrace` may take to save its trace (a 36 s path
/// at the phone's size took over 2 minutes).
const STOP_TIMEOUT: Duration = Duration::from_secs(1200);
/// The longest recording: the path, with room (a stop that never came).
const TIME_LIMIT: &str = "300s";
/// The table of the GPU's intervals.
const GPU_INTERVALS: &str =
    r#"/trace-toc/run[@number="1"]/data/table[@schema="metal-gpu-intervals"]"#;

/// A recording in progress, stopped when dropped.
pub struct Recording {
    child: Option<Child>,
    output: PathBuf,
}

impl Recording {
    /// Starts recording every process of device `udid` into `output` (a
    /// `.trace` bundle) with Metal System Trace; returns once it records.
    pub fn start(udid: &str, output: &Path) -> Result<Self> {
        let out = output.to_str().ok_or("the trace's path")?;
        let mut child = cmd(
            "xcrun",
            &[
                "xctrace",
                "record",
                "--device",
                udid,
                "--template",
                "Metal System Trace",
                "--all-processes",
                "--time-limit",
                TIME_LIMIT,
                "--no-prompt",
                "--output",
                out,
            ],
        )
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|e| format!("xctrace: {e}"))?;
        let stdout = child.stdout.take().ok_or("xctrace's output")?;
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout)
                .lines()
                .map_while(std::result::Result::ok)
            {
                println!("    xctrace: {line}");
                if line.contains("Ctrl-C") {
                    let _ = tx.send(());
                }
            }
        });
        if rx.recv_timeout(START_TIMEOUT).is_err() {
            // One that never started recording ignored its signal for
            // minutes (measured).
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!(
                "xctrace didn't start recording in {} s",
                START_TIMEOUT.as_secs()
            ));
        }
        Ok(Self {
            child: Some(child),
            output: output.to_owned(),
        })
    }

    /// Stops recording (as Ctrl-C would) and waits for the trace.
    pub fn stop(mut self) -> Result<PathBuf> {
        self.finish()?;
        Ok(self.output.clone())
    }

    fn finish(&mut self) -> Result {
        let Some(mut child) = self.child.take() else {
            return Ok(());
        };
        run(&mut cmd("kill", &["-INT", &child.id().to_string()]))?;
        // Saving the trace takes minutes; killed only past those.
        let deadline = Instant::now() + STOP_TIMEOUT;
        let status = loop {
            if let Some(status) = child.try_wait().map_err(|e| format!("xctrace: {e}"))? {
                break status;
            }
            if Instant::now() > deadline {
                let _ = child.kill();
                break child.wait().map_err(|e| format!("xctrace: {e}"))?;
            }
            thread::sleep(Duration::from_millis(500));
        };
        // Stopped by its signal, xctrace still saves the trace.
        if !self.output.exists() {
            return Err(format!("xctrace saved no trace ({status})"));
        }
        Ok(())
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

/// Exports `trace`'s GPU intervals to `xml`.
pub fn export(trace: &Path, xml: &Path) -> Result {
    run(&mut cmd(
        "xcrun",
        &[
            "xctrace",
            "export",
            "--input",
            trace.to_str().ok_or("the trace's path")?,
            "--xpath",
            GPU_INTERVALS,
            "--output",
            xml.to_str().ok_or("the export's path")?,
        ],
    ))
}

/// One GPU interval of a Metal encoder: a channel's (Vertex, Fragment,
/// Compute) work for it.
#[derive(Debug, Clone, PartialEq)]
pub struct Interval {
    /// Since the recording's start, ns.
    pub start: u64,
    /// ns.
    pub duration: u64,
    pub channel: String,
    /// The encoder's label (`Command Buffer 0:Render Command 2`).
    pub label: String,
    pub command_buffer: u64,
    pub encoder: u64,
}

/// The GPU intervals of processes named `process` in an export of the
/// `metal-gpu-intervals` table: each row's columns are elements, a value
/// given once with an `id` and repeated as a `ref` to it.
pub fn intervals(xml: &str, process: &str) -> Result<Vec<Interval>> {
    let mut reader = Reader::from_str(xml);
    let mut columns: Vec<String> = Vec::new();
    // Each element's `fmt` and text, by its id.
    let mut values: HashMap<String, (String, String)> = HashMap::new();
    // The open elements' ids; whether a column's name is read.
    let mut open: Vec<Option<String>> = Vec::new();
    let mut mnemonic = false;
    // The open row's depth and its columns' ids.
    let mut row: Option<(usize, Vec<String>)> = None;
    let mut found = Vec::new();
    loop {
        let event = reader
            .read_event()
            .map_err(|e| format!("the GPU intervals: {e}"))?;
        let (element, empty) = match &event {
            Event::Start(e) => (Some(e), false),
            Event::Empty(e) => (Some(e), true),
            _ => (None, false),
        };
        if let Some(e) = element {
            let attribute = |name: &str| -> Result<Option<String>> {
                e.try_get_attribute(name)
                    .map_err(|e| e.to_string())?
                    .map(|a| {
                        a.normalized_value(XmlVersion::Implicit1_0)
                            .map(|v| v.into_owned())
                            .map_err(|e| e.to_string())
                    })
                    .transpose()
            };
            let id = attribute("id")?;
            if let Some(id) = &id {
                values.insert(
                    id.clone(),
                    (attribute("fmt")?.unwrap_or_default(), String::new()),
                );
            }
            if let Some((depth, cells)) = &mut row
                && open.len() == *depth + 1
            {
                cells.push(id.clone().or(attribute("ref")?).unwrap_or_default());
            }
            let name = e.name();
            if name.as_ref() == "row" && !empty {
                row = Some((open.len(), Vec::new()));
            }
            mnemonic = name.as_ref() == "mnemonic" && !empty;
            if !empty {
                open.push(id);
            }
            continue;
        }
        match event {
            Event::Text(t) => {
                let text = t.xml10_content();
                if mnemonic {
                    columns.push(text.trim().to_owned());
                }
                if let Some(Some(id)) = open.last()
                    && let Some(v) = values.get_mut(id)
                {
                    v.1.push_str(&text);
                }
            }
            Event::End(e) => {
                open.pop();
                mnemonic = false;
                if e.name().as_ref() == "row"
                    && let Some((_, cells)) = row.take()
                    && let Some(i) = interval(&columns, &cells, &values, process)?
                {
                    found.push(i);
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(found)
}

/// A row's interval when its process is `process`'s.
fn interval(
    columns: &[String],
    cells: &[String],
    values: &HashMap<String, (String, String)>,
    process: &str,
) -> Result<Option<Interval>> {
    // A column without a value (`<sentinel/>`) reads as empty.
    let none = (String::new(), String::new());
    let get = |column: &str| -> Result<&(String, String)> {
        let i = columns
            .iter()
            .position(|c| c == column)
            .ok_or_else(|| format!("the GPU intervals have no {column} column"))?;
        Ok(cells.get(i).and_then(|id| values.get(id)).unwrap_or(&none))
    };
    // A number without a value reads as 0.
    let number = |column: &str| -> Result<u64> {
        let text = get(column)?.1.trim();
        if text.is_empty() {
            return Ok(0);
        }
        text.parse()
            .map_err(|_| format!("{column}: not a number: {text}"))
    };
    if !get("process")?.0.starts_with(process) {
        return Ok(None);
    }
    let label = &get("event-label")?.0;
    Ok(Some(Interval {
        start: number("start")?,
        duration: number("duration")?,
        channel: get("channel-name")?.1.clone(),
        label: label.split("  (").next().unwrap_or(label).trim().to_owned(),
        command_buffer: number("cmdbuffer-id")?,
        encoder: number("encoder-id")?,
    }))
}

/// An encoder's label and its channels' times (ns).
type Encoder = (String, BTreeMap<String, u64>);

/// A command buffer's encoders in submission order, each its label and its
/// channels' times (ns); and the buffer's span on the GPU, first start to
/// last end.
#[derive(Debug, Default)]
struct Frame {
    encoders: Vec<Encoder>,
    span: u64,
}

/// The command buffers of `intervals` holding a render command (frames),
/// in submission order.
fn frames(intervals: &[Interval]) -> Vec<Frame> {
    let mut buffers: BTreeMap<u64, BTreeMap<u64, Encoder>> = BTreeMap::new();
    let mut spans: BTreeMap<u64, (u64, u64)> = BTreeMap::new();
    for i in intervals {
        let encoder = buffers
            .entry(i.command_buffer)
            .or_default()
            .entry(i.encoder)
            .or_insert_with(|| (i.label.clone(), BTreeMap::new()));
        *encoder.1.entry(i.channel.clone()).or_default() += i.duration;
        let span = spans.entry(i.command_buffer).or_insert((u64::MAX, 0));
        span.0 = span.0.min(i.start);
        span.1 = span.1.max(i.start + i.duration);
    }
    buffers
        .into_iter()
        .map(|(buffer, encoders)| Frame {
            encoders: encoders.into_values().collect(),
            span: spans[&buffer].1 - spans[&buffer].0,
        })
        .filter(|f| f.encoders.iter().any(|(l, _)| l.contains("Render Command")))
        .collect()
}

/// An encoder's label without its command buffer's (`Render Command 2`).
fn short(label: &str) -> &str {
    label.rsplit(':').next().unwrap_or(label)
}

/// Mean and 95th percentile (nearest rank) of `ns`, in ms.
fn stats(ns: &mut [u64]) -> (f64, f64) {
    if ns.is_empty() {
        return (0.0, 0.0);
    }
    ns.sort_unstable();
    let mean = ns.iter().sum::<u64>() as f64 / ns.len() as f64;
    let rank = (ns.len() * 95).div_ceil(100).max(1);
    (mean / 1e6, ns[rank - 1] as f64 / 1e6)
}

/// Per-pass GPU times of `intervals`' frames, in lines: frames grouped by
/// their encoders' sequence, the commonest first (those of 5 % of the frames
/// or more), each encoder's channels' mean and p95, and the frame's sum and
/// span.
pub fn summary(intervals: &[Interval]) -> Vec<String> {
    let frames = frames(intervals);
    let mut shapes: BTreeMap<Vec<String>, Vec<&Frame>> = BTreeMap::new();
    for f in &frames {
        let shape = f
            .encoders
            .iter()
            .map(|(l, _)| short(l).to_owned())
            .collect();
        shapes.entry(shape).or_default().push(f);
    }
    let mut shapes: Vec<_> = shapes.into_iter().collect();
    shapes.sort_by_key(|(_, f)| std::cmp::Reverse(f.len()));
    let mut lines = vec![format!(
        "{} frames (command buffers with a render command), {} sequences of encoders",
        frames.len(),
        shapes.len()
    )];
    for (shape, group) in &shapes {
        if group.len() * 20 < frames.len() {
            break;
        }
        lines.push(format!(
            "{} frames ({:.0} %): {}",
            group.len(),
            100.0 * group.len() as f64 / frames.len() as f64,
            shape.join(", ")
        ));
        for (e, label) in shape.iter().enumerate() {
            let mut channels: BTreeMap<&str, Vec<u64>> = BTreeMap::new();
            for f in group {
                for (channel, ns) in &f.encoders[e].1 {
                    channels.entry(channel).or_default().push(*ns);
                }
            }
            let times: Vec<String> = channels
                .iter_mut()
                .map(|(channel, ns)| {
                    let (mean, p95) = stats(ns);
                    format!("{channel} {mean:.2}/{p95:.2}")
                })
                .collect();
            lines.push(format!("  {label}: {} ms mean/p95", times.join(", ")));
        }
        let mut sums: Vec<u64> = group
            .iter()
            .map(|f| f.encoders.iter().flat_map(|(_, c)| c.values()).sum())
            .collect();
        let mut spans: Vec<u64> = group.iter().map(|f| f.span).collect();
        let (sum, sum95) = stats(&mut sums);
        let (span, span95) = stats(&mut spans);
        lines.push(format!(
            "  the frame: channels' sum {sum:.2}/{sum95:.2}, span {span:.2}/{span95:.2} ms mean/p95"
        ));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An export's shape (measured, xctrace 27.2): the schema's columns,
    /// then rows whose repeated values refer to their first's id.
    const XML: &str = r#"<?xml version="1.0"?>
<trace-query-result>
<node><schema name="metal-gpu-intervals"><col><mnemonic>start</mnemonic></col><col><mnemonic>duration</mnemonic></col><col><mnemonic>channel-name</mnemonic></col><col><mnemonic>event-label</mnemonic></col><col><mnemonic>process</mnemonic></col><col><mnemonic>cmdbuffer-id</mnemonic></col><col><mnemonic>encoder-id</mnemonic></col></schema>
<row><start-time id="1" fmt="00:00.001">1000000</start-time><duration id="2" fmt="1 ms">1000000</duration><gpu-channel-name id="3" fmt="Fragment">Fragment</gpu-channel-name><formatted-label id="4" fmt="Command Buffer 0:Render Command 0  (com.apple.WebKit.GPU (621)) 0x1"><string id="5" fmt="Command Buffer 0:Render Command 0">Command Buffer 0:Render Command 0</string><process id="6" fmt="com.apple.WebKit.GPU (621)"><pid id="7" fmt="621">621</pid></process></formatted-label><process ref="6"/><metal-command-buffer-id id="8" fmt="0x10">16</metal-command-buffer-id><metal-command-buffer-id id="9" fmt="0x11">17</metal-command-buffer-id></row>
<row><start-time id="10" fmt="00:00.002">2000000</start-time><duration id="11" fmt="3 ms">3000000</duration><gpu-channel-name ref="3"/><formatted-label id="12" fmt="Command Buffer 0:Render Command 1  (com.apple.WebKit.GPU (621)) 0x2"><string id="13" fmt="Command Buffer 0:Render Command 1">Command Buffer 0:Render Command 1</string><process ref="6"/></formatted-label><process ref="6"/><metal-command-buffer-id ref="8"/><metal-command-buffer-id id="14" fmt="0x12">18</metal-command-buffer-id></row>
<row><start-time id="15" fmt="00:00.002">2000000</start-time><duration ref="2"/><gpu-channel-name id="16" fmt="Vertex">Vertex</gpu-channel-name><formatted-label id="17" fmt="  (backboardd (76)) 0x3"><process id="18" fmt="backboardd (76)"/></formatted-label><process ref="18"/><sentinel/><sentinel/></row>
<row><start-time id="19" fmt="00:00.020">20000000</start-time><duration ref="11"/><gpu-channel-name ref="3"/><formatted-label ref="4"/><process ref="6"/><metal-command-buffer-id id="20" fmt="0x20">32</metal-command-buffer-id><metal-command-buffer-id id="21" fmt="0x21">33</metal-command-buffer-id></row>
<row><start-time id="22" fmt="00:00.021">21000000</start-time><duration ref="2"/><gpu-channel-name ref="3"/><formatted-label ref="12"/><process ref="6"/><metal-command-buffer-id ref="20"/><metal-command-buffer-id id="23" fmt="0x22">34</metal-command-buffer-id></row>
</node>
</trace-query-result>"#;

    #[test]
    fn reads_a_process_intervals() {
        let found = intervals(XML, "com.apple.WebKit.GPU").unwrap();
        assert_eq!(found.len(), 4);
        assert_eq!(
            found[1],
            Interval {
                start: 2_000_000,
                duration: 3_000_000,
                channel: "Fragment".into(),
                label: "Command Buffer 0:Render Command 1".into(),
                command_buffer: 16,
                encoder: 18,
            }
        );
        assert_eq!(intervals(XML, "backboardd").unwrap().len(), 1);
    }

    #[test]
    fn summarises_each_render_command() {
        let found = intervals(XML, "com.apple.WebKit.GPU").unwrap();
        assert_eq!(
            summary(&found),
            [
                "2 frames (command buffers with a render command), 1 sequences of encoders",
                "2 frames (100 %): Render Command 0, Render Command 1",
                "  Render Command 0: Fragment 2.00/3.00 ms mean/p95",
                "  Render Command 1: Fragment 2.00/3.00 ms mean/p95",
                "  the frame: channels' sum 4.00/4.00, span 3.50/4.00 ms mean/p95",
            ]
        );
    }
}
