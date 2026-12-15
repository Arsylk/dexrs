//! `Context`, `PackageManager`, `Signature`, `SharedPreferences`, `Build`, `SystemProperties`,
//! and `DeviceRange` sandbox models.

use super::{
    AndroidObj, ArrData, BTreeMap, EvalResult, EvalValue, Evaluator, MissingEnvKind, Obj, ObjId,
    PrefValue, Rc, Reason, Refusal, bytes_to_lower_hex, decode_hex_bytes, make_app_info,
    parse_android_prop_bool, parse_android_prop_i32, parse_android_prop_i64, refuse,
    system_service_class, uri_percent_decode, uri_percent_encode,
};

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
        if self.in_jni_bridge {
            return refuse(Reason::Unmodelled, "nested native library load re-entry");
        }
        let Some(bridge) = self.jni_bridge.take() else {
            self.record_missing_env(
                MissingEnvKind::NativeMethod,
                class,
                method_name,
                desc,
                format!("native library `{lib_name}` load requires a JniBridgeHost"),
            );
            return refuse(Reason::Unmodelled, "native library load without JNI bridge");
        };
        self.in_jni_bridge = true;
        let res = bridge.load_library(&lib_name, is_path, self);
        self.in_jni_bridge = false;
        self.jni_bridge = Some(bridge);
        res?;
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
        match (class, name, desc) {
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
                None
            }
            (
                "Ljava/nio/ByteBuffer;",
                "allocate" | "allocateDirect",
                "(I)Ljava/nio/ByteBuffer;",
            ) => {
                let cap = args.first()?.clone();
                let direct = name == "allocateDirect";
                Some(self.nio_byte_buffer_allocate(&cap, direct))
            }
            ("Landroid/os/Build;", "getSerial", "()Ljava/lang/String;") => Some(
                self.charge(1)
                    .and_then(|()| self.alloc_str("unknown").map(Some)),
            ),
            ("Landroid/os/Build;", "getRadioVersion", "()Ljava/lang/String;") => Some(
                self.charge(1)
                    .and_then(|()| self.alloc_str("1.0").map(Some)),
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
            ("Landroid/os/Process;", "myPid" | "myTid", "()I") => {
                Some(self.charge(1).map(|()| Some(EvalValue::I32(10_001))))
            }
            ("Landroid/os/Process;", "myUid", "()I") => {
                Some(self.charge(1).map(|()| Some(EvalValue::I32(10_123))))
            }
            ("Landroid/os/UserHandle;", "myUserId", "()I") => {
                Some(self.charge(1).map(|()| Some(EvalValue::I32(0))))
            }
            ("Landroid/os/UserHandle;", "getUserId", "(I)I") => {
                let arg = args.first()?.clone();
                Some((|| {
                    self.charge(1)?;
                    match arg {
                        EvalValue::I32(uid) => {
                            let user_id = if uid >= 0 { uid / 100_000 } else { 0 };
                            Ok(Some(EvalValue::I32(user_id)))
                        }
                        EvalValue::Opaque(_) => {
                            refuse(Reason::Opaque, "UserHandle.getUserId opaque uid")
                        }
                        _ => refuse(Reason::Unmodelled, "UserHandle.getUserId argument"),
                    }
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
            ("Ljava/lang/System;", "currentTimeMillis", "()J") => Some((|| {
                self.charge(1)?;
                let ms = self.sandbox.as_mut().map_or(
                    crate::sandbox::INITIAL_VIRTUAL_CLOCK_MS,
                    crate::sandbox::SandboxState::next_wall_ms,
                );
                Ok(Some(EvalValue::I64(ms)))
            })()),
            ("Ljava/lang/System;", "nanoTime", "()J") => Some((|| {
                self.charge(1)?;
                let ns = self.sandbox.as_mut().map_or(
                    crate::sandbox::INITIAL_VIRTUAL_CLOCK_MS.saturating_mul(1_000_000),
                    crate::sandbox::SandboxState::next_nano_time,
                );
                Ok(Some(EvalValue::I64(ns)))
            })()),
            (
                "Landroid/os/SystemClock;",
                "elapsedRealtime" | "uptimeMillis" | "currentThreadTimeMillis",
                "()J",
            ) => Some((|| {
                self.charge(1)?;
                let ms = self.sandbox.as_mut().map_or(
                    crate::sandbox::INITIAL_VIRTUAL_UPTIME_MS,
                    crate::sandbox::SandboxState::next_uptime_ms,
                );
                Ok(Some(EvalValue::I64(ms)))
            })()),
            ("Landroid/os/SystemClock;", "sleep", "(J)V") => {
                let ms = args.first()?.as_i64().unwrap_or(0);
                Some((|| {
                    self.charge(1)?;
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
                    if let Some(sb) = &mut self.sandbox {
                        sb.advance_clock_ms(ms.saturating_add(i64::from(ns > 0)));
                    }
                    Ok(None)
                })())
            }
            ("Landroid/os/Looper;", "getMainLooper" | "myLooper", "()Landroid/os/Looper;") => {
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj("Landroid/os/Looper;", AndroidObj::Looper)
                        .map(Some)
                }))
            }
            ("Landroid/os/Looper;", "prepare" | "loop", "()V") => {
                Some(self.charge(1).map(|()| None))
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
            ("Ljava/nio/file/Files;", "readAllBytes", "(Ljava/nio/file/Path;)[B") => {
                let path_arg = args.first()?.clone();
                Some(self.handle_files_read_all_bytes(&path_arg))
            }
            (
                "Ljava/nio/file/Files;",
                "exists",
                "(Ljava/nio/file/Path;[Ljava/nio/file/LinkOption;)Z",
            ) => {
                let path_arg = args.first()?.clone();
                Some((|| {
                    self.charge(1)?;
                    let Some(p) = self.read_nio_path_arg(&path_arg)? else {
                        return self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            Some("Files.exists(null)"),
                            "Files.exists(null)",
                        );
                    };
                    let ok = self.is_virtual_apk_path(&p)
                        || self.sandbox.as_ref().is_some_and(|sb| sb.vfs.exists(&p));
                    Ok(Some(EvalValue::boolean(ok)))
                })())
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
            ("Ljava/util/Arrays;", "sort", "([Ljava/lang/Object;)V") => {
                let arr_arg = args.first()?.clone();
                self.try_sandbox_arrays_sort_objects(&arr_arg)
            }
            ("Ljava/util/Arrays;", "asList", "([Ljava/lang/Object;)Ljava/util/List;") => {
                let arr_arg = args.first()?.clone();
                Some(self.handle_arrays_as_list(&arr_arg))
            }
            ("Ljava/util/Collections;", _, _) => self.try_collections_static_call(name, desc, args),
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

    pub(super) fn handle_android_exception_init(
        &mut self,
        class: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let Some(EvalValue::Ref(id)) = args.first() else {
            return refuse(Reason::Unmodelled, "exception init receiver");
        };
        let message = match desc {
            "()V" => None,
            "(Ljava/lang/String;)V" => args
                .get(1)
                .map(|v| self.read_str_opt(v))
                .transpose()?
                .flatten()
                .map(String::into_boxed_str),
            _ => return refuse(Reason::Unmodelled, "android exception constructor"),
        };
        let stack = self.capture_stack();
        if let Some(slot) = self.heap.get_mut(*id) {
            *slot = Obj::Exception {
                class: Box::from(class),
                message,
                message_known: true,
                cause: None,
                stack,
            };
            Ok(None)
        } else {
            refuse(Reason::Unmodelled, "dangling exception receiver")
        }
    }

    pub(super) fn try_context_call(
        &mut self,
        class: &str,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        let recv = args.first()?.clone();
        match (name, desc) {
            ("<init>", "()V" | "(Landroid/content/Context;)V") | ("onCreate", "()V") => {
                Some(self.charge(1).map(|()| None))
            }
            ("attachBaseContext", "(Landroid/content/Context;)V") => {
                let base = args.get(1).cloned();
                Some((|| {
                    self.charge(1)?;
                    if let (EvalValue::Ref(id), Some(b)) = (&recv, base) {
                        let stored = if b.is_null() { EvalValue::Null } else { b };
                        self.put_packer_obj_field(*id, "mBase", stored)?;
                    }
                    Ok(None)
                })())
            }
            ("getPackageName", "()Ljava/lang/String;") => {
                let has_apk_ctx = self.sandbox.as_ref().is_some_and(|s| s.apk_ctx.is_some());
                let pkg = self
                    .sandbox
                    .as_ref()
                    .and_then(|s| s.apk_ctx)
                    .and_then(|c| c.package_name())
                    .map(str::to_owned);
                Some((|| {
                    self.charge(1)?;
                    if let Some(p) = pkg {
                        self.alloc_str(&p).map(Some)
                    } else if has_apk_ctx {
                        self.record_missing_env(
                            MissingEnvKind::Method,
                            class,
                            name,
                            desc,
                            "APK context has no package_name",
                        );
                        refuse(Reason::Unmodelled, "APK context has no package_name")
                    } else {
                        self.alloc_str("com.example.app").map(Some)
                    }
                })())
            }
            ("getApplicationContext", "()Landroid/content/Context;") => {
                Some(self.charge(1).map(|()| Some(recv)))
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
                Ok(Some(recv))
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
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj("Landroid/content/res/Resources;", AndroidObj::Resources)
                        .map(Some)
                }))
            }
            ("getAssets", "()Landroid/content/res/AssetManager;") => {
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj(
                        "Landroid/content/res/AssetManager;",
                        AndroidObj::AssetManager,
                    )
                    .map(Some)
                }))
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
                let info = make_app_info(&self.effective_package_name());
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj("Landroid/content/pm/ApplicationInfo;", info)
                        .map(Some)
                }))
            }
            ("getPackageCodePath" | "getPackageResourcePath", "()Ljava/lang/String;") => {
                let path = format!("/data/app/{}/base.apk", self.effective_package_name());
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
            ("getString", "(I)Ljava/lang/String;") => Some(self.handle_get_string_res(args)),
            _ => self.try_packer_context_call(name, desc, args),
        }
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
            Some(bytes) => self.wrap_sandbox_input_stream(bytes).map(Some),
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
            ("getClass", "()Ljava/lang/Class;") => {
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
            AndroidObj::File(path) => self.try_file_call(path, name, desc),
            AndroidObj::Path(path) => self.try_nio_path_call(path, name, desc),
            AndroidObj::ArrayList(_) => self.try_array_list_call(recv_id, name, desc, args),
            AndroidObj::ListIter { .. } => self.try_list_iter_call(recv_id, name, desc),
            AndroidObj::HashMap { .. } => self
                .try_hash_map_call(recv_id, name, desc, args)
                .or_else(|| self.try_array_map_extra_call(recv_id, name, desc, args)),
            AndroidObj::HashSet { .. } => self.try_hash_set_call(recv_id, name, desc, args),
            AndroidObj::MapEntry { .. } => self.try_map_entry_call(recv_id, name, desc, args),
            AndroidObj::CollectionIter { .. } => self.try_collection_iter_call(recv_id, name, desc),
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
            AndroidObj::ByteArrayOutputStream { .. } => {
                self.try_byte_array_output_stream_call(recv_id, name, desc, args)
            }
            AndroidObj::ZipFile { .. } => self.try_zip_file_call(recv_id, name, desc, args),
            AndroidObj::NioByteBuffer { .. } => {
                self.try_nio_byte_buffer_call(recv_id, name, desc, args)
            }
            AndroidObj::ZipInputStream { .. } => {
                self.try_zip_input_stream_call(recv_id, name, desc, args)
            }
            AndroidObj::ZipEntry {
                name: ename,
                size,
                is_dir,
            } => self.try_zip_entry_call(ename, *size, *is_dir, name, desc),
            AndroidObj::ClassLoader { captured_dex, .. } => {
                self.try_classloader_call(recv_id, *captured_dex, name, desc, args)
            }
            AndroidObj::DexFile { .. } => self.try_dex_file_call(recv_id, name, desc, args),
            AndroidObj::StringEnumeration { .. } => {
                self.try_string_enumeration_call(recv_id, name, desc)
            }
            AndroidObj::ActivityThread => self.try_activity_thread_call(name, desc),
            AndroidObj::Context => self.try_context_call(class, name, desc, args),
            AndroidObj::Thread { .. } => self.try_thread_call(recv_id, name, desc, args),
            AndroidObj::Handler => self.try_handler_call(recv_id, name, desc, args),
            AndroidObj::Looper => self.try_looper_call(name, desc),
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
                    let info = make_app_info(&req_pkg);
                    self.alloc_android_obj("Landroid/content/pm/ApplicationInfo;", info)
                        .map(Some)
                })())
            }
            ("getInstallerPackageName", "(Ljava/lang/String;)Ljava/lang/String;") => Some(
                self.charge(1)
                    .and_then(|()| self.alloc_str("com.android.vending").map(Some)),
            ),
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
        let uptime_ms = self
            .sandbox
            .as_ref()
            .map_or(1_234_567i64, |sb| sb.uptime_ms.max(1));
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
                    ("Landroid/os/Process;", "myPid" | "myTid") => 10_001,
                    ("Landroid/os/SystemClock;", "currentThreadTimeMillis") => 42,
                    ("Landroid/os/SystemClock;", "elapsedRealtime" | "uptimeMillis") => uptime_ms,
                    ("Landroid/os/SystemClock;", "elapsedRealtimeNanos") => {
                        uptime_ms.saturating_mul(1_000_000)
                    }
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

    pub(super) fn fis_read_into(
        &mut self,
        recv_id: ObjId,
        buf_arg: &EvalValue,
        off_opt: Option<i32>,
        len_opt: Option<i32>,
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let total = match self.heap.array_of(buf_arg)? {
            Some(arr) => match &arr.data {
                ArrData::B(b) => b.len(),
                _ => return refuse(Reason::Unmodelled, "FileInputStream.read expected byte[]"),
            },
            None => {
                return self.throw_runtime(
                    "Ljava/lang/NullPointerException;",
                    None,
                    "FileInputStream.read(null)",
                );
            }
        };
        let (start, want) = match (off_opt, len_opt) {
            (None, None) => (0, total),
            (Some(off), Some(len)) => {
                if off < 0 || len < 0 {
                    return self.throw_runtime(
                        "Ljava/lang/IndexOutOfBoundsException;",
                        None,
                        "negative offset or length",
                    );
                }
                let s = off as usize;
                let l = len as usize;
                if s.checked_add(l).is_none_or(|e| e > total) {
                    return self.throw_runtime(
                        "Ljava/lang/IndexOutOfBoundsException;",
                        None,
                        "range out of bounds",
                    );
                }
                (s, l)
            }
            _ => return refuse(Reason::Unmodelled, "FileInputStream.read range"),
        };
        let (data, pos, closed) = match self.android_obj_by_id(recv_id) {
            Some(AndroidObj::FileInputStream { data, pos, closed }) => {
                (Rc::clone(data), *pos, *closed)
            }
            _ => return refuse(Reason::Unmodelled, "not a FileInputStream"),
        };
        if closed {
            return self.throw_runtime(
                "Ljava/io/IOException;",
                Some("Stream closed"),
                "FileInputStream closed",
            );
        }
        if want == 0 {
            return Ok(Some(EvalValue::I32(0)));
        }
        let rem = data.len().saturating_sub(pos);
        if rem == 0 {
            return Ok(Some(EvalValue::I32(-1)));
        }
        let n = want.min(rem);
        self.charge(n as u64)?;
        let src = data
            .get(pos..pos + n)
            .ok_or(Refusal::new(Reason::Unmodelled, "FileInputStream slice"))?;
        let arr_mut = self.heap.array_mut(buf_arg)?;
        let ArrData::B(dst) = &mut arr_mut.data else {
            return refuse(Reason::Unmodelled, "FileInputStream.read expected byte[]");
        };
        if let Some(dst_slice) = dst.get_mut(start..start + n) {
            for (d, &s) in dst_slice.iter_mut().zip(src) {
                *d = s as i8;
            }
        }
        if let Some(AndroidObj::FileInputStream { pos: p, .. }) = self
            .sandbox
            .as_mut()
            .and_then(|sb| sb.android.objects.get_mut(&recv_id))
        {
            *p += n;
        }
        Ok(Some(EvalValue::I32(n as i32)))
    }

    // =========================================================================
    // SystemProperties lookup (synced with DeviceProfile)
    // =========================================================================

    pub(super) fn lookup_system_property(&self, key: &str) -> Option<String> {
        let device = self.policy.sandbox.device;
        let val: &str = match key {
            "ro.product.model" | "ro.product.system.model" => device.model(),
            "ro.product.brand" | "ro.product.system.brand" => device.brand(),
            "ro.product.manufacturer" | "ro.product.system.manufacturer" => device.manufacturer(),
            "ro.product.device" | "ro.product.system.device" => device.device(),
            "ro.product.name" | "ro.product.system.name" => device.product(),
            "ro.build.fingerprint" | "ro.system.build.fingerprint" => device.fingerprint(),
            "ro.build.id" => device.build_id(),
            "ro.build.display.id" => device.display(),
            "ro.build.version.release" => device.android_release(),
            "ro.build.version.sdk" => return Some(device.sdk_int().to_string()),
            "ro.build.tags" => "release-keys",
            "ro.build.type" => "user",
            "ro.debuggable" | "ro.kernel.qemu" => "0",
            "ro.secure" => "1",
            "ro.hardware" => device.hardware(),
            "ro.board.platform" | "ro.product.board" => device.board(),
            "ro.product.cpu.abi" => device
                .supported_abis()
                .first()
                .copied()
                .unwrap_or("arm64-v8a"),
            "ro.product.cpu.abilist" => return Some(device.supported_abis().join(",")),
            _ => return None,
        };
        Some(val.to_owned())
    }
}
