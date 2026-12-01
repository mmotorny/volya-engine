// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The game's videos: Ogg Theora (public formats; Ogg via `ogg`, Theora via
//! `theora_nrp`, a port of libtheora's decoder). Yields whole decoded (coded)
//! Y'CbCr frames; [`Frame::texture_planes`] is the part that becomes a video
//! texture (docs/behavior/startup.md 6.6), [`Frame::picture_planes`] the
//! picture region as the Theora specification crops it.

use std::io::{self, Read, Seek, SeekFrom};

use theora_nrp::{Comment, DecCtx, Info, Packet, PixelFmt, SetupInfo, decode_headerin};

#[cfg(test)]
thread_local! {
    static DEC_ALLOCS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

fn alloc_decoder(info: &Info, setup: &SetupInfo) -> io::Result<DecCtx> {
    #[cfg(test)]
    DEC_ALLOCS.with(|n| n.set(n.get() + 1));
    DecCtx::alloc(info, setup)
        .ok_or_else(|| io::Error::new(io::ErrorKind::Unsupported, "unsupported Theora stream"))
}

/// Chroma subsampling of a video's frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chroma {
    /// Cb and Cr at half width and half height.
    Yuv420,
    /// Cb and Cr at half width.
    Yuv422,
    /// Cb and Cr at full resolution.
    Yuv444,
}

impl Chroma {
    /// Right shifts from luma to chroma dimensions: (x, y).
    fn shifts(self) -> (u32, u32) {
        match self {
            Self::Yuv420 => (1, 1),
            Self::Yuv422 => (1, 0),
            Self::Yuv444 => (0, 0),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VideoInfo {
    /// Picture size in pixels (the visible region).
    pub width: u32,
    pub height: u32,
    /// Coded frame size in pixels (multiples of 16).
    pub frame_width: u32,
    pub frame_height: u32,
    /// The header's picture offset, `pic_y` converted to count from the top
    /// of the coded frame (where the Theora specification puts the picture).
    pub pic_x: u32,
    pub pic_y: u32,
    pub chroma: Chroma,
    /// Frame rate as a fraction.
    pub fps_numerator: u32,
    pub fps_denominator: u32,
}

/// One plane of a frame, or a region of one.
#[derive(Clone, Copy, Debug)]
pub struct Plane<'a> {
    pub width: usize,
    pub height: usize,
    /// Bytes between the starts of successive rows in `data`.
    pub stride: usize,
    /// Starts at the region's first pixel; row `r` is
    /// `data[r * stride..r * stride + width]`.
    pub data: &'a [u8],
}

impl Plane<'_> {
    /// Row `r` of the region.
    pub fn row(&self, r: usize) -> &[u8] {
        &self.data[r * self.stride..r * self.stride + self.width]
    }

    /// The `width` × `height` region at column `x`, row `y`.
    fn region(&self, x: usize, y: usize, width: usize, height: usize) -> Self {
        assert!(
            x + width <= self.width && y + height <= self.height,
            "region"
        );
        let start = y * self.stride + x;
        let end = start + (height.max(1) - 1) * self.stride + width;
        Plane {
            width,
            height,
            stride: self.stride,
            data: &self.data[start..end],
        }
    }
}

/// A decoded frame: the whole coded frame's Y', Cb, Cr planes, rows from the
/// top.
#[derive(Clone, Copy, Debug)]
pub struct Frame<'a> {
    /// Index from the start of the video.
    pub number: u64,
    pub coded: [Plane<'a>; 3],
    pub chroma: Chroma,
    /// Picture size in pixels.
    pub width: u32,
    pub height: u32,
    /// The picture offset from the coded frame's top-left corner, as the
    /// Theora specification places the picture.
    pub pic_x: u32,
    pub pic_y: u32,
}

impl<'a> Frame<'a> {
    /// The planes of the picture-sized block at luma (`x`, `y`); the chroma
    /// regions hold every chroma sample a luma pixel of the block uses.
    fn block(&self, x: u32, y: u32) -> [Plane<'a>; 3] {
        let (sx, sy) = self.chroma.shifts();
        let mut i = 0;
        self.coded.map(|p| {
            let (sx, sy) = if i == 0 { (0, 0) } else { (sx, sy) };
            i += 1;
            let (x0, y0) = (x >> sx, y >> sy);
            let width = ((x + self.width + sx) >> sx) - x0;
            let height = ((y + self.height + sy) >> sy) - y0;
            p.region(x0 as usize, y0 as usize, width as usize, height as usize)
        })
    }

    /// What becomes the video texture (docs/behavior/startup.md 6.6): the
    /// top-left picture-width × picture-height block of the coded frame; the
    /// header's picture offset is ignored. For 4:2:0, chroma sample
    /// (⌊x / 2⌋, ⌊y / 2⌋) of these planes belongs to texel (x, y).
    pub fn texture_planes(&self) -> [Plane<'a>; 3] {
        self.block(0, 0)
    }

    /// The picture region at the header's offset, as the Theora
    /// specification (and libtheora, FFmpeg) crops it.
    pub fn picture_planes(&self) -> [Plane<'a>; 3] {
        self.block(self.pic_x, self.pic_y)
    }
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

/// A Theora video read from an Ogg file. Other streams in the file (audio)
/// are skipped.
pub struct TheoraVideo<R: Read + Seek> {
    reader: ogg::PacketReader<R>,
    serial: u32,
    decoder: DecCtx,
    first_granpos: i64,
    video: VideoInfo,
    /// Video packets seen, for the decoder's packet numbers.
    packets: i64,
    frames: u64,
}

impl<R: Read + Seek> TheoraVideo<R> {
    /// Reads the headers of the file's first Theora stream.
    pub fn open(reader: R) -> io::Result<Self> {
        let mut reader = ogg::PacketReader::new(reader);
        let (mut info, mut comment, mut setup) = (Info::new(), Comment::new(), None);
        let mut serial = None;
        let mut packets = 0;
        loop {
            let packet = reader
                .read_packet()
                .map_err(|e| invalid(format!("Ogg: {e}")))?
                .ok_or_else(|| invalid("no Theora stream"))?;
            if serial.is_some_and(|s| s != packet.stream_serial()) {
                continue;
            }
            let theora = Packet {
                packet: &packet.data,
                b_o_s: i64::from(packets == 0),
                packetno: packets,
                ..Packet::default()
            };
            match decode_headerin(&mut info, &mut comment, &mut setup, &theora) {
                // A header of this stream (3: info, 2: comment, 1: setup).
                read if read > 0 => {
                    serial = Some(packet.stream_serial());
                    packets += 1;
                    if read == 1 {
                        break;
                    }
                }
                // Some other stream's first packet: keep looking.
                read if read < 0 && serial.is_none() => {}
                _ => return Err(invalid("damaged Theora headers")),
            }
        }
        let setup = setup.ok_or_else(|| invalid("missing Theora setup header"))?;
        let chroma = match info.pixel_fmt {
            PixelFmt::Pf420 => Chroma::Yuv420,
            PixelFmt::Pf422 => Chroma::Yuv422,
            PixelFmt::Pf444 => Chroma::Yuv444,
            _ => return Err(invalid("reserved Theora pixel format")),
        };
        let decoder = alloc_decoder(&info, &setup)?;
        let shift = if (0..=31).contains(&info.keyframe_granule_shift) {
            info.keyframe_granule_shift
        } else {
            31
        };
        let first_granpos = if (
            info.version_major,
            info.version_minor,
            info.version_subminor,
        ) >= (3, 2, 1)
        {
            1i64 << shift
        } else {
            0
        };
        let video = VideoInfo {
            width: info.pic_width,
            height: info.pic_height,
            frame_width: info.frame_width,
            frame_height: info.frame_height,
            // `theora_nrp` already counts `pic_y` from the top.
            pic_x: info.pic_x,
            pic_y: info.pic_y,
            chroma,
            fps_numerator: info.fps_numerator,
            fps_denominator: info.fps_denominator,
        };
        Ok(Self {
            reader,
            serial: serial.ok_or_else(|| invalid("no Theora stream"))?,
            decoder,
            first_granpos,
            video,
            packets,
            frames: 0,
        })
    }

    pub fn info(&self) -> &VideoInfo {
        &self.video
    }

    /// Restarts from the first frame, reusing the allocated [`DecCtx`].
    pub fn rewind(&mut self) -> io::Result<()> {
        self.reader.seek_bytes(SeekFrom::Start(0))?;
        let _ = self.decoder.set_granpos(self.first_granpos);
        self.packets = 0;
        self.frames = 0;
        Ok(())
    }

    /// Decodes the next frame, or `None` at the end of the video.
    pub fn next_frame(&mut self) -> io::Result<Option<Frame<'_>>> {
        loop {
            let Some(packet) = self
                .reader
                .read_packet()
                .map_err(|e| invalid(format!("Ogg: {e}")))?
            else {
                return Ok(None);
            };
            if packet.stream_serial() != self.serial {
                continue;
            }
            let number = self.packets;
            self.packets += 1;
            if number < 3 {
                continue; // The headers, already read.
            }
            let theora = Packet {
                packet: &packet.data,
                packetno: number,
                ..Packet::default()
            };
            if self.decoder.packetin(&theora, None) < 0 {
                return Err(invalid(format!("damaged Theora frame {}", self.frames)));
            }
            break;
        }
        self.frames += 1;
        Ok(self.current_frame())
    }

    /// The most recently decoded frame in the current pass, or `None` before
    /// any frame is decoded in it.
    pub fn current_frame(&self) -> Option<Frame<'_>> {
        let number = self.frames.checked_sub(1)?;
        let coded = self.decoder.ycbcr_out().map(|p| Plane {
            width: p.width as usize,
            height: p.height as usize,
            stride: p.stride as usize,
            data: p.data,
        });
        let v = &self.video;
        Some(Frame {
            number,
            coded,
            chroma: v.chroma,
            width: v.width,
            height: v.height,
            pic_x: v.pic_x,
            pic_y: v.pic_y,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 16 × 16 coded 4:2:0 frame whose samples encode their position:
    /// luma = row × 16 + column, chroma = 128 + row × 8 + column.
    fn planes() -> [Vec<u8>; 3] {
        let luma = (0..16).flat_map(|r| (0..16).map(move |c| (r * 16 + c) as u8));
        let chroma = (0..8).flat_map(|r| (0..8).map(move |c| (128 + r * 8 + c) as u8));
        [luma.collect(), chroma.clone().collect(), chroma.collect()]
    }

    /// A 13 × 11 picture at header offset (2, 4) of the coded frame `data`.
    fn frame(data: &[Vec<u8>; 3]) -> Frame<'_> {
        let mut i = 0;
        Frame {
            number: 0,
            coded: data.each_ref().map(|d| {
                let side = if i == 0 { 16 } else { 8 };
                i += 1;
                Plane {
                    width: side,
                    height: side,
                    stride: side,
                    data: d,
                }
            }),
            chroma: Chroma::Yuv420,
            width: 13,
            height: 11,
            pic_x: 2,
            pic_y: 4,
        }
    }

    #[test]
    fn texture_is_the_top_left_block_of_the_coded_frame() {
        let data = planes();
        let [y, cb, cr] = frame(&data).texture_planes();
        assert_eq!((y.width, y.height), (13, 11));
        // Texel (x, y) is coded column x, row y; the offset is ignored.
        assert_eq!(y.row(0)[0], 0);
        assert_eq!(y.row(10)[12], 10 * 16 + 12);
        // Chroma for (⌊x / 2⌋, ⌊y / 2⌋) with x < 13, y < 11: 7 × 6 samples.
        for p in [cb, cr] {
            assert_eq!((p.width, p.height), (7, 6));
            assert_eq!(p.row(0)[0], 128);
            assert_eq!(p.row(5)[6], 128 + 5 * 8 + 6);
        }
    }

    #[test]
    fn picture_is_at_the_header_offset() {
        let data = planes();
        let [y, cb, _] = frame(&data).picture_planes();
        assert_eq!((y.width, y.height), (13, 11));
        assert_eq!(y.row(0)[0], 4 * 16 + 2);
        assert_eq!(cb.row(0)[0], 128 + 2 * 8 + 1);
    }

    #[derive(Default)]
    struct BitWriter {
        bytes: Vec<u8>,
        cur: u8,
        used: u8,
    }

    impl BitWriter {
        fn write(&mut self, value: u64, bits: u8) {
            for shift in (0..bits).rev() {
                let bit = ((value >> shift) & 1) as u8;
                self.cur = (self.cur << 1) | bit;
                self.used += 1;
                if self.used == 8 {
                    self.bytes.push(self.cur);
                    self.cur = 0;
                    self.used = 0;
                }
            }
        }

        fn write_bytes(&mut self, data: &[u8]) {
            for &b in data {
                self.write(u64::from(b), 8);
            }
        }

        fn finish(mut self) -> Vec<u8> {
            if self.used > 0 {
                self.bytes.push(self.cur << (8 - self.used));
            }
            self.bytes
        }
    }

    fn ogg_crc(data: &[u8]) -> u32 {
        let mut crc = 0u32;
        for &b in data {
            crc ^= u32::from(b) << 24;
            for _ in 0..8 {
                crc = if crc & 0x8000_0000 != 0 {
                    (crc << 1) ^ 0x04c1_1db7
                } else {
                    crc << 1
                };
            }
        }
        crc
    }

    fn mux_ogg(packets: &[Vec<u8>]) -> Vec<u8> {
        let mut out = Vec::new();
        for (i, pkt) in packets.iter().enumerate() {
            assert!(pkt.len() < 255);
            let mut header_type = 0u8;
            if i == 0 {
                header_type |= 0x02;
            }
            if i + 1 == packets.len() {
                header_type |= 0x04;
            }
            let granpos: u64 = if i < 3 { 0 } else { (i - 2) as u64 };
            let page_start = out.len();
            out.extend_from_slice(b"OggS");
            out.push(0);
            out.push(header_type);
            out.extend_from_slice(&granpos.to_le_bytes());
            out.extend_from_slice(&1u32.to_le_bytes());
            out.extend_from_slice(&(i as u32).to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            out.push(1);
            out.push(pkt.len() as u8);
            out.extend_from_slice(pkt);
            let crc = ogg_crc(&out[page_start..]);
            out[page_start + 22..page_start + 26].copy_from_slice(&crc.to_le_bytes());
        }
        out
    }

    /// Builds a 16×16 4:2:0 Ogg Theora stream with intra keyframe 0 followed by
    /// `frame_count - 1` `INTER_NOMV` P-frames that accumulate DC residuals across
    /// Y, Cb, and Cr planes.
    fn synthetic_theora(frame_count: usize) -> Vec<u8> {
        let mut id = BitWriter::default();
        id.write(0x80, 8);
        id.write_bytes(b"theora");
        id.write(3, 8);
        id.write(2, 8);
        id.write(1, 8);
        id.write(1, 16); // frame_width = 16
        id.write(1, 16); // frame_height = 16
        id.write(16, 24); // pic_width = 16
        id.write(16, 24); // pic_height = 16
        id.write(0, 8); // pic_x
        id.write(0, 8); // pic_y
        id.write(25, 32); // fps_numerator
        id.write(1, 32); // fps_denominator
        id.write(1, 24); // aspect_numerator
        id.write(1, 24); // aspect_denominator
        id.write(0, 8); // colorspace
        id.write(0, 24); // target_bitrate
        id.write(0, 6); // quality
        id.write(6, 5); // keyframe_granule_shift
        id.write(0, 2); // pixel_fmt = 4:2:0
        id.write(0, 3); // reserved

        let mut comment = Vec::with_capacity(15);
        comment.push(0x81);
        comment.extend_from_slice(b"theora");
        comment.extend_from_slice(&0u32.to_le_bytes());
        comment.extend_from_slice(&0u32.to_le_bytes());

        let mut setup = BitWriter::default();
        setup.write(0x82, 8);
        setup.write_bytes(b"theora");
        setup.write(0, 3);
        setup.write(0, 4);
        setup.write(0, 64);
        setup.write(0, 4);
        setup.write(0, 64);
        setup.write(0, 9);
        for _ in 0..64 {
            setup.write(16, 8);
        }
        setup.write(62, 6);
        for i in 1..6 {
            setup.write(0, 1);
            if i >= 3 {
                setup.write(0, 1);
            }
        }
        // 80 two-leaf Huffman trees: bit 0 -> EOB1 (token 0), bit 1 -> +1 (token 9).
        for _ in 0..80 {
            setup.write(0, 1);
            setup.write(1, 1);
            setup.write(0, 5);
            setup.write(1, 1);
            setup.write(9, 5);
        }

        let mut packets = vec![id.finish(), comment, setup.finish()];
        for k in 0..frame_count {
            let mut f = BitWriter::default();
            f.write(0, 1); // data packet
            if k == 0 {
                f.write(0, 1); // INTRA
                f.write(0, 6); // qi = 0
                f.write(0, 1); // single qi
                f.write(0, 3); // reserved
            } else {
                f.write(1, 1); // INTER
                f.write(0, 6); // qi = 0
                f.write(0, 1); // single qi
                f.write(0, 1); // partial_sb_flags: false
                f.write(0b11_1111, 6);
                f.write(0, 12);
                f.write(1, 1); // coded_sb_flags: true across Y, Cb, Cr superblocks
                f.write(0b11_1111, 6);
                f.write(0, 12);
                f.write(5, 3); // mode scheme 5 (bit 0 = INTER_NOMV)
                f.write(0, 1); // macroblock 0 = INTER_NOMV
                f.write(0, 1); // mv scheme
            }
            f.write(0, 8); // DC Huffman tables [0, 0]
            // 6 fragments (4 Y, 1 Cb, 1 Cr): vary residuals across frames and planes.
            f.write(1, 1);
            f.write(u64::from(k % 2 == 0), 1);
            f.write(u64::from(k % 3 == 0), 1);
            f.write(0, 1);
            f.write(1, 1);
            f.write(u64::from(k % 2 == 1), 1);
            f.write(0, 8); // AC Huffman tables [0, 0]
            f.write(0, 6); // EOB1 for AC coefficients
            packets.push(f.finish());
        }
        mux_ogg(&packets)
    }

    fn copy_planes(planes: [Plane<'_>; 3]) -> [Vec<u8>; 3] {
        planes.map(|p| {
            (0..p.height)
                .flat_map(|r| p.row(r).iter().copied())
                .collect()
        })
    }

    #[test]
    fn rewind_reuses_decoder_without_allocating_and_matches_fresh_decode() {
        let stream = synthetic_theora(6);

        // Reference pass from a freshly opened `TheoraVideo`, verifying `open`
        // allocates `DecCtx` once.
        DEC_ALLOCS.with(|n| n.set(0));
        let mut fresh = TheoraVideo::open(std::io::Cursor::new(stream.as_slice())).unwrap();
        assert_eq!(DEC_ALLOCS.with(|n| n.get()), 1);
        let mut expected = Vec::new();
        while let Some(frame) = fresh.next_frame().unwrap() {
            expected.push((
                copy_planes(frame.coded),
                copy_planes(frame.picture_planes()),
            ));
        }
        assert_eq!(expected.len(), 6);
        // Confirm Y, Cb, and Cr evolve across the INTER_NOMV P-frames.
        assert_ne!(expected[0].0[0], expected[5].0[0]);
        assert_ne!(expected[0].0[1], expected[5].0[1]);
        assert_ne!(expected[0].0[2], expected[5].0[2]);

        // Decode pass 0 -> rewind -> pass 1 -> rewind -> pass 2 on one `TheoraVideo`.
        DEC_ALLOCS.with(|n| n.set(0));
        let mut video = TheoraVideo::open(std::io::Cursor::new(stream.as_slice())).unwrap();
        assert_eq!(DEC_ALLOCS.with(|n| n.get()), 1);

        let mut pass0_ptrs = Vec::new();
        for pass in 0..3 {
            if pass > 0 {
                video.rewind().unwrap();
                assert_eq!(DEC_ALLOCS.with(|n| n.get()), 1, "pass {pass} rewind");
                assert!(video.current_frame().is_none());
            }
            let mut got = Vec::new();
            while let Some(frame) = video.next_frame().unwrap() {
                let ptr = frame.coded[0].data.as_ptr() as usize;
                if pass == 0 {
                    if !pass0_ptrs.contains(&ptr) {
                        pass0_ptrs.push(ptr);
                    }
                } else {
                    assert!(
                        pass0_ptrs.contains(&ptr),
                        "pass {pass} frame {} allocated a new reference buffer",
                        frame.number
                    );
                }
                got.push((
                    copy_planes(frame.coded),
                    copy_planes(frame.picture_planes()),
                ));
            }
            assert_eq!(got, expected, "pass {pass} Y/Cb/Cr planes mismatch");
        }
        assert_eq!(DEC_ALLOCS.with(|n| n.get()), 1);
    }
}
