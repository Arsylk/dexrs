//! Unit, adversarial, and real-APK tests for `dexrs_server::arsc`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stdout,
    clippy::print_stderr
)]

use std::path::PathBuf;
use std::time::Instant;

use dexrs_container::{Artifact, Bytes};
use dexrs_json::JsonValue;
use dexrs_server::arsc::{
    ArscError, MAX_DECODED_POOL_BYTES, parse_arsc, parse_resources_from_artifact,
};
use dexrs_server::axml::parse_manifest_from_artifact;

// ---------------------------------------------------------------------------
// Synthetic binary ARSC encoder for deterministic test fixtures
// ---------------------------------------------------------------------------

const RES_STRING_POOL_TYPE: u16 = 0x0001;
const RES_TABLE_TYPE: u16 = 0x0002;
const RES_TABLE_PACKAGE_TYPE: u16 = 0x0200;
const RES_TABLE_TYPE_TYPE: u16 = 0x0201;
const RES_TABLE_TYPE_SPEC_TYPE: u16 = 0x0202;

const TYPE_FLAG_SPARSE: u8 = 0x01;
const TYPE_FLAG_OFFSET16: u8 = 0x02;

const NO_ENTRY_32: u32 = 0xFFFF_FFFF;
const NO_ENTRY_16: u16 = 0xFFFF;

const ENTRY_FLAG_COMPLEX: u16 = 0x0001;
const ENTRY_FLAG_COMPACT: u16 = 0x0008;

const TYPE_REFERENCE: u8 = 0x01;
const TYPE_STRING: u8 = 0x03;
const TYPE_FLOAT: u8 = 0x04;
const TYPE_INT_DEC: u8 = 0x10;
const TYPE_INT_HEX: u8 = 0x11;
const TYPE_INT_BOOLEAN: u8 = 0x12;
const TYPE_INT_COLOR_ARGB8: u8 = 0x1c;
const TYPE_INT_COLOR_RGB8: u8 = 0x1d;
const TYPE_INT_COLOR_ARGB4: u8 = 0x1e;
const TYPE_INT_COLOR_RGB4: u8 = 0x1f;

#[derive(Clone, Copy)]
enum PoolEncoding {
    Utf16,
    Utf8,
}

fn push_chunk_header(buf: &mut Vec<u8>, chunk_type: u16, header_size: u16, size: u32) {
    buf.extend_from_slice(&chunk_type.to_le_bytes());
    buf.extend_from_slice(&header_size.to_le_bytes());
    buf.extend_from_slice(&size.to_le_bytes());
}

fn write_utf8_len(out: &mut Vec<u8>, len: usize) {
    if len > 0x7F {
        out.push(((len >> 8) as u8) | 0x80);
        out.push((len & 0xFF) as u8);
    } else {
        out.push(len as u8);
    }
}

fn encode_string_pool(strings: &[&str], encoding: PoolEncoding) -> Vec<u8> {
    let count = strings.len();
    let mut offsets = Vec::with_capacity(count);
    let mut data = Vec::new();
    let flags: u32 = match encoding {
        PoolEncoding::Utf16 => 0,
        PoolEncoding::Utf8 => 0x0100,
    };

    for &s in strings {
        offsets.push(data.len() as u32);
        match encoding {
            PoolEncoding::Utf16 => {
                let units: Vec<u16> = s.encode_utf16().collect();
                let len = units.len();
                if len > 0x7FFF {
                    let hi = ((len >> 16) as u16) | 0x8000;
                    let lo = (len & 0xFFFF) as u16;
                    data.extend_from_slice(&hi.to_le_bytes());
                    data.extend_from_slice(&lo.to_le_bytes());
                } else {
                    data.extend_from_slice(&(len as u16).to_le_bytes());
                }
                for u in units {
                    data.extend_from_slice(&u.to_le_bytes());
                }
                data.extend_from_slice(&0u16.to_le_bytes());
            }
            PoolEncoding::Utf8 => {
                let utf16_len = s.encode_utf16().count();
                let bytes = s.as_bytes();
                write_utf8_len(&mut data, utf16_len);
                write_utf8_len(&mut data, bytes.len());
                data.extend_from_slice(bytes);
                data.push(0);
            }
        }
    }

    while data.len() % 4 != 0 {
        data.push(0);
    }

    let header_size: u16 = 28;
    let strings_start = u32::from(header_size) + (count as u32) * 4;
    let total = strings_start + data.len() as u32;
    let mut buf = Vec::with_capacity(total as usize);
    push_chunk_header(&mut buf, RES_STRING_POOL_TYPE, header_size, total);
    buf.extend_from_slice(&(count as u32).to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes()); // style_count
    buf.extend_from_slice(&flags.to_le_bytes());
    buf.extend_from_slice(&strings_start.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes()); // styles_start
    for off in offsets {
        buf.extend_from_slice(&off.to_le_bytes());
    }
    buf.extend_from_slice(&data);
    buf
}

#[derive(Clone, Copy, Default)]
struct ConfigSpec {
    language: [u8; 2],
    country: [u8; 2],
    density: u16,
    sdk_version: u16,
}

impl ConfigSpec {
    fn encode(self) -> [u8; 48] {
        let mut cfg = [0u8; 48];
        cfg[0..4].copy_from_slice(&48u32.to_le_bytes());
        cfg[8..10].copy_from_slice(&self.language);
        cfg[10..12].copy_from_slice(&self.country);
        cfg[14..16].copy_from_slice(&self.density.to_le_bytes());
        cfg[24..26].copy_from_slice(&self.sdk_version.to_le_bytes());
        cfg
    }
}

#[derive(Clone)]
enum EntrySpec {
    Simple { key: u32, data_type: u8, data: u32 },
    Compact { key: u16, data_type: u8, data: u32 },
    Complex { key: u32, parent: u32 },
}

impl EntrySpec {
    fn encode(&self) -> Vec<u8> {
        let mut buf = Vec::new();
        match *self {
            Self::Simple {
                key,
                data_type,
                data,
            } => {
                buf.extend_from_slice(&8u16.to_le_bytes()); // size
                buf.extend_from_slice(&0u16.to_le_bytes()); // flags
                buf.extend_from_slice(&key.to_le_bytes()); // key
                buf.extend_from_slice(&8u16.to_le_bytes()); // Res_value.size
                buf.push(0); // res0
                buf.push(data_type);
                buf.extend_from_slice(&data.to_le_bytes());
            }
            Self::Compact {
                key,
                data_type,
                data,
            } => {
                let flags: u16 = ENTRY_FLAG_COMPACT | (u16::from(data_type) << 8);
                buf.extend_from_slice(&key.to_le_bytes());
                buf.extend_from_slice(&flags.to_le_bytes());
                buf.extend_from_slice(&data.to_le_bytes());
            }
            Self::Complex { key, parent } => {
                buf.extend_from_slice(&16u16.to_le_bytes()); // ResTable_map_entry size
                buf.extend_from_slice(&ENTRY_FLAG_COMPLEX.to_le_bytes());
                buf.extend_from_slice(&key.to_le_bytes());
                buf.extend_from_slice(&parent.to_le_bytes());
                buf.extend_from_slice(&0u32.to_le_bytes()); // count = 0
            }
        }
        buf
    }
}

fn encode_type_chunk_std(
    type_id: u8,
    config: ConfigSpec,
    entries: &[Option<EntrySpec>],
) -> Vec<u8> {
    let cfg = config.encode();
    let header_size: u16 = 20 + cfg.len() as u16;
    let mut offsets: Vec<u32> = Vec::with_capacity(entries.len());
    let mut data = Vec::new();
    for slot in entries {
        if let Some(entry) = slot {
            offsets.push(data.len() as u32);
            data.extend_from_slice(&entry.encode());
        } else {
            offsets.push(NO_ENTRY_32);
        }
    }
    let entries_start = u32::from(header_size) + (entries.len() as u32) * 4;
    let total = entries_start + data.len() as u32;
    let mut buf = Vec::with_capacity(total as usize);
    push_chunk_header(&mut buf, RES_TABLE_TYPE_TYPE, header_size, total);
    buf.push(type_id);
    buf.push(0); // flags
    buf.extend_from_slice(&0u16.to_le_bytes()); // reserved
    buf.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    buf.extend_from_slice(&entries_start.to_le_bytes());
    buf.extend_from_slice(&cfg);
    for off in offsets {
        buf.extend_from_slice(&off.to_le_bytes());
    }
    buf.extend_from_slice(&data);
    buf
}

fn encode_type_chunk_offset16(
    type_id: u8,
    config: ConfigSpec,
    entries: &[Option<EntrySpec>],
) -> Vec<u8> {
    let cfg = config.encode();
    let header_size: u16 = 20 + cfg.len() as u16;
    let mut offsets: Vec<u16> = Vec::with_capacity(entries.len());
    let mut data = Vec::new();
    for slot in entries {
        if let Some(entry) = slot {
            while data.len() % 4 != 0 {
                data.push(0);
            }
            offsets.push((data.len() / 4) as u16);
            data.extend_from_slice(&entry.encode());
        } else {
            offsets.push(NO_ENTRY_16);
        }
    }
    let mut table_bytes = Vec::with_capacity(entries.len() * 2 + 2);
    for off in offsets {
        table_bytes.extend_from_slice(&off.to_le_bytes());
    }
    while table_bytes.len() % 4 != 0 {
        table_bytes.push(0);
    }
    let entries_start = u32::from(header_size) + table_bytes.len() as u32;
    let total = entries_start + data.len() as u32;
    let mut buf = Vec::with_capacity(total as usize);
    push_chunk_header(&mut buf, RES_TABLE_TYPE_TYPE, header_size, total);
    buf.push(type_id);
    buf.push(TYPE_FLAG_OFFSET16);
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    buf.extend_from_slice(&entries_start.to_le_bytes());
    buf.extend_from_slice(&cfg);
    buf.extend_from_slice(&table_bytes);
    buf.extend_from_slice(&data);
    buf
}

fn encode_type_chunk_sparse(
    type_id: u8,
    config: ConfigSpec,
    entries: &[(u16, EntrySpec)],
) -> Vec<u8> {
    let cfg = config.encode();
    let header_size: u16 = 20 + cfg.len() as u16;
    let mut pairs: Vec<(u16, u16)> = Vec::with_capacity(entries.len());
    let mut data = Vec::new();
    for (idx, entry) in entries {
        while data.len() % 4 != 0 {
            data.push(0);
        }
        pairs.push((*idx, (data.len() / 4) as u16));
        data.extend_from_slice(&entry.encode());
    }
    let entries_start = u32::from(header_size) + (entries.len() as u32) * 4;
    let total = entries_start + data.len() as u32;
    let mut buf = Vec::with_capacity(total as usize);
    push_chunk_header(&mut buf, RES_TABLE_TYPE_TYPE, header_size, total);
    buf.push(type_id);
    buf.push(TYPE_FLAG_SPARSE);
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    buf.extend_from_slice(&entries_start.to_le_bytes());
    buf.extend_from_slice(&cfg);
    for (idx, off_div4) in pairs {
        buf.extend_from_slice(&idx.to_le_bytes());
        buf.extend_from_slice(&off_div4.to_le_bytes());
    }
    buf.extend_from_slice(&data);
    buf
}

fn encode_type_spec_chunk(type_id: u8, count: u32) -> Vec<u8> {
    let total = 16 + count * 4;
    let mut buf = Vec::with_capacity(total as usize);
    push_chunk_header(&mut buf, RES_TABLE_TYPE_SPEC_TYPE, 16, total);
    buf.push(type_id);
    buf.push(0);
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&count.to_le_bytes());
    for _ in 0..count {
        buf.extend_from_slice(&0u32.to_le_bytes());
    }
    buf
}

fn encode_package_chunk(
    pkg_id: u32,
    pkg_name: &str,
    header_size: u16,
    type_id_offset: u32,
    type_pool: &[u8],
    key_pool: &[u8],
    children: &[Vec<u8>],
) -> Vec<u8> {
    assert!(header_size >= 284);
    let type_strings_off = u32::from(header_size);
    let key_strings_off = type_strings_off + type_pool.len() as u32;
    let body_len = type_pool.len() + key_pool.len() + children.iter().map(Vec::len).sum::<usize>();
    let total = u32::from(header_size) + body_len as u32;

    let mut buf = Vec::with_capacity(total as usize);
    push_chunk_header(&mut buf, RES_TABLE_PACKAGE_TYPE, header_size, total);
    buf.extend_from_slice(&pkg_id.to_le_bytes());

    let mut name_units = [0u16; 128];
    for (dst, src) in name_units.iter_mut().zip(pkg_name.encode_utf16()) {
        *dst = src;
    }
    for u in name_units {
        buf.extend_from_slice(&u.to_le_bytes());
    }

    buf.extend_from_slice(&type_strings_off.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes()); // lastPublicType
    buf.extend_from_slice(&key_strings_off.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes()); // lastPublicKey
    if header_size >= 288 {
        buf.extend_from_slice(&type_id_offset.to_le_bytes());
    }
    buf.resize(usize::from(header_size), 0);
    buf.extend_from_slice(type_pool);
    buf.extend_from_slice(key_pool);
    for child in children {
        buf.extend_from_slice(child);
    }
    buf
}

fn encode_table(global_pool: &[u8], packages: &[Vec<u8>]) -> Vec<u8> {
    let body_len = global_pool.len() + packages.iter().map(Vec::len).sum::<usize>();
    let total = 12 + body_len as u32;
    let mut buf = Vec::with_capacity(total as usize);
    push_chunk_header(&mut buf, RES_TABLE_TYPE, 12, total);
    buf.extend_from_slice(&(packages.len() as u32).to_le_bytes());
    buf.extend_from_slice(global_pool);
    for pkg in packages {
        buf.extend_from_slice(pkg);
    }
    buf
}

// ---------------------------------------------------------------------------
// Synthetic ARSC functional tests
// ---------------------------------------------------------------------------

#[test]
fn standard_arsc_values_config_priority_and_search() {
    for encoding in [PoolEncoding::Utf8, PoolEncoding::Utf16] {
        let global_pool = encode_string_pool(
            &[
                "Demo App",                            // 0
                "Aplikacja Demo",                      // 1 (pl)
                "Application Démo",                    // 2 (fr)
                "English Fallback",                    // 3 (en)
                "Polski Tekst",                        // 4 (pl)
                "res/xml/network_security_config.xml", // 5
            ],
            encoding,
        );
        let type_pool = encode_string_pool(
            &["string", "xml", "bool", "integer", "color", "style"],
            encoding,
        );
        let key_pool = encode_string_pool(
            &[
                "app_name",                // 0
                "only_localized",          // 1
                "network_security_config", // 2
                "feature_enabled",         // 3
                "feature_disabled",        // 4
                "retry_count",             // 5
                "flags_mask",              // 6
                "ratio",                   // 7
                "alias_ref",               // 8
                "brand_argb8",             // 9
                "brand_rgb8",              // 10
                "brand_argb4",             // 11
                "brand_rgb4",              // 12
                "AppTheme",                // 13
            ],
            encoding,
        );

        let pl_cfg = ConfigSpec {
            language: *b"pl",
            ..ConfigSpec::default()
        };
        let fr_cfg = ConfigSpec {
            language: *b"fr",
            ..ConfigSpec::default()
        };
        let en_cfg = ConfigSpec {
            language: *b"en",
            ..ConfigSpec::default()
        };
        let default_cfg = ConfigSpec::default();

        // Intentionally put localized `pl` and `fr` BEFORE default and `en` to verify
        // config-priority selection is order-independent!
        let strings_pl = encode_type_chunk_std(
            1,
            pl_cfg,
            &[
                Some(EntrySpec::Simple {
                    key: 0,
                    data_type: TYPE_STRING,
                    data: 1,
                }),
                Some(EntrySpec::Simple {
                    key: 1,
                    data_type: TYPE_STRING,
                    data: 4,
                }),
            ],
        );
        let strings_fr = encode_type_chunk_std(
            1,
            fr_cfg,
            &[Some(EntrySpec::Simple {
                key: 0,
                data_type: TYPE_STRING,
                data: 2,
            })],
        );
        let strings_en = encode_type_chunk_std(
            1,
            en_cfg,
            &[
                None,
                Some(EntrySpec::Simple {
                    key: 1,
                    data_type: TYPE_STRING,
                    data: 3,
                }),
            ],
        );
        let strings_default = encode_type_chunk_std(
            1,
            default_cfg,
            &[Some(EntrySpec::Simple {
                key: 0,
                data_type: TYPE_STRING,
                data: 0,
            })],
        );

        let xml_type = encode_type_chunk_std(
            2,
            default_cfg,
            &[
                None,
                Some(EntrySpec::Simple {
                    key: 2,
                    data_type: TYPE_STRING,
                    data: 5,
                }),
            ],
        );

        let bool_type = encode_type_chunk_std(
            3,
            default_cfg,
            &[
                Some(EntrySpec::Simple {
                    key: 3,
                    data_type: TYPE_INT_BOOLEAN,
                    data: 0xFFFF_FFFF,
                }),
                Some(EntrySpec::Simple {
                    key: 4,
                    data_type: TYPE_INT_BOOLEAN,
                    data: 0,
                }),
            ],
        );

        let int_type = encode_type_chunk_std(
            4,
            default_cfg,
            &[
                Some(EntrySpec::Simple {
                    key: 5,
                    data_type: TYPE_INT_DEC,
                    data: (-7i32) as u32,
                }),
                Some(EntrySpec::Simple {
                    key: 6,
                    data_type: TYPE_INT_HEX,
                    data: 0x1a2b,
                }),
                Some(EntrySpec::Simple {
                    key: 7,
                    data_type: TYPE_FLOAT,
                    data: 1.5f32.to_bits(),
                }),
                Some(EntrySpec::Simple {
                    key: 8,
                    data_type: TYPE_REFERENCE,
                    data: 0x7f01_0000,
                }),
            ],
        );

        let color_type = encode_type_chunk_std(
            5,
            default_cfg,
            &[
                Some(EntrySpec::Simple {
                    key: 9,
                    data_type: TYPE_INT_COLOR_ARGB8,
                    data: 0xFF11_2233,
                }),
                Some(EntrySpec::Simple {
                    key: 10,
                    data_type: TYPE_INT_COLOR_RGB8,
                    data: 0xFF44_5566,
                }),
                Some(EntrySpec::Simple {
                    key: 11,
                    data_type: TYPE_INT_COLOR_ARGB4,
                    data: 0x80AB_CDEF,
                }),
                Some(EntrySpec::Simple {
                    key: 12,
                    data_type: TYPE_INT_COLOR_RGB4,
                    data: 0xFF0A_0B0C,
                }),
            ],
        );

        let style_type = encode_type_chunk_std(
            6,
            default_cfg,
            &[Some(EntrySpec::Complex {
                key: 13,
                parent: 0x0103_0005,
            })],
        );

        // Unknown chunk (0x0204 overlayable) and RES_TABLE_TYPE_SPEC_TYPE must be skipped cleanly.
        let mut unknown_chunk = Vec::new();
        push_chunk_header(&mut unknown_chunk, 0x0204, 8, 12);
        unknown_chunk.extend_from_slice(&[1, 2, 3, 4]);

        let pkg = encode_package_chunk(
            0x7f,
            "com.example.demo",
            288,
            0,
            &type_pool,
            &key_pool,
            &[
                encode_type_spec_chunk(1, 2),
                strings_pl,
                strings_fr,
                strings_en,
                strings_default,
                xml_type,
                bool_type,
                int_type,
                color_type,
                style_type,
                unknown_chunk,
            ],
        );
        let arsc = encode_table(&global_pool, &[pkg]);

        let table = parse_arsc(&arsc).expect("synthetic ARSC should parse");
        assert!(!table.is_empty());
        assert_eq!(table.len(), 14);
        assert_eq!(table.packages().len(), 1);
        assert_eq!(table.packages()[0].as_ref(), "com.example.demo");

        // Default config wins over pl/fr.
        let app_name = table.get(0x7f01_0000).expect("app_name present");
        assert_eq!(app_name.package.as_ref(), "com.example.demo");
        assert_eq!(app_name.type_name.as_ref(), "string");
        assert_eq!(app_name.name.as_ref(), "app_name");
        assert_eq!(app_name.qualified_name(), "@string/app_name");
        assert_eq!(app_name.value.as_deref(), Some("Demo App"));

        // `en` wins over `pl` when no default config exists.
        let only_loc = table.get(0x7f01_0001).expect("only_localized present");
        assert_eq!(only_loc.value.as_deref(), Some("English Fallback"));

        // XML path entry with NO_ENTRY gap at index 0.
        assert!(table.get(0x7f02_0000).is_none());
        let nsc = table
            .get(0x7f02_0001)
            .expect("network_security_config present");
        assert_eq!(nsc.qualified_name(), "@xml/network_security_config");
        assert_eq!(
            nsc.value.as_deref(),
            Some("res/xml/network_security_config.xml")
        );

        // Booleans.
        assert_eq!(
            table.get(0x7f03_0000).and_then(|e| e.value.as_deref()),
            Some("true")
        );
        assert_eq!(
            table.get(0x7f03_0001).and_then(|e| e.value.as_deref()),
            Some("false")
        );

        // Int dec, hex, float, reference.
        assert_eq!(
            table.get(0x7f04_0000).and_then(|e| e.value.as_deref()),
            Some("-7")
        );
        assert_eq!(
            table.get(0x7f04_0001).and_then(|e| e.value.as_deref()),
            Some("0x1a2b")
        );
        assert_eq!(
            table.get(0x7f04_0002).and_then(|e| e.value.as_deref()),
            Some("1.5")
        );
        assert_eq!(
            table.get(0x7f04_0003).and_then(|e| e.value.as_deref()),
            Some("@0x7f010000")
        );

        // Colors.
        assert_eq!(
            table.get(0x7f05_0000).and_then(|e| e.value.as_deref()),
            Some("#ff112233")
        );
        assert_eq!(
            table.get(0x7f05_0001).and_then(|e| e.value.as_deref()),
            Some("#445566")
        );
        assert_eq!(
            table.get(0x7f05_0002).and_then(|e| e.value.as_deref()),
            Some("#80abcdef")
        );
        assert_eq!(
            table.get(0x7f05_0003).and_then(|e| e.value.as_deref()),
            Some("#0a0b0c")
        );

        // Complex/bag style entry resolves ID -> name with `value: None`.
        let style = table.get(0x7f06_0000).expect("AppTheme style present");
        assert_eq!(style.qualified_name(), "@style/AppTheme");
        assert_eq!(style.value, None);

        // JSON serialization round-trip.
        let json = nsc.to_json();
        let reparsed = JsonValue::parse(&json.to_json()).expect("valid JSON output");
        assert_eq!(reparsed, json);
        assert_eq!(
            json.get("id").and_then(JsonValue::as_string).as_deref(),
            Some("0x7f020001")
        );
        assert_eq!(
            json.get("id_dec").and_then(JsonValue::as_i64),
            Some(i64::from(0x7f02_0001u32))
        );
        assert_eq!(
            json.get("qualified")
                .and_then(JsonValue::as_string)
                .as_deref(),
            Some("@xml/network_security_config")
        );

        // Search tests: by type filter, qualified name, value, case-insensitivity, pagination.
        let (xml_hits, xml_total) = table.search(Some("xml"), "security", 10, 0);
        assert_eq!(xml_total, 1);
        assert_eq!(xml_hits[0].id, 0x7f02_0001);

        let (q_hits, q_total) = table.search(None, "@STYLE/apptheme", 10, 0);
        assert_eq!(q_total, 1);
        assert_eq!(q_hits[0].id, 0x7f06_0000);

        let (val_hits, val_total) = table.search(None, "demo app", 10, 0);
        assert_eq!(val_total, 1);
        assert_eq!(val_hits[0].id, 0x7f01_0000);

        let (color_page, color_total) = table.search(Some("color"), "brand", 2, 1);
        assert_eq!(color_total, 4);
        assert_eq!(color_page.len(), 2);
        assert_eq!(color_page[0].name.as_ref(), "brand_rgb8");
        assert_eq!(color_page[1].name.as_ref(), "brand_argb4");
    }
}

#[test]
fn sparse_offset16_and_android13_compact_entries_decode_cleanly() {
    let global_pool = encode_string_pool(
        &["Compact Hello", "Sparse Path", "res/xml/pinning.xml"],
        PoolEncoding::Utf8,
    );
    let type_pool = encode_string_pool(&["string", "xml", "color"], PoolEncoding::Utf8);
    let key_pool = encode_string_pool(
        &[
            "compact_str",  // 0
            "compact_int",  // 1
            "compact_bool", // 2
            "sparse_xml",   // 3
            "sparse_ref",   // 4
            "offset16_clr", // 5
            "offset16_str", // 6
        ],
        PoolEncoding::Utf8,
    );

    let default_cfg = ConfigSpec::default();

    // 1. Standard offset table with Android 13+ FLAG_COMPACT entries.
    let compact_std = encode_type_chunk_std(
        1,
        default_cfg,
        &[
            Some(EntrySpec::Compact {
                key: 0,
                data_type: TYPE_STRING,
                data: 0,
            }),
            Some(EntrySpec::Compact {
                key: 1,
                data_type: TYPE_INT_DEC,
                data: 42,
            }),
            Some(EntrySpec::Compact {
                key: 2,
                data_type: TYPE_INT_BOOLEAN,
                data: 1,
            }),
        ],
    );

    // 2. FLAG_SPARSE table with non-contiguous entry IDs mixing compact + standard entries.
    let sparse_xml = encode_type_chunk_sparse(
        2,
        default_cfg,
        &[
            (
                0x0007,
                EntrySpec::Compact {
                    key: 3,
                    data_type: TYPE_STRING,
                    data: 2,
                },
            ),
            (
                0x0123,
                EntrySpec::Simple {
                    key: 4,
                    data_type: TYPE_REFERENCE,
                    data: 0x7f01_0000,
                },
            ),
        ],
    );

    // 3. FLAG_OFFSET16 table with NO_ENTRY_16 gaps + compact + standard entries.
    let offset16_color = encode_type_chunk_offset16(
        3,
        default_cfg,
        &[
            None,
            Some(EntrySpec::Compact {
                key: 5,
                data_type: TYPE_INT_COLOR_ARGB8,
                data: 0xCC12_3456,
            }),
            None,
            Some(EntrySpec::Simple {
                key: 6,
                data_type: TYPE_STRING,
                data: 1,
            }),
        ],
    );

    // Also verify pre-Android-5 284-byte package header works cleanly.
    let pkg = encode_package_chunk(
        0x7f,
        "com.android13.compact",
        284,
        0,
        &type_pool,
        &key_pool,
        &[compact_std, sparse_xml, offset16_color],
    );
    let arsc = encode_table(&global_pool, &[pkg]);

    let table = parse_arsc(&arsc).expect("sparse + offset16 + compact ARSC should parse");
    assert_eq!(table.len(), 7);

    let c_str = table.get(0x7f01_0000).expect("compact_str");
    assert_eq!(c_str.qualified_name(), "@string/compact_str");
    assert_eq!(c_str.value.as_deref(), Some("Compact Hello"));

    let c_int = table.get(0x7f01_0001).expect("compact_int");
    assert_eq!(c_int.value.as_deref(), Some("42"));

    let c_bool = table.get(0x7f01_0002).expect("compact_bool");
    assert_eq!(c_bool.value.as_deref(), Some("true"));

    assert!(table.get(0x7f02_0000).is_none());
    let s_xml = table.get(0x7f02_0007).expect("sparse_xml at 0x0007");
    assert_eq!(s_xml.qualified_name(), "@xml/sparse_xml");
    assert_eq!(s_xml.value.as_deref(), Some("res/xml/pinning.xml"));

    let s_ref = table.get(0x7f02_0123).expect("sparse_ref at 0x0123");
    assert_eq!(s_ref.qualified_name(), "@xml/sparse_ref");
    assert_eq!(s_ref.value.as_deref(), Some("@0x7f010000"));

    assert!(table.get(0x7f03_0000).is_none());
    let o_clr = table.get(0x7f03_0001).expect("offset16_clr at 0x0001");
    assert_eq!(o_clr.qualified_name(), "@color/offset16_clr");
    assert_eq!(o_clr.value.as_deref(), Some("#cc123456"));

    assert!(table.get(0x7f03_0002).is_none());
    let o_str = table.get(0x7f03_0003).expect("offset16_str at 0x0003");
    assert_eq!(o_str.qualified_name(), "@color/offset16_str");
    assert_eq!(o_str.value.as_deref(), Some("Sparse Path"));
}

#[test]
fn hostile_and_malformed_inputs_return_err_without_panic_or_oom() {
    // 1. Empty and truncated headers.
    assert!(matches!(parse_arsc(&[]), Err(ArscError::Truncated { .. })));
    assert!(matches!(
        parse_arsc(&[0x02, 0x00, 0x0c, 0x00]),
        Err(ArscError::Truncated { .. })
    ));

    // 2. Non-ARSC magic (plain text, ZIP, AXML).
    assert!(matches!(
        parse_arsc(b"<?xml version=\"1.0\"?>"),
        Err(ArscError::InvalidMagic { .. })
    ));
    assert!(matches!(
        parse_arsc(b"PK\x03\x04\x14\x00\x00\x00\x08\x00\x00\x00"),
        Err(ArscError::InvalidMagic { .. })
    ));
    let mut axml_hdr = Vec::new();
    push_chunk_header(&mut axml_hdr, 0x0003, 8, 8);
    assert!(matches!(
        parse_arsc(&axml_hdr),
        Err(ArscError::InvalidMagic { found: 0x0003 })
    ));

    // 3. Zero chunk size on root and on inner chunk (must NOT infinite loop).
    let mut zero_root = Vec::new();
    push_chunk_header(&mut zero_root, RES_TABLE_TYPE, 12, 0);
    zero_root.extend_from_slice(&0u32.to_le_bytes());
    assert!(matches!(
        parse_arsc(&zero_root),
        Err(ArscError::InvalidChunkHeader { .. })
    ));

    let mut zero_inner = Vec::new();
    push_chunk_header(&mut zero_inner, RES_TABLE_TYPE, 12, 20);
    zero_inner.extend_from_slice(&0u32.to_le_bytes());
    push_chunk_header(&mut zero_inner, RES_STRING_POOL_TYPE, 8, 0);
    assert!(matches!(
        parse_arsc(&zero_inner),
        Err(ArscError::InvalidChunkHeader { .. })
    ));

    // 4. Huge package_count -> LimitExceeded.
    let mut huge_pkgs = Vec::new();
    push_chunk_header(&mut huge_pkgs, RES_TABLE_TYPE, 12, 12);
    huge_pkgs.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    assert!(matches!(
        parse_arsc(&huge_pkgs),
        Err(ArscError::LimitExceeded {
            kind: "packages",
            ..
        })
    ));

    // 5. Huge string_count -> LimitExceeded.
    let mut huge_strings = Vec::new();
    push_chunk_header(&mut huge_strings, RES_TABLE_TYPE, 12, 40);
    huge_strings.extend_from_slice(&0u32.to_le_bytes());
    push_chunk_header(&mut huge_strings, RES_STRING_POOL_TYPE, 28, 28);
    huge_strings.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes()); // string_count
    huge_strings.extend_from_slice(&0u32.to_le_bytes());
    huge_strings.extend_from_slice(&0u32.to_le_bytes());
    huge_strings.extend_from_slice(&28u32.to_le_bytes());
    huge_strings.extend_from_slice(&0u32.to_le_bytes());
    assert!(matches!(
        parse_arsc(&huge_strings),
        Err(ArscError::LimitExceeded {
            kind: "string pool",
            ..
        })
    ));

    // 6. Huge entry_count in ResTable_type -> LimitExceeded (never OOM!).
    let mut huge_type = Vec::new();
    let cfg = ConfigSpec::default().encode();
    let type_hdr = 20 + cfg.len() as u16;
    push_chunk_header(
        &mut huge_type,
        RES_TABLE_TYPE_TYPE,
        type_hdr,
        u32::from(type_hdr),
    );
    huge_type.push(1); // type_id
    huge_type.push(0); // flags
    huge_type.extend_from_slice(&0u16.to_le_bytes());
    huge_type.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes()); // entry_count
    huge_type.extend_from_slice(&u32::from(type_hdr).to_le_bytes());
    huge_type.extend_from_slice(&cfg);

    let empty_pool = encode_string_pool(&[], PoolEncoding::Utf8);
    let type_pool = encode_string_pool(&["string"], PoolEncoding::Utf8);
    let key_pool = encode_string_pool(&["k"], PoolEncoding::Utf8);
    let pkg = encode_package_chunk(
        0x7f,
        "com.hostile.entries",
        288,
        0,
        &type_pool,
        &key_pool,
        &[huge_type],
    );
    let huge_entry_arsc = encode_table(&empty_pool, &[pkg]);
    assert!(matches!(
        parse_arsc(&huge_entry_arsc),
        Err(ArscError::LimitExceeded {
            kind: "type entries",
            ..
        })
    ));

    // 7a. String-pool offset-aliasing bomb (distinct overlapping offsets -> exceeds MAX_DECODED_POOL_BYTES).
    // Fill every 4-byte aligned slot with `[0xC2, 0x80, 0xC2, 0x80]`: valid UTF-8 (U+0080) AND
    // valid 2-byte UTF-8 length headers (`utf16_len = 0x4280 = 17024`, `byte_len = 17024`).
    // ~7,900 distinct offsets decode >128 MiB from a ~80 KiB input -> must hit LimitExceeded!
    {
        const STR_LEN: usize = 0x4280; // 17,024 bytes
        let str_count: usize = (MAX_DECODED_POOL_BYTES / STR_LEN) + 64;
        let payload_len = str_count * 4 + STR_LEN + 16;
        let mut data = vec![b'A'; payload_len];
        for i in 0..str_count {
            let base = i * 4;
            data[base] = 0xC2;
            data[base + 1] = 0x80;
            data[base + 2] = 0xC2;
            data[base + 3] = 0x80;
        }
        let header_size: u16 = 28;
        let strings_start = u32::from(header_size) + (str_count as u32) * 4;
        let pool_total = strings_start + data.len() as u32;
        let mut pool = Vec::with_capacity(pool_total as usize);
        push_chunk_header(&mut pool, RES_STRING_POOL_TYPE, header_size, pool_total);
        pool.extend_from_slice(&(str_count as u32).to_le_bytes());
        pool.extend_from_slice(&0u32.to_le_bytes());
        pool.extend_from_slice(&0x0100u32.to_le_bytes()); // UTF-8
        pool.extend_from_slice(&strings_start.to_le_bytes());
        pool.extend_from_slice(&0u32.to_le_bytes());
        for i in 0..str_count {
            pool.extend_from_slice(&((i * 4) as u32).to_le_bytes());
        }
        pool.extend_from_slice(&data);

        let bomb_arsc = encode_table(&pool, &[]);
        assert!(
            bomb_arsc.len() < 128 * 1024,
            "bomb input should be tiny, got {} bytes",
            bomb_arsc.len()
        );
        assert!(matches!(
            parse_arsc(&bomb_arsc),
            Err(ArscError::LimitExceeded {
                kind: "decoded string pool bytes",
                ..
            })
        ));
    }

    // 7b. Same-offset aliasing (10,000 entries all pointing to offset 0 of a 30 KiB string)
    // must deduplicate via `Arc<str>` in milliseconds without OOM.
    {
        let str_count: usize = 10_000;
        let big = "Z".repeat(30_000);
        let mut data = Vec::new();
        write_utf8_len(&mut data, big.len());
        write_utf8_len(&mut data, big.len());
        data.extend_from_slice(big.as_bytes());
        data.push(0);
        while data.len() % 4 != 0 {
            data.push(0);
        }
        let header_size: u16 = 28;
        let strings_start = u32::from(header_size) + (str_count as u32) * 4;
        let pool_total = strings_start + data.len() as u32;
        let mut pool = Vec::with_capacity(pool_total as usize);
        push_chunk_header(&mut pool, RES_STRING_POOL_TYPE, header_size, pool_total);
        pool.extend_from_slice(&(str_count as u32).to_le_bytes());
        pool.extend_from_slice(&0u32.to_le_bytes());
        pool.extend_from_slice(&0x0100u32.to_le_bytes());
        pool.extend_from_slice(&strings_start.to_le_bytes());
        pool.extend_from_slice(&0u32.to_le_bytes());
        for _ in 0..str_count {
            pool.extend_from_slice(&0u32.to_le_bytes());
        }
        pool.extend_from_slice(&data);

        let dedup_arsc = encode_table(&pool, &[]);
        let t0 = Instant::now();
        let table = parse_arsc(&dedup_arsc).expect("same-offset aliased pool should dedup cleanly");
        assert!(table.is_empty());
        assert!(
            t0.elapsed().as_secs() < 2,
            "deduped pool took unexpectedly long: {:?}",
            t0.elapsed()
        );
    }
}

#[test]
fn parse_resources_from_bare_dex_artifact_returns_none() {
    let dex_path = dexrs_testkit::fixtures_dir().join("java-interfaces.dex");
    let raw = std::fs::read(&dex_path).expect("fixture readable");
    let artifact = Artifact::from_bytes(&dex_path, Bytes::from_vec(raw)).expect("valid DEX");
    assert!(parse_resources_from_artifact(&artifact).is_none());
}

// ---------------------------------------------------------------------------
// Real-APK integration test (`DEXRS_APKS` / `DEXRS_MOBYWATEL_APK`)
// ---------------------------------------------------------------------------

fn env_apk_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Ok(raw) = std::env::var("DEXRS_APKS") {
        for part in raw.split(':') {
            let trimmed = part.trim();
            if !trimmed.is_empty() {
                paths.push(PathBuf::from(trimmed));
            }
        }
    }
    if paths.is_empty() {
        if let Ok(single) = std::env::var("DEXRS_MOBYWATEL_APK") {
            let trimmed = single.trim();
            if !trimmed.is_empty() {
                paths.push(PathBuf::from(trimmed));
            }
        }
    }
    paths
}

#[test]
#[ignore = "real-application resource test (set DEXRS_APKS)"]
fn apk_real_arsc_tables_parse_cleanly() {
    let apks = env_apk_paths();
    if apks.is_empty() {
        eprintln!("skipping apk_real_arsc_tables_parse_cleanly: set DEXRS_APKS");
        return;
    }

    let mut tested = 0usize;
    let mut verified_mobywatel_nsc = false;

    for apk in &apks {
        if !apk.is_file() {
            eprintln!("skipping missing APK path: {}", apk.display());
            continue;
        }
        let artifact = Artifact::open(apk).expect("open APK artifact");
        let manifest = parse_manifest_from_artifact(&artifact)
            .expect("APK should contain AndroidManifest.xml")
            .unwrap_or_else(|e| panic!("failed to parse manifest of {}: {e}", apk.display()));

        let t0 = Instant::now();
        let table = parse_resources_from_artifact(&artifact)
            .expect("APK should contain resources.arsc")
            .unwrap_or_else(|e| panic!("failed to parse resources.arsc of {}: {e}", apk.display()));
        let elapsed = t0.elapsed();

        assert!(
            !table.is_empty(),
            "{}: expected non-empty resource table",
            apk.display()
        );
        assert!(
            !table.packages().is_empty(),
            "{}: expected at least one resource package",
            apk.display()
        );

        let (str_sample, str_total) = table.search(Some("string"), "", 3, 0);
        let (xml_sample, xml_total) = table.search(Some("xml"), "", 3, 0);
        let (id_sample, id_total) = table.search(Some("id"), "", 3, 0);

        assert!(
            str_total > 0,
            "{}: expected @string/... entries",
            apk.display()
        );
        assert!(id_total > 0, "{}: expected @id/... entries", apk.display());

        // Verify binary-search lookup & JSON round-trip on sample entries.
        for sample in str_sample
            .iter()
            .chain(xml_sample.iter())
            .chain(id_sample.iter())
        {
            let looked_up = table
                .get(sample.id)
                .unwrap_or_else(|| panic!("table.get(0x{:08x}) failed", sample.id));
            assert_eq!(looked_up, *sample);
            let json = sample.to_json();
            let reparsed = JsonValue::parse(&json.to_json()).expect("valid JSON output");
            assert_eq!(reparsed, json);
        }

        // Cross-check manifest network_security_config against resources.arsc!
        let mut nsc_desc = String::from("none");
        if let Some(nsc_id) = manifest.network_security_config {
            let entry = table.get(nsc_id).unwrap_or_else(|| {
                panic!(
                    "{}: manifest network_security_config 0x{nsc_id:08x} not found in resources.arsc",
                    apk.display()
                )
            });
            assert_eq!(
                entry.type_name.as_ref(),
                "xml",
                "{}: expected network_security_config 0x{nsc_id:08x} to be type xml, got {}",
                apk.display(),
                entry.qualified_name()
            );
            let path = entry.value.as_deref().unwrap_or_else(|| {
                panic!(
                    "{}: expected network_security_config {} to have a file path value",
                    apk.display(),
                    entry.qualified_name()
                )
            });
            assert!(
                std::path::Path::new(path)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("xml")),
                "{}: expected .xml path for {}, got {path:?}",
                apk.display(),
                entry.qualified_name()
            );
            nsc_desc = format!("0x{nsc_id:08x} -> {} = {path}", entry.qualified_name());
            if manifest.package.contains("mobywatel") {
                verified_mobywatel_nsc = true;
            }
        }

        println!(
            "APK={} package={} packages={:?} entries={} strings={} xml={} id={} nsc=({}) elapsed={:.2}ms",
            apk.file_name().unwrap().to_string_lossy(),
            manifest.package,
            table.packages(),
            table.len(),
            str_total,
            xml_total,
            id_total,
            nsc_desc,
            elapsed.as_secs_f64() * 1000.0,
        );
        tested += 1;
    }

    assert!(
        tested > 0,
        "expected at least one readable APK in DEXRS_APKS"
    );
    if apks
        .iter()
        .any(|p| p.to_string_lossy().contains("mobywatel") && p.is_file())
    {
        assert!(
            verified_mobywatel_nsc,
            "expected mobywatel APK to resolve manifest network_security_config to @xml/..."
        );
    }
}
