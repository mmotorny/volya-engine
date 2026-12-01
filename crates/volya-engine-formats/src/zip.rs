// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! A ZIP archive's writer, stored or DEFLATE-compressed (PKWARE's
//! APPNOTE.TXT: local file headers, the central directory and its end
//! record; no ZIP64, so under 4 GiB): Volya Engine's own archives, such as
//! session logs.

use std::borrow::Cow;

/// One file of an archive: its name (`/` between folders) and contents.
pub struct Entry<'a> {
    pub name: &'a str,
    pub bytes: &'a [u8],
}

/// A local date and time, as an archive's entries carry it (MS-DOS form:
/// years 1980–2107, seconds in steps of two).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modified {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

impl Modified {
    /// The MS-DOS time and date fields.
    fn dos(&self) -> (u16, u16) {
        let time =
            u16::from(self.hour) << 11 | u16::from(self.minute) << 5 | u16::from(self.second / 2);
        let year = self.year.clamp(1980, 2107) - 1980;
        let date = year << 9 | u16::from(self.month) << 5 | u16::from(self.day);
        (time, date)
    }
}

/// Bit 11 of the flags: the name is UTF-8.
const UTF8: u16 = 1 << 11;
/// APPNOTE compression method 0: stored without compression.
const METHOD_STORED: u16 = 0;
/// APPNOTE compression method 8: raw DEFLATE stream.
const METHOD_DEFLATE: u16 = 8;

/// CRC-32 as ZIP uses it (APPNOTE 4.4.7: polynomial 0xEDB88320,
/// reflected, starting from and ending with all bits inverted).
pub fn crc32(bytes: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut table = [0u32; 256];
        let mut i = 0;
        while i < 256 {
            let mut c = i as u32;
            let mut k = 0;
            while k < 8 {
                c = if c & 1 != 0 {
                    0xEDB8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
                k += 1;
            }
            table[i] = c;
            i += 1;
        }
        table
    };
    !bytes.iter().fold(!0u32, |c, &b| {
        TABLE[((c ^ u32::from(b)) & 0xff) as usize] ^ (c >> 8)
    })
}

/// Compresses `bytes` as a raw DEFLATE stream (no zlib header or trailer),
/// returning `Some(compressed)` only when strictly smaller than `bytes`.
fn raw_deflate_if_smaller(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.is_empty() {
        return None;
    }
    let mut deflate = zlib_rs::Deflate::new(6, false, 15);
    let cap = bytes.len();
    let mut out = vec![0u8; cap];
    match deflate.compress(bytes, &mut out, zlib_rs::DeflateFlush::Finish) {
        Ok(zlib_rs::Status::StreamEnd) => {
            let produced = deflate.total_out() as usize;
            if produced < bytes.len() {
                out.truncate(produced);
                Some(out)
            } else {
                None
            }
        }
        _ => None,
    }
}

fn write_archive(entries: &[Entry], modified: Modified, compress: bool) -> Vec<u8> {
    let (time, date) = modified.dos();
    let mut out = Vec::new();
    let mut central = Vec::new();
    for entry in entries {
        let offset = out.len() as u32;
        let crc = crc32(entry.bytes);
        let uncompressed_size = entry.bytes.len() as u32;
        let (method, version_needed, payload): (u16, u16, Cow<'_, [u8]>) =
            if compress && let Some(deflated) = raw_deflate_if_smaller(entry.bytes) {
                (METHOD_DEFLATE, 20, Cow::Owned(deflated))
            } else {
                (METHOD_STORED, 10, Cow::Borrowed(entry.bytes))
            };
        let compressed_size = payload.len() as u32;
        let name = entry.name.as_bytes();
        let flags = if entry.name.is_ascii() { 0 } else { UTF8 };
        // The fields both headers share, from "version needed" on.
        let mut common = Vec::with_capacity(26);
        for v in [version_needed, flags, method, time, date] {
            common.extend(v.to_le_bytes());
        }
        for v in [crc, compressed_size, uncompressed_size] {
            common.extend(v.to_le_bytes());
        }
        common.extend((name.len() as u16).to_le_bytes());
        common.extend(0u16.to_le_bytes());

        out.extend(0x0403_4b50u32.to_le_bytes());
        out.extend(&common);
        out.extend(name);
        out.extend(payload.as_ref());

        central.extend(0x0201_4b50u32.to_le_bytes());
        // Made by: MS-DOS attributes, APPNOTE 2.0.
        central.extend(20u16.to_le_bytes());
        central.extend(&common);
        // Comment length, disk number, internal and external attributes.
        for v in [0u16, 0, 0] {
            central.extend(v.to_le_bytes());
        }
        central.extend(0u32.to_le_bytes());
        central.extend(offset.to_le_bytes());
        central.extend(name);
    }
    let at = out.len() as u32;
    let count = entries.len() as u16;
    out.extend(&central);
    out.extend(0x0605_4b50u32.to_le_bytes());
    for v in [0u16, 0, count, count] {
        out.extend(v.to_le_bytes());
    }
    out.extend((central.len() as u32).to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out
}

/// The archive of `entries`, in their order, each stored as it is.
pub fn store(entries: &[Entry], modified: Modified) -> Vec<u8> {
    write_archive(entries, modified, false)
}

/// The archive of `entries`, in their order, each DEFLATE-compressed
/// (APPNOTE method 8, raw deflate stream) unless empty or not shrunk, in
/// which case stored uncompressed (method 0).
pub fn deflate(entries: &[Entry], modified: Modified) -> Vec<u8> {
    write_archive(entries, modified, true)
}

/// Reads a stored or raw-DEFLATE ZIP archive through its central directory,
/// verifying CRC-32 and uncompressed sizes.
pub fn read_entries(zip: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    if zip.len() < 22 {
        return Err("ZIP archive shorter than 22-byte EOCD".into());
    }
    let u16_at = |at: usize| u16::from_le_bytes([zip[at], zip[at + 1]]);
    let u32_at = |at: usize| u32::from_le_bytes([zip[at], zip[at + 1], zip[at + 2], zip[at + 3]]);
    let end = zip.len() - 22;
    if u32_at(end) != 0x0605_4b50 {
        return Err("missing EOCD signature".into());
    }
    let count = u16_at(end + 10) as usize;
    let cd_size = u32_at(end + 12) as usize;
    let mut at = u32_at(end + 16) as usize;
    if at.checked_add(cd_size) != Some(end) {
        return Err("central directory bounds mismatch".into());
    }
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        if at + 46 > end || u32_at(at) != 0x0201_4b50 {
            return Err("invalid central directory entry".into());
        }
        let method = u16_at(at + 10);
        let expected_crc = u32_at(at + 16);
        let comp_size = u32_at(at + 20) as usize;
        let uncomp_size = u32_at(at + 24) as usize;
        let name_len = u16_at(at + 28) as usize;
        let cd_extra = u16_at(at + 30) as usize;
        let cd_comment = u16_at(at + 32) as usize;
        let local = u32_at(at + 42) as usize;
        if at + 46 + name_len + cd_extra + cd_comment > end {
            return Err("truncated central directory entry".into());
        }
        let name = std::str::from_utf8(&zip[at + 46..at + 46 + name_len])
            .map_err(|e| format!("non-UTF-8 entry name: {e}"))?
            .to_owned();
        if local + 30 > at || u32_at(local) != 0x0403_4b50 {
            return Err("invalid local file header".into());
        }
        let data_start = local + 30 + u16_at(local + 26) as usize + u16_at(local + 28) as usize;
        let data_end = data_start
            .checked_add(comp_size)
            .filter(|&e| e <= at)
            .ok_or_else(|| "entry data out of bounds".to_owned())?;
        let raw = &zip[data_start..data_end];
        let bytes = match method {
            METHOD_STORED => {
                if comp_size != uncomp_size {
                    return Err("stored entry size mismatch".into());
                }
                raw.to_vec()
            }
            METHOD_DEFLATE => {
                let mut inflate = zlib_rs::Inflate::new(false, 15);
                let mut buf = vec![0u8; uncomp_size + 16];
                let status = inflate
                    .decompress(raw, &mut buf, zlib_rs::InflateFlush::Finish)
                    .map_err(|e| format!("inflate entry {name}: {e:?}"))?;
                if status != zlib_rs::Status::StreamEnd
                    || inflate.total_out() as usize != uncomp_size
                {
                    return Err(format!("entry {name}: inflated length mismatch"));
                }
                buf.truncate(uncomp_size);
                buf
            }
            other => return Err(format!("unsupported ZIP method {other}")),
        };
        if crc32(&bytes) != expected_crc {
            return Err(format!("entry {name}: CRC-32 mismatch"));
        }
        out.push((name, bytes));
        at += 46 + name_len + cd_extra + cd_comment;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u16_at(b: &[u8], at: usize) -> u16 {
        u16::from_le_bytes([b[at], b[at + 1]])
    }

    fn u32_at(b: &[u8], at: usize) -> u32 {
        u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
    }

    fn inflate_raw(compressed: &[u8], expected_len: usize) -> Vec<u8> {
        let mut inflate = zlib_rs::Inflate::new(false, 15);
        let mut out = vec![0u8; expected_len + 16];
        let status = inflate
            .decompress(compressed, &mut out, zlib_rs::InflateFlush::Finish)
            .expect("raw inflate");
        assert_eq!(status, zlib_rs::Status::StreamEnd);
        assert_eq!(inflate.total_in() as usize, compressed.len());
        let len = inflate.total_out() as usize;
        assert_eq!(len, expected_len);
        out.truncate(len);
        out
    }

    #[test]
    fn an_archive_reads_back_through_its_central_directory() {
        let modified = Modified {
            year: 2026,
            month: 11,
            day: 27,
            hour: 13,
            minute: 5,
            second: 9,
        };
        let entries = [
            Entry {
                name: "a.log",
                bytes: b"line\r\n",
            },
            Entry {
                name: "b.json",
                bytes: b"",
            },
        ];
        let zip = store(&entries, modified);
        let end = zip.len() - 22;
        assert_eq!(u32_at(&zip, end), 0x0605_4b50);
        assert_eq!(u16_at(&zip, end + 10), 2);
        let mut at = u32_at(&zip, end + 16) as usize;
        assert_eq!(at + u32_at(&zip, end + 12) as usize, end);
        for entry in &entries {
            assert_eq!(u32_at(&zip, at), 0x0201_4b50);
            assert_eq!(u16_at(&zip, at + 10), 0, "stored");
            assert_eq!(u16_at(&zip, at + 12), 13 << 11 | 5 << 5 | 4);
            assert_eq!(u16_at(&zip, at + 14), 46 << 9 | 11 << 5 | 27);
            assert_eq!(u32_at(&zip, at + 16), crc32(entry.bytes));
            let size = u32_at(&zip, at + 20) as usize;
            let name_len = u16_at(&zip, at + 28) as usize;
            assert_eq!(&zip[at + 46..at + 46 + name_len], entry.name.as_bytes());
            let local = u32_at(&zip, at + 42) as usize;
            assert_eq!(u32_at(&zip, local), 0x0403_4b50);
            assert_eq!(zip[local + 14..local + 26], zip[at + 16..at + 28]);
            let data = local + 30 + u16_at(&zip, local + 26) as usize;
            assert_eq!(&zip[data..data + size], entry.bytes);
            at += 46 + name_len;
        }
        // CRC-32's check value, and crc32fast's agreeing.
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        assert_eq!(crc32(b"line\r\n"), crc32fast::hash(b"line\r\n"));
    }

    #[test]
    fn deflate_compresses_shrinkable_entries_and_stores_others() {
        let modified = Modified {
            year: 2026,
            month: 11,
            day: 30,
            hour: 9,
            minute: 30,
            second: 14,
        };
        let trace_json = "{\"traceEvents\":[{\"ph\":\"i\",\"name\":\"session\",\"pid\":1,\"tid\":1,\"ts\":100}]}\n"
            .repeat(64);
        let entries = [
            Entry {
                name: "performance-log.json",
                bytes: trace_json.as_bytes(),
            },
            Entry {
                name: "xray_player.log",
                bytes: b"x",
            },
            Entry {
                name: "empty.txt",
                bytes: b"",
            },
        ];
        let zip = deflate(&entries, modified);
        let end = zip.len() - 22;
        assert_eq!(u32_at(&zip, end), 0x0605_4b50);
        assert_eq!(u16_at(&zip, end + 10), entries.len() as u16);

        let mut at = u32_at(&zip, end + 16) as usize;
        assert_eq!(at + u32_at(&zip, end + 12) as usize, end);
        for (idx, entry) in entries.iter().enumerate() {
            assert_eq!(u32_at(&zip, at), 0x0201_4b50);
            let version_needed = u16_at(&zip, at + 6);
            let method = u16_at(&zip, at + 10);
            let crc = u32_at(&zip, at + 16);
            let compressed_size = u32_at(&zip, at + 20) as usize;
            let uncompressed_size = u32_at(&zip, at + 24) as usize;
            let name_len = u16_at(&zip, at + 28) as usize;
            let local = u32_at(&zip, at + 42) as usize;

            assert_eq!(uncompressed_size, entry.bytes.len());
            assert_eq!(crc, crc32(entry.bytes));
            assert_eq!(&zip[at + 46..at + 46 + name_len], entry.name.as_bytes());
            assert_eq!(u32_at(&zip, local), 0x0403_4b50);
            assert_eq!(zip[local + 4..local + 26], zip[at + 6..at + 28]);

            let data = local + 30 + u16_at(&zip, local + 26) as usize;
            let raw = &zip[data..data + compressed_size];
            if idx == 0 {
                assert_eq!(method, METHOD_DEFLATE);
                assert_eq!(version_needed, 20);
                assert!(compressed_size < uncompressed_size);
                let inflated = inflate_raw(raw, uncompressed_size);
                assert_eq!(inflated, entry.bytes);
            } else {
                assert_eq!(method, METHOD_STORED);
                assert_eq!(version_needed, 10);
                assert_eq!(compressed_size, uncompressed_size);
                assert_eq!(raw, entry.bytes);
            }
            at += 46 + name_len;
        }
    }
}
