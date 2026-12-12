package jdkhelper;

import java.io.BufferedInputStream;
import java.io.BufferedOutputStream;
import java.io.DataInputStream;
import java.io.EOFException;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.util.LinkedHashMap;
import java.util.Map;

/**
 * The frame loop of {@code jdkhelper serve} ({@code docs/DEOBF.md} §3.4): a frame is a 4-byte
 * big-endian byte count and that many bytes of UTF-8 JSON, at most {@link #MAX_FRAME}. Every
 * frame the client sends has an {@code id} and an {@code op} ({@code hello},
 * {@code self-test} or {@code call}); the reply frame repeats the {@code id}. Requests are
 * answered one at a time, in order; no state survives from one to the next. The loop ends at
 * the end of the input. A count above the limit or a frame cut short ends the process with
 * status 3, since the stream cannot be read any further. A frame with more JSON values than
 * {@link Json#MAX_VALUES} is refused while it is read; the reply keeps the id the frame starts
 * with ({@code {"id":<n>,}, as the client writes it), so the stream stays in step.
 */
final class Server {
    private Server() {}

    /** The largest frame either side accepts: 256 MiB. */
    static final int MAX_FRAME = 256 << 20;

    /** A frame that cannot be read: the stream is no longer in step. */
    static final class FrameException extends IOException {
        private static final long serialVersionUID = 1L;

        FrameException(String message) {
            super(message);
        }
    }

    /** Shared store used by single-frame {@link #handle(byte[])} calls (such as {@link SelfTest}). */
    private static final SessionStore DEFAULT_SESSIONS = new SessionStore();

    static void serve(InputStream in, OutputStream out) throws IOException {
        DataInputStream din = new DataInputStream(new BufferedInputStream(in, 1 << 16));
        OutputStream bout = new BufferedOutputStream(out, 1 << 16);
        SessionStore sessions = new SessionStore();
        try {
            while (true) {
                byte[] frame = readFrame(din);
                if (frame == null) {
                    bout.flush();
                    return;
                }
                writeFrame(bout, Json.write(handle(frame, sessions)).getBytes(StandardCharsets.US_ASCII));
            }
        } finally {
            sessions.closeAll();
        }
    }

    /** The next frame's bytes, or null at the end of the input. */
    static byte[] readFrame(DataInputStream in) throws IOException {
        int b0 = in.read();
        if (b0 < 0) {
            return null;
        }
        byte[] rest = new byte[3];
        try {
            in.readFully(rest);
        } catch (EOFException e) {
            throw new FrameException("the input ended inside a frame's count");
        }
        long len = ((long) b0 << 24) | ((rest[0] & 0xffL) << 16) | ((rest[1] & 0xffL) << 8) | (rest[2] & 0xffL);
        if (len > MAX_FRAME) {
            throw new FrameException("a frame of " + len + " bytes, over the limit");
        }
        byte[] buf = new byte[(int) len];
        try {
            in.readFully(buf);
        } catch (EOFException e) {
            throw new FrameException("the input ended inside a frame");
        }
        return buf;
    }

    static void writeFrame(OutputStream out, byte[] payload) throws IOException {
        if (payload.length > MAX_FRAME) {
            throw new FrameException("a reply over the frame limit");
        }
        int n = payload.length;
        out.write(new byte[] {(byte) (n >>> 24), (byte) (n >>> 16), (byte) (n >>> 8), (byte) n});
        out.write(payload);
        out.flush();
    }

    /** The reply to one frame, using {@link #DEFAULT_SESSIONS}. */
    static Map<String, Object> handle(byte[] frame) {
        return handle(frame, DEFAULT_SESSIONS);
    }

    /** The reply to one frame against {@code sessions}. */
    static Map<String, Object> handle(byte[] frame, SessionStore sessions) {
        Map<String, Object> request;
        try {
            Object v = Json.parse(Json.utf8(frame));
            if (!(v instanceof Map)) {
                return error(null, "a frame is a JSON object");
            }
            @SuppressWarnings("unchecked")
            Map<String, Object> m = (Map<String, Object>) v;
            request = m;
        } catch (Json.TooLarge e) {
            Long id = leadingId(frame);
            if (id == null) {
                return error(null, "malformed frame: " + e.getMessage());
            }
            Map<String, Object> reply = new LinkedHashMap<>();
            reply.put("id", id);
            reply.putAll(Exec.refused("the request has " + e.getMessage()));
            return reply;
        } catch (Json.ParseException e) {
            return error(null, "malformed frame: " + e.getMessage());
        }
        Object id = request.get("id");
        if (!(id instanceof Long)) {
            return error(null, "a frame without an id");
        }
        Object op = request.get("op");
        Map<String, Object> reply = new LinkedHashMap<>();
        reply.put("id", id);
        if ("hello".equals(op)) {
            reply.putAll(Main.hello());
        } else if ("self-test".equals(op)) {
            SelfTest.Result r = SelfTest.run(false);
            reply.put("passed", (long) r.passed);
            reply.put("failed", r.failed);
        } else if ("call".equals(op)) {
            reply.putAll(Exec.call(request));
        } else if ("session_open".equals(op)) {
            reply.putAll(sessions.open(request));
        } else if ("session_call".equals(op)) {
            reply.putAll(sessions.call(request));
        } else if ("session_close".equals(op)) {
            reply.putAll(sessions.close(request));
        } else {
            reply.putAll(Exec.refused("unknown op " + op));
        }
        return reply;
    }

    /** The id of a frame that starts {@code {"id":<n>,} (or ends there), else null. */
    static Long leadingId(byte[] frame) {
        byte[] head = "{\"id\":".getBytes(StandardCharsets.US_ASCII);
        if (frame.length < head.length) {
            return null;
        }
        for (int i = 0; i < head.length; i++) {
            if (frame[i] != head[i]) {
                return null;
            }
        }
        long id = 0;
        int i = head.length;
        int start = i;
        while (i < frame.length && frame[i] >= '0' && frame[i] <= '9' && i - start < 18) {
            id = id * 10 + (frame[i] - '0');
            i++;
        }
        boolean canonical = i > start && (frame[start] != '0' || i == start + 1);
        if (!canonical || i >= frame.length || frame[i] != ',' && frame[i] != '}') {
            return null;
        }
        return id;
    }

    private static Map<String, Object> error(Object id, String what) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("id", id);
        m.put("error", what);
        return m;
    }
}
