//! Members of framework classes whose objects are `android_sandbox` models, for what those
//! dispatch tables do not reach through a receiver: `File` and the hidden `DexPathList`
//! factories packers call by reflection.

use super::ClassDef;
use super::builtins::make_native;
use super::support::{Handled, IAE, ISE, NPE, arg, int, void, with};
use crate::android_sandbox::AndroidObj;
use crate::eval::Evaluator;
use crate::refusal::{EvalResult, Reason, refuse};
use crate::value::{ArrData, EvalValue};

const DEX_ELEMENT: &str = "Ldalvik/system/DexPathList$Element;";
const IO_EXCEPTION: &str = "Ljava/io/IOException;";

/// `File.createTempFile(prefix, suffix, directory)`: Android's `File.TempDirectory`, which
/// takes a random non-negative `long` between prefix and suffix.
fn create_temp_file(
    ev: &mut Evaluator<'_, '_>,
    _: &str,
    _: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let prefix = ev.read_str_req(&arg(args, 0), "File.createTempFile(null)")?;
    if prefix.encode_utf16().count() < 3 {
        return ev.throw_java(IAE, Some("Prefix string too short"));
    }
    let suffix = ev
        .read_str_opt(&arg(args, 1))?
        .unwrap_or_else(|| ".tmp".to_owned());
    let dir = match ev.android_obj(&arg(args, 2)) {
        Some(AndroidObj::File(dir)) => dir.clone(),
        _ => format!("/data/user/0/{}/cache", ev.effective_package_name()),
    };
    loop {
        ev.charge(1)?;
        let n = ev.sandbox_random_long();
        let n = if n == i64::MIN { 0 } else { n.abs() };
        let path = ev.resolve_vfs_path(&format!("{dir}/{prefix}{n}{suffix}"));
        let Some(sb) = &mut ev.sandbox else {
            return refuse(Reason::Unmodelled, "File.createTempFile without a sandbox");
        };
        if !sb.vfs.is_directory(&dir) {
            return ev.throw_java(IO_EXCEPTION, Some("No such file or directory"));
        }
        if sb.vfs.exists(&path) {
            continue;
        }
        sb.vfs.write_bytes(&path, &[], false)?;
        return ev
            .alloc_android_obj("Ljava/io/File;", AndroidObj::File(path))
            .map(Some);
    }
}

class! {
    /// `java.io.File`; its instance members are in `android_sandbox::io`.
    FILE = "Ljava/io/File;" extends "Ljava/lang/Object;"
        implements ["Ljava/io/Serializable;", "Ljava/lang/Comparable;"];
    new "(Ljava/lang/String;)V" => |ev, _, d, a| ev.handle_file_init(d, a).map(|_| ());
    new "(Ljava/io/File;Ljava/lang/String;)V" => |ev, _, d, a| ev.handle_file_init(d, a).map(|_| ());
    new "(Ljava/lang/String;Ljava/lang/String;)V" => |ev, _, d, a| ev.handle_file_init(d, a).map(|_| ());
    static "createTempFile" "(Ljava/lang/String;Ljava/lang/String;)Ljava/io/File;" => create_temp_file;
    static "createTempFile" "(Ljava/lang/String;Ljava/lang/String;Ljava/io/File;)Ljava/io/File;"
        => create_temp_file;
}

/// `makePathElements` / `makeDexElements(files, optimizedDirectory, suppressedExceptions, ...)`:
/// one `Element` per existing file; a missing one goes to `suppressedExceptions`.
fn make_elements(
    ev: &mut Evaluator<'_, '_>,
    _: &str,
    _: &str,
    _: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let mut elements = Vec::new();
    for file in ev.coll_items(&arg(args, 0))? {
        let path = match ev.android_obj(&file) {
            Some(AndroidObj::File(path)) => path.clone(),
            _ if file.is_null() => return ev.throw_java(NPE, None),
            _ => return refuse(Reason::Unmodelled, "DexPathList element of an unknown File"),
        };
        let (_, found) = ev.capture_vfs_dex_path(&path)?;
        let exists = ev.file_exists(&path);
        if exists {
            for path in found {
                elements.push(EvalValue::Ref(ev.new_dex_element(path)?));
            }
        } else if !arg(args, 2).is_null() {
            let message = ev.alloc_str(&format!(
                "No original dex files found for dex location {path}"
            ))?;
            let error = ev.java_new(IO_EXCEPTION, "(Ljava/lang/String;)V", &[message])?;
            ev.java_call(&arg(args, 2), "add", "(Ljava/lang/Object;)Z", &[error])?;
        }
    }
    ev.heap
        .array(&format!("[{DEX_ELEMENT}"), ArrData::L(elements))
        .map(Some)
}

class! {
    /// The hidden `dalvik.system.DexPathList`; its fields are in `android_sandbox::art`.
    DEX_PATH_LIST = "Ldalvik/system/DexPathList;" extends "Ljava/lang/Object;" implements [];
    static "makePathElements"
        "(Ljava/util/List;Ljava/io/File;Ljava/util/List;)[Ldalvik/system/DexPathList$Element;"
        => make_elements;
    static "makeDexElements"
        "(Ljava/util/List;Ljava/io/File;Ljava/util/List;Ljava/lang/ClassLoader;)[Ldalvik/system/DexPathList$Element;"
        => make_elements;
}

class! {
    /// `android.content.BroadcastReceiver`, for what apps derive from it.
    BROADCAST_RECEIVER = "Landroid/content/BroadcastReceiver;" extends "Ljava/lang/Object;"
        implements [];
    new "()V" => |ev, _, _, _| ev.charge(1);
}

/// A `ContentProvider` and its context.
#[derive(Debug)]
pub struct Provider {
    context: EvalValue,
    /// Whether `attachInfo` ran, which it does once.
    attached: bool,
}

native_object!(Provider, _s => "Landroid/content/ContentProvider;");

class! {
    /// `android.content.ContentProvider`, for what apps derive from it.
    CONTENT_PROVIDER = "Landroid/content/ContentProvider;" extends "Ljava/lang/Object;"
        implements ["Landroid/content/ComponentCallbacks2;", "Landroid/content/ComponentCallbacks;"];
    new "()V" => |ev, recv, _, _| {
        ev.charge(1)?;
        ev.init_native_obj(recv, make_native(Provider {
            context: EvalValue::Null,
            attached: false,
        }))
    };
    fn "getContext" | "requireContext" "()Landroid/content/Context;" => |ev, _, h, name, _, _| {
        ev.charge(1)?;
        let context = with::<Provider, _>(h, |p| p.context.clone())?;
        if name == "requireContext" && context.is_null() {
            return ev.throw_java(ISE, Some("Cannot find context from the provider."));
        }
        Ok(Some(context))
    };
    fn "attachInfo" "(Landroid/content/Context;Landroid/content/pm/ProviderInfo;)V" => |ev, id, h, _, _, args| {
        ev.charge(1)?;
        let again = with::<Provider, _>(h, |p| {
            if !p.attached {
                p.context = arg(args, 1);
            }
            std::mem::replace(&mut p.attached, true)
        })?;
        if again {
            return void();
        }
        ev.tail_call(&EvalValue::Ref(id), "onCreate", "()Z", &[])
    };
}

impl Evaluator<'_, '_> {
    /// Gives a provider the evaluation itself constructed the app as its context, so that its
    /// `onCreate` may run without `attachInfo` before it.
    pub(crate) fn give_provider_context(&mut self, provider: &EvalValue) -> EvalResult<()> {
        let app = self.ensure_runtime_graph()?.initial_application;
        match self.native_of::<Provider>(provider) {
            Some(h) => with::<Provider, _>(&h, |p| p.context = EvalValue::Ref(app)),
            None => Ok(()),
        }
    }
}

/// One member of a resource, by its id: `getResourceName` and its parts.
pub(crate) fn resource_name(ev: &mut Evaluator<'_, '_>, part: &str, args: &[EvalValue]) -> Handled {
    ev.charge(1)?;
    let id = int(args, 1)? as u32;
    let Some(r) = ev.resource(id) else {
        return ev.throw_java(
            NOT_FOUND,
            Some(&format!("Unable to find resource ID #0x{id:x}")),
        );
    };
    let text = match part {
        "getResourcePackageName" => r.package,
        "getResourceTypeName" => r.type_name,
        "getResourceEntryName" => r.name,
        _ => format!("{}:{}/{}", r.package, r.type_name, r.name),
    };
    ev.alloc_str(&text).map(Some)
}

/// `Resources.getBoolean(I)` / `getInteger(I)`, following references.
pub(crate) fn resource_scalar(
    ev: &mut Evaluator<'_, '_>,
    name: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let id = int(args, 1)? as u32;
    let mut cur = id;
    for _ in 0..20 {
        let Some(value) = ev.resource(cur).and_then(|r| r.value) else {
            return ev.throw_java(NOT_FOUND, Some(&format!("Resource ID #0x{id:x}")));
        };
        if let Some(next) = value
            .strip_prefix("@0x")
            .and_then(|h| u32::from_str_radix(h, 16).ok())
        {
            cur = next;
            continue;
        }
        let number = match value.as_str() {
            "true" => Some(1),
            "false" => Some(0),
            v => match v.strip_prefix("0x") {
                Some(hex) => u32::from_str_radix(hex, 16).ok().map(|n| n as i32),
                None => v.parse().ok(),
            },
        };
        return match number {
            Some(n) if name == "getBoolean" => Ok(Some(EvalValue::boolean(n != 0))),
            Some(n) => Ok(Some(EvalValue::I32(n))),
            None => ev.throw_java(
                NOT_FOUND,
                Some(&format!("Resource ID #0x{id:x} type is not valid")),
            ),
        };
    }
    refuse(Reason::Unmodelled, "a cycle of resource references")
}

/// `Resources.getDimension(I)`, `getDimensionPixelSize(I)`, `getDimensionPixelOffset(I)`.
pub(crate) fn resource_dimension(
    ev: &mut Evaluator<'_, '_>,
    name: &str,
    args: &[EvalValue],
) -> Handled {
    ev.charge(1)?;
    let mut cur = int(args, 1)? as u32;
    let dpi = f32::from(ev.policy.sandbox.device.screen().2);
    // `android.R.dimen.app_icon_size`: the framework's own table is not part of an APK.
    if cur == 0x0105_0000 {
        let px = 48.0 * dpi / 160.0;
        return Ok(Some(if name == "getDimension" {
            EvalValue::float(px)
        } else {
            EvalValue::I32(px as i32)
        }));
    }
    for _ in 0..20 {
        let Some(value) = ev.resource(cur).and_then(|r| r.value) else {
            return ev.throw_java(NOT_FOUND, Some(&format!("Resource ID #0x{cur:x}")));
        };
        let next = value
            .strip_prefix("@0x")
            .and_then(|h| u32::from_str_radix(h, 16).ok());
        if let Some(next) = next {
            cur = next;
            continue;
        }
        let split = value
            .find(|c: char| c.is_ascii_alphabetic())
            .unwrap_or(value.len());
        let (number, unit) = value.split_at(split);
        let scale = match unit {
            "dp" | "dip" | "sp" => dpi / 160.0,
            "px" => 1.0,
            "pt" => dpi / 72.0,
            "in" => dpi,
            "mm" => dpi / 25.4,
            _ => return refuse(Reason::Unmodelled, "dimension resource"),
        };
        let Ok(number) = number.parse::<f32>() else {
            return refuse(Reason::Unmodelled, "dimension resource");
        };
        let px = number * scale;
        return Ok(Some(match name {
            "getDimension" => EvalValue::float(px),
            "getDimensionPixelOffset" => EvalValue::I32(px as i32),
            _ => EvalValue::I32(match px.round() as i32 {
                0 if px != 0.0 => px.signum() as i32,
                n => n,
            }),
        }));
    }
    refuse(Reason::Unmodelled, "a cycle of resource references")
}

const NOT_FOUND: &str = "Landroid/content/res/Resources$NotFoundException;";

pub static ALL_CLASSES: &[&ClassDef] = &[
    &FILE,
    &DEX_PATH_LIST,
    &BROADCAST_RECEIVER,
    &CONTENT_PROVIDER,
];
