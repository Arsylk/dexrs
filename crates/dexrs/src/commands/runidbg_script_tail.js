function rpcToDex(reqObj) {
  sendResp(reqObj);
  while (true) {
    const msg = recvReq();
    if (!msg || msg.op === "quit") {
      throw new Error("dexrs host closed session");
    }
    if (msg.op === "dex_reply") {
      return msg;
    }
    if (msg.op === "dex_hook") {
      sendResp(handleDexHook(msg));
      continue;
    }
    if (!handleHostOp(msg)) {
      throw new Error("dexrs host closed session");
    }
  }
}

let currentPkg = CONFIG.packageName;
const vfs = {
  get root() { return CONFIG.rootfsDir; },
  get pkg() { return currentPkg; },
  set pkg(name) {
    currentPkg = String(name);
    if (typeof emu.vfs.setPackageName === "function") {
      emu.vfs.setPackageName(currentPkg);
    }
    rpcToDex({ op: "dex_set_pkg", pkg: currentPkg });
  },
  preset(name) {
    const r = rpcToDex({ op: "dex_preset", name: String(name) });
    if (!r.ok) throw new Error(r.error || ("unknown preset: " + name));
    if (Array.isArray(r.whiteouts) && typeof emu.vfs.hide === "function") {
      for (let i = 0; i < r.whiteouts.length; i++) emu.vfs.hide(String(r.whiteouts[i]));
    }
    if (r.device) {
      try { emu.vfs.setDevice(String(r.device)); } catch (_) {}
    }
  },
  write(path, data) {
    if (typeof data === "string" || data instanceof Uint8Array) {
      emu.vfs.writeFile(String(path), data);
    } else if (Array.isArray(data)) {
      emu.vfs.writeFile(String(path), new Uint8Array(data));
    } else {
      throw new TypeError("vfs.write expects string, Uint8Array, or number[]");
    }
  },
  read(path) {
    return emu.vfs.readFile(String(path));
  },
  readText(path) {
    const b = emu.vfs.readFile(String(path));
    if (!b) return null;
    let s = "";
    for (let i = 0; i < b.length; i++) s += String.fromCharCode(b[i]);
    try { return decodeURIComponent(escape(s)); } catch (_) { return s; }
  },
  exists(path) {
    return typeof emu.vfs.exists === "function" ? emu.vfs.exists(String(path)) : (emu.vfs.readFile(String(path)) !== null);
  },
  list(path) {
    return typeof emu.vfs.listDir === "function" ? emu.vfs.listDir(String(path)) : null;
  },
  unlink(path) {
    return typeof emu.vfs.unlink === "function" ? emu.vfs.unlink(String(path)) : false;
  },
  hide(path) {
    const p = String(path);
    if (typeof emu.vfs.hide === "function") emu.vfs.hide(p);
    rpcToDex({ op: "dex_vfs_hide", path: p });
  },
  mkdir(path) {
    return typeof emu.vfs.mkdir === "function" ? emu.vfs.mkdir(String(path)) : false;
  },
  setProperty(k, v) { emu.vfs.setProperty(String(k), String(v)); },
  setDevice(d) {
    emu.vfs.setDevice(d);
    if (typeof d === "string") rpcToDex({ op: "dex_set_device", device: d });
  },
  setAuxv(t, v) { emu.vfs.setAuxv(t, v); },
  setPopenOutput(cmd, output) { emu.vfs.setPopenOutput(String(cmd), output); },
};

const dex = {
  context() { return { __dexrs_context: true }; },
  newInstance(cls) { return { __dexrs_new: String(cls) }; },
  mock(spec, value) {
    let raw;
    if (value === undefined) {
      raw = String(spec);
    } else if (value === "noop") {
      raw = String(spec) + "=noop";
    } else if (value === null) {
      raw = String(spec) + "=null";
    } else if (typeof value === "boolean") {
      raw = String(spec) + "=" + (value ? "true" : "false");
    } else if (typeof value === "bigint") {
      raw = String(spec) + "=j:" + value.toString();
    } else if (typeof value === "number") {
      raw = String(spec) + "=" + String(value);
    } else if (typeof value === "string") {
      raw = String(spec) + "=" + JSON.stringify(value);
    } else if (value instanceof Uint8Array) {
      raw = String(spec) + "=bytes:hex:" + hex(value);
    } else {
      raw = String(spec) + "=" + String(value);
    }
    const r = rpcToDex({ op: "dex_mock", spec: raw });
    if (!r.ok) throw new Error(r.error || ("invalid dex.mock: " + raw));
  },
  wire(target, replacement) {
    const spec = replacement !== undefined ? (String(target) + "=" + String(replacement)) : String(target);
    const r = rpcToDex({ op: "dex_wire", spec });
    if (!r.ok) throw new Error(r.error || ("invalid dex.wire: " + spec));
  },
  hook(target, handlerOrCbs) {
    let onEnter = null;
    let onLeave = null;
    if (typeof handlerOrCbs === "function") {
      onEnter = handlerOrCbs;
    } else if (handlerOrCbs && typeof handlerOrCbs === "object") {
      if (typeof handlerOrCbs.onEnter === "function") onEnter = handlerOrCbs.onEnter;
      if (typeof handlerOrCbs.onLeave === "function") onLeave = handlerOrCbs.onLeave;
    } else {
      throw new TypeError("dex.hook expects a function or { onEnter, onLeave }");
    }
    const hookId = dexHookRegistry.length;
    dexHookRegistry.push({ onEnter, onLeave });
    const r = rpcToDex({
      op: "dex_register_hook",
      hook_id: hookId,
      target: String(target),
      has_enter: Boolean(onEnter),
      has_leave: Boolean(onLeave),
    });
    if (!r.ok) throw new Error(r.error || ("invalid dex.hook target: " + target));
    return hookId;
  },
  tryCall(methodRef, args) {
    const arr = Array.isArray(args) ? args : [];
    const wireArgs = arr.map((a) => jsToWire(a, null));
    const r = rpcToDex({ op: "dex_call", method: String(methodRef), args: wireArgs });
    return {
      ok: Boolean(r.ok),
      status: r.status || (r.ok ? "returned" : "error"),
      value: r.value !== undefined ? wireToJs(r.value) : null,
      threwClass: r.threw_class || null,
      threwMessage: r.threw_message || null,
      refusal: r.refusal || r.error || null,
      fuelUsed: Number(r.fuel_used || 0),
    };
  },
  call(methodRef, args) {
    const res = dex.tryCall(methodRef, args);
    if (!res.ok) {
      const detail = res.threwClass
        ? (res.threwClass + (res.threwMessage ? (": " + res.threwMessage) : ""))
        : (res.refusal || res.status);
      throw new Error("dex.call(" + methodRef + ") failed: " + detail);
    }
    return res.value;
  },
  unpack(opts) {
    __didUnpack = true;
    const o = opts || {};
    const def = CONFIG.autoUnpack || {};
    const appClass = o.appClass !== undefined ? o.appClass : def.appClass;
    const runOnCreate = o.runOnCreate !== undefined ? Boolean(o.runOnCreate) : Boolean(def.runOnCreate);
    const r = rpcToDex({
      op: "dex_unpack",
      app_class: appClass ? String(appClass) : null,
      run_on_create: runOnCreate,
    });
    if (!r.ok && r.error) throw new Error(r.error);
    return {
      appClass: r.app_class || null,
      status: r.status || "unknown",
      fuelUsed: Number(r.fuel_used || 0),
      threwClass: r.threw_class || null,
      threwMessage: r.threw_message || null,
      refusal: r.refusal || null,
      phases: Array.isArray(r.phases) ? r.phases : [],
      artifacts: Array.isArray(r.artifacts) ? r.artifacts : [],
    };
  },
  artifacts() {
    const r = rpcToDex({ op: "dex_artifacts" });
    return Array.isArray(r.artifacts) ? r.artifacts : [];
  },
  reloadStage2(opts) {
    const o = opts || {};
    const scanNative = o.scanNative !== false;
    let guestDexes = [];
    if (scanNative) {
      try { guestDexes = scanGuestDexes(); } catch (_) {}
    }
    const paths = Array.isArray(o.paths) ? o.paths.map(String) : [];
    const r = rpcToDex({
      op: "dex_reload_stage2",
      guest_dexes: guestDexes,
      paths,
    });
    if (!r.ok) throw new Error(r.error || "dex.reloadStage2() failed");
    return {
      added: Number(r.added || 0),
      stage2Count: Number(r.stage2_count || 0),
      dexCount: Number(r.dex_count || 0),
      classCount: Number(r.class_count || 0),
      newClassCount: Number(r.new_class_count || 0),
      classes: Array.isArray(r.new_classes) ? r.new_classes : [],
    };
  },
};

const native = {
  emu,
  onLoad(libOrRegex, fn) {
    nativeOnLoadHooks.push({ pat: libOrRegex, fn });
  },
  onAfterLoad(libOrRegex, fn) {
    nativeAfterLoadHooks.push({ pat: libOrRegex, fn });
  },
  load(libName) {
    const s = String(libName);
    const base = s.startsWith("/") ? s.split("/").pop() : (s.startsWith("lib") && s.endsWith(".so") ? s : ("lib" + s + ".so"));
    if (loadedModules.has(base)) return loadedModules.get(base);
    let fullPath = CONFIG.libsDir + "/" + base;
    if (!fs.exists(fullPath) && s.startsWith("/")) {
      const bytes = emu.vfs.readFile(s);
      if (bytes) {
        fs.writeBytes(fullPath, bytes);
      }
    }
    try { emu.vfs.writeFile("/data/local/tmp/" + base, fs.readBytes(fullPath)); } catch (_) {}
    const mod = emu.load(fullPath);
    loadedModules.set(base, mod);
    runNativeHooks(nativeOnLoadHooks, base, mod);
    emu.jniOnLoad(mod);
    runNativeHooks(nativeAfterLoadHooks, base, mod);
    return mod;
  },
  importReplace(sym, fn) { return emu.hook.importReplace(String(sym), fn); },
  importHook(sym, cbs) { return emu.hook.import(String(sym), cbs); },
  scanDex() { return scanGuestDexes(); },
};

let __didUnpack = false;

(function __dexrsRunUserScript() {
  try {
    const __result = (function(vfs, dex, native, emu, fs, console, hex) {
// __DEXRS_USER_SCRIPT__
    })(vfs, dex, native, emu, fs, console, hex);
    if (CONFIG.autoUnpack && !__didUnpack) {
      dex.unpack(CONFIG.autoUnpack);
    }
    let __guestDexes = [];
    try { __guestDexes = scanGuestDexes(); } catch (_) {}
    sendResp({
      op: "script_done",
      ok: true,
      value: __result === undefined ? { t: "void" } : jsToWire(__result, null),
      guest_dexes: __guestDexes,
    });
  } catch (e) {
    let __guestDexes = [];
    try { __guestDexes = scanGuestDexes(); } catch (_) {}
    sendResp({
      op: "script_done",
      ok: false,
      error: String(e),
      stack: e && e.stack ? String(e.stack) : "",
      guest_dexes: __guestDexes,
    });
  }
})();
