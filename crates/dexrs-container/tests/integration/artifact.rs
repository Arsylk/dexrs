//! Artifacts over the fixture files and over hand-built archives: what is
//! recognised, which DEX entries come out in which order, that stored
//! entries are borrowed, that containers are split and shared, and that
//! archives Android loads despite their anomalies load here too (and fail
//! under `ZipLimits::strict`).

// Tests assert on inputs they built or read themselves; unwrap, indexing and panic are the
// intended failure mode here.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use super::common;

use std::path::PathBuf;

use common::{
    Entry, LOCAL_LEN, Layout, SENTINEL32, ZipBuilder, external, is_within, put_u16, put_u32,
    signing_block, tiny_dex,
};
use dexrs_container::{
    Artifact, ArtifactKind, Bytes, DexEntry, Error, ZipErrorKind, ZipLimits, classes_dex_number,
    crc32,
};
use dexrs_format::{Dex, Version, container_sections};
use dexrs_testkit::{external_dir, external_fixtures, fixtures};

fn names(artifact: &Artifact) -> Vec<String> {
    artifact
        .dex_entries()
        .unwrap()
        .iter()
        .map(ToString::to_string)
        .collect()
}

fn from_vec(name: &str, bytes: Vec<u8>) -> Artifact {
    Artifact::from_bytes(name, Bytes::from(bytes)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn strict() -> ZipLimits {
    ZipLimits::DEFAULT.with_strict(true)
}

/// The entry name and reason of an [`Error::Zip`].
fn zip_error(e: Error) -> (Option<String>, ZipErrorKind) {
    match e {
        Error::Zip { entry, reason, .. } => (entry, reason),
        other => panic!("not a ZIP error: {other}"),
    }
}

#[test]
fn multidex_apk_has_two_entries_in_order() {
    let path = external_dir().join("multidex.apk");
    let artifact = Artifact::open(&path).unwrap();
    assert_eq!(artifact.kind(), ArtifactKind::Zip);
    assert_eq!(artifact.path(), path);
    assert_eq!(artifact.name(), "multidex.apk");
    assert!(!artifact.is_mapped(), "278 KB is below the map threshold");
    assert_eq!(artifact.zip().unwrap().entry_count(), 6);
    assert_eq!(
        artifact.sha256_hex(),
        "eb3c68fa2b12819e8388000422963ed13d08dce5b2dde4b78472239356036577"
    );
    assert_eq!(artifact.sha256()[0], 0xEB);
    assert_eq!(artifact.limits(), ZipLimits::DEFAULT);
    assert!(format!("{artifact:?}").contains("kind: Zip"));

    let entries = artifact.dex_entries().unwrap();
    assert_eq!(names(&artifact), ["classes.dex", "classes2.dex"]);
    let first = &entries[0];
    assert_eq!(first.index(), 0);
    assert_eq!(first.section(), 0);
    assert_eq!(first.section_count(), 1);
    assert_eq!(first.header_offset(), 0);
    assert_eq!(first.range(), 0..276_712);
    assert!(first.is_borrowed(), "a stored entry borrows the archive");
    assert!(is_within(first.bytes(), artifact.bytes()));
    let second = &entries[1];
    assert_eq!(second.index(), 1);
    assert!(!second.is_borrowed(), "a deflated entry is inflated");
    assert_eq!(second.bytes().len(), 1412);
    assert_eq!(
        *second.sha256(),
        [
            0xBA, 0xBB, 0xC0, 0xF3, 0x0B, 0x37, 0x2B, 0x97, 0x78, 0xCE, 0x21, 0x3D, 0xE2, 0x21,
            0x9C, 0xC0, 0x40, 0xB8, 0x53, 0xA3, 0xBB, 0x8A, 0x64, 0x9E, 0xF4, 0xE0, 0x36, 0x6A,
            0x6F, 0xB7, 0xA6, 0x9E
        ]
    );
    for entry in &entries {
        assert_eq!(entry.crc_ok(), Some(true));
        assert_eq!(entry.overlaps(), None);
        assert!(entry.is_art_loadable());
        let dex = entry.open().unwrap_or_else(|e| panic!("{entry}: {e}"));
        assert_eq!(dex.version(), Version::V035);
        let stats = dex.verify().unwrap_or_else(|e| panic!("{entry}: {e}"));
        assert!(stats.class_defs > 0);
        assert!(dex.checksum_matches());
        let debug = format!("{entry:?}");
        assert!(debug.starts_with("DexEntry { name: \"classes"), "{debug}");
        assert!(
            debug.contains("crc_ok: Some(true), overlaps: None, art_loadable: true"),
            "{debug}"
        );
    }
    // Strict reading finds nothing to refuse in a well-formed application.
    let strict = Artifact::open_with(&path, strict()).unwrap();
    assert_eq!(names(&strict), ["classes.dex", "classes2.dex"]);
}

#[test]
fn container041_is_split_into_sections_that_share_the_container() {
    let path = external_dir().join("container041.dex");
    let artifact = Artifact::open(&path).unwrap();
    assert_eq!(artifact.kind(), ArtifactKind::Container);
    assert!(artifact.is_mapped(), "1.4 MB is above the map threshold");
    assert!(artifact.zip().is_none());
    assert_eq!(
        artifact.sha256_hex(),
        "b2061be0894fc63d2404287bc1d3ab25882b467e89f8dd853cb0c2be3e4ecd51"
    );
    let sections = container_sections(artifact.bytes()).unwrap();
    assert_eq!(sections.len(), 2);
    let entries = artifact.dex_entries().unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(
        names(&artifact),
        ["container041.dex#0", "container041.dex#1"]
    );
    for (i, entry) in entries.iter().enumerate() {
        assert_eq!(entry.name(), "container041.dex");
        assert_eq!(entry.index(), i);
        assert_eq!(entry.section(), i);
        assert_eq!(entry.section_count(), 2);
        assert_eq!(entry.range(), sections[i]);
        assert_eq!(entry.header_offset(), sections[i].start);
        assert!(entry.is_borrowed());
        assert_eq!(entry.bytes().len(), artifact.bytes().len());
        assert!(is_within(entry.bytes(), artifact.bytes()));
        // A bare file is not in an archive, and the runtime loads every section of it.
        assert_eq!(entry.crc_ok(), None);
        assert_eq!(entry.overlaps(), None);
        assert!(entry.is_art_loadable());
        // The hash is the artifact's own, computed once.
        assert!(std::ptr::eq(entry.sha256(), artifact.sha256()));
        let dex = entry.open().unwrap_or_else(|e| panic!("{entry}: {e}"));
        assert_eq!(dex.version(), Version::V041);
        assert_eq!(dex.header_offset(), sections[i].start);
        dex.verify().unwrap_or_else(|e| panic!("{entry}: {e}"));
    }
    // The sections share strings, so a section cannot be opened on its own.
    let first = &entries[0];
    assert!(Dex::open(&first.bytes()[first.range()]).is_err());
    let second = &entries[1];
    assert!(Dex::open(&second.bytes()[second.range()]).is_err());
    assert_ne!(
        entries[0].open().unwrap().class_defs().len(),
        entries[1].open().unwrap().class_defs().len()
    );
}

#[test]
fn every_fixture_opens_as_an_artifact_and_verifies() {
    let mut seen = 0;
    for f in external_fixtures() {
        let artifact = Artifact::open(&f.path).unwrap_or_else(|e| panic!("{}: {e}", f.name));
        // Every version 041 file is a container, of one logical file or more.
        let expected = if f.name.contains("041") {
            ArtifactKind::Container
        } else {
            ArtifactKind::Dex
        };
        assert_eq!(artifact.kind(), expected, "{}", f.name);
        let entries = artifact.dex_entries().unwrap();
        assert!(!entries.is_empty());
        for entry in &entries {
            assert_eq!(entry.name(), format!("{}.dex", f.name));
            assert!(entry.is_borrowed());
            let dex = entry.open().unwrap_or_else(|e| panic!("{entry}: {e}"));
            dex.verify().unwrap_or_else(|e| panic!("{entry}: {e}"));
            seen += 1;
        }
    }
    assert!(seen >= 9, "{seen}");
    let all = fixtures();
    assert!(!all.is_empty(), "no fixtures built");
    for f in all {
        let artifact = Artifact::open(&f.path).unwrap_or_else(|e| panic!("{}: {e}", f.name));
        let entries = artifact.dex_entries().unwrap();
        for entry in &entries {
            let dex = entry
                .open()
                .unwrap_or_else(|e| panic!("{}: {entry}: {e}", f.name));
            dex.verify()
                .unwrap_or_else(|e| panic!("{}: {entry}: {e}", f.name));
            if artifact.kind() == ArtifactKind::Zip {
                assert_eq!(entry.crc_ok(), Some(true), "{}: {entry}", f.name);
            }
        }
        // The fixtures are well formed, so strict reading gives the same entries.
        let strict = Artifact::open_with(&f.path, strict()).unwrap();
        assert_eq!(names(&strict).len(), entries.len(), "{}", f.name);
    }
}

#[test]
fn plain_dex_entry_is_named_after_the_file() {
    let path = external_dir().join("tiny.dex");
    let artifact = Artifact::open(&path).unwrap();
    assert_eq!(artifact.kind(), ArtifactKind::Dex);
    assert_eq!(artifact.bytes().len(), 1072);
    assert_eq!(
        artifact.sha256_hex(),
        "613fc5ffac5c463f250d86be2355acdd2c261b052d2cdb12ce63efb479469145"
    );
    let entries = artifact.dex_entries().unwrap();
    assert_eq!(entries.len(), 1);
    let e = &entries[0];
    assert_eq!(e.to_string(), "tiny.dex");
    assert_eq!(e.name(), "tiny.dex");
    assert_eq!((e.index(), e.section(), e.section_count()), (0, 0, 1));
    assert_eq!(e.header_offset(), 0);
    assert_eq!(e.range(), 0..1072);
    assert!(e.is_borrowed());
    assert!(is_within(e.bytes(), artifact.bytes()));
    assert_eq!(e.sha256(), artifact.sha256());
    assert!(e.open().unwrap().verify().is_ok());
    // A name without a file name part is used as is.
    let nameless = Artifact::from_bytes("", Bytes::from(tiny_dex())).unwrap();
    assert_eq!(nameless.name(), "");
    assert_eq!(nameless.dex_entries().unwrap()[0].to_string(), "");
}

#[test]
fn stored_dex_in_an_archive_is_zero_copy() {
    let dex = tiny_dex();
    let file = ZipBuilder::new()
        .entry(Entry::stored("AndroidManifest.xml", b"<manifest/>"))
        .entry(Entry::stored("classes.dex", &dex))
        .build();
    let artifact = from_vec("app.apk", file);
    assert_eq!(artifact.kind(), ArtifactKind::Zip);
    let entries = artifact.dex_entries().unwrap();
    assert_eq!(entries.len(), 1);
    assert!(entries[0].is_borrowed());
    assert!(is_within(entries[0].bytes(), artifact.bytes()));
    assert_eq!(entries[0].bytes(), &dex[..]);
    assert!(entries[0].open().unwrap().verify().is_ok());
}

#[test]
fn multidex_order_is_numeric_and_other_names_are_ignored() {
    let dex = tiny_dex();
    let mut builder = ZipBuilder::new();
    for name in [
        "classes10.dex",
        "classes2.dex",
        "classes1.dex",
        "classes.dex",
        "classes02.dex",
        "classes9.dex",
        "lib/classes.dex",
        "classes3.dex",
        "other.dex",
        "classes.dex.bak",
        "classes11.dex/",
    ] {
        builder = builder.entry(Entry::stored(name, &dex));
    }
    let artifact = from_vec("app.apk", builder.build());
    assert_eq!(
        names(&artifact),
        [
            "classes.dex",
            "classes2.dex",
            "classes3.dex",
            "classes9.dex",
            "classes10.dex"
        ]
    );
    let entries = artifact.dex_entries().unwrap();
    let numbers: Vec<u32> = entries
        .iter()
        .map(|e| classes_dex_number(e.name().as_bytes()).unwrap())
        .collect();
    assert_eq!(numbers, [1, 2, 3, 9, 10]);
    assert_eq!(
        entries.iter().map(DexEntry::index).collect::<Vec<_>>(),
        [0, 1, 2, 3, 4]
    );
    // Every one is listed, but ART stops at the first missing number, classes4.dex.
    assert_eq!(
        entries
            .iter()
            .map(DexEntry::is_art_loadable)
            .collect::<Vec<_>>(),
        [true, true, true, false, false]
    );
    let loadable = |files: &[&str]| {
        let mut builder = ZipBuilder::new();
        for name in files {
            builder = builder.entry(Entry::stored(name, &dex));
        }
        from_vec("gaps.apk", builder.build())
            .dex_entries()
            .unwrap()
            .iter()
            .map(|e| (e.to_string(), e.is_art_loadable()))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        loadable(&["classes3.dex", "classes.dex"]),
        [
            ("classes.dex".to_owned(), true),
            ("classes3.dex".to_owned(), false)
        ]
    );
    // Without classes.dex the runtime loads nothing at all.
    assert_eq!(
        loadable(&["classes4.dex", "classes2.dex"]),
        [
            ("classes2.dex".to_owned(), false),
            ("classes4.dex".to_owned(), false)
        ]
    );
}

#[test]
fn nested_dex_files_are_used_only_without_top_level_ones() {
    let dex = tiny_dex();
    let module = ZipBuilder::new()
        .entry(Entry::stored("base/dex/classes2.dex", &dex))
        .entry(Entry::stored("base/manifest/AndroidManifest.xml", b"x"))
        .entry(Entry::deflated("base/dex/classes.dex", &dex))
        .entry(Entry::stored("assets/classes.dex", &dex))
        .entry(Entry::stored("base/dex/", b""))
        .build();
    let artifact = from_vec("base.aab", module);
    assert_eq!(
        names(&artifact),
        [
            "assets/classes.dex",
            "base/dex/classes.dex",
            "base/dex/classes2.dex"
        ]
    );
    for e in artifact.dex_entries().unwrap() {
        assert!(e.open().unwrap().verify().is_ok(), "{e}");
        // ART never opens a DEX file below the top level of an archive.
        assert!(!e.is_art_loadable(), "{e}");
    }
    let with_top = ZipBuilder::new()
        .entry(Entry::stored("base/dex/classes2.dex", &dex))
        .entry(Entry::stored("classes.dex", &dex))
        .build();
    assert_eq!(names(&from_vec("app.apk", with_top)), ["classes.dex"]);
}

#[test]
fn a_container_inside_an_archive_is_split_and_shared() {
    let container = external("container041.dex");
    let sections = container_sections(&container).unwrap();
    let bare = from_vec("c.dex", container.clone());
    for (label, entry) in [
        ("stored", Entry::stored("classes.dex", &container)),
        ("deflated", Entry::deflated("classes.dex", &container)),
    ] {
        let file = ZipBuilder::new()
            .entry(entry)
            .entry(Entry::stored("classes2.dex", &tiny_dex()))
            .build();
        let artifact = from_vec("app.apk", file);
        let entries = artifact.dex_entries().unwrap();
        assert_eq!(
            names(&artifact),
            ["classes.dex#0", "classes.dex#1", "classes2.dex"],
            "{label}"
        );
        assert_eq!(entries[0].is_borrowed(), label == "stored");
        assert_eq!(entries[1].is_borrowed(), label == "stored");
        // Both sections open over the same bytes, inflated once.
        assert_eq!(
            entries[0].bytes().as_ptr(),
            entries[1].bytes().as_ptr(),
            "{label}"
        );
        assert_eq!(entries[0].bytes().len(), container.len());
        // And their hash is computed once for both, a clone included; it is the container's.
        let hash = entries[0].sha256();
        assert!(std::ptr::eq(hash, entries[1].sha256()), "{label}");
        assert!(std::ptr::eq(hash, entries[1].clone().sha256()), "{label}");
        assert_eq!(hash, bare.sha256(), "{label}");
        assert_ne!(hash, entries[2].sha256(), "{label}");
        for (i, e) in entries[..2].iter().enumerate() {
            assert_eq!(e.index(), i);
            assert_eq!(e.section(), i);
            assert_eq!(e.section_count(), 2);
            assert_eq!(e.header_offset(), sections[i].start);
            assert_eq!(e.range(), sections[i]);
            assert_eq!(e.crc_ok(), Some(true));
            assert!(e.is_art_loadable());
            let dex = e.open().unwrap_or_else(|err| panic!("{label}: {e}: {err}"));
            dex.verify()
                .unwrap_or_else(|err| panic!("{label}: {e}: {err}"));
        }
        assert_eq!(entries[2].index(), 2);
        assert_eq!(entries[2].section_count(), 1);
        assert!(entries[2].open().unwrap().verify().is_ok());
    }
}

#[test]
fn duplicate_dex_names_are_rejected_with_both_records() {
    let dex = tiny_dex();
    let (dup, layout) = ZipBuilder::new()
        .entry(Entry::stored("classes.dex", &dex))
        .entry(Entry::stored("classes2.dex", &dex))
        .entry(Entry::deflated("classes.dex", &dex))
        .build_with_layout();
    for limits in [ZipLimits::DEFAULT, strict()] {
        let artifact =
            Artifact::from_bytes_with("dup.apk", Bytes::from(dup.clone()), limits).unwrap();
        match artifact.dex_entries() {
            Err(Error::Zip {
                entry: Some(name),
                index: Some(2),
                record_offset: Some(at),
                reason: ZipErrorKind::DuplicateName { first: 0 },
            }) => {
                assert_eq!(name, "classes.dex");
                assert_eq!(at, layout.central_offsets[2] as u64);
            }
            other => panic!("{other:?}"),
        }
    }
    let e = from_vec("dup.apk", dup).dex_entries().unwrap_err();
    assert_eq!(
        e.to_string(),
        format!(
            "ZIP entry \"classes.dex\" (record 2 at {:#x}): the name occurs more than once in the \
             archive, first in record 0",
            layout.central_offsets[2]
        )
    );
}

#[test]
fn overlapping_dex_entries_are_reported_and_refused_when_strict() {
    let dex = tiny_dex();
    // classes2.dex's local header and data sit inside classes.dex's data.
    let inner = Entry::stored("classes2.dex", &dex);
    let outer = Entry::stored("classes.dex", &inner.local_bytes());
    let mut inner_record = inner;
    inner_record.skip_local = true;
    inner_record.local_offset = Some((LOCAL_LEN + "classes.dex".len()) as u64);
    let overlap = ZipBuilder::new().entry(outer).entry(inner_record).build();
    let artifact = from_vec("overlap.apk", overlap.clone());
    // On its own each entry reads fine, as FindEntry sees it.
    let zip = artifact.zip().unwrap();
    assert_eq!(
        &*zip.find(b"classes2.dex").unwrap().unwrap().read().unwrap(),
        &dex[..]
    );
    // Android does not look for overlaps, so the entries load and say so.
    let entries = artifact.dex_entries().unwrap();
    assert_eq!(names(&artifact), ["classes.dex", "classes2.dex"]);
    assert_eq!(entries[0].overlaps(), Some(1));
    assert_eq!(entries[1].overlaps(), Some(0));
    assert!(entries[1].open().unwrap().verify().is_ok());
    let strict = Artifact::from_bytes_with("overlap.apk", Bytes::from(overlap), strict()).unwrap();
    assert_eq!(
        zip_error(strict.dex_entries().unwrap_err()),
        (
            Some("classes2.dex".to_owned()),
            ZipErrorKind::OverlappingEntries { other: 0 }
        )
    );
}

/// An APK with a manifest and one `classes.dex` built from `dex`, which
/// `patch` may change after the archive is written.
fn apk(dex: Entry, patch: impl FnOnce(&mut Vec<u8>, &Layout)) -> Vec<u8> {
    let (mut file, layout) = ZipBuilder::new()
        .entry(Entry::deflated("AndroidManifest.xml", b"<manifest/>"))
        .entry(dex)
        .entry(Entry::stored("resources.arsc", b"\x02\x00\x0c\x00"))
        .build_with_layout();
    patch(&mut file, &layout);
    file
}

/// A stored `classes.dex` whose data starts on a 4-byte boundary in
/// [`apk`], the shape ART maps without copying.
fn aligned(data: &[u8]) -> Entry {
    let mut e = Entry::stored("classes.dex", data);
    let before = Entry::deflated("AndroidManifest.xml", b"<manifest/>")
        .local_bytes()
        .len();
    e.local_extra = vec![0; (4 - (before + e.local_header_len()) % 4) % 4];
    assert_eq!((before + e.local_header_len()) % 4, 0);
    e
}

#[test]
fn archives_android_loads_load_by_default_and_fail_when_strict() {
    let dex = tiny_dex();
    let none = |_: &mut Vec<u8>, _: &Layout| {};
    let with = |f: fn(&mut Entry)| {
        let mut e = aligned(&dex);
        f(&mut e);
        e
    };
    let deflated_with = |f: fn(&mut Entry)| {
        let mut e = Entry::deflated("classes.dex", &dex);
        f(&mut e);
        e
    };
    let mut padded = dex.clone();
    padded.extend([0xEE; 16]);
    let mut longer = aligned(&padded);
    longer.local_sizes = Some((padded.len() as u32, dex.len() as u32));
    longer.central_sizes = Some((padded.len() as u32, dex.len() as u32));
    longer.crc = Some(crc32(&dex));
    let bad_crc = ZipErrorKind::BadCrc {
        expected: 0xDEAD_BEEF,
        actual: crc32(&dex),
    };
    // Each case: what it is, the archive, whether its CRC-32 holds, and what strict reading says.
    let cases: Vec<(&str, Vec<u8>, bool, ZipErrorKind)> = vec![
        (
            "pseudo-encrypted, stored",
            apk(with(|e| e.flags = 1), none),
            true,
            ZipErrorKind::Encrypted,
        ),
        (
            "pseudo-encrypted, deflated",
            apk(deflated_with(|e| e.flags = 1), none),
            true,
            ZipErrorKind::Encrypted,
        ),
        (
            "encryption bit in the local header only",
            apk(aligned(&dex), |f, l| put_u16(f, l.local_offsets[1] + 6, 1)),
            true,
            ZipErrorKind::LocalHeaderMismatch {
                field: "encryption flag",
            },
        ),
        (
            "garbage local method",
            apk(with(|e| e.local_method = Some(0x1234)), none),
            true,
            ZipErrorKind::LocalHeaderMismatch {
                field: "compression method",
            },
        ),
        (
            "stored, but the local header says deflate",
            apk(with(|e| e.local_method = Some(8)), none),
            true,
            ZipErrorKind::LocalHeaderMismatch {
                field: "compression method",
            },
        ),
        (
            "wrong CRC-32, stored and aligned",
            apk(with(|e| e.crc = Some(0xDEAD_BEEF)), none),
            false,
            bad_crc,
        ),
        (
            "wrong CRC-32, deflated",
            apk(deflated_with(|e| e.crc = Some(0xDEAD_BEEF)), none),
            false,
            bad_crc,
        ),
        (
            "stored with a larger compressed size",
            apk(longer, none),
            true,
            ZipErrorKind::StoredSizesDiffer {
                compressed: padded.len() as u64,
                uncompressed: dex.len() as u64,
            },
        ),
        (
            "classes.dex on another disk",
            apk(aligned(&dex), |f, l| {
                put_u16(f, l.central_offsets[1] + 34, 1);
            }),
            true,
            ZipErrorKind::MultiDisk,
        ),
    ];
    for (label, file, crc_ok, refused) in cases {
        let artifact = from_vec("app.apk", file.clone());
        let entries = artifact
            .dex_entries()
            .unwrap_or_else(|e| panic!("{label}: {e}"));
        assert_eq!(entries.len(), 1, "{label}");
        let entry = &entries[0];
        assert_eq!(entry.to_string(), "classes.dex", "{label}");
        assert_eq!(entry.bytes(), &dex[..], "{label}");
        assert_eq!(entry.crc_ok(), Some(crc_ok), "{label}");
        assert!(entry.is_art_loadable(), "{label}");
        let opened = entry.open().unwrap_or_else(|e| panic!("{label}: {e}"));
        opened.verify().unwrap_or_else(|e| panic!("{label}: {e}"));
        assert!(opened.checksum_matches(), "{label}");
        let strict = Artifact::from_bytes_with("app.apk", Bytes::from(file), strict())
            .unwrap_or_else(|e| panic!("{label}: {e}"));
        assert_eq!(
            zip_error(strict.dex_entries().unwrap_err()),
            (Some("classes.dex".to_owned()), refused),
            "{label}"
        );
    }
    // Disk numbers of the end of central directory record refuse the archive itself when strict.
    for at in [4, 6, 8] {
        let file = apk(aligned(&dex), |f, l| put_u16(f, l.eocd_offset + at, 1));
        assert_eq!(names(&from_vec("app.apk", file.clone())), ["classes.dex"]);
        assert_eq!(
            zip_error(
                Artifact::from_bytes_with("app.apk", Bytes::from(file), strict()).unwrap_err()
            ),
            (None, ZipErrorKind::MultiDisk)
        );
    }
}

#[test]
fn a_corrupt_unrelated_record_does_not_hide_the_dex_files() {
    let dex = tiny_dex();
    let (file, layout) = ZipBuilder::new()
        .entry(Entry::deflated("assets/junk.bin", &[7; 300]))
        .entry(Entry::stored("res/raw/x", b"abc"))
        .entry(Entry::stored("classes.dex", &dex))
        .build_with_layout();
    let junk = layout.central_offsets[0];
    let raw = layout.central_offsets[1];
    let junk_extra = (junk + 46 + "assets/junk.bin".len()) as u64;
    // What is damaged, where, the value, and what strict reading refuses the listing with.
    let variants: [(&str, usize, u32, bool, &str, ZipErrorKind); 4] = [
        (
            "compressed size past the directory",
            junk + 20,
            0x7FFF_0000,
            false,
            "assets/junk.bin",
            ZipErrorKind::EntryOutOfRange {
                offset: 0,
                compressed_size: 0x7FFF_0000,
                limit: layout.cd_offset as u64,
            },
        ),
        (
            "zip64 size without a block",
            junk + 24,
            SENTINEL32,
            false,
            "assets/junk.bin",
            ZipErrorKind::BadExtraField { at: junk_extra },
        ),
        (
            "disk number",
            junk + 34,
            1,
            true,
            "assets/junk.bin",
            ZipErrorKind::MultiDisk,
        ),
        (
            "stored sizes that differ",
            raw + 24,
            4,
            false,
            "res/raw/x",
            ZipErrorKind::StoredSizesDiffer {
                compressed: 3,
                uncompressed: 4,
            },
        ),
    ];
    for (label, at, value, sixteen_bits, damaged, refused) in variants {
        let mut bytes = file.clone();
        if sixteen_bits {
            put_u16(&mut bytes, at, value as u16);
        } else {
            put_u32(&mut bytes, at, value);
        }
        // Android lists the archive and opens classes.dex; so does the default reading.
        let artifact = from_vec("app.apk", bytes.clone());
        let entries = artifact
            .dex_entries()
            .unwrap_or_else(|e| panic!("{label}: {e}"));
        assert_eq!(entries.len(), 1, "{label}");
        assert!(entries[0].open().unwrap().verify().is_ok(), "{label}");
        let found = artifact.zip().unwrap().find(b"classes.dex").unwrap();
        assert_eq!(&*found.unwrap().read().unwrap(), &dex[..], "{label}");
        // Strict reading refuses the damaged record as soon as it meets it.
        let strict = Artifact::from_bytes_with("app.apk", Bytes::from(bytes), strict())
            .unwrap_or_else(|e| panic!("{label}: {e}"));
        assert_eq!(
            zip_error(strict.dex_entries().unwrap_err()),
            (Some(damaged.to_owned()), refused),
            "{label}"
        );
    }
}

#[test]
fn deflated_entries_together_are_held_to_the_ratio() {
    // Eight entries of 64 KiB of zeros: each under the floor, each a thousand to one.
    let zeros = vec![0u8; 64 << 10];
    let mut builder = ZipBuilder::new();
    for n in 1..=8 {
        let name = if n == 1 {
            "classes.dex".to_owned()
        } else {
            format!("classes{n}.dex")
        };
        builder = builder.entry(Entry::deflated(&name, &zeros));
    }
    let file = builder.build();
    let limits = ZipLimits::DEFAULT.with_max_ratio(10, 64 << 10);
    let artifact =
        Artifact::from_bytes_with("bomb.apk", Bytes::from(file.clone()), limits).unwrap();
    // Each one passes alone...
    for e in artifact.zip().unwrap().entries() {
        assert_eq!(e.unwrap().read().unwrap().len(), 64 << 10);
    }
    // ...but not all of them in one pass, which is granted the floor once.
    match artifact.dex_entries() {
        Err(Error::Zip {
            entry: None,
            reason:
                ZipErrorKind::SuspiciousTotalRatio {
                    compressed,
                    uncompressed,
                    limit: 10,
                },
            ..
        }) => {
            assert_eq!(uncompressed, 8 * (64 << 10));
            assert!(compressed < 2000, "{compressed}");
        }
        other => panic!("{other:?}"),
    }
    // The default floor of 1 MiB covers them.
    assert_eq!(from_vec("bomb.apk", file).dex_entries().unwrap().len(), 8);
}

#[test]
fn an_apk_signing_block_before_the_directory_is_skipped() {
    let dex = tiny_dex();
    let (file, layout) = ZipBuilder::new()
        .entry(Entry::deflated("AndroidManifest.xml", b"<manifest/>"))
        .entry(Entry::stored("classes.dex", &dex))
        .entry(Entry::deflated("classes2.dex", &dex))
        .gap(&signing_block(4096))
        .build_with_layout();
    assert_eq!(
        &file[layout.cd_offset - 16..layout.cd_offset],
        b"APK Sig Block 42"
    );
    for limits in [ZipLimits::DEFAULT, strict()] {
        let artifact =
            Artifact::from_bytes_with("signed.apk", Bytes::from(file.clone()), limits).unwrap();
        assert_eq!(names(&artifact), ["classes.dex", "classes2.dex"]);
        for e in artifact.dex_entries().unwrap() {
            assert_eq!(e.crc_ok(), Some(true));
            assert_eq!(e.overlaps(), None);
            assert!(e.open().unwrap().verify().is_ok(), "{e}");
        }
    }
}

#[test]
fn entry_labels_escape_control_characters() {
    let dex = tiny_dex();
    let hostile = "\u{1b}]0;owned\u{7}\u{1b}[2J/classes.dex";
    let file = ZipBuilder::new()
        .entry(Entry::stored(hostile, &dex))
        .build();
    let artifact = from_vec("app.apk", file);
    let entries = artifact.dex_entries().unwrap();
    assert_eq!(entries[0].name(), hostile);
    let label = entries[0].to_string();
    assert_eq!(label, "\\u{1b}]0;owned\\u{7}\\u{1b}[2J/classes.dex");
    assert!(!label.chars().any(char::is_control));
    // A broken container under such a name: the error names it escaped too.
    let mut broken = external("container041.dex");
    broken.truncate(0x100);
    let file = ZipBuilder::new()
        .entry(Entry::stored(
            "\u{1b}[31mred\u{1b}[0m/classes2.dex",
            &broken,
        ))
        .build();
    let text = from_vec("app.apk", file)
        .dex_entries()
        .unwrap_err()
        .to_string();
    assert!(
        text.starts_with("\\u{1b}[31mred\\u{1b}[0m/classes2.dex: "),
        "{text}"
    );
    assert!(!text.chars().any(char::is_control), "{text}");
}

#[test]
fn archives_without_dex_files_have_no_entries() {
    let file = ZipBuilder::new()
        .entry(Entry::deflated("AndroidManifest.xml", b"<manifest/>"))
        .entry(Entry::stored("resources.arsc", b"\x02\x00\x0c\x00"))
        .build();
    let artifact = from_vec("split_config.xxhdpi.apk", file);
    assert_eq!(artifact.kind(), ArtifactKind::Zip);
    assert!(artifact.dex_entries().unwrap().is_empty());
    let empty = from_vec("empty.zip", ZipBuilder::new().build());
    assert!(empty.dex_entries().unwrap().is_empty());
}

#[test]
fn unrecognised_inputs_are_errors_with_the_path() {
    let dir = std::env::temp_dir().join(format!("dexrs-container-artifact-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let junk = dir.join("junk.bin");
    std::fs::write(&junk, b"hello world").unwrap();
    match Artifact::open(&junk) {
        Err(Error::NotAnArtifact { path, magic, len }) => {
            assert_eq!(path, junk);
            assert_eq!(&magic, b"hell");
            assert_eq!(len, 11);
        }
        other => panic!("{other:?}"),
    }
    let pk = dir.join("broken.apk");
    std::fs::write(&pk, b"PK\x03\x04 not really").unwrap();
    match Artifact::open(&pk) {
        Err(Error::Zip {
            entry: None,
            reason: ZipErrorKind::NoEndOfCentralDirectory,
            ..
        }) => {}
        other => panic!("{other:?}"),
    }
    let missing = dir.join("missing.apk");
    match Artifact::open(&missing) {
        Err(Error::Io { path, .. }) => assert_eq!(path, missing),
        other => panic!("{other:?}"),
    }
    match Artifact::open(&dir) {
        Err(Error::Io { path, .. }) => assert_eq!(path, dir),
        other => panic!("{other:?}"),
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(matches!(
        Artifact::from_bytes(PathBuf::from("x"), Bytes::default()),
        Err(Error::NotAnArtifact { len: 0, .. })
    ));
}

#[test]
fn broken_dex_files_report_the_entry() {
    let file = ZipBuilder::new()
        .entry(Entry::stored("classes.dex", b"dex\n035\0 but nothing else"))
        .entry(Entry::deflated("classes2.dex", b"not a dex at all"))
        .build();
    let artifact = from_vec("app.apk", file);
    // Nothing is validated until an entry is opened.
    let entries = artifact.dex_entries().unwrap();
    assert_eq!(entries.len(), 2);
    match entries[0].open() {
        Err(Error::Format { entry, source }) => {
            assert_eq!(entry, "classes.dex");
            assert!(
                matches!(source, dexrs_format::Error::Truncated { .. }),
                "{source}"
            );
        }
        other => panic!("{other:?}"),
    }
    match entries[1].open() {
        Err(Error::Format { entry, source }) => {
            assert_eq!(entry, "classes2.dex");
            assert!(
                matches!(source, dexrs_format::Error::BadMagic { .. }),
                "{source}"
            );
        }
        other => panic!("{other:?}"),
    }
    // A container must split when listed, so a broken one fails there.
    let mut broken = external("container041.dex");
    broken.truncate(0x100);
    let file = ZipBuilder::new()
        .entry(Entry::deflated("classes.dex", &broken))
        .build();
    match from_vec("app.apk", file).dex_entries() {
        Err(Error::Format { entry, source }) => {
            assert_eq!(entry, "classes.dex");
            assert!(
                matches!(
                    source,
                    dexrs_format::Error::BadFileSize { .. }
                        | dexrs_format::Error::BadContainerSize { .. }
                ),
                "{source}"
            );
        }
        other => panic!("{other:?}"),
    }
    let bare = Artifact::from_bytes("c.dex", Bytes::from(broken)).unwrap();
    assert_eq!(bare.kind(), ArtifactKind::Container);
    assert!(matches!(bare.dex_entries(), Err(Error::Format { .. })));
}

#[test]
fn limits_apply_to_the_entries_of_an_artifact() {
    let path = external_dir().join("multidex.apk");
    let limits = ZipLimits::DEFAULT.with_max_total_size(276_712 + 1_000);
    let artifact = Artifact::open_with(&path, limits).unwrap();
    assert_eq!(artifact.limits(), limits);
    match artifact.dex_entries() {
        Err(Error::Zip {
            entry: Some(name),
            reason: ZipErrorKind::TotalTooLarge { limit },
            ..
        }) => {
            assert_eq!(name, "classes2.dex");
            assert_eq!(limit, 276_712 + 1_000);
        }
        other => panic!("{other:?}"),
    }
    let limits = ZipLimits::DEFAULT.with_max_entry_size(1_000);
    let artifact = Artifact::open_with(&path, limits).unwrap();
    assert!(matches!(
        artifact.dex_entries(),
        Err(Error::Zip {
            reason: ZipErrorKind::TooLarge { .. },
            ..
        })
    ));
}
