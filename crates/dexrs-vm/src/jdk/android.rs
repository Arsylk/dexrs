//! `android.*` statics emulated as exact ports of AOSP code, only for the inputs that fix
//! the result (`docs/DEOBF.md` §3.2 "`android.*`"; the plugin's `AndroidApiHandler` less its
//! `RANGES` table, which is §11.1's). Each row's citation names the AOSP files and tags the
//! port was read from (`frameworks/base`); a member without one is not implemented.

use super::{Host, JdkMember, arg, char_seq, float, int, long, ok_bool, ok_int, ok_long, string};
use crate::refusal::{EvalResult, Reason, refuse};
use crate::value::EvalValue;

type R = EvalResult<Option<EvalValue>>;

/// `View.MeasureSpec.MODE_MASK`.
const MODE_MASK: i32 = 0x3 << 30;
/// `View.MeasureSpec.EXACTLY`.
const EXACTLY: i32 = 1 << 30;
/// `View.MeasureSpec.AT_MOST`.
const AT_MOST: i32 = 2 << 30;
/// `View.MEASURED_SIZE_MASK`.
const MEASURED_SIZE_MASK: i32 = 0x00ff_ffff;
/// `View.MEASURED_STATE_MASK`.
const MEASURED_STATE_MASK: i32 = 0xff00_0000_u32 as i32;
/// `View.MEASURED_STATE_TOO_SMALL`.
const MEASURED_STATE_TOO_SMALL: i32 = 0x0100_0000;
/// `KeyEvent.META_MODIFIER_MASK`: SHIFT, ALT, CTRL and META with their LEFT and RIGHT
/// forms, SYM and FUNCTION.
const META_MODIFIER_MASK: i32 = 0x770FF;
/// `ExpandableListView.PACKED_POSITION_VALUE_NULL`.
const PACKED_NULL: i64 = 0x0000_0000_FFFF_FFFF;
/// `ExpandableListView.PACKED_POSITION_MASK_TYPE`.
const PACKED_TYPE: i64 = 0x8000_0000_0000_0000_u64 as i64;
/// `ExpandableListView.PACKED_POSITION_MASK_GROUP`.
const PACKED_GROUP: i64 = 0x7FFF_FFFF_0000_0000;
/// `Gravity.RELATIVE_LAYOUT_DIRECTION`.
const RELATIVE_LAYOUT_DIRECTION: i32 = 0x0080_0000;
/// `InputType.TYPE_TEXT_FLAG_CAP_CHARACTERS` (`TextUtils.CAP_MODE_CHARACTERS`).
const CAP_MODE_CHARACTERS: i32 = 0x1000;
/// `TextUtils.CAP_MODE_WORDS | TextUtils.CAP_MODE_SENTENCES`.
const CAP_MODE_WORDS_OR_SENTENCES: i32 = 0x2000 | 0x4000;

/// `View.resolveSizeAndState`.
fn resolve_size_and_state(size: i32, spec: i32, child: i32) -> i32 {
    let (mode, spec_size) = (spec & MODE_MASK, spec & !MODE_MASK);
    let result = match mode {
        AT_MOST if spec_size < size => spec_size | MEASURED_STATE_TOO_SMALL,
        EXACTLY => spec_size,
        _ => size,
    };
    result | (child & MEASURED_STATE_MASK)
}

/// The `android.*` members whose home is Rust.
pub(crate) fn android_member(host: &mut dyn Host, m: &JdkMember, args: &[EvalValue]) -> R {
    match (m.class, m.name, m.descriptor) {
        ("Landroid/graphics/Color;", "argb", "(IIII)I") => {
            let (a, r, g, b) = (int(args, 0)?, int(args, 1)?, int(args, 2)?, int(args, 3)?);
            ok_int((a << 24) | (r << 16) | (g << 8) | b)
        }
        ("Landroid/graphics/Color;", "rgb", "(III)I") => {
            let (r, g, b) = (int(args, 0)?, int(args, 1)?, int(args, 2)?);
            ok_int(MEASURED_STATE_MASK | (r << 16) | (g << 8) | b)
        }
        ("Landroid/graphics/Color;", "alpha", _) => ok_int(((int(args, 0)? as u32) >> 24) as i32),
        ("Landroid/graphics/Color;", "red", _) => ok_int((int(args, 0)? >> 16) & 0xFF),
        ("Landroid/graphics/Color;", "green", _) => ok_int((int(args, 0)? >> 8) & 0xFF),
        ("Landroid/graphics/Color;", "blue", _) => ok_int(int(args, 0)? & 0xFF),
        ("Landroid/text/TextUtils;", "isEmpty", _) => {
            let v = arg(args, 0)?.clone();
            match char_seq(host, &v)? {
                None => ok_bool(true),
                Some(s) => ok_bool(s.is_empty()),
            }
        }
        ("Landroid/text/TextUtils;", "getTrimmedLength", _) => {
            let v = arg(args, 0)?.clone();
            let s =
                char_seq(host, &v)?.ok_or(crate::refusal::Refusal::new(Reason::Throws, "null"))?;
            let start = s.iter().position(|&c| c > 0x20).unwrap_or(s.len());
            let end = s.iter().rposition(|&c| c > 0x20).map_or(start, |p| p + 1);
            ok_int((end - start) as i32)
        }
        ("Landroid/text/TextUtils;", "indexOf" | "lastIndexOf", d) => text_index(host, m, d, args),
        ("Landroid/text/TextUtils;", "getCapsMode", _) => {
            let (off, req) = (int(args, 1)?, int(args, 2)?);
            if off < 0 {
                return ok_int(0);
            }
            if req & CAP_MODE_WORDS_OR_SENTENCES == 0 {
                return ok_int(req & CAP_MODE_CHARACTERS);
            }
            refuse(Reason::HelperAbsent, "getCapsMode scan")
        }
        ("Landroid/view/View;", "combineMeasuredStates", _) => {
            ok_int(int(args, 0)? | int(args, 1)?)
        }
        ("Landroid/view/View;", "resolveSize", _) => {
            let (size, spec) = (int(args, 0)?, int(args, 1)?);
            let v = resolve_size_and_state(size, spec, 0) & MEASURED_SIZE_MASK;
            // Below API 11 (android-2.3_r1) it was `min(size, specSize)`, `specSize` or
            // `size`, unmasked; fold only where both forms agree.
            let legacy = match spec & MODE_MASK {
                AT_MOST => size.min(spec & !MODE_MASK),
                EXACTLY => spec & !MODE_MASK,
                _ => size,
            };
            if host.opts().min_sdk < 11 && legacy != v {
                return refuse(Reason::Platform, "resolveSize below API 11");
            }
            ok_int(v)
        }
        ("Landroid/view/View;", "resolveSizeAndState", _) => ok_int(resolve_size_and_state(
            int(args, 0)?,
            int(args, 1)?,
            int(args, 2)?,
        )),
        ("Landroid/view/View;", "getDefaultSize", _) => {
            let (size, spec) = (int(args, 0)?, int(args, 1)?);
            ok_int(match spec & MODE_MASK {
                AT_MOST | EXACTLY => spec & !MODE_MASK,
                _ => size,
            })
        }
        ("Landroid/view/View$MeasureSpec;", "makeMeasureSpec", _) => {
            let (size, mode) = (int(args, 0)?, int(args, 1)?);
            // Apps targeting API 17 or lower, and every release below API 17, compute
            // `size + mode`; fold only where both forms agree.
            let masked = (size & !MODE_MASK) | (mode & MODE_MASK);
            if masked != size.wrapping_add(mode) {
                return refuse(Reason::Platform, "makeMeasureSpec");
            }
            ok_int(masked)
        }
        ("Landroid/view/View$MeasureSpec;", "getMode", _) => ok_int(int(args, 0)? & MODE_MASK),
        ("Landroid/view/View$MeasureSpec;", "getSize", _) => ok_int(int(args, 0)? & !MODE_MASK),
        ("Landroid/view/KeyEvent;", "getModifierMetaStateMask", _) => ok_int(META_MODIFIER_MASK),
        ("Landroid/widget/ExpandableListView;", name, _) => {
            match name {
                "getPackedPositionForChild" => {
                    let (group, child) = (int(args, 0)?, int(args, 1)?);
                    // `childPosition & PACKED_POSITION_INT_MASK_CHILD` masks with the int
                    // literal 0xFFFFFFFF widened to -1L: the child is sign-extended.
                    ok_long(
                        PACKED_TYPE | ((i64::from(group) & 0x7FFF_FFFF) << 32) | i64::from(child),
                    )
                }
                "getPackedPositionForGroup" => {
                    ok_long((i64::from(int(args, 0)?) & 0x7FFF_FFFF) << 32)
                }
                "getPackedPositionType" => {
                    let p = long(args, 0)?;
                    ok_int(if p == PACKED_NULL {
                        2
                    } else {
                        i32::from(p & PACKED_TYPE == PACKED_TYPE)
                    })
                }
                "getPackedPositionGroup" => {
                    let p = long(args, 0)?;
                    ok_int(if p == PACKED_NULL {
                        -1
                    } else {
                        ((p & PACKED_GROUP) >> 32) as i32
                    })
                }
                "getPackedPositionChild" => {
                    let p = long(args, 0)?;
                    ok_int(if p == PACKED_NULL || p & PACKED_TYPE != PACKED_TYPE {
                        -1
                    } else {
                        p as i32
                    })
                }
                _ => refuse(Reason::Unmodelled, "ExpandableListView member"),
            }
        }
        ("Landroid/view/Gravity;", "getAbsoluteGravity", _) => {
            let g = int(args, 0)?;
            int(args, 1)?;
            if g & RELATIVE_LAYOUT_DIRECTION > 0 {
                return refuse(Reason::Unmodelled, "relative gravity");
            }
            ok_int(g)
        }
        ("Landroid/graphics/ImageFormat;", "getBitsPerPixel", _) => {
            // AOSP frameworks/base graphics/java/android/graphics/ImageFormat.java
            // `getBitsPerPixel`. Formats in the table on every release this models (API 21+)
            // answer; formats added later (YUV_422/444_888, FLEX_*, DEPTH16, RAW12, Y8, Y16,
            // RAW_DEPTH*, YCBCR_P010) answer -1 on older releases, so they refuse; any other
            // value was never a format and answers -1 everywhere.
            ok_int(match int(args, 0)? {
                0x4 /* RGB_565 */ | 0x10 /* NV16 */ | 0x14 /* YUY2 */ | 0x20 /* RAW_SENSOR */ => 16,
                0x3231_5659 /* YV12 */ | 0x11 /* NV21 */ | 0x23 /* YUV_420_888 */ => 12,
                0x25 /* RAW10 */ => 10,
                0x26 | 0x27 | 0x28 | 0x29 | 0x2A | 0x36 | 0x4436_3159 | 0x2020_3859
                | 0x2036_3159 | 0x1002 | 0x1003 => {
                    return refuse(Reason::Unmodelled, "image format added after API 21");
                }
                _ => -1,
            })
        }
        ("Landroid/graphics/PointF;", "length", "(FF)F") => {
            // AOSP frameworks/base graphics/java/android/graphics/PointF.java @
            // android-1.6_r1 .. android-16.0.0_r1: `return (float) Math.hypot(x, y);`.
            // Fold only inputs where JLS `Math.hypot` / IEEE 754 `hypot` is exact across every
            // libm and ART release (infinities, NaNs, and axis-aligned values including `(0, 0)`);
            // non-axis finite pairs refuse under §3.6 P15.
            let (x, y) = (float(args, 0)?, float(args, 1)?);
            let v = if x.is_infinite() || y.is_infinite() {
                f32::INFINITY
            } else if x.is_nan() || y.is_nan() {
                f32::NAN
            } else if x == 0.0 {
                y.abs()
            } else if y == 0.0 {
                x.abs()
            } else {
                return refuse(Reason::Platform, "PointF.length non-axis");
            };
            ok_int(crate::eval::arith::canon_f32(v).to_bits() as i32)
        }
        ("Landroid/media/AudioTrack;", "getMinVolume", _) => ok_int(0f32.to_bits() as i32),
        ("Landroid/media/AudioTrack;", "getMaxVolume", _) => ok_int(1f32.to_bits() as i32),
        ("Landroid/text/TextUtils;", "getOffsetBefore" | "getOffsetAfter", _) => {
            offset_before_after(host, m.name == "getOffsetAfter", args)
        }
        ("Landroid/graphics/drawable/Drawable;", "resolveOpacity", _) => {
            ok_int(resolve_opacity(int(args, 0)?, int(args, 1)?))
        }
        ("Landroid/util/TypedValue;", "complexToFloat", _) => {
            ok_int(complex_to_float(int(args, 0)?).to_bits() as i32)
        }
        ("Landroid/util/TypedValue;", "complexToFraction", _) => {
            let data = int(args, 0)?;
            let (base, pbase) = (float(args, 1)?, float(args, 2)?);
            let v = match data & COMPLEX_UNIT_MASK {
                COMPLEX_UNIT_FRACTION => complex_to_float(data) * base,
                COMPLEX_UNIT_FRACTION_PARENT => complex_to_float(data) * pbase,
                _ => 0.0,
            };
            ok_int(crate::eval::arith::canon_f32(v).to_bits() as i32)
        }
        ("Landroid/telephony/cdma/CdmaCellLocation;", "convertQuartSecToDecDegrees", _) => {
            let q = int(args, 0)?;
            if !(-2_592_000..=2_592_000).contains(&q) {
                return refuse(Reason::Throws, "IllegalArgumentException: coordinate");
            }
            Ok(Some(EvalValue::double(f64::from(q) / f64::from(3600 * 4))))
        }
        ("Landroid/view/KeyEvent;", "getDeadChar", _) => {
            let (accent, c) = (int(args, 0)?, int(args, 1)?);
            if accent == 0 {
                // From android-4.4.4_r1 (API 19): the `c == accent || c == ' '` exit returns
                // the accent, 0, and sAccentToCombining has no 0, so 0 for every `c`. Below,
                // the result is `DEAD.get((accent << 16) | c)`, with `c` a full int: every key
                // of DEAD (1.6_r1, 2.3_r1, 4.0.1_r1) is `<accent> << 16 | <char>` with a
                // non-zero accent, so `c` hits none of them exactly when its high half is 0
                // (`getDeadChar(0, 0xB4 << 16 | 'A')` is U+00C1 there).
                if host.opts().min_sdk < 19 && c >> 16 != 0 {
                    return refuse(
                        Reason::Platform,
                        "KeyEvent.getDeadChar(0, c) with a high half below API 19",
                    );
                }
                return ok_int(0);
            }
            if c == accent || c == i32::from(b' ') {
                // From android-4.4.4_r1 (API 19); below, the DEAD table decides.
                if host.opts().min_sdk < 19 {
                    return refuse(Reason::Platform, "KeyEvent.getDeadChar below API 19");
                }
                return ok_int(accent);
            }
            refuse(Reason::Unmodelled, "dead-key combination")
        }
        ("Landroid/view/KeyEvent;", "normalizeMetaState", _) => {
            if int(args, 0)? != 0 {
                return refuse(Reason::Unmodelled, "meta state");
            }
            ok_int(0)
        }
        ("Landroid/view/KeyEvent;", "keyCodeFromString", _) => {
            // Only the empty name: no symbolic name, label or native label is empty and
            // `Integer.parseInt("")` throws, so every tag returns KEYCODE_UNKNOWN.
            if !string(host, args, 0)?.is_empty() {
                return refuse(Reason::Unmodelled, "key code name");
            }
            ok_int(0)
        }
        ("Landroid/view/MotionEvent;", "axisFromString", _) => {
            // Only the empty name, as keyCodeFromString: -1 at every tag.
            if !string(host, args, 0)?.is_empty() {
                return refuse(Reason::Unmodelled, "axis name");
            }
            ok_int(-1)
        }
        ("Landroid/text/AndroidCharacter;", "getMirror", _) => {
            let c = int(args, 0)? as u16;
            let mirrored = match c {
                0x28 => 0x29,
                0x29 => 0x28,
                0x3C => 0x3E,
                0x3E => 0x3C,
                0x5B => 0x5D,
                0x5D => 0x5B,
                0x7B => 0x7D,
                0x7D => 0x7B,
                c if c < 0x80 => c,
                _ => return refuse(Reason::Unmodelled, "getMirror outside ASCII"),
            };
            ok_int(i32::from(mirrored))
        }
        _ => refuse(Reason::Unmodelled, "android member"),
    }
}

/// `PixelFormat.UNKNOWN`.
const PF_UNKNOWN: i32 = 0;
/// `PixelFormat.TRANSLUCENT`.
const PF_TRANSLUCENT: i32 = -3;
/// `PixelFormat.TRANSPARENT`.
const PF_TRANSPARENT: i32 = -2;
/// `PixelFormat.OPAQUE`.
const PF_OPAQUE: i32 = -1;
/// `TypedValue.COMPLEX_UNIT_MASK` (`COMPLEX_UNIT_SHIFT` is 0).
const COMPLEX_UNIT_MASK: i32 = 0xf;
/// `TypedValue.COMPLEX_UNIT_FRACTION`.
const COMPLEX_UNIT_FRACTION: i32 = 0;
/// `TypedValue.COMPLEX_UNIT_FRACTION_PARENT`.
const COMPLEX_UNIT_FRACTION_PARENT: i32 = 1;

/// `Drawable.resolveOpacity`.
fn resolve_opacity(op1: i32, op2: i32) -> i32 {
    if op1 == op2 {
        op1
    } else if op1 == PF_UNKNOWN || op2 == PF_UNKNOWN {
        PF_UNKNOWN
    } else if op1 == PF_TRANSLUCENT || op2 == PF_TRANSLUCENT {
        PF_TRANSLUCENT
    } else if op1 == PF_TRANSPARENT || op2 == PF_TRANSPARENT {
        PF_TRANSPARENT
    } else {
        PF_OPAQUE
    }
}

/// `TypedValue.complexToFloat`: the mantissa bits (`complex & 0xffffff00`) as a `float`, times
/// `RADIX_MULTS[(complex >> 4) & 3]`. The `int` rounds to `float` and is multiplied by a power
/// of two (2^-8, 2^-15, 2^-23 or 2^-31, each exact), so the product is exact.
#[allow(
    clippy::cast_precision_loss,
    reason = "Java's int-to-float conversion, round to nearest, is the operation ported"
)]
fn complex_to_float(complex: i32) -> f32 {
    const MULTS: [f32; 4] = [
        1.0 / 256.0,
        1.0 / 32_768.0,
        1.0 / 8_388_608.0,
        1.0 / 2_147_483_648.0,
    ];
    let mantissa = complex & (0x00ff_ffff << 8);
    let radix = ((complex >> 4) & 0x3) as usize;
    (mantissa as f32) * MULTS.get(radix).copied().unwrap_or(1.0)
}

/// The code unit at `i` of `s`; out of range throws (`StringIndexOutOfBoundsException`).
fn char_at(s: &[u16], i: i64) -> EvalResult<u16> {
    usize::try_from(i)
        .ok()
        .and_then(|i| s.get(i).copied())
        .ok_or(crate::refusal::Refusal::new(
            Reason::Throws,
            "charAt out of range",
        ))
}

/// `TextUtils.getOffsetBefore` and `getOffsetAfter` on a `String`, which is no `Spanned`,
/// so that the replacement-span adjustment never applies.
fn offset_before_after(host: &mut dyn Host, after: bool, args: &[EvalValue]) -> R {
    let s = string(host, args, 0)?;
    let off = i64::from(int(args, 1)?);
    let len = s.len() as i64;
    let hi = |c: u16| (0xD800..=0xDBFF).contains(&c);
    let lo = |c: u16| (0xDC00..=0xDFFF).contains(&c);
    let r = if after {
        if off == len || off == len - 1 {
            len
        } else if hi(char_at(&s, off)?) {
            if lo(char_at(&s, off + 1)?) {
                off + 2
            } else {
                off + 1
            }
        } else {
            off + 1
        }
    } else if off == 0 || off == 1 {
        0
    } else if lo(char_at(&s, off - 1)?) {
        if hi(char_at(&s, off - 2)?) {
            off - 2
        } else {
            off - 1
        }
    } else {
        off - 1
    };
    ok_int(
        i32::try_from(r)
            .map_err(|_| crate::refusal::Refusal::new(Reason::Throws, "offset out of range"))?,
    )
}

/// `String.getChars(begin, end, ..)`'s check, which `TextUtils.getChars` hands a `String`
/// to: it throws unless `0 <= begin <= end <= length`.
fn get_chars(len: usize, begin: i32, end: i32) -> EvalResult<(usize, usize)> {
    match (usize::try_from(begin), usize::try_from(end)) {
        (Ok(b), Ok(e)) if b <= e && e <= len => Ok((b, e)),
        _ => refuse(Reason::Throws, "getChars out of range"),
    }
}

/// `TextUtils.indexOf(s, ch, start, end)` on a `String`: the segments of 500 code units it
/// copies with `getChars` (which throws past the string's end) and searches in order.
fn index_of_bounded(s: &[u16], ch: u16, mut start: i32, end: i32) -> EvalResult<i32> {
    while start < end {
        let mut segend = start.wrapping_add(500);
        if segend > end {
            segend = end;
        }
        let (b, e) = get_chars(s.len(), start, segend)?;
        if let Some(i) = s
            .get(b..e)
            .and_then(|seg| seg.iter().position(|&c| c == ch))
        {
            return Ok((b + i) as i32);
        }
        start = segend;
    }
    Ok(-1)
}

/// `TextUtils.lastIndexOf(s, ch, start, last)` on a `String`: the segments of 500 code units
/// from the end, as `index_of_bounded`.
fn last_index_of_bounded(s: &[u16], ch: u16, start: i32, last: i32) -> EvalResult<i32> {
    if last < 0 {
        return Ok(-1);
    }
    let len = s.len() as i32;
    let last = if last >= len { len - 1 } else { last };
    let mut end = last + 1;
    while start < end {
        let mut segstart = end.wrapping_sub(500);
        if segstart < start {
            segstart = start;
        }
        let (b, e) = get_chars(s.len(), segstart, end)?;
        if let Some(i) = s
            .get(b..e)
            .and_then(|seg| seg.iter().rposition(|&c| c == ch))
        {
            return Ok((b + i) as i32);
        }
        end = segstart;
    }
    Ok(-1)
}

/// `TextUtils.indexOf(s, needle, start, end)` on two `String`s: `String.indexOf` of the
/// needle's first unit, then `regionMatches`, whose `getChars` throws past the haystack's end.
/// Each comparison charges the needle's length, so that the work stays within the fuel.
fn index_of_needle_bounded(
    host: &mut dyn Host,
    s: &[u16],
    needle: &[u16],
    mut start: i32,
    end: i32,
) -> EvalResult<i32> {
    let nlen = needle.len() as i32;
    let Some(&c) = needle.first() else {
        return Ok(start);
    };
    loop {
        start = string_index_of(s, c, start);
        if start > end.wrapping_sub(nlen) {
            return Ok(-1);
        }
        if start < 0 {
            return Ok(-1);
        }
        let (b, e) = get_chars(s.len(), start, start.wrapping_add(nlen))?;
        host.charge(needle.len() as u64)?;
        if s.get(b..e) == Some(needle) {
            return Ok(start);
        }
        start += 1;
    }
}

/// `String.indexOf(ch, from)` for a BMP unit: a negative `from` counts from 0.
fn string_index_of(s: &[u16], ch: u16, from: i32) -> i32 {
    let from = usize::try_from(from.max(0)).unwrap_or(0);
    s.get(from..)
        .and_then(|t| t.iter().position(|&c| c == ch))
        .map_or(-1, |i| (from + i) as i32)
}

/// `TextUtils.indexOf` and `lastIndexOf` with a `String` haystack: the forms without an end
/// bound hand it to `String.indexOf`/`lastIndexOf`; the forms with one copy it in segments of
/// 500 code units through `getChars`, ported as they run (a segment past the string's end
/// throws, after the segments before it were searched).
fn text_index(host: &mut dyn Host, m: &JdkMember, d: &str, args: &[EvalValue]) -> R {
    let s = string(host, args, 0)?;
    let last = m.name == "lastIndexOf";
    match d {
        "(Ljava/lang/CharSequence;C)I" | "(Ljava/lang/CharSequence;CI)I" => {
            arg(args, 1)?;
            if args.len() == 3 {
                arg(args, 2)?;
            }
            // On an empty String, `String.indexOf(ch, from)` and `String.lastIndexOf(ch, from)`
            // return `-1` for every `char ch` and `int from` without throwing.
            if s.is_empty() {
                return ok_int(-1);
            }
            let ch = int(args, 1)?;
            let from = if args.len() == 3 {
                int(args, 2)?
            } else if last {
                s.len() as i32 - 1
            } else {
                0
            };
            let row = if last {
                super::lookup("Ljava/lang/String;", "lastIndexOf", "(II)I")
            } else {
                super::lookup("Ljava/lang/String;", "indexOf", "(II)I")
            };
            let row = row.ok_or(crate::refusal::Refusal::new(
                Reason::Unmodelled,
                "String row",
            ))?;
            let recv = arg(args, 0)?.clone();
            super::strings::string_member(
                host,
                row,
                &[recv, EvalValue::I32(ch), EvalValue::I32(from)],
            )
        }
        "(Ljava/lang/CharSequence;CII)I" => {
            arg(args, 1)?;
            let (a, b) = (int(args, 2)?, int(args, 3)?);
            if !last && a >= b {
                return ok_int(-1);
            }
            if last {
                let len = s.len() as i32;
                let clamped = if b >= len { len - 1 } else { b };
                if b < 0 || a > clamped {
                    return ok_int(-1);
                }
            }
            let ch = int(args, 1)? as u16;
            ok_int(if last {
                last_index_of_bounded(&s, ch, a, b)?
            } else {
                index_of_bounded(&s, ch, a, b)?
            })
        }
        "(Ljava/lang/CharSequence;Ljava/lang/CharSequence;II)I" if !last => {
            let needle = string(host, args, 1)?;
            let (start, end) = (int(args, 2)?, int(args, 3)?);
            ok_int(index_of_needle_bounded(host, &s, &needle, start, end)?)
        }
        "(Ljava/lang/CharSequence;Ljava/lang/CharSequence;)I"
        | "(Ljava/lang/CharSequence;Ljava/lang/CharSequence;I)I"
            if !last =>
        {
            let needle = string(host, args, 1)?;
            let start = if args.len() == 3 { int(args, 2)? } else { 0 };
            if needle.is_empty() {
                return ok_int(start);
            }
            ok_int(super::strings::index_of(&s, &needle, start))
        }
        _ => refuse(Reason::Unmodelled, "TextUtils form"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measure_specs_follow_view() {
        assert_eq!(
            resolve_size_and_state(100, AT_MOST | 0x32, 0),
            0x32 | MEASURED_STATE_TOO_SMALL
        );
        assert_eq!(resolve_size_and_state(10, AT_MOST | 0x32, 0), 10);
        assert_eq!(
            resolve_size_and_state(10, EXACTLY | 0x32, -1),
            0x32 | MEASURED_STATE_MASK
        );
        assert_eq!(resolve_size_and_state(10, 0, 0), 10);
    }
}
