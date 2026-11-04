//! A ZIP writer for the tests of this crate. It builds an archive byte by
//! byte, so that every structure can be shaped, and broken, on purpose.

#![allow(dead_code)]

use dexrs_container::crc32;
use miniz_oxide::deflate::compress_to_vec;

pub const LOCAL_SIG: u32 = 0x0403_4B50;
pub const CENTRAL_SIG: u32 = 0x0201_4B50;
pub const EOCD_SIG: u32 = 0x0605_4B50;
pub const ZIP64_EOCD_SIG: u32 = 0x0606_4B50;
pub const ZIP64_LOCATOR_SIG: u32 = 0x0706_4B50;
pub const DESCRIPTOR_SIG: u32 = 0x0807_4B50;
pub const SENTINEL32: u32 = 0xFFFF_FFFF;
pub const SENTINEL16: u16 = 0xFFFF;

/// Sizes of the fixed parts of the structures.
pub const LOCAL_LEN: usize = 30;
pub const CENTRAL_LEN: usize = 46;
pub const EOCD_LEN: usize = 22;

/// One entry to write. The `local_*` and `central_*` fields override what
/// the writer would put in the respective header, to make them disagree.
#[derive(Clone, Debug)]
pub struct Entry {
    pub name: Vec<u8>,
    pub data: Vec<u8>,
    pub deflate: bool,
    /// Write a data descriptor and zero sizes and CRC in the local header.
    pub descriptor: bool,
    /// Write the sizes and offset as zip64 sentinels with extended
    /// information blocks.
    pub zip64: bool,
    /// Extra general purpose flags.
    pub flags: u16,
    pub method: Option<u16>,
    pub crc: Option<u32>,
    pub local_name: Option<Vec<u8>>,
    pub local_method: Option<u16>,
    pub local_crc: Option<u32>,
    pub local_sizes: Option<(u32, u32)>,
    pub central_sizes: Option<(u32, u32)>,
    pub local_extra: Vec<u8>,
    pub central_extra: Vec<u8>,
    pub comment: Vec<u8>,
    /// Where the central directory says the local header is, instead of
    /// where it was written.
    pub local_offset: Option<u64>,
    /// Write no local header and no data for this entry.
    pub skip_local: bool,
}

impl Entry {
    pub fn stored(name: &str, data: &[u8]) -> Self {
        Self {
            name: name.as_bytes().to_vec(),
            data: data.to_vec(),
            deflate: false,
            descriptor: false,
            zip64: false,
            flags: 0,
            method: None,
            crc: None,
            local_name: None,
            local_method: None,
            local_crc: None,
            local_sizes: None,
            central_sizes: None,
            local_extra: Vec::new(),
            central_extra: Vec::new(),
            comment: Vec::new(),
            local_offset: None,
            skip_local: false,
        }
    }

    pub fn deflated(name: &str, data: &[u8]) -> Self {
        Self {
            deflate: true,
            ..Self::stored(name, data)
        }
    }

    pub fn compressed(&self) -> Vec<u8> {
        if self.deflate {
            compress_to_vec(&self.data, 6)
        } else {
            self.data.clone()
        }
    }

    pub fn crc(&self) -> u32 {
        self.crc.unwrap_or_else(|| crc32(&self.data))
    }

    fn method_code(&self) -> u16 {
        self.method.unwrap_or(u16::from(self.deflate) * 8)
    }

    fn flags(&self) -> u16 {
        self.flags | if self.descriptor { 1 << 3 } else { 0 }
    }

    fn version(&self) -> u16 {
        if self.zip64 { 45 } else { 20 }
    }

    /// The length of the local header with its name and extra field: where
    /// the data starts, relative to the header.
    pub fn local_header_len(&self) -> usize {
        let name = self.local_name.as_ref().unwrap_or(&self.name);
        let zip64_block = if self.local_sizes.is_none() && !self.descriptor && self.zip64 {
            20
        } else {
            0
        };
        LOCAL_LEN + name.len() + zip64_block + self.local_extra.len()
    }

    /// The local header, the data and the data descriptor if any.
    pub fn local_bytes(&self) -> Vec<u8> {
        let compressed = self.compressed();
        let (csize, usize_) = (compressed.len() as u64, self.data.len() as u64);
        let mut h = Vec::new();
        h.extend(LOCAL_SIG.to_le_bytes());
        h.extend(self.version().to_le_bytes());
        h.extend(self.flags().to_le_bytes());
        h.extend(
            self.local_method
                .unwrap_or(self.method_code())
                .to_le_bytes(),
        );
        h.extend(0u16.to_le_bytes());
        h.extend(0x0021u16.to_le_bytes());
        let crc = if self.descriptor {
            0
        } else {
            self.local_crc.unwrap_or(self.crc())
        };
        h.extend(crc.to_le_bytes());
        let mut extra = Vec::new();
        let sizes = if let Some(s) = self.local_sizes {
            s
        } else if self.descriptor {
            (0, 0)
        } else if self.zip64 {
            extra.extend(1u16.to_le_bytes());
            extra.extend(16u16.to_le_bytes());
            extra.extend(usize_.to_le_bytes());
            extra.extend(csize.to_le_bytes());
            (SENTINEL32, SENTINEL32)
        } else {
            (csize as u32, usize_ as u32)
        };
        extra.extend(&self.local_extra);
        h.extend(sizes.0.to_le_bytes());
        h.extend(sizes.1.to_le_bytes());
        let name = self.local_name.as_ref().unwrap_or(&self.name);
        h.extend((name.len() as u16).to_le_bytes());
        h.extend((extra.len() as u16).to_le_bytes());
        h.extend(name);
        h.extend(extra);
        h.extend(&compressed);
        if self.descriptor {
            h.extend(DESCRIPTOR_SIG.to_le_bytes());
            h.extend(self.crc().to_le_bytes());
            if self.zip64 {
                h.extend(csize.to_le_bytes());
                h.extend(usize_.to_le_bytes());
            } else {
                h.extend((csize as u32).to_le_bytes());
                h.extend((usize_ as u32).to_le_bytes());
            }
        }
        h
    }

    /// The central directory record, pointing at `local_offset`.
    pub fn central_bytes(&self, local_offset: u64) -> Vec<u8> {
        let csize = self.compressed().len() as u64;
        let usize_ = self.data.len() as u64;
        let mut h = Vec::new();
        h.extend(CENTRAL_SIG.to_le_bytes());
        h.extend(self.version().to_le_bytes());
        h.extend(self.version().to_le_bytes());
        h.extend(self.flags().to_le_bytes());
        h.extend(self.method_code().to_le_bytes());
        h.extend(0u16.to_le_bytes());
        h.extend(0x0021u16.to_le_bytes());
        h.extend(self.crc().to_le_bytes());
        let mut extra = Vec::new();
        let (sizes, offset) = if let Some(s) = self.central_sizes {
            (s, local_offset as u32)
        } else if self.zip64 {
            extra.extend(1u16.to_le_bytes());
            extra.extend(24u16.to_le_bytes());
            extra.extend(usize_.to_le_bytes());
            extra.extend(csize.to_le_bytes());
            extra.extend(local_offset.to_le_bytes());
            ((SENTINEL32, SENTINEL32), SENTINEL32)
        } else {
            ((csize as u32, usize_ as u32), local_offset as u32)
        };
        extra.extend(&self.central_extra);
        h.extend(sizes.0.to_le_bytes());
        h.extend(sizes.1.to_le_bytes());
        h.extend((self.name.len() as u16).to_le_bytes());
        h.extend((extra.len() as u16).to_le_bytes());
        h.extend((self.comment.len() as u16).to_le_bytes());
        h.extend(0u16.to_le_bytes());
        h.extend(0u16.to_le_bytes());
        h.extend(0u32.to_le_bytes());
        h.extend(offset.to_le_bytes());
        h.extend(&self.name);
        h.extend(extra);
        h.extend(&self.comment);
        h
    }
}

/// Where the writer put things, for patching an archive afterwards.
#[derive(Debug, Clone)]
pub struct Layout {
    pub local_offsets: Vec<usize>,
    /// Where each entry's data starts.
    pub data_offsets: Vec<usize>,
    pub central_offsets: Vec<usize>,
    pub cd_offset: usize,
    pub cd_size: usize,
    pub zip64_eocd_offset: Option<usize>,
    pub eocd_offset: usize,
}

#[derive(Debug, Clone, Default)]
pub struct ZipBuilder {
    entries: Vec<Entry>,
    comment: Vec<u8>,
    zip64: bool,
    gap: Vec<u8>,
}

impl ZipBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn entry(mut self, entry: Entry) -> Self {
        self.entries.push(entry);
        self
    }

    #[must_use]
    pub fn comment(mut self, comment: &[u8]) -> Self {
        self.comment = comment.to_vec();
        self
    }

    /// Bytes to write between the last entry and the central directory, as
    /// the APK Signing Block of a v2-signed application sits there.
    #[must_use]
    pub fn gap(mut self, bytes: &[u8]) -> Self {
        self.gap = bytes.to_vec();
        self
    }

    /// Write the zip64 end of central directory record and locator, with
    /// sentinels in the end of central directory record.
    #[must_use]
    pub fn zip64(mut self) -> Self {
        self.zip64 = true;
        self
    }

    pub fn build(&self) -> Vec<u8> {
        self.build_with_layout().0
    }

    pub fn build_with_layout(&self) -> (Vec<u8>, Layout) {
        let mut out = Vec::new();
        let mut local_offsets = Vec::new();
        let mut data_offsets = Vec::new();
        for e in &self.entries {
            if e.skip_local {
                let at = e.local_offset.unwrap_or(0) as usize;
                local_offsets.push(at);
                data_offsets.push(at + e.local_header_len());
                continue;
            }
            local_offsets.push(out.len());
            data_offsets.push(out.len() + e.local_header_len());
            out.extend(e.local_bytes());
        }
        out.extend(&self.gap);
        let cd_offset = out.len();
        let mut central_offsets = Vec::new();
        for (i, e) in self.entries.iter().enumerate() {
            central_offsets.push(out.len());
            let offset = e.local_offset.unwrap_or(local_offsets[i] as u64);
            out.extend(e.central_bytes(offset));
        }
        let cd_size = out.len() - cd_offset;
        let n = self.entries.len();
        let zip64 = self.zip64 || n >= 0xFFFF;
        let mut zip64_eocd_offset = None;
        if zip64 {
            let record_at = out.len();
            zip64_eocd_offset = Some(record_at);
            out.extend(ZIP64_EOCD_SIG.to_le_bytes());
            out.extend(44u64.to_le_bytes());
            out.extend(45u16.to_le_bytes());
            out.extend(45u16.to_le_bytes());
            out.extend(0u32.to_le_bytes());
            out.extend(0u32.to_le_bytes());
            out.extend((n as u64).to_le_bytes());
            out.extend((n as u64).to_le_bytes());
            out.extend((cd_size as u64).to_le_bytes());
            out.extend((cd_offset as u64).to_le_bytes());
            out.extend(ZIP64_LOCATOR_SIG.to_le_bytes());
            out.extend(0u32.to_le_bytes());
            out.extend((record_at as u64).to_le_bytes());
            out.extend(1u32.to_le_bytes());
        }
        let eocd_offset = out.len();
        out.extend(EOCD_SIG.to_le_bytes());
        out.extend(0u16.to_le_bytes());
        out.extend(0u16.to_le_bytes());
        let n16 = if zip64 { SENTINEL16 } else { n as u16 };
        out.extend(n16.to_le_bytes());
        out.extend(n16.to_le_bytes());
        let size32 = if zip64 { SENTINEL32 } else { cd_size as u32 };
        let offset32 = if zip64 { SENTINEL32 } else { cd_offset as u32 };
        out.extend(size32.to_le_bytes());
        out.extend(offset32.to_le_bytes());
        out.extend((self.comment.len() as u16).to_le_bytes());
        out.extend(&self.comment);
        (
            out,
            Layout {
                local_offsets,
                data_offsets,
                central_offsets,
                cd_offset,
                cd_size,
                zip64_eocd_offset,
                eocd_offset,
            },
        )
    }
}

pub fn put_u16(buf: &mut [u8], at: usize, v: u16) {
    buf[at..at + 2].copy_from_slice(&v.to_le_bytes());
}

pub fn put_u32(buf: &mut [u8], at: usize, v: u32) {
    buf[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

pub fn put_u64(buf: &mut [u8], at: usize, v: u64) {
    buf[at..at + 8].copy_from_slice(&v.to_le_bytes());
}

/// The bytes of a file of the external fixture set.
pub fn external(name: &str) -> Vec<u8> {
    let path = dexrs_testkit::external_dir().join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// A fake APK Signing Block of `len` bytes (at least 44): its size, one
/// length-prefixed id-value pair of filler, the size again and the magic,
/// as v2 and v3 signing put one between the last entry and the central
/// directory.
pub fn signing_block(len: usize) -> Vec<u8> {
    assert!(
        len >= 44,
        "a signing block of {len} bytes has no room for a pair"
    );
    let value = len - 44;
    let size = (len - 8) as u64;
    let mut b = Vec::with_capacity(len);
    b.extend(size.to_le_bytes());
    b.extend(((4 + value) as u64).to_le_bytes());
    b.extend(0x4242_4242u32.to_le_bytes());
    b.extend(vec![0xA5; value]);
    b.extend(size.to_le_bytes());
    b.extend(b"APK Sig Block 42");
    assert_eq!(b.len(), len);
    b
}

/// The smallest valid DEX file of the fixture set, 1072 bytes.
pub fn tiny_dex() -> Vec<u8> {
    external("tiny.dex")
}

/// Whether `inner` is a sub-slice of `outer` in memory, not a copy.
pub fn is_within(inner: &[u8], outer: &[u8]) -> bool {
    let range = outer.as_ptr_range();
    range.contains(&inner.as_ptr()) && inner.as_ptr_range().end <= range.end
}
