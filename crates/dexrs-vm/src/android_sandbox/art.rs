//! ART `ClassLoader`/`DexPathList`/`DexFile`, `ActivityThread`, `Thread`/`Handler`/`Looper`,
//! deterministic `Random`, and framework reflection.

use super::{
    AndroidObj, ArrData, BTreeSet, BoxKind, EvalArtifactKind, EvalResult, EvalValue, Evaluator,
    InvokeKind, MAX_DEX_FILE_ENTRIES, MissingEnvKind, Obj, ObjId, Rc, Reason, Refusal,
    classify_dynamic_payload, descriptor_to_binary_name, is_constructible_android_class,
    is_context_class, is_known_sandbox_class, is_reference, jdk, jdk_member_is_static,
    parse_dex_class_binary_names, refuse, sandbox_builtin_method_sig, vfs,
};

impl Evaluator<'_, '_> {
    pub(super) fn handle_unseeded_random_init(
        &mut self,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let Some(EvalValue::Ref(id)) = args.first() else {
            return refuse(Reason::Unmodelled, "Random.<init>()V receiver");
        };
        let seq = if let Some(sb) = &mut self.sandbox {
            let n = sb.android.next_random_seed;
            sb.android.next_random_seed = n.wrapping_add(1);
            n
        } else {
            0
        };
        let seed = 0x5A17_0000_0000_0001u64 ^ seq.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let state = crate::jdk::random::scramble(seed as i64);
        match self.heap.get_mut(*id) {
            Some(slot @ Obj::Uninit(_)) => {
                *slot = Obj::Random(state);
                Ok(None)
            }
            Some(Obj::Random(s)) => {
                *s = state;
                Ok(None)
            }
            _ => refuse(Reason::Unmodelled, "Random.<init>()V target"),
        }
    }

    // =========================================================================
    // Dynamic Stage-2 DEX / JAR Capture (ClassLoaders & DexFile)
    // =========================================================================

    pub(super) fn extract_byte_buffer_bytes(
        &mut self,
        v: &EvalValue,
    ) -> EvalResult<Option<Vec<u8>>> {
        if v.is_null() {
            return Ok(None);
        }
        let EvalValue::Ref(id) = v else {
            return refuse(Reason::Unmodelled, "expected ByteBuffer");
        };
        if let Some(out) = self.nio_byte_buffer_remaining_bytes(*id) {
            self.charge(out.len() as u64)?;
            return Ok(Some(out));
        }
        match self.heap.get(*id).cloned() {
            Some(Obj::ByteBuffer { array }) => match self.heap.get(array) {
                Some(Obj::Array(arr)) => match &arr.data {
                    ArrData::B(bytes) => {
                        let out: Vec<u8> = bytes.iter().map(|&b| b as u8).collect();
                        self.charge(out.len() as u64)?;
                        Ok(Some(out))
                    }
                    _ => refuse(Reason::Unmodelled, "ByteBuffer backing array not byte[]"),
                },
                _ => refuse(Reason::Unmodelled, "dangling ByteBuffer backing array"),
            },
            Some(Obj::Remote { .. }) => refuse(
                Reason::Unmodelled,
                "remote ByteBuffer extraction is not supported by JdkSession whitelist",
            ),
            _ => refuse(Reason::Unmodelled, "expected ByteBuffer"),
        }
    }

    pub(super) fn handle_in_memory_dex_classloader_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args.first().cloned().ok_or(Refusal::new(
            Reason::Unmodelled,
            "InMemoryDexClassLoader.<init> receiver",
        ))?;
        let mut paths = Vec::new();
        let parent_arg = match desc {
            "(Ljava/nio/ByteBuffer;Ljava/lang/ClassLoader;)V" => {
                let buf_arg = args.get(1).cloned().ok_or(Refusal::new(
                    Reason::Unmodelled,
                    "InMemoryDexClassLoader buffer",
                ))?;
                let Some(bytes) = self.extract_byte_buffer_bytes(&buf_arg)? else {
                    return self.throw_runtime(
                        "Ljava/lang/NullPointerException;",
                        None,
                        "InMemoryDexClassLoader(null)",
                    );
                };
                let label = self.record_in_memory_dex(bytes);
                paths.push(label);
                args.get(2).cloned()
            }
            "([Ljava/nio/ByteBuffer;Ljava/lang/ClassLoader;)V"
            | "([Ljava/nio/ByteBuffer;Ljava/lang/String;Ljava/lang/ClassLoader;)V" => {
                let arr_arg = args.get(1).cloned().ok_or(Refusal::new(
                    Reason::Unmodelled,
                    "InMemoryDexClassLoader buffers",
                ))?;
                let items = match self.heap.array_of(&arr_arg)? {
                    Some(arr) => match &arr.data {
                        ArrData::L(v) => v.clone(),
                        _ => {
                            return refuse(
                                Reason::Unmodelled,
                                "InMemoryDexClassLoader expected ByteBuffer[]",
                            );
                        }
                    },
                    None => {
                        return self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            None,
                            "InMemoryDexClassLoader(null)",
                        );
                    }
                };
                self.charge(items.len() as u64)?;
                for item in &items {
                    if let Some(bytes) = self.extract_byte_buffer_bytes(item)? {
                        let label = self.record_in_memory_dex(bytes);
                        paths.push(label);
                    }
                }
                args.last().cloned()
            }
            _ => return refuse(Reason::Unmodelled, "InMemoryDexClassLoader constructor"),
        };
        self.init_android_obj(
            &recv,
            "Ldalvik/system/InMemoryDexClassLoader;",
            AndroidObj::ClassLoader {
                captured_dex: !paths.is_empty(),
            },
        )?;
        if let EvalValue::Ref(cl_id) = recv {
            if let Some(sb) = &mut self.sandbox {
                sb.android.classloader_dex_paths.insert(cl_id, paths);
                if let Some(EvalValue::Ref(pid)) = parent_arg {
                    sb.android.classloader_parents.insert(cl_id, pid);
                }
            }
        }
        Ok(None)
    }

    pub(super) fn record_in_memory_dex(&mut self, bytes: Vec<u8>) -> String {
        let Some(sb) = &mut self.sandbox else {
            return "in-memory-dex-0.dex".to_owned();
        };
        let idx = sb.android.next_in_memory_dex_idx;
        sb.android.next_in_memory_dex_idx = idx.saturating_add(1);
        let label = format!("in-memory-dex-{idx}.dex");
        if let Some(classes) = parse_dex_class_binary_names(&bytes) {
            sb.android
                .in_memory_dex_classes
                .insert(label.clone(), Rc::from(classes));
        }
        sb.vfs
            .record_artifact(EvalArtifactKind::DynamicDex, label.clone(), bytes);
        label
    }

    pub(super) fn capture_vfs_dex_path(
        &mut self,
        dex_path: &str,
    ) -> EvalResult<(bool, Vec<String>)> {
        let mut captured = false;
        let mut paths = Vec::new();
        let mut seen = BTreeSet::new();
        for seg in dex_path.split(':') {
            self.charge(1)?;
            let trimmed = seg.trim();
            if trimmed.is_empty() {
                continue;
            }
            let norm = self.resolve_vfs_path(trimmed);
            if !seen.insert(norm.clone()) {
                continue;
            }
            paths.push(norm.clone());
            let maybe_rc = self.sandbox.as_ref().and_then(|sb| sb.vfs.read_rc(&norm));
            if let Some(rc_bytes) = maybe_rc {
                self.charge(1u64.saturating_add(rc_bytes.len() as u64))?;
                let bytes = rc_bytes.to_vec();
                let kind = classify_dynamic_payload(&norm, &bytes);
                if let Some(sb) = &mut self.sandbox {
                    sb.vfs.record_artifact(kind, norm, bytes);
                }
                captured = true;
            }
        }
        Ok((captured, paths))
    }

    pub(super) fn handle_path_dex_classloader_init(
        &mut self,
        class: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args.first().cloned().ok_or(Refusal::new(
            Reason::Unmodelled,
            "DexClassLoader.<init> receiver",
        ))?;
        let ok_sig = match class {
            "Ldalvik/system/DexClassLoader;" => {
                desc == "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/ClassLoader;)V"
            }
            "Ldalvik/system/PathClassLoader;" => matches!(
                desc,
                "(Ljava/lang/String;Ljava/lang/ClassLoader;)V"
                    | "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/ClassLoader;)V"
            ),
            "Ldalvik/system/BaseDexClassLoader;" => matches!(
                desc,
                "(Ljava/lang/String;Ljava/io/File;Ljava/lang/String;Ljava/lang/ClassLoader;)V"
            ),
            _ => false,
        };
        if !ok_sig {
            return refuse(Reason::Unmodelled, "ClassLoader constructor");
        }
        let path_arg = args.get(1).cloned().ok_or(Refusal::new(
            Reason::Unmodelled,
            "ClassLoader dexPath argument",
        ))?;
        let dex_path = self.read_str_req(&path_arg, "DexClassLoader(null)")?;
        let (captured_dex, paths) = self.capture_vfs_dex_path(&dex_path)?;
        let parent_arg = args.last().cloned();
        self.init_android_obj(&recv, class, AndroidObj::ClassLoader { captured_dex })?;
        if let EvalValue::Ref(cl_id) = recv {
            if let Some(sb) = &mut self.sandbox {
                sb.android.classloader_dex_paths.insert(cl_id, paths);
                if let Some(EvalValue::Ref(pid)) = parent_arg {
                    sb.android.classloader_parents.insert(cl_id, pid);
                }
            }
        }
        Ok(None)
    }

    pub(super) fn next_dex_cookie(&mut self) -> Vec<i64> {
        let idx = if let Some(sb) = &mut self.sandbox {
            sb.android.next_dex_cookie = sb.android.next_dex_cookie.saturating_add(1);
            sb.android.next_dex_cookie
        } else {
            1
        };
        let base = 0x7000_0000_i64.saturating_add(idx.saturating_mul(0x1000));
        vec![0, base]
    }

    /// Enumerates all primary program classes in sorted deterministic order as Java binary names
    /// (`Lpkg/Cls;` -> `"pkg.Cls"`), capped at `MAX_DEX_FILE_ENTRIES`.
    pub(super) fn program_class_binary_names(&mut self) -> EvalResult<Rc<[String]>> {
        let p = self.cx.program;
        let syms = p.symbols();
        let mut names = BTreeSet::new();
        for cd in p.classes() {
            if p.role(cd.dex) != dexrs_model::Role::Primary {
                continue;
            }
            if let Some(bin) = descriptor_to_binary_name(syms.type_desc(cd.ty)) {
                names.insert(bin);
                if names.len() >= MAX_DEX_FILE_ENTRIES {
                    break;
                }
            }
        }
        self.charge(1u64.saturating_add(names.len() as u64))?;
        Ok(Rc::from(names.into_iter().collect::<Vec<_>>()))
    }

    pub(super) fn dex_classes_for_path(&mut self, norm_path: &str) -> EvalResult<Rc<[String]>> {
        if let Some(cached) = self
            .sandbox
            .as_ref()
            .and_then(|sb| sb.android.in_memory_dex_classes.get(norm_path))
            .cloned()
        {
            return Ok(cached);
        }
        let vfs_bytes = self
            .sandbox
            .as_ref()
            .and_then(|sb| sb.vfs.read_rc(norm_path));
        if let Some(bytes) = vfs_bytes {
            if bytes.starts_with(b"dex\n") {
                if let Some(names) = parse_dex_class_binary_names(&bytes) {
                    self.charge(1u64.saturating_add(names.len() as u64))?;
                    return Ok(Rc::from(names));
                }
            } else if bytes.starts_with(b"PK\x03\x04") {
                if let Ok(entries) = vfs::read_zip_entries(&bytes) {
                    if let Some(dex_entry) = entries.iter().find(|e| e.name == "classes.dex") {
                        let max_bytes = vfs::MAX_ZIP_ENTRY_BYTES
                            .min(self.fuel.remaining().min(usize::MAX as u64) as usize);
                        if let Ok(dex_bytes) =
                            vfs::read_zip_entry_info(&bytes, dex_entry, max_bytes)
                        {
                            if let Some(names) = parse_dex_class_binary_names(&dex_bytes) {
                                self.charge(1u64.saturating_add(names.len() as u64))?;
                                return Ok(Rc::from(names));
                            }
                        }
                    }
                }
            }
            if norm_path == self.virtual_apk_path() {
                return self.program_class_binary_names();
            }
            return Ok(Rc::from(Vec::<String>::new()));
        }
        if norm_path == self.virtual_apk_path() {
            return self.program_class_binary_names();
        }
        Ok(Rc::from(Vec::<String>::new()))
    }

    /// Lazily materializes and caches a live ART `DexPathList` -> `DexPathList$Element[]` ->
    /// `DexFile` object graph for `ClassLoader` `cl_id`.
    pub(super) fn get_or_materialize_dex_path_list(
        &mut self,
        cl_id: ObjId,
    ) -> EvalResult<EvalValue> {
        self.charge(1)?;
        if let Some(existing) = self
            .sandbox
            .as_ref()
            .and_then(|sb| sb.android.classloader_path_lists.get(&cl_id).copied())
        {
            return Ok(EvalValue::Ref(existing));
        }
        let paths = self
            .sandbox
            .as_ref()
            .and_then(|sb| sb.android.classloader_dex_paths.get(&cl_id).cloned())
            .filter(|p| !p.is_empty())
            .unwrap_or_else(|| vec![self.virtual_apk_path()]);
        let mut elements = Vec::with_capacity(paths.len());
        for dex_path in paths {
            self.charge(1)?;
            let classes = self.dex_classes_for_path(&dex_path)?;
            let cookie = self.next_dex_cookie();
            let df_val = self.alloc_android_obj(
                "Ldalvik/system/DexFile;",
                AndroidObj::DexFile {
                    path: dex_path.clone(),
                    closed: false,
                    classes,
                    cookie,
                },
            )?;
            let EvalValue::Ref(df_id) = df_val else {
                return refuse(Reason::Unmodelled, "DexFile allocation");
            };
            let elem_val = self.alloc_android_obj(
                "Ldalvik/system/DexPathList$Element;",
                AndroidObj::DexPathElement {
                    dex_file: df_id,
                    path: dex_path,
                },
            )?;
            let EvalValue::Ref(elem_id) = elem_val else {
                return refuse(Reason::Unmodelled, "DexPathList$Element allocation");
            };
            elements.push(elem_id);
        }
        let pl_val = self.alloc_android_obj(
            "Ldalvik/system/DexPathList;",
            AndroidObj::DexPathList { elements },
        )?;
        if let EvalValue::Ref(pl_id) = pl_val {
            if let Some(sb) = &mut self.sandbox {
                sb.android.classloader_path_lists.insert(cl_id, pl_id);
            }
        }
        Ok(pl_val)
    }

    /// `DexPathList.nativeLibraryDirectories` / `systemNativeLibraryDirectories`: a cached
    /// mutable `ArrayList<File>` (app lib dir, or `/system/lib64` + `/system_ext/lib64`), so
    /// packers that prepend their own extraction directory see the change.
    pub(super) fn dex_path_list_native_dirs(
        &mut self,
        pl_id: ObjId,
        system: bool,
    ) -> EvalResult<EvalValue> {
        self.charge(1)?;
        let key = if system {
            "systemNativeLibraryDirectories"
        } else {
            "nativeLibraryDirectories"
        };
        if let Some(v) = self
            .sandbox
            .as_ref()
            .and_then(|sb| sb.android.packer.obj_fields.get(&(pl_id, key.to_owned())))
            .cloned()
        {
            return Ok(v);
        }
        let dirs = self.dex_path_list_dir_strings(system);
        let mut items = Vec::with_capacity(dirs.len());
        for d in dirs {
            items.push(self.alloc_android_obj("Ljava/io/File;", AndroidObj::File(d))?);
        }
        let list = self.alloc_android_obj("Ljava/util/ArrayList;", AndroidObj::ArrayList(items))?;
        self.put_packer_obj_field(pl_id, key, list.clone())?;
        Ok(list)
    }

    /// `DexPathList.nativeLibraryPathElements`: one `NativeLibraryElement` per app then system
    /// native library directory, cached like `nativeLibraryDirectories`.
    pub(super) fn dex_path_list_native_elements(&mut self, pl_id: ObjId) -> EvalResult<EvalValue> {
        const KEY: &str = "nativeLibraryPathElements";
        self.charge(1)?;
        if let Some(v) = self
            .sandbox
            .as_ref()
            .and_then(|sb| sb.android.packer.obj_fields.get(&(pl_id, KEY.to_owned())))
            .cloned()
        {
            return Ok(v);
        }
        let mut dirs = self.dex_path_list_dir_strings(false);
        dirs.extend(self.dex_path_list_dir_strings(true));
        let mut items = Vec::with_capacity(dirs.len());
        for d in dirs {
            items.push(self.alloc_android_obj(
                "Ldalvik/system/DexPathList$NativeLibraryElement;",
                AndroidObj::NativeLibraryElement {
                    path: d,
                    zip_dir: None,
                },
            )?);
        }
        let arr = self.heap.array(
            "[Ldalvik/system/DexPathList$NativeLibraryElement;",
            ArrData::L(items),
        )?;
        self.put_packer_obj_field(pl_id, KEY, arr.clone())?;
        Ok(arr)
    }

    fn dex_path_list_dir_strings(&self, system: bool) -> Vec<String> {
        if system {
            vec!["/system/lib64".to_owned(), "/system_ext/lib64".to_owned()]
        } else {
            let pkg = self.effective_package_name();
            vec![format!("/data/app/{pkg}/lib/arm64")]
        }
    }

    /// `super(parent)` / `super()` from a program `ClassLoader` subclass (such as a packer's
    /// custom stage-2 loader): the object stays a program instance whose overrides dispatch
    /// normally; only the parent link (`getParent()`, the `parent` field) is recorded.
    /// `ClassLoader()` takes the app class loader as parent, as `getSystemClassLoader()` does.
    pub(super) fn handle_program_class_loader_super_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let Some(EvalValue::Ref(id)) = args.first().cloned() else {
            return refuse(Reason::Unmodelled, "ClassLoader.<init> receiver");
        };
        if !matches!(self.heap.get(id), Some(Obj::Scratch(_))) {
            // `ClassLoader` is abstract: only a subclass reaches here.
            return refuse(Reason::Unmodelled, "ClassLoader.<init> on a non-subclass");
        }
        let parent = if desc == "()V" {
            self.current_app_class_loader()?
        } else {
            args.get(1).cloned().unwrap_or(EvalValue::Null)
        };
        if let Some(sb) = &mut self.sandbox {
            match parent {
                EvalValue::Ref(pid) => {
                    sb.android.classloader_parents.insert(id, pid);
                }
                _ => {
                    sb.android.classloader_parents.remove(&id);
                }
            }
        }
        Ok(None)
    }

    pub(super) fn handle_dex_file_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args
            .first()
            .cloned()
            .ok_or(Refusal::new(Reason::Unmodelled, "DexFile.<init> receiver"))?;
        if !matches!(desc, "(Ljava/lang/String;)V" | "(Ljava/io/File;)V") {
            return refuse(Reason::Unmodelled, "DexFile constructor");
        }
        let path_arg = args
            .get(1)
            .cloned()
            .ok_or(Refusal::new(Reason::Unmodelled, "DexFile.<init> path"))?;
        let raw_path = self.read_path_arg(&path_arg, "DexFile(null)")?;
        let norm = self.resolve_vfs_path(&raw_path);
        let (captured, _) = self.capture_vfs_dex_path(&norm)?;
        if !captured && !self.is_virtual_apk_path(&norm) {
            return self.throw_runtime(
                "Ljava/io/IOException;",
                Some(&norm),
                "DexFile source not found",
            );
        }
        let classes = self.dex_classes_for_path(&norm)?;
        let cookie = self.next_dex_cookie();
        self.init_android_obj(
            &recv,
            "Ldalvik/system/DexFile;",
            AndroidObj::DexFile {
                path: norm,
                closed: false,
                classes,
                cookie,
            },
        )?;
        Ok(None)
    }

    pub(super) fn handle_dex_file_load_dex(
        &mut self,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let src_arg = args
            .first()
            .cloned()
            .ok_or(Refusal::new(Reason::Unmodelled, "DexFile.loadDex arg"))?;
        let src_path = self.read_str_req(&src_arg, "DexFile.loadDex(null)")?;
        let norm = self.resolve_vfs_path(&src_path);
        let (captured, _) = self.capture_vfs_dex_path(&norm)?;
        if !captured && !self.is_virtual_apk_path(&norm) {
            return self.throw_runtime(
                "Ljava/io/IOException;",
                Some(&norm),
                "DexFile.loadDex source not found",
            );
        }
        let classes = self.dex_classes_for_path(&norm)?;
        let cookie = self.next_dex_cookie();
        self.alloc_android_obj(
            "Ldalvik/system/DexFile;",
            AndroidObj::DexFile {
                path: norm,
                closed: false,
                classes,
                cookie,
            },
        )
        .map(Some)
    }

    pub(super) fn resolve_class_by_binary_name(
        &mut self,
        binary_name: &str,
        captured_dex: bool,
        initialize: bool,
    ) -> EvalResult<Option<EvalValue>> {
        if binary_name.is_empty() || binary_name.contains('/') {
            return self.throw_runtime(
                "Ljava/lang/ClassNotFoundException;",
                Some(binary_name),
                "ClassNotFoundException",
            );
        }
        let desc = if binary_name.starts_with('[') {
            binary_name.replace('.', "/")
        } else {
            format!("L{};", binary_name.replace('.', "/"))
        };
        let p = self.cx.program;
        let stage2_ty = p
            .symbols()
            .lookup_type(&desc)
            .filter(|&ty| self.is_stage2_class(ty));
        // A re-loaded stage-2 class is visible only through the dynamic loader that captured it.
        let in_program = p.symbols().lookup_type(&desc).is_some_and(|ty| {
            (self.is_program_class(ty) || p.class_decl(ty).is_some())
                && (captured_dex || !self.is_stage2_class(ty))
        });
        let in_framework = p.framework().and_then(|f| f.find(&desc)).is_some();
        if in_program
            || in_framework
            || is_known_sandbox_class(&desc)
            || jdk::class_api(&desc).is_some()
        {
            if let Some(ty) = p.symbols().lookup_type(&desc) {
                if initialize {
                    self.note_init(ty);
                    if self.is_program_class(ty) {
                        self.ensure_clinit(ty)?;
                    }
                }
            }
            return Ok(Some(EvalValue::Class(Rc::from(desc))));
        }
        if captured_dex && stage2_ty.is_none() {
            // Every payload a dynamic loader holds has a known class list and none defines the
            // class: ART's `BaseDexClassLoader.findClass` throws `ClassNotFoundException`.
            if let Some(false) = self.captured_payloads_define(binary_name)? {
                return self.throw_runtime(
                    "Ljava/lang/ClassNotFoundException;",
                    Some(binary_name),
                    "ClassNotFoundException (not in any captured stage-2 payload)",
                );
            }
            self.record_missing_env(
                MissingEnvKind::Method,
                &desc,
                "loadClass",
                "(Ljava/lang/String;)Ljava/lang/Class;",
                format!("stage-2 dynamic DEX class {binary_name} (captured in artifacts)"),
            );
            return refuse(
                Reason::Unmodelled,
                "stage-2 dynamic DEX class (captured in artifacts)",
            );
        }
        self.throw_runtime(
            "Ljava/lang/ClassNotFoundException;",
            Some(binary_name),
            "ClassNotFoundException",
        )
    }

    /// Whether any captured dynamic-loader payload defines `binary_name`: `Some(true)` or
    /// `Some(false)` when every non-APK payload path bound to a dynamic `ClassLoader` has a
    /// parsed class list, `None` when one of them is unknown (unparsable or not captured).
    pub(super) fn captured_payloads_define(
        &mut self,
        binary_name: &str,
    ) -> EvalResult<Option<bool>> {
        let apk = self.virtual_apk_path();
        let paths: Vec<String> = self
            .sandbox
            .as_ref()
            .map(|sb| {
                sb.android
                    .classloader_dex_paths
                    .values()
                    .flatten()
                    .filter(|p| **p != apk)
                    .cloned()
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect()
            })
            .unwrap_or_default();
        if paths.is_empty() {
            return Ok(None);
        }
        for path in paths {
            self.charge(1)?;
            let classes = self.dex_classes_for_path(&path)?;
            if classes.is_empty() {
                return Ok(None);
            }
            if classes.iter().any(|c| c == binary_name) {
                return Ok(Some(true));
            }
        }
        Ok(Some(false))
    }

    /// Whether a captured stage-2 payload (bound to a dynamic `ClassLoader`) defines
    /// `binary_name` (`false` when unknown).
    pub(crate) fn captured_payload_defines(&mut self, binary_name: &str) -> EvalResult<bool> {
        Ok(self.captured_payloads_define(binary_name)? == Some(true))
    }

    pub(super) fn handle_class_for_name_3(
        &mut self,
        name_arg: &EvalValue,
        init_arg: &EvalValue,
        loader_arg: Option<&EvalValue>,
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let binary_name = self.read_str_req(name_arg, "Class.forName(null)")?;
        let initialize = match init_arg {
            EvalValue::I32(b) => *b != 0,
            EvalValue::Opaque(_) => {
                return refuse(Reason::Opaque, "opaque Class.forName initialize flag");
            }
            _ => return refuse(Reason::Unmodelled, "Class.forName initialize flag"),
        };
        let captured_dex = loader_arg.is_some_and(|l| {
            matches!(
                self.android_obj(l),
                Some(AndroidObj::ClassLoader {
                    captured_dex: true,
                    ..
                })
            )
        });
        let out = self.resolve_class_by_binary_name(&binary_name, captured_dex, initialize)?;
        if let (true, Some(EvalValue::Ref(loader))) = (captured_dex, loader_arg) {
            self.note_stage2_defining_loader(out.as_ref(), *loader);
        }
        Ok(out)
    }

    /// Records `loader` as the defining loader of `class` when it is a re-loaded stage-2 class
    /// that no loader defined yet (ART defines a class once, in the first loader that finds it).
    fn note_stage2_defining_loader(&mut self, class: Option<&EvalValue>, loader: ObjId) {
        let Some(EvalValue::Class(desc)) = class else {
            return;
        };
        let Some(label) = self.stage2_payload_label(desc) else {
            return;
        };
        if let Some(sb) = &mut self.sandbox {
            sb.android
                .stage2_defining_loaders
                .entry(label)
                .or_insert(loader);
        }
    }

    /// The DEX entry label of the re-loaded stage-2 payload defining class `desc`, if any.
    pub(super) fn stage2_payload_label(&self, desc: &str) -> Option<String> {
        let p = self.cx.program;
        let ty = p.symbols().lookup_type(desc)?;
        if !self.is_stage2_class(ty) {
            return None;
        }
        p.class(ty)
            .and_then(|c| p.dex_info(c.dex))
            .map(|i| i.name.to_string())
    }

    pub(super) fn try_classloader_call(
        &mut self,
        recv_id: ObjId,
        captured_dex: bool,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            (
                "loadClass" | "findClass",
                "(Ljava/lang/String;)Ljava/lang/Class;" | "(Ljava/lang/String;Z)Ljava/lang/Class;",
            ) => {
                let cls_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let bin = self.read_str_req(&cls_arg, "ClassLoader.loadClass(null)")?;
                    // ART: BaseDexClassLoader -> DexFile.defineClassNative maps names through
                    // DotToDescriptor, so slash-separated names resolve too (Class.forName does
                    // not accept them).
                    let bin = if bin.starts_with('[') {
                        bin
                    } else {
                        bin.replace('/', ".")
                    };
                    let out = self.resolve_class_by_binary_name(&bin, captured_dex, false)?;
                    if captured_dex {
                        self.note_stage2_defining_loader(out.as_ref(), recv_id);
                    }
                    Ok(out)
                })())
            }
            // Nothing a sandbox loader defined is cached as "loaded" yet: ART answers `null` until
            // its own `defineClass`/`findClass` ran, and callers then fall back to `findClass`
            // or the parent.
            ("findLoadedClass", "(Ljava/lang/String;)Ljava/lang/Class;") => {
                Some(self.charge(1).map(|()| Some(EvalValue::Null)))
            }
            // `BaseDexClassLoader.findLibrary`: the app's extracted `lib<name>.so` when the APK ships
            // it for the emulated ABI, `null` otherwise (as ART does when no directory holds it).
            ("findLibrary", "(Ljava/lang/String;)Ljava/lang/String;") => {
                let lib_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let Some(lib) = self.read_str_opt(&lib_arg)? else {
                        return Ok(Some(EvalValue::Null));
                    };
                    let file = format!("lib{lib}.so");
                    let ships = self
                        .sandbox
                        .as_ref()
                        .and_then(|sb| sb.apk_ctx)
                        .is_some_and(|ctx| ctx.list_native_libs().contains(&file));
                    if !ships {
                        return Ok(Some(EvalValue::Null));
                    }
                    let pkg = self.effective_package_name();
                    self.alloc_str(&format!("/data/app/{pkg}/lib/arm64/{file}"))
                        .map(Some)
                })())
            }
            // `ClassLoader.getResource`: a `jar:file:<apk>!/<name>` URL for an APK entry the app
            // loader can see (BaseDexClassLoader -> DexPathList.findResource), `null` otherwise
            // (absolute filesystem paths are not resource names).
            ("getResource", "(Ljava/lang/String;)Ljava/net/URL;") => {
                let res_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let Some(raw) = self.read_str_opt(&res_arg)? else {
                        return Ok(Some(EvalValue::Null));
                    };
                    // `ClassLoader` names are absolute; a leading `/` names nothing.
                    if raw.starts_with('/') {
                        return Ok(Some(EvalValue::Null));
                    }
                    self.resource_url(&raw, None)
                })())
            }
            ("getResourceAsStream", "(Ljava/lang/String;)Ljava/io/InputStream;") => {
                let res_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let raw =
                        self.read_str_req(&res_arg, "ClassLoader.getResourceAsStream(null)")?;
                    self.open_resource_stream(&raw, None)
                })())
            }
            ("getParent", "()Ljava/lang/ClassLoader;") => Some((|| {
                self.charge(1)?;
                let parent = self
                    .sandbox
                    .as_ref()
                    .and_then(|sb| sb.android.classloader_parents.get(&recv_id).copied())
                    .map_or(EvalValue::Null, EvalValue::Ref);
                Ok(Some(parent))
            })()),
            _ => None,
        }
    }

    pub(super) fn try_dex_file_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("getName", "()Ljava/lang/String;") => Some((|| {
                self.charge(1)?;
                let path = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::DexFile { path, .. }) => path.clone(),
                    _ => return refuse(Reason::Unmodelled, "not a DexFile"),
                };
                self.alloc_str(&path).map(Some)
            })()),
            ("entries", "()Ljava/util/Enumeration;") => Some((|| {
                self.charge(1)?;
                let classes = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::DexFile {
                        classes, closed, ..
                    }) => {
                        if *closed {
                            return self.throw_runtime(
                                "Ljava/lang/IllegalStateException;",
                                Some("DexFile closed"),
                                "DexFile closed",
                            );
                        }
                        Rc::clone(classes)
                    }
                    _ => return refuse(Reason::Unmodelled, "not a DexFile"),
                };
                self.alloc_android_obj(
                    "Ljava/util/Enumeration;",
                    AndroidObj::StringEnumeration {
                        items: classes,
                        idx: 0,
                    },
                )
                .map(Some)
            })()),
            ("close", "()V") => Some((|| {
                self.charge(1)?;
                if let Some(AndroidObj::DexFile { closed, .. }) = self
                    .sandbox
                    .as_mut()
                    .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                {
                    *closed = true;
                }
                Ok(None)
            })()),
            ("loadClass", "(Ljava/lang/String;Ljava/lang/ClassLoader;)Ljava/lang/Class;") => {
                let cls_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let raw = self.read_str_req(&cls_arg, "DexFile.loadClass(null)")?;
                    let bin = raw.replace('/', ".");
                    let captured_dex = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::DexFile { path, .. }) => *path != self.virtual_apk_path(),
                        _ => true,
                    };
                    self.resolve_class_by_binary_name(&bin, captured_dex, false)
                })())
            }
            _ => None,
        }
    }

    pub(super) fn try_string_enumeration_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("hasMoreElements", "()Z") => Some((|| {
                self.charge(1)?;
                let has_more = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::StringEnumeration { items, idx }) => *idx < items.len(),
                    _ => false,
                };
                Ok(Some(EvalValue::boolean(has_more)))
            })()),
            ("nextElement", "()Ljava/lang/Object;") => Some((|| {
                self.charge(1)?;
                let next_item = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::StringEnumeration { items, idx }) => items.get(*idx).cloned(),
                    _ => None,
                };
                match next_item {
                    Some(text) => {
                        if let Some(AndroidObj::StringEnumeration { idx, .. }) =
                            self.android_obj_by_id_mut(recv_id)
                        {
                            *idx += 1;
                        }
                        self.alloc_str(&text).map(Some)
                    }
                    None => self.throw_runtime(
                        "Ljava/util/NoSuchElementException;",
                        Some("enumeration exhausted"),
                        "Enumeration.nextElement",
                    ),
                }
            })()),
            _ => None,
        }
    }

    pub(super) fn try_activity_thread_call(
        &mut self,
        name: &str,
        desc: &str,
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            (
                "getApplication" | "getInitialApplication" | "currentApplication",
                "()Landroid/app/Application;",
            ) => Some((|| {
                self.charge(1)?;
                self.current_initial_application().map(Some)
            })()),
            ("currentPackageName" | "getProcessName", "()Ljava/lang/String;") => {
                let pkg = self.effective_package_name();
                Some(self.charge(1).and_then(|()| self.alloc_str(&pkg).map(Some)))
            }
            ("getPackageManager", "()Landroid/content/pm/IPackageManager;") => Some((|| {
                self.charge(1)?;
                self.current_ipackage_manager().map(Some)
            })(
            )),
            _ => self.try_packer_activity_thread_call(name, desc),
        }
    }

    /// The APK entry names a resource lookup tries, as `Class.getResource*` resolves them:
    /// `/a/b` is absolute, `a/b` is relative to the owner class's package.
    fn resource_candidates(raw: &str, owner_class_desc: Option<&str>) -> Vec<String> {
        if let Some(stripped) = raw.strip_prefix('/') {
            vec![stripped.to_owned()]
        } else if let Some(owner) = owner_class_desc {
            let pkg_dir = owner
                .strip_prefix('L')
                .and_then(|s| s.strip_suffix(';'))
                .and_then(|s| s.rsplit_once('/').map(|(p, _)| p));
            match pkg_dir {
                Some(dir) if !dir.is_empty() => vec![format!("{dir}/{raw}"), raw.to_owned()],
                _ => vec![raw.to_owned()],
            }
        } else {
            vec![raw.to_owned()]
        }
    }

    /// `Class.getResource` / `ClassLoader.getResource`: a `jar:file:<apk>!/<entry>` URL for an
    /// APK entry the app loader (`DexPathList.findResource`) sees, `null` otherwise.
    pub(crate) fn resource_url(
        &mut self,
        raw: &str,
        owner_class_desc: Option<&str>,
    ) -> EvalResult<Option<EvalValue>> {
        for cand in Self::resource_candidates(raw, owner_class_desc) {
            self.charge(1)?;
            if cand.is_empty() {
                continue;
            }
            let present = self
                .sandbox
                .as_ref()
                .and_then(|sb| sb.apk_ctx)
                .and_then(|ctx| ctx.apk_entry_size(&cand))
                .is_some();
            if present {
                let url = format!("jar:file:{}!/{cand}", self.virtual_apk_path());
                return self
                    .alloc_android_obj("Ljava/net/URL;", AndroidObj::Url(url))
                    .map(Some);
            }
        }
        Ok(Some(EvalValue::Null))
    }

    /// Reads an APK entry (falling back to VFS) as a sandbox `InputStream` for
    /// `Class.getResourceAsStream` and `ClassLoader.getResourceAsStream`.
    pub(crate) fn open_resource_stream(
        &mut self,
        raw: &str,
        owner_class_desc: Option<&str>,
    ) -> EvalResult<Option<EvalValue>> {
        let candidates = Self::resource_candidates(raw, owner_class_desc);

        for cand in &candidates {
            if let Some(bytes) = self.read_apk_entry_bounded(cand)? {
                return self.wrap_sandbox_input_stream(bytes).map(Some);
            }
        }
        for cand in &candidates {
            let vfs_path = format!("/{cand}");
            let maybe_rc = self
                .sandbox
                .as_ref()
                .and_then(|sb| sb.vfs.read_rc(&vfs_path));
            if let Some(rc_bytes) = maybe_rc {
                self.charge(rc_bytes.len() as u64)?;
                return self.wrap_sandbox_input_stream(rc_bytes.to_vec()).map(Some);
            }
        }
        Ok(Some(EvalValue::Null))
    }

    // =========================================================================
    // Deterministic Inline Thread / Handler / Looper Execution
    // =========================================================================

    pub(super) fn next_thread_name(&mut self) -> String {
        let Some(sb) = &mut self.sandbox else {
            return "Thread-0".to_owned();
        };
        let idx = sb.android.next_thread_idx;
        sb.android.next_thread_idx = idx.saturating_add(1);
        format!("Thread-{idx}")
    }

    pub(super) fn handle_thread_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args
            .first()
            .cloned()
            .ok_or(Refusal::new(Reason::Unmodelled, "Thread.<init> receiver"))?;
        let (runnable, name) = match desc {
            "()V" => (None, self.next_thread_name()),
            "(Ljava/lang/Runnable;)V" => {
                let r = args.get(1).cloned().filter(|v| !v.is_null());
                (r, self.next_thread_name())
            }
            "(Ljava/lang/String;)V" => {
                let n = args
                    .get(1)
                    .cloned()
                    .ok_or(Refusal::new(Reason::Unmodelled, "Thread.<init> name"))?;
                let s = self.read_str_req(&n, "Thread(null)")?;
                (None, s)
            }
            "(Ljava/lang/Runnable;Ljava/lang/String;)V" => {
                let r = args.get(1).cloned().filter(|v| !v.is_null());
                let n = args
                    .get(2)
                    .cloned()
                    .ok_or(Refusal::new(Reason::Unmodelled, "Thread.<init> name"))?;
                let s = self.read_str_req(&n, "Thread(runnable, null)")?;
                (r, s)
            }
            _ => return refuse(Reason::Unmodelled, "Thread constructor"),
        };
        self.init_android_obj_preserving_subclass(
            &recv,
            "Ljava/lang/Thread;",
            AndroidObj::Thread {
                runnable,
                name,
                started: false,
            },
        )?;
        Ok(None)
    }

    pub(super) fn try_thread_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("getContextClassLoader", "()Ljava/lang/ClassLoader;") => Some(
                self.charge(1)
                    .and_then(|()| self.current_app_class_loader().map(Some)),
            ),
            ("setContextClassLoader", "(Ljava/lang/ClassLoader;)V") => {
                Some(self.charge(1).map(|()| None))
            }
            ("start", "()V") => Some((|| {
                self.charge(1)?;
                let already_started = matches!(
                    self.android_obj_by_id(recv_id),
                    Some(AndroidObj::Thread { started: true, .. })
                );
                if already_started {
                    return self.throw_runtime(
                        "Ljava/lang/IllegalThreadStateException;",
                        Some("Thread already started"),
                        "IllegalThreadStateException",
                    );
                }
                if let Some(AndroidObj::Thread { started, .. }) = self
                    .sandbox
                    .as_mut()
                    .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                {
                    *started = true;
                }
                // Java Thread.start() always invokes this.run(); invoke_runnable_inline runs
                // any program override of run() first and falls back to the wrapped Runnable
                // only when run() is not overridden.
                self.invoke_runnable_inline(&EvalValue::Ref(recv_id))?;
                Ok(None)
            })()),
            ("run", "()V") => Some((|| {
                self.charge(1)?;
                let runnable = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::Thread { runnable, .. }) => runnable.clone(),
                    _ => None,
                };
                if let Some(target) = runnable {
                    self.invoke_runnable_inline(&target)?;
                }
                Ok(None)
            })()),
            ("join", "()V" | "(J)V" | "(JI)V") => Some(self.charge(1).map(|()| None)),
            ("getName", "()Ljava/lang/String;") => Some((|| {
                self.charge(1)?;
                let tname = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::Thread { name, .. }) => name.clone(),
                    _ => "Thread-0".to_owned(),
                };
                self.alloc_str(&tname).map(Some)
            })()),
            ("setName", "(Ljava/lang/String;)V") => {
                let name_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let new_name = self.read_str_req(&name_arg, "Thread.setName(null)")?;
                    if let Some(AndroidObj::Thread { name, .. }) = self
                        .sandbox
                        .as_mut()
                        .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                    {
                        *name = new_name;
                    }
                    Ok(None)
                })())
            }
            ("isAlive", "()Z") => Some(self.charge(1).map(|()| Some(EvalValue::boolean(false)))),
            ("getId", "()J") => Some(self.charge(1).map(|()| Some(EvalValue::I64(1)))),
            _ => None,
        }
    }

    pub(super) fn handle_handler_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let recv = args
            .first()
            .cloned()
            .ok_or(Refusal::new(Reason::Unmodelled, "Handler.<init> receiver"))?;
        if !matches!(desc, "()V" | "(Landroid/os/Looper;)V") {
            return refuse(Reason::Unmodelled, "Handler constructor");
        }
        self.init_android_obj_preserving_subclass(
            &recv,
            "Landroid/os/Handler;",
            AndroidObj::Handler,
        )?;
        Ok(None)
    }

    pub(super) fn try_handler_call(
        &mut self,
        _recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("post" | "postAtFrontOfQueue", "(Ljava/lang/Runnable;)Z") => {
                let runnable = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if runnable.is_null() {
                        return self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            None,
                            "Handler.post(null)",
                        );
                    }
                    self.invoke_runnable_inline(&runnable)?;
                    Ok(Some(EvalValue::boolean(true)))
                })())
            }
            ("postDelayed" | "postAtTime", "(Ljava/lang/Runnable;J)Z") => {
                let runnable = args.get(1)?.clone();
                let delay_ms = args.get(2)?.as_i64().unwrap_or(0);
                Some((|| {
                    self.charge(1)?;
                    if runnable.is_null() {
                        return self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            None,
                            "Handler.postDelayed(null)",
                        );
                    }
                    if name == "postDelayed" && delay_ms > 0 {
                        if let Some(sb) = &mut self.sandbox {
                            sb.advance_clock_ms(delay_ms);
                        }
                    }
                    self.invoke_runnable_inline(&runnable)?;
                    Ok(Some(EvalValue::boolean(true)))
                })())
            }
            ("getLooper", "()Landroid/os/Looper;") => Some(self.charge(1).and_then(|()| {
                self.alloc_android_obj("Landroid/os/Looper;", AndroidObj::Looper)
                    .map(Some)
            })),
            _ => None,
        }
    }

    pub(super) fn try_looper_call(
        &mut self,
        name: &str,
        desc: &str,
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("getThread", "()Ljava/lang/Thread;") => Some(self.charge(1).and_then(|()| {
                let id = self.heap.alloc(Obj::Thread)?;
                Ok(Some(EvalValue::Ref(id)))
            })),
            _ => None,
        }
    }

    /// Synchronously executes `target.run()V` inside the sandbox call stack, enforcing
    /// `call_depth` and `fuel` bounds with zero OS threads.
    pub(super) fn invoke_runnable_inline(&mut self, target: &EvalValue) -> EvalResult<()> {
        if target.is_null() {
            return Ok(());
        }
        if self.depth() > self.policy.max_depth {
            return refuse(Reason::Depth, "inline runnable call depth");
        }
        let EvalValue::Ref(id) = target else {
            return refuse(Reason::Unmodelled, "non-object Runnable");
        };
        let class_desc = match self.heap.get(*id) {
            Some(Obj::Scratch(s)) => s.class.to_string(),
            _ => return Ok(()),
        };
        let is_prog = self
            .cx
            .program
            .symbols()
            .lookup_type(&class_desc)
            .is_some_and(|t| self.is_program_class(t));
        if is_prog {
            if let Ok((mid, _, is_interface)) =
                self.resolve_vm_program_method(&class_desc, "run", "()V", false, None, true)
            {
                let kind = if is_interface {
                    InvokeKind::Interface
                } else {
                    InvokeKind::Virtual
                };
                self.reflect_depth += 1;
                let res = self.invoke_inner(kind, mid, std::slice::from_ref(target));
                self.reflect_depth -= 1;
                res?;
                return Ok(());
            }
        }
        // If target is a Thread with a wrapped Runnable, execute that Runnable.
        let wrapped = match self.android_obj_by_id(*id) {
            Some(AndroidObj::Thread { runnable, .. }) => runnable.clone(),
            _ => None,
        };
        if let Some(inner) = wrapped {
            self.reflect_depth += 1;
            let res = self.invoke_runnable_inline(&inner);
            self.reflect_depth -= 1;
            res?;
        }
        Ok(())
    }

    // =========================================================================
    // Sandbox Reflective Framework Handles (Method / Constructor / Field)
    // =========================================================================

    pub(super) fn try_framework_reflect_call(
        &mut self,
        recv_id: ObjId,
        aobj: &AndroidObj,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        let reflect_cls = match aobj {
            AndroidObj::FrameworkMethod { .. } => "Ljava/lang/reflect/Method;",
            AndroidObj::FrameworkCtor { .. } => "Ljava/lang/reflect/Constructor;",
            AndroidObj::FrameworkField { .. } => "Ljava/lang/reflect/Field;",
            _ => return None,
        };
        let res = match (name, desc) {
            ("setAccessible", "(Z)V") => {
                let flag = args.get(1)?.as_i32()? != 0;
                (|| {
                    self.charge(1)?;
                    if let Some(
                        AndroidObj::FrameworkMethod { accessible, .. }
                        | AndroidObj::FrameworkCtor { accessible, .. }
                        | AndroidObj::FrameworkField { accessible, .. },
                    ) = self
                        .sandbox
                        .as_mut()
                        .and_then(|sb| sb.android.objects.get_mut(&recv_id))
                    {
                        *accessible = flag;
                    }
                    Ok(None)
                })()
            }
            ("isAccessible", "()Z") => {
                let acc = match aobj {
                    AndroidObj::FrameworkMethod { accessible, .. }
                    | AndroidObj::FrameworkCtor { accessible, .. }
                    | AndroidObj::FrameworkField { accessible, .. } => *accessible,
                    _ => false,
                };
                self.charge(1).map(|()| Some(EvalValue::boolean(acc)))
            }
            ("getName", "()Ljava/lang/String;") => {
                let mname = match aobj {
                    AndroidObj::FrameworkMethod { name, .. }
                    | AndroidObj::FrameworkField { name, .. } => name.clone(),
                    AndroidObj::FrameworkCtor { class, .. } => class
                        .strip_prefix('L')
                        .and_then(|s| s.strip_suffix(';'))
                        .map_or_else(|| class.clone(), |s| s.replace('/', ".")),
                    _ => return None,
                };
                self.charge(1)
                    .and_then(|()| self.alloc_str(&mname).map(Some))
            }
            ("getDeclaringClass", "()Ljava/lang/Class;") => {
                let cls = match aobj {
                    AndroidObj::FrameworkMethod { class, .. }
                    | AndroidObj::FrameworkCtor { class, .. }
                    | AndroidObj::FrameworkField { class, .. } => class.clone(),
                    _ => return None,
                };
                self.charge(1)
                    .map(|()| Some(EvalValue::Class(Rc::from(cls))))
            }
            ("getReturnType", "()Ljava/lang/Class;") => match aobj {
                AndroidObj::FrameworkMethod { desc: mdesc, .. } => {
                    let ret = mdesc
                        .rsplit_once(')')
                        .map_or("Ljava/lang/Object;", |(_, r)| r)
                        .to_owned();
                    self.charge(1)
                        .map(|()| Some(EvalValue::Class(Rc::from(ret))))
                }
                _ => return None,
            },
            ("getType", "()Ljava/lang/Class;") => match aobj {
                AndroidObj::FrameworkField { ty, .. } => {
                    let t = ty.clone();
                    self.charge(1).map(|()| Some(EvalValue::Class(Rc::from(t))))
                }
                _ => return None,
            },
            ("getParameterTypes" | "getParameterCount", _) => {
                let mdesc = match aobj {
                    AndroidObj::FrameworkMethod { desc: d, .. }
                    | AndroidObj::FrameworkCtor { desc: d, .. } => d.clone(),
                    _ => return None,
                };
                let is_count = name == "getParameterCount";
                (|| {
                    self.charge(1)?;
                    let (params, _) = dexrs_ir::split_method_descriptor(&mdesc)
                        .ok_or(Refusal::new(Reason::Unmodelled, "framework method desc"))?;
                    if is_count {
                        return Ok(Some(EvalValue::I32(params.len() as i32)));
                    }
                    let vals: Vec<EvalValue> = params
                        .into_iter()
                        .map(|p| EvalValue::Class(Rc::from(p)))
                        .collect();
                    self.heap
                        .array("[Ljava/lang/Class;", ArrData::L(vals))
                        .map(Some)
                })()
            }
            ("getModifiers", "()I") => {
                let is_static = match aobj {
                    AndroidObj::FrameworkMethod { is_static, .. }
                    | AndroidObj::FrameworkField { is_static, .. } => *is_static,
                    AndroidObj::FrameworkCtor { .. } => false,
                    _ => return None,
                };
                let bits = 0x0001 | if is_static { 0x0008 } else { 0 };
                self.charge(1).map(|()| Some(EvalValue::I32(bits)))
            }
            ("invoke", "(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;") => {
                let AndroidObj::FrameworkMethod {
                    class,
                    name: mname,
                    desc: mdesc,
                    is_static,
                    ..
                } = aobj.clone()
                else {
                    return None;
                };
                let recv = args.get(1)?.clone();
                let arg_arr = args.get(2)?.clone();
                self.sandbox_framework_method_invoke(
                    &class, &mname, &mdesc, is_static, &recv, &arg_arr,
                )
            }
            ("newInstance", "([Ljava/lang/Object;)Ljava/lang/Object;") => {
                let AndroidObj::FrameworkCtor {
                    class, desc: cdesc, ..
                } = aobj.clone()
                else {
                    return None;
                };
                let arg_arr = args.get(1)?.clone();
                self.sandbox_framework_ctor_new_instance(&class, &cdesc, &arg_arr)
            }
            (
                "get" | "getBoolean" | "getByte" | "getShort" | "getChar" | "getInt" | "getLong"
                | "getFloat" | "getDouble",
                _,
            ) => {
                let AndroidObj::FrameworkField {
                    class,
                    name: fname,
                    ty,
                    is_static,
                    ..
                } = aobj.clone()
                else {
                    return None;
                };
                let recv = args.get(1)?.clone();
                let which = name.to_owned();
                self.sandbox_framework_field_get(&which, &class, &fname, &ty, is_static, &recv)
            }
            (
                "set" | "setBoolean" | "setByte" | "setShort" | "setChar" | "setInt" | "setLong"
                | "setFloat" | "setDouble",
                _,
            ) => {
                let AndroidObj::FrameworkField {
                    class,
                    name: fname,
                    ty,
                    is_static,
                    ..
                } = aobj.clone()
                else {
                    return None;
                };
                let recv = args.get(1)?.clone();
                let val = args.get(2)?.clone();
                let which = name.to_owned();
                self.sandbox_framework_field_set(
                    &which,
                    (&class, &fname, &ty, is_static),
                    &recv,
                    &val,
                )
            }
            _ => return None,
        };
        Some(self.ensure_pending_exception(reflect_cls, name, res))
    }

    /// Infers `is_static` for a framework method `(class, name, desc)` from program `method_decl` /
    /// `framework_methods`, embedded framework metadata, `jdk::MEMBERS`, and built-in sandbox
    /// method signatures.
    pub(super) fn infer_framework_method_staticness(
        &self,
        class: &str,
        name: &str,
        desc: &str,
    ) -> Option<bool> {
        let p = self.cx.program;
        let syms = p.symbols();
        if let Some(ty) = syms.lookup_type(class) {
            if let (Some(name_id), Some(proto_id)) =
                (syms.lookup_string(name), syms.lookup_proto_desc(desc))
            {
                if let Some(mid) = syms.find_method(ty, name_id, proto_id) {
                    if let Some(decl) = p.method_decl(mid) {
                        return Some(decl.access.is_static());
                    }
                }
            }
            for fm in p.framework_methods(ty, name) {
                if &*fm.descriptor == desc {
                    return Some(fm.decl.access.is_static());
                }
            }
        }
        if let Some(fw) = p.framework() {
            let mut cur = Some(class);
            for _ in 0..32 {
                let Some(cls_name) = cur else { break };
                let Some(sc) = fw.find(cls_name) else { break };
                for m in sc.methods() {
                    if m.name() == name && m.descriptor() == desc {
                        return Some(dexrs_model::AccessFlags(m.access()).is_static());
                    }
                }
                cur = sc.superclass();
            }
        }
        if jdk::lookup(class, name, desc).is_some() {
            return Some(jdk_member_is_static(class, name, desc));
        }
        if let Some((param_prefix, _)) = desc.rsplit_once(')') {
            let prefix = format!("{param_prefix})");
            if let Some((_, is_static)) = sandbox_builtin_method_sig(class, name, &prefix) {
                return Some(is_static);
            }
        }
        if is_context_class(class) {
            return Some(false);
        }
        None
    }

    /// Infers `is_static` for a framework field `(class, name)` from program `field_decl`,
    /// embedded framework metadata, `jdk::MEMBERS`, and built-in Android field classes.
    pub(super) fn infer_framework_field_staticness(
        &self,
        class: &str,
        name: &str,
        ty_desc: &str,
    ) -> Option<bool> {
        let p = self.cx.program;
        let syms = p.symbols();
        if let (Some(cls_ty), Some(name_id), Some(field_ty)) = (
            syms.lookup_type(class),
            syms.lookup_string(name),
            syms.lookup_type(ty_desc),
        ) {
            if let Some(fid) = syms.find_field(cls_ty, name_id, field_ty) {
                if let Some(decl) = p.field_decl(fid) {
                    return Some(decl.access.is_static());
                }
            }
        }
        if let Some(fw) = p.framework() {
            let mut cur = Some(class);
            for _ in 0..32 {
                let Some(cls_name) = cur else { break };
                let Some(sc) = fw.find(cls_name) else { break };
                for f in sc.fields() {
                    if f.name() == name {
                        return Some(dexrs_model::AccessFlags(f.access()).is_static());
                    }
                }
                cur = sc.superclass();
            }
        }
        if jdk::MEMBERS
            .iter()
            .any(|row| row.is_field() && row.class == class && row.name == name)
        {
            return Some(true);
        }
        if let Some((_, is_static)) =
            crate::android_packer_sdk::resolve_packer_framework_field_sig(class, name)
        {
            return Some(is_static);
        }
        if matches!(
            class,
            "Landroid/content/pm/PackageInfo;"
                | "Landroid/content/pm/ApplicationInfo;"
                | "Ljava/lang/ClassLoader;"
                | "Ldalvik/system/BaseDexClassLoader;"
                | "Ldalvik/system/PathClassLoader;"
                | "Ldalvik/system/DexClassLoader;"
                | "Ldalvik/system/InMemoryDexClassLoader;"
                | "Ldalvik/system/DexPathList;"
                | "Ldalvik/system/DexPathList$Element;"
                | "Ldalvik/system/DexFile;"
                | "Landroid/app/ActivityThread;"
        ) {
            return Some(false);
        }
        None
    }

    /// Resolves a framework method signature `(desc, is_static)` for sandbox reflection when
    /// `reflect::find_method` does not resolve it directly (for example hidden Android APIs such
    /// as `android.os.SystemProperties`, or `getDeclaredMethod` on a framework class).
    pub(crate) fn resolve_sandbox_framework_method_sig(
        &self,
        class: &str,
        name: &str,
        params: &[&str],
    ) -> Option<(String, bool)> {
        let param_prefix = format!("({})", params.concat());
        // 1. Check user mocks first, inferring accurate staticness from framework/JDK metadata.
        if let Some(sb) = &self.sandbox {
            for m in &sb.mocks {
                if m.member.is_method()
                    && &*m.member.class == class
                    && &*m.member.name == name
                    && m.member.descriptor.starts_with(&param_prefix)
                {
                    let is_static = self
                        .infer_framework_method_staticness(class, name, &m.member.descriptor)
                        .unwrap_or(true);
                    return Some((m.member.descriptor.to_string(), is_static));
                }
            }
        }
        // 2. Check program's framework method declarations.
        if let Some(ty) = self.cx.program.symbols().lookup_type(class) {
            for fm in self.cx.program.framework_methods(ty, name) {
                if fm.descriptor.starts_with(&param_prefix) {
                    return Some((fm.descriptor.into_string(), fm.decl.access.is_static()));
                }
            }
        }
        // 3. Check embedded framework class set (walking superclasses).
        if let Some(fw) = self.cx.program.framework() {
            let mut cur = Some(class);
            for _ in 0..32 {
                let Some(cls_name) = cur else { break };
                let Some(sc) = fw.find(cls_name) else { break };
                for m in sc.methods() {
                    if m.name() == name && m.descriptor().starts_with(&param_prefix) {
                        return Some((
                            m.descriptor().to_owned(),
                            dexrs_model::AccessFlags(m.access()).is_static(),
                        ));
                    }
                }
                cur = sc.superclass();
            }
        }
        // 4. Check pure-Rust JDK table.
        for row in jdk::MEMBERS {
            if !row.is_field()
                && row.class == class
                && row.name == name
                && row.descriptor.starts_with(&param_prefix)
            {
                return Some((
                    row.descriptor.to_owned(),
                    jdk_member_is_static(row.class, row.name, row.descriptor),
                ));
            }
        }
        // 5. Built-in sandbox Android/IO/malware-env method table.
        sandbox_builtin_method_sig(class, name, &param_prefix)
    }

    /// Resolves a framework constructor descriptor `(<params>)V` for sandbox reflection.
    pub(crate) fn resolve_sandbox_framework_ctor_sig(
        &self,
        class: &str,
        params: &[&str],
    ) -> Option<String> {
        let desc = format!("({})V", params.concat());
        if let Some(fw) = self.cx.program.framework() {
            if let Some(sc) = fw.find(class) {
                if sc
                    .methods()
                    .any(|m| m.name() == "<init>" && m.descriptor() == desc)
                {
                    return Some(desc);
                }
            }
        }
        if is_constructible_android_class(class)
            || jdk::lookup(class, "<init>", &desc).is_some()
            || self.has_sandbox_session()
        {
            return Some(desc);
        }
        None
    }

    /// Resolves a framework field `(ty, is_static)` for sandbox reflection.
    pub(crate) fn resolve_sandbox_framework_field_sig(
        &self,
        class: &str,
        name: &str,
    ) -> Option<(String, bool)> {
        if let Some(sb) = &self.sandbox {
            for m in &sb.mocks {
                if !m.member.is_method() && &*m.member.class == class && &*m.member.name == name {
                    let is_static = self
                        .infer_framework_field_staticness(class, name, &m.member.descriptor)
                        .unwrap_or(true);
                    return Some((m.member.descriptor.to_string(), is_static));
                }
            }
        }
        if let Some(fw) = self.cx.program.framework() {
            let mut cur = Some(class);
            for _ in 0..32 {
                let Some(cls_name) = cur else { break };
                let Some(sc) = fw.find(cls_name) else { break };
                for f in sc.fields() {
                    if f.name() == name {
                        return Some((
                            f.descriptor().to_owned(),
                            dexrs_model::AccessFlags(f.access()).is_static(),
                        ));
                    }
                }
                cur = sc.superclass();
            }
        }
        for row in jdk::MEMBERS {
            if row.is_field() && row.class == class && row.name == name {
                return Some((row.descriptor.to_owned(), true));
            }
        }
        match (class, name) {
            (
                "Ldalvik/system/BaseDexClassLoader;"
                | "Ldalvik/system/PathClassLoader;"
                | "Ldalvik/system/DexClassLoader;"
                | "Ldalvik/system/InMemoryDexClassLoader;"
                | "Ljava/lang/ClassLoader;",
                "pathList",
            ) => return Some(("Ldalvik/system/DexPathList;".to_owned(), false)),
            (
                "Ljava/lang/ClassLoader;"
                | "Ldalvik/system/BaseDexClassLoader;"
                | "Ldalvik/system/PathClassLoader;"
                | "Ldalvik/system/DexClassLoader;"
                | "Ldalvik/system/InMemoryDexClassLoader;",
                "parent",
            ) => return Some(("Ljava/lang/ClassLoader;".to_owned(), false)),
            ("Ldalvik/system/DexPathList;", "dexElements") => {
                return Some(("[Ldalvik/system/DexPathList$Element;".to_owned(), false));
            }
            (
                "Ldalvik/system/DexPathList;",
                "nativeLibraryDirectories" | "systemNativeLibraryDirectories",
            ) => return Some(("Ljava/util/List;".to_owned(), false)),
            ("Ldalvik/system/DexPathList;", "nativeLibraryPathElements") => {
                return Some((
                    "[Ldalvik/system/DexPathList$NativeLibraryElement;".to_owned(),
                    false,
                ));
            }
            ("Ldalvik/system/DexPathList;", "definingContext") => {
                return Some(("Ljava/lang/ClassLoader;".to_owned(), false));
            }
            ("Ldalvik/system/DexPathList$Element;", "dexFile") => {
                return Some(("Ldalvik/system/DexFile;".to_owned(), false));
            }
            ("Ldalvik/system/DexPathList$Element;", "path" | "file")
            | ("Ldalvik/system/DexPathList$NativeLibraryElement;", "path") => {
                return Some(("Ljava/io/File;".to_owned(), false));
            }
            ("Ldalvik/system/DexFile;", "mFileName")
            | ("Ldalvik/system/DexPathList$NativeLibraryElement;", "zipDir") => {
                return Some(("Ljava/lang/String;".to_owned(), false));
            }
            ("Ldalvik/system/DexFile;", "mCookie" | "mInternalCookie") => {
                return Some(("Ljava/lang/Object;".to_owned(), false));
            }
            ("Landroid/app/ActivityThread;", "mInitialApplication") => {
                return Some(("Landroid/app/Application;".to_owned(), false));
            }
            ("Ljava/io/FileDescriptor;", "descriptor" | "fd") => {
                return Some(("I".to_owned(), false));
            }
            _ => {}
        }
        crate::android_packer_sdk::resolve_packer_framework_field_sig(class, name)
    }

    #[allow(
        clippy::cast_precision_loss,
        reason = "JLS §5.1.2 widening to float/double rounds to nearest, as Rust's casts do"
    )]
    pub(super) fn sandbox_framework_field_get(
        &mut self,
        which: &str,
        class: &str,
        name: &str,
        ty: &str,
        is_static: bool,
        recv: &EvalValue,
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let val = if is_static {
            if let Some(mocked) = self.try_mock_field(class, name, ty) {
                mocked?
            } else if let Some(android) = self.try_android_static_field(class, name, ty) {
                android?
            } else if let Some(row) = jdk::lookup(class, name, ty) {
                if let Some(imp) = row.imp {
                    imp(self, row, &[])?
                        .ok_or(Refusal::new(Reason::Unmodelled, "framework static field"))?
                } else {
                    return refuse(Reason::Unmodelled, "unmodelled framework static field");
                }
            } else {
                return refuse(Reason::Unmodelled, "unmodelled framework static field");
            }
        } else {
            if recv.is_null() {
                return self.throw_runtime(
                    "Ljava/lang/NullPointerException;",
                    None,
                    "Field.get(null)",
                );
            }
            match self.try_android_instance_get_by_name(recv, class, name, ty)? {
                Some(v) => v,
                None => return refuse(Reason::Unmodelled, "unmodelled framework instance field"),
            }
        };
        match (which, ty) {
            ("get", t) if !is_reference(t) => {
                let kind = BoxKind::of_prim(t)
                    .ok_or(Refusal::new(Reason::Unmodelled, "field primitive type"))?;
                let bits = match (&val, kind) {
                    (EvalValue::I32(x), BoxKind::Boolean) => i64::from(*x != 0),
                    (EvalValue::I32(x), BoxKind::Char) => i64::from(*x as u16),
                    (EvalValue::I32(x), BoxKind::Float) => i64::from(*x as u32),
                    (EvalValue::I32(x), BoxKind::Byte | BoxKind::Short | BoxKind::Int) => {
                        i64::from(*x)
                    }
                    (EvalValue::I64(x), BoxKind::Long | BoxKind::Double) => *x,
                    _ => return refuse(Reason::Unmodelled, "field value"),
                };
                Ok(Some(EvalValue::Ref(
                    self.heap.alloc(Obj::Boxed(kind, bits))?,
                )))
            }
            ("get", _)
            | ("getBoolean", "Z")
            | ("getByte", "B")
            | ("getChar", "C")
            | ("getShort", "B" | "S")
            | ("getInt", "B" | "S" | "C" | "I")
            | ("getLong", "J")
            | ("getFloat", "F")
            | ("getDouble", "D") => Ok(Some(val)),
            ("getLong", "B" | "S" | "C" | "I") => match val {
                EvalValue::I32(x) => Ok(Some(EvalValue::I64(i64::from(x)))),
                _ => refuse(Reason::Unmodelled, "field value"),
            },
            ("getFloat", "B" | "S" | "C" | "I") => match val {
                EvalValue::I32(x) => Ok(Some(EvalValue::float(x as f32))),
                _ => refuse(Reason::Unmodelled, "field value"),
            },
            ("getFloat", "J") => match val {
                EvalValue::I64(x) => Ok(Some(EvalValue::float(x as f32))),
                _ => refuse(Reason::Unmodelled, "field value"),
            },
            ("getDouble", "B" | "S" | "C" | "I") => match val {
                EvalValue::I32(x) => Ok(Some(EvalValue::double(f64::from(x)))),
                _ => refuse(Reason::Unmodelled, "field value"),
            },
            ("getDouble", "J") => match val {
                EvalValue::I64(x) => Ok(Some(EvalValue::double(x as f64))),
                _ => refuse(Reason::Unmodelled, "field value"),
            },
            ("getDouble", "F") => match val {
                EvalValue::I32(bits) => Ok(Some(EvalValue::double(f64::from(f32::from_bits(
                    bits as u32,
                ))))),
                _ => refuse(Reason::Unmodelled, "field value"),
            },
            _ => self.throw_runtime(
                "Ljava/lang/IllegalArgumentException;",
                Some("field type mismatch"),
                "IllegalArgumentException",
            ),
        }
    }
}
