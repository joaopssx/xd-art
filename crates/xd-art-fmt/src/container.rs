//! The `.xda` container: a header, then chunks.
//!
//! ```text
//! file   = magic version reserved chunk*
//! magic  = 89 58 44 41 0D 0A 1A 0A          ("\x89XDA\r\n\x1a\n")
//! chunk  = kind[4] flags:u8 length:u32 payload[length] crc:u32
//! ```
//!
//! Numbers are little endian. `flags` bit 0 means the payload is zlib compressed;
//! other bits are reserved and must be 0. `crc` is the CRC-32 (the one PNG and zip use)
//! of the stored payload. The last chunk is `END `. The layout of each chunk's payload
//! is in `docs/studio/format-xda.md`.
//!
//! The magic number starts with a byte above 127 and holds a CR LF and a Ctrl-Z, so a
//! file mangled by a text transfer is caught at the first read, the way PNG does it.
//!
//! Reading checks every length against what is left of the file and against
//! [`Limits`] before allocating anything, and decompresses with a size cap, so a
//! damaged or hostile file costs at most the configured memory and returns an error.

use crate::{Error, Result};

/// The first eight bytes of every `.xda` file.
pub const MAGIC: [u8; 8] = *b"\x89XDA\r\n\x1a\n";

/// The format version this code writes and the highest it reads.
pub const VERSION: u16 = 1;

/// Chunk flag: the payload is zlib compressed.
pub const COMPRESSED: u8 = 1;

/// How much a reader may allocate for one file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Bytes of chunk payloads in all, after decompression.
    pub bytes: usize,
    /// Number of chunks.
    pub chunks: usize,
    /// Largest sprite or image side.
    pub side: u32,
}

impl Default for Limits {
    /// 1 GiB of data, a million chunks, sides up to 8192 like the document itself.
    fn default() -> Self {
        Self {
            bytes: 1 << 30,
            chunks: 1 << 20,
            side: 8192,
        }
    }
}

/// One chunk, its payload already decompressed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chunk {
    /// Four ASCII letters.
    pub kind: [u8; 4],
    /// The payload.
    pub data: Vec<u8>,
}

/// The CRC-32 of `data`, reflected, polynomial 0xEDB88320.
#[must_use]
pub fn crc32(data: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut t = [0u32; 256];
        let mut i = 0;
        while i < 256 {
            let mut c = i as u32;
            let mut k = 0;
            while k < 8 {
                c = if c & 1 == 1 {
                    0xEDB8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
                k += 1;
            }
            t[i] = c;
            i += 1;
        }
        t
    };
    !data.iter().fold(!0u32, |c, &b| {
        TABLE[((c ^ u32::from(b)) & 0xff) as usize] ^ (c >> 8)
    })
}

/// Builds a file chunk by chunk.
#[derive(Debug)]
pub struct Writer {
    out: Vec<u8>,
}

impl Default for Writer {
    fn default() -> Self {
        let mut out = MAGIC.to_vec();
        out.extend_from_slice(&VERSION.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        Self { out }
    }
}

impl Writer {
    /// Adds a chunk; with `compress`, its payload is stored deflated when that is
    /// smaller.
    pub fn chunk(&mut self, kind: [u8; 4], data: &[u8], compress: bool) {
        let packed = compress.then(|| miniz_oxide::deflate::compress_to_vec_zlib(data, 6));
        let (flags, stored) = match &packed {
            Some(p) if p.len() < data.len() => (COMPRESSED, p.as_slice()),
            _ => (0, data),
        };
        self.out.extend_from_slice(&kind);
        self.out.push(flags);
        self.out
            .extend_from_slice(&(stored.len() as u32).to_le_bytes());
        self.out.extend_from_slice(stored);
        self.out.extend_from_slice(&crc32(stored).to_le_bytes());
    }

    /// Adds the end chunk and returns the file.
    #[must_use]
    pub fn finish(mut self) -> Vec<u8> {
        self.chunk(*b"END ", &[], false);
        self.out
    }
}

/// Reads the chunks of a file, checking the header, every length, every CRC and the
/// limits. Returns the file's version and its chunks, the end chunk left out.
///
/// # Errors
///
/// Not an `.xda` file, a newer version, a damaged or cut off file, or more data than
/// `limits` allow.
pub fn read(file: &[u8], limits: &Limits) -> Result<(u16, Vec<Chunk>)> {
    if file.len() < 12 || file[..8] != MAGIC {
        return Err(Error::Format("not an xda file".into()));
    }
    let version = u16::from_le_bytes([file[8], file[9]]);
    if version > VERSION {
        return Err(Error::Version(version));
    }
    let mut at = 12;
    let mut chunks = Vec::new();
    let mut total = 0usize;
    loop {
        let head = file
            .get(at..at + 9)
            .ok_or_else(|| Error::Format("file ends inside a chunk".into()))?;
        let kind: [u8; 4] = [head[0], head[1], head[2], head[3]];
        let flags = head[4];
        let len = u32::from_le_bytes([head[5], head[6], head[7], head[8]]) as usize;
        at += 9;
        if flags & !COMPRESSED != 0 {
            return Err(Error::Format(format!(
                "unknown flags in chunk {}",
                name(kind)
            )));
        }
        let stored = file
            .get(at..at.saturating_add(len))
            .ok_or_else(|| Error::Format(format!("chunk {} is cut off", name(kind))))?;
        at += len;
        let crc = file
            .get(at..at + 4)
            .ok_or_else(|| Error::Format("file ends inside a chunk".into()))?;
        at += 4;
        if u32::from_le_bytes([crc[0], crc[1], crc[2], crc[3]]) != crc32(stored) {
            return Err(Error::Format(format!("chunk {} is damaged", name(kind))));
        }
        if &kind == b"END " {
            return Ok((version, chunks));
        }
        if chunks.len() >= limits.chunks {
            return Err(Error::TooLarge);
        }
        let room = limits.bytes.saturating_sub(total);
        let data = if flags & COMPRESSED != 0 {
            miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(stored, room).map_err(|e| {
                if e.status == miniz_oxide::inflate::TINFLStatus::HasMoreOutput {
                    Error::TooLarge
                } else {
                    Error::Format(format!("chunk {} does not decompress", name(kind)))
                }
            })?
        } else if stored.len() > room {
            return Err(Error::TooLarge);
        } else {
            stored.to_vec()
        };
        total += data.len();
        chunks.push(Chunk { kind, data });
    }
}

/// Like [`read`], but decompresses only the chunks whose kind is in `wanted` and only
/// checks the CRC of those; the rest are stepped over. For a quick look at a file
/// (size, frame count, thumbnail) without decoding its pixels.
///
/// # Errors
///
/// See [`read`].
pub fn scan(file: &[u8], wanted: &[[u8; 4]], limits: &Limits) -> Result<Vec<Chunk>> {
    if file.len() < 12 || file[..8] != MAGIC {
        return Err(Error::Format("not an xda file".into()));
    }
    let version = u16::from_le_bytes([file[8], file[9]]);
    if version > VERSION {
        return Err(Error::Version(version));
    }
    let mut at = 12;
    let mut out = Vec::new();
    loop {
        let head = file
            .get(at..at + 9)
            .ok_or_else(|| Error::Format("file ends inside a chunk".into()))?;
        let kind: [u8; 4] = [head[0], head[1], head[2], head[3]];
        let flags = head[4];
        let len = u32::from_le_bytes([head[5], head[6], head[7], head[8]]) as usize;
        at += 9;
        if &kind == b"END " {
            return Ok(out);
        }
        let stored = file
            .get(at..at.saturating_add(len))
            .ok_or_else(|| Error::Format(format!("chunk {} is cut off", name(kind))))?;
        let crc = file
            .get(at + len..at + len + 4)
            .ok_or_else(|| Error::Format("file ends inside a chunk".into()))?;
        at += len + 4;
        if !wanted.contains(&kind) {
            continue;
        }
        if u32::from_le_bytes([crc[0], crc[1], crc[2], crc[3]]) != crc32(stored) {
            return Err(Error::Format(format!("chunk {} is damaged", name(kind))));
        }
        let data = if flags & COMPRESSED != 0 {
            miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(stored, limits.bytes)
                .map_err(|_| Error::Format(format!("chunk {} does not decompress", name(kind))))?
        } else {
            stored.to_vec()
        };
        out.push(Chunk { kind, data });
    }
}

/// A chunk kind as text for messages.
#[must_use]
pub fn name(kind: [u8; 4]) -> String {
    kind.iter()
        .map(|&b| {
            if b.is_ascii_graphic() || b == b' ' {
                char::from(b)
            } else {
                '?'
            }
        })
        .collect()
}

/// Reads little endian values from a chunk payload, never past its end.
#[derive(Debug)]
pub struct Fields<'a> {
    data: &'a [u8],
    at: usize,
    kind: [u8; 4],
}

impl<'a> Fields<'a> {
    /// A reader at the start of `chunk`.
    #[must_use]
    pub fn new(chunk: &'a Chunk) -> Self {
        Self {
            data: &chunk.data,
            at: 0,
            kind: chunk.kind,
        }
    }

    /// `n` raw bytes.
    ///
    /// # Errors
    ///
    /// The payload ends first.
    pub fn bytes(&mut self, n: usize) -> Result<&'a [u8]> {
        let b = self
            .data
            .get(self.at..self.at.saturating_add(n))
            .ok_or_else(|| Error::Format(format!("chunk {} is too short", name(self.kind))))?;
        self.at += n;
        Ok(b)
    }

    /// One byte.
    ///
    /// # Errors
    ///
    /// The payload ends first.
    pub fn u8(&mut self) -> Result<u8> {
        Ok(self.bytes(1)?[0])
    }

    /// A little endian `u16`.
    ///
    /// # Errors
    ///
    /// The payload ends first.
    pub fn u16(&mut self) -> Result<u16> {
        let b = self.bytes(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    /// A little endian `u32`.
    ///
    /// # Errors
    ///
    /// The payload ends first.
    pub fn u32(&mut self) -> Result<u32> {
        let b = self.bytes(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// A little endian `i32`.
    ///
    /// # Errors
    ///
    /// The payload ends first.
    pub fn i32(&mut self) -> Result<i32> {
        Ok(self.u32()? as i32)
    }

    /// A UTF-8 string stored as a `u16` byte length and the bytes.
    ///
    /// # Errors
    ///
    /// The payload ends first, or the bytes are not UTF-8.
    pub fn str(&mut self) -> Result<String> {
        let n = usize::from(self.u16()?);
        let b = self.bytes(n)?;
        String::from_utf8(b.to_vec())
            .map_err(|_| Error::Format(format!("bad text in chunk {}", name(self.kind))))
    }

    /// Whether everything was read.
    #[must_use]
    pub fn done(&self) -> bool {
        self.at >= self.data.len()
    }
}

/// Appends little endian values to a payload.
pub trait Put {
    /// Appends a `u16`.
    fn put_u16(&mut self, v: u16);
    /// Appends a `u32`.
    fn put_u32(&mut self, v: u32);
    /// Appends an `i32`.
    fn put_i32(&mut self, v: i32);
    /// Appends a string as its `u16` byte length and the bytes, cut at 65535 bytes on a
    /// character boundary.
    fn put_str(&mut self, s: &str);
}

impl Put for Vec<u8> {
    fn put_u16(&mut self, v: u16) {
        self.extend_from_slice(&v.to_le_bytes());
    }

    fn put_u32(&mut self, v: u32) {
        self.extend_from_slice(&v.to_le_bytes());
    }

    fn put_i32(&mut self, v: i32) {
        self.extend_from_slice(&v.to_le_bytes());
    }

    fn put_str(&mut self, s: &str) {
        let mut end = s.len().min(usize::from(u16::MAX));
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        self.put_u16(end as u16);
        self.extend_from_slice(&s.as_bytes()[..end]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file() -> Vec<u8> {
        let mut w = Writer::default();
        w.chunk(*b"TEST", b"hello", false);
        w.chunk(*b"ZERO", &[0; 5000], true);
        w.finish()
    }

    #[test]
    fn crc_matches_the_standard_check_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn chunks_round_trip_and_compress() {
        let f = file();
        assert!(f.len() < 200, "5000 zeros compress: {}", f.len());
        let (v, chunks) = read(&f, &Limits::default()).unwrap();
        assert_eq!(v, VERSION);
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0].data, b"hello");
        assert_eq!(chunks[1].data.len(), 5000);
    }

    #[test]
    fn damage_is_reported_never_a_panic() {
        let f = file();
        for cut in 0..f.len() {
            assert!(read(&f[..cut], &Limits::default()).is_err(), "cut at {cut}");
        }
        for i in 0..f.len() {
            let mut g = f.clone();
            g[i] ^= 0x40;
            // Either refused or, for a flip that keeps everything consistent, read.
            let _ = read(&g, &Limits::default());
        }
        let mut newer = f.clone();
        newer[8] = 9;
        assert!(matches!(
            read(&newer, &Limits::default()),
            Err(Error::Version(9))
        ));
    }

    #[test]
    fn limits_stop_big_files() {
        let f = file();
        let tight = Limits {
            bytes: 1000,
            ..Limits::default()
        };
        assert!(matches!(read(&f, &tight), Err(Error::TooLarge)));
        let few = Limits {
            chunks: 1,
            ..Limits::default()
        };
        assert!(matches!(read(&f, &few), Err(Error::TooLarge)));
    }

    #[test]
    fn fields_stop_at_the_end() {
        let mut data = Vec::new();
        data.put_u16(7);
        data.put_i32(-3);
        data.put_str("café");
        let chunk = Chunk {
            kind: *b"TEST",
            data,
        };
        let mut f = Fields::new(&chunk);
        assert_eq!(f.u16().unwrap(), 7);
        assert_eq!(f.i32().unwrap(), -3);
        assert_eq!(f.str().unwrap(), "café");
        assert!(f.done());
        assert!(f.u8().is_err());
    }
}
