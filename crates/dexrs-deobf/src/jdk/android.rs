//! `android.*` statics emulated as exact ports of AOSP code, only for the inputs that fix
//! the result (`docs/DEOBF.md` §3.2 "`android.*`"; the plugin's `AndroidApiHandler` less its
//! `RANGES` table, which is §11.1's). Each row's citation names the AOSP files and tags the
//! port was read from (`frameworks/base`); a member without one is not implemented.

use super::{Host, JdkMember, arg, char_seq, int, long, ok_bool, ok_int, ok_long, string};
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
            if int(args, 0)? != 0 {
                return refuse(Reason::Unmodelled, "image format");
            }
            ok_int(-1)
        }
        ("Landroid/media/AudioTrack;", "getMinVolume", _) => ok_int(0f32.to_bits() as i32),
        ("Landroid/media/AudioTrack;", "getMaxVolume", _) => ok_int(1f32.to_bits() as i32),
        _ => refuse(Reason::Unmodelled, "android member"),
    }
}

/// `TextUtils.indexOf` and `lastIndexOf` with a `String` haystack, which those methods hand
/// to `String.indexOf`/`lastIndexOf` (the forms with an end bound are not ported).
fn text_index(host: &mut dyn Host, m: &JdkMember, d: &str, args: &[EvalValue]) -> R {
    let s = string(host, args, 0)?;
    let last = m.name == "lastIndexOf";
    match d {
        "(Ljava/lang/CharSequence;C)I" | "(Ljava/lang/CharSequence;CI)I" => {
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
