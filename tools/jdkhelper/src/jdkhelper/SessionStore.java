package jdkhelper;

import java.io.BufferedReader;
import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.Closeable;
import java.io.DataInputStream;
import java.io.EOFException;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.io.Reader;
import java.io.Writer;
import java.lang.reflect.Array;
import java.lang.reflect.Modifier;
import java.math.BigInteger;
import java.nio.charset.StandardCharsets;
import java.security.Key;
import java.security.PrivateKey;
import java.security.PublicKey;
import java.util.ArrayList;
import java.util.BitSet;
import java.util.Collection;
import java.util.IdentityHashMap;
import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.zip.Deflater;
import java.util.zip.Inflater;
import java.util.zip.ZipInputStream;

import javax.crypto.SecretKey;

/**
 * Protocol v2 stateful JVM session store ({@code docs/VM.md} §4): manages up to
 * {@link #MAX_SESSIONS} isolated sessions, each holding up to {@link #MAX_HANDLES_PER_SESSION}
 * live object handles and at most {@link #MAX_SESSION_BYTES} bytes of tracked I/O and
 * decompression output. Every member invocation is checked against {@link Whitelist} (never
 * allowing filesystem, network, process, classloader, or arbitrary reflection access) and runs
 * with bounded output buffers so zip bombs and oversized collections are refused without OOM.
 */
final class SessionStore {
    /** Maximum concurrently open sessions. */
    static final int MAX_SESSIONS = 4;
    /** Maximum live object handles in one session. */
    static final int MAX_HANDLES_PER_SESSION = 256;
    /** Maximum cumulative bytes read/written/inflated per session (128 MiB). */
    static final long MAX_SESSION_BYTES = 128L << 20;
    /** Maximum elements or initial capacity for in-memory collections. */
    static final int MAX_COLLECTION_SIZE = 1 << 16;
    /** Maximum bit index or initial bit count for {@link java.util.BitSet}. */
    static final int MAX_BITSET_BITS = 1 << 20;
    /** Maximum iteration count for {@link javax.crypto.spec.PBEKeySpec}. */
    static final int MAX_PBE_ITERATIONS = 1_000_000;
    /** Maximum length of a serialized exception message. */
    static final int MAX_THREW_MESSAGE = 4096;
    /** Per-call wall-clock budget for bounded streaming loops (5 seconds). */
    static final long CALL_DEADLINE_NS = 5_000_000_000L;

    private static final int CHUNK_SIZE = 8192;

    private long nextSessionId = 1;
    private final Map<Long, Session> sessions = new LinkedHashMap<>();

    /** One isolated session with its handle table and byte accounting. */
    private static final class Session {
        final Exec.Api api;
        long nextHandleId = 1;
        long bytesUsed = 0;
        final Map<Long, Object> handles = new LinkedHashMap<>();
        final IdentityHashMap<Object, Long> reverseHandles = new IdentityHashMap<>();

        Session(Exec.Api api) {
            this.api = api;
        }

        long remainingBytes() {
            return Math.max(0L, MAX_SESSION_BYTES - bytesUsed);
        }

        void chargeBytes(long n) throws Wire.Refusal {
            if (n < 0) {
                return;
            }
            if (n > MAX_SESSION_BYTES - bytesUsed) {
                throw new Wire.Refusal("session byte cap exceeded (" + (MAX_SESSION_BYTES >> 20) + " MiB)");
            }
            bytesUsed += n;
        }

        long allocateHandle(Object obj) throws Wire.Refusal {
            Long existing = reverseHandles.get(obj);
            if (existing != null) {
                return existing;
            }
            if (handles.size() >= MAX_HANDLES_PER_SESSION) {
                closeResource(obj);
                throw new Wire.Refusal("session handle cap exceeded (max " + MAX_HANDLES_PER_SESSION + ")");
            }
            long hid = nextHandleId++;
            handles.put(hid, obj);
            reverseHandles.put(obj, hid);
            return hid;
        }

        void closeAll() {
            for (Object v : handles.values()) {
                closeResource(v);
            }
            handles.clear();
            reverseHandles.clear();
        }
    }

    private static void closeResource(Object v) {
        try {
            if (v instanceof Closeable) {
                ((Closeable) v).close();
            } else if (v instanceof Inflater) {
                ((Inflater) v).end();
            } else if (v instanceof Deflater) {
                ((Deflater) v).end();
            }
        } catch (Throwable ignored) {
            // Best-effort cleanup on close or handle-cap rejection.
        }
    }

    /** Handles {@code session_open}: returns {@code {"session": s}} or a refusal. */
    Map<String, Object> open(Map<String, Object> frame) {
        try {
            Object apiObj = frame.get("api");
            Exec.Api api = apiObj == null ? new Exec.Api(21, Unicode.KNOWN_API) : Exec.api(apiObj);
            if (sessions.size() >= MAX_SESSIONS) {
                return Exec.refused("too many open sessions (max " + MAX_SESSIONS + ")");
            }
            long id = nextSessionId++;
            sessions.put(id, new Session(api));
            Map<String, Object> m = new LinkedHashMap<>();
            m.put("session", id);
            return m;
        } catch (Wire.Refusal r) {
            return Exec.refused(r.getMessage());
        }
    }

    /** Handles {@code session_close}: releases all handles and returns {@code {"closed": true}}. */
    Map<String, Object> close(Map<String, Object> frame) {
        Object sidObj = frame.get("session");
        if (!(sidObj instanceof Long) || (Long) sidObj < 1) {
            return Exec.refused("malformed request: missing or invalid session id");
        }
        Session removed = sessions.remove((Long) sidObj);
        if (removed != null) {
            removed.closeAll();
        }
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("closed", Boolean.TRUE);
        return m;
    }

    /** Closes every open session (called when the server loop ends). */
    void closeAll() {
        for (Session s : sessions.values()) {
            s.closeAll();
        }
        sessions.clear();
    }

    /** Handles {@code session_call}: invokes a whitelisted member within an open session. */
    Map<String, Object> call(Map<String, Object> frame) {
        try {
            Object sidObj = frame.get("session");
            if (!(sidObj instanceof Long)) {
                throw new Wire.Refusal("malformed request: missing session id");
            }
            long sid = (Long) sidObj;
            Session session = sessions.get(sid);
            if (session == null) {
                throw new Wire.Refusal("unknown or closed session " + sid);
            }
            String[] m = Wire.member(frame);
            if (!m[2].startsWith("(")) {
                throw new Wire.Refusal("malformed request: the member is not a method");
            }
            Whitelist.Row row = Whitelist.find(
                    m[0], m[1], m[2], Whitelist.SESSION | Whitelist.CALL | Whitelist.BUILD);
            if (!frame.containsKey("receiver") || !frame.containsKey("args")) {
                throw new Wire.Refusal("malformed request: no receiver or args");
            }
            Object rj = frame.get("receiver");
            Wire.Val receiver = rj == null ? null : Wire.decodeSession(rj, 0);
            List<Wire.Val> args = Wire.sessionValues(frame.get("args"), 0);

            Exec.Budget budget = new Exec.Budget();
            Object target = null;
            if (row.isConstructor() || row.isStatic()) {
                if (receiver != null) {
                    throw new Wire.Refusal(row.key() + " takes no receiver");
                }
            } else {
                if (receiver == null || receiver.kind == Wire.Kind.NULL) {
                    throw new Wire.Refusal(row.key() + " needs a receiver that is not null");
                }
                target = resolveArg(receiver, row.cls, session, budget);
            }
            List<String> ps = Wire.params(row.desc);
            if (ps == null || ps.size() != args.size()) {
                throw new Wire.Refusal(row.key() + " takes " + (ps == null ? 0 : ps.size()) + " arguments");
            }
            Object[] jargs = new Object[ps.size()];
            for (int i = 0; i < jargs.length; i++) {
                jargs[i] = resolveArg(args.get(i), ps.get(i), session, budget);
            }

            if (mayAllocateNewHandle(row) && session.handles.size() >= MAX_HANDLES_PER_SESSION) {
                throw new Wire.Refusal("session handle cap exceeded (max " + MAX_HANDLES_PER_SESSION + ")");
            }
            long deadlineNs = System.nanoTime() + CALL_DEADLINE_NS;
            Object result = invokeSession(row, target, jargs, session, deadlineNs);
            if (result == Exec.VOID) {
                Map<String, Object> reply = new LinkedHashMap<>();
                reply.put("reply", "void");
                return reply;
            }
            String ret = row.isConstructor() ? row.cls : Wire.returns(row.desc);
            Object encoded = encodeResult(ret, result, session);
            Map<String, Object> reply = new LinkedHashMap<>();
            reply.put("reply", "value");
            reply.put("value", encoded);
            return reply;
        } catch (Wire.Refusal r) {
            return Exec.refused(r.getMessage());
        } catch (Exec.Threw t) {
            return threw(t.cls, t.message);
        } catch (StackOverflowError e) {
            return Exec.refused("stack overflow");
        }
    }

    private static boolean mayAllocateNewHandle(Whitelist.Row row) {
        if (row.isConstructor()) {
            return true;
        }
        String name = row.name;
        if (name.equals("getInstance") || name.equals("generateSecret")
                || name.equals("generatePublic") || name.equals("generatePrivate")
                || name.equals("compile") || name.equals("matcher")
                || name.equals("valueOf") || name.equals("iterator")
                || name.equals("subList") || name.equals("getNextEntry")) {
            return true;
        }
        return row.cls.equals("Ljava/util/BitSet;") && name.equals("get")
                && row.desc.equals("(II)Ljava/util/BitSet;");
    }

    private static Map<String, Object> threw(String cls, String message) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("reply", "threw");
        m.put("class", cls);
        if (message != null) {
            m.put("message", message.length() > MAX_THREW_MESSAGE
                    ? message.substring(0, MAX_THREW_MESSAGE) : message);
        }
        return m;
    }

    // -----------------------------------------------------------------------------------
    // Argument decoding & handle lookup

    private static Object resolveArg(Wire.Val v, String paramDesc, Session session, Exec.Budget budget)
            throws Wire.Refusal, Exec.Threw {
        if (v.size() > Exec.MAX_SIZE) {
            throw new Wire.Refusal("an argument longer than 2^" + Integer.numberOfTrailingZeros(Exec.MAX_SIZE) + " elements");
        }
        switch (v.kind) {
            case HANDLE: {
                if (paramDesc.length() == 1) {
                    throw new Wire.Refusal("a handle where " + paramDesc + " is declared");
                }
                long hid = (Long) v.v;
                Object obj = session.handles.get(hid);
                if (obj == null) {
                    throw new Wire.Refusal("unknown handle " + hid + " in session");
                }
                if (!Whitelist.classOf(paramDesc).isInstance(obj)) {
                    throw new Wire.Refusal("handle " + hid + " (" + v.desc + ") is not a " + paramDesc);
                }
                return obj;
            }
            case PRIM:
                if (!v.desc.equals(paramDesc) && !paramDesc.equals("Ljava/lang/Object;")) {
                    throw new Wire.Refusal("a " + v.desc + " value where " + paramDesc + " is declared");
                }
                return v.v;
            case STRING:
                if (!paramDesc.equals("Ljava/lang/String;")
                        && !paramDesc.equals("Ljava/lang/CharSequence;")
                        && !paramDesc.equals("Ljava/lang/Object;")) {
                    throw new Wire.Refusal("a string where " + paramDesc + " is declared");
                }
                return v.v;
            case NULL:
                if (paramDesc.length() == 1) {
                    throw new Wire.Refusal("null where " + paramDesc + " is declared");
                }
                return null;
            case PRIM_ARRAY:
                if (!v.desc.equals(paramDesc) && !paramDesc.equals("Ljava/lang/Object;")) {
                    throw new Wire.Refusal("a " + v.desc + " where " + paramDesc + " is declared");
                }
                return v.v;
            case CLASS:
                if (!paramDesc.equals("Ljava/lang/Class;") && !paramDesc.equals("Ljava/lang/Object;")) {
                    throw new Wire.Refusal("a class where " + paramDesc + " is declared");
                }
                return Whitelist.classOf((String) v.v);
            case OBJECT: {
                if (!paramDesc.startsWith("L")) {
                    throw new Wire.Refusal("an object where " + paramDesc + " is declared");
                }
                Object o = Exec.build((Wire.Recipe) v.v, session.api, budget);
                if (!Whitelist.classOf(paramDesc).isInstance(o)) {
                    throw new Wire.Refusal("a " + v.desc + " where " + paramDesc + " is declared");
                }
                return o;
            }
            default:
                throw new Wire.Refusal("a " + v.kind.name().toLowerCase(Locale.ROOT).replace('_', ' ')
                        + " value cannot cross to the helper");
        }
    }

    // -----------------------------------------------------------------------------------
    // Invocation & resource guards

    private static final Object UNHANDLED = new Object();

    private static Object invokeSession(
            Whitelist.Row row, Object target, Object[] args, Session session, long deadlineNs)
            throws Wire.Refusal, Exec.Threw {
        switch (row.family) {
            case IO_MEM:
                return invokeIoMem(row, target, args, session, deadlineNs);
            case ZIP:
                return invokeZip(row, target, args, session, deadlineNs);
            case CRYPTO_EXT:
            case CIPHER:
            case MAC:
            case DIGEST:
            case KEYSPEC:
                return invokeCrypto(row, target, args, session);
            case COLLECTIONS:
                return invokeCollection(row, target, args, session);
            case REGEX:
                if (row.cls.equals("Ljava/util/regex/Pattern;")
                        || row.cls.equals("Ljava/util/regex/Matcher;")) {
                    return invokeRegexSession(row, target, args);
                }
                return Exec.apply(row, target, args, session.api);
            default:
                return Exec.apply(row, target, args, session.api);
        }
    }

    private static Object invokeRegexSession(Whitelist.Row row, Object target, Object[] args)
            throws Wire.Refusal, Exec.Threw {
        Object[] callArgs = args.clone();
        if (row.cls.equals("Ljava/util/regex/Pattern;")) {
            if (row.name.equals("compile") || row.name.equals("matches")) {
                if (callArgs[0] instanceof String && ((String) callArgs[0]).length() > Regex.MAX_PATTERN) {
                    throw new Wire.Refusal("pattern longer than " + Regex.MAX_PATTERN + " characters");
                }
            }
            if (row.name.equals("matches") && callArgs[1] instanceof CharSequence) {
                CharSequence cs = (CharSequence) callArgs[1];
                if (cs.length() > Regex.MAX_INPUT) {
                    throw new Wire.Refusal("input longer than " + Regex.MAX_INPUT + " characters");
                }
                callArgs[1] = new Regex.Budgeted(cs.toString(), Regex.BUDGET);
            } else if ((row.name.equals("matcher") || row.name.equals("split"))
                    && callArgs[0] instanceof CharSequence) {
                CharSequence cs = (CharSequence) callArgs[0];
                if (cs.length() > Regex.MAX_INPUT) {
                    throw new Wire.Refusal("input longer than " + Regex.MAX_INPUT + " characters");
                }
                callArgs[0] = new Regex.Budgeted(cs.toString(), Regex.BUDGET);
            }
        } else if (row.cls.equals("Ljava/util/regex/Matcher;")) {
            if (row.name.equals("reset") && callArgs.length == 1 && callArgs[0] instanceof CharSequence) {
                CharSequence cs = (CharSequence) callArgs[0];
                if (cs.length() > Regex.MAX_INPUT) {
                    throw new Wire.Refusal("input longer than " + Regex.MAX_INPUT + " characters");
                }
                callArgs[0] = new Regex.Budgeted(cs.toString(), Regex.BUDGET);
            }
        }
        try {
            Object res = Exec.reflect(row, target, callArgs);
            if (res instanceof String && ((String) res).length() > Exec.MAX_SIZE) {
                throw new Wire.Refusal("regex result exceeds size limit");
            }
            if (res instanceof String[] && ((String[]) res).length > MAX_COLLECTION_SIZE) {
                throw new Wire.Refusal("regex split exceeds collection limit");
            }
            return res;
        } catch (Regex.BudgetExceeded e) {
            throw new Wire.Refusal(e.getMessage());
        }
    }

    private static Object invokeInputStream(
            Whitelist.Row row, InputStream is, Object[] args, String sig, Session session, long deadlineNs)
            throws Wire.Refusal, Exec.Threw {
        switch (sig) {
            case "read()I": {
                if (session.remainingBytes() < 1) {
                    throw new Wire.Refusal("session byte cap exceeded (" + (MAX_SESSION_BYTES >> 20) + " MiB)");
                }
                Object r = Exec.reflect(row, is, args);
                if ((Integer) r >= 0) {
                    session.chargeBytes(1);
                }
                return r;
            }
            case "read([B)I": {
                if (args[0] == null) {
                    return Exec.reflect(row, is, args);
                }
                byte[] buf = (byte[]) args[0];
                if (buf.length == 0) {
                    return Exec.reflect(row, is, args);
                }
                if (buf.length > session.remainingBytes()) {
                    throw new Wire.Refusal("read length exceeds remaining session byte cap");
                }
                Object r = Exec.reflect(row, is, args);
                int n = (Integer) r;
                if (n > 0) {
                    session.chargeBytes(n);
                }
                return r;
            }
            case "read([BII)I": {
                if (args[0] == null) {
                    return Exec.reflect(row, is, args);
                }
                byte[] buf = (byte[]) args[0];
                int off = (Integer) args[1];
                int len = (Integer) args[2];
                if (off < 0 || len < 0 || off > buf.length || len > buf.length - off || len == 0) {
                    return Exec.reflect(row, is, args);
                }
                if (len > session.remainingBytes()) {
                    throw new Wire.Refusal("read length exceeds remaining session byte cap");
                }
                Object r = Exec.reflect(row, is, args);
                int n = (Integer) r;
                if (n > 0) {
                    session.chargeBytes(n);
                }
                return r;
            }
            case "readAllBytes()[B":
                return boundedReadAllBytes(is, session, deadlineNs);
            case "readNBytes(I)[B":
                return boundedReadNBytes(is, (Integer) args[0], session, deadlineNs);
            case "readNBytes([BII)I":
                return boundedReadNBytesInto(is, row, args, session, deadlineNs);
            case "transferTo(Ljava/io/OutputStream;)J":
                if (args[0] == null) {
                    throw new Exec.Threw(new NullPointerException("out"));
                }
                return boundedTransferTo(is, (OutputStream) args[0], session, deadlineNs);
            case "skip(J)J": {
                long n = (Long) args[0];
                if (n <= 0) {
                    return Exec.reflect(row, is, args);
                }
                return boundedSkip(is, n, session, deadlineNs);
            }
            case "skipBytes(I)I": {
                int n = (Integer) args[0];
                if (n <= 0) {
                    return Exec.reflect(row, is, args);
                }
                return (int) boundedSkip(is, n, session, deadlineNs);
            }
            case "readFully([B)V":
            case "readFully([BII)V":
                return boundedReadFully(is, row, args, sig, session, deadlineNs);
            case "readBoolean()Z":
            case "readByte()B":
            case "readUnsignedByte()I":
                session.chargeBytes(1);
                return Exec.reflect(row, is, args);
            case "readShort()S":
            case "readUnsignedShort()I":
            case "readChar()C":
                session.chargeBytes(2);
                return Exec.reflect(row, is, args);
            case "readInt()I":
            case "readFloat()F":
                session.chargeBytes(4);
                return Exec.reflect(row, is, args);
            case "readLong()J":
            case "readDouble()D":
                session.chargeBytes(8);
                return Exec.reflect(row, is, args);
            case "readUTF()Ljava/lang/String;":
                return boundedReadUTF((DataInputStream) is, session, deadlineNs);
            default:
                return UNHANDLED;
        }
    }

    private static Object invokeIoMem(
            Whitelist.Row row, Object target, Object[] args, Session session, long deadlineNs)
            throws Wire.Refusal, Exec.Threw {
        String sig = row.name + row.desc;
        if (row.isConstructor()) {
            if ((row.cls.equals("Ljava/io/ByteArrayOutputStream;") && sig.equals("<init>(I)V"))
                    || (row.cls.equals("Ljava/io/BufferedInputStream;")
                            && sig.equals("<init>(Ljava/io/InputStream;I)V"))) {
                int sz = (Integer) args[args.length - 1];
                if (sz > 0) {
                    if (sz > Exec.MAX_SIZE || sz > session.remainingBytes()) {
                        throw new Wire.Refusal("initial buffer size exceeds cap");
                    }
                    session.chargeBytes(sz);
                }
            } else if (row.cls.equals("Ljava/io/BufferedInputStream;")
                    && sig.equals("<init>(Ljava/io/InputStream;)V")) {
                if (8192 > session.remainingBytes()) {
                    throw new Wire.Refusal("initial buffer size exceeds cap");
                }
                session.chargeBytes(8192);
            } else if ((row.cls.equals("Ljava/io/StringWriter;") && sig.equals("<init>(I)V"))
                    || (row.cls.equals("Ljava/io/BufferedReader;") && sig.equals("<init>(Ljava/io/Reader;I)V"))) {
                int sz = (Integer) args[args.length - 1];
                if (sz > 0) {
                    long bytes = (long) sz * 2L;
                    if (sz > Exec.MAX_SIZE || sz > session.remainingBytes() || bytes > session.remainingBytes()) {
                        throw new Wire.Refusal("initial buffer size exceeds cap");
                    }
                    session.chargeBytes(bytes);
                }
            } else if (row.cls.equals("Ljava/io/ByteArrayInputStream;") && args[0] != null) {
                session.chargeBytes(((byte[]) args[0]).length);
            } else if (row.cls.equals("Ljava/io/StringReader;") && args[0] != null) {
                session.chargeBytes((long) ((String) args[0]).length() * 2L);
            }
            return Exec.reflect(row, target, args);
        }
        if (target instanceof InputStream) {
            Object r = invokeInputStream(row, (InputStream) target, args, sig, session, deadlineNs);
            if (r != UNHANDLED) {
                return r;
            }
        }
        if (target instanceof ByteArrayOutputStream && sig.equals("writeTo(Ljava/io/OutputStream;)V")) {
            if (args[0] == null) {
                throw new Exec.Threw(new NullPointerException("out"));
            }
            if (args[0] == target) {
                throw new Wire.Refusal("ByteArrayOutputStream.writeTo cannot target itself");
            }
            session.chargeBytes(((ByteArrayOutputStream) target).size());
            return Exec.reflect(row, target, args);
        }
        if (target instanceof BufferedReader) {
            if (sig.equals("readLine()Ljava/lang/String;")) {
                return boundedReadLine((BufferedReader) target, session, deadlineNs);
            }
            if (sig.equals("mark(I)V")) {
                int limit = (Integer) args[0];
                if (limit > 0) {
                    long bytes = (long) limit * 2L;
                    if (limit > Exec.MAX_SIZE || limit > session.remainingBytes() || bytes > session.remainingBytes()) {
                        throw new Wire.Refusal("mark readAheadLimit exceeds session byte cap");
                    }
                    session.chargeBytes(bytes);
                }
                return Exec.reflect(row, target, args);
            }
        }
        if (target instanceof Reader) {
            Reader reader = (Reader) target;
            if (sig.equals("read()I")) {
                if (session.remainingBytes() < 2) {
                    throw new Wire.Refusal("session byte cap exceeded (" + (MAX_SESSION_BYTES >> 20) + " MiB)");
                }
                Object r = Exec.reflect(row, target, args);
                if ((Integer) r >= 0) {
                    session.chargeBytes(2);
                }
                return r;
            }
            if (sig.equals("read([C)I")) {
                if (args[0] == null) {
                    return Exec.reflect(row, target, args);
                }
                char[] buf = (char[]) args[0];
                if (buf.length == 0) {
                    return Exec.reflect(row, target, args);
                }
                if ((long) buf.length * 2L > session.remainingBytes()) {
                    throw new Wire.Refusal("read length exceeds remaining session byte cap");
                }
                Object r = Exec.reflect(row, target, args);
                int n = (Integer) r;
                if (n > 0) {
                    session.chargeBytes((long) n * 2L);
                }
                return r;
            }
            if (sig.equals("read([CII)I")) {
                if (args[0] == null) {
                    return Exec.reflect(row, target, args);
                }
                char[] buf = (char[]) args[0];
                int off = (Integer) args[1];
                int len = (Integer) args[2];
                if (off < 0 || len < 0 || off > buf.length || len > buf.length - off || len == 0) {
                    return Exec.reflect(row, target, args);
                }
                if ((long) len * 2L > session.remainingBytes()) {
                    throw new Wire.Refusal("read length exceeds remaining session byte cap");
                }
                Object r = Exec.reflect(row, target, args);
                int n = (Integer) r;
                if (n > 0) {
                    session.chargeBytes((long) n * 2L);
                }
                return r;
            }
            if (sig.equals("skip(J)J")) {
                long n = (Long) args[0];
                if (n <= 0) {
                    return Exec.reflect(row, target, args);
                }
                return boundedReaderSkip(reader, n, session, deadlineNs);
            }
        }
        if (target instanceof OutputStream) {
            chargeOutputWrite(sig, args, session);
        } else if (target instanceof Writer) {
            chargeWriterWrite(sig, args, session);
        }
        Object r = Exec.reflect(row, target, args);
        checkSizeResult(r);
        return r;
    }

    private static Object invokeZip(
            Whitelist.Row row, Object target, Object[] args, Session session, long deadlineNs)
            throws Wire.Refusal, Exec.Threw {
        String sig = row.name + row.desc;
        if (row.isConstructor()) {
            int sz = -1;
            if (args.length >= 2 && args[args.length - 1] instanceof Integer) {
                sz = (Integer) args[args.length - 1];
            } else if (args.length == 3 && args[1] instanceof Integer) {
                sz = (Integer) args[1];
            }
            if (sz > 0) {
                if (sz > Exec.MAX_SIZE || sz > session.remainingBytes()) {
                    throw new Wire.Refusal("stream buffer size exceeds cap");
                }
                session.chargeBytes(sz);
            }
            return Exec.reflect(row, target, args);
        }
        if (target instanceof ZipInputStream
                && (sig.equals("closeEntry()V") || sig.equals("getNextEntry()Ljava/util/zip/ZipEntry;"))) {
            drainZipEntry((ZipInputStream) target, session, deadlineNs);
            return Exec.reflect(row, target, args);
        }
        if (target instanceof InputStream) {
            Object r = invokeInputStream(row, (InputStream) target, args, sig, session, deadlineNs);
            if (r != UNHANDLED) {
                return r;
            }
        }
        if (target instanceof OutputStream) {
            chargeOutputWrite(sig, args, session);
            return Exec.reflect(row, target, args);
        }
        if (target instanceof Inflater && (sig.equals("inflate([B)I") || sig.equals("inflate([BII)I"))) {
            if (args[0] == null) {
                return Exec.reflect(row, target, args);
            }
            byte[] buf = (byte[]) args[0];
            int off = sig.equals("inflate([B)I") ? 0 : (Integer) args[1];
            int maxOut = sig.equals("inflate([B)I") ? buf.length : (Integer) args[2];
            if (off < 0 || maxOut < 0 || off > buf.length || maxOut > buf.length - off) {
                return Exec.reflect(row, target, args);
            }
            if (maxOut > Exec.MAX_SIZE || maxOut > session.remainingBytes()) {
                throw new Wire.Refusal("inflate buffer exceeds session byte cap");
            }
            Object r = Exec.reflect(row, target, args);
            int n = (Integer) r;
            if (n > 0) {
                session.chargeBytes(n);
            }
            return r;
        }
        if (target instanceof Deflater && (sig.equals("deflate([B)I") || sig.equals("deflate([BII)I"))) {
            if (args[0] == null) {
                return Exec.reflect(row, target, args);
            }
            byte[] buf = (byte[]) args[0];
            int off = sig.equals("deflate([B)I") ? 0 : (Integer) args[1];
            int maxOut = sig.equals("deflate([B)I") ? buf.length : (Integer) args[2];
            if (off < 0 || maxOut < 0 || off > buf.length || maxOut > buf.length - off) {
                return Exec.reflect(row, target, args);
            }
            if (maxOut > Exec.MAX_SIZE || maxOut > session.remainingBytes()) {
                throw new Wire.Refusal("deflate buffer exceeds session byte cap");
            }
            Object r = Exec.reflect(row, target, args);
            int n = (Integer) r;
            if (n > 0) {
                session.chargeBytes(n);
            }
            return r;
        }
        Object r = Exec.reflect(row, target, args);
        checkSizeResult(r);
        return r;
    }

    private static Object invokeCrypto(
            Whitelist.Row row, Object target, Object[] args, Session session)
            throws Wire.Refusal, Exec.Threw {
        if (row.name.equals("getInstance")) {
            Object algo = args[0];
            if (algo == null) {
                throw new Wire.Refusal("a null algorithm or transformation");
            }
            String s = (String) algo;
            if (!s.matches("[A-Za-z0-9_./-]{1,128}")) {
                throw new Wire.Refusal("algorithm name is not a plain JCA identifier");
            }
            return Exec.reflect(row, target, args);
        }
        if (row.cls.equals("Ljavax/crypto/spec/PBEKeySpec;") && row.isConstructor()) {
            if (args[0] instanceof char[] && ((char[]) args[0]).length > 4096) {
                throw new Wire.Refusal("PBE password longer than 4096 chars");
            }
            if (args.length >= 2 && args[1] instanceof byte[] && ((byte[]) args[1]).length > 4096) {
                throw new Wire.Refusal("PBE salt longer than 4096 bytes");
            }
            if (args.length >= 3 && (Integer) args[2] > MAX_PBE_ITERATIONS) {
                throw new Wire.Refusal("PBE iteration count exceeds " + MAX_PBE_ITERATIONS);
            }
            if (args.length >= 4 && (Integer) args[3] > 4096) {
                throw new Wire.Refusal("PBE key length exceeds 4096 bits");
            }
            return Exec.reflect(row, target, args);
        }
        if (row.isConstructor() && (row.family == Whitelist.Family.KEYSPEC
                || row.cls.equals("Ljava/security/spec/X509EncodedKeySpec;")
                || row.cls.equals("Ljava/security/spec/PKCS8EncodedKeySpec;"))) {
            for (Object a : args) {
                if (a instanceof byte[] && ((byte[]) a).length > 65536) {
                    throw new Wire.Refusal("key spec material longer than 65536 bytes");
                }
                if (a instanceof String && !((String) a).matches("[A-Za-z0-9_./-]{1,64}")) {
                    throw new Wire.Refusal("key algorithm is not a plain name");
                }
            }
            return Exec.reflect(row, target, args);
        }
        long inputCharged = 0L;
        if (row.name.equals("update") || row.name.equals("updateAAD")
                || row.name.equals("doFinal") || row.name.equals("digest")) {
            if (row.desc.equals("(B)V")) {
                inputCharged = 1L;
            } else if (args.length == 1 && args[0] instanceof byte[]) {
                inputCharged = ((byte[]) args[0]).length;
            } else if (args.length == 3 && args[0] instanceof byte[]) {
                byte[] b = (byte[]) args[0];
                int off = (Integer) args[1];
                int len = (Integer) args[2];
                if (off >= 0 && len > 0 && off <= b.length && len <= b.length - off) {
                    inputCharged = len;
                }
            }
            if (inputCharged > 0L) {
                session.chargeBytes(inputCharged);
            }
        }
        Object r = Exec.reflect(row, target, args);
        checkSizeResult(r);
        if (r instanceof byte[]) {
            long extra = ((byte[]) r).length - inputCharged;
            if (extra > 0L) {
                session.chargeBytes(extra);
            }
        }
        return r;
    }

    private static long valueByteEstimate(Object v) {
        if (v == null) {
            return 0L;
        }
        if (v instanceof String) {
            return (long) ((String) v).length() * 2L;
        }
        if (v instanceof byte[] || v instanceof boolean[]) {
            return Array.getLength(v);
        }
        if (v instanceof short[] || v instanceof char[]) {
            return (long) Array.getLength(v) * 2L;
        }
        if (v instanceof int[] || v instanceof float[]) {
            return (long) Array.getLength(v) * 4L;
        }
        if (v instanceof long[] || v instanceof double[]) {
            return (long) Array.getLength(v) * 8L;
        }
        if (v.getClass().isArray()) {
            return (long) Array.getLength(v) * 8L;
        }
        if (v instanceof BigInteger) {
            return (long) ((BigInteger) v).bitLength() / 8L + 32L;
        }
        return 32L;
    }

    private static void chargeCollectionElements(Collection<?> src, Session session)
            throws Wire.Refusal, Exec.Threw {
        long weight = 0L;
        long rem = session.remainingBytes();
        try {
            for (Object elem : src) {
                weight += 16L + valueByteEstimate(elem);
                if (weight > rem) {
                    throw new Wire.Refusal("session byte cap exceeded (" + (MAX_SESSION_BYTES >> 20) + " MiB)");
                }
            }
        } catch (RuntimeException e) {
            throw new Exec.Threw(e);
        }
        session.chargeBytes(weight);
    }

    private static void chargeMapEntries(Map<?, ?> src, Session session)
            throws Wire.Refusal, Exec.Threw {
        long weight = 0L;
        long rem = session.remainingBytes();
        try {
            for (Map.Entry<?, ?> e : src.entrySet()) {
                weight += 32L + valueByteEstimate(e.getKey()) + valueByteEstimate(e.getValue());
                if (weight > rem) {
                    throw new Wire.Refusal("session byte cap exceeded (" + (MAX_SESSION_BYTES >> 20) + " MiB)");
                }
            }
        } catch (RuntimeException e) {
            throw new Exec.Threw(e);
        }
        session.chargeBytes(weight);
    }

    private static Object invokeCollection(Whitelist.Row row, Object target, Object[] args, Session session)
            throws Wire.Refusal, Exec.Threw {
        String sig = row.name + row.desc;
        if (row.cls.equals("Ljava/util/BitSet;")) {
            if (sig.equals("valueOf([B)Ljava/util/BitSet;")) {
                if (args[0] != null) {
                    byte[] a = (byte[]) args[0];
                    if ((long) a.length * 8L > MAX_BITSET_BITS) {
                        throw new Wire.Refusal("BitSet size exceeds " + MAX_BITSET_BITS + " bits");
                    }
                    session.chargeBytes(a.length);
                }
            } else if (sig.equals("valueOf([J)Ljava/util/BitSet;")) {
                if (args[0] != null) {
                    long[] a = (long[]) args[0];
                    if ((long) a.length * 64L > MAX_BITSET_BITS) {
                        throw new Wire.Refusal("BitSet size exceeds " + MAX_BITSET_BITS + " bits");
                    }
                    session.chargeBytes((long) a.length * 8L);
                }
            } else if (sig.equals("<init>(I)V") || sig.equals("set(I)V") || sig.equals("set(IZ)V")
                    || sig.equals("clear(I)V") || sig.equals("flip(I)V") || sig.equals("get(I)Z")) {
                int bit = (Integer) args[0];
                if (bit > MAX_BITSET_BITS) {
                    throw new Wire.Refusal("BitSet index exceeds " + MAX_BITSET_BITS);
                }
                if (sig.equals("<init>(I)V") && bit > 0) {
                    session.chargeBytes((long) bit / 8L + 8L);
                } else if (target instanceof BitSet && bit >= 0
                        && (row.name.equals("set") || row.name.equals("flip"))) {
                    int curSize = ((BitSet) target).size();
                    if (bit >= curSize) {
                        session.chargeBytes(((long) bit - curSize) / 8L + 8L);
                    }
                }
            } else if (sig.equals("set(II)V") || sig.equals("clear(II)V")
                    || sig.equals("flip(II)V") || sig.equals("get(II)Ljava/util/BitSet;")) {
                int from = (Integer) args[0];
                int to = (Integer) args[1];
                if (from > MAX_BITSET_BITS || to > MAX_BITSET_BITS) {
                    throw new Wire.Refusal("BitSet range exceeds " + MAX_BITSET_BITS);
                }
                if (target instanceof BitSet && from >= 0 && to > from) {
                    if (row.name.equals("get")) {
                        session.chargeBytes(((long) to - from) / 8L + 8L);
                    } else if (row.name.equals("set") || row.name.equals("flip")) {
                        int curSize = ((BitSet) target).size();
                        if (to > curSize) {
                            session.chargeBytes(((long) to - curSize) / 8L + 8L);
                        }
                    }
                }
            }
            Object r = Exec.reflect(row, target, args);
            checkSizeResult(r);
            return r;
        }
        if (row.isConstructor()) {
            if (sig.equals("<init>(I)V")) {
                int cap = (Integer) args[0];
                if (cap > MAX_COLLECTION_SIZE) {
                    throw new Wire.Refusal("initial collection capacity exceeds " + MAX_COLLECTION_SIZE);
                }
                if (cap > 0) {
                    session.chargeBytes((long) cap * 8L);
                }
            } else if (args.length == 1 && args[0] instanceof Collection) {
                Collection<?> src = (Collection<?>) args[0];
                int sz;
                try {
                    sz = src.size();
                } catch (RuntimeException e) {
                    throw new Exec.Threw(e);
                }
                if (sz > MAX_COLLECTION_SIZE) {
                    throw new Wire.Refusal("collection size exceeds " + MAX_COLLECTION_SIZE);
                }
                chargeCollectionElements(src, session);
            } else if (args.length == 1 && args[0] instanceof Map) {
                Map<?, ?> src = (Map<?, ?>) args[0];
                int sz;
                try {
                    sz = src.size();
                } catch (RuntimeException e) {
                    throw new Exec.Threw(e);
                }
                if (sz > MAX_COLLECTION_SIZE) {
                    throw new Wire.Refusal("map size exceeds " + MAX_COLLECTION_SIZE);
                }
                chargeMapEntries(src, session);
            }
            return Exec.reflect(row, target, args);
        }
        if (target instanceof Collection) {
            Collection<?> c = (Collection<?>) target;
            if (row.name.equals("add") || row.name.equals("addFirst") || row.name.equals("addLast")
                    || row.name.equals("offer") || row.name.equals("offerFirst")
                    || row.name.equals("offerLast") || row.name.equals("push")) {
                int sz;
                try {
                    sz = c.size();
                } catch (RuntimeException e) {
                    throw new Exec.Threw(e);
                }
                if (sz >= MAX_COLLECTION_SIZE) {
                    throw new Wire.Refusal("collection size cap exceeded (max " + MAX_COLLECTION_SIZE + ")");
                }
                Object val = args.length == 2 ? args[1] : args[0];
                session.chargeBytes(16L + valueByteEstimate(val));
            } else if (row.name.equals("set") && args.length == 2) {
                session.chargeBytes(16L + valueByteEstimate(args[1]));
            } else if (row.name.equals("addAll") && args[0] instanceof Collection) {
                Collection<?> src = (Collection<?>) args[0];
                long combined;
                try {
                    combined = (long) c.size() + src.size();
                } catch (RuntimeException e) {
                    throw new Exec.Threw(e);
                }
                if (combined > MAX_COLLECTION_SIZE) {
                    throw new Wire.Refusal("collection size cap exceeded (max " + MAX_COLLECTION_SIZE + ")");
                }
                chargeCollectionElements(src, session);
            }
        } else if (target instanceof Map) {
            Map<?, ?> m = (Map<?, ?>) target;
            if (row.name.equals("put")) {
                boolean overCap;
                try {
                    overCap = m.size() >= MAX_COLLECTION_SIZE && !m.containsKey(args[0]);
                } catch (RuntimeException e) {
                    throw new Exec.Threw(e);
                }
                if (overCap) {
                    throw new Wire.Refusal("map size cap exceeded (max " + MAX_COLLECTION_SIZE + ")");
                }
                session.chargeBytes(32L + valueByteEstimate(args[0]) + valueByteEstimate(args[1]));
            } else if (row.name.equals("putAll") && args[0] instanceof Map) {
                Map<?, ?> src = (Map<?, ?>) args[0];
                long combined;
                try {
                    combined = (long) m.size() + src.size();
                } catch (RuntimeException e) {
                    throw new Exec.Threw(e);
                }
                if (combined > MAX_COLLECTION_SIZE) {
                    throw new Wire.Refusal("map size cap exceeded (max " + MAX_COLLECTION_SIZE + ")");
                }
                chargeMapEntries(src, session);
            }
        } else if (target instanceof Map.Entry && row.name.equals("setValue")) {
            session.chargeBytes(16L + valueByteEstimate(args[0]));
        }
        Object r = Exec.reflect(row, target, args);
        checkSizeResult(r);
        return r;
    }

    private static void chargeOutputWrite(String sig, Object[] args, Session session) throws Wire.Refusal {
        switch (sig) {
            case "write(I)V":
            case "writeBoolean(Z)V":
            case "writeByte(I)V":
                session.chargeBytes(1);
                return;
            case "writeShort(I)V":
            case "writeChar(I)V":
                session.chargeBytes(2);
                return;
            case "writeInt(I)V":
            case "writeFloat(F)V":
                session.chargeBytes(4);
                return;
            case "writeLong(J)V":
            case "writeDouble(D)V":
                session.chargeBytes(8);
                return;
            case "write([B)V":
            case "writeBytes([B)V":
                if (args[0] != null) {
                    session.chargeBytes(((byte[]) args[0]).length);
                }
                return;
            case "write([BII)V":
                if (args[0] != null) {
                    byte[] b = (byte[]) args[0];
                    int off = (Integer) args[1];
                    int len = (Integer) args[2];
                    if (off >= 0 && len > 0 && off <= b.length && len <= b.length - off) {
                        session.chargeBytes(len);
                    }
                }
                return;
            case "writeBytes(Ljava/lang/String;)V":
                if (args[0] != null) {
                    session.chargeBytes(((String) args[0]).length());
                }
                return;
            case "writeChars(Ljava/lang/String;)V":
            case "writeUTF(Ljava/lang/String;)V":
                if (args[0] != null) {
                    session.chargeBytes((long) ((String) args[0]).length() * 3L + 2L);
                }
                return;
            default:
                return;
        }
    }

    private static void chargeWriterWrite(String sig, Object[] args, Session session) throws Wire.Refusal {
        switch (sig) {
            case "write(I)V":
                session.chargeBytes(2);
                return;
            case "write([C)V":
                if (args[0] != null) {
                    session.chargeBytes((long) ((char[]) args[0]).length * 2L);
                }
                return;
            case "write([CII)V":
                if (args[0] != null) {
                    char[] c = (char[]) args[0];
                    int off = (Integer) args[1];
                    int len = (Integer) args[2];
                    if (off >= 0 && len > 0 && off <= c.length && len <= c.length - off) {
                        session.chargeBytes((long) len * 2L);
                    }
                }
                return;
            case "write(Ljava/lang/String;II)V":
                if (args[0] != null) {
                    String s = (String) args[0];
                    int off = (Integer) args[1];
                    int len = (Integer) args[2];
                    if (off >= 0 && len > 0 && off <= s.length() && len <= s.length() - off) {
                        session.chargeBytes((long) len * 2L);
                    }
                }
                return;
            case "write(Ljava/lang/String;)V":
                if (args[0] != null) {
                    session.chargeBytes((long) ((String) args[0]).length() * 2L);
                }
                return;
            default:
                return;
        }
    }

    private static void drainZipEntry(ZipInputStream zis, Session session, long deadlineNs)
            throws Wire.Refusal, Exec.Threw {
        byte[] buf = new byte[CHUNK_SIZE];
        try {
            while (true) {
                if (System.nanoTime() > deadlineNs) {
                    throw new Wire.Refusal("session call deadline exceeded");
                }
                long rem = session.remainingBytes();
                int toRead = (int) Math.min(buf.length, rem + 1L);
                int n = zis.read(buf, 0, toRead);
                if (n < 0) {
                    return;
                }
                if (n > 0) {
                    if (n > rem) {
                        session.bytesUsed = MAX_SESSION_BYTES;
                        throw new Wire.Refusal("session byte cap exceeded (" + (MAX_SESSION_BYTES >> 20) + " MiB)");
                    }
                    session.chargeBytes(n);
                }
            }
        } catch (IOException | RuntimeException e) {
            throw new Exec.Threw(e);
        }
    }

    private static long boundedSkip(InputStream is, long n, Session session, long deadlineNs)
            throws Wire.Refusal, Exec.Threw {
        long totalSkipped = 0L;
        long left = n;
        try {
            while (left > 0) {
                if (System.nanoTime() > deadlineNs) {
                    throw new Wire.Refusal("session call deadline exceeded");
                }
                long rem = session.remainingBytes();
                if (rem <= 0) {
                    throw new Wire.Refusal("session byte cap exceeded (" + (MAX_SESSION_BYTES >> 20) + " MiB)");
                }
                long step = Math.min(left, Math.min(CHUNK_SIZE, rem));
                long skipped = is.skip(step);
                if (skipped > 0) {
                    if (skipped > rem) {
                        session.bytesUsed = MAX_SESSION_BYTES;
                        throw new Wire.Refusal("session byte cap exceeded (" + (MAX_SESSION_BYTES >> 20) + " MiB)");
                    }
                    session.chargeBytes(skipped);
                    totalSkipped += skipped;
                    left -= skipped;
                } else {
                    int b = is.read();
                    if (b < 0) {
                        break;
                    }
                    session.chargeBytes(1);
                    totalSkipped += 1;
                    left -= 1;
                }
            }
            return totalSkipped;
        } catch (IOException | RuntimeException e) {
            throw new Exec.Threw(e);
        }
    }

    private static long boundedReaderSkip(Reader r, long n, Session session, long deadlineNs)
            throws Wire.Refusal, Exec.Threw {
        long totalSkipped = 0L;
        long left = n;
        try {
            while (left > 0) {
                if (System.nanoTime() > deadlineNs) {
                    throw new Wire.Refusal("session call deadline exceeded");
                }
                long remChars = session.remainingBytes() / 2L;
                if (remChars <= 0) {
                    throw new Wire.Refusal("session byte cap exceeded (" + (MAX_SESSION_BYTES >> 20) + " MiB)");
                }
                long step = Math.min(left, Math.min(CHUNK_SIZE, remChars));
                long skipped = r.skip(step);
                if (skipped > 0) {
                    long bytes = skipped * 2L;
                    if (bytes > session.remainingBytes()) {
                        session.bytesUsed = MAX_SESSION_BYTES;
                        throw new Wire.Refusal("session byte cap exceeded (" + (MAX_SESSION_BYTES >> 20) + " MiB)");
                    }
                    session.chargeBytes(bytes);
                    totalSkipped += skipped;
                    left -= skipped;
                } else {
                    int ch = r.read();
                    if (ch < 0) {
                        break;
                    }
                    session.chargeBytes(2);
                    totalSkipped += 1;
                    left -= 1;
                }
            }
            return totalSkipped;
        } catch (IOException | RuntimeException e) {
            throw new Exec.Threw(e);
        }
    }

    private static Object boundedReadNBytesInto(
            InputStream is, Whitelist.Row row, Object[] args, Session session, long deadlineNs)
            throws Wire.Refusal, Exec.Threw {
        if (args[0] == null) {
            return Exec.reflect(row, is, args);
        }
        byte[] buf = (byte[]) args[0];
        int off = (Integer) args[1];
        int len = (Integer) args[2];
        if (off < 0 || len < 0 || off > buf.length || len > buf.length - off || len == 0) {
            return Exec.reflect(row, is, args);
        }
        if (len > session.remainingBytes()) {
            throw new Wire.Refusal("read length exceeds remaining session byte cap");
        }
        int total = 0;
        try {
            while (total < len) {
                if (System.nanoTime() > deadlineNs) {
                    throw new Wire.Refusal("session call deadline exceeded");
                }
                int step = Math.min(CHUNK_SIZE, len - total);
                int n = is.read(buf, off + total, step);
                if (n < 0) {
                    break;
                }
                if (n > 0) {
                    session.chargeBytes(n);
                    total += n;
                }
            }
            return total;
        } catch (IOException | RuntimeException e) {
            throw new Exec.Threw(e);
        }
    }

    private static Object boundedReadFully(
            InputStream is, Whitelist.Row row, Object[] args, String sig, Session session, long deadlineNs)
            throws Wire.Refusal, Exec.Threw {
        if (args[0] == null) {
            return Exec.reflect(row, is, args);
        }
        byte[] buf = (byte[]) args[0];
        int off = sig.equals("readFully([B)V") ? 0 : (Integer) args[1];
        int len = sig.equals("readFully([B)V") ? buf.length : (Integer) args[2];
        if (off < 0 || len < 0 || off > buf.length || len > buf.length - off || len == 0) {
            return Exec.reflect(row, is, args);
        }
        if (len > session.remainingBytes()) {
            throw new Wire.Refusal("read length exceeds remaining session byte cap");
        }
        int total = 0;
        try {
            while (total < len) {
                if (System.nanoTime() > deadlineNs) {
                    throw new Wire.Refusal("session call deadline exceeded");
                }
                int step = Math.min(CHUNK_SIZE, len - total);
                int n = is.read(buf, off + total, step);
                if (n < 0) {
                    throw new Exec.Threw(new EOFException());
                }
                if (n > 0) {
                    session.chargeBytes(n);
                    total += n;
                }
            }
            return Exec.VOID;
        } catch (IOException | RuntimeException e) {
            throw new Exec.Threw(e);
        }
    }

    private static String boundedReadUTF(DataInputStream dis, Session session, long deadlineNs)
            throws Wire.Refusal, Exec.Threw {
        if (session.remainingBytes() < 2) {
            throw new Wire.Refusal("session byte cap exceeded (" + (MAX_SESSION_BYTES >> 20) + " MiB)");
        }
        byte[] lenBuf = new byte[2];
        try {
            dis.readFully(lenBuf);
        } catch (IOException | RuntimeException e) {
            throw new Exec.Threw(e);
        }
        session.chargeBytes(2);
        int utflen = ((lenBuf[0] & 0xff) << 8) | (lenBuf[1] & 0xff);
        if (utflen > session.remainingBytes()) {
            throw new Wire.Refusal("readUTF length exceeds remaining session byte cap");
        }
        byte[] full = new byte[2 + utflen];
        full[0] = lenBuf[0];
        full[1] = lenBuf[1];
        int total = 0;
        try {
            while (total < utflen) {
                if (System.nanoTime() > deadlineNs) {
                    throw new Wire.Refusal("session call deadline exceeded");
                }
                int step = Math.min(CHUNK_SIZE, utflen - total);
                int n = dis.read(full, 2 + total, step);
                if (n < 0) {
                    throw new Exec.Threw(new EOFException());
                }
                if (n > 0) {
                    session.chargeBytes(n);
                    total += n;
                }
            }
            return new DataInputStream(new ByteArrayInputStream(full)).readUTF();
        } catch (IOException | RuntimeException e) {
            throw new Exec.Threw(e);
        }
    }

    private static byte[] boundedReadAllBytes(InputStream is, Session session, long deadlineNs)
            throws Wire.Refusal, Exec.Threw {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        byte[] buf = new byte[CHUNK_SIZE];
        int total = 0;
        try {
            while (true) {
                if (System.nanoTime() > deadlineNs) {
                    throw new Wire.Refusal("session call deadline exceeded");
                }
                long rem = session.remainingBytes();
                int toRead = (int) Math.min(buf.length, rem + 1L);
                int n = is.read(buf, 0, toRead);
                if (n < 0) {
                    return out.toByteArray();
                }
                if (n > 0) {
                    if (n > rem) {
                        session.bytesUsed = MAX_SESSION_BYTES;
                        throw new Wire.Refusal("session byte cap exceeded (" + (MAX_SESSION_BYTES >> 20) + " MiB)");
                    }
                    session.chargeBytes(n);
                    total += n;
                    if (total > Exec.MAX_SIZE) {
                        throw new Wire.Refusal("a result longer than 2^" + Integer.numberOfTrailingZeros(Exec.MAX_SIZE) + " elements");
                    }
                    out.write(buf, 0, n);
                }
            }
        } catch (IOException | RuntimeException e) {
            throw new Exec.Threw(e);
        }
    }

    private static byte[] boundedReadNBytes(InputStream is, int len, Session session, long deadlineNs)
            throws Wire.Refusal, Exec.Threw {
        if (len < 0) {
            throw new Exec.Threw(new IllegalArgumentException("len < 0"));
        }
        if (len > Exec.MAX_SIZE || len > session.remainingBytes()) {
            throw new Wire.Refusal("readNBytes length exceeds session cap");
        }
        ByteArrayOutputStream out = new ByteArrayOutputStream(Math.min(len, CHUNK_SIZE));
        byte[] buf = new byte[CHUNK_SIZE];
        int remaining = len;
        try {
            while (remaining > 0) {
                if (System.nanoTime() > deadlineNs) {
                    throw new Wire.Refusal("session call deadline exceeded");
                }
                int n = is.read(buf, 0, Math.min(buf.length, remaining));
                if (n < 0) {
                    break;
                }
                if (n > 0) {
                    session.chargeBytes(n);
                    out.write(buf, 0, n);
                    remaining -= n;
                }
            }
            return out.toByteArray();
        } catch (IOException | RuntimeException e) {
            throw new Exec.Threw(e);
        }
    }

    private static long boundedTransferTo(
            InputStream is, OutputStream out, Session session, long deadlineNs)
            throws Wire.Refusal, Exec.Threw {
        byte[] buf = new byte[CHUNK_SIZE];
        long transferred = 0;
        try {
            while (true) {
                if (System.nanoTime() > deadlineNs) {
                    throw new Wire.Refusal("session call deadline exceeded");
                }
                long rem = session.remainingBytes();
                int toRead = (int) Math.min(buf.length, rem + 1L);
                int n = is.read(buf, 0, toRead);
                if (n < 0) {
                    return transferred;
                }
                if (n > 0) {
                    if (n > rem) {
                        session.bytesUsed = MAX_SESSION_BYTES;
                        throw new Wire.Refusal("session byte cap exceeded (" + (MAX_SESSION_BYTES >> 20) + " MiB)");
                    }
                    session.chargeBytes(n);
                    out.write(buf, 0, n);
                    transferred += n;
                }
            }
        } catch (IOException | RuntimeException e) {
            throw new Exec.Threw(e);
        }
    }

    private static String boundedReadLine(BufferedReader br, Session session, long deadlineNs)
            throws Wire.Refusal, Exec.Threw {
        StringBuilder sb = new StringBuilder();
        try {
            while (true) {
                if (System.nanoTime() > deadlineNs) {
                    throw new Wire.Refusal("session call deadline exceeded");
                }
                int ch = br.read();
                if (ch < 0) {
                    return sb.length() == 0 ? null : sb.toString();
                }
                if (ch == '\n') {
                    return sb.toString();
                }
                if (ch == '\r') {
                    br.mark(1);
                    int next = br.read();
                    if (next != '\n' && next >= 0) {
                        br.reset();
                    }
                    return sb.toString();
                }
                session.chargeBytes(2);
                if (sb.length() >= Exec.MAX_SIZE) {
                    throw new Wire.Refusal("a line longer than 2^" + Integer.numberOfTrailingZeros(Exec.MAX_SIZE) + " characters");
                }
                sb.append((char) ch);
            }
        } catch (IOException | RuntimeException e) {
            throw new Exec.Threw(e);
        }
    }

    private static void checkSizeResult(Object r) throws Wire.Refusal {
        if (r instanceof String && ((String) r).length() > Exec.MAX_SIZE) {
            throw new Wire.Refusal("a result longer than 2^" + Integer.numberOfTrailingZeros(Exec.MAX_SIZE) + " elements");
        }
        if (r != null && r.getClass().isArray() && Array.getLength(r) > Exec.MAX_SIZE) {
            throw new Wire.Refusal("a result longer than 2^" + Integer.numberOfTrailingZeros(Exec.MAX_SIZE) + " elements");
        }
    }

    // -----------------------------------------------------------------------------------
    // Result encoding (WireValue for primitives/strings/arrays, Handle for whitelisted objects)

    private static Object encodeResult(String declaredRet, Object v, Session session) throws Wire.Refusal {
        if (v == null) {
            if (declaredRet.length() == 1) {
                throw new Wire.Refusal("a null primitive");
            }
            return Wire.nullOf(declaredRet);
        }
        if (declaredRet.length() == 1) {
            return Wire.prim(declaredRet, v);
        }
        if (v instanceof String) {
            String s = (String) v;
            if (s.length() > Exec.MAX_SIZE) {
                throw new Wire.Refusal("a result longer than 2^" + Integer.numberOfTrailingZeros(Exec.MAX_SIZE) + " elements");
            }
            return Wire.string(s);
        }
        if (v instanceof Boolean) {
            return Wire.prim("Z", v);
        }
        if (v instanceof Byte) {
            return Wire.prim("B", v);
        }
        if (v instanceof Short) {
            return Wire.prim("S", v);
        }
        if (v instanceof Character) {
            return Wire.prim("C", v);
        }
        if (v instanceof Integer) {
            return Wire.prim("I", v);
        }
        if (v instanceof Long) {
            return Wire.prim("J", v);
        }
        if (v instanceof Float) {
            return Wire.prim("F", v);
        }
        if (v instanceof Double) {
            return Wire.prim("D", v);
        }
        if (v instanceof Class<?>) {
            return Wire.kind("class", "v", Wire.classDescriptor((Class<?>) v));
        }
        Class<?> cls = v.getClass();
        if (cls.isArray()) {
            int len = Array.getLength(v);
            if (len > Exec.MAX_SIZE) {
                throw new Wire.Refusal("a result longer than 2^" + Integer.numberOfTrailingZeros(Exec.MAX_SIZE) + " elements");
            }
            Class<?> comp = cls.getComponentType();
            if (comp.isPrimitive()) {
                return Wire.primArray(Wire.classDescriptor(cls), v);
            }
            // Reference array: encode element-by-element as WireValues when all elements are wire values.
            String arrayDesc = declaredRet.startsWith("[") ? declaredRet : Wire.classDescriptor(cls);
            String compDesc = arrayDesc.substring(1);
            Object[] arr = (Object[]) v;
            List<Object> items = new ArrayList<>(arr.length);
            for (Object e : arr) {
                items.add(encodeWireElement(compDesc, e));
            }
            return Wire.kind(arrayDesc, "v", items);
        }
        String handleCls = whitelistedClassDescriptor(v);
        if (handleCls == null) {
            if (!session.reverseHandles.containsKey(v)) {
                closeResource(v);
            }
            throw new Wire.Refusal("a result of " + cls.getName() + " is not on the session whitelist");
        }
        long hid = session.allocateHandle(v);
        return Wire.handle(hid, handleCls);
    }

    private static Object encodeWireElement(String compDesc, Object e) throws Wire.Refusal {
        if (e == null) {
            return Wire.nullOf(compDesc);
        }
        if (e instanceof String) {
            String s = (String) e;
            if (s.length() > Exec.MAX_SIZE) {
                throw new Wire.Refusal("a result longer than 2^" + Integer.numberOfTrailingZeros(Exec.MAX_SIZE) + " elements");
            }
            return Wire.string(s);
        }
        if (e instanceof Boolean) return Wire.prim("Z", e);
        if (e instanceof Byte) return Wire.prim("B", e);
        if (e instanceof Short) return Wire.prim("S", e);
        if (e instanceof Character) return Wire.prim("C", e);
        if (e instanceof Integer) return Wire.prim("I", e);
        if (e instanceof Long) return Wire.prim("J", e);
        if (e instanceof Float) return Wire.prim("F", e);
        if (e instanceof Double) return Wire.prim("D", e);
        if (e.getClass().isArray() && e.getClass().getComponentType().isPrimitive()) {
            if (Array.getLength(e) > Exec.MAX_SIZE) {
                throw new Wire.Refusal("a result longer than 2^" + Integer.numberOfTrailingZeros(Exec.MAX_SIZE) + " elements");
            }
            return Wire.primArray(Wire.classDescriptor(e.getClass()), e);
        }
        throw new Wire.Refusal("reference array element of " + e.getClass().getName() + " cannot serialize as a wire value");
    }

    /**
     * Returns the most specific public whitelisted JVM descriptor for {@code obj}: walks up
     * {@link Class#getSuperclass()} (stopping before {@link Object}, which is never allowed as a
     * wildcard handle) to find the most specific public whitelisted API class, then falls back to
     * the most specific whitelisted public interface {@code obj} implements, or {@code null} when
     * refused.
     */
    static String whitelistedClassDescriptor(Object obj) {
        for (Class<?> cur = obj.getClass(); cur != null && cur != Object.class; cur = cur.getSuperclass()) {
            if (Modifier.isPublic(cur.getModifiers())) {
                String desc = Wire.classDescriptor(cur);
                if (Whitelist.isTableClass(desc)) {
                    return desc;
                }
            }
        }
        if (obj instanceof SecretKey) return "Ljavax/crypto/SecretKey;";
        if (obj instanceof PublicKey) return "Ljava/security/PublicKey;";
        if (obj instanceof PrivateKey) return "Ljava/security/PrivateKey;";
        if (obj instanceof Key) return "Ljava/security/Key;";
        if (obj instanceof List) return "Ljava/util/List;";
        if (obj instanceof Map) return "Ljava/util/Map;";
        if (obj instanceof Set) return "Ljava/util/Set;";
        if (obj instanceof Collection) return "Ljava/util/Collection;";
        if (obj instanceof Iterator) return "Ljava/util/Iterator;";
        if (obj instanceof Map.Entry) return "Ljava/util/Map$Entry;";
        return null;
    }

    /**
     * Additional self-tests exercising superclass canonicalization ({@code MessageDigest$Delegate},
     * {@code Charset}, non-wildcard {@code Object}) and {@code CRC32} through {@link SessionStore}.
     */
    static void runSelfTests(SelfTest.Result r) {
        // Superclass canonicalization invariants: java.lang.Object and unwhitelisted classes are never handles.
        recordCheck(r, whitelistedClassDescriptor(new Object()) == null,
                "whitelistedClassDescriptor rejects java.lang.Object");
        recordCheck(r, whitelistedClassDescriptor(new java.io.File("/tmp")) == null,
                "whitelistedClassDescriptor rejects java.io.File");

        SessionStore store = new SessionStore();
        try {
            Map<String, Object> openFrame = new LinkedHashMap<>();
            openFrame.put("id", 101L);
            openFrame.put("op", "session_open");
            Map<String, Object> api = new LinkedHashMap<>();
            api.put("min", 21L);
            api.put("max", 37L);
            openFrame.put("api", api);
            Map<String, Object> opened = Server.handle(
                    Json.write(openFrame).getBytes(StandardCharsets.US_ASCII), store);
            if (!(opened.get("session") instanceof Long)) {
                recordCheck(r, false, "SessionStore self-test failed to open session: " + opened);
                return;
            }
            long sid = (Long) opened.get("session");

            // MessageDigest.getInstance("MD5") -> update -> digest (canonicalizes Delegate$CloneableDelegate).
            Map<String, Object> mdReply = selfTestCall(store, sid,
                    "Ljava/security/MessageDigest;", "getInstance",
                    "(Ljava/lang/String;)Ljava/security/MessageDigest;",
                    null, Wire.string("MD5"));
            Object mdHandle = "value".equals(mdReply.get("reply")) ? mdReply.get("value") : null;
            recordCheck(r, mdHandle instanceof Map
                    && "handle".equals(((Map<?, ?>) mdHandle).get("t"))
                    && "Ljava/security/MessageDigest;".equals(((Map<?, ?>) mdHandle).get("class")),
                    "session MessageDigest.getInstance(MD5) canonicalizes handle class: " + mdReply);
            if (mdHandle != null) {
                Map<String, Object> upd = selfTestCall(store, sid,
                        "Ljava/security/MessageDigest;", "update", "([B)V",
                        mdHandle, Wire.primArray("[B", "abc".getBytes(StandardCharsets.UTF_8)));
                recordCheck(r, "void".equals(upd.get("reply")),
                        "session MessageDigest.update returns void: " + upd);
                Map<String, Object> digReply = selfTestCall(store, sid,
                        "Ljava/security/MessageDigest;", "digest", "()[B", mdHandle);
                Object digVal = "value".equals(digReply.get("reply")) ? digReply.get("value") : null;
                byte[] wantMd5 = new byte[] {
                        (byte) 0x90, 0x01, 0x50, (byte) 0x98, 0x3c, (byte) 0xd2, 0x4f, (byte) 0xb0,
                        (byte) 0xd6, (byte) 0x96, 0x3f, 0x7d, 0x28, (byte) 0xe1, 0x7f, 0x72
                };
                recordCheck(r, Json.write(Wire.primArray("[B", wantMd5)).equals(Json.write(digVal)),
                        "session MessageDigest(MD5) matches RFC 1321 vector: " + digReply);
            }

            // Charset.forName("UTF-8") canonicalizes provider subclass (sun.nio.cs.UTF_8) -> Charset.
            Map<String, Object> csReply = selfTestCall(store, sid,
                    "Ljava/nio/charset/Charset;", "forName", "(Ljava/lang/String;)Ljava/nio/charset/Charset;",
                    null, Wire.string("UTF-8"));
            Object csHandle = "value".equals(csReply.get("reply")) ? csReply.get("value") : null;
            recordCheck(r, csHandle instanceof Map
                    && "Ljava/nio/charset/Charset;".equals(((Map<?, ?>) csHandle).get("class")),
                    "session Charset.forName(UTF-8) canonicalizes handle class: " + csReply);

            // CRC32 -> update -> getValue -> reset -> getValue through SessionStore.
            Map<String, Object> crcReply = selfTestCall(store, sid,
                    "Ljava/util/zip/CRC32;", "<init>", "()V", null);
            Object crcHandle = "value".equals(crcReply.get("reply")) ? crcReply.get("value") : null;
            recordCheck(r, crcHandle instanceof Map
                    && "Ljava/util/zip/CRC32;".equals(((Map<?, ?>) crcHandle).get("class")),
                    "session CRC32.<init> returns CRC32 handle: " + crcReply);
            if (crcHandle != null) {
                Map<String, Object> crcUpd = selfTestCall(store, sid,
                        "Ljava/util/zip/CRC32;", "update", "([B)V",
                        crcHandle, Wire.primArray("[B", "123456789".getBytes(StandardCharsets.US_ASCII)));
                recordCheck(r, "void".equals(crcUpd.get("reply")),
                        "session CRC32.update returns void: " + crcUpd);
                Map<String, Object> crcVal = selfTestCall(store, sid,
                        "Ljava/util/zip/CRC32;", "getValue", "()J", crcHandle);
                recordCheck(r, Json.write(Wire.prim("J", 0xCBF43926L))
                        .equals(Json.write("value".equals(crcVal.get("reply")) ? crcVal.get("value") : null)),
                        "session CRC32(123456789) equals 0xCBF43926: " + crcVal);
                selfTestCall(store, sid, "Ljava/util/zip/CRC32;", "reset", "()V", crcHandle);
                Map<String, Object> crcZero = selfTestCall(store, sid,
                        "Ljava/util/zip/CRC32;", "getValue", "()J", crcHandle);
                recordCheck(r, Json.write(Wire.prim("J", 0L))
                        .equals(Json.write("value".equals(crcZero.get("reply")) ? crcZero.get("value") : null)),
                        "session CRC32 after reset equals 0: " + crcZero);
            }

            // Pattern.compile("\\p{L}+") -> matcher("abc123") -> find() -> group() through SessionStore.
            Map<String, Object> patReply = selfTestCall(store, sid,
                    "Ljava/util/regex/Pattern;", "compile",
                    "(Ljava/lang/String;)Ljava/util/regex/Pattern;",
                    null, Wire.string("\\p{L}+"));
            Object patHandle = "value".equals(patReply.get("reply")) ? patReply.get("value") : null;
            recordCheck(r, patHandle instanceof Map
                    && "handle".equals(((Map<?, ?>) patHandle).get("t"))
                    && "Ljava/util/regex/Pattern;".equals(((Map<?, ?>) patHandle).get("class")),
                    "session Pattern.compile returns Pattern handle: " + patReply);
            if (patHandle != null) {
                Map<String, Object> matReply = selfTestCall(store, sid,
                        "Ljava/util/regex/Pattern;", "matcher",
                        "(Ljava/lang/CharSequence;)Ljava/util/regex/Matcher;",
                        patHandle, Wire.string("abc123"));
                Object matHandle = "value".equals(matReply.get("reply")) ? matReply.get("value") : null;
                recordCheck(r, matHandle instanceof Map
                        && "Ljava/util/regex/Matcher;".equals(((Map<?, ?>) matHandle).get("class")),
                        "session Pattern.matcher returns Matcher handle: " + matReply);
                if (matHandle != null) {
                    Map<String, Object> findReply = selfTestCall(store, sid,
                            "Ljava/util/regex/Matcher;", "find", "()Z", matHandle);
                    recordCheck(r, Json.write(Wire.prim("Z", Boolean.TRUE))
                            .equals(Json.write("value".equals(findReply.get("reply")) ? findReply.get("value") : null)),
                            "session Matcher.find returns true: " + findReply);
                    Map<String, Object> grpReply = selfTestCall(store, sid,
                            "Ljava/util/regex/Matcher;", "group", "()Ljava/lang/String;", matHandle);
                    recordCheck(r, Json.write(Wire.string("abc"))
                            .equals(Json.write("value".equals(grpReply.get("reply")) ? grpReply.get("value") : null)),
                            "session Matcher.group returns abc: " + grpReply);
                }
            }
        } finally {
            store.closeAll();
        }
    }

    private static void recordCheck(SelfTest.Result r, boolean ok, String what) {
        if (ok) {
            r.passed++;
        } else {
            r.failed.add(what);
        }
    }

    private static Map<String, Object> selfTestCall(
            SessionStore store, long sid, String cls, String name, String desc, Object receiver, Object... args) {
        Map<String, Object> f = new LinkedHashMap<>();
        f.put("id", 102L);
        f.put("op", "session_call");
        f.put("session", sid);
        f.put("class", cls);
        f.put("name", name);
        f.put("descriptor", desc);
        f.put("receiver", receiver);
        List<Object> a = new ArrayList<>();
        for (Object x : args) {
            a.add(x);
        }
        f.put("args", a);
        return Server.handle(Json.write(f).getBytes(StandardCharsets.US_ASCII), store);
    }
}
