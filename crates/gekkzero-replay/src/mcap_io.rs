//! Canonical MCAP (`0.26.x`) trace recording and inspection (`gekkzero.v1.raw`).
//!
//! - Every [`SensorEvent`] kind survives write and read bit for bit, including NaN and infinities.
//! - Reads only topic `"/gekkzero/raw_events"`, schema `"gekkzero.v1.raw"`, encoding `"json"`.
//! - Corrupted chunks are an error, never altered data.
//! - Files above `MAX_MCAP_BYTES` (256 MiB) are refused.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Read};
use std::path::Path;
use std::sync::Arc;

use gekkzero_core::types::SensorEvent;
use mcap::sans_io::{LinearReaderOptions, MessageReadEvent, MessageReader};
use mcap::{Channel, McapError, Message, Schema, Writer};

use crate::wire;

pub const MAX_MCAP_BYTES: u64 = 256 * 1024 * 1024;
const TOPIC_RAW: &str = "/gekkzero/raw_events";
const SCHEMA_NAME: &str = "gekkzero.v1.raw";

pub fn write_scenario_mcap(path: &Path, sc: &crate::scenarios::Scenario) -> Result<usize, String> {
    write_events_mcap(path, &sc.events, sc.kind.name())
}

/// Writes `events` in the given order, which should be the order in which they arrived: the engine
/// reacts to late samples, and a sorted trace would hide that. `name` says what the trace shows.
pub fn write_events_mcap(path: &Path, events: &[SensorEvent], name: &str) -> Result<usize, String> {
    let file = File::create(path).map_err(|e| e.to_string())?;
    let mut writer = Writer::new(BufWriter::new(file)).map_err(write_error)?;

    let schema = Arc::new(Schema {
        id: 1,
        name: SCHEMA_NAME.into(),
        encoding: "jsonschema".into(),
        data: br#"{"type":"object","title":"gekkzero.v1.raw","oneOf":[{"required":["Imu"]},{"required":["Baro"]},{"required":["Mag"]},{"required":["Speed"]},{"required":["CoarseAnchor"]},{"required":["Gnss"]},{"required":["RawGnss"]}]}"#
            .to_vec()
            .into(),
    });
    let channel = Arc::new(Channel {
        id: 1,
        topic: TOPIC_RAW.into(),
        schema: Some(schema),
        message_encoding: "json".into(),
        metadata: BTreeMap::from([
            ("scenario".into(), name.into()),
            ("frame".into(), "ENU/FLU".into()),
            ("version".into(), env!("CARGO_PKG_VERSION").into()),
        ]),
    });

    let mut written = 0usize;
    for ev in events {
        let seq = u32::try_from(written).map_err(|_| "MCAP sequence overflow (> u32::MAX)")?;
        let payload = wire::to_json(ev).map_err(|e| e.to_string())?;
        let msg = Message {
            channel: channel.clone(),
            sequence: seq,
            log_time: ev.mono_ns(),
            publish_time: ev.mono_ns(),
            data: payload.into(),
        };
        writer.write(&msg).map_err(write_error)?;
        written += 1;
    }
    writer.finish().map_err(write_error)?;
    Ok(written)
}

fn write_error(e: McapError) -> String {
    match e {
        // Its own text does not say that the disk is full.
        McapError::Io(e) => e.to_string(),
        e => e.to_string(),
    }
}

pub fn read_scenario_mcap(path: &Path) -> Result<Vec<SensorEvent>, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let meta = file.metadata().map_err(|e| e.to_string())?;
    if meta.len() > MAX_MCAP_BYTES {
        return Err(format!(
            "MCAP file {} bytes exceeds {MAX_MCAP_BYTES} byte safety cap",
            meta.len()
        ));
    }
    let mut file = file.take(MAX_MCAP_BYTES);
    // The lengths inside the file are untrusted: without a limit the reader allocates what they say.
    let mut reader = MessageReader::new_with_options(
        LinearReaderOptions::default()
            .with_validate_chunk_crcs(true)
            .with_validate_data_section_crc(true)
            .with_record_length_limit(MAX_MCAP_BYTES as usize),
    );
    let mut out = Vec::new();
    while let Some(event) = reader.next_event() {
        let msg = match event.map_err(|e| e.to_string())? {
            MessageReadEvent::ReadRequest(n) => {
                let read = file.read(reader.insert(n)).map_err(|e| e.to_string())?;
                reader.notify_read(read);
                continue;
            }
            MessageReadEvent::Message(msg) => msg,
        };
        if msg.channel.topic != TOPIC_RAW
            || msg.channel.message_encoding != "json"
            || msg.channel.schema.as_ref().map(|s| s.name.as_str()) != Some(SCHEMA_NAME)
        {
            continue;
        }
        let ev = wire::from_json(&msg.data).map_err(|e| format!("message {}: {e}", out.len()))?;
        out.push(ev);
    }
    Ok(out)
}

/// Reads a text file with one event per line, in the JSON form used inside the MCAP trace. An app
/// that cannot link this crate can log its sensor events like this.
pub fn read_events_jsonl(path: &Path) -> Result<Vec<SensorEvent>, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for (i, line) in BufReader::new(file).lines().enumerate() {
        let line = line.map_err(|e| format!("line {}: {e}", i + 1))?;
        // Some Windows editors put a byte-order mark in front of the text.
        let line = line.strip_prefix('\u{feff}').unwrap_or(&line);
        if !line.trim().is_empty() {
            let ev = wire::from_json(line.as_bytes()).map_err(|e| {
                // The parser sees one line at a time and would call each of them line 1.
                let reason = e.to_string().replace(" at line 1 column ", " at column ");
                format!("line {}: {reason}", i + 1)
            })?;
            out.push(ev);
        }
    }
    Ok(out)
}
