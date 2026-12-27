//! The ZIP reader against hand-built archives: every structure it reads,
//! every way an archive can lie about its entries, and which of those lies
//! Android tolerates (accepted by default) and which it refuses (refused
//! always), with the tolerated ones refused under `ZipLimits::strict`.

// Tests assert on archives they built themselves; unwrap, indexing and panic are the intended
// failure mode here.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use super::common;

use std::borrow::Cow;

use common::{
    CENTRAL_LEN, Entry, LOCAL_LEN, LOCAL_SIG, SENTINEL32, ZipBuilder, is_within, put_u16, put_u32,
    put_u64, tiny_dex,
};
use dexrs_container::{
    CompressionMethod, Error, ZipArchive, ZipEntry, ZipErrorKind, ZipLimits, crc32,
};

/// The reason of an [`Error::Zip`], with the entry name it names.
fn zip_error(e: Error) -> (Option<String>, ZipErrorKind) {
    match e {
        Error::Zip { entry, reason, .. } => (entry, reason),
        other => panic!("not a ZIP error: {other}"),
    }
}

/// The limits that refuse what Android tolerates.
fn strict() -> ZipLimits {
    ZipLimits::DEFAULT.with_strict(true)
}

/// Both readings of an archive, labelled.
fn both() -> [(&'static str, ZipLimits); 2] {
    [("default", ZipLimits::DEFAULT), ("strict", strict())]
}

/// The first entry of the archive in `bytes`.
fn read_first(bytes: &[u8]) -> dexrs_container::Result<ZipEntry<'_>> {
    ZipArchive::parse(bytes).unwrap().entries().next().unwrap()
}

fn text(n: usize) -> Vec<u8> {
    (0..n).map(|i| b"the quick brown fox "[i % 20]).collect()
}

#[test]
fn stored_entry_is_borrowed_and_checked() {
    let data = text(1000);
    let file = ZipBuilder::new()
        .entry(Entry::stored("a.txt", &data))
        .build();
    let zip = ZipArchive::parse(&file).unwrap();
    assert_eq!(zip.entry_count(), 1);
    assert!(!zip.is_zip64());
    assert_eq!(zip.bytes().len(), file.len());
    let entries: Vec<_> = zip.entries().map(Result::unwrap).collect();
    assert_eq!(entries.len(), 1);
    let e = &entries[0];
    assert_eq!(e.name(), "a.txt");
    assert_eq!(e.name_bytes(), b"a.txt");
    assert_eq!(e.index(), 0);
    assert_eq!(e.method(), CompressionMethod::Stored);
    assert_eq!(e.compressed_size(), 1000);
    assert_eq!(e.uncompressed_size(), 1000);
    assert_eq!(e.crc32(), crc32(&data));
    assert_eq!(e.local_header_offset(), 0);
    assert_eq!(e.record_offset(), zip.central_directory().start);
    assert!(!e.is_dir());
    assert!(!e.is_encrypted());
    assert!(!e.has_data_descriptor());
    assert!(!e.is_zip64());
    assert_eq!(e.extent().unwrap(), 0..(LOCAL_LEN + 5 + 1000) as u64);
    let read = e.read().unwrap();
    assert!(matches!(read, Cow::Borrowed(_)));
    assert!(is_within(&read, &file));
    assert_eq!(&*read, &data[..]);
    assert!(e.crc_matches(&read));
    assert!(!e.crc_matches(&read[1..]));
    assert_eq!(e.extract().unwrap(), data);
    assert_eq!(e.compressed_data().unwrap(), &data[..]);
    let mut budget = 5000;
    let checked = e.read_checked(&mut budget).unwrap();
    assert!(checked.crc_ok);
    assert!(matches!(checked.data, Cow::Borrowed(b) if b == &data[..]));
    assert_eq!(budget, 4000);
    assert_eq!(
        format!("{checked:?}"),
        "ZipData { len: 1000, borrowed: true, crc_ok: true, .. }"
    );
    assert!(format!("{e:?}").contains("name: \"a.txt\""));
    assert!(format!("{zip:?}").starts_with("ZipArchive { len: "));
}

#[test]
fn deflated_entry_is_inflated() {
    let data = text(50_000);
    let file = ZipBuilder::new()
        .entry(Entry::deflated("b.txt", &data))
        .build();
    let zip = ZipArchive::parse(&file).unwrap();
    let e = zip.find(b"b.txt").unwrap().expect("entry");
    assert_eq!(e.method(), CompressionMethod::Deflate);
    assert!(e.compressed_size() < 1000, "{}", e.compressed_size());
    assert_eq!(e.uncompressed_size(), 50_000);
    let read = e.read().unwrap();
    assert!(matches!(read, Cow::Owned(_)));
    assert_eq!(&*read, &data[..]);
    assert_eq!(e.extract().unwrap(), data);
    assert_eq!(
        e.compressed_data().unwrap().len() as u64,
        e.compressed_size()
    );
    let checked = e.read_checked(&mut u64::MAX.clone()).unwrap();
    assert!(checked.crc_ok);
    assert!(matches!(checked.data, Cow::Owned(_)));
    assert!(zip.find(b"nope").unwrap().is_none());
}

#[test]
fn several_entries_list_in_directory_order() {
    let file = ZipBuilder::new()
        .entry(Entry::stored("dir/", b""))
        .entry(Entry::deflated("dir/x", &text(300)))
        .entry(Entry::stored("y", b"y"))
        .entry(Entry::stored("", b""))
        .build();
    let zip = ZipArchive::parse(&file).unwrap();
    let names: Vec<String> = zip
        .entries()
        .map(|e| e.unwrap().name().into_owned())
        .collect();
    assert_eq!(names, ["dir/", "dir/x", "y", ""]);
    let entries: Vec<_> = zip.entries().map(Result::unwrap).collect();
    assert!(entries[0].is_dir());
    assert!(!entries[1].is_dir());
    assert_eq!(entries[0].read().unwrap().len(), 0);
    assert_eq!(entries[3].read().unwrap().len(), 0);
    let hint = zip.entries().size_hint();
    assert_eq!(hint, (0, Some(4)));
    assert_eq!(
        entries.iter().map(ZipEntry::index).collect::<Vec<_>>(),
        [0, 1, 2, 3]
    );
}

#[test]
fn data_descriptors_are_tolerated() {
    let data = text(5000);
    let mut stored = Entry::stored("s", &data);
    stored.descriptor = true;
    let mut deflated = Entry::deflated("d", &data);
    deflated.descriptor = true;
    let file = ZipBuilder::new().entry(stored).entry(deflated).build();
    // The local headers really carry zeros.
    assert_eq!(&file[14..26], &[0u8; 12]);
    for (label, limits) in both() {
        let zip = ZipArchive::parse_with(&file, limits).unwrap();
        for e in zip.entries() {
            let e = e.unwrap();
            assert!(e.has_data_descriptor());
            assert_eq!(e.crc32(), crc32(&data));
            assert_eq!(&*e.read().unwrap(), &data[..], "{label}");
        }
    }
}

#[test]
fn zip64_structures_are_followed() {
    let data = text(3000);
    let mut big = Entry::deflated("big", &data);
    big.zip64 = true;
    let mut stored = Entry::stored("plain", b"plain");
    stored.zip64 = true;
    let (file, layout) = ZipBuilder::new()
        .entry(big)
        .entry(stored)
        .entry(Entry::stored("small", b"small"))
        .zip64()
        .build_with_layout();
    let zip = ZipArchive::parse(&file).unwrap();
    assert!(zip.is_zip64());
    assert_eq!(zip.entry_count(), 3);
    assert_eq!(
        zip.central_directory(),
        layout.cd_offset as u64..(layout.cd_offset + layout.cd_size) as u64
    );
    let entries: Vec<_> = zip.entries().map(Result::unwrap).collect();
    assert!(entries[0].is_zip64());
    assert!(entries[1].is_zip64());
    assert!(!entries[2].is_zip64());
    assert_eq!(entries[0].uncompressed_size(), 3000);
    assert_eq!(
        entries[1].local_header_offset(),
        layout.local_offsets[1] as u64
    );
    assert_eq!(&*entries[0].read().unwrap(), &data[..]);
    assert_eq!(&*entries[1].read().unwrap(), b"plain");
    assert_eq!(&*entries[2].read().unwrap(), b"small");
    assert!(ZipArchive::parse_with(&file, strict()).is_ok());

    // Sentinels without the locator.
    let mut no_locator = file.clone();
    put_u32(&mut no_locator, layout.eocd_offset - 20, 0);
    assert!(matches!(
        zip_error(ZipArchive::parse(&no_locator).unwrap_err()),
        (None, ZipErrorKind::BadZip64 { .. })
    ));
    // A locator pointing past itself.
    let mut bad_record = file.clone();
    put_u32(
        &mut bad_record,
        layout.eocd_offset - 20 + 8,
        layout.eocd_offset as u32,
    );
    assert!(matches!(
        zip_error(ZipArchive::parse(&bad_record).unwrap_err()),
        (None, ZipErrorKind::BadZip64 { .. })
    ));
    // A record with the wrong signature.
    let record = layout.zip64_eocd_offset.unwrap();
    let mut bad_sig = file.clone();
    bad_sig[record] ^= 1;
    assert!(matches!(
        zip_error(ZipArchive::parse(&bad_sig).unwrap_err()),
        (None, ZipErrorKind::BadZip64 { .. })
    ));
    // Fields libziparchive never reads: the disks of the locator and the record, the entry
    // count of this disk, and the record's own size. Only strict reading looks at them.
    let mut disks = file.clone();
    put_u32(&mut disks, layout.eocd_offset - 20 + 16, 2);
    let mut record_disk = file.clone();
    put_u32(&mut record_disk, layout.eocd_offset - 20 + 4, 1);
    let mut cd_disk = file.clone();
    put_u32(&mut cd_disk, record + 20, 1);
    let mut here = file.clone();
    put_u64(&mut here, record + 24, 2);
    let mut short = file.clone();
    put_u32(&mut short, record + 4, 43);
    for (label, bytes, multi_disk) in [
        ("disks", &disks, true),
        ("record disk", &record_disk, true),
        ("directory disk", &cd_disk, true),
        ("entries on this disk", &here, true),
        ("record size", &short, false),
    ] {
        let zip = ZipArchive::parse(bytes).unwrap_or_else(|e| panic!("{label}: {e}"));
        assert_eq!(zip.entry_count(), 3, "{label}");
        assert_eq!(
            &*zip.find(b"small").unwrap().unwrap().read().unwrap(),
            b"small",
            "{label}"
        );
        let reason = zip_error(ZipArchive::parse_with(bytes, strict()).unwrap_err());
        if multi_disk {
            assert_eq!(reason, (None, ZipErrorKind::MultiDisk), "{label}");
        } else {
            assert!(
                matches!(reason, (None, ZipErrorKind::BadZip64 { at }) if at == record as u64),
                "{label}: {reason:?}"
            );
        }
    }
    // A zip64 record whose offset no extended information block resolves: the walk cannot go on.
    let mut no_block = file.clone();
    let extra_at = layout.central_offsets[0] + CENTRAL_LEN + 3;
    put_u16(&mut no_block, extra_at, 0x7777);
    let mut it = ZipArchive::parse(&no_block).unwrap().entries();
    assert!(matches!(
        zip_error(it.next().unwrap().unwrap_err()),
        (Some(name), ZipErrorKind::BadExtraField { .. }) if name == "big"
    ));
    assert!(it.next().is_none());
    // Sizes that no block resolves, with a real offset: the entry is listed and fails when read.
    let mut sizes_only = no_block.clone();
    put_u32(
        &mut sizes_only,
        layout.central_offsets[0] + 42,
        layout.local_offsets[0] as u32,
    );
    let zip = ZipArchive::parse(&sizes_only).unwrap();
    let entries: Vec<_> = zip.entries().map(Result::unwrap).collect();
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0].compressed_size(), u64::from(SENTINEL32));
    assert_eq!(entries[0].uncompressed_size(), u64::from(SENTINEL32));
    assert!(!entries[0].is_zip64());
    assert!(matches!(
        zip_error(entries[0].read().unwrap_err()),
        (Some(name), ZipErrorKind::BadExtraField { .. }) if name == "big"
    ));
    assert!(entries[0].extent().is_err());
    assert_eq!(&*entries[1].read().unwrap(), b"plain");
    let zip = ZipArchive::parse_with(&sizes_only, strict()).unwrap();
    assert!(matches!(
        zip_error(zip.entries().next().unwrap().unwrap_err()),
        (Some(name), ZipErrorKind::BadExtraField { .. }) if name == "big"
    ));
}

#[test]
fn a_complete_zip64_block_gives_the_offset_after_the_sizes() {
    // Go's archive/zip writes uncompressed size, compressed size and offset whichever is needed.
    let dex = tiny_dex();
    let first = Entry::stored("a", b"hello");
    let offset = first.local_bytes().len() as u64;
    let mut go = Entry::stored("classes.dex", &dex);
    go.local_offset = Some(u64::from(SENTINEL32));
    go.central_sizes = Some((dex.len() as u32, dex.len() as u32));
    for v in [dex.len() as u64, dex.len() as u64, offset] {
        go.central_extra.extend(v.to_le_bytes());
    }
    let mut block = 1u16.to_le_bytes().to_vec();
    block.extend(24u16.to_le_bytes());
    block.extend(&go.central_extra);
    go.central_extra = block;
    let (file, layout) = ZipBuilder::new().entry(first).entry(go).build_with_layout();
    assert_eq!(layout.local_offsets[1] as u64, offset);
    let zip = ZipArchive::parse(&file).unwrap();
    let e = zip.find(b"classes.dex").unwrap().unwrap();
    assert!(e.is_zip64());
    assert_eq!(e.local_header_offset(), offset);
    assert_eq!(&*e.read().unwrap(), &dex[..]);
}

#[test]
fn a_comment_of_the_largest_length_defers_to_the_zip64_record() {
    let comment = vec![b'#'; 0xFFFF];
    let (mut file, layout) = ZipBuilder::new()
        .entry(Entry::stored("a", b"1"))
        .entry(Entry::stored("b", b"2"))
        .entry(Entry::stored("c", b"3"))
        .zip64()
        .comment(&comment)
        .build_with_layout();
    // 32-bit fields that are no sentinels, and wrong. libziparchive turns to the zip64 record
    // because of the comment length, so the directory is the record's.
    for at in [8, 10] {
        put_u16(&mut file, layout.eocd_offset + at, 0);
    }
    for at in [12, 16] {
        put_u32(&mut file, layout.eocd_offset + at, 0);
    }
    let zip = ZipArchive::parse(&file).unwrap();
    assert!(zip.is_zip64());
    assert_eq!(zip.entry_count(), 3);
    assert_eq!(&*zip.find(b"c").unwrap().unwrap().read().unwrap(), b"3");
    // Without a locator the 32-bit fields are all there is.
    let plain = ZipBuilder::new()
        .entry(Entry::stored("a", b"1"))
        .comment(&comment)
        .build();
    let zip = ZipArchive::parse(&plain).unwrap();
    assert!(!zip.is_zip64());
    assert_eq!(zip.entry_count(), 1);
}

#[test]
fn comment_at_the_end_is_skipped() {
    for len in [0usize, 1, 1000, 0xFFFF] {
        let comment = vec![b'#'; len];
        let (file, layout) = ZipBuilder::new()
            .entry(Entry::stored("c", b"c"))
            .comment(&comment)
            .build_with_layout();
        assert_eq!(file.len(), layout.eocd_offset + 22 + len);
        let zip = ZipArchive::parse(&file).unwrap_or_else(|e| panic!("comment of {len}: {e}"));
        assert_eq!(&*zip.find(b"c").unwrap().unwrap().read().unwrap(), b"c");
        assert!(ZipArchive::looks_like_zip(&file));
    }
    // Bytes appended after the record are not a comment.
    let mut junk = ZipBuilder::new().entry(Entry::stored("c", b"c")).build();
    junk.extend(b"trailing");
    assert_eq!(
        zip_error(ZipArchive::parse(&junk).unwrap_err()),
        (None, ZipErrorKind::NoEndOfCentralDirectory)
    );
    assert!(!ZipArchive::looks_like_zip(&junk));
    assert!(!ZipArchive::looks_like_zip(b""));
    assert!(!ZipArchive::looks_like_zip(b"PK\x03\x04"));
}

#[test]
fn empty_archive_has_no_entries() {
    let file = ZipBuilder::new().build();
    assert_eq!(file.len(), 22);
    let zip = ZipArchive::parse(&file).unwrap();
    assert_eq!(zip.entry_count(), 0);
    assert!(zip.entries().next().is_none());
    assert!(zip.find(b"x").unwrap().is_none());
}

#[test]
fn bad_crc_is_reported_by_default_and_refused_when_strict() {
    let data = text(2000);
    let mut stored = Entry::stored("s", &data);
    stored.crc = Some(0x1234_5678);
    let mut deflated = Entry::deflated("d", &data);
    deflated.crc = Some(0x1234_5678);
    let (file, layout) = ZipBuilder::new()
        .entry(stored)
        .entry(deflated)
        .build_with_layout();
    // As on Android, the data is read regardless; read_checked says what the check found.
    let zip = ZipArchive::parse(&file).unwrap();
    for e in zip.entries() {
        let e = e.unwrap();
        assert_eq!(&*e.read().unwrap(), &data[..], "{}", e.name());
        let mut budget = u64::MAX;
        let checked = e.read_checked(&mut budget).unwrap();
        assert!(!checked.crc_ok);
        assert_eq!(&*checked.data, &data[..]);
        assert!(!e.crc_matches(&checked.data));
        assert_eq!(
            e.compressed_data().unwrap().len() as u64,
            e.compressed_size()
        );
    }
    let zip = ZipArchive::parse_with(&file, strict()).unwrap();
    for (i, e) in zip.entries().enumerate() {
        let e = e.unwrap();
        match e.read().unwrap_err() {
            Error::Zip {
                entry,
                index,
                record_offset,
                reason,
            } => {
                assert_eq!(entry.as_deref(), Some(e.name().as_ref()));
                assert_eq!(index, Some(i));
                assert_eq!(record_offset, Some(layout.central_offsets[i] as u64));
                assert_eq!(
                    reason,
                    ZipErrorKind::BadCrc {
                        expected: 0x1234_5678,
                        actual: crc32(&data)
                    }
                );
            }
            other => panic!("{other}"),
        }
        assert!(e.read_checked(&mut u64::MAX.clone()).is_err());
        // The raw data is still reachable.
        assert_eq!(
            e.compressed_data().unwrap().len() as u64,
            e.compressed_size()
        );
    }
}

#[test]
fn truncated_central_directory_is_an_error() {
    let (file, layout) = ZipBuilder::new()
        .entry(Entry::stored("one", b"1"))
        .entry(Entry::stored("two", b"2"))
        .build_with_layout();
    // More records than the directory has room for.
    let mut more = file.clone();
    put_u16(&mut more, layout.eocd_offset + 10, 3);
    put_u16(&mut more, layout.eocd_offset + 8, 3);
    assert!(matches!(
        zip_error(ZipArchive::parse(&more).unwrap_err()),
        (
            None,
            ZipErrorKind::TruncatedCentralDirectory { index: 0, .. }
        )
    ));
    // A directory too small for its records.
    let mut small = file.clone();
    put_u32(
        &mut small,
        layout.eocd_offset + 12,
        (2 * CENTRAL_LEN - 1) as u32,
    );
    assert!(matches!(
        zip_error(ZipArchive::parse(&small).unwrap_err()),
        (
            None,
            ZipErrorKind::TruncatedCentralDirectory { index: 0, .. }
        )
    ));
    // A directory that ends inside the second record's name.
    let mut cut = file.clone();
    put_u32(
        &mut cut,
        layout.eocd_offset + 12,
        (CENTRAL_LEN + 3 + CENTRAL_LEN + 1) as u32,
    );
    let zip = ZipArchive::parse(&cut).unwrap();
    let mut it = zip.entries();
    assert_eq!(it.next().unwrap().unwrap().name(), "one");
    let second = it.next().unwrap().unwrap_err();
    assert_eq!(
        zip_error(second),
        (
            None,
            ZipErrorKind::TruncatedCentralDirectory {
                index: 1,
                at: layout.central_offsets[1] as u64
            }
        )
    );
    // The iterator stops after the error.
    assert!(it.next().is_none());
    assert_eq!(it.size_hint(), (0, Some(0)));
    // A directory claimed to lie past the end of central directory record.
    let mut beyond = file.clone();
    put_u32(
        &mut beyond,
        layout.eocd_offset + 16,
        layout.eocd_offset as u32,
    );
    assert!(matches!(
        zip_error(ZipArchive::parse(&beyond).unwrap_err()),
        (None, ZipErrorKind::CentralDirectoryOutOfRange { .. })
    ));
    let mut huge = file.clone();
    put_u32(&mut huge, layout.eocd_offset + 12, 0xFFFF_FFF0);
    put_u32(&mut huge, layout.eocd_offset + 16, 0xFFFF_FFF0);
    assert!(matches!(
        zip_error(ZipArchive::parse(&huge).unwrap_err()),
        (None, ZipErrorKind::CentralDirectoryOutOfRange { .. })
    ));
    // A record with the wrong signature.
    let mut sig = file.clone();
    sig[layout.central_offsets[1]] = b'Q';
    let zip = ZipArchive::parse(&sig).unwrap();
    let second = zip.entries().nth(1).unwrap().unwrap_err();
    assert!(matches!(
        zip_error(second),
        (
            None,
            ZipErrorKind::BadSignature {
                expected: 0x0201_4B50,
                ..
            }
        )
    ));
}

#[test]
fn disk_numbers_are_ignored_unless_strict() {
    let (file, layout) = ZipBuilder::new()
        .entry(Entry::stored("one", b"1"))
        .entry(Entry::stored("two", b"2"))
        .build_with_layout();
    // libziparchive reads neither disk number of the end of central directory record nor its
    // entry count for this disk, and a 0xFFFF disk number does not make it look for zip64.
    for (label, at, value) in [
        ("this disk", 4, 1u16),
        ("directory disk", 6, 1),
        ("entries on this disk", 8, 1),
        ("sentinel disk", 4, 0xFFFF),
        ("sentinel directory disk", 6, 0xFFFF),
    ] {
        let mut bytes = file.clone();
        put_u16(&mut bytes, layout.eocd_offset + at, value);
        let zip = ZipArchive::parse(&bytes).unwrap_or_else(|e| panic!("{label}: {e}"));
        assert!(!zip.is_zip64(), "{label}");
        assert_eq!(zip.entry_count(), 2, "{label}");
        let read: Vec<Vec<u8>> = zip
            .entries()
            .map(|e| e.unwrap().extract().unwrap())
            .collect();
        assert_eq!(read, [b"1".to_vec(), b"2".to_vec()], "{label}");
        assert_eq!(
            zip_error(ZipArchive::parse_with(&bytes, strict()).unwrap_err()),
            (None, ZipErrorKind::MultiDisk),
            "{label}"
        );
    }
    // An entry's own disk number is ignored too; strict reading refuses the record when listed.
    for value in [1u16, 0xFFFF] {
        let mut entry_disk = file.clone();
        put_u16(&mut entry_disk, layout.central_offsets[0] + 34, value);
        let zip = ZipArchive::parse(&entry_disk).unwrap();
        assert_eq!(&*zip.find(b"one").unwrap().unwrap().read().unwrap(), b"1");
        assert_eq!(&*zip.find(b"two").unwrap().unwrap().read().unwrap(), b"2");
        let zip = ZipArchive::parse_with(&entry_disk, strict()).unwrap();
        assert_eq!(
            zip_error(zip.entries().next().unwrap().unwrap_err()),
            (Some("one".to_owned()), ZipErrorKind::MultiDisk)
        );
    }
}

/// A damaged record: what is damaged, the archive, the entry, and what reading that entry gives
/// by default (`None` for its data) and strictly.
type DamagedRecord = (
    &'static str,
    Vec<u8>,
    &'static str,
    Option<ZipErrorKind>,
    ZipErrorKind,
);

#[test]
fn a_damaged_record_hides_no_other_entry() {
    let dex = tiny_dex();
    let (file, layout) = ZipBuilder::new()
        .entry(Entry::deflated("assets/junk.bin", &text(500)))
        .entry(Entry::stored("res/raw/x", b"abc"))
        .entry(Entry::stored("classes.dex", &dex))
        .build_with_layout();
    let junk = layout.central_offsets[0];
    let raw = layout.central_offsets[1];
    let patch16 = |at: usize, v: u16| {
        let mut b = file.clone();
        put_u16(&mut b, at, v);
        b
    };
    let patch32 = |at: usize, v: u32| {
        let mut b = file.clone();
        put_u32(&mut b, at, v);
        b
    };
    // Claims of one record that libziparchive checks only when that entry is opened.
    let cases: Vec<DamagedRecord> = vec![
        (
            "compressed size past the directory",
            patch32(junk + 20, 0x7FFF_0000),
            "assets/junk.bin",
            Some(ZipErrorKind::EntryOutOfRange {
                offset: 0,
                compressed_size: 0x7FFF_0000,
                limit: layout.cd_offset as u64,
            }),
            ZipErrorKind::EntryOutOfRange {
                offset: 0,
                compressed_size: 0x7FFF_0000,
                limit: layout.cd_offset as u64,
            },
        ),
        (
            "zip64 size without a block",
            patch32(junk + 24, SENTINEL32),
            "assets/junk.bin",
            Some(ZipErrorKind::BadExtraField {
                at: (junk + CENTRAL_LEN + "assets/junk.bin".len()) as u64,
            }),
            ZipErrorKind::BadExtraField {
                at: (junk + CENTRAL_LEN + "assets/junk.bin".len()) as u64,
            },
        ),
        (
            "disk number",
            patch16(junk + 34, 1),
            "assets/junk.bin",
            None,
            ZipErrorKind::MultiDisk,
        ),
        (
            "stored sizes that differ",
            patch32(raw + 24, 4),
            "res/raw/x",
            Some(ZipErrorKind::LocalHeaderMismatch {
                field: "uncompressed size",
            }),
            ZipErrorKind::StoredSizesDiffer {
                compressed: 3,
                uncompressed: 4,
            },
        ),
    ];
    for (label, bytes, damaged, by_default, when_strict) in cases {
        // By default every record is listed and only the damaged entry fails, when it is read.
        let zip = ZipArchive::parse(&bytes).unwrap();
        let names: Vec<String> = zip
            .entries()
            .map(|e| e.unwrap().name().into_owned())
            .collect();
        assert_eq!(
            names,
            ["assets/junk.bin", "res/raw/x", "classes.dex"],
            "{label}"
        );
        let dex_entry = zip.find(b"classes.dex").unwrap().unwrap();
        assert_eq!(&*dex_entry.read().unwrap(), &dex[..], "{label}");
        match (
            zip.find(damaged.as_bytes()).unwrap().unwrap().read(),
            by_default,
        ) {
            (Ok(_), None) => {}
            (Err(e), Some(reason)) => {
                assert_eq!(zip_error(e), (Some(damaged.to_owned()), reason), "{label}");
            }
            (other, expected) => panic!("{label}: {other:?}, expected {expected:?}"),
        }
        // Strict reading stops the walk at the damaged record.
        let zip = ZipArchive::parse_with(&bytes, strict()).unwrap();
        let mut listed = zip.entries();
        let error = loop {
            match listed.next() {
                Some(Ok(e)) => assert_ne!(e.name(), damaged, "{label}"),
                Some(Err(e)) => break e,
                None => panic!("{label}: strict listing passed the damaged record"),
            }
        };
        assert_eq!(
            zip_error(error),
            (Some(damaged.to_owned()), when_strict),
            "{label}"
        );
        assert!(listed.next().is_none(), "{label}");
        assert!(zip.find(b"classes.dex").is_err(), "{label}");
    }
}

#[test]
fn entries_pointing_outside_the_file_are_errors() {
    let data = text(100);
    let (file, layout) = ZipBuilder::new()
        .entry(Entry::stored("a", &data))
        .entry(Entry::deflated("b", &data))
        .build_with_layout();
    // A local header offset at or past the central directory stops the walk, as it makes
    // libziparchive refuse the archive.
    let mut offset = file.clone();
    put_u32(
        &mut offset,
        layout.central_offsets[0] + 42,
        layout.cd_offset as u32,
    );
    let zip = ZipArchive::parse(&offset).unwrap();
    let mut it = zip.entries();
    assert!(matches!(
        zip_error(it.next().unwrap().unwrap_err()),
        (Some(name), ZipErrorKind::EntryOutOfRange { .. }) if name == "a"
    ));
    assert!(it.next().is_none());
    let mut far = file.clone();
    put_u32(&mut far, layout.central_offsets[0] + 42, SENTINEL32 - 1);
    assert!(matches!(
        zip_error(read_first(&far).unwrap_err()),
        (Some(_), ZipErrorKind::EntryOutOfRange { .. })
    ));
    // A compressed size that runs into the central directory is found when the entry is read,
    // and the walk goes on.
    let mut size = file.clone();
    put_u32(&mut size, layout.central_offsets[0] + 20, 200);
    put_u32(&mut size, layout.central_offsets[0] + 24, 200);
    let zip = ZipArchive::parse(&size).unwrap();
    let entries: Vec<_> = zip.entries().map(Result::unwrap).collect();
    assert_eq!(entries.len(), 2);
    assert!(matches!(
        zip_error(entries[0].read().unwrap_err()),
        (Some(_), ZipErrorKind::EntryOutOfRange { .. })
    ));
    assert!(entries[0].extent().is_err());
    assert!(entries[0].compressed_data().is_err());
    assert_eq!(&*entries[1].read().unwrap(), &data[..]);
    let zip = ZipArchive::parse_with(&size, strict()).unwrap();
    assert!(matches!(
        zip_error(zip.entries().next().unwrap().unwrap_err()),
        (Some(name), ZipErrorKind::EntryOutOfRange { compressed_size: 200, .. }) if name == "a"
    ));
    // A local header offset that points into the middle of other data.
    let mut inside = file.clone();
    put_u32(&mut inside, layout.central_offsets[1] + 42, 7);
    let second = ZipArchive::parse(&inside)
        .unwrap()
        .entries()
        .nth(1)
        .unwrap()
        .unwrap();
    assert!(matches!(
        zip_error(second.read().unwrap_err()),
        (Some(name), ZipErrorKind::BadSignature { at: 7, expected: LOCAL_SIG, .. }) if name == "b"
    ));
    // A local header whose extra field pushes the data past the directory.
    let mut extra = file.clone();
    put_u16(&mut extra, layout.local_offsets[1] + 28, 0xFFFF);
    let second = ZipArchive::parse(&extra)
        .unwrap()
        .entries()
        .nth(1)
        .unwrap()
        .unwrap();
    assert!(matches!(
        zip_error(second.read().unwrap_err()),
        (Some(_), ZipErrorKind::EntryOutOfRange { .. })
    ));
}

#[test]
fn local_header_must_agree_with_the_central_directory() {
    let data = text(400);
    let check = |entry: Entry, field: &str, limits: ZipLimits| {
        let file = ZipBuilder::new().entry(entry).build();
        let zip = ZipArchive::parse_with(&file, limits).unwrap();
        let e = zip.entries().next().unwrap().unwrap();
        let (name, reason) = zip_error(e.read().unwrap_err());
        assert_eq!(name.as_deref(), Some("x"));
        assert!(
            matches!(reason, ZipErrorKind::LocalHeaderMismatch { field: f } if f == field),
            "{field}: {reason}"
        );
        assert!(e.extent().is_err());
    };
    // What libziparchive compares, in either reading.
    for (_, limits) in both() {
        let mut name = Entry::deflated("x", &data);
        name.local_name = Some(b"y".to_vec());
        check(name, "name", limits);
        let mut crc = Entry::deflated("x", &data);
        crc.local_crc = Some(1);
        check(crc, "CRC-32", limits);
        let mut csize = Entry::deflated("x", &data);
        csize.local_sizes = Some((1, 400));
        check(csize, "compressed size", limits);
        let mut usize_ = Entry::deflated("x", &data);
        let compressed = usize_.compressed().len() as u32;
        usize_.local_sizes = Some((compressed, 401));
        check(usize_, "uncompressed size", limits);
    }
    // The method is the central directory's; the local header's is compared only when strict.
    for local in [0u16, 12, 0x1234] {
        let mut method = Entry::deflated("x", &data);
        method.local_method = Some(local);
        let file = ZipBuilder::new().entry(method.clone()).build();
        let zip = ZipArchive::parse(&file).unwrap();
        let e = zip.entries().next().unwrap().unwrap();
        assert_eq!(e.method(), CompressionMethod::Deflate);
        assert_eq!(&*e.read().unwrap(), &data[..], "local method {local}");
        check(method, "compression method", strict());
    }
    // With a data descriptor the local sizes and CRC are not compared.
    let mut descriptor = Entry::deflated("x", &data);
    descriptor.descriptor = true;
    descriptor.local_crc = Some(1);
    let file = ZipBuilder::new().entry(descriptor).build();
    let zip = ZipArchive::parse(&file).unwrap();
    assert_eq!(
        &*zip.entries().next().unwrap().unwrap().read().unwrap(),
        &data[..]
    );
    // Local extra fields that differ (zipalign padding) are fine.
    let mut padded = Entry::stored("x", &data);
    padded.local_extra = vec![0; 3];
    let file = ZipBuilder::new().entry(padded).build();
    let zip = ZipArchive::parse(&file).unwrap();
    let e = zip.entries().next().unwrap().unwrap();
    assert_eq!(e.extent().unwrap(), 0..(LOCAL_LEN + 1 + 3 + 400) as u64);
    assert!(matches!(e.read().unwrap(), Cow::Borrowed(b) if b == &data[..]));
}

#[test]
fn stored_entries_read_their_uncompressed_size() {
    let sized = |compressed: u32, uncompressed: u32| {
        let mut e = Entry::stored("x", b"abcdef");
        e.local_sizes = Some((compressed, uncompressed));
        e.central_sizes = Some((compressed, uncompressed));
        ZipBuilder::new().entry(e).build()
    };
    // libziparchive copies the uncompressed size from the start of the data, after checking that
    // both sizes fit before the central directory.
    for (compressed, uncompressed, expected) in [(6u32, 5u32, &b"abcde"[..]), (5, 6, b"abcdef")] {
        let file = sized(compressed, uncompressed);
        let zip = ZipArchive::parse(&file).unwrap();
        let e = zip.entries().next().unwrap().unwrap();
        let read = e.read().unwrap();
        assert!(matches!(read, Cow::Borrowed(_)));
        assert_eq!(&*read, expected);
        let data_at = (LOCAL_LEN + 1) as u64;
        assert_eq!(e.extent().unwrap(), 0..data_at + u64::from(uncompressed));
        assert_eq!(e.compressed_data().unwrap().len(), compressed as usize);
        // The CRC-32 covers the six bytes that were written.
        let checked = e.read_checked(&mut u64::MAX.clone()).unwrap();
        assert_eq!(checked.crc_ok, expected.len() == 6);
        // Strict reading wants the two sizes equal, and refuses the record when it is listed.
        let zip = ZipArchive::parse_with(&file, strict()).unwrap();
        assert_eq!(
            zip_error(zip.entries().next().unwrap().unwrap_err()),
            (
                Some("x".to_owned()),
                ZipErrorKind::StoredSizesDiffer {
                    compressed: u64::from(compressed),
                    uncompressed: u64::from(uncompressed)
                }
            )
        );
    }
    // An uncompressed size past the central directory is an error in either reading.
    let file = sized(6, 1000);
    let zip = ZipArchive::parse(&file).unwrap();
    assert!(matches!(
        zip_error(zip.entries().next().unwrap().unwrap().read().unwrap_err()),
        (Some(_), ZipErrorKind::EntryOutOfRange { .. })
    ));
}

#[test]
fn other_methods_cannot_be_read() {
    let mut bzip = Entry::stored("b", b"data");
    bzip.method = Some(12);
    let file = ZipBuilder::new().entry(bzip).build();
    for (_, limits) in both() {
        let zip = ZipArchive::parse_with(&file, limits).unwrap();
        let e = zip.entries().next().unwrap().unwrap();
        assert_eq!(e.method(), CompressionMethod::Other(12));
        assert_eq!(
            zip_error(e.read().unwrap_err()),
            (
                Some("b".to_owned()),
                ZipErrorKind::UnsupportedMethod { method: 12 }
            )
        );
        // The raw bytes are there all the same.
        assert_eq!(e.compressed_data().unwrap(), b"data");
    }
}

#[test]
fn the_encryption_bit_is_information_unless_strict() {
    let mut enc = Entry::deflated("e", b"data data data");
    enc.flags = 1;
    let mut enc_stored = Entry::stored("s", b"stored");
    enc_stored.flags = 1;
    let enc_local_only = Entry::stored("l", b"local");
    let (mut file, layout) = ZipBuilder::new()
        .entry(enc)
        .entry(enc_stored)
        .entry(enc_local_only)
        .build_with_layout();
    // Mark the third entry encrypted in the local header only.
    put_u16(&mut file, layout.local_offsets[2] + 6, 1);
    let zip = ZipArchive::parse(&file).unwrap();
    let entries: Vec<_> = zip.entries().map(Result::unwrap).collect();
    assert!(entries[0].is_encrypted());
    assert!(entries[1].is_encrypted());
    assert!(!entries[2].is_encrypted());
    // Android never looks at the bit: the data is what it is.
    assert_eq!(&*entries[0].read().unwrap(), b"data data data");
    assert_eq!(&*entries[1].read().unwrap(), b"stored");
    assert_eq!(&*entries[2].read().unwrap(), b"local");
    let zip = ZipArchive::parse_with(&file, strict()).unwrap();
    let entries: Vec<_> = zip.entries().map(Result::unwrap).collect();
    for (e, name) in entries[..2].iter().zip(["e", "s"]) {
        assert_eq!(
            zip_error(e.read().unwrap_err()),
            (Some(name.to_owned()), ZipErrorKind::Encrypted)
        );
    }
    assert_eq!(
        zip_error(entries[2].read().unwrap_err()),
        (
            Some("l".to_owned()),
            ZipErrorKind::LocalHeaderMismatch {
                field: "encryption flag"
            }
        )
    );
}

#[test]
fn limits_bound_what_is_inflated() {
    // Two million zero bytes deflate to a few kilobytes: a ratio past 100.
    let zeros = vec![0u8; 2 << 20];
    let file = ZipBuilder::new()
        .entry(Entry::deflated("zeros", &zeros))
        .entry(Entry::deflated("text", &text(10_000)))
        .build();
    let zip = ZipArchive::parse(&file).unwrap();
    let zeros_entry = zip.find(b"zeros").unwrap().unwrap();
    assert!(zeros_entry.compressed_size() * 100 < zeros_entry.uncompressed_size());
    assert!(matches!(
        zip_error(zeros_entry.read().unwrap_err()),
        (Some(name), ZipErrorKind::SuspiciousRatio { limit: 100, .. }) if name == "zeros"
    ));
    // Raising the floor above the entry lets it through.
    let lenient =
        ZipArchive::parse_with(&file, ZipLimits::DEFAULT.with_max_ratio(100, 4 << 20)).unwrap();
    assert_eq!(lenient.limits().ratio_floor, 4 << 20);
    assert_eq!(
        lenient
            .find(b"zeros")
            .unwrap()
            .unwrap()
            .read()
            .unwrap()
            .len(),
        zeros.len()
    );
    // A size limit.
    let strict =
        ZipArchive::parse_with(&file, ZipLimits::DEFAULT.with_max_entry_size(9_999)).unwrap();
    let text_entry = strict.find(b"text").unwrap().unwrap();
    assert_eq!(
        zip_error(text_entry.read().unwrap_err()),
        (
            Some("text".to_owned()),
            ZipErrorKind::TooLarge {
                size: 10_000,
                limit: 9_999
            }
        )
    );
    // A budget shared by one extraction pass.
    let text_entry = zip.find(b"text").unwrap().unwrap();
    let mut budget = 15_000u64;
    assert_eq!(text_entry.read_within(&mut budget).unwrap().len(), 10_000);
    assert_eq!(budget, 5_000);
    assert_eq!(
        zip_error(text_entry.read_within(&mut budget).unwrap_err()),
        (
            Some("text".to_owned()),
            ZipErrorKind::TotalTooLarge {
                limit: ZipLimits::DEFAULT.max_total_size
            }
        )
    );
    assert!(text_entry.read_checked(&mut budget).is_err());
    assert_eq!(budget, 5_000);
}

#[test]
fn lies_about_the_inflated_size_are_caught() {
    let data = text(3000);
    let entry = Entry::deflated("d", &data);
    let compressed = entry.compressed().len() as u32;
    for (declared, expected) in [
        (
            3001u32,
            ZipErrorKind::TruncatedDeflateStream {
                expected: 3001,
                produced: 3000,
            },
        ),
        (2999, ZipErrorKind::InflatedSizeExceeded { expected: 2999 }),
    ] {
        let mut e = entry.clone();
        e.local_sizes = Some((compressed, declared));
        e.central_sizes = Some((compressed, declared));
        let file = ZipBuilder::new().entry(e).build();
        let zip = ZipArchive::parse(&file).unwrap();
        let e = zip.entries().next().unwrap().unwrap();
        assert_eq!(e.uncompressed_size(), u64::from(declared));
        assert_eq!(
            zip_error(e.read().unwrap_err()),
            (Some("d".to_owned()), expected)
        );
    }
    // A corrupt stream.
    let (mut file, layout) = ZipBuilder::new().entry(entry.clone()).build_with_layout();
    let data_at = layout.local_offsets[0] + LOCAL_LEN + 1;
    file[data_at] = 0xFF;
    file[data_at + 1] = 0xFF;
    let zip = ZipArchive::parse(&file).unwrap();
    let e = zip.entries().next().unwrap().unwrap();
    assert!(matches!(
        zip_error(e.read().unwrap_err()),
        (Some(_), ZipErrorKind::BadDeflateStream { .. })
    ));
    // A stream cut short.
    let mut short = entry.clone();
    let cut = entry.compressed()[..compressed as usize / 2].to_vec();
    short.local_sizes = Some((cut.len() as u32, 3000));
    short.central_sizes = Some((cut.len() as u32, 3000));
    short.deflate = false;
    short.method = Some(8);
    short.data = cut;
    short.crc = Some(crc32(&data));
    let file = ZipBuilder::new().entry(short).build();
    let zip = ZipArchive::parse(&file).unwrap();
    let e = zip.entries().next().unwrap().unwrap();
    assert!(matches!(
        zip_error(e.read().unwrap_err()),
        (
            Some(_),
            ZipErrorKind::TruncatedDeflateStream { expected: 3000, .. }
        )
    ));
}

#[test]
fn names_are_bytes_with_a_lossy_view() {
    let mut e = Entry::stored("caf\u{e9}", b"1");
    e.flags = 1 << 11;
    let mut raw = Entry::stored("x", b"2");
    raw.name = vec![b'a', 0xFF, b'b'];
    let file = ZipBuilder::new().entry(e).entry(raw).build();
    let zip = ZipArchive::parse(&file).unwrap();
    let entries: Vec<_> = zip.entries().map(Result::unwrap).collect();
    assert!(entries[0].name_is_utf8());
    assert_eq!(entries[0].name(), "caf\u{e9}");
    assert!(!entries[1].name_is_utf8());
    assert_eq!(entries[1].name_bytes(), [b'a', 0xFF, b'b']);
    assert_eq!(entries[1].name(), "a\u{fffd}b");
    assert_eq!(
        &*zip
            .find(&[b'a', 0xFF, b'b'])
            .unwrap()
            .unwrap()
            .read()
            .unwrap(),
        b"2"
    );
}

#[test]
fn a_dex_entry_round_trips_through_every_shape() {
    let dex = tiny_dex();
    let mut descriptor = Entry::deflated("classes2.dex", &dex);
    descriptor.descriptor = true;
    let mut zip64 = Entry::stored("classes3.dex", &dex);
    zip64.zip64 = true;
    let file = ZipBuilder::new()
        .entry(Entry::stored("classes.dex", &dex))
        .entry(descriptor)
        .entry(zip64)
        .entry(Entry::deflated("classes4.dex", &dex))
        .comment(b"built by the tests")
        .build();
    for (label, limits) in both() {
        let zip = ZipArchive::parse_with(&file, limits).unwrap();
        for e in zip.entries() {
            let e = e.unwrap();
            let bytes = e.read().unwrap();
            assert_eq!(&*bytes, &dex[..], "{label}: {}", e.name());
            let dex = dexrs_format::Dex::open(&bytes).unwrap();
            assert!(dex.verify().is_ok());
        }
    }
}

#[test]
fn errors_display_the_entry_its_record_and_the_reason() {
    let mut e = Entry::stored("classes.dex", b"abc");
    e.crc = Some(0);
    let (file, layout) = ZipBuilder::new().entry(e).build_with_layout();
    let zip = ZipArchive::parse_with(&file, strict()).unwrap();
    let err = zip.entries().next().unwrap().unwrap().read().unwrap_err();
    assert_eq!(layout.central_offsets[0], 0x2C);
    assert_eq!(
        err.to_string(),
        format!(
            "ZIP entry \"classes.dex\" (record 0 at 0x2c): CRC-32 mismatch: the archive declares \
             0x00000000, the data has {:#010x}",
            crc32(b"abc")
        )
    );
    assert_eq!(
        ZipArchive::parse(b"nothing here").unwrap_err().to_string(),
        "ZIP archive: no end of central directory record ends the file"
    );
}
