// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! A TCP connection to a port on the tethered iPhone through macOS's
//! `usbmuxd` (`/var/run/usbmuxd`), as `iproxy` makes for Appium's
//! WebDriverAgent: each message is a 16-byte little-endian header (length,
//! version 1, type 8 for a property list, tag) and an XML property list;
//! after a `Connect` answered with `Result` 0 the socket is the device port's.

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;

use volya_engine_common::Result;

const SOCKET: &str = "/var/run/usbmuxd";

fn plist(body: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>{body}<key>ClientVersionString</key><string>volya-engine</string><key>ProgName</key><string>volya-engine-iphone</string></dict></plist>"#
    )
}

fn send(stream: &mut UnixStream, body: &str) -> Result<String> {
    let payload = plist(body);
    let mut message = Vec::with_capacity(16 + payload.len());
    for word in [16 + payload.len() as u32, 1, 8, 1] {
        message.extend(word.to_le_bytes());
    }
    message.extend(payload.as_bytes());
    let io = |e: std::io::Error| format!("usbmuxd: {e}");
    stream.write_all(&message).map_err(io)?;
    let mut header = [0u8; 16];
    stream.read_exact(&mut header).map_err(io)?;
    let length = u32::from_le_bytes([header[0], header[1], header[2], header[3]]) as usize;
    let mut answer = vec![0u8; length.saturating_sub(16)];
    stream.read_exact(&mut answer).map_err(io)?;
    Ok(String::from_utf8_lossy(&answer).into_owned())
}

/// usbmuxd's device id of device `udid` (its serial number is the UDID
/// without its dash) in a `ListDevices` answer.
fn device_id(list: &str, udid: &str) -> Option<u64> {
    let serial = format!("<string>{}</string>", udid.replace('-', ""));
    let at = list.find(&serial)?;
    let key = "<key>DeviceID</key>";
    integer_after(&list[list[..at].rfind(key)?..], key)
}

/// The integer following the first `key` in `text`.
fn integer_after(text: &str, key: &str) -> Option<u64> {
    let start = text.find(key)? + key.len();
    let value = text[start..].trim_start().strip_prefix("<integer>")?;
    value[..value.find('<')?].parse().ok()
}

/// A stream to TCP `port` on device `udid`.
pub fn connect(udid: &str, port: u16) -> Result<UnixStream> {
    let open = || UnixStream::connect(SOCKET).map_err(|e| format!("{SOCKET}: {e}"));
    let list = send(
        &mut open()?,
        "<key>MessageType</key><string>ListDevices</string>",
    )?;
    let id = device_id(&list, udid).ok_or("usbmuxd doesn't list the iPhone")?;
    let mut stream = open()?;
    let answer = send(
        &mut stream,
        &format!(
            "<key>MessageType</key><string>Connect</string><key>DeviceID</key><integer>{id}</integer><key>PortNumber</key><integer>{}</integer>",
            port.swap_bytes()
        ),
    )?;
    if integer_after(&answer, "<key>Number</key>") != Some(0) {
        return Err(format!("usbmuxd refused port {port}"));
    }
    Ok(stream)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_device_id() {
        let list = "<dict><key>DeviceID</key><integer>3</integer><key>Properties</key><dict>\
            <key>DeviceID</key><integer>3</integer><key>SerialNumber</key><string>0000A1B2</string></dict></dict>";
        assert_eq!(device_id(list, "0000-A1B2"), Some(3));
        assert_eq!(device_id(list, "0000-FFFF"), None);
    }
}
