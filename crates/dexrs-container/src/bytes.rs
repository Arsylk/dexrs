//! The bytes of an input: an owned buffer or a read-only memory map.

use std::fmt;
use std::fs::File;
use std::io::{self, Read};
use std::ops::Deref;
use std::path::Path;

use memmap2::Mmap;

use crate::{Error, Result};

/// The bytes of an input: an owned buffer, or a read-only memory map of a
/// file. Dereferences to `[u8]`.
///
/// [`Bytes::open`] maps large files and reads small ones, so that opening an
/// application costs no copy of its data. Everything that reads an artifact
/// borrows these bytes.
pub struct Bytes {
    repr: Repr,
}

enum Repr {
    Owned(Vec<u8>),
    Mapped(Mmap),
}

impl Bytes {
    /// Files of at least this many bytes (1 MiB) are memory-mapped by
    /// [`open`](Self::open); smaller files are read into memory.
    pub const MAP_THRESHOLD: u64 = 1 << 20;

    /// The bytes of the regular file at `path`.
    ///
    /// A file of [`MAP_THRESHOLD`](Self::MAP_THRESHOLD) bytes or more is
    /// memory-mapped read-only (and read into memory if the system refuses
    /// the map); a smaller file is read. Paths that do not name a regular
    /// file (directories, pipes, devices) are an [`Error::Io`], found
    /// before the path is opened, so that a named pipe without a writer
    /// does not block. A file too large for memory that cannot be mapped is
    /// an [`Error::Io`] too.
    ///
    /// # Memory maps
    ///
    /// A mapped file must not be written or truncated while the returned
    /// value, or anything borrowed from it, is alive. The bytes would change
    /// underneath every reader, and reading a truncated part of a map raises
    /// `SIGBUS`. Keeping the file unmodified is the caller's responsibility:
    /// open inputs that nothing else is writing, such as an APK copied off a
    /// device.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let io_error = |source| Error::Io {
            path: path.to_path_buf(),
            source,
        };
        let not_regular = || {
            io_error(io::Error::new(
                io::ErrorKind::InvalidInput,
                "not a regular file",
            ))
        };
        // Look before opening: opening a named pipe blocks until something writes to it, and
        // opening a device can do things of its own.
        if !std::fs::metadata(path).map_err(io_error)?.is_file() {
            return Err(not_regular());
        }
        let mut file = File::open(path).map_err(io_error)?;
        // And again on what was opened, in case the path changed in between.
        let meta = file.metadata().map_err(io_error)?;
        if !meta.is_file() {
            return Err(not_regular());
        }
        if meta.len() >= Self::MAP_THRESHOLD {
            if let Ok(map) = map(&file) {
                return Ok(Self {
                    repr: Repr::Mapped(map),
                });
            }
        }
        // The size is a hint; read_to_end grows the buffer if the file grew meanwhile. Reserving
        // fallibly makes a file too large for memory an error instead of an abort.
        let mut buf = Vec::new();
        buf.try_reserve_exact(usize::try_from(meta.len()).unwrap_or(usize::MAX))
            .map_err(|_| {
                io_error(io::Error::new(
                    io::ErrorKind::OutOfMemory,
                    "the file does not fit in memory",
                ))
            })?;
        file.read_to_end(&mut buf).map_err(io_error)?;
        Ok(Self {
            repr: Repr::Owned(buf),
        })
    }

    /// Owned bytes.
    #[must_use]
    pub const fn from_vec(bytes: Vec<u8>) -> Self {
        Self {
            repr: Repr::Owned(bytes),
        }
    }

    /// Whether the bytes are a memory map of a file rather than memory of
    /// their own.
    #[must_use]
    pub const fn is_mapped(&self) -> bool {
        matches!(self.repr, Repr::Mapped(_))
    }

    /// The bytes as a slice.
    #[must_use]
    pub fn as_slice(&self) -> &[u8] {
        match &self.repr {
            Repr::Owned(v) => v,
            Repr::Mapped(m) => m,
        }
    }
}

/// Maps `file` read-only.
#[allow(unsafe_code)] // The one memory map of the workspace; the safety argument is below.
fn map(file: &File) -> io::Result<Mmap> {
    // SAFETY: a memory map aliases the file. If the file is written or
    // truncated while the map is alive, the bytes behind every `&[u8]`
    // borrowed from the map change, and reading past a truncation raises
    // SIGBUS, which is why `Mmap::map` is unsafe. This crate assumes the file
    // is not modified while it is mapped; `Bytes::open` documents that
    // keeping it unmodified is the caller's responsibility. Nothing else is
    // assumed: the map is read-only and private to this value.
    unsafe { Mmap::map(file) }
}

impl Deref for Bytes {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        self.as_slice()
    }
}

impl AsRef<[u8]> for Bytes {
    fn as_ref(&self) -> &[u8] {
        self.as_slice()
    }
}

impl From<Vec<u8>> for Bytes {
    fn from(bytes: Vec<u8>) -> Self {
        Self::from_vec(bytes)
    }
}

impl Default for Bytes {
    fn default() -> Self {
        Self::from_vec(Vec::new())
    }
}

impl fmt::Debug for Bytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The length and the storage, never the content.
        f.debug_struct("Bytes")
            .field("len", &self.len())
            .field("mapped", &self.is_mapped())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// A file in the system temporary directory, removed on drop.
    struct TempFile(PathBuf);

    impl TempFile {
        fn new(tag: &str, contents: &[u8]) -> Self {
            let path = std::env::temp_dir().join(format!(
                "dexrs-container-bytes-{}-{tag}",
                std::process::id()
            ));
            std::fs::write(&path, contents).unwrap();
            Self(path)
        }
    }

    impl Drop for TempFile {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    #[test]
    fn owned_bytes_deref_to_their_contents() {
        let b = Bytes::from(vec![1, 2, 3]);
        assert_eq!(&*b, &[1, 2, 3]);
        assert_eq!(b.as_ref(), &[1, 2, 3]);
        assert_eq!(b.len(), 3);
        assert!(!b.is_mapped());
        assert_eq!(format!("{b:?}"), "Bytes { len: 3, mapped: false, .. }");
        assert!(Bytes::default().is_empty());
    }

    #[test]
    fn small_files_are_read() {
        let f = TempFile::new("small", b"dex\n035\0");
        let b = Bytes::open(&f.0).unwrap();
        assert!(!b.is_mapped());
        assert_eq!(&*b, b"dex\n035\0");
        let empty = TempFile::new("empty", b"");
        let b = Bytes::open(&empty.0).unwrap();
        assert!(b.is_empty());
        assert!(!b.is_mapped());
    }

    #[test]
    fn files_of_the_threshold_size_are_mapped() {
        let len = Bytes::MAP_THRESHOLD as usize;
        let contents: Vec<u8> = (0..len).map(|i| (i % 251) as u8).collect();
        let f = TempFile::new("large", &contents);
        let b = Bytes::open(&f.0).unwrap();
        assert!(b.is_mapped());
        assert_eq!(b.len(), len);
        assert!(b.iter().eq(contents.iter()));
        assert_eq!(
            format!("{b:?}"),
            format!("Bytes {{ len: {len}, mapped: true, .. }}")
        );
        let below = TempFile::new("below", &contents[..len - 1]);
        assert!(!Bytes::open(&below.0).unwrap().is_mapped());
    }

    #[cfg(unix)]
    #[test]
    fn named_pipes_are_refused_without_blocking() {
        use std::sync::mpsc;
        use std::time::Duration;
        let fifo =
            std::env::temp_dir().join(format!("dexrs-container-bytes-{}-fifo", std::process::id()));
        let _ = std::fs::remove_file(&fifo);
        let made = std::process::Command::new("mkfifo").arg(&fifo).status();
        if !made.is_ok_and(|status| status.success()) {
            // Without mkfifo there is no pipe to try.
            return;
        }
        let _cleanup = TempFile(fifo.clone());
        let (tx, rx) = mpsc::channel();
        let path = fifo.clone();
        let opener = std::thread::spawn(move || {
            let _ = tx.send(Bytes::open(&path));
        });
        match rx.recv_timeout(Duration::from_secs(10)) {
            Ok(Err(Error::Io { path, source })) => {
                assert_eq!(path, fifo);
                assert_eq!(source.kind(), io::ErrorKind::InvalidInput);
            }
            Ok(other) => panic!("{other:?}"),
            Err(_) => {
                // Release the blocked open so that its thread ends, then fail.
                let _ = std::fs::OpenOptions::new().write(true).open(&fifo);
                panic!("opening a named pipe blocked");
            }
        }
        opener.join().unwrap();
    }

    #[test]
    fn missing_files_and_directories_are_io_errors_with_the_path() {
        let missing = std::env::temp_dir().join("dexrs-container-bytes-does-not-exist");
        match Bytes::open(&missing) {
            Err(Error::Io { path, source }) => {
                assert_eq!(path, missing);
                assert_eq!(source.kind(), io::ErrorKind::NotFound);
            }
            other => panic!("{other:?}"),
        }
        let dir = std::env::temp_dir();
        match Bytes::open(&dir) {
            Err(Error::Io { path, source }) => {
                assert_eq!(path, dir);
                assert_eq!(source.kind(), io::ErrorKind::InvalidInput);
            }
            other => panic!("{other:?}"),
        }
    }
}
