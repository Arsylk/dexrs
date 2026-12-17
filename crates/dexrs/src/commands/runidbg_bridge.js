const reqPath = args[0];
const respPath = args[1];

const emu = Emu.create({
  packageName: CONFIG.packageName,
  device: CONFIG.device,
  searchPaths: [CONFIG.libsDir],
  realClock: false,
});
if (CONFIG.rootfsDir && typeof emu.vfs.mountRoot === "function") {
  emu.vfs.mountRoot(CONFIG.rootfsDir);
}
if (Array.isArray(CONFIG.initialWhiteouts) && typeof emu.vfs.hide === "function") {
  for (let i = 0; i < CONFIG.initialWhiteouts.length; i++) {
    emu.vfs.hide(String(CONFIG.initialWhiteouts[i]));
  }
}
emu.diag.enable();
emu.setLimits({ timeoutMs: Number(CONFIG.timeoutMs), maxInstructions: Number(CONFIG.maxInstructions) });

// Packer-compat: some APKs read `ro.arch` / sdk props and mprotect() their sections
// (runidbg HLE lacks mprotect). Provide the properties and stub mprotect before any load.
try { emu.vfs.setProperty("ro.arch", "arm64"); } catch (_) {}
try { emu.vfs.setProperty("ro.build.version.sdk", String(CONFIG.sdkInt || 34)); } catch (_) {}
try { emu.hook.importReplace("mprotect", () => 0); } catch (_) {}

if (CONFIG.apkHostPath && Array.isArray(CONFIG.apkMountPaths) && CONFIG.apkMountPaths.length > 0) {
  const apkBytes = fs.readBytes(CONFIG.apkHostPath);
  for (let i = 0; i < CONFIG.apkMountPaths.length; i++) {
    emu.vfs.writeFile(String(CONFIG.apkMountPaths[i]), apkBytes);
  }
}

const loadedModules = new Map();
const bridgeIdToJniRef = new Map();
const jniRefToBridgeId = new Map();
const handledJniSigs = new Set();
const seenDexSigs = new Set();
let nextDexDumpIdx = 0;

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
  const MAX_SCAN_BYTES = 64 * 1024 * 1024;
  const MAX_SCAN_HITS = 16;
  const MAX_DEX_SIZE = 16 * 1024 * 1024;
  const DEX_HEADER_SIZE = 0x70;
  const DEX_ENDIAN_TAG = 0x12345678;

  const ranges = [];
  let heapBase = 0x50000000;
  let heapLen = 0x02000000;
  try {
    const layout = emu.mem.heapLayout(0);
    if (layout && layout.heapBaseHex) {
      const parsedBase = parseInt(layout.heapBaseHex, 16);
      if (Number.isFinite(parsedBase) && parsedBase > 0) heapBase = parsedBase;
    }
    if (layout && typeof layout.heapHighWater === "number" && layout.heapHighWater >= 0) {
      heapLen = Math.min(Math.max(layout.heapHighWater + 0x100000, 0x400000), 32 * 1024 * 1024);
    }
  } catch (_) {}
  ranges.push([heapBase, heapLen]);

  let scannedBudget = MAX_SCAN_BYTES - Math.min(heapLen, MAX_SCAN_BYTES);
  try {
    const mods = emu.modules();
    for (let i = 0; i < mods.length && scannedBudget > 0; i++) {
      const m = mods[i];
      if (m && m.base >= 0x40000000 && m.base < 0x50000000 && m.size > 0) {
        const len = Math.min(m.size, MAX_DEX_SIZE, scannedBudget);
        if (len >= DEX_HEADER_SIZE) {
          ranges.push([m.base, len]);
          scannedBudget -= len;
        }
      }
    }
  } catch (_) {}
  if (scannedBudget >= 0x00800000) {
    ranges.push([0x70000000, 0x00800000]);
    scannedBudget -= 0x00800000;
  }
  // Anonymous mmap pool (0x58000000..0x5c000000): `emu.mem.scan` skips unmapped holes natively.
  ranges.push([0x58000000, 0x04000000]);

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
      try {
        raw = emu.mem.readBytes(addr, fileSize);
      } catch (_) {
        continue;
      }
      if (!raw || raw.length !== fileSize) continue;
      const computed = adler32Dex(raw);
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
  fs.writeText(respPath, JSON.stringify(obj));
}

function recvReq() {
  return JSON.parse(fs.readText(reqPath));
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
    if ((desc && desc.kind === "string") || paramSig === "Ljava/lang/String;") {
      const s = emu.jni.getString(ref);
      if (s !== null) return { t: "string", v: s };
    }
    if ((desc && desc.kind === "boolean[]") || paramSig === "[Z") {
      const b = emu.jni.getBytes(ref);
      if (b !== null) return { t: "booleans", v: Array.from(b, (x) => x !== 0) };
    }
    if ((desc && desc.kind === "byte[]") || paramSig === "[B") {
      const b = emu.jni.getBytes(ref);
      if (b !== null) return { t: "bytes", hex: hex(b) };
    }
    if ((desc && desc.kind === "int[]") || paramSig === "[I") {
      const ints = emu.jni.getInts(ref);
      if (ints !== null) return { t: "ints", v: Array.from(ints) };
    }
    if ((desc && desc.kind === "char[]") || paramSig === "[C") {
      const chars = emu.jni.getChars(ref);
      if (chars !== null) return { t: "chars", v: Array.from(chars) };
    }
    if ((desc && desc.kind === "long[]") || paramSig === "[J") {
      const longs = emu.jni.getLongs(ref);
      if (longs !== null) return { t: "longs", v: Array.from(longs, (x) => x.toString()) };
    }
    if (paramSig === "[Ljava/lang/String;") {
      const arr = emu.jni.getStringArray(ref);
      if (arr !== null) return { t: "strings", ty: "[Ljava/lang/String;", v: arr };
    }
    const ty = desc && desc.className ? ("L" + desc.className + ";") : (paramSig || "Ljava/lang/Object;");
    return { t: "object", ty };
  }
  return { t: "null", ty: paramSig || "Ljava/lang/Object;" };
}

function decodeWireToJniValue(w, forNativeArg) {
  if (!w || w.t === "void") return forNativeArg ? 0 : null;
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
    case "booleans":
      return emu.jni.newByteArray(Uint8Array.from(w.v, (b) => (b ? 1 : 0)));
    case "ints":
      return emu.jni.newIntArray(w.v);
    case "chars":
      return emu.jni.newCharArray(w.v);
    case "longs":
      return emu.jni.newLongArray(w.v.map((s) => BigInt(s)));
    case "strings":
      return emu.jni.newStringArray(w.v.map((s) => (s === null ? "" : String(s))));
    case "class":
      return emu.jni.findClass(dexToSlash(w.ty));
    case "object": {
      if (w.bridge_id !== undefined && bridgeIdToJniRef.has(w.bridge_id)) {
        return bridgeIdToJniRef.get(w.bridge_id);
      }
      const ref = emu.jni.newObject(dexToSlash(w.ty));
      const refKey = typeof ref === "bigint" ? Number(ref) : ref;
      if (w.bridge_id !== undefined) {
        bridgeIdToJniRef.set(w.bridge_id, refKey);
        jniRefToBridgeId.set(refKey, w.bridge_id);
      }
      return refKey;
    }
    default:
      return forNativeArg ? 0 : null;
  }
}

function decodeNativeReturn(retVal, retSig) {
  if (!retSig || retSig === "V") return { t: "void" };
  if (retSig === "Z") return { t: "bool", v: (Number(retVal) & 1) !== 0 };
  if (retSig === "B") return { t: "byte", v: (Number(retVal) << 24) >> 24 };
  if (retSig === "S") return { t: "short", v: (Number(retVal) << 16) >> 16 };
  if (retSig === "C") return { t: "char", v: Number(retVal) & 0xffff };
  if (retSig === "I") return { t: "int", v: Number(retVal) | 0 };
  if (retSig === "J") {
    const x0 = BigInt.asIntN(64, emu.regs.get64("x0"));
    return { t: "long", v: x0.toString() };
  }
  if (retSig === "F" || retSig === "D") {
    throw new Error("floating-point native JNI arguments/returns are not supported by runidbg bridge");
  }
  if (!retVal || retVal === 0 || retVal === 0n) {
    return { t: "null", ty: retSig };
  }
  const key = typeof retVal === "bigint" ? Number(retVal) : retVal;
  if (jniRefToBridgeId.has(key)) {
    return { t: "object", ty: retSig, bridge_id: jniRefToBridgeId.get(key) };
  }
  const desc = emu.jni.describeObject(key);
  if (retSig === "Ljava/lang/String;" || (desc && desc.kind === "string")) {
    const s = emu.jni.getString(key);
    return s === null ? { t: "null", ty: retSig } : { t: "string", v: s };
  }
  if (retSig === "[Z" || (desc && desc.kind === "boolean[]")) {
    const b = emu.jni.getBytes(key);
    return b === null ? { t: "null", ty: retSig } : { t: "booleans", v: Array.from(b, (x) => x !== 0) };
  }
  if (retSig === "[B" || (desc && desc.kind === "byte[]")) {
    const b = emu.jni.getBytes(key);
    return b === null ? { t: "null", ty: retSig } : { t: "bytes", hex: hex(b) };
  }
  if (retSig === "[I" || (desc && desc.kind === "int[]")) {
    const ints = emu.jni.getInts(key);
    return ints === null ? { t: "null", ty: retSig } : { t: "ints", v: Array.from(ints) };
  }
  if (retSig === "[C" || (desc && desc.kind === "char[]")) {
    const chars = emu.jni.getChars(key);
    return chars === null ? { t: "null", ty: retSig } : { t: "chars", v: Array.from(chars) };
  }
  if (retSig === "[J" || (desc && desc.kind === "long[]")) {
    const longs = emu.jni.getLongs(key);
    return longs === null ? { t: "null", ty: retSig } : { t: "longs", v: Array.from(longs, (x) => x.toString()) };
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

emu.jni.onUnhandled((info) => {
  const parsedSig = parseMethodSig(info.sig || "");
  const rawArgs = Array.isArray(info.args) ? info.args : [];
  const wireArgs = [];
  for (let i = 0; i < rawArgs.length; i++) {
    const pSig = parsedSig.params[i] || (info.sig && !info.sig.startsWith("(") ? info.sig : "Ljava/lang/Object;");
    wireArgs.push(encodeJniArgToWire(rawArgs[i], pSig));
  }
  const thisObj = info.thisObj ? (typeof info.thisObj === "bigint" ? Number(info.thisObj) : info.thisObj) : 0;
  const thisBridgeId = jniRefToBridgeId.has(thisObj) ? jniRefToBridgeId.get(thisObj) : null;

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

  sendResp({
    op: "jni_callback",
    kind: info.kind,
    className: info.className,
    thisObj: thisObj,
    thisBridgeId: thisBridgeId,
    name: info.name,
    sig: info.sig,
    isStatic: Boolean(info.isStatic),
    args: wireArgs,
  });

  let reply;
  while (true) {
    const incoming = recvReq();
    if (incoming && incoming.op === "dex_hook") {
      sendResp(handleDexHook(incoming));
      continue;
    }
    reply = incoming;
    break;
  }
  if (reply && Array.isArray(reply.whiteouts) && typeof emu.vfs.hide === "function") {
    for (let i = 0; i < reply.whiteouts.length; i++) {
      try { emu.vfs.hide(String(reply.whiteouts[i])); } catch (_) {}
    }
  }
  if (!reply || !reply.ok) {
    return undefined;
  }
  handledJniSigs.add(info.className + "." + info.name + info.sig);
  return decodeWireToJniValue(reply.value, false);
});

const nativeOnLoadHooks = [];
const nativeAfterLoadHooks = [];
const dexHookRegistry = [];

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
    case "ints":
    case "shorts":
    case "chars":
    case "booleans":
    case "strings": return Array.isArray(w.v) ? w.v.slice() : [];
    case "longs": return Array.isArray(w.v) ? w.v.map((x) => BigInt(x)) : [];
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
  if (val instanceof Uint8Array) return { t: "bytes", hex: hex(val) };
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
      return { t: "bytes", hex: hex(u) };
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
  }
}

function handleHostOp(msg) {
  if (!msg || msg.op === "quit") {
    return false;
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
      if (typeof emu.vfs.unlink === "function") {
        emu.vfs.unlink(p);
      } else if (typeof emu.vfs.removeFile === "function") {
        emu.vfs.removeFile(p);
      } else if (typeof emu.vfs.deleteFile === "function") {
        emu.vfs.deleteFile(p);
      } else {
        emu.vfs.writeFile(p, new Uint8Array(0));
      }
      sendResp({ op: "vfs_result", ok: true });
    } catch (e) {
      sendResp({ op: "vfs_result", ok: false, error: String(e) });
    }
    return true;
  }

  if (msg.op === "vfs_hide") {
    try {
      const p = String(msg.path);
      if (typeof emu.vfs.hide === "function") {
        emu.vfs.hide(p);
      } else if (typeof emu.vfs.unlink === "function") {
        emu.vfs.unlink(p);
      }
      sendResp({ op: "vfs_result", ok: true });
    } catch (e) {
      sendResp({ op: "vfs_result", ok: false, error: String(e) });
    }
    return true;
  }

  if (msg.op === "load") {
    try {
      if (loadedModules.has(msg.lib)) {
        sendResp({ op: "load_result", ok: true, already_loaded: true });
      } else {
        const fullPath = CONFIG.libsDir + "/" + msg.lib;
        // Expose the staged .so to the guest VFS at /data/local/tmp/<lib> so a self-ELF
        // parser (dladdr + fopen /data/local/tmp/...) can read its section headers.
        try { emu.vfs.writeFile("/data/local/tmp/" + msg.lib, fs.readBytes(fullPath)); } catch (_) {}
        const mod = emu.load(fullPath);
        loadedModules.set(msg.lib, mod);
        runNativeHooks(nativeOnLoadHooks, msg.lib, mod);
        const ver = emu.jniOnLoad(mod);
        runNativeHooks(nativeAfterLoadHooks, msg.lib, mod);
        sendResp({ op: "load_result", ok: true, jni_version: ver });
      }
    } catch (e) {
      sendResp({ op: "load_result", ok: false, error: String(e) });
    }
    return true;
  }

  if (msg.op === "call_native") {
    try {
      const parsedSig = parseMethodSig(msg.sig || "()V");
      const allArgs = Array.isArray(msg.args) ? msg.args : [];
      let thisRef = 0;
      let paramWireArgs = allArgs;
      if (!msg.is_static && allArgs.length > 0) {
        thisRef = decodeWireToJniValue(allArgs[0], true);
        paramWireArgs = allArgs.slice(1);
      }
      const hasFloatArg =
        parsedSig.params.some((p) => p === "F" || p === "D") ||
        paramWireArgs.some((a) => a && (a.t === "float" || a.t === "double"));
      const hasFloatRet = parsedSig.ret === "F" || parsedSig.ret === "D";
      if (hasFloatArg || hasFloatRet) {
        sendResp({
          op: "call_result",
          ok: false,
          error: "floating-point native JNI arguments/returns are not supported by runidbg bridge",
        });
        return true;
      }
      const jniArgs = paramWireArgs.map((a) => decodeWireToJniValue(a, true));

      const regs = emu.jni.registeredNatives();
      const exactHit = regs.find(
        (r) =>
          r.className === msg.class &&
          r.name === msg.name &&
          (r.sig !== undefined ? r.sig : r.signature) === msg.sig
      );

      let targetAddr = null;
      if (exactHit) {
        targetAddr = exactHit.fnPtr;
      } else {
        targetAddr = findStaticJniSymbol(msg.class, msg.name, msg.sig || "()V");
        if (!targetAddr) {
          throw new Error("native method not registered or exported: " + msg.class + "." + msg.name + msg.sig);
        }
      }

      const secondArg = !msg.is_static && thisRef !== 0 ? thisRef : emu.jni.findClass(msg.class);
      // runidbg's `emu.call` marshals JS arguments through f64 (`toAddr`), which truncates
      // negative or > 2^53 64-bit `long` values. Patch `x2..x7` via a one-shot entry hook
      // using exact 64-bit BigInt `ctx.setReg` so every bit of every `long` arrives intact.
      const bigIntFixups = [];
      for (let i = 0; i < jniArgs.length && i < 6; i++) {
        const a = jniArgs[i];
        if (typeof a === "bigint" && a > 9007199254740991n) {
          bigIntFixups.push(["x" + (i + 2), BigInt.asIntN(64, a)]);
        }
      }
      let ret;
      let entryHook = null;
      if (bigIntFixups.length > 0 && emu.backend === "unicorn") {
        entryHook = emu.hook.code(
          targetAddr,
          (ctx) => {
            for (let i = 0; i < bigIntFixups.length; i++) {
              ctx.setReg(bigIntFixups[i][0], bigIntFixups[i][1]);
            }
          },
          { once: true }
        );
      }
      try {
        ret = emu.call(targetAddr, emu.jni.envPtr, secondArg, ...jniArgs);
      } finally {
        if (entryHook) {
          entryHook.detach();
        }
      }

      const decoded = decodeNativeReturn(ret, parsedSig.ret);
      sendResp({ op: "call_result", ok: true, value: decoded, vfsExports: flushVfsExports() });
    } catch (e) {
      sendResp({ op: "call_result", ok: false, error: String(e), vfsExports: flushVfsExports() });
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
      const registeredNatives = [];
      try {
        for (const r of emu.jni.registeredNatives()) {
          if (registeredNatives.length >= 256) break;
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
            className: String(r.className || ""),
            name: String(r.name || ""),
            sig: String(r.sig !== undefined ? r.sig : (r.signature || "")),
            fnPtr: "0x" + fnNum.toString(16),
            module: modName,
            offset: modOff,
          });
        }
      } catch (_) {}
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
