// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The few W3C WebDriver commands the tool sends to `safaridriver`, over
//! plain HTTP/1.1 to the driver on this computer's loopback address.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::process::{Child, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use volya_engine_common::{Result, cmd};

/// `safaridriver`, started on a free port of the loopback address and
/// stopped when dropped.
pub struct Driver {
    child: Child,
    port: u16,
}

impl Driver {
    pub fn start() -> Result<Self> {
        let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .and_then(|l| l.local_addr())
            .map_err(|e| format!("a free port: {e}"))?
            .port();
        let child = cmd("safaridriver", &["-p", &port.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("safaridriver: {e}"))?;
        let driver = Self { child, port };
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            match request(port, "GET", "/status", None, Duration::from_secs(5)) {
                Ok(_) => return Ok(driver),
                Err(e) if Instant::now() > deadline => return Err(format!("safaridriver: {e}")),
                Err(_) => thread::sleep(Duration::from_millis(250)),
            }
        }
    }

    /// A new session on device `udid`'s Safari, accepting the dev server's
    /// self-signed certificate.
    pub fn session(&self, udid: &str) -> Result<Session> {
        let capabilities = json!({"capabilities": {"alwaysMatch": {
            "browserName": "Safari",
            "platformName": "iOS",
            "acceptInsecureCerts": true,
            "safari:deviceUDID": udid,
        }}});
        let value = request(
            self.port,
            "POST",
            "/session",
            Some(&capabilities),
            Duration::from_secs(180),
        )?;
        let id = value["sessionId"]
            .as_str()
            .ok_or_else(|| format!("new session: no sessionId in {value}"))?;
        Ok(Session {
            port: self.port,
            id: id.to_owned(),
        })
    }
}

impl Drop for Driver {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A WebDriver session, deleted when dropped (Safari's window for it
/// closes, and with it what the session's page held).
pub struct Session {
    port: u16,
    id: String,
}

impl Session {
    fn call(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
        timeout: Duration,
    ) -> Result<Value> {
        request(
            self.port,
            method,
            &format!("/session/{}{path}", self.id),
            body,
            timeout,
        )
    }

    /// Opens `url` (returns once the page has loaded).
    pub fn open(&self, url: &str) -> Result {
        self.call(
            "POST",
            "/url",
            Some(&json!({ "url": url })),
            Duration::from_secs(120),
        )
        .map(drop)
    }

    /// Runs `script` (a function body) on the page; its return value.
    pub fn execute(&self, script: &str, timeout: Duration) -> Result<Value> {
        self.call(
            "POST",
            "/execute/sync",
            Some(&json!({ "script": script, "args": [] })),
            timeout,
        )
    }

    /// A touch tap at (`x`, `y`) in the viewport's CSS pixels: down, 50 ms,
    /// up (delivered as trusted `touchstart` and `touchend`).
    pub fn tap(&self, x: f64, y: f64) -> Result {
        let actions = json!({"actions": [{
            "type": "pointer",
            "id": "finger",
            "parameters": { "pointerType": "touch" },
            "actions": [
                { "type": "pointerMove", "x": x.round() as i64, "y": y.round() as i64, "origin": "viewport" },
                { "type": "pointerDown", "button": 0 },
                { "type": "pause", "duration": 50 },
                { "type": "pointerUp", "button": 0 },
            ],
        }]});
        self.call("POST", "/actions", Some(&actions), Duration::from_secs(30))
            .map(drop)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.call("DELETE", "", None, Duration::from_secs(60));
    }
}

/// Sends a request to the driver on `port`; the response's `value`, or its
/// WebDriver error.
fn request(
    port: u16,
    method: &str,
    path: &str,
    body: Option<&Value>,
    timeout: Duration,
) -> Result<Value> {
    let body = body.map(Value::to_string).unwrap_or_default();
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))
        .map_err(|e| format!("{method} {path}: {e}"))?;
    stream
        .set_read_timeout(Some(timeout))
        .map_err(|e| e.to_string())?;
    let head = format!(
        "{method} {path} HTTP/1.1\r\nHost: localhost:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream
        .write_all(head.as_bytes())
        .and_then(|()| stream.write_all(body.as_bytes()))
        .map_err(|e| format!("{method} {path}: {e}"))?;
    let mut response = Vec::new();
    stream
        .read_to_end(&mut response)
        .map_err(|e| format!("{method} {path}: {e}"))?;
    parse_response(&response).map_err(|e| format!("{method} {path}: {e}"))
}

/// A WebDriver response's `value`, or its error.
fn parse_response(response: &[u8]) -> Result<Value> {
    let text = String::from_utf8_lossy(response);
    let (head, body) = text
        .split_once("\r\n\r\n")
        .ok_or("no end of the response's headers")?;
    let status: u16 = head
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or("no status")?;
    let body = if head.lines().any(|l| {
        l.to_ascii_lowercase()
            .starts_with("transfer-encoding: chunked")
    }) {
        dechunk(body)?
    } else {
        body.to_owned()
    };
    let value: Value =
        serde_json::from_str(&body).map_err(|e| format!("HTTP {status}: {e}: {body}"))?;
    let value = value.get("value").cloned().unwrap_or(Value::Null);
    if status == 200 {
        Ok(value)
    } else {
        Err(format!(
            "HTTP {status}: {} {}",
            value["error"].as_str().unwrap_or(""),
            value["message"].as_str().unwrap_or("")
        ))
    }
}

fn dechunk(mut body: &str) -> Result<String> {
    let mut out = String::new();
    loop {
        let (size, rest) = body.split_once("\r\n").ok_or("a truncated chunk")?;
        let size =
            usize::from_str_radix(size.trim(), 16).map_err(|e| format!("chunk size: {e}"))?;
        if size == 0 {
            return Ok(out);
        }
        out.push_str(rest.get(..size).ok_or("a truncated chunk")?);
        body = rest.get(size + 2..).ok_or("a truncated chunk")?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_value_or_an_error() {
        let ok = b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n{\"value\":{\"sessionId\":\"a\"}}";
        assert_eq!(parse_response(ok).unwrap()["sessionId"], "a");
        let chunked = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\n{\"va\r\n9\r\nlue\":null\r\n1\r\n}\r\n0\r\n\r\n";
        assert_eq!(parse_response(chunked).unwrap(), Value::Null);
        let error = b"HTTP/1.1 404 Not Found\r\n\r\n{\"value\":{\"error\":\"no such window\",\"message\":\"gone\"}}";
        assert_eq!(
            parse_response(error).unwrap_err(),
            "HTTP 404: no such window gone"
        );
    }
}
