//! The helper's framing (`docs/DEOBF.md` §3.4): a 4-byte big-endian byte count, then that many
//! bytes of UTF-8 JSON. A count above the limit is a malformed frame, refused before anything is
//! allocated for it.

use std::io::{self, Read, Write};

/// The largest frame either side accepts: 256 MiB.
pub const MAX_FRAME: usize = 256 << 20;

/// Why no frame could be read.
#[derive(Debug)]
pub(crate) enum FrameError {
    /// The stream ended at a frame boundary: the other side closed it.
    Closed,
    /// The stream ended inside a frame.
    Truncated,
    /// The count is above the limit.
    Oversized {
        /// The count.
        len: u64,
        /// The limit.
        limit: usize,
    },
    /// Reading failed.
    Io(io::Error),
}

impl std::fmt::Display for FrameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Closed => f.write_str("the helper closed its output"),
            Self::Truncated => f.write_str("the helper's output ended inside a frame"),
            Self::Oversized { len, limit } => write!(
                f,
                "the helper announced a frame of {len} bytes, over the limit of {limit} bytes"
            ),
            Self::Io(e) => write!(f, "reading the helper's output: {e}"),
        }
    }
}

/// Writes one frame holding `payload` and flushes it.
///
/// # Errors
///
/// The write fails, or `payload` is longer than `limit` (then nothing is written).
pub(crate) fn write_frame(w: &mut impl Write, payload: &[u8], limit: usize) -> io::Result<()> {
    let len = u32::try_from(payload.len())
        .ok()
        .filter(|&n| n as usize <= limit)
        .ok_or_else(|| io::Error::other("frame over the limit"))?;
    w.write_all(&len.to_be_bytes())?;
    w.write_all(payload)?;
    w.flush()
}

/// Reads one frame of at most `limit` bytes. The buffer grows with the bytes that arrive, so
/// an announced count costs nothing until its bytes do.
pub(crate) fn read_frame(r: &mut impl Read, limit: usize) -> Result<Vec<u8>, FrameError> {
    let mut head = [0u8; 4];
    let mut got = 0;
    while got < head.len() {
        match r.read(head.get_mut(got..).unwrap_or_default()) {
            Ok(0) if got == 0 => return Err(FrameError::Closed),
            Ok(0) => return Err(FrameError::Truncated),
            Ok(n) => got += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(FrameError::Io(e)),
        }
    }
    let len = u32::from_be_bytes(head);
    if len as usize > limit {
        return Err(FrameError::Oversized {
            len: u64::from(len),
            limit,
        });
    }
    let mut payload = Vec::with_capacity((len as usize).min(1 << 16));
    let read = r
        .take(u64::from(len))
        .read_to_end(&mut payload)
        .map_err(FrameError::Io)?;
    if read != len as usize {
        return Err(FrameError::Truncated);
    }
    Ok(payload)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round_trip_and_end_cleanly() {
        let mut buf = Vec::new();
        write_frame(&mut buf, b"{\"id\":1}", MAX_FRAME).unwrap();
        write_frame(&mut buf, b"", MAX_FRAME).unwrap();
        assert_eq!(&buf[..4], &[0, 0, 0, 8]);
        let mut r = &buf[..];
        assert_eq!(read_frame(&mut r, MAX_FRAME).unwrap(), b"{\"id\":1}");
        assert_eq!(read_frame(&mut r, MAX_FRAME).unwrap(), b"");
        assert!(matches!(
            read_frame(&mut r, MAX_FRAME),
            Err(FrameError::Closed)
        ));
    }

    #[test]
    fn short_and_oversized_frames_are_errors() {
        let mut r: &[u8] = &[0, 0];
        assert!(matches!(
            read_frame(&mut r, MAX_FRAME),
            Err(FrameError::Truncated)
        ));
        let mut r: &[u8] = &[0, 0, 0, 5, b'a'];
        assert!(matches!(
            read_frame(&mut r, MAX_FRAME),
            Err(FrameError::Truncated)
        ));
        // 0xffffffff is refused from the count alone.
        let mut r: &[u8] = &[0xff, 0xff, 0xff, 0xff];
        let e = read_frame(&mut r, MAX_FRAME).unwrap_err();
        assert!(
            matches!(
                e,
                FrameError::Oversized {
                    len: 0xffff_ffff,
                    ..
                }
            ),
            "{e}"
        );
        assert!(
            e.to_string().contains("over the limit of 268435456 bytes"),
            "{e}"
        );
        let mut r: &[u8] = &[0, 0, 0, 9, 1, 2, 3, 4, 5, 6, 7, 8, 9];
        assert!(matches!(
            read_frame(&mut r, 8),
            Err(FrameError::Oversized { len: 9, limit: 8 })
        ));
        let mut out = Vec::new();
        assert!(write_frame(&mut out, &[0; 9], 8).is_err());
        assert!(out.is_empty());
    }
}
