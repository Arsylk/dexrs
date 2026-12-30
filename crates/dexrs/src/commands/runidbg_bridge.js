const reqPath = args[0];
const respPath = args[1];

// The first frame: `RunidbgBridge::handshake` compares it with its own `BRIDGE_API` and stops the
// run when they differ, so nothing below has to ask whether runidbg has a function.
fs.writeText(respPath, JSON.stringify({ op: "hello", bridgeApi: Number(Emu.bridgeApi || 0) }));
if (Emu.bridgeApi !== CONFIG.bridgeApi) throw new Error("bridge version mismatch");

const emu = Emu.create({
  // The JIT; runidbg goes on with Unicorn by itself where a hook, gdb or an instruction needs it.
  backend: Emu.backends().includes("auto") ? "auto" : "unicorn",
  packageName: CONFIG.packageName,
  device: CONFIG.deviceProfile,
  searchPaths: [CONFIG.libsDir],
  realClock: false,
});
// dexrs drives workers between top-level native calls. A blocked Java caller
// can then be woken by a JNI callback after its initiating call has returned.
emu.threads.setMode("cooperative");
emu.threads.setExternalCoSched(true);
// Packers decrypt in workers, so these limits are for one that spins forever.
emu.threads.setBudget({
  maxInstructions: CONFIG.workerInstructions,
  maxSegments: CONFIG.workerYields,
  childInstructions: CONFIG.childInstructions,
});
// Marks a line of the call log on standard error for `native_log.rs`.
const CALL_MARK = "\u001e";
// Also when the user's script starts the log itself.
const startCallLog = emu.calls.start;
emu.calls.start = (opts) =>
  startCallLog({ color: CONFIG.callLogColor, ...opts, prefix: opts && opts.output ? "" : CALL_MARK });
// Before any library loads, so that constructors are in it.
if (CONFIG.callLog) emu.calls.start(CONFIG.callLog);
// `native.emu.gdb.listen`: dexrs must not time out while gdb holds a call (`waits_for_gdb`), and
// shows the line that says how to connect.
const NOTICE_MARK = "\u001d";
const listenForGdb = emu.gdb.listen;
emu.gdb.listen = (addr, opts) => {
  const bound = listenForGdb(addr, { ...opts, prefix: NOTICE_MARK + "gdb: " });
  fs.writeText(respPath.replace(/[^/]*$/, "gdb"), "");
  return bound;
};
if (CONFIG.rootfsDir) emu.vfs.mountRoot(CONFIG.rootfsDir);
if (CONFIG.assetsDir) {
  emu.vfs.mountOverlay("/assets", CONFIG.assetsDir);
}
for (const path of CONFIG.initialWhiteouts || []) emu.vfs.hide(String(path));
emu.diag.enable();
emu.setLimits({ timeoutMs: Number(CONFIG.timeoutMs), maxInstructions: Number(CONFIG.maxInstructions) });

// Java and native code share one clock. Every frame carries the sender's time, and the receiver
// moves its own clock forward to it, never back. Inside a native hook the clock is out of reach,
// so a time that arrives there waits for the next frame.
let clockBehind = null;
const NS_PER_MS = 1000000n;

function readClock() {
  try {
    const t = emu.vfs.timeInfo();
    // Rounded up: a time already seen here must not lie ahead of what the other side is told.
    const ms = (ns) => Number((ns + NS_PER_MS - 1n) / NS_PER_MS);
    return { wallMs: ms(t.realtimeNs), upMs: ms(t.uptimeNs) };
  } catch (_) {
    return clockBehind || undefined;
  }
}

function catchUpClock(clock) {
  if (!clock) return;
  if (clockBehind) {
    clock = {
      wallMs: Math.max(clock.wallMs, clockBehind.wallMs),
      upMs: Math.max(clock.upMs, clockBehind.upMs),
    };
  }
  try {
    const t = emu.vfs.timeInfo();
    const wall = BigInt(clock.wallMs) * NS_PER_MS - t.realtimeNs;
    const up = BigInt(clock.upMs) * NS_PER_MS - t.uptimeNs;
    const behind = wall > up ? wall : up;
    if (behind > 0n) emu.vfs.advanceTimeNanos(behind);
    clockBehind = null;
  } catch (_) {
    clockBehind = clock;
  }
}

// A new device starts at its own time; the process has already lived past it.
function setDevice(device) {
  const now = readClock();
  emu.vfs.setDevice(device);
  catchUpClock(now);
}

if (CONFIG.deviceProfile) {
  const { timeMs, uptimeMs } = CONFIG.deviceProfile;
  emu.vfs.setBootTimeNanos(BigInt(timeMs - uptimeMs) * NS_PER_MS);
  emu.vfs.setTimeMillis(timeMs);
}

// Where the APK's library `file` lies on the device, "" for any other library.
function installedLibraryPath(file) {
  return CONFIG.apkLibs.includes(file) ? CONFIG.libraryPrefix + file : "";
}

const loadedModules = new Map();
const bridgeIdToJniRef = new Map();
const jniRefToBridgeId = new Map();
const arrayObjIdToJniRef = new Map();
const jniRefToArrayObjId = new Map();
let currentRegionEpoch = 0;
let frameSlabCursor = 0;
const handledJniSigs = new Set();
const seenDexSigs = new Set();
let nextDexDumpIdx = 0;
let nextJniBytesIdx = 0;

function resetBridgeHandles() {
  bridgeIdToJniRef.clear();
  jniRefToBridgeId.clear();
  arrayObjIdToJniRef.clear();
  jniRefToArrayObjId.clear();
}

function readLe32(bytes, off) {
  return (
    (bytes[off] |
      (bytes[off + 1] << 8) |
      (bytes[off + 2] << 16) |
      (bytes[off + 3] << 24)) >>>
    0
  );
}

function isValidDexMagic(bytes) {
  if (!bytes || bytes.length < 0x70) return false;
  if (
    bytes[0] !== 0x64 ||
    bytes[1] !== 0x65 ||
    bytes[2] !== 0x78 ||
    bytes[3] !== 0x0a ||
    bytes[4] !== 0x30 ||
    bytes[7] !== 0x00
  ) {
    return false;
  }
  const d5 = bytes[5];
  const d6 = bytes[6];
  return (d5 === 0x33 && d6 >= 0x35 && d6 <= 0x39) || (d5 === 0x34 && d6 >= 0x30 && d6 <= 0x31);
}

function adler32Dex(bytes) {
  const MOD_ADLER = 65521;
  let a = 1;
  let b = 0;
  let i = 12;
  const n = bytes.length;
  while (i < n) {
    let end = i + 4096;
    if (end > n) end = n;
    while (i < end) {
      a += bytes[i++];
      b += a;
    }
    a %= MOD_ADLER;
    b %= MOD_ADLER;
  }
  return (((b << 16) | a) >>> 0);
}

function scanGuestDexes() {
  // `MAX_GUEST_DEX_ARTIFACTS` and `MAX_GUEST_DEX_SINGLE_BYTES` of runidbg.rs.
  const MAX_SCAN_HITS = 64;
  const MAX_DEX_SIZE = 128 * 1024 * 1024;
  const MAX_SCAN_BYTES = 256 * 1024 * 1024;
  const DEX_HEADER_SIZE = 0x70;
  const DEX_ENDIAN_TAG = 0x12345678;

  // Memory an app fills itself: the heap, its libraries, stacks and anonymous mappings, but no
  // image of the system. Mappings are contiguous across `mprotect`, so neighbours are one range.
  // `scan` skips what is only reserved, such as most of ART's heap, so that costs nothing.
  const ranges = [];
  let budget = MAX_SCAN_BYTES;
  for (const { base, size, name, resident } of emu.mem.regions()) {
    if (resident === 0 || budget <= 0 || /^\/(system|apex|vendor|dev)\//.test(name)) continue;
    budget -= resident;
    const last = ranges[ranges.length - 1];
    if (last && last[0] + last[1] === base) last[1] += size;
    else ranges.push([base, size]);
  }

  const dexes = [];
  const seenAddrs = new Set();
  for (let r = 0; r < ranges.length && dexes.length < MAX_SCAN_HITS; r++) {
    const start = ranges[r][0];
    const len = ranges[r][1];
    let hits;
    try {
      hits = emu.mem.scan(start, len, "64 65 78 0a 30 ?? ?? 00");
    } catch (_) {
      continue;
    }
    if (!Array.isArray(hits)) continue;
    for (let h = 0; h < hits.length && dexes.length < MAX_SCAN_HITS; h++) {
      const addr = hits[h];
      if (seenAddrs.has(addr)) continue;
      seenAddrs.add(addr);
      let hdr;
      try {
        hdr = emu.mem.readBytes(addr, DEX_HEADER_SIZE);
      } catch (_) {
        continue;
      }
      if (!isValidDexMagic(hdr)) continue;
      const headerSize = readLe32(hdr, 0x24);
      const endianTag = readLe32(hdr, 0x28);
      const fileSize = readLe32(hdr, 0x20);
      if (
        headerSize !== DEX_HEADER_SIZE ||
        endianTag !== DEX_ENDIAN_TAG ||
        fileSize < DEX_HEADER_SIZE ||
        fileSize > MAX_DEX_SIZE
      ) {
        continue;
      }
      const storedChecksum = readLe32(hdr, 8);
      const preKey = fileSize + ":" + storedChecksum;
      if (seenDexSigs.has(preKey)) continue;
      let raw;
      let computed;
      try {
        // Native in runidbg since bridge-v4.2: this loop takes seconds for 100 MB.
        if (emu.mem.adler32) {
          computed = emu.mem.adler32(addr + 12, fileSize - 12);
          if (computed !== storedChecksum) continue;
        }
        raw = emu.mem.readBytes(addr, fileSize);
      } catch (_) {
        continue;
      }
      if (!raw || raw.length !== fileSize) continue;
      if (computed === undefined) computed = adler32Dex(raw);
      if (computed !== storedChecksum) continue;
      const sigKey = fileSize + ":" + computed;
      if (seenDexSigs.has(sigKey)) continue;
      seenDexSigs.add(sigKey);
      const hostPath = CONFIG.dexDumpDir + "/dex_" + nextDexDumpIdx++ + ".dex";
      fs.writeBytes(hostPath, raw);
      dexes.push({
        addr: "0x" + addr.toString(16),
        size: fileSize,
        adler32: computed,
        host_path: hostPath,
      });
    }
  }
  return dexes;
}

function sendResp(obj) {
  obj.clock = readClock();
  fs.writeText(respPath, JSON.stringify(obj));
}

function recvReq() {
  const msg = JSON.parse(fs.readText(reqPath));
  if (msg) catchUpClock(msg.clock);
  return msg;
}

function fromHex(h) {
  if (!h || h.length === 0) return new Uint8Array(0);
  const out = new Uint8Array(h.length >> 1);
  for (let i = 0; i < out.length; i++) {
    out[i] = parseInt(h.substr(i * 2, 2), 16) & 0xff;
  }
  return out;
}

const B64_TABLE = new Int16Array(128).fill(-1);
{
  const alpha = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
  for (let i = 0; i < alpha.length; i++) B64_TABLE[alpha.charCodeAt(i)] = i;
}

function fromBase64(s) {
  if (!s || s.length === 0) return new Uint8Array(0);
  let len = s.length;
  while (len > 0 && s.charCodeAt(len - 1) === 61) len--;
  const out = new Uint8Array((len * 3) >> 2);
  let oi = 0;
  let i = 0;
  while (i + 4 <= len) {
    const a = B64_TABLE[s.charCodeAt(i) & 127];
    const b = B64_TABLE[s.charCodeAt(i + 1) & 127];
    const c = B64_TABLE[s.charCodeAt(i + 2) & 127];
    const d = B64_TABLE[s.charCodeAt(i + 3) & 127];
    out[oi++] = (a << 2) | (b >> 4);
    out[oi++] = ((b & 15) << 4) | (c >> 2);
    out[oi++] = ((c & 3) << 6) | d;
    i += 4;
  }
  const rem = len - i;
  if (rem === 2) {
    const a = B64_TABLE[s.charCodeAt(i) & 127];
    const b = B64_TABLE[s.charCodeAt(i + 1) & 127];
    out[oi++] = (a << 2) | (b >> 4);
  } else if (rem === 3) {
    const a = B64_TABLE[s.charCodeAt(i) & 127];
    const b = B64_TABLE[s.charCodeAt(i + 1) & 127];
    const c = B64_TABLE[s.charCodeAt(i + 2) & 127];
    out[oi++] = (a << 2) | (b >> 4);
    out[oi++] = ((b & 15) << 4) | (c >> 2);
  }
  return out;
}

function f32FromBits(bits) {
  const buf = new ArrayBuffer(4);
  const dv = new DataView(buf);
  dv.setUint32(0, bits >>> 0, true);
  return dv.getFloat32(0, true);
}

function f32ToBits(v) {
  const buf = new ArrayBuffer(4);
  const dv = new DataView(buf);
  dv.setFloat32(0, Number(v), true);
  return dv.getUint32(0, true);
}

function f64FromBitsStr(bitsStr) {
  const buf = new ArrayBuffer(8);
  const dv = new DataView(buf);
  const bi = BigInt(bitsStr);
  dv.setUint32(0, Number(bi & 0xffffffffn), true);
  dv.setUint32(4, Number((bi >> 32n) & 0xffffffffn), true);
  return dv.getFloat64(0, true);
}

function f64ToBitsStr(v) {
  const buf = new ArrayBuffer(8);
  const dv = new DataView(buf);
  dv.setFloat64(0, Number(v), true);
  const lo = BigInt(dv.getUint32(0, true));
  const hi = BigInt(dv.getUint32(4, true));
  return ((hi << 32n) | lo).toString();
}

function parseMethodSig(sig) {
  const params = [];
  if (!sig || sig[0] !== "(") return { params, ret: sig || "V" };
  let i = 1;
  while (i < sig.length && sig[i] !== ")") {
    const start = i;
    while (sig[i] === "[") i++;
    if (sig[i] === "L") {
      const semi = sig.indexOf(";", i);
      if (semi < 0) break;
      i = semi + 1;
    } else {
      i++;
    }
    params.push(sig.slice(start, i));
  }
  const ret = sig[i] === ")" ? sig.slice(i + 1) : "V";
  return { params, ret };
}

function dexToSlash(ty) {
  if (!ty) return "java/lang/Object";
  if (ty.startsWith("L") && ty.endsWith(";")) return ty.slice(1, -1);
  return ty.replace(/\./g, "/");
}

function slashToDex(s) {
  if (!s) return "Ljava/lang/Object;";
  if (s.startsWith("[") || (s.startsWith("L") && s.endsWith(";"))) return s;
  return "L" + s.replace(/\./g, "/") + ";";
}

// `JNINativeInterface` slots the script API has no wrapper for.
const JNI_NEW_LOCAL_REF = 25;
const JNI_SET_OBJECT_ARRAY_ELEMENT = 174;
const JNI_SET_ARRAY_REGION = { Z: 207, B: 208, C: 209, S: 210, I: 211, J: 212, F: 213, D: 214 };

function jniEnvCall(slot, ...rest) {
  const env = emu.jni.envPtr;
  const readPtr = (addr) => {
    const b = emu.mem.readBytes(addr, 8);
    return Number(new DataView(b.buffer, b.byteOffset, 8).getBigUint64(0, true));
  };
  return emu.call(readPtr(readPtr(env) + slot * 8), env, ...rest);
}

// Little-endian memory image of a primitive array's wire value, or null for any other value.
const BINARY_SPILL_THRESHOLD = 8192;

function wireArrayImage(w) {
  switch (w.t) {
    case "bytes": return { elem: "B", count: w.hex.length / 2, bytes: fromHex(w.hex) };
    case "bytes_host": {
      const bytes = fs.readBytes(w.host_path);
      return { elem: "B", count: bytes.length, bytes };
    }
    case "array_host": {
      const bytes = fs.readBytes(w.host_path);
      const sizes = { Z: 1, B: 1, C: 2, S: 2, I: 4, F: 4, J: 8, D: 8 };
      const esz = sizes[w.elem] || 1;
      return { elem: w.elem, count: bytes.length / esz, bytes };
    }
    case "booleans": return { elem: "Z", count: w.v.length, bytes: Uint8Array.from(w.v, (b) => (b ? 1 : 0)) };
    case "chars": return { elem: "C", count: w.v.length, bytes: new Uint8Array(Uint16Array.from(w.v).buffer) };
    case "shorts": return { elem: "S", count: w.v.length, bytes: new Uint8Array(Int16Array.from(w.v).buffer) };
    case "ints": return { elem: "I", count: w.v.length, bytes: new Uint8Array(Int32Array.from(w.v).buffer) };
    case "longs": return { elem: "J", count: w.v.length, bytes: new Uint8Array(BigInt64Array.from(w.v, BigInt).buffer) };
    case "floats": return { elem: "F", count: w.v.length, bytes: new Uint8Array(Uint32Array.from(w.v).buffer) };
    case "doubles": return { elem: "D", count: w.v.length, bytes: new Uint8Array(BigUint64Array.from(w.v, BigInt).buffer) };
    default: return null;
  }
}

// Copies the contents Java left in an array native code passed it back into that `jarray`.
function writeBackArray(ref, before, after) {
  const image = wireArrayImage(after);
  if (image) {
    if (image.count === 0) return;
    if (emu.jni.setArrayBytes) {
      emu.jni.setArrayBytes(ref, image.elem, image.bytes);
      return;
    }
    // Fallback for older bridge builds.
    const buf = emu.mem.allocScratch(image.bytes.length);
    emu.mem.writeBytes(buf, image.bytes);
    jniEnvCall(JNI_SET_ARRAY_REGION[image.elem], ref, 0, image.count, buf);
    emu.mem.free(buf);
    return;
  }
  const items = Array.isArray(after.v) ? after.v : [];
  for (let i = 0; i < items.length; i++) {
    const item = typeof items[i] === "string" ? { t: "string", v: items[i] } : items[i];
    const old = before && Array.isArray(before.v) ? before.v[i] : undefined;
    const oldText = old && typeof old === "object" ? (old.t === "string" ? old.v : null) : old;
    if (oldText === (item && item.t === "string" ? item.v : null)) continue;
    jniEnvCall(JNI_SET_OBJECT_ARRAY_ELEMENT, ref, i, decodeWireToJniValue(item, true));
  }
}

function inForkedChild() {
  return Boolean(emu.threads.inForkedChild && emu.threads.inForkedChild());
}

function flushSharedMmapFiles() {
  if (!inForkedChild() && emu.mem.flushSharedFiles) {
    emu.mem.flushSharedFiles();
  }
}

function reloadSharedMmapFiles() {
  if (emu.mem.reloadSharedFiles) {
    emu.mem.reloadSharedFiles();
  }
}

function applyRegionSync(list) {
  if (!Array.isArray(list) || list.length === 0 || !emu.regions || !CONFIG.slabPath) return;
  for (let i = 0; i < list.length; i++) {
    const entry = list[i];
    if (!entry || entry.id === undefined) continue;
    const spans = Array.isArray(entry.spans) ? entry.spans : [];
    if (entry.isNew) {
      const first = spans.length > 0 ? spans[0] : null;
      emu.regions.bindFromSlab(
        entry.id,
        entry.len || 0,
        Boolean(entry.ro),
        CONFIG.slabPath,
        first ? first.slabOff : 0,
        first ? first.len : 0
      );
      for (let j = 1; j < spans.length; j++) {
        const sp = spans[j];
        emu.regions.writeFromSlab(entry.id, sp.off, CONFIG.slabPath, sp.slabOff, sp.len);
      }
    } else {
      for (let j = 0; j < spans.length; j++) {
        const sp = spans[j];
        emu.regions.writeFromSlab(entry.id, sp.off, CONFIG.slabPath, sp.slabOff, sp.len);
      }
    }
  }
}

function collectRegionDeltas() {
  if (inForkedChild() || !emu.regions || !CONFIG.slabPath) return [];
  const res = emu.regions.collectDeltas(CONFIG.slabPath, frameSlabCursor);
  if (res && typeof res.nextSlabOff === "number") frameSlabCursor = res.nextSlabOff;
  return res && Array.isArray(res.updates) ? res.updates : [];
}

function encodeDirectBufferToWire(ref) {
  if (emu.regions && CONFIG.slabPath) {
    const info = emu.regions.bindNative(ref, CONFIG.slabPath, frameSlabCursor);
    if (info) {
      frameSlabCursor = info.nextSlabOff;
      const out = {
        t: "region_ref",
        id: info.id,
        off: info.offset,
        len: info.len,
        isNew: Boolean(info.isNew),
        epoch: currentRegionEpoch,
      };
      if (info.isNew && info.slabOff !== undefined) out.slabOff = info.slabOff;
      return out;
    }
  }
  const db = emu.jni.getDirectBuffer(ref);
  if (db && db.addr && db.capacity >= 0 && db.capacity <= 64 * 1024 * 1024) {
    const raw = db.capacity > 0 ? emu.mem.readBytes(db.addr, db.capacity) : new Uint8Array(0);
    return { t: "direct_buffer", capacity: db.capacity, data: encodeBytesToWire(raw) };
  }
  return null;
}

function applyArraySync(list) {
  if (!Array.isArray(list) || list.length === 0 || inForkedChild() || !emu.jni.setArrayBytes) return;
  for (let i = 0; i < list.length; i++) {
    const item = list[i];
    if (!item || item.arrId === undefined || !item.value) continue;
    const ref = arrayObjIdToJniRef.get(item.arrId);
    if (!ref || !emu.jni.describeObject(ref)) continue;
    const img = wireArrayImage(item.value);
    if (img && img.count > 0) emu.jni.setArrayBytes(ref, img.elem, img.bytes);
  }
}

function collectArrayUpdates() {
  if (inForkedChild() || !emu.jni.takeDirtyArrays) return [];
  const dirty = emu.jni.takeDirtyArrays();
  if (!Array.isArray(dirty) || dirty.length === 0) return [];
  const out = [];
  for (let i = 0; i < dirty.length; i++) {
    const ref = dirty[i];
    const arrId = jniRefToArrayObjId.get(ref);
    if (arrId === undefined) continue;
    const encoded = encodeJniArgToWire(ref, null);
    if (encoded && encoded.t !== "null" && encoded.t !== "object") {
      out.push({ arrId, value: encoded });
    }
  }
  return out;
}

function applyPathChanges(hidden, recreated) {
  for (const p of hidden || []) {
    try { emu.vfs.hide(String(p)); } catch (_) {}
  }
  for (const p of recreated || []) {
    try { unhidePath(String(p)); } catch (_) {}
  }
}

// Java created a hidden path again: creating it here too drops this side's whiteout.
function unhidePath(p) {
  const hostPath = CONFIG.rootfsDir + p;
  if (!CONFIG.rootfsDir || !fs.exists(hostPath)) return;
  let bytes = null;
  try { bytes = fs.readBytes(hostPath); } catch (_) {}
  if (bytes) emu.vfs.writeFile(p, bytes);
  else emu.vfs.mkdir(p);
}

function encodeBytesToWire(b) {
  if (b && b.length > BINARY_SPILL_THRESHOLD && CONFIG.dexDumpDir) {
    const hostPath = CONFIG.dexDumpDir + "/jni_bytes_" + (nextJniBytesIdx++) + ".bin";
    try {
      fs.writeBytes(hostPath, b);
      return { t: "bytes_host", host_path: hostPath };
    } catch (_) {}
  }
  return { t: "bytes", hex: hex(b) };
}

function encodeTypedArrayToWire(elem, typed, fallback) {
  const bytes = new Uint8Array(typed.buffer, typed.byteOffset, typed.byteLength);
  if (bytes.byteLength > BINARY_SPILL_THRESHOLD && CONFIG.dexDumpDir) {
    const hostPath = CONFIG.dexDumpDir + "/jni_arr_" + (nextJniBytesIdx++) + ".bin";
    try {
      fs.writeBytes(hostPath, bytes);
      return { t: "array_host", elem, host_path: hostPath };
    } catch (_) {}
  }
  return fallback();
}

function decodeArrayHostToJni(elem, hostPath) {
  const raw = fs.readBytes(hostPath);
  const ab = raw.buffer.slice(raw.byteOffset, raw.byteOffset + raw.byteLength);
  switch (elem) {
    case "Z":
    case "B": return emu.jni.newByteArray(raw);
    case "S": return emu.jni.newShortArray(new Int16Array(ab));
    case "C": return emu.jni.newCharArray(new Uint16Array(ab));
    case "I": return emu.jni.newIntArray(new Int32Array(ab));
    case "J": return emu.jni.newLongArray(new BigInt64Array(ab));
    case "F": return emu.jni.newFloatArray(new Float32Array(ab));
    case "D": return emu.jni.newDoubleArray(new Float64Array(ab));
    default: return 0;
  }
}

function decodeArrayHostToJs(elem, hostPath) {
  const raw = fs.readBytes(hostPath);
  const ab = raw.buffer.slice(raw.byteOffset, raw.byteOffset + raw.byteLength);
  switch (elem) {
    case "Z": return Array.from(raw, (x) => x !== 0);
    case "B": return raw;
    case "S": return Array.from(new Int16Array(ab));
    case "C": return Array.from(new Uint16Array(ab));
    case "I": return Array.from(new Int32Array(ab));
    case "J": return Array.from(new BigInt64Array(ab));
    case "F": return Array.from(new Float32Array(ab));
    case "D": return Array.from(new Float64Array(ab));
    default: return [];
  }
}

function encodeJniArgToWire(val, paramSig) {
  if (paramSig === "Z") return { t: "bool", v: Boolean(val) };
  if (paramSig === "B") return { t: "byte", v: (Number(val) << 24) >> 24 };
  if (paramSig === "S") return { t: "short", v: (Number(val) << 16) >> 16 };
  if (paramSig === "C") return { t: "char", v: Number(val) & 0xffff };
  if (paramSig === "I") return { t: "int", v: Number(val) | 0 };
  if (paramSig === "J") {
    const s = typeof val === "bigint" ? BigInt.asIntN(64, val).toString() : Math.trunc(Number(val)).toString();
    return { t: "long", v: s };
  }
  if (paramSig === "F") return { t: "float", bits: f32ToBits(val) };
  if (paramSig === "D") return { t: "double", bits: f64ToBitsStr(val) };

  // Reference type
  if (val === null || val === undefined || val === 0 || val === 0n) {
    return { t: "null", ty: paramSig || "Ljava/lang/Object;" };
  }
  if (typeof val === "string") {
    return { t: "string", v: val };
  }
  if (typeof val === "number" || typeof val === "bigint") {
    const ref = typeof val === "bigint" ? Number(val) : val;
    if (jniRefToBridgeId.has(ref)) {
      return { t: "object", ty: paramSig || "Ljava/lang/Object;", bridge_id: jniRefToBridgeId.get(ref) };
    }
    const desc = emu.jni.describeObject(ref);
    if (desc && desc.kind === "class") {
      return { t: "class", ty: slashToDex(desc.className) };
    }
    if (desc && desc.kind === "directBuffer") {
      const encodedBuf = encodeDirectBufferToWire(ref);
      if (encodedBuf) return encodedBuf;
    }
    if ((desc && desc.kind === "string") || paramSig === "Ljava/lang/String;") {
      const s = emu.jni.getString(ref);
      if (s !== null) return { t: "string", v: s };
    }
    if ((desc && desc.kind === "boolean[]") || paramSig === "[Z") {
      const b = emu.jni.getBytes(ref);
      if (b !== null) return attachArrId(ref, encodeTypedArrayToWire("Z", b, () => ({ t: "booleans", v: Array.from(b, (x) => x !== 0) })));
    }
    if ((desc && desc.kind === "byte[]") || paramSig === "[B") {
      const b = emu.jni.getBytes(ref);
      if (b !== null) return attachArrId(ref, encodeBytesToWire(b));
    }
    if ((desc && desc.kind === "short[]") || paramSig === "[S") {
      const shorts = emu.jni.getShorts(ref);
      if (shorts !== null) return attachArrId(ref, encodeTypedArrayToWire("S", shorts, () => ({ t: "shorts", v: Array.from(shorts) })));
    }
    if ((desc && desc.kind === "int[]") || paramSig === "[I") {
      const ints = emu.jni.getInts(ref);
      if (ints !== null) return attachArrId(ref, encodeTypedArrayToWire("I", ints, () => ({ t: "ints", v: Array.from(ints) })));
    }
    if ((desc && desc.kind === "char[]") || paramSig === "[C") {
      const chars = emu.jni.getChars(ref);
      if (chars !== null) return attachArrId(ref, encodeTypedArrayToWire("C", chars, () => ({ t: "chars", v: Array.from(chars) })));
    }
    if ((desc && desc.kind === "long[]") || paramSig === "[J") {
      const longs = emu.jni.getLongs(ref);
      if (longs !== null) return attachArrId(ref, encodeTypedArrayToWire("J", longs, () => ({ t: "longs", v: Array.from(longs, (x) => x.toString()) })));
    }
    if ((desc && desc.kind === "float[]") || paramSig === "[F") {
      const floats = emu.jni.getFloats(ref);
      if (floats !== null) return attachArrId(ref, encodeTypedArrayToWire("F", floats, () => ({ t: "floats", v: Array.from(floats, f32ToBits) })));
    }
    if ((desc && desc.kind === "double[]") || paramSig === "[D") {
      const doubles = emu.jni.getDoubles(ref);
      if (doubles !== null) return attachArrId(ref, encodeTypedArrayToWire("D", doubles, () => ({ t: "doubles", v: Array.from(doubles, f64ToBitsStr) })));
    }
    if (paramSig === "[Ljava/lang/String;") {
      const arr = emu.jni.getStringArray(ref);
      if (arr !== null) return { t: "strings", ty: "[Ljava/lang/String;", v: arr };
    }
    if ((desc && desc.kind === "object[]") || (paramSig && (paramSig.startsWith("[L") || paramSig.startsWith("[[")))) {
      let elems = null;
      try { elems = emu.jni.getObjectArray(ref); } catch (_) {}
      if (Array.isArray(elems)) {
        const ty = paramSig || "[Ljava/lang/Object;";
        const elemSig = ty.startsWith("[") ? ty.slice(1) : "Ljava/lang/Object;";
        return {
          t: "object_array",
          ty,
          v: elems.map((el) => encodeJniArgToWire(el, elemSig)),
        };
      }
    }
    const ty = desc && desc.className ? ("L" + desc.className + ";") : (paramSig || "Ljava/lang/Object;");
    return { t: "object", ty };
  }
  return { t: "null", ty: paramSig || "Ljava/lang/Object;" };
}

function attachArrId(ref, w) {
  if (w && jniRefToArrayObjId.has(ref)) {
    w.arr_id = jniRefToArrayObjId.get(ref);
  }
  return w;
}

function decodeWireToJniValue(w, forNativeArg) {
  if (!w || w.t === "void") return forNativeArg ? 0 : null;
  if (w.arr_id !== undefined && w.arr_id !== null) {
    const arrId = Number(w.arr_id);
    if (!inForkedChild() && arrayObjIdToJniRef.has(arrId)) {
      const known = arrayObjIdToJniRef.get(arrId);
      if (emu.jni.describeObject(known)) {
        const img = wireArrayImage(w);
        if (img && img.count > 0 && emu.jni.setArrayBytes) {
          emu.jni.setArrayBytes(known, img.elem, img.bytes);
        }
        return jniEnvCall(JNI_NEW_LOCAL_REF, known);
      }
      jniRefToArrayObjId.delete(known);
      arrayObjIdToJniRef.delete(arrId);
    }
    const created = decodeWireToJniValueInner(w, forNativeArg);
    const refKey = typeof created === "bigint" ? Number(created) : created;
    if (refKey && !inForkedChild()) {
      arrayObjIdToJniRef.set(arrId, refKey);
      jniRefToArrayObjId.set(refKey, arrId);
    }
    return refKey;
  }
  return decodeWireToJniValueInner(w, forNativeArg);
}

function decodeWireToJniValueInner(w, forNativeArg) {
  switch (w.t) {
    case "null":
      return forNativeArg ? 0 : null;
    case "bool":
      return forNativeArg ? (w.v ? 1 : 0) : Boolean(w.v);
    case "byte":
      return forNativeArg ? (Number(w.v) & 0xff) : Number(w.v);
    case "short":
      return forNativeArg ? (Number(w.v) & 0xffff) : Number(w.v);
    case "char":
      return Number(w.v) & 0xffff;
    case "int":
      return forNativeArg ? (Number(w.v) >>> 0) : (Number(w.v) | 0);
    case "long":
      return forNativeArg ? BigInt.asUintN(64, BigInt(w.v)) : BigInt(w.v);
    case "float":
      return forNativeArg ? (w.bits >>> 0) : f32FromBits(w.bits);
    case "double":
      return forNativeArg ? BigInt(w.bits) : f64FromBitsStr(w.bits);
    case "string":
      return emu.jni.newString(w.v);
    case "bytes":
      return emu.jni.newByteArray(fromHex(w.hex));
    case "bytes_host":
      return emu.jni.newByteArray(fs.readBytes(w.host_path));
    case "array_host":
      return decodeArrayHostToJni(w.elem, w.host_path);
    case "booleans":
      return emu.jni.newByteArray(Uint8Array.from(w.v, (b) => (b ? 1 : 0)));
    case "shorts":
      return emu.jni.newShortArray(w.v);
    case "ints":
      return emu.jni.newIntArray(w.v);
    case "chars":
      return emu.jni.newCharArray(w.v);
    case "longs":
      return emu.jni.newLongArray(w.v.map((s) => BigInt(s)));
    case "floats":
      return emu.jni.newFloatArray(w.v.map(f32FromBits));
    case "doubles":
      return emu.jni.newDoubleArray(w.v.map(f64FromBitsStr));
    case "region_ref": {
      if (w.epoch !== undefined) currentRegionEpoch = Number(w.epoch);
      return emu.jni.newDirectByteBufferForRegion(w.id, w.off || 0, w.len || 0);
    }
    case "direct_buffer": {
      const raw = w.data && w.data.t === "bytes_host"
        ? fs.readBytes(w.data.host_path)
        : fromHex((w.data && w.data.hex) || "");
      const ptr = emu.mem.alloc(Math.max(1, raw.length));
      if (raw.length > 0) emu.mem.writeBytes(ptr, raw);
      return emu.jni.newDirectByteBuffer(ptr, raw.length);
    }
    case "strings":
      return emu.jni.newStringArray(w.v.map((s) => (s === null ? "" : String(s))));
    case "object_array": {
      const refs = Array.isArray(w.v) ? w.v.map((el) => decodeWireToJniValue(el, true)) : [];
      return emu.jni.newObjectArray(refs);
    }
    case "class":
      return emu.jni.findClass(dexToSlash(w.ty));
    case "object": {
      // The same Java object keeps its handle, returned as one more local reference to it;
      // native code may have deleted the last one since.
      if (w.bridge_id !== undefined && bridgeIdToJniRef.has(w.bridge_id)) {
        const known = bridgeIdToJniRef.get(w.bridge_id);
        if (emu.jni.describeObject(known)) {
          return jniEnvCall(JNI_NEW_LOCAL_REF, known);
        }
        jniRefToBridgeId.delete(known);
      }
      const ref = emu.jni.newObject(dexToSlash(w.ty));
      const refKey = typeof ref === "bigint" ? Number(ref) : ref;
      if (w.bridge_id !== undefined) {
        // Its state is in the Java VM: runidbg must not answer from a model of the class.
        emu.jni.setHostObject(refKey);
        bridgeIdToJniRef.set(w.bridge_id, refKey);
        jniRefToBridgeId.set(refKey, w.bridge_id);
      }
      return refKey;
    }
    default:
      return forNativeArg ? 0 : null;
  }
}

function decodeNativeReturn(retVal, retSig, d0BitsStr) {
  if (!retSig || retSig === "V") return { t: "void" };
  // X0 can contain a sign-extended jint. Narrow before Number rounds away its low bits.
  if (typeof retVal === "bigint" && "ZBSCI".includes(retSig)) retVal = BigInt.asUintN(32, retVal);
  if (retSig === "Z") return { t: "bool", v: (Number(retVal) & 1) !== 0 };
  if (retSig === "B") return { t: "byte", v: (Number(retVal) << 24) >> 24 };
  if (retSig === "S") return { t: "short", v: (Number(retVal) << 16) >> 16 };
  if (retSig === "C") return { t: "char", v: Number(retVal) & 0xffff };
  if (retSig === "I") return { t: "int", v: Number(retVal) | 0 };
  if (retSig === "J") {
    const x0 = typeof retVal === "bigint" ? BigInt.asIntN(64, retVal) : BigInt.asIntN(64, emu.regs.get64("x0"));
    return { t: "long", v: x0.toString() };
  }
  if (retSig === "F") {
    const bits = d0BitsStr !== undefined ? Number(BigInt(d0BitsStr) & 0xffffffffn) : (Number(retVal) >>> 0);
    return { t: "float", bits };
  }
  if (retSig === "D") {
    const bits = d0BitsStr !== undefined ? BigInt.asUintN(64, BigInt(d0BitsStr)).toString() : BigInt.asUintN(64, BigInt(retVal || 0)).toString();
    return { t: "double", bits };
  }
  if (!retVal || retVal === 0 || retVal === 0n) {
    return { t: "null", ty: retSig };
  }
  const key = typeof retVal === "bigint" ? Number(retVal) : retVal;
  if (jniRefToBridgeId.has(key)) {
    return { t: "object", ty: retSig, bridge_id: jniRefToBridgeId.get(key) };
  }
  const desc = emu.jni.describeObject(key);
  if (desc && desc.kind === "class") {
    return { t: "class", ty: slashToDex(desc.className) };
  }
  if (desc && desc.kind === "directBuffer") {
    const encodedBuf = encodeDirectBufferToWire(key);
    if (encodedBuf) return encodedBuf;
  }
  if (retSig === "Ljava/lang/String;" || (desc && desc.kind === "string")) {
    const s = emu.jni.getString(key);
    return s === null ? { t: "null", ty: retSig } : { t: "string", v: s };
  }
  if (retSig === "[Z" || (desc && desc.kind === "boolean[]")) {
    const b = emu.jni.getBytes(key);
    return b === null ? { t: "null", ty: retSig } : attachArrId(key, encodeTypedArrayToWire("Z", b, () => ({ t: "booleans", v: Array.from(b, (x) => x !== 0) })));
  }
  if (retSig === "[B" || (desc && desc.kind === "byte[]")) {
    const b = emu.jni.getBytes(key);
    return b === null ? { t: "null", ty: retSig } : attachArrId(key, encodeBytesToWire(b));
  }
  if (retSig === "[S" || (desc && desc.kind === "short[]")) {
    const shorts = emu.jni.getShorts(key);
    return shorts === null ? { t: "null", ty: retSig } : attachArrId(key, encodeTypedArrayToWire("S", shorts, () => ({ t: "shorts", v: Array.from(shorts) })));
  }
  if (retSig === "[I" || (desc && desc.kind === "int[]")) {
    const ints = emu.jni.getInts(key);
    return ints === null ? { t: "null", ty: retSig } : attachArrId(key, encodeTypedArrayToWire("I", ints, () => ({ t: "ints", v: Array.from(ints) })));
  }
  if (retSig === "[C" || (desc && desc.kind === "char[]")) {
    const chars = emu.jni.getChars(key);
    return chars === null ? { t: "null", ty: retSig } : attachArrId(key, encodeTypedArrayToWire("C", chars, () => ({ t: "chars", v: Array.from(chars) })));
  }
  if (retSig === "[J" || (desc && desc.kind === "long[]")) {
    const longs = emu.jni.getLongs(key);
    return longs === null ? { t: "null", ty: retSig } : attachArrId(key, encodeTypedArrayToWire("J", longs, () => ({ t: "longs", v: Array.from(longs, (x) => x.toString()) })));
  }
  if (retSig === "[F" || (desc && desc.kind === "float[]")) {
    const floats = emu.jni.getFloats(key);
    return floats === null ? { t: "null", ty: retSig } : attachArrId(key, encodeTypedArrayToWire("F", floats, () => ({ t: "floats", v: Array.from(floats, f32ToBits) })));
  }
  if (retSig === "[D" || (desc && desc.kind === "double[]")) {
    const doubles = emu.jni.getDoubles(key);
    return doubles === null ? { t: "null", ty: retSig } : attachArrId(key, encodeTypedArrayToWire("D", doubles, () => ({ t: "doubles", v: Array.from(doubles, f64ToBitsStr) })));
  }
  if (retSig === "[Ljava/lang/String;") {
    const arr = emu.jni.getStringArray(key);
    return arr === null ? { t: "null", ty: retSig } : { t: "strings", ty: "[Ljava/lang/String;", v: arr };
  }
  if (retSig.startsWith("[[") || retSig.startsWith("[L") || (desc && desc.kind === "object[]")) {
    const elems = emu.jni.getObjectArray(key);
    if (elems !== null) {
      const elemSig = retSig.startsWith("[") ? retSig.slice(1) : "Ljava/lang/Object;";
      return {
        t: "object_array",
        ty: retSig,
        v: elems.map((el) => decodeNativeReturn(el, elemSig)),
      };
    }
  }
  return { t: "object", ty: retSig };
}

function jniMangle(s) {
  let out = "";
  for (let i = 0; i < s.length; i++) {
    const c = s[i];
    if (c === "_") out += "_1";
    else if (c === ";") out += "_2";
    else if (c === "[") out += "_3";
    else if (c === "/") out += "_";
    else out += c;
  }
  return out;
}

function findStaticJniSymbol(cls, name, sig) {
  const shortSym = "Java_" + jniMangle(cls) + "_" + jniMangle(name);
  const parenEnd = sig.indexOf(")");
  const paramPart = sig.startsWith("(") && parenEnd > 0 ? sig.slice(1, parenEnd) : "";
  const longSym = shortSym + "__" + jniMangle(paramPart);
  for (const mod of loadedModules.values()) {
    const a1 = mod.symbol(longSym);
    if (a1) return a1;
  }
  for (const mod of loadedModules.values()) {
    const a2 = mod.symbol(shortSym);
    if (a2) return a2;
  }
  return null;
}

const exportedVfsKeys = new Set();
const pendingVfsPaths = new Set();

function flushVfsExports() {
  const out = [];
  for (const gp of pendingVfsPaths) {
    let data = null;
    try { data = emu.vfs.readFile(gp); } catch (_) { data = null; }
    if (!data || data.length === 0) continue;
    const key = gp + ":" + data.length;
    if (exportedVfsKeys.has(key)) continue;
    exportedVfsKeys.add(key);
    const hostPath = CONFIG.dexDumpDir + "/dex_" + nextDexDumpIdx++ + ".dex";
    try {
      fs.writeBytes(hostPath, data);
      out.push({ path: gp, host_path: hostPath });
    } catch (_) {}
  }
  pendingVfsPaths.clear();
  return out;
}

const nativeOnLoadHooks = [];
const nativeAfterLoadHooks = [];
const dexHookRegistry = [];
let dexHookDepth = 0;

function hasDexHookFor(methodName) {
  for (let i = 0; i < dexHookRegistry.length; i++) {
    const t = dexHookRegistry[i] && dexHookRegistry[i].target;
    if (!t || t.indexOf("*") !== -1 || t.indexOf(methodName) !== -1) return true;
  }
  return false;
}

emu.jni.onUnhandled((info) => {
  if (dexHookDepth > 0) {
    // The host is waiting for the hook's reply and cannot run Java for this call.
    console.warn(`JNI ${info.className}.${info.name} is not serviced inside a dex.hook callback`);
    return undefined;
  }
  const thisObj = info.thisObj ? (typeof info.thisObj === "bigint" ? Number(info.thisObj) : info.thisObj) : 0;
  // Fast-path java.lang.String.intern() locally when no JS dex.hook targets `intern` and
  // `thisObj` is a native `jstring` handle: in Java/JNI semantics intern() returns an equal
  // String, and packers/VMPs often intern hundreds/thousands of table strings on first init.
  if (
    info.kind === "CallObjectMethod" &&
    !info.isStatic &&
    info.className === "java/lang/String" &&
    info.name === "intern" &&
    info.sig === "()Ljava/lang/String;" &&
    thisObj &&
    !hasDexHookFor("intern")
  ) {
    const sdesc = emu.jni.describeObject(thisObj);
    if (sdesc && sdesc.kind === "string") {
      return thisObj;
    }
  }

  const parsedSig = parseMethodSig(info.sig || "");
  const rawArgs = Array.isArray(info.args) ? info.args : [];
  frameSlabCursor = 0;
  const wireArgs = [];
  for (let i = 0; i < rawArgs.length; i++) {
    const pSig = parsedSig.params[i] || (info.sig && !info.sig.startsWith("(") ? info.sig : "Ljava/lang/Object;");
    wireArgs.push(encodeJniArgToWire(rawArgs[i], pSig));
  }
  const thisBridgeId = jniRefToBridgeId.has(thisObj) ? jniRefToBridgeId.get(thisObj) : null;
  let thisWire = null;
  if (!info.isStatic && thisObj && thisBridgeId === null) {
    const tdesc = emu.jni.describeObject(thisObj);
    if (
      tdesc &&
      (tdesc.kind === "string" ||
        tdesc.kind === "class" ||
        tdesc.kind === "byte[]" ||
        tdesc.kind === "boolean[]" ||
        tdesc.kind === "short[]" ||
        tdesc.kind === "int[]" ||
        tdesc.kind === "char[]" ||
        tdesc.kind === "long[]" ||
        tdesc.kind === "float[]" ||
        tdesc.kind === "double[]" ||
        tdesc.kind === "object[]" ||
        tdesc.kind === "directBuffer")
    ) {
      thisWire = encodeJniArgToWire(thisObj, null);
    }
  }

  // Remember guest paths named by string args (e.g. DexClassLoader dexPath). The runidbg VFS
  // is not reachable re-entrantly here, so files are exported after the native call returns.
  for (let i = 0; i < wireArgs.length; i++) {
    const wa = wireArgs[i];
    if (!wa || wa.t !== "string" || typeof wa.v !== "string") continue;
    const parts = wa.v.split(":");
    for (let j = 0; j < parts.length; j++) {
      const gp = parts[j];
      if (gp.startsWith("/") && gp.length <= 4096) pendingVfsPaths.add(gp);
    }
  }

  flushSharedMmapFiles();
  sendResp({
    op: "jni_callback",
    tid: emu.threads.currentTid(),
    kind: info.kind,
    className: info.className,
    thisObj: thisObj,
    thisBridgeId: thisBridgeId,
    thisWire: thisWire,
    name: info.name,
    sig: info.sig,
    isStatic: Boolean(info.isStatic),
    args: wireArgs,
    regionDeltas: collectRegionDeltas(),
    arrayUpdates: collectArrayUpdates(),
  });

  let reply;
  while (true) {
    const incoming = recvReq();
    if (!incoming || incoming.op === "quit" || incoming.op === "jni_result") {
      reply = incoming;
      break;
    }
    if (incoming.op === "dex_hook") {
      sendResp(handleDexHook(incoming));
      continue;
    }
    // Java called back into native code, or loads a library, before answering.
    handleHostOp(incoming);
  }
  if (reply) {
    applyPathChanges(reply.whiteouts, reply.recreated);
    applyRegionSync(reply.regionSync);
    applyArraySync(reply.arraySync);
    reloadSharedMmapFiles();
    for (const m of reply.mutatedArgs || []) {
      writeBackArray(rawArgs[m.index], wireArgs[m.index], m.value);
    }
  }
  if (!reply || !reply.ok) {
    // `undefined` leaves the call to runidbg's own model, where it has one. A Java exception is
    // an answer, so the model must not give another.
    if (!reply || !reply.threw_class) return undefined;
    emu.jni.throwNew(String(reply.threw_class), String(reply.threw_message || ""));
    return null;
  }
  if (reply.bind_bridge_id !== undefined && reply.bind_bridge_id !== null && thisObj !== 0) {
    bridgeIdToJniRef.set(reply.bind_bridge_id, thisObj);
    jniRefToBridgeId.set(thisObj, reply.bind_bridge_id);
    emu.jni.setHostObject(thisObj);
  }
  handledJniSigs.add(info.className + "." + info.name + info.sig);
  return decodeWireToJniValue(reply.value, false);
}, { first: true });

function matchLibPattern(pat, libName) {
  if (pat === "*" || pat === null || pat === undefined) return true;
  if (pat instanceof RegExp) return pat.test(libName);
  const s = String(pat);
  if (libName === s || libName === ("lib" + s + ".so")) return true;
  return libName.endsWith("/" + s);
}

function runNativeHooks(list, libName, mod) {
  for (let i = 0; i < list.length; i++) {
    if (matchLibPattern(list[i].pat, libName)) {
      list[i].fn(emu, mod, libName);
    }
  }
}

function wireToJs(w) {
  if (!w || w.t === "void" || w.t === "null") return null;
  switch (w.t) {
    case "bool": return Boolean(w.v);
    case "byte":
    case "short":
    case "char":
    case "int": return Number(w.v);
    case "long": return BigInt(w.v);
    case "float": return f32FromBits(w.bits);
    case "double": return f64FromBitsStr(w.bits);
    case "string": return String(w.v);
    case "bytes": return fromHex(w.hex || "");
    case "bytes_host": return fs.readBytes(w.host_path);
    case "array_host": return decodeArrayHostToJs(w.elem, w.host_path);
    case "ints":
    case "shorts":
    case "chars":
    case "booleans":
    case "strings": return Array.isArray(w.v) ? w.v.slice() : [];
    case "longs": return Array.isArray(w.v) ? w.v.map((x) => BigInt(x)) : [];
    case "floats": return Array.isArray(w.v) ? w.v.map(f32FromBits) : [];
    case "doubles": return Array.isArray(w.v) ? w.v.map(f64FromBitsStr) : [];
    case "object_array": return Array.isArray(w.v) ? w.v.map(wireToJs) : [];
    case "class": return { __dexrs_class: true, ty: w.ty };
    case "object": return { __dexrs_object: true, ty: w.ty, bridgeId: w.bridge_id ?? null };
    default: return null;
  }
}

function jsToWire(val, expectedTy) {
  if (val === undefined) return { t: "void" };
  if (val === null) return { t: "null", ty: expectedTy || "Ljava/lang/Object;" };
  if (val && typeof val === "object" && val.__dexrs_context) {
    return { t: "context" };
  }
  if (val && typeof val === "object" && val.__dexrs_new) {
    return { t: "new", cls: String(val.__dexrs_new) };
  }
  if (val && typeof val === "object" && val.__dexrs_class) {
    return { t: "class", ty: String(val.ty) };
  }
  if (val && typeof val === "object" && val.__dexrs_object) {
    const obj = { t: "object", ty: String(val.ty || "Ljava/lang/Object;") };
    if (val.bridgeId !== null && val.bridgeId !== undefined) obj.bridge_id = val.bridgeId;
    return obj;
  }
  if (typeof val === "boolean") return { t: "bool", v: val };
  if (typeof val === "bigint") return { t: "long", v: val.toString() };
  if (typeof val === "number") {
    if (expectedTy === "J") return { t: "long", v: Math.trunc(val).toString() };
    if (expectedTy === "F") return { t: "float", bits: f32ToBits(val) };
    if (expectedTy === "D") return { t: "double", bits: f64ToBitsStr(val) };
    if (expectedTy === "B") return { t: "byte", v: (val << 24) >> 24 };
    if (expectedTy === "S") return { t: "short", v: (val << 16) >> 16 };
    if (expectedTy === "C") return { t: "char", v: val & 0xffff };
    return Number.isInteger(val) ? { t: "int", v: val | 0 } : { t: "double", bits: f64ToBitsStr(val) };
  }
  if (typeof val === "string") return { t: "string", v: val };
  if (val instanceof Uint8Array) return encodeBytesToWire(val);
  if (Array.isArray(val)) {
    if (expectedTy === "[Ljava/lang/String;" || (val.length > 0 && typeof val[0] === "string")) {
      return { t: "strings", ty: "[Ljava/lang/String;", v: val.map(String) };
    }
    if (expectedTy === "[Z" || (val.length > 0 && typeof val[0] === "boolean")) {
      return { t: "booleans", v: val.map(Boolean) };
    }
    if (expectedTy === "[J" || (val.length > 0 && typeof val[0] === "bigint")) {
      return { t: "longs", v: val.map((x) => BigInt(x).toString()) };
    }
    if (expectedTy === "[B") {
      const u = new Uint8Array(val.length);
      for (let i = 0; i < val.length; i++) u[i] = val[i] & 0xff;
      return encodeBytesToWire(u);
    }
    if (expectedTy === "[S") {
      return { t: "shorts", v: val.map((x) => ((Number(x) << 16) >> 16)) };
    }
    if (expectedTy === "[F") {
      return { t: "floats", v: val.map(f32ToBits) };
    }
    if (expectedTy === "[D") {
      return { t: "doubles", v: val.map(f64ToBitsStr) };
    }
    if (expectedTy && (expectedTy.startsWith("[L") || expectedTy.startsWith("[["))) {
      const elemTy = expectedTy.slice(1);
      return { t: "object_array", ty: expectedTy, v: val.map((x) => jsToWire(x, elemTy)) };
    }
    return { t: "ints", v: val.map((x) => Number(x) | 0) };
  }
  return { t: "string", v: String(val) };
}

function handleDexHook(msg) {
  const idx = Number(msg.hook_id);
  const entry = dexHookRegistry[idx];
  if (!entry) {
    return { op: "dex_hook_reply", action: "proceed" };
  }
  const jsArgs = Array.isArray(msg.args) ? msg.args.map(wireToJs) : [];
  const callObj = {
    class: msg.class,
    name: msg.name,
    sig: msg.sig,
    isStatic: Boolean(msg.is_static),
    args: jsArgs,
    proceed() { return { __dexrs_action: "proceed" }; },
    returnValue(v) { return { __dexrs_action: "return", value: v }; },
    throw(cls, message) { return { __dexrs_action: "throw", class: String(cls), message: message !== undefined ? String(message) : null }; },
  };
  const retSig = parseMethodSig(msg.sig || "()V").ret;
  dexHookDepth++;
  try {
    if (msg.phase === "leave") {
      if (!entry.onLeave) return { op: "dex_hook_reply", action: "proceed" };
      const curRet = wireToJs(msg.retval);
      const out = entry.onLeave(callObj, curRet);
      if (out === undefined) {
        return { op: "dex_hook_reply", action: "proceed" };
      }
      if (out && typeof out === "object" && out.__dexrs_action) {
        if (out.__dexrs_action === "proceed") {
          return { op: "dex_hook_reply", action: "proceed" };
        }
        if (out.__dexrs_action === "return") {
          return { op: "dex_hook_reply", action: "return", value: jsToWire(out.value, retSig) };
        }
      }
      return { op: "dex_hook_reply", action: "return", value: jsToWire(out, retSig) };
    }
    if (!entry.onEnter) return { op: "dex_hook_reply", action: "proceed" };
    const out = entry.onEnter(callObj);
    if (out === undefined) {
      return { op: "dex_hook_reply", action: "proceed" };
    }
    if (out && typeof out === "object" && out.__dexrs_action) {
      if (out.__dexrs_action === "proceed") {
        return { op: "dex_hook_reply", action: "proceed" };
      }
      if (out.__dexrs_action === "throw") {
        return { op: "dex_hook_reply", action: "throw", class: out.class, message: out.message };
      }
      if (out.__dexrs_action === "return") {
        return { op: "dex_hook_reply", action: "return", value: jsToWire(out.value, retSig) };
      }
    }
    return { op: "dex_hook_reply", action: "return", value: jsToWire(out, retSig) };
  } catch (e) {
    return { op: "dex_hook_reply", action: "throw", class: "Ljava/lang/RuntimeException;", message: String(e) };
  } finally {
    dexHookDepth--;
  }
}

function normalizeJniClassName(raw) {
  const s = String(raw || "").trim();
  if (!s.startsWith("[") && s.length >= 3 && s.startsWith("L") && s.endsWith(";")) {
    return s.slice(1, -1).replace(/\./g, "/");
  }
  return s.replace(/\./g, "/");
}

function collectRegisteredNativesPayload(limit = 4096) {
  const registeredNatives = [];
  try {
    for (const r of emu.jni.registeredNatives()) {
      if (limit > 0 && registeredNatives.length >= limit) break;
      const fnNum = typeof r.fnPtr === "bigint" ? r.fnPtr : BigInt(r.fnPtr || 0);
      let modName = "";
      let modOff = null;
      for (const [libName, mod] of loadedModules.entries()) {
        if (mod && mod.base !== undefined && mod.size !== undefined) {
          const base = BigInt(mod.base);
          const size = BigInt(mod.size);
          if (fnNum >= base && fnNum < base + size) {
            modName = libName;
            modOff = "0x" + (fnNum - base).toString(16);
            break;
          }
        }
      }
      registeredNatives.push({
        className: normalizeJniClassName(r.className || ""),
        name: String(r.name || ""),
        sig: String(r.sig !== undefined ? r.sig : (r.signature || "")),
        fnPtr: "0x" + fnNum.toString(16),
        module: modName,
        offset: modOff,
      });
    }
  } catch (_) {}
  return registeredNatives;
}

const EACCES = 13;
const ENOENT = 2;
const ENOTDIR = 20;
const EISDIR = 21;
const S_IFMT = 0o170000;
const S_IFDIR = 0o040000;
const S_IFLNK = 0o120000;

// `stat(2)`, or `lstat(2)` without `follow`: `emu.vfs.stat` says where a link leads.
function envStat(path, follow) {
  let at = path;
  for (let links = 0; links < 40; links++) {
    const st = emu.vfs.stat(at);
    if (!st) return { errno: ENOENT };
    if (st.errno) return { errno: Math.abs(st.errno) };
    if (!st.link) return st;
    if (!follow) {
      return (st.mode & S_IFMT) === S_IFLNK ? st : { ...st, mode: S_IFLNK | 0o777, size: st.link.length };
    }
    if ((st.mode & S_IFMT) !== S_IFLNK) return st;
    at = st.link.startsWith("/") ? st.link : at.slice(0, at.lastIndexOf("/") + 1) + st.link;
  }
  return { errno: 40 };
}

// What native code sees at a path of the device, for Java: the answer, or `{ errno }`.
function envAnswer(msg) {
  const path = String(msg.path);
  const st = envStat(path, msg.op !== "env_stat" || msg.follow);
  if (st.errno) return st;
  const isDir = (st.mode & S_IFMT) === S_IFDIR;
  if (msg.op === "env_stat") {
    const num = (v) => Number(v || 0);
    return {
      stat: {
        mode: num(st.mode), uid: num(st.uid), gid: num(st.gid), size: num(st.size),
        ino: num(st.ino), dev: num(st.dev), mtime: Math.trunc(num(st.mtime)),
        link: msg.follow || !st.link ? null : String(st.link),
      },
    };
  }
  if (msg.op === "env_list") {
    const names = isDir ? emu.vfs.listDir(path) : null;
    return names ? { names } : { errno: isDir ? EACCES : ENOTDIR };
  }
  if (isDir) return { errno: EISDIR };
  const bytes = emu.vfs.readFile(path);
  return bytes ? { data: encodeBytesToWire(bytes) } : { errno: EACCES };
}

// `openat(path, flags)` and `close(fd)` as native code would make them, for a descriptor Java
// hands to it. The page of the two system calls is executable only while one runs: apps look
// for writable code in their memory.
const SYSCALL_CODE = [
  0xd2800708, 0xd4000001, 0xd65f03c0, // mov x8, #56 (openat); svc #0; ret
  0xd2800728, 0xd4000001, 0xd65f03c0, // mov x8, #57 (close); svc #0; ret
];
const PAGE = 0x1000;
let syscallPage = 0;

function guestSyscall(slot, ...callArgs) {
  if (!syscallPage) {
    syscallPage = Math.ceil(emu.mem.allocScratch(2 * PAGE) / PAGE) * PAGE;
    emu.mem.writeBytes(syscallPage, new Uint8Array(new Uint32Array(SYSCALL_CODE).buffer));
  }
  emu.mem.protect(syscallPage, PAGE, "rx");
  try {
    return emu.call(syscallPage + slot * 12, ...callArgs);
  } finally {
    emu.mem.protect(syscallPage, PAGE, "rw");
  }
}

function envOpen(path, flags) {
  const st = envStat(path, true);
  if (st.errno) return st;
  const buf = emu.mem.allocScratch(path.length * 3 + 1);
  emu.mem.writeCString(buf, path);
  const fd = guestSyscall(0, -100, buf, flags, 0);
  emu.mem.free(buf);
  return fd < 0x80000000 ? { fd } : { errno: EACCES };
}

function handleHostOp(msg) {
  if (!msg || msg.op === "quit") {
    return false;
  }

  if (msg.op === "env_read" || msg.op === "env_list" || msg.op === "env_stat") {
    try {
      sendResp({ op: "env_result", ok: true, ...envAnswer(msg) });
    } catch (e) {
      sendResp({ op: "env_result", ok: false, error: String(e) });
    }
    return true;
  }

  if (msg.op === "env_open" || msg.op === "env_close") {
    try {
      const done = msg.op === "env_open" ? envOpen(String(msg.path), Number(msg.flags)) : {};
      if (msg.op === "env_close") guestSyscall(1, Number(msg.fd));
      sendResp({ op: "env_result", ok: true, ...done });
    } catch (e) {
      sendResp({ op: "env_result", ok: false, error: String(e) });
    }
    return true;
  }

  if (msg.op === "vfs_write") {
    try {
      const bytes = msg.b64 !== undefined ? fromBase64(msg.b64) : fromHex(msg.hex || "");
      emu.vfs.writeFile(String(msg.path), bytes);
      sendResp({ op: "vfs_result", ok: true });
    } catch (e) {
      sendResp({ op: "vfs_result", ok: false, error: String(e) });
    }
    return true;
  }

  if (msg.op === "vfs_write_host") {
    try {
      const bytes = fs.readBytes(String(msg.host_path));
      emu.vfs.writeFile(String(msg.path), bytes);
      sendResp({ op: "vfs_result", ok: true });
    } catch (e) {
      sendResp({ op: "vfs_result", ok: false, error: String(e) });
    }
    return true;
  }

  if (msg.op === "vfs_unlink") {
    try {
      const p = String(msg.path);
      emu.vfs.unlink(p);
      sendResp({ op: "vfs_result", ok: true });
    } catch (e) {
      sendResp({ op: "vfs_result", ok: false, error: String(e) });
    }
    return true;
  }

  if (msg.op === "vfs_hide") {
    try {
      const p = String(msg.path);
      emu.vfs.hide(p);
      sendResp({ op: "vfs_result", ok: true });
    } catch (e) {
      sendResp({ op: "vfs_result", ok: false, error: String(e) });
    }
    return true;
  }

  if (msg.op === "vfs_unhide") {
    try {
      unhidePath(String(msg.path));
      sendResp({ op: "vfs_result", ok: true });
    } catch (e) {
      sendResp({ op: "vfs_result", ok: false, error: String(e) });
    }
    return true;
  }

  if (msg.op === "load") {
    try {
      applyRegionSync(msg.regionSync);
      applyArraySync(msg.arraySync);
      reloadSharedMmapFiles();
      frameSlabCursor = 0;
      if (loadedModules.has(msg.lib)) {
        sendResp({
          op: "load_result",
          ok: true,
          already_loaded: true,
          regionDeltas: collectRegionDeltas(),
          arrayUpdates: collectArrayUpdates(),
          registeredNatives: collectRegisteredNativesPayload(),
        });
      } else {
        const fullPath = CONFIG.libsDir + "/" + msg.lib;
        const mod = emu.load(fullPath, msg.path ? { guestPath: msg.path } : {});
        loadedModules.set(msg.lib, mod);
        runNativeHooks(nativeOnLoadHooks, msg.lib, mod);
        const ver = emu.jniOnLoad(mod);
        runNativeHooks(nativeAfterLoadHooks, msg.lib, mod);
        flushSharedMmapFiles();
        frameSlabCursor = 0;
        sendResp({
          op: "load_result",
          ok: true,
          jni_version: ver,
          regionDeltas: collectRegionDeltas(),
          arrayUpdates: collectArrayUpdates(),
          registeredNatives: collectRegisteredNativesPayload(),
        });
      }
    } catch (e) {
      flushSharedMmapFiles();
      frameSlabCursor = 0;
      sendResp({
        op: "load_result",
        ok: false,
        error: String(e),
        regionDeltas: collectRegionDeltas(),
        arrayUpdates: collectArrayUpdates(),
        registeredNatives: collectRegisteredNativesPayload(),
      });
    }
    return true;
  }

  if (msg.op === "call_native") {
    try {
      applyRegionSync(msg.regionSync);
      applyArraySync(msg.arraySync);
      reloadSharedMmapFiles();
      const parsedSig = parseMethodSig(msg.sig || "()V");
      const allArgs = Array.isArray(msg.args) ? msg.args : [];
      const argOffset = !msg.is_static && allArgs.length > 0 ? 1 : 0;
      let thisRef = 0;
      let paramWireArgs = allArgs;
      if (argOffset === 1) {
        thisRef = decodeWireToJniValue(allArgs[0], true);
        paramWireArgs = allArgs.slice(1);
      }

      const wantClass = normalizeJniClassName(msg.class);
      const regs = emu.jni.registeredNatives();
      let exactHit = null;
      for (let i = regs.length - 1; i >= 0; i--) {
        const r = regs[i];
        const rSig = r.sig !== undefined ? r.sig : r.signature;
        if (normalizeJniClassName(r.className) === wantClass && r.name === msg.name && rSig === msg.sig) {
          exactHit = r;
          break;
        }
      }

      let targetAddr = null;
      if (exactHit) {
        targetAddr = exactHit.fnPtr;
      } else {
        targetAddr = findStaticJniSymbol(wantClass, msg.name, msg.sig || "()V");
        if (!targetAddr) {
          throw new Error("native method not registered or exported: " + wantClass + "." + msg.name + msg.sig);
        }
      }

      const secondArg = !msg.is_static && thisRef !== 0 ? thisRef : emu.jni.findClass(msg.class);
      const intArgs = [emu.jni.envPtr, secondArg];
      const fpArgs = [];
      const stackArgs = [];
      const trackedArrays = [];

      const snapshotArray = (ref, sig) => {
        if (sig === "[B" || sig === "[Z") {
          const b = emu.jni.getBytes(ref);
          return b ? new Uint8Array(b) : null;
        }
        if (sig === "[S") {
          const s = emu.jni.getShorts(ref);
          return s ? new Int16Array(s) : null;
        }
        if (sig === "[C") {
          const c = emu.jni.getChars(ref);
          return c ? new Uint16Array(c) : null;
        }
        if (sig === "[I") {
          const x = emu.jni.getInts(ref);
          return x ? new Int32Array(x) : null;
        }
        if (sig === "[J") {
          const x = emu.jni.getLongs(ref);
          return x ? new BigInt64Array(x) : null;
        }
        if (sig === "[F") {
          const x = emu.jni.getFloats(ref);
          return x ? new Float32Array(x) : null;
        }
        if (sig === "[D") {
          const x = emu.jni.getDoubles(ref);
          return x ? new Float64Array(x) : null;
        }
        return null;
      };
      const typedArrayChanged = (a, b) => {
        if (!a || !b || a.length !== b.length) return Boolean(a || b);
        for (let i = 0; i < a.length; i++) {
          if (a[i] !== b[i]) return true;
        }
        return false;
      };

      for (let i = 0; i < paramWireArgs.length; i++) {
        const w = paramWireArgs[i];
        const pSig = parsedSig.params[i] || "";
        if (pSig === "F" || (w && w.t === "float")) {
          const bits = w && w.t === "float" ? (w.bits >>> 0) : f32ToBits(w ? w.v : 0);
          if (fpArgs.length < 8) fpArgs.push(BigInt(bits));
          else stackArgs.push(BigInt(bits));
        } else if (pSig === "D" || (w && w.t === "double")) {
          const bits = w && w.t === "double" ? BigInt.asUintN(64, BigInt(w.bits)) : BigInt(f64ToBitsStr(w ? w.v : 0));
          if (fpArgs.length < 8) fpArgs.push(bits);
          else stackArgs.push(bits);
        } else {
          const val = decodeWireToJniValue(w, true);
          if (
            val &&
            (pSig === "[Z" || pSig === "[B" || pSig === "[S" || pSig === "[C" ||
              pSig === "[I" || pSig === "[J" || pSig === "[F" || pSig === "[D")
          ) {
            const snap = snapshotArray(val, pSig);
            if (snap) trackedArrays.push({ argIndex: i + argOffset, ref: val, sig: pSig, before: snap });
          }
          const u64Val = typeof val === "bigint" ? BigInt.asUintN(64, val) : BigInt.asUintN(64, BigInt(Math.trunc(Number(val) || 0)));
          if (intArgs.length < 8) intArgs.push(u64Val);
          else stackArgs.push(u64Val);
        }
      }

      const outerExc = emu.jni.getException();
      if (outerExc) emu.jni.clearException();

      let retX0;
      let retD0Str;
      let nativeExc = null;
      try {
        const callRes = emu.callAapcs(targetAddr, intArgs, fpArgs, stackArgs);
        retX0 = BigInt(callRes.x0);
        retD0Str = callRes.d0;
        nativeExc = emu.jni.getException();
        if (nativeExc) emu.jni.clearException();
      } finally {
        if (outerExc) emu.jni.throwNew(outerExc.className, outerExc.message || "");
      }

      const mutatedArgs = [];
      for (let i = 0; i < trackedArrays.length; i++) {
        const tr = trackedArrays[i];
        const w = paramWireArgs[tr.argIndex - argOffset];
        if (w && w.arr_id !== undefined && !inForkedChild() && emu.jni.takeDirtyArrays) continue;
        const after = snapshotArray(tr.ref, tr.sig);
        if (after && typedArrayChanged(tr.before, after)) {
          mutatedArgs.push({
            index: tr.argIndex,
            value: encodeJniArgToWire(tr.ref, tr.sig),
          });
        }
      }

      flushSharedMmapFiles();
      frameSlabCursor = 0;
      const decoded = nativeExc ? { t: "void" } : decodeNativeReturn(retX0, parsedSig.ret, retD0Str);
      sendResp({
        op: "call_result",
        ok: true,
        value: decoded,
        mutatedArgs,
        regionDeltas: collectRegionDeltas(),
        arrayUpdates: collectArrayUpdates(),
        exception: nativeExc,
        vfsExports: flushVfsExports(),
        registeredNatives: collectRegisteredNativesPayload(),
      });
    } catch (e) {
      flushSharedMmapFiles();
      frameSlabCursor = 0;
      sendResp({
        op: "call_result",
        ok: false,
        error: String(e),
        regionDeltas: collectRegionDeltas(),
        arrayUpdates: collectArrayUpdates(),
        vfsExports: flushVfsExports(),
        registeredNatives: collectRegisteredNativesPayload(),
      });
    }
    return true;
  }

  if (msg.op === "thread_dump") {
    let threads;
    try {
      threads = emu.threads.dump();
    } catch (e) {
      threads = "Native snapshot unavailable: " + String(e);
    }
    sendResp({ op: "thread_dump_result", threads });
    return true;
  }

  if (msg.op === "step_native") {
    try {
      applyRegionSync(msg.regionSync);
      applyArraySync(msg.arraySync);
      reloadSharedMmapFiles();
      const step = emu.threads.step(msg.quantum);
      // Timers are in the native monotonic epoch. Convert before rounding so
      // host-side realtime offsets and sub-millisecond deadlines are preserved.
      let deadlineMs = null;
      if (step.earliestDeadlineNs != null) {
        const t = emu.vfs.timeInfo();
        const wall = t.realtimeNs + BigInt(step.earliestDeadlineNs) - t.unixNs;
        deadlineMs = Number((wall + NS_PER_MS - 1n) / NS_PER_MS);
      }
      flushSharedMmapFiles();
      frameSlabCursor = 0;
      sendResp({
        op: "step_result",
        ...step,
        deadlineMs,
        regionDeltas: collectRegionDeltas(),
        arrayUpdates: collectArrayUpdates(),
        vfsExports: flushVfsExports(),
      });
    } catch (e) {
      flushSharedMmapFiles();
      frameSlabCursor = 0;
      sendResp({ op: "step_result", error: String(e), regionDeltas: collectRegionDeltas(), arrayUpdates: collectArrayUpdates() });
    }
    return true;
  }

  if (msg.op === "scan_dex") {
    try {
      const dexes = scanGuestDexes();
      sendResp({ op: "scan_dex_result", ok: true, dexes });
    } catch (e) {
      sendResp({ op: "scan_dex_result", ok: false, error: String(e) });
    }
    return true;
  }

  if (msg.op === "diag") {
    try {
      const report = emu.diag.report();
      if (report && report.missingJni) {
        for (const sig of handledJniSigs) {
          delete report.missingJni[sig];
        }
      }
      const registeredNatives = collectRegisteredNativesPayload();
      emu.diag.clear();
      sendResp({ op: "diag_result", ok: true, report, registeredNatives });
    } catch (e) {
      sendResp({ op: "diag_result", ok: false, error: String(e) });
    }
    return true;
  }

  sendResp({ op: "error", ok: false, error: "unknown op: " + String(msg.op) });
  return true;
}
