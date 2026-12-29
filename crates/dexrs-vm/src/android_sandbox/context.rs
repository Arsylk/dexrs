//! `Context`, `PackageManager`, `Signature`, `SharedPreferences`, `Build`, `SystemProperties`,
//! and `DeviceRange` sandbox models.

use super::{
    AndroidObj, ArrData, BTreeMap, EvalResult, EvalValue, Evaluator, MissingEnvKind, Obj, ObjId,
    PrefValue, Reason, Refusal, bytes_to_lower_hex, decode_hex_bytes, make_app_info,
    parse_android_prop_bool, parse_android_prop_i32, parse_android_prop_i64, refuse,
    system_service_class, uri_percent_decode, uri_percent_encode,
};
use crate::device::{DeviceProfile, START_UPTIME_MS, START_WALL_MS};
use crate::registry::collections::Kind;
use crate::registry::maps::JMap;

impl Evaluator<'_, '_> {
    pub(super) fn handle_load_library(
        &mut self,
        class: &str,
        method_name: &str,
        desc: &str,
        is_path: bool,
        lib_arg: Option<EvalValue>,
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let Some(arg) = lib_arg else {
            return refuse(Reason::Unmodelled, "loadLibrary missing argument");
        };
        let lib_name = self.read_str_req(&arg, "loadLibrary(null)")?;
        if is_path {
            // If loading an unlinked/duped `/proc/.../fd/<N>` path, materialize its bytes into
            // the sandbox VFS under `lib_name` so native bridges (`runidbg`) can stage and load it.
            if let Some(fd_str) = lib_name
                .rsplit_once("/fd/")
                .map(|(_, tail)| tail)
                .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
            {
                if let Ok(fd_num) = fd_str.parse::<i32>() {
                    let fd_bytes = self.sandbox.as_ref().and_then(|sb| {
                        let (orig_path, snap) = sb.android.open_fds.get(&fd_num)?;
                        snap.clone().or_else(|| sb.vfs.read_rc(orig_path))
                    });
                    if let (Some(bytes), Some(sb)) = (fd_bytes, self.sandbox.as_mut()) {
                        let _ = sb.vfs.write_bytes(&lib_name, &bytes, false);
                    }
                }
            }
        }
        if self.jni_bridge_depth >= crate::policy::MAX_JNI_REENTRY_DEPTH {
            return refuse(Reason::Depth, "nested native library load depth exceeded");
        }
        let Some(bridge) = self.jni_bridge else {
            self.record_missing_env(
                MissingEnvKind::NativeMethod,
                class,
                method_name,
                desc,
                format!("native library `{lib_name}` load requires a JniBridgeHost"),
            );
            return refuse(Reason::Unmodelled, "native library load without JNI bridge");
        };
        self.jni_bridge_depth += 1;
        let saved_tramp = self.allow_trampoline;
        self.allow_trampoline = false;
        let res = bridge.load_library(&lib_name, is_path, self);
        self.allow_trampoline = saved_tramp;
        self.jni_bridge_depth -= 1;
        if let Some(sb) = &mut self.sandbox {
            sb.sched.native_may_have_work = true;
        }
        self.check_bridge_stall()?;
        // Faithful Android behavior: a native library that cannot be resolved or fails to
        // load raises a catchable java.lang.UnsatisfiedLinkError, so on-device packer
        // fallbacks (`try { System.loadLibrary(x) } catch (Throwable) { System.load(path) }`)
        // execute as they would on a device. Only the bridge's "not found / load failed"
        // refusals (Reason::Unmodelled) convert; resource/limit/nested-throw refusals
        // (Fuel/Depth/Throws) propagate unchanged. Diagnostics recorded by the bridge are
        // preserved in bridge_diagnostics / missing_env regardless.
        if let Err(refusal) = res {
            if refusal.reason == Reason::Unmodelled {
                let msg = format!(
                    "dlopen failed: library \"{lib_name}\" could not be loaded ({})",
                    refusal.detail
                );
                return self.throw_runtime(
                    "Ljava/lang/UnsatisfiedLinkError;",
                    Some(&msg),
                    "System.loadLibrary/load",
                );
            }
            return Err(refusal);
        }
        self.pending_exception = None;
        if let Some(sb) = &mut self.sandbox {
            sb.android.loaded_libs.insert(lib_name);
        }
        Ok(None)
    }

    pub(super) fn try_android_static_call(
        &mut self,
        class: &str,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        if let Some(handler) = crate::registry::registry().static_method(class, name, desc) {
            return Some(handler(self, class, name, desc, args));
        }
        match (class, name, desc) {
            ("Landroid/graphics/Color;", "parseColor", "(Ljava/lang/String;)I") => {
                let arg = args.first()?.clone();
                Some((|| {
                    self.charge(1)?;
                    let text = self.read_str_req(&arg, "Color.parseColor(null)")?;
                    let hex = text.trim().trim_start_matches('#');
                    let value = u32::from_str_radix(hex, 16).unwrap_or(0xff00_0000);
                    let argb = if hex.len() == 6 {
                        0xff00_0000 | value
                    } else {
                        value
                    };
                    Ok(Some(EvalValue::I32(argb as i32)))
                })())
            }
            (
                "Landroid/system/Os;",
                "dup",
                "(Ljava/io/FileDescriptor;)Ljava/io/FileDescriptor;",
            ) => {
                let fd_arg = args.first()?.clone();
                Some((|| {
                    self.charge(1)?;
                    if fd_arg.is_null() {
                        return self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            Some("fd == null"),
                            "Os.dup(null)",
                        );
                    }
                    let old_fd = match self.android_obj(&fd_arg) {
                        Some(AndroidObj::FileDescriptor { fd }) => *fd,
                        _ => return refuse(Reason::Unmodelled, "Os.dup non-FileDescriptor"),
                    };
                    let new_fd = if let Some(sb) = self.sandbox.as_mut() {
                        let n = 20_000i32.saturating_add(sb.android.next_dup_fd);
                        sb.android.next_dup_fd = sb.android.next_dup_fd.saturating_add(1);
                        if let Some((orig_path, snap)) = sb.android.open_fds.get(&old_fd).cloned() {
                            let bytes = snap.or_else(|| sb.vfs.read_rc(&orig_path));
                            sb.android.open_fds.insert(n, (orig_path, bytes));
                        }
                        n
                    } else {
                        old_fd.saturating_add(1000)
                    };
                    self.alloc_android_obj(
                        "Ljava/io/FileDescriptor;",
                        AndroidObj::FileDescriptor { fd: new_fd },
                    )
                    .map(Some)
                })())
            }
            ("Landroid/system/Os;", "close", "(Ljava/io/FileDescriptor;)V") => {
                let fd_arg = args.first()?.clone();
                Some((|| {
                    self.charge(1)?;
                    if let Some(AndroidObj::FileDescriptor { fd }) = self.android_obj(&fd_arg) {
                        let fd_num = *fd;
                        self.close_fd(fd_num);
                    }
                    Ok(None)
                })())
            }
            (
                "Landroid/provider/Settings$Secure;",
                "getString",
                "(Landroid/content/ContentResolver;Ljava/lang/String;)Ljava/lang/String;",
            ) => {
                let key_val = args.get(1)?.clone();
                let key = match self.read_str_opt(&key_val) {
                    Ok(Some(k)) => k,
                    Ok(None) => return None,
                    Err(e) => return Some(Err(e)),
                };
                if key == "android_id" {
                    let aid = self.policy.sandbox.device.android_id();
                    return Some(self.charge(1).and_then(|()| self.alloc_str(aid).map(Some)));
                }
                match key.as_str() {
                    "default_input_method" | "enabled_input_methods" => {
                        let ime = "com.google.android.inputmethod.latin/com.android.inputmethod.latin.LatinIME";
                        Some(self.charge(1).and_then(|()| self.alloc_str(ime).map(Some)))
                    }
                    // Not set on a phone whose user changed nothing.
                    "enabled_accessibility_services" | "always_on_vpn_app" => {
                        Some(self.charge(1).map(|()| Some(EvalValue::Null)))
                    }
                    _ => None,
                }
            }
            (
                "Ljava/util/concurrent/ConcurrentHashMap;",
                "newKeySet",
                "()Ljava/util/concurrent/ConcurrentHashMap$KeySetView;"
                | "(I)Ljava/util/concurrent/ConcurrentHashMap$KeySetView;",
            ) => Some((|| {
                self.charge(1)?;
                if let Some(cap) = args.first().and_then(EvalValue::as_i32) {
                    if cap < 0 {
                        return self.throw_runtime(
                            "Ljava/lang/IllegalArgumentException;",
                            None,
                            "ConcurrentHashMap.newKeySet negative capacity",
                        );
                    }
                }
                let map = self.new_map(JMap::hash(), Vec::new())?;
                self.new_coll(
                    "Ljava/util/concurrent/ConcurrentHashMap$KeySetView;",
                    Kind::Set { map, view: false },
                )
                .map(Some)
            })()),
            ("Landroid/app/Application;", "getProcessName", "()Ljava/lang/String;") => {
                let pkg = self.effective_package_name();
                Some(self.charge(1).and_then(|()| self.alloc_str(&pkg).map(Some)))
            }
            (
                "Ljava/lang/String;",
                "join",
                "(Ljava/lang/CharSequence;Ljava/lang/Iterable;)Ljava/lang/String;",
            ) => {
                let delim_val = args.first()?.clone();
                let iter_val = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let delim = self.read_str_req(&delim_val, "String.join null delimiter")?;
                    if iter_val.is_null() {
                        return self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            None,
                            "String.join null elements",
                        );
                    }
                    let mut out = String::new();
                    for (i, item) in self.coll_items(&iter_val)?.iter().enumerate() {
                        if i > 0 {
                            out.push_str(&delim);
                        }
                        let text = self.string_value(item)?;
                        out.push_str(&String::from_utf16_lossy(&text));
                    }
                    self.alloc_str(&out).map(Some)
                })())
            }
            (
                "Ljava/net/InetAddress;",
                "getByAddress",
                "([B)Ljava/net/InetAddress;" | "(Ljava/lang/String;[B)Ljava/net/InetAddress;",
            ) => {
                let (host_arg, bytes_arg) = if desc.starts_with("([B)") {
                    (None, args.first()?.clone())
                } else {
                    (args.first().cloned(), args.get(1)?.clone())
                };
                Some((|| {
                    self.charge(1)?;
                    let raw: Vec<u8> = match self.heap.array_of(&bytes_arg) {
                        Ok(Some(a)) => match &a.data {
                            ArrData::B(b) => b.iter().map(|&x| x as u8).collect(),
                            _ => return refuse(Reason::Unmodelled, "InetAddress.getByAddress"),
                        },
                        _ => {
                            return self.throw_runtime(
                                "Ljava/net/UnknownHostException;",
                                Some("addr is of illegal length"),
                                "InetAddress.getByAddress(null)",
                            );
                        }
                    };
                    let ip_str = match raw.as_slice() {
                        [a, b, c, d] => format!("{a}.{b}.{c}.{d}"),
                        s if s.len() == 16 => {
                            let parts: Vec<String> = s
                                .chunks_exact(2)
                                .filter_map(|c| {
                                    let [hi, lo] = *c else { return None };
                                    Some(format!("{:x}", u16::from_be_bytes([hi, lo])))
                                })
                                .collect();
                            parts.join(":")
                        }
                        _ => {
                            return self.throw_runtime(
                                "Ljava/net/UnknownHostException;",
                                Some("addr is of illegal length"),
                                "InetAddress.getByAddress bad length",
                            );
                        }
                    };
                    let host = match host_arg {
                        Some(ref h) if !h.is_null() => {
                            self.read_str_opt(h)?.unwrap_or_else(|| ip_str.clone())
                        }
                        _ => ip_str.clone(),
                    };
                    self.alloc_android_obj(
                        "Ljava/net/InetAddress;",
                        AndroidObj::InetAddr { host, ip: ip_str },
                    )
                    .map(Some)
                })())
            }
            ("Landroid/os/Build;", "getSerial", "()Ljava/lang/String;") => Some(
                self.charge(1)
                    .and_then(|()| self.alloc_str("unknown").map(Some)),
            ),
            ("Landroid/os/Build;", "getRadioVersion", "()Ljava/lang/String;") => Some(
                self.charge(1)
                    .and_then(|()| match self.policy.sandbox.device.radio() {
                        "" => Ok(Some(EvalValue::Null)),
                        radio => self.alloc_str(radio).map(Some),
                    }),
            ),
            ("Landroid/net/Uri;", "parse", "(Ljava/lang/String;)Landroid/net/Uri;") => {
                let arg = args.first()?.clone();
                Some((|| {
                    self.charge(1)?;
                    let raw = self.read_str_req(&arg, "Uri.parse(null)")?;
                    self.alloc_android_obj("Landroid/net/Uri;", AndroidObj::Uri(raw))
                        .map(Some)
                })())
            }
            ("Landroid/net/Uri;", "encode", "(Ljava/lang/String;)Ljava/lang/String;") => {
                let arg = args.first()?.clone();
                Some((|| {
                    self.charge(1)?;
                    let Some(raw) = self.read_str_opt(&arg)? else {
                        return Ok(Some(EvalValue::Null));
                    };
                    let encoded = uri_percent_encode(&raw);
                    self.alloc_str(&encoded).map(Some)
                })())
            }
            ("Landroid/net/Uri;", "decode", "(Ljava/lang/String;)Ljava/lang/String;") => {
                let arg = args.first()?.clone();
                Some((|| {
                    self.charge(1)?;
                    let Some(raw) = self.read_str_opt(&arg)? else {
                        return Ok(Some(EvalValue::Null));
                    };
                    let decoded = uri_percent_decode(&raw);
                    self.alloc_str(&decoded).map(Some)
                })())
            }
            // Malware environment essentials: Debug, Process, SystemProperties, virtual clock,
            // Thread.sleep, Looper, ClassLoader.getSystemClassLoader, DexFile.loadDex, Class.forName/3.
            ("Landroid/os/Debug;", "isDebuggerConnected" | "waitingForDebugger", "()Z") => {
                Some(self.charge(1).map(|()| Some(EvalValue::boolean(false))))
            }
            (
                "Landroid/os/Process;",
                "getGidForName" | "getUidForName",
                "(Ljava/lang/String;)I",
            ) => {
                let arg = args.first()?.clone();
                Some((|| {
                    self.charge(1)?;
                    let Some(n) = self.read_str_opt(&arg)? else {
                        return self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            None,
                            "getGidForName(null)",
                        );
                    };
                    // bionic `android_ids` (system/core/libcutils/include/private/android_filesystem_config.h):
                    // the AID names a zygote-forked app may resolve; anything else answers -1.
                    let id = match n.as_str() {
                        "root" => 0,
                        "system" => 1000,
                        "radio" => 1001,
                        "bluetooth" => 1002,
                        "graphics" => 1003,
                        "input" => 1004,
                        "audio" => 1005,
                        "camera" => 1006,
                        "log" => 1007,
                        "media" => 1013,
                        "shell" => 2000,
                        "cache" => 2001,
                        "net_bt_admin" => 3001,
                        "net_bt" => 3002,
                        "inet" => 3003,
                        "net_raw" => 3004,
                        "nobody" => 9999,
                        _ => -1,
                    };
                    Ok(Some(EvalValue::I32(id)))
                })())
            }
            (
                "Landroid/app/ActivityThread;",
                "currentActivityThread",
                "()Landroid/app/ActivityThread;",
            ) => Some((|| {
                self.charge(1)?;
                let g = self.ensure_runtime_graph()?;
                Ok(Some(EvalValue::Ref(g.activity_thread)))
            })()),
            ("Landroid/app/ActivityThread;", "currentPackageName", "()Ljava/lang/String;") => {
                let pkg = self.effective_package_name();
                Some(self.charge(1).and_then(|()| self.alloc_str(&pkg).map(Some)))
            }
            (
                "Landroid/app/ActivityThread;",
                "currentApplication" | "getInitialApplication",
                "()Landroid/app/Application;",
            ) => Some((|| {
                self.charge(1)?;
                self.current_initial_application().map(Some)
            })()),
            (
                "Landroid/app/ActivityThread;",
                "getPackageManager",
                "()Landroid/content/pm/IPackageManager;",
            ) => Some((|| {
                self.charge(1)?;
                self.current_ipackage_manager().map(Some)
            })()),
            ("Landroid/os/SystemProperties;", "get", "(Ljava/lang/String;)Ljava/lang/String;") => {
                let key_arg = args.first()?.clone();
                Some((|| {
                    self.charge(1)?;
                    let key = self.read_str_req(&key_arg, "SystemProperties.get(null)")?;
                    let val = self.lookup_system_property(&key).unwrap_or_default();
                    self.alloc_str(&val).map(Some)
                })())
            }
            (
                "Landroid/os/SystemProperties;",
                "get",
                "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ) => {
                let key_arg = args.first()?.clone();
                let def_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let key = self.read_str_req(&key_arg, "SystemProperties.get(null)")?;
                    match self.lookup_system_property(&key) {
                        Some(v) if !v.is_empty() => self.alloc_str(&v).map(Some),
                        _ => Ok(Some(def_arg)),
                    }
                })())
            }
            ("Landroid/os/SystemProperties;", "getInt", "(Ljava/lang/String;I)I") => {
                let key_arg = args.first()?.clone();
                let def_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let key = self.read_str_req(&key_arg, "SystemProperties.getInt(null)")?;
                    if let Some(parsed) = self
                        .lookup_system_property(&key)
                        .and_then(|s| parse_android_prop_i32(&s))
                    {
                        return Ok(Some(EvalValue::I32(parsed)));
                    }
                    match def_arg {
                        EvalValue::I32(d) => Ok(Some(EvalValue::I32(d))),
                        EvalValue::Opaque(_) => Ok(Some(def_arg)),
                        _ => refuse(Reason::Unmodelled, "SystemProperties.getInt default"),
                    }
                })())
            }
            ("Landroid/os/SystemProperties;", "getLong", "(Ljava/lang/String;J)J") => {
                let key_arg = args.first()?.clone();
                let def_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let key = self.read_str_req(&key_arg, "SystemProperties.getLong(null)")?;
                    if let Some(parsed) = self
                        .lookup_system_property(&key)
                        .and_then(|s| parse_android_prop_i64(&s))
                    {
                        return Ok(Some(EvalValue::I64(parsed)));
                    }
                    match def_arg {
                        EvalValue::I64(d) => Ok(Some(EvalValue::I64(d))),
                        EvalValue::Opaque(_) => Ok(Some(def_arg)),
                        _ => refuse(Reason::Unmodelled, "SystemProperties.getLong default"),
                    }
                })())
            }
            ("Landroid/os/SystemProperties;", "getBoolean", "(Ljava/lang/String;Z)Z") => {
                let key_arg = args.first()?.clone();
                let def_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let key = self.read_str_req(&key_arg, "SystemProperties.getBoolean(null)")?;
                    if let Some(parsed) = self
                        .lookup_system_property(&key)
                        .and_then(|s| parse_android_prop_bool(&s))
                    {
                        return Ok(Some(EvalValue::boolean(parsed)));
                    }
                    match def_arg {
                        EvalValue::I32(x) => Ok(Some(EvalValue::boolean(x != 0))),
                        EvalValue::Opaque(_) => Ok(Some(def_arg)),
                        _ => refuse(Reason::Unmodelled, "SystemProperties.getBoolean default"),
                    }
                })())
            }
            ("Ljava/lang/System;", "getSecurityManager", "()Ljava/lang/SecurityManager;") => {
                Some(self.charge(1).map(|()| Some(EvalValue::Null)))
            }
            ("Ljava/lang/System;", "currentTimeMillis", "()J") => Some((|| {
                self.charge(1)?;
                let ms = self
                    .sandbox
                    .as_mut()
                    .map_or(START_WALL_MS, crate::sandbox::SandboxState::next_wall_ms);
                Ok(Some(EvalValue::I64(ms)))
            })()),
            ("Ljava/lang/System;", "getenv", "(Ljava/lang/String;)Ljava/lang/String;") => {
                let name = args.first()?.clone();
                Some((|| {
                    self.charge(1)?;
                    let name = self.read_str_req(&name, "System.getenv(null)")?;
                    self.getenv(&name)
                })())
            }
            ("Ljava/lang/System;", "getenv", "()Ljava/util/Map;") => Some((|| {
                self.charge(1)?;
                let env = self.environment();
                let mut entries = Vec::with_capacity(env.len());
                for (key, value) in env {
                    entries.push((self.alloc_str(&key)?, self.alloc_str(&value)?));
                }
                self.new_map(crate::registry::maps::JMap::hash(), entries)
                    .map(Some)
            })()),
            ("Ljava/lang/System;", "identityHashCode", "(Ljava/lang/Object;)I") => {
                let o = args.first()?.clone();
                Some(self.charge(1).map(|()| {
                    Some(EvalValue::I32(match o {
                        EvalValue::Ref(id) => super::sandbox_identity_hash(id),
                        // Class objects are canonical per descriptor in the sandbox.
                        EvalValue::Class(desc) => super::sandbox_class_identity_hash(&desc),
                        _ => 0,
                    }))
                }))
            }
            (
                "Ljava/lang/System;",
                "getProperty",
                "(Ljava/lang/String;)Ljava/lang/String;"
                | "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ) => {
                let key_arg = args.first()?.clone();
                let def_arg = args.get(1).cloned();
                Some((|| {
                    self.charge(1)?;
                    let key = self.read_str_req(&key_arg, "System.getProperty(null)")?;
                    if key.is_empty() {
                        return self.throw_runtime(
                            "Ljava/lang/IllegalArgumentException;",
                            Some("key can't be empty"),
                            "System.getProperty(\"\")",
                        );
                    }
                    // A runtime `System.setProperty` override wins over the read-only
                    // Android/zygote defaults, matching the JVM's single property table.
                    if let Some(v) = self
                        .sandbox
                        .as_ref()
                        .and_then(|sb| sb.android.system_properties.get(&key).cloned())
                    {
                        return self.alloc_str(&v).map(Some);
                    }
                    let pkg = self.effective_package_name();
                    match android_system_property(&key, &pkg, self.policy.sandbox.device) {
                        Some(v) => self.alloc_str(&v).map(Some),
                        None => Ok(Some(def_arg.unwrap_or(EvalValue::Null))),
                    }
                })())
            }
            (
                "Ljava/lang/System;",
                "setProperty",
                "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            ) => {
                let key_arg = args.first()?.clone();
                let val_arg = args.get(1).cloned();
                Some((|| {
                    self.charge(1)?;
                    let key = self.read_str_req(&key_arg, "System.setProperty(null, _)")?;
                    if key.is_empty() {
                        return self.throw_runtime(
                            "Ljava/lang/IllegalArgumentException;",
                            Some("key can't be empty"),
                            "System.setProperty(\"\", _)",
                        );
                    }
                    let value = self.read_str_req(
                        &val_arg.unwrap_or(EvalValue::Null),
                        "System.setProperty(_, null)",
                    )?;
                    // Previous mapping, if any: a prior override, else the read-only default.
                    let pkg = self.effective_package_name();
                    let prev = self
                        .sandbox
                        .as_ref()
                        .and_then(|sb| sb.android.system_properties.get(&key).cloned())
                        .or_else(|| {
                            android_system_property(&key, &pkg, self.policy.sandbox.device)
                        });
                    if let Some(sb) = self.sandbox.as_mut() {
                        sb.android.system_properties.insert(key, value);
                    } else {
                        return refuse(
                            Reason::Unmodelled,
                            "System.setProperty outside the sandbox",
                        );
                    }
                    match prev {
                        Some(v) => self.alloc_str(&v).map(Some),
                        None => Ok(Some(EvalValue::Null)),
                    }
                })())
            }
            ("Ljava/lang/System;", "clearProperty", "(Ljava/lang/String;)Ljava/lang/String;") => {
                let key_arg = args.first()?.clone();
                Some((|| {
                    self.charge(1)?;
                    let key = self.read_str_req(&key_arg, "System.clearProperty(null)")?;
                    if key.is_empty() {
                        return self.throw_runtime(
                            "Ljava/lang/IllegalArgumentException;",
                            Some("key can't be empty"),
                            "System.clearProperty(\"\")",
                        );
                    }
                    let prev = self
                        .sandbox
                        .as_mut()
                        .and_then(|sb| sb.android.system_properties.remove(&key));
                    match prev {
                        Some(v) => self.alloc_str(&v).map(Some),
                        None => Ok(Some(EvalValue::Null)),
                    }
                })())
            }
            // `Math.random()`: `nextDouble()` of one process-wide generator, deterministic in
            // the sandbox (never in `EvalMode::PureFold`, where the row has no model).
            ("Ljava/lang/Math;" | "Ljava/lang/StrictMath;", "random", "()D") => Some((|| {
                self.charge(1)?;
                let Some(sb) = self.sandbox.as_mut() else {
                    return refuse(Reason::Unmodelled, "Math.random outside the sandbox");
                };
                let state = if let Some(s) = sb.android.math_random_state {
                    s
                } else {
                    let n = sb.android.next_random_seed;
                    sb.android.next_random_seed = n.wrapping_add(1);
                    let seed = 0x5A17_0000_0000_0001u64 ^ n.wrapping_mul(0x9E37_79B9_7F4A_7C15);
                    crate::jdk::random::scramble(seed as i64)
                };
                let (s1, hi) = crate::jdk::random::next(state, 26);
                let (s2, lo) = crate::jdk::random::next(s1, 27);
                sb.android.math_random_state = Some(s2);
                // `Random.nextDouble`: a 53-bit integer, exact in an `f64`, scaled by 2^-53.
                #[allow(clippy::cast_precision_loss, reason = "53-bit value, exact in f64")]
                let v = ((i64::from(hi) << 27) + i64::from(lo)) as f64 * f64::powi(2.0, -53);
                Ok(Some(EvalValue::double(v)))
            })(
            )),
            // All of them count from boot; `nanoTime` is `CLOCK_MONOTONIC`.
            ("Ljava/lang/System;", "nanoTime", "()J")
            | (
                "Landroid/os/SystemClock;",
                "elapsedRealtime" | "uptimeMillis" | "elapsedRealtimeNanos" | "uptimeNanos",
                "()J",
            ) => Some((|| {
                self.charge(1)?;
                let ms = self.sandbox.as_mut().map_or(
                    START_UPTIME_MS,
                    crate::sandbox::SandboxState::next_uptime_ms,
                );
                let nanos = matches!(name, "nanoTime" | "elapsedRealtimeNanos" | "uptimeNanos");
                let scale = if nanos { 1_000_000 } else { 1 };
                Ok(Some(EvalValue::I64(ms.saturating_mul(scale))))
            })()),
            ("Landroid/os/SystemClock;", "sleep", "(J)V") => {
                let ms = args.first()?.as_i64().unwrap_or(0);
                Some((|| {
                    self.charge(1)?;
                    if ms > 0 && self.should_park_java_sleep() {
                        let wake_ms = self.sandbox_now_ms().saturating_add(ms);
                        self.coop_signal = Some(crate::sched::CoopSignal::Suspend {
                            reason: crate::sched::WaitReason::Sleep { wake_ms },
                            retry_inst: false,
                        });
                        return Err(Refusal::coop_trampoline());
                    }
                    if let Some(sb) = &mut self.sandbox {
                        sb.advance_clock_ms(ms);
                    }
                    Ok(None)
                })())
            }
            ("Ljava/lang/Thread;", "sleep", "(J)V") => {
                let ms = args.first()?.as_i64()?;
                Some((|| {
                    self.charge(1)?;
                    if ms < 0 {
                        return self.throw_runtime(
                            "Ljava/lang/IllegalArgumentException;",
                            Some("timeout value is negative"),
                            "Thread.sleep negative",
                        );
                    }
                    if ms > 0 && self.should_park_java_sleep() {
                        let wake_ms = self.sandbox_now_ms().saturating_add(ms);
                        self.coop_signal = Some(crate::sched::CoopSignal::Suspend {
                            reason: crate::sched::WaitReason::Sleep { wake_ms },
                            retry_inst: false,
                        });
                        return Err(Refusal::coop_trampoline());
                    }
                    if let Some(sb) = &mut self.sandbox {
                        sb.advance_clock_ms(ms);
                    }
                    Ok(None)
                })())
            }
            ("Ljava/lang/Thread;", "sleep", "(JI)V") => {
                let ms = args.first()?.as_i64()?;
                let ns = args.get(1)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    if ms < 0 || !(0..=999_999).contains(&ns) {
                        return self.throw_runtime(
                            "Ljava/lang/IllegalArgumentException;",
                            Some("invalid sleep timeout"),
                            "Thread.sleep invalid",
                        );
                    }
                    let total_ms = ms.saturating_add(i64::from(ns > 0));
                    if total_ms > 0 && self.should_park_java_sleep() {
                        let wake_ms = self.sandbox_now_ms().saturating_add(total_ms);
                        self.coop_signal = Some(crate::sched::CoopSignal::Suspend {
                            reason: crate::sched::WaitReason::Sleep { wake_ms },
                            retry_inst: false,
                        });
                        return Err(Refusal::coop_trampoline());
                    }
                    if let Some(sb) = &mut self.sandbox {
                        sb.advance_clock_ms(total_ms);
                    }
                    Ok(None)
                })())
            }
            ("Ljava/lang/ClassLoader;", "getSystemClassLoader", "()Ljava/lang/ClassLoader;") => {
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj(
                        "Ldalvik/system/PathClassLoader;",
                        AndroidObj::ClassLoader {
                            captured_dex: false,
                        },
                    )
                    .map(Some)
                }))
            }
            (
                "Ljava/nio/file/Paths;",
                "get",
                "(Ljava/lang/String;[Ljava/lang/String;)Ljava/nio/file/Path;",
            ) => {
                let first_arg = args.first()?.clone();
                let more_arg = args.get(1).cloned();
                Some((|| {
                    self.charge(1)?;
                    let Some(mut p) = self.read_str_opt(&first_arg)? else {
                        return self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            Some("Paths.get(null)"),
                            "Paths.get(null)",
                        );
                    };
                    if let Some(EvalValue::Ref(mid)) = more_arg {
                        let extra: Vec<EvalValue> = match self.heap.get(mid) {
                            Some(Obj::Array(arr)) => match &arr.data {
                                ArrData::L(items) => items.clone(),
                                _ => Vec::new(),
                            },
                            _ => Vec::new(),
                        };
                        for item in extra {
                            if let Some(seg) = self.read_str_opt(&item)? {
                                if !seg.is_empty() {
                                    if !p.ends_with('/') {
                                        p.push('/');
                                    }
                                    p.push_str(&seg);
                                }
                            }
                        }
                    }
                    self.alloc_android_obj("Ljava/nio/file/Path;", AndroidObj::Path(p))
                        .map(Some)
                })())
            }
            (
                "Ljava/util/Arrays;",
                "sort",
                "([Ljava/lang/Object;)V"
                | "([Ljava/lang/Object;Ljava/util/Comparator;)V"
                | "([Ljava/lang/Object;II)V"
                | "([Ljava/lang/Object;IILjava/util/Comparator;)V",
            ) => {
                let range = match (args.get(1), args.get(2)) {
                    (Some(EvalValue::I32(from)), Some(EvalValue::I32(to))) => Some((*from, *to)),
                    _ => None,
                };
                let cmp = if desc.contains("Comparator") {
                    args.last().cloned().unwrap_or(EvalValue::Null)
                } else {
                    EvalValue::Null
                };
                let array = args.first()?.clone();
                self.arrays_sort(&array, range, &cmp)
            }
            ("Ljava/util/Arrays;", "asList", "([Ljava/lang/Object;)Ljava/util/List;") => {
                let array = args.first()?.clone();
                Some(self.arrays_as_list(&array))
            }
            (
                "Ljava/util/Arrays;",
                "stream",
                "([Ljava/lang/Object;)Ljava/util/stream/Stream;"
                | "([Ljava/lang/Object;II)Ljava/util/stream/Stream;",
            ) => Some(self.arrays_stream(args)),
            ("Ljava/net/InetAddress;", _, _) => self.try_inet_address_static_call(name, desc, args),
            ("Ljava/lang/Runtime;", "getRuntime", "()Ljava/lang/Runtime;") => {
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj("Ljava/lang/Runtime;", AndroidObj::Runtime)
                        .map(Some)
                }))
            }
            (
                "Ldalvik/system/DexFile;",
                "loadDex",
                "(Ljava/lang/String;Ljava/lang/String;I)Ldalvik/system/DexFile;",
            ) => Some(self.handle_dex_file_load_dex(args)),
            (
                "Ljava/lang/Class;",
                "forName",
                "(Ljava/lang/String;ZLjava/lang/ClassLoader;)Ljava/lang/Class;",
            ) => {
                let name_arg = args.first()?.clone();
                let init_arg = args.get(1)?.clone();
                let loader_arg = args.get(2).cloned();
                Some(self.handle_class_for_name_3(&name_arg, &init_arg, loader_arg.as_ref()))
            }
            _ => self.try_packer_static_call(class, name, desc, args),
        }
    }

    pub(super) fn try_context_call(
        &mut self,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        let recv = args.first()?.clone();
        match (name, desc) {
            ("<init>" | "onCreate", "()V")
            | (
                "registerActivityLifecycleCallbacks" | "unregisterActivityLifecycleCallbacks",
                "(Landroid/app/Application$ActivityLifecycleCallbacks;)V",
            ) => Some(self.charge(1).map(|()| None)),
            (
                "registerComponentCallbacks" | "unregisterComponentCallbacks",
                "(Landroid/content/ComponentCallbacks;)V",
            ) => Some(self.charge(1).map(|()| None)),
            ("<init>" | "attachBaseContext", "(Landroid/content/Context;)V") => {
                let base = args.get(1)?.clone();
                Some(self.set_base_context(&recv, base))
            }
            ("getPackageName", "()Ljava/lang/String;") => {
                let pkg = self.effective_package_name();
                Some(self.charge(1).and_then(|()| self.alloc_str(&pkg).map(Some)))
            }
            ("getApplicationContext", "()Landroid/content/Context;") => {
                Some(self.charge(1).and_then(|()| {
                    if self.is_context_impl(&recv) {
                        return self.current_initial_application().map(Some);
                    }
                    let component = ["Landroid/app/Activity;", "Landroid/app/Service;"]
                        .iter()
                        .any(|class| self.instance_of(&recv, class) == Ok(true));
                    if !component {
                        return Ok(Some(recv));
                    }
                    // No component starts before the app is there.
                    let app = self.current_initial_application()?;
                    if app.is_null() {
                        let app = self.ensure_runtime_graph()?.initial_application;
                        return Ok(Some(EvalValue::Ref(app)));
                    }
                    Ok(Some(app))
                }))
            }
            ("getBaseContext", "()Landroid/content/Context;") => Some((|| {
                self.charge(1)?;
                if let EvalValue::Ref(id) = recv {
                    if let Some(base) = self
                        .sandbox
                        .as_ref()
                        .and_then(|sb| sb.android.packer.obj_fields.get(&(id, "mBase".to_owned())))
                        .cloned()
                    {
                        return Ok(Some(base));
                    }
                }
                let g = self.ensure_runtime_graph()?;
                Ok(Some(EvalValue::Ref(g.app_base_context)))
            })()),
            ("getPackageManager", "()Landroid/content/pm/PackageManager;") => {
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj(
                        "Landroid/content/pm/PackageManager;",
                        AndroidObj::PackageManager,
                    )
                    .map(Some)
                }))
            }
            ("getResources", "()Landroid/content/res/Resources;") => {
                Some(self.context_resources(&recv))
            }
            (
                "createConfigurationContext",
                "(Landroid/content/res/Configuration;)Landroid/content/Context;",
            ) => {
                let config = args.get(1)?.clone();
                Some(self.create_configuration_context(&config))
            }
            ("getAssets", "()Landroid/content/res/AssetManager;") => {
                Some(self.app_assets().map(Some))
            }
            ("getContentResolver", "()Landroid/content/ContentResolver;") => {
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj(
                        "Landroid/content/ContentResolver;",
                        AndroidObj::ContentResolver,
                    )
                    .map(Some)
                }))
            }
            ("getFilesDir", "()Ljava/io/File;") => {
                let path = format!("/data/user/0/{}/files", self.effective_package_name());
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj("Ljava/io/File;", AndroidObj::File(path))
                        .map(Some)
                }))
            }
            ("getFileStreamPath", "(Ljava/lang/String;)Ljava/io/File;") => {
                let name_arg = args.get(1)?.clone();
                let base = format!("/data/user/0/{}/files", self.effective_package_name());
                Some((|| {
                    self.charge(1)?;
                    let Some(sub) = self.read_str_opt(&name_arg)? else {
                        return self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            Some("getFileStreamPath(null)"),
                            "getFileStreamPath(null)",
                        );
                    };
                    let path = format!("{base}/{sub}");
                    self.alloc_android_obj("Ljava/io/File;", AndroidObj::File(path))
                        .map(Some)
                })())
            }
            ("getCacheDir", "()Ljava/io/File;") => {
                let path = format!("/data/user/0/{}/cache", self.effective_package_name());
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj("Ljava/io/File;", AndroidObj::File(path))
                        .map(Some)
                }))
            }
            ("getNoBackupFilesDir", "()Ljava/io/File;") => {
                let path = format!("/data/user/0/{}/no_backup", self.effective_package_name());
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj("Ljava/io/File;", AndroidObj::File(path))
                        .map(Some)
                }))
            }
            ("createDeviceProtectedStorageContext", "()Landroid/content/Context;") => {
                Some(self.charge(1).map(|()| Some(args.first()?.clone())))
            }
            ("isDeviceProtectedStorage", "()Z") => {
                Some(self.charge(1).map(|()| Some(EvalValue::boolean(false))))
            }
            ("checkSelfPermission" | "checkCallingOrSelfPermission", "(Ljava/lang/String;)I") => {
                Some(self.check_own_permission(args.get(1)?))
            }
            ("getAttributionTag", "()Ljava/lang/String;")
            | ("getAttributionSource", "()Landroid/content/AttributionSource;") => {
                Some(self.charge(1).map(|()| Some(EvalValue::Null)))
            }
            ("getCodeCacheDir", "()Ljava/io/File;") => {
                let path = format!("/data/user/0/{}/code_cache", self.effective_package_name());
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj("Ljava/io/File;", AndroidObj::File(path))
                        .map(Some)
                }))
            }
            ("getClassLoader", "()Ljava/lang/ClassLoader;") => Some((|| {
                self.charge(1)?;
                self.current_app_class_loader().map(Some)
            })()),
            ("getDataDir", "()Ljava/io/File;") => {
                let path = format!("/data/user/0/{}", self.effective_package_name());
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj("Ljava/io/File;", AndroidObj::File(path))
                        .map(Some)
                }))
            }
            ("getDir", "(Ljava/lang/String;I)Ljava/io/File;") => {
                let dir_arg = args.get(1)?.clone();
                let pkg = self.effective_package_name();
                Some((|| {
                    self.charge(1)?;
                    let dir_name = self.read_str_req(&dir_arg, "Context.getDir(null)")?;
                    let path = format!("/data/user/0/{pkg}/app_{dir_name}");
                    self.alloc_android_obj("Ljava/io/File;", AndroidObj::File(path))
                        .map(Some)
                })())
            }
            ("getApplicationInfo", "()Landroid/content/pm/ApplicationInfo;") => {
                let pkg = self.effective_package_name();
                let info = make_app_info(&pkg, &self.app_install());
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj("Landroid/content/pm/ApplicationInfo;", info)
                        .map(Some)
                }))
            }
            ("getPackageCodePath" | "getPackageResourcePath", "()Ljava/lang/String;") => {
                let path = self.app_install().base_apk();
                Some(
                    self.charge(1)
                        .and_then(|()| self.alloc_str(&path).map(Some)),
                )
            }
            (
                "getSharedPreferences",
                "(Ljava/lang/String;I)Landroid/content/SharedPreferences;",
            ) => {
                let name_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let pref_name = self.read_str_opt(&name_arg)?.unwrap_or_default();
                    self.alloc_android_obj(
                        "Landroid/content/SharedPreferences;",
                        AndroidObj::SharedPrefs(pref_name),
                    )
                    .map(Some)
                })())
            }
            ("getMainLooper", "()Landroid/os/Looper;") => {
                self.try_android_static_call("Landroid/os/Looper;", name, desc, &[])
            }
            ("getSystemService", "(Ljava/lang/String;)Ljava/lang/Object;") => {
                let svc_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let svc = self.read_str_req(&svc_arg, "Context.getSystemService(null)")?;
                    if svc == "package" {
                        return self
                            .alloc_android_obj(
                                "Landroid/content/pm/PackageManager;",
                                AndroidObj::PackageManager,
                            )
                            .map(Some);
                    }
                    let cls = system_service_class(&svc);
                    self.alloc_android_obj(cls, AndroidObj::SystemService)
                        .map(Some)
                })())
            }
            ("getSystemService", "(Ljava/lang/Class;)Ljava/lang/Object;") => {
                let EvalValue::Class(wanted) = args.get(1)?.clone() else {
                    return None;
                };
                let known = super::SYSTEM_SERVICES
                    .iter()
                    .find(|(_, class)| **class == *wanted);
                Some(self.charge(1).and_then(|()| {
                    match known {
                        Some((name, _)) => {
                            let name = self.alloc_str(name)?;
                            let desc = "(Ljava/lang/String;)Ljava/lang/Object;";
                            self.java_call(&recv, "getSystemService", desc, &[name])
                        }
                        // Not `null`, which would say that the phone has no such service: what the
                        // app asks of it is refused by name.
                        None if wanted.starts_with("Landroid/") => self
                            .alloc_android_obj(&wanted, AndroidObj::SystemService)
                            .map(Some),
                        None => Ok(Some(EvalValue::Null)),
                    }
                }))
            }
            ("getString", "(I)Ljava/lang/String;") => Some(self.handle_get_string_res(args)),
            _ => self.try_packer_context_call(name, desc, args),
        }
    }

    /// Stores what context `recv` wraps.
    fn set_base_context(
        &mut self,
        recv: &EvalValue,
        base: EvalValue,
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        if let EvalValue::Ref(id) = recv {
            let stored = if base.is_null() {
                EvalValue::Null
            } else {
                base
            };
            self.put_packer_obj_field(*id, "mBase", stored)?;
        }
        Ok(None)
    }

    /// `Context.getResources()`: those of the context `recv` wraps, which are the app's own
    /// unless `createConfigurationContext` made it.
    fn context_resources(&mut self, recv: &EvalValue) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        if let EvalValue::Ref(id) = recv {
            let made = self.is_context_impl(recv);
            let field = if made { "mResources" } else { "mBase" };
            let known = self
                .sandbox
                .as_ref()
                .and_then(|sb| sb.android.packer.obj_fields.get(&(*id, field.to_owned())))
                .cloned();
            match known {
                Some(resources) if made => return Ok(Some(resources)),
                Some(base @ EvalValue::Ref(_)) => {
                    let desc = "()Landroid/content/res/Resources;";
                    return self.java_call(&base, "getResources", desc, &[]);
                }
                _ => {}
            }
        }
        self.alloc_android_obj("Landroid/content/res/Resources;", AndroidObj::Resources)
            .map(Some)
    }

    /// `Context.createConfigurationContext(config)`: a new `ContextImpl` of the app, whose
    /// resources have the device's configuration with what `config` sets.
    fn create_configuration_context(
        &mut self,
        config: &EvalValue,
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        if config.is_null() {
            return self.throw_java(
                "Ljava/lang/IllegalArgumentException;",
                Some("overrideConfiguration must not be null"),
            );
        }
        let resources = crate::registry::small::configured_resources(self, config)?;
        let context = self.alloc_android_obj("Landroid/app/ContextImpl;", AndroidObj::Context)?;
        let id = self.object_id(&context)?;
        self.put_packer_obj_field(id, "mResources", resources)?;
        Ok(Some(context))
    }

    pub(super) fn handle_get_string_res(
        &mut self,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let res_id = match args.get(1) {
            Some(EvalValue::I32(id)) => *id as u32,
            Some(EvalValue::Opaque(_)) => return refuse(Reason::Opaque, "opaque resource id"),
            _ => return refuse(Reason::Unmodelled, "getString argument"),
        };
        let resolved = self
            .sandbox
            .as_ref()
            .and_then(|sb| sb.apk_ctx)
            .and_then(|ctx| ctx.string_resource(res_id));
        match resolved {
            Some(s) => self.alloc_str(&s).map(Some),
            None => self.throw_runtime(
                "Landroid/content/res/Resources$NotFoundException;",
                Some(&format!("String resource ID #0x{res_id:08x}")),
                "Resources.getString not found",
            ),
        }
    }

    pub(super) fn handle_open_raw_resource(
        &mut self,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let res_id = match args.get(1) {
            Some(EvalValue::I32(id)) => *id as u32,
            Some(EvalValue::Opaque(_)) => return refuse(Reason::Opaque, "opaque raw resource id"),
            _ => return refuse(Reason::Unmodelled, "openRawResource argument"),
        };
        match self.read_raw_resource_bounded(res_id)? {
            Some(bytes) => self.new_byte_stream(&bytes).map(Some),
            None => self.throw_runtime(
                "Landroid/content/res/Resources$NotFoundException;",
                Some(&format!("Raw resource ID #0x{res_id:08x}")),
                "Resources.openRawResource not found",
            ),
        }
    }

    pub(super) fn try_android_obj_method(
        &mut self,
        recv_id: ObjId,
        aobj: &AndroidObj,
        class: &str,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        // Common Object methods across AndroidObj variants
        match (name, desc) {
            ("getClass", "()Ljava/lang/Class;") if !matches!(aobj, AndroidObj::Annotation(_)) => {
                if let Some(obj) = self.heap.get(recv_id) {
                    let cls = obj.class();
                    return Some(self.charge(1).map(|()| Some(EvalValue::Class(cls))));
                }
            }
            ("toString", "()Ljava/lang/String;") => {
                if let Some(res) = self.try_android_object_to_string(recv_id) {
                    return Some(res.and_then(|units| self.heap.string(units).map(Some)));
                }
            }
            ("equals", "(Ljava/lang/Object;)Z") => {
                if let Some(other) = args.get(1) {
                    if let Some(res) = self.try_android_object_equals(recv_id, other) {
                        return Some(
                            self.charge(1)
                                .and_then(|()| res.map(|b| Some(EvalValue::boolean(b)))),
                        );
                    }
                }
            }
            ("hashCode", "()I") => {
                if let Some(res) = self.try_android_object_hash_code(recv_id) {
                    return Some(
                        self.charge(1)
                            .and_then(|()| res.map(|h| Some(EvalValue::I32(h)))),
                    );
                }
            }
            _ => {}
        }

        match aobj {
            AndroidObj::Annotation(a) => self.annotation_member(a, name, desc),
            AndroidObj::GenericType(g) => self.generic_type_member(g, name, desc),
            AndroidObj::PackageManager => self.try_package_manager_call(name, desc, args),
            AndroidObj::PackageInfo { ver_code, .. } => {
                if name == "getLongVersionCode" && desc == "()J" {
                    let vc = *ver_code;
                    Some(self.charge(1).map(|()| Some(EvalValue::I64(vc))))
                } else {
                    None
                }
            }
            AndroidObj::Signature(bytes) => self.try_signature_call(bytes, name, desc),
            AndroidObj::SharedPrefs(pref_name) => {
                self.try_shared_prefs_call(pref_name, name, desc, args)
            }
            AndroidObj::SharedPrefsEditor { .. } => {
                self.try_shared_prefs_editor_call(recv_id, name, desc, args)
            }
            AndroidObj::JsonObject(_) => self.try_json_object_call(recv_id, name, desc, args),
            AndroidObj::JsonArray(_) => self.try_json_array_call(recv_id, name, desc, args),
            AndroidObj::Bundle(_) => self.try_bundle_call(recv_id, name, desc, args),
            AndroidObj::Intent { .. } => self.try_intent_call(recv_id, name, desc, args),
            AndroidObj::Uri(raw) => self.try_uri_call(raw, name, desc, args),
            AndroidObj::File(path) => self.try_file_call(path, name, desc, args),
            AndroidObj::Path(path) => self.try_nio_path_call(path, name, desc),
            AndroidObj::Url(raw) => self.try_url_call(raw, name, desc),
            AndroidObj::HttpConn { .. } => self.try_http_conn_call(recv_id, name, desc, args),
            AndroidObj::HttpReqStream { .. } => {
                self.try_http_req_stream_call(recv_id, name, desc, args)
            }
            AndroidObj::InetAddr { host, ip } => self.try_inet_addr_call(host, ip, name, desc),
            AndroidObj::InetSocketAddr { host, port } => {
                self.try_inet_socket_addr_call(host, *port, name, desc)
            }
            AndroidObj::Socket { .. } => self.try_socket_call(recv_id, name, desc, args),
            AndroidObj::SocketOutStream { .. } => {
                self.try_socket_out_stream_call(recv_id, name, desc, args)
            }
            AndroidObj::Runtime => self.try_runtime_call(name, desc, args),
            AndroidObj::ProcessBuilder { .. } => {
                self.try_process_builder_call(recv_id, name, desc, args)
            }
            AndroidObj::Process { .. } => self.try_process_call(recv_id, name, desc, args),
            AndroidObj::SinkOutputStream { .. } => {
                self.try_sink_output_stream_call(recv_id, name, desc, args)
            }
            AndroidObj::FileOutputStream { .. } => {
                self.try_file_output_stream_call(recv_id, name, desc, args)
            }
            AndroidObj::FileInputStream { .. } => {
                self.try_file_input_stream_call(recv_id, name, desc, args)
            }
            AndroidObj::RandomAccessFile { .. } => {
                self.try_random_access_file_call(recv_id, name, desc, args)
            }
            AndroidObj::FileChannel { .. } => self.try_file_channel_call(recv_id, name, desc, args),
            AndroidObj::FileLock { .. } => self.try_file_lock_call(recv_id, name, desc),
            AndroidObj::ZipFile { .. } => self.try_zip_file_call(recv_id, name, desc, args),
            AndroidObj::CharsetDecoder(cs) => self.try_charset_decoder_call(*cs, name, desc, args),
            AndroidObj::Native(handle) => {
                let cls = handle.borrow().class_desc();
                let handler = crate::registry::registry().instance_method(cls, name, desc)?;
                Some(handler(self, recv_id, handle, name, desc, args))
            }
            AndroidObj::FileDescriptor { fd } => match (name, desc) {
                ("sync", "()V") => Some(self.charge(1).map(|()| None)),
                ("valid", "()Z") => {
                    Some(self.charge(1).map(|()| Some(EvalValue::boolean(*fd >= 0))))
                }
                _ => None,
            },
            AndroidObj::ClassLoader { captured_dex, .. } => {
                self.try_classloader_call(recv_id, *captured_dex, name, desc, args)
            }
            AndroidObj::DexFile { .. } => self.try_dex_file_call(recv_id, name, desc, args),
            AndroidObj::StringEnumeration { .. } => {
                self.try_string_enumeration_call(recv_id, name, desc)
            }
            AndroidObj::ActivityThread => self.try_activity_thread_call(name, desc),
            AndroidObj::Context => self.try_context_call(name, desc, args),
            AndroidObj::FrameworkMethod { .. }
            | AndroidObj::FrameworkCtor { .. }
            | AndroidObj::FrameworkField { .. } => {
                self.try_framework_reflect_call(recv_id, aobj, name, desc, args)
            }
            AndroidObj::SystemService => {
                self.try_packer_system_service_call(class, name, desc, args)
            }
            AndroidObj::Packer(pobj) => self.try_packer_obj_method(recv_id, pobj, name, desc, args),
            _ => None,
        }
    }

    pub(super) fn try_package_manager_call(
        &mut self,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("getPackageInfo", "(Ljava/lang/String;I)Landroid/content/pm/PackageInfo;") => {
                let pkg_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let req_pkg =
                        self.read_str_req(&pkg_arg, "PackageManager.getPackageInfo(null)")?;
                    let apk_meta = self.sandbox.as_ref().and_then(|sb| sb.apk_ctx).map(|ctx| {
                        (
                            ctx.package_name().map(str::to_owned),
                            ctx.version_name().map(str::to_owned),
                            ctx.version_code(),
                            ctx.signing_certs(),
                        )
                    });
                    let (pkg, ver_name, ver_code, certs) = match apk_meta {
                        Some((Some(own_pkg), ver_name, ver_code, certs)) => {
                            if req_pkg != own_pkg {
                                return self.throw_runtime(
                                    "Landroid/content/pm/PackageManager$NameNotFoundException;",
                                    Some(&req_pkg),
                                    "PackageManager.getPackageInfo not found",
                                );
                            }
                            (
                                own_pkg,
                                ver_name.unwrap_or_else(|| "1.0.0".to_owned()),
                                ver_code.unwrap_or(1),
                                certs,
                            )
                        }
                        Some((None, ver_name, ver_code, certs)) => (
                            req_pkg,
                            ver_name.unwrap_or_else(|| "1.0.0".to_owned()),
                            ver_code.unwrap_or(1),
                            certs,
                        ),
                        None => (req_pkg, "1.0.0".to_owned(), 1, Vec::new()),
                    };
                    self.alloc_android_obj(
                        "Landroid/content/pm/PackageInfo;",
                        AndroidObj::PackageInfo {
                            pkg,
                            ver_name,
                            ver_code,
                            certs,
                        },
                    )
                    .map(Some)
                })())
            }
            ("getApplicationInfo", "(Ljava/lang/String;I)Landroid/content/pm/ApplicationInfo;") => {
                let pkg_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let req_pkg =
                        self.read_str_req(&pkg_arg, "PackageManager.getApplicationInfo(null)")?;
                    if let Some(own_pkg) = self
                        .sandbox
                        .as_ref()
                        .and_then(|sb| sb.apk_ctx)
                        .and_then(|c| c.package_name())
                    {
                        if req_pkg != own_pkg {
                            return self.throw_runtime(
                                "Landroid/content/pm/PackageManager$NameNotFoundException;",
                                Some(&req_pkg),
                                "PackageManager.getApplicationInfo not found",
                            );
                        }
                    }
                    let info = make_app_info(&req_pkg, &self.app_install_for(&req_pkg));
                    self.alloc_android_obj("Landroid/content/pm/ApplicationInfo;", info)
                        .map(Some)
                })())
            }
            ("getInstallerPackageName", "(Ljava/lang/String;)Ljava/lang/String;") => Some(
                self.charge(1)
                    .and_then(|()| self.alloc_str("com.android.vending").map(Some)),
            ),
            ("checkPermission", "(Ljava/lang/String;Ljava/lang/String;)I") => {
                let (permission, pkg) = (args.get(1)?.clone(), args.get(2)?.clone());
                Some((|| {
                    self.charge(1)?;
                    let own = self.effective_package_name();
                    // No other app is installed.
                    if permission.is_null() || self.read_str_opt(&pkg)?.is_none_or(|p| p != own) {
                        return Ok(Some(EvalValue::I32(-1)));
                    }
                    self.check_own_permission(&permission)
                })())
            }
            ("hasSystemFeature", "(Ljava/lang/String;)Z") => {
                // No feature is modelled; optional features report absent.
                Some(self.charge(1).map(|()| Some(EvalValue::boolean(false))))
            }
            _ => self.try_packer_package_manager_call(name, desc, args),
        }
    }

    pub(super) fn handle_signature_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args.first().cloned().ok_or(Refusal::new(
            Reason::Unmodelled,
            "Signature.<init> receiver",
        ))?;
        let bytes = match desc {
            "([B)V" => {
                let arg = args
                    .get(1)
                    .ok_or(Refusal::new(Reason::Unmodelled, "Signature.<init> arg"))?;
                let Some(arr) = self.heap.array_of(arg)? else {
                    return self.throw_runtime(
                        "Ljava/lang/NullPointerException;",
                        None,
                        "Signature(null)",
                    );
                };
                match &arr.data {
                    ArrData::B(b) => {
                        let len = b.len();
                        let out: Vec<u8> = b.iter().map(|&x| x as u8).collect();
                        self.charge(len as u64)?;
                        out
                    }
                    _ => return refuse(Reason::Unmodelled, "Signature byte[] expected"),
                }
            }
            "(Ljava/lang/String;)V" => {
                let arg = args
                    .get(1)
                    .cloned()
                    .ok_or(Refusal::new(Reason::Unmodelled, "Signature.<init> arg"))?;
                let hex = self.read_str_req(&arg, "Signature(null)")?;
                match decode_hex_bytes(&hex) {
                    Some(b) => b,
                    None => {
                        return self.throw_runtime(
                            "Ljava/lang/IllegalArgumentException;",
                            Some("invalid hex signature"),
                            "Signature invalid hex",
                        );
                    }
                }
            }
            _ => return refuse(Reason::Unmodelled, "Signature constructor"),
        };
        self.init_android_obj(
            &recv,
            "Landroid/content/pm/Signature;",
            AndroidObj::Signature(bytes),
        )?;
        Ok(None)
    }

    pub(super) fn try_signature_call(
        &mut self,
        bytes: &[u8],
        name: &str,
        desc: &str,
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("toByteArray", "()[B") => {
                let signed: Vec<i8> = bytes.iter().map(|&b| b as i8).collect();
                let len = signed.len() as u64;
                Some(
                    self.charge(1u64.saturating_add(len))
                        .and_then(|()| self.heap.array("[B", ArrData::B(signed)).map(Some)),
                )
            }
            ("toCharsString", "()Ljava/lang/String;") => {
                let hex = bytes_to_lower_hex(bytes);
                Some(self.charge(1).and_then(|()| self.alloc_str(&hex).map(Some)))
            }
            ("toChars", "()[C") => {
                let hex = bytes_to_lower_hex(bytes);
                let chars: Vec<u16> = hex.encode_utf16().collect();
                let len = chars.len() as u64;
                Some(
                    self.charge(1u64.saturating_add(len))
                        .and_then(|()| self.heap.array("[C", ArrData::C(chars)).map(Some)),
                )
            }
            _ => None,
        }
    }

    pub(super) fn try_shared_prefs_call(
        &mut self,
        pref_name: &str,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("getAll", "()Ljava/util/Map;") => {
                let file = pref_name.to_owned();
                Some(self.charge(1).and_then(|()| self.all_preferences(&file)))
            }
            ("edit", "()Landroid/content/SharedPreferences$Editor;") => {
                let pname = pref_name.to_owned();
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj(
                        "Landroid/content/SharedPreferences$Editor;",
                        AndroidObj::SharedPrefsEditor {
                            name: pname,
                            pending: BTreeMap::new(),
                            clear: false,
                        },
                    )
                    .map(Some)
                }))
            }
            ("contains", "(Ljava/lang/String;)Z") => {
                let key_arg = args.get(1)?.clone();
                let pname = pref_name.to_owned();
                Some((|| {
                    self.charge(1)?;
                    let Some(key) = self.read_str_opt(&key_arg)? else {
                        return Ok(Some(EvalValue::boolean(false)));
                    };
                    let exists = self
                        .sandbox
                        .as_ref()
                        .and_then(|sb| sb.android.prefs.get(&pname))
                        .is_some_and(|m| m.contains_key(&key));
                    Ok(Some(EvalValue::boolean(exists)))
                })())
            }
            ("getString", "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;") => {
                let key_arg = args.get(1)?.clone();
                let def_arg = args.get(2)?.clone();
                let pname = pref_name.to_owned();
                Some((|| {
                    self.charge(1)?;
                    let Some(key) = self.read_str_opt(&key_arg)? else {
                        return Ok(Some(def_arg));
                    };
                    let val = self
                        .sandbox
                        .as_ref()
                        .and_then(|sb| sb.android.prefs.get(&pname))
                        .and_then(|m| m.get(&key))
                        .cloned();
                    match val {
                        Some(PrefValue::String(s)) => self.alloc_str(&s).map(Some),
                        None => Ok(Some(def_arg)),
                        Some(_) => self.throw_runtime(
                            "Ljava/lang/ClassCastException;",
                            Some("SharedPreferences value is not String"),
                            "ClassCastException",
                        ),
                    }
                })())
            }
            ("getInt", "(Ljava/lang/String;I)I") => {
                let key_arg = args.get(1)?.clone();
                let def_arg = args.get(2)?.clone();
                let pname = pref_name.to_owned();
                Some((|| {
                    self.charge(1)?;
                    let Some(key) = self.read_str_opt(&key_arg)? else {
                        return Ok(Some(def_arg));
                    };
                    let val = self
                        .sandbox
                        .as_ref()
                        .and_then(|sb| sb.android.prefs.get(&pname))
                        .and_then(|m| m.get(&key))
                        .cloned();
                    match val {
                        Some(PrefValue::Int(n)) => Ok(Some(EvalValue::I32(n))),
                        None => Ok(Some(def_arg)),
                        Some(_) => self.throw_runtime(
                            "Ljava/lang/ClassCastException;",
                            Some("SharedPreferences value is not Integer"),
                            "ClassCastException",
                        ),
                    }
                })())
            }
            ("getLong", "(Ljava/lang/String;J)J") => {
                let key_arg = args.get(1)?.clone();
                let def_arg = args.get(2)?.clone();
                let pname = pref_name.to_owned();
                Some((|| {
                    self.charge(1)?;
                    let Some(key) = self.read_str_opt(&key_arg)? else {
                        return Ok(Some(def_arg));
                    };
                    let val = self
                        .sandbox
                        .as_ref()
                        .and_then(|sb| sb.android.prefs.get(&pname))
                        .and_then(|m| m.get(&key))
                        .cloned();
                    match val {
                        Some(PrefValue::Long(n)) => Ok(Some(EvalValue::I64(n))),
                        None => Ok(Some(def_arg)),
                        Some(_) => self.throw_runtime(
                            "Ljava/lang/ClassCastException;",
                            Some("SharedPreferences value is not Long"),
                            "ClassCastException",
                        ),
                    }
                })())
            }
            ("getFloat", "(Ljava/lang/String;F)F") => {
                let key_arg = args.get(1)?.clone();
                let def_arg = args.get(2)?.clone();
                let pname = pref_name.to_owned();
                Some((|| {
                    self.charge(1)?;
                    let Some(key) = self.read_str_opt(&key_arg)? else {
                        return Ok(Some(def_arg));
                    };
                    let val = self
                        .sandbox
                        .as_ref()
                        .and_then(|sb| sb.android.prefs.get(&pname))
                        .and_then(|m| m.get(&key))
                        .cloned();
                    match val {
                        Some(PrefValue::Float(bits)) => Ok(Some(EvalValue::I32(bits as i32))),
                        None => Ok(Some(def_arg)),
                        Some(_) => self.throw_runtime(
                            "Ljava/lang/ClassCastException;",
                            Some("SharedPreferences value is not Float"),
                            "ClassCastException",
                        ),
                    }
                })())
            }
            ("getBoolean", "(Ljava/lang/String;Z)Z") => {
                let key_arg = args.get(1)?.clone();
                let def_arg = args.get(2)?.clone();
                let pname = pref_name.to_owned();
                Some((|| {
                    self.charge(1)?;
                    let Some(key) = self.read_str_opt(&key_arg)? else {
                        return Ok(Some(def_arg));
                    };
                    let val = self
                        .sandbox
                        .as_ref()
                        .and_then(|sb| sb.android.prefs.get(&pname))
                        .and_then(|m| m.get(&key))
                        .cloned();
                    match val {
                        Some(PrefValue::Bool(b)) => Ok(Some(EvalValue::boolean(b))),
                        None => Ok(Some(def_arg)),
                        Some(_) => self.throw_runtime(
                            "Ljava/lang/ClassCastException;",
                            Some("SharedPreferences value is not Boolean"),
                            "ClassCastException",
                        ),
                    }
                })())
            }
            _ => None,
        }
    }

    pub(super) fn try_shared_prefs_editor_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        let recv = EvalValue::Ref(recv_id);
        match (name, desc) {
            (
                "putString",
                "(Ljava/lang/String;Ljava/lang/String;)Landroid/content/SharedPreferences$Editor;",
            ) => {
                let key_arg = args.get(1)?.clone();
                let val_arg = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if let Some(key) = self.read_str_opt(&key_arg)? {
                        let val = self.read_str_opt(&val_arg)?.map(PrefValue::String);
                        if let Some(AndroidObj::SharedPrefsEditor { pending, .. }) = self
                            .sandbox
                            .as_mut()
                            .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                        {
                            pending.insert(key, val);
                        }
                    }
                    Ok(Some(recv))
                })())
            }
            ("putInt", "(Ljava/lang/String;I)Landroid/content/SharedPreferences$Editor;") => {
                let key_arg = args.get(1)?.clone();
                let val_arg = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let EvalValue::I32(n) = val_arg else {
                        return refuse(Reason::Unmodelled, "Editor.putInt value");
                    };
                    if let Some(key) = self.read_str_opt(&key_arg)? {
                        if let Some(AndroidObj::SharedPrefsEditor { pending, .. }) = self
                            .sandbox
                            .as_mut()
                            .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                        {
                            pending.insert(key, Some(PrefValue::Int(n)));
                        }
                    }
                    Ok(Some(recv))
                })())
            }
            ("putLong", "(Ljava/lang/String;J)Landroid/content/SharedPreferences$Editor;") => {
                let key_arg = args.get(1)?.clone();
                let val_arg = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let EvalValue::I64(n) = val_arg else {
                        return refuse(Reason::Unmodelled, "Editor.putLong value");
                    };
                    if let Some(key) = self.read_str_opt(&key_arg)? {
                        if let Some(AndroidObj::SharedPrefsEditor { pending, .. }) = self
                            .sandbox
                            .as_mut()
                            .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                        {
                            pending.insert(key, Some(PrefValue::Long(n)));
                        }
                    }
                    Ok(Some(recv))
                })())
            }
            ("putFloat", "(Ljava/lang/String;F)Landroid/content/SharedPreferences$Editor;") => {
                let key_arg = args.get(1)?.clone();
                let val_arg = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let EvalValue::I32(bits) = val_arg else {
                        return refuse(Reason::Unmodelled, "Editor.putFloat value");
                    };
                    if let Some(key) = self.read_str_opt(&key_arg)? {
                        if let Some(AndroidObj::SharedPrefsEditor { pending, .. }) = self
                            .sandbox
                            .as_mut()
                            .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                        {
                            pending.insert(key, Some(PrefValue::Float(bits as u32)));
                        }
                    }
                    Ok(Some(recv))
                })())
            }
            ("putBoolean", "(Ljava/lang/String;Z)Landroid/content/SharedPreferences$Editor;") => {
                let key_arg = args.get(1)?.clone();
                let val_arg = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let EvalValue::I32(b) = val_arg else {
                        return refuse(Reason::Unmodelled, "Editor.putBoolean value");
                    };
                    if let Some(key) = self.read_str_opt(&key_arg)? {
                        if let Some(AndroidObj::SharedPrefsEditor { pending, .. }) = self
                            .sandbox
                            .as_mut()
                            .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                        {
                            pending.insert(key, Some(PrefValue::Bool(b != 0)));
                        }
                    }
                    Ok(Some(recv))
                })())
            }
            ("remove", "(Ljava/lang/String;)Landroid/content/SharedPreferences$Editor;") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if let Some(key) = self.read_str_opt(&key_arg)? {
                        if let Some(AndroidObj::SharedPrefsEditor { pending, .. }) = self
                            .sandbox
                            .as_mut()
                            .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                        {
                            pending.insert(key, None);
                        }
                    }
                    Ok(Some(recv))
                })())
            }
            ("clear", "()Landroid/content/SharedPreferences$Editor;") => Some((|| {
                self.charge(1)?;
                if let Some(AndroidObj::SharedPrefsEditor { clear, .. }) = self
                    .sandbox
                    .as_mut()
                    .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                {
                    *clear = true;
                }
                Ok(Some(recv))
            })()),
            ("commit", "()Z") => Some((|| {
                self.charge(1)?;
                self.flush_prefs_editor(recv_id);
                Ok(Some(EvalValue::boolean(true)))
            })()),
            ("apply", "()V") => Some((|| {
                self.charge(1)?;
                self.flush_prefs_editor(recv_id);
                Ok(None)
            })()),
            _ => None,
        }
    }

    pub(super) fn flush_prefs_editor(&mut self, recv_id: ObjId) {
        let Some(sb) = &mut self.sandbox else {
            return;
        };
        let Some(AndroidObj::SharedPrefsEditor {
            name,
            pending,
            clear,
        }) = sb.android.objects.get_mut(&recv_id)
        else {
            return;
        };
        let target_name = name.clone();
        let do_clear = *clear;
        *clear = false;
        let ops = std::mem::take(pending);
        let entry = sb.android.prefs.entry(target_name).or_default();
        if do_clear {
            entry.clear();
        }
        for (k, v) in ops {
            match v {
                Some(pv) => {
                    entry.insert(k, pv);
                }
                None => {
                    entry.remove(&k);
                }
            }
        }
    }

    /// Resolves `jdk::ranges::RANGES` device-range getters (and `ViewConfiguration` user-setting
    /// timeout getters) to concrete `DeviceProfile`-backed AOSP values in `EvalMode::Sandbox`.
    pub(super) fn try_sandbox_device_range_call(
        &mut self,
        class: &str,
        name: &str,
        desc: &str,
    ) -> Option<EvalResult<Option<EvalValue>>> {
        let device = self.policy.sandbox.device;
        let val: EvalValue = match (class, name, desc) {
            (
                "Landroid/view/ViewConfiguration;",
                "getLongPressTimeout" | "getKeyRepeatTimeout",
                "()I",
            ) => EvalValue::I32(400),
            ("Landroid/view/ViewConfiguration;", "getKeyRepeatDelay", "()I") => EvalValue::I32(50),
            _ => {
                let row = crate::jdk::ranges::lookup(class, name, desc)?;
                let concrete: i64 = match (row.class, row.name) {
                    ("Landroid/os/Process;", "getElapsedCpuTime") => 120,
                    ("Landroid/os/Process;", "getThreadPriority") => 0,
                    ("Landroid/os/SystemClock;", "currentThreadTimeMillis") => 42,
                    ("Landroid/view/KeyEvent;", "getMaxKeyCode") => {
                        if device.sdk_int() >= 34 {
                            316
                        } else {
                            288
                        }
                    }
                    (
                        "Landroid/view/ViewConfiguration;",
                        "getDoubleTapTimeout" | "getScrollDefaultDelay",
                    ) => 300,
                    ("Landroid/view/ViewConfiguration;", "getEdgeSlop" | "getFadingEdgeLength") => {
                        12
                    }
                    (
                        "Landroid/view/ViewConfiguration;",
                        "getGlobalActionKeyTimeout" | "getJumpTapTimeout",
                    ) => 500,
                    ("Landroid/view/ViewConfiguration;", "getMaximumDrawingCacheSize") => {
                        480 * 800 * 4
                    }
                    ("Landroid/view/ViewConfiguration;", "getMaximumFlingVelocity") => 8_000,
                    ("Landroid/view/ViewConfiguration;", "getMinimumFlingVelocity") => 50,
                    ("Landroid/view/ViewConfiguration;", "getPressedStateDuration") => 64,
                    ("Landroid/view/ViewConfiguration;", "getScrollBarFadeDuration") => 250,
                    ("Landroid/view/ViewConfiguration;", "getScrollBarSize") => 4,
                    ("Landroid/view/ViewConfiguration;", "getTapTimeout") => 100,
                    ("Landroid/view/ViewConfiguration;", "getTouchSlop") => 8,
                    ("Landroid/view/ViewConfiguration;", "getWindowTouchSlop") => 16,
                    ("Landroid/view/ViewConfiguration;", "getZoomControlsTimeout") => 3_000,
                    _ => row.lo,
                };
                let clamped = concrete.clamp(row.lo, row.hi);
                if row.is_wide() {
                    EvalValue::I64(clamped)
                } else {
                    EvalValue::I32(clamped as i32)
                }
            }
        };
        Some(self.charge(1).map(|()| Some(val)))
    }

    // =========================================================================
    // SystemProperties lookup (synced with DeviceProfile)
    // =========================================================================

    pub(super) fn lookup_system_property(&self, key: &str) -> Option<String> {
        let policy = &self.policy.sandbox;
        match policy.properties.get(key) {
            Some(set) => Some(set.clone()).filter(|v| !v.is_empty()),
            None => policy.device.system_property(key),
        }
    }

    /// What `getprop [key [default]]` prints; nothing for any other command.
    pub(super) fn getprop_output(&self, cmd: &[String]) -> String {
        let mut words = cmd.iter().map(String::as_str);
        let program = words.next().unwrap_or_default();
        if program.rsplit('/').next() != Some("getprop") {
            return String::new();
        }
        if let Some(key) = words.next() {
            let value = self.lookup_system_property(key);
            let default = words.next().unwrap_or_default();
            return format!("{}\n", value.as_deref().unwrap_or(default));
        }
        let device = self.policy.sandbox.device.system_properties();
        let mut all: BTreeMap<String, String> =
            device.into_iter().map(|(k, v)| (k.to_owned(), v)).collect();
        all.extend(self.policy.sandbox.properties.clone());
        all.retain(|_, value| !value.is_empty());
        let line = |(key, value): (&String, &String)| format!("[{key}]: [{value}]\n");
        all.iter().map(line).collect()
    }

    pub(crate) fn byte_order_singleton(&mut self, little_endian: bool) -> EvalResult<EvalValue> {
        let key = if little_endian {
            "order:le"
        } else {
            "order:be"
        };
        self.singleton(key, |ev| {
            ev.alloc_native(crate::registry::builtins::make_native(
                crate::registry::builtins::ByteOrderObj { little_endian },
            ))
        })
    }
}

/// The `System.getProperty` values ART's `System.initUnchangeableSystemProperties` and the
/// zygote set for an arm64 app process of package `pkg` (`None` for an unset key).
fn android_system_property(key: &str, pkg: &str, device: DeviceProfile) -> Option<String> {
    let v = match key {
        "java.io.tmpdir" => return Some(format!("/data/user/0/{pkg}/cache")),
        "user.home" | "user.name" | "java.specification.vendor" | "java.vm.vendor.url" => "",
        "user.dir" | "java.home" | "file.separator" => "/",
        "path.separator" => ":",
        "line.separator" => "\n",
        "file.encoding" | "sun.jnu.encoding" | "native.encoding" => "UTF-8",
        "java.vm.name" => "Dalvik",
        "java.vm.vendor" | "java.vendor" => "The Android Project",
        "java.vm.version" => "2.1.0",
        "java.vm.specification.version" | "java.specification.version" => "0.9",
        "java.version" => "0",
        "java.class.version" => "50.0",
        "java.class.path" => ".",
        "java.library.path" => "/system/lib64:/system_ext/lib64",
        "java.vendor.url" => "http://www.android.com/",
        "os.name" => "Linux",
        "os.arch" => "aarch64",
        "os.version" => device.kernel_release(),
        "http.agent" => return Some(device.http_agent()),
        "user.locale" => device.locale(),
        "android.icu.library.version" => "72.1",
        _ => return None,
    };
    Some(v.to_owned())
}
