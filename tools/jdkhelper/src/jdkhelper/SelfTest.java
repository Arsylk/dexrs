package jdkhelper;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.DataInputStream;
import java.io.IOException;
import java.lang.reflect.Member;
import java.lang.reflect.Modifier;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * The helper's self-test ({@code docs/TESTING.md}, plugin phase oracles): the framing, every
 * whitelist refusal of {@code docs/DEOBF.md} §3.4 ({@code Cipher.init} outside the decrypt and
 * unwrap modes, {@code SecureRandom}, a transformation outside Android's table for the
 * requested API range, a non-public member, {@code BigInteger.hashCode}), the regex subset and
 * read budget, the size caps, the Unicode stability lists per method, and the round trip of
 * lone surrogates. Every check runs a frame through {@link Server#handle} where it can, so the
 * test covers the path the client takes. The handshake runs the quick form; the
 * {@code self-test} command adds the checks that build 4 MiB values. The Unicode checks run
 * twice: as the running JDK answers them, and as a JDK the lists do not know answers them
 * (every table method refused, {@link Unicode#asIfUnknownJdk}), so that a newer JDK still
 * passes the handshake and only loses the table methods. The regex checks include the deepest
 * pattern the stack bounds accept, run on the serve thread: a platform that ignores the thread's
 * stack size fails the handshake instead of a call.
 */
final class SelfTest {
    private SelfTest() {}

    /** How many checks passed, and the description of every one that failed. */
    static final class Result {
        int passed;
        final List<Object> failed = new ArrayList<>();
    }

    private static Result result;

    private static void check(boolean ok, String what) {
        if (ok) {
            result.passed++;
        } else {
            result.failed.add(what);
        }
    }

    /** Runs every check; {@code full} adds the ones that build values of 2^22 elements. */
    static synchronized Result run(boolean full) {
        result = new Result();
        try {
            boolean known = Unicode.jdkUnicode() != null;
            framing();
            json();
            surrogates(known);
            table();
            crypto();
            bigNumbers();
            strictMath();
            regex(full);
            unicodeLists();
            unicode(known);
            if (known) {
                Unicode.asIfUnknownJdk(() -> {
                    surrogates(false);
                    unicode(false);
                });
            }
            caps(full);
            sessions(full);
        } catch (Throwable t) {
            if (t instanceof VirtualMachineError) {
                throw (VirtualMachineError) t;
            }
            result.failed.add("the self-test threw " + t);
        }
        return result;
    }

    // -----------------------------------------------------------------------------------
    // Requests

    private static Map<String, Object> member(String cls, String name, String desc) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("class", cls);
        m.put("name", name);
        m.put("descriptor", desc);
        return m;
    }

    /** A call frame's reply, the frame run through {@link Server#handle}. */
    private static Map<String, Object> call(int min, String member, Object receiver, Object... args) {
        int arrow = member.indexOf("->");
        int paren = member.indexOf('(');
        Map<String, Object> f = new LinkedHashMap<>();
        f.put("id", 7L);
        f.put("op", "call");
        Map<String, Object> api = new LinkedHashMap<>();
        api.put("min", (long) min);
        api.put("max", 37L);
        f.put("api", api);
        f.putAll(member(member.substring(0, arrow), member.substring(arrow + 2, paren), member.substring(paren)));
        f.put("receiver", receiver);
        List<Object> a = new ArrayList<>();
        for (Object x : args) {
            a.add(x);
        }
        f.put("args", a);
        Map<String, Object> reply = Server.handle(Json.write(f).getBytes(StandardCharsets.US_ASCII));
        if (!Long.valueOf(7).equals(reply.get("id"))) {
            throw new IllegalStateException("the reply lost its id: " + reply);
        }
        return reply;
    }

    private static Map<String, Object> call(String member, Object receiver, Object... args) {
        return call(21, member, receiver, args);
    }

    private static boolean refused(Map<String, Object> r, String because) {
        return "refused".equals(r.get("reply")) && String.valueOf(r.get("reason")).contains(because);
    }

    private static Object valueOf(Map<String, Object> r) {
        return "value".equals(r.get("reply")) ? r.get("value") : null;
    }

    private static Map<String, Object> obj(String type, Object... steps) {
        List<Object> s = new ArrayList<>();
        for (Object x : steps) {
            s.add(x);
        }
        return Wire.object(type, s);
    }

    private static Map<String, Object> step(String member, Object... args) {
        int arrow = member.indexOf("->");
        int paren = member.indexOf('(');
        List<Object> a = new ArrayList<>();
        for (Object x : args) {
            a.add(x);
        }
        return Wire.step(member.substring(0, arrow), member.substring(arrow + 2, paren), member.substring(paren), a);
    }

    private static Map<String, Object> bytes(String hex) {
        byte[] b = new byte[hex.length() / 2];
        for (int i = 0; i < b.length; i++) {
            b[i] = (byte) Integer.parseInt(hex.substring(2 * i, 2 * i + 2), 16);
        }
        return Wire.primArray("[B", b);
    }

    private static Map<String, Object> str(String s) {
        return Wire.string(s);
    }

    private static Map<String, Object> i(int n) {
        return Wire.prim("I", n);
    }

    // -----------------------------------------------------------------------------------
    // The checks

    private static void framing() throws IOException {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        Server.writeFrame(out, "{\"id\":1}".getBytes(StandardCharsets.US_ASCII));
        Server.writeFrame(out, new byte[0]);
        DataInputStream in = new DataInputStream(new ByteArrayInputStream(out.toByteArray()));
        check(new String(Server.readFrame(in), StandardCharsets.US_ASCII).equals("{\"id\":1}"), "framing: a frame round trip");
        check(Server.readFrame(in).length == 0, "framing: an empty frame");
        check(Server.readFrame(in) == null, "framing: the end of the input");
        boolean oversized = false;
        try {
            Server.readFrame(new DataInputStream(new ByteArrayInputStream(new byte[] {(byte) 0xff, -1, -1, -1})));
        } catch (Server.FrameException e) {
            oversized = true;
        }
        check(oversized, "framing: a count over 256 MiB is refused before reading");
        boolean truncated = false;
        try {
            Server.readFrame(new DataInputStream(new ByteArrayInputStream(new byte[] {0, 0, 0, 5, 'x'})));
        } catch (Server.FrameException e) {
            truncated = true;
        }
        check(truncated, "framing: a frame cut short is an error");
        Map<String, Object> bad = Server.handle("{\"id\":".getBytes(StandardCharsets.US_ASCII));
        check(bad.containsKey("error") && bad.get("id") == null, "framing: malformed JSON is an error reply without an id");
        Map<String, Object> badUtf8 = Server.handle(new byte[] {'"', (byte) 0xc3, '"'});
        check(badUtf8.containsKey("error"), "framing: malformed UTF-8 is an error reply");
        Map<String, Object> hello = Server.handle("{\"id\":0,\"op\":\"hello\"}".getBytes(StandardCharsets.US_ASCII));
        check(Long.valueOf(0).equals(hello.get("id")) && "dexrs-jdkhelper".equals(hello.get("helper"))
                && Main.VERSION.equals(hello.get("version"))
                && Long.valueOf(Main.PROTOCOL).equals(hello.get("protocol"))
                && Long.valueOf(Main.SESSION_PROTOCOL).equals(hello.get("session_protocol"))
                && hello.get("vendor") instanceof String,
                "framing: hello names the helper, its version, protocols, and the JDK");
        Map<String, Object> op = Server.handle("{\"id\":4,\"op\":\"other\"}".getBytes(StandardCharsets.US_ASCII));
        check(refused(op, "unknown op"), "framing: an unknown op is refused");
        check(Long.valueOf(42).equals(Server.leadingId(ascii("{\"id\":42,\"op\":\"call\"}")))
                && Long.valueOf(0).equals(Server.leadingId(ascii("{\"id\":0}")))
                && Server.leadingId(ascii("{\"id\":042,")) == null && Server.leadingId(ascii("{\"op\":1}")) == null
                && Server.leadingId(ascii("{\"id\":7")) == null, "framing: the leading id of a frame");
        check(utf8("a\u00e9\u20ac\ud83d\ude00".getBytes(StandardCharsets.UTF_8)), "framing: UTF-8 of one to four bytes reads");
        int[][] malformed = {{0xc0, 0x80}, {0xc3}, {0xe0, 0x80, 0x80}, {0xed, 0xa0, 0x80}, {0xf4, 0x90, 0x80, 0x80},
            {0xf8, 0x88, 0x80, 0x80, 0x80}, {0x80}, {0xe2, 0x82}, {0xe2, 0x28, 0xa1}};
        for (int[] b : malformed) {
            byte[] bytes = new byte[b.length];
            for (int k = 0; k < b.length; k++) {
                bytes[k] = (byte) b[k];
            }
            check(!utf8(bytes), "framing: malformed UTF-8 is refused: " + java.util.Arrays.toString(b));
        }
    }

    private static byte[] ascii(String s) {
        return s.getBytes(StandardCharsets.US_ASCII);
    }

    /** Whether {@code b} reads as UTF-8 to the string Java's decoder makes of it. */
    private static boolean utf8(byte[] b) {
        try {
            return Json.utf8(b).equals(new String(b, StandardCharsets.UTF_8));
        } catch (Json.ParseException e) {
            return false;
        }
    }

    private static void json() throws Json.ParseException {
        String lone = "a\ud800b\udc00􏿿";
        String text = Json.write(Wire.string(lone));
        check(text.equals("{\"t\":\"string\",\"v\":\"a\\ud800b\\udc00\\udbff\\udfff\"}"),
                "lone surrogates are written as \\u escapes: " + text);
        Object back = Json.parse(text);
        check(back instanceof Map && lone.equals(((Map<?, ?>) back).get("v")), "lone surrogates read back unchanged");
        check(refused(call("Ljava/lang/Character;->isLetter(I)Z", null,
                Wire.kind("unknown", "type", "I")), "cannot cross"), "an unknown value is refused");
        Map<String, Object> badLong = Wire.kind("long", "v", "01");
        check(refused(call("Ljava/math/BigInteger;->valueOf(J)Ljava/math/BigInteger;", null, badLong),
                "canonical"), "a long that is not canonical decimal is refused");
    }

    /** The reason every table method gets on a JDK the Unicode lists do not know. */
    private static final String UNKNOWN_JDK = "Unicode version is not known";

    /** Whether {@code r} is refused because of {@code because}, or, on an unknown JDK, refused as such. */
    private static boolean refusedOn(boolean known, Map<String, Object> r, String because) {
        return refused(r, known ? because : UNKNOWN_JDK);
    }

    /** Whether {@code r} is the value {@code want}, or, on an unknown JDK, refused as such. */
    private static boolean answersOn(boolean known, Map<String, Object> r, Object want) {
        return known ? Json.write(want).equals(Json.write(valueOf(r))) : refused(r, UNKNOWN_JDK);
    }

    private static void surrogates(boolean known) {
        // Through a call: strip() returns its receiver's lone surrogate unchanged.
        Map<String, Object> r = call(33, "Ljava/lang/String;->strip()Ljava/lang/String;", str(" \udc01x\ud802 "));
        check(answersOn(known, r, str("\udc01x\ud802")), "lone surrogates cross a call both ways: " + r);
    }

    private static void table() throws Wire.Refusal {
        check(Whitelist.tableErrors().isEmpty(), "the whitelist table reads: " + Whitelist.tableErrors());
        int rows = 0;
        for (Whitelist.Row r : Whitelist.rows()) {
            rows++;
            Member m;
            try {
                m = r.member();
            } catch (Wire.Refusal e) {
                check(false, "row " + r.key() + " resolves on this JDK: " + e.getMessage());
                continue;
            }
            check(Modifier.isPublic(m.getModifiers()) && Modifier.isPublic(m.getDeclaringClass().getModifiers()),
                    "row " + r.key() + " is a public member of a public class");
            check(Whitelist.CITES.containsKey(r.family), "row " + r.key() + " has sources");
            check(r.since >= 1 && r.since <= Unicode.KNOWN_API, "row " + r.key() + " has an API level");
            check(!Whitelist.REFUSED.containsKey(r.key()), "row " + r.key() + " is not also refused");
            if (r.isField()) {
                check(r.use == Whitelist.BUILD, "field row " + r.key() + " is a build step only");
            }
        }
        check(rows > 150, "the whitelist has its rows");
        // Non-public members are refused: by the table, and by the resolution itself.
        check(refused(call("Ljava/lang/String;->coder()B", str("x")), "not on the helper's whitelist"),
                "a non-public member is refused");
        check(Whitelist.publicMethod(String.class, "coder", new Class<?>[0]) == null,
                "a package-private method does not resolve");
        check(Whitelist.publicConstructor(StringBuilder.class.getSuperclass(), new Class<?>[0]) == null,
                "a constructor of a non-public class does not resolve");
        check(refused(call("Ljava/lang/AbstractStringBuilder;->length()I", str("x")), "whitelist"),
                "a member of a non-public class is refused");
        check(refused(call("Ljava/math/BigInteger;->hashCode()I",
                obj("Ljava/math/BigInteger;", step("Ljava/math/BigInteger;->valueOf(J)Ljava/math/BigInteger;",
                        Wire.prim("J", 5L)))), "P14"), "BigInteger.hashCode is refused");
        check(refused(call("Ljava/math/BigDecimal;->hashCode()I", null), "P14"), "BigDecimal.hashCode is refused");
        check(refused(call("Ljava/security/SecureRandom;-><init>()V", null), "not deterministic"),
                "SecureRandom is refused");
        check(refused(call("Ljavax/crypto/KeyGenerator;->generateKey()Ljavax/crypto/SecretKey;", null),
                "not deterministic"), "KeyGenerator is refused");
        check(refused(call("Ljava/lang/Math;->sin(D)D", null, Wire.prim("D", 1.0)), "P15"),
                "java.lang.Math transcendentals are refused");
        check(refused(call("Ljavax/crypto/Cipher;->doFinal([B)[B", null, bytes("00")), "receiver"),
                "an instance member without a receiver is refused");
        check(refused(call("Ljava/util/Locale;->ROOT()Ljava/util/Locale;", null), "whitelist"),
                "a field is not a call");
        check(refused(call("Ljava/lang/String;->strip()Ljava/lang/String;",
                Wire.kind("class", "v", "Ljava/lang/String;")), "cannot cross"), "a class literal is refused");
    }

    private static final String KEY = "2b7e151628aed2a6abf7158809cf4f3c";
    private static final String IV = "000102030405060708090a0b0c0d0e0f";
    private static final String CBC1 = "7649abac8119b246cee98e9b12e9197d";
    private static final String PLAIN1 = "6bc1bee22e409f96e93d7e117393172a";

    private static Map<String, Object> cipher(String t, int mode, Map<String, Object> key, Map<String, Object> spec) {
        List<Object> init = new ArrayList<>();
        init.add(i(mode));
        init.add(key);
        String desc = "(ILjava/security/Key;)V";
        if (spec != null) {
            init.add(spec);
            desc = "(ILjava/security/Key;Ljava/security/spec/AlgorithmParameterSpec;)V";
        }
        return obj("Ljavax/crypto/Cipher;",
                step("Ljavax/crypto/Cipher;->getInstance(Ljava/lang/String;)Ljavax/crypto/Cipher;", str(t)),
                Wire.step("Ljavax/crypto/Cipher;", "init", desc, init));
    }

    /**
     * The second block of the ECB/PKCS5Padding encryption of a 16-byte plaintext under
     * {@link #KEY}: a block of sixteen 0x10 bytes, encrypted here by SunJCE.
     */
    private static String ecbPaddingBlock() {
        try {
            javax.crypto.Cipher c = javax.crypto.Cipher.getInstance("AES/ECB/NoPadding", "SunJCE");
            c.init(javax.crypto.Cipher.ENCRYPT_MODE,
                    new javax.crypto.spec.SecretKeySpec(java.util.HexFormat.of().parseHex(KEY), "AES"));
            byte[] pad = new byte[16];
            java.util.Arrays.fill(pad, (byte) 16);
            return java.util.HexFormat.of().formatHex(c.doFinal(pad));
        } catch (java.security.GeneralSecurityException e) {
            throw new IllegalStateException(e);
        }
    }

    private static Map<String, Object> aesKey(String hex) {
        return obj("Ljavax/crypto/spec/SecretKeySpec;",
                step("Ljavax/crypto/spec/SecretKeySpec;-><init>([BLjava/lang/String;)V", bytes(hex), str("AES")));
    }

    private static Map<String, Object> iv(String hex) {
        return obj("Ljavax/crypto/spec/IvParameterSpec;", step("Ljavax/crypto/spec/IvParameterSpec;-><init>([B)V", bytes(hex)));
    }

    private static void crypto() {
        String doFinal = "Ljavax/crypto/Cipher;->doFinal([B)[B";
        // NIST SP 800-38A F.2.2, CBC-AES128.Decrypt, block 1.
        Object plain = valueOf(call(doFinal, cipher("AES/CBC/NoPadding", 2, aesKey(KEY), iv(IV)), bytes(CBC1)));
        check(Json.write(bytes(PLAIN1)).equals(Json.write(plain)), "AES/CBC decrypts SP 800-38A's vector: " + plain);
        check(refused(call(doFinal, cipher("AES/CBC/NoPadding", 1, aesKey(KEY), iv(IV)), bytes(CBC1)),
                "DECRYPT_MODE and UNWRAP_MODE only"), "Cipher.init in ENCRYPT_MODE is refused");
        check(refused(call(doFinal, cipher("AES/CBC/NoPadding", 3, aesKey(KEY), iv(IV)), bytes(CBC1)),
                "DECRYPT_MODE and UNWRAP_MODE only"), "Cipher.init in WRAP_MODE is refused");
        check(refused(call(9, doFinal, cipher("AES/GCM/NoPadding", 2, aesKey(KEY), null), bytes(CBC1)),
                "Android's Cipher table"), "GCM from API 9 is outside Android's table (10+)");
        check(refused(call(26, doFinal, cipher("AES/CFB8/NoPadding", 2, aesKey(KEY), iv(IV)), bytes(CBC1)),
                "Android's Cipher table"), "CFB8 is not in Android's table");
        check(refused(call(26, doFinal, cipher("AES/CTS/NoPadding", 2, aesKey(KEY), iv(IV)), bytes(CBC1)),
                "Android's Cipher table"), "CTS is left out");
        // §3.6 P10: AES, DES and DESede alone mean /ECB/PKCS5Padding from API 14. A one-block
        // ECB/PKCS5 ciphertext of the 16-byte PLAIN1 is PLAIN1's NIST block then a full padding
        // block; the algorithm-only name decrypts it to PLAIN1, NoPadding would keep the padding.
        String ecb = "3ad77bb40d7a3660a89ecaf32466ef97" + ecbPaddingBlock();
        Object alone = valueOf(call(doFinal, cipher("aes", 2, aesKey(KEY), null), bytes(ecb)));
        check(Json.write(bytes(PLAIN1)).equals(Json.write(alone)),
                "an algorithm-only AES is ECB/PKCS5Padding (§3.6 P10): " + alone);
        check(refused(call(13, doFinal, cipher("AES", 2, aesKey(KEY), null), bytes(ecb)), "P10"),
                "an algorithm-only transformation below API 14 is refused");
        check(refused(call(doFinal, cipher("Blowfish", 2, aesKey(KEY), null), bytes(ecb)), "P10"),
                "an algorithm-only name P10 does not confirm is refused");
        check(refused(call(doFinal, cipher("AES/CBC/NoPadding", 2, aesKey(KEY), null), bytes(CBC1)), "IvParameterSpec"),
                "CBC without an IV is refused");
        Map<String, Object> desKey = obj("Ljavax/crypto/spec/SecretKeySpec;",
                step("Ljavax/crypto/spec/SecretKeySpec;-><init>([BLjava/lang/String;)V", bytes("0123456789abcdef"), str("DES")));
        check(refused(call(doFinal, cipher("AES/ECB/NoPadding", 2, desKey, null), bytes(CBC1)), "a key of `DES`"),
                "a key of another algorithm is refused");
        Map<String, Object> threw = call(doFinal, cipher("AES/CBC/PKCS5Padding", 2, aesKey(KEY), iv(IV)), bytes(CBC1));
        check("threw".equals(threw.get("reply")) && String.valueOf(threw.get("class")).endsWith("BadPaddingException;"),
                "a bad padding is the exception's class: " + threw);
        // docs/DEOBF.md section 11.2, the appended-key decryptor: the blob's last 16 bytes are the
        // key and the bytes before them the ciphertext, decrypted with whitelisted members only
        // (getInstance, init with a SecretKeySpec of the algorithm, doFinal), as the plugin's
        // Eval.tryDecrypt does. The blob is "appended-key ok é" under the key
        // "0123456789abcdef" (AES/ECB/PKCS5Padding, SunJCE), followed by that key.
        String appendedKey = "30313233343536373839616263646566";
        Object appended = valueOf(call(doFinal, cipher("AES/ECB/PKCS5Padding", 2, aesKey(appendedKey), null),
                bytes("2a08f1d5e618072d0c32901345025cd325c71f2e9beb4b23e191a816fc978cd9")));
        check(Json.write(bytes("617070656e6465642d6b6579206f6b20c3a9")).equals(Json.write(appended)),
                "an appended-key blob decrypts with its tail as the key: " + appended);
        check(refused(call("Ljavax/crypto/Cipher;->getInstance(Ljava/lang/String;)Ljavax/crypto/Cipher;",
                null, str("RC2/ECB/PKCS5Padding")), "Android's Cipher table"),
                "the appended-key probe of a cipher outside Android's table is refused");
        Map<String, Object> inst = call("Ljavax/crypto/Cipher;->getInstance(Ljava/lang/String;)Ljavax/crypto/Cipher;",
                null, str("aes/cbc/pkcs5padding"));
        check(Json.write(valueOf(inst)).contains("\"aes/cbc/pkcs5padding\""), "a factory answers with its recipe: " + inst);
        // RFC 2202 test case 2 for HMAC-MD5 and RFC 1321's MD5("abc").
        Map<String, Object> hmacKey = obj("Ljavax/crypto/spec/SecretKeySpec;",
                step("Ljavax/crypto/spec/SecretKeySpec;-><init>([BLjava/lang/String;)V", bytes("4a656665"), str("HmacMD5")));
        Map<String, Object> mac = obj("Ljavax/crypto/Mac;",
                step("Ljavax/crypto/Mac;->getInstance(Ljava/lang/String;)Ljavax/crypto/Mac;", str("HmacMD5")),
                step("Ljavax/crypto/Mac;->init(Ljava/security/Key;)V", hmacKey));
        Object tag = valueOf(call("Ljavax/crypto/Mac;->doFinal([B)[B", mac,
                bytes("7768617420646f2079612077616e7420666f72206e6f7468696e673f")));
        check(Json.write(bytes("750c783e6ab0b503eaa86e310a5db738")).equals(Json.write(tag)), "HMAC-MD5 of RFC 2202: " + tag);
        check(refused(call(9, "Ljavax/crypto/Mac;->getInstance(Ljava/lang/String;)Ljavax/crypto/Mac;", null,
                str("HmacSHA224")), "Mac table"), "HmacSHA224 at API 9 to 21 is outside Android's table");
        Map<String, Object> md = obj("Ljava/security/MessageDigest;",
                step("Ljava/security/MessageDigest;->getInstance(Ljava/lang/String;)Ljava/security/MessageDigest;", str("MD5")),
                step("Ljava/security/MessageDigest;->update([B)V", bytes("616263")));
        Object digest = valueOf(call("Ljava/security/MessageDigest;->digest()[B", md));
        check(Json.write(bytes("900150983cd24fb0d6963f7d28e17f72")).equals(Json.write(digest)), "MD5(abc): " + digest);
        check(refused(call("Ljava/security/MessageDigest;->getInstance(Ljava/lang/String;)Ljava/security/MessageDigest;",
                null, str("SHA-256")), "Rust"), "SHA-256 is Rust's");
    }

    private static Map<String, Object> big(long v) {
        return obj("Ljava/math/BigInteger;", step("Ljava/math/BigInteger;->valueOf(J)Ljava/math/BigInteger;", Wire.prim("J", v)));
    }

    private static void bigNumbers() {
        Object sum = valueOf(call("Ljava/math/BigInteger;->add(Ljava/math/BigInteger;)Ljava/math/BigInteger;",
                big(Long.MAX_VALUE), big(1)));
        check(Json.write(sum).equals(Json.write(obj("Ljava/math/BigInteger;",
                step("Ljava/math/BigInteger;-><init>([B)V", bytes("008000000000000000"))))),
                "BigInteger.add answers with a canonical recipe: " + sum);
        Object text = valueOf(call("Ljava/math/BigInteger;->toString(I)Ljava/lang/String;", big(-255), i(16)));
        check(Json.write(text).equals(Json.write(str("-ff"))), "BigInteger.toString(16): " + text);
        check(refused(call("Ljava/math/BigInteger;->pow(I)Ljava/math/BigInteger;", big(3), i(1 << 20)), "bits"),
                "a power past the size cap is refused");
        check(refused(call("Ljava/math/BigInteger;-><init>(Ljava/lang/String;)V", null, str("+5")), "digits"),
                "a BigInteger with a plus sign is refused");
        Map<String, Object> quotient = call("Ljava/math/BigInteger;->divide(Ljava/math/BigInteger;)Ljava/math/BigInteger;",
                big(1), big(0));
        check("threw".equals(quotient.get("reply")) && "Ljava/lang/ArithmeticException;".equals(quotient.get("class")),
                "a division by zero is the exception's class");
        Map<String, Object> dec = obj("Ljava/math/BigDecimal;",
                step("Ljava/math/BigDecimal;-><init>(Ljava/lang/String;)V", str("1.50")));
        Map<String, Object> halfUp = obj("Ljava/math/RoundingMode;", Wire.step("Ljava/math/RoundingMode;", "HALF_UP",
                "Ljava/math/RoundingMode;", List.of()));
        Object scaled = valueOf(call("Ljava/math/BigDecimal;->setScale(ILjava/math/RoundingMode;)Ljava/math/BigDecimal;",
                dec, i(0), halfUp));
        check(Json.write(scaled).contains("\"[B\",\"v\":[2]") && Json.write(scaled).contains("{\"t\":\"int\",\"v\":0}"),
                "BigDecimal.setScale(0, HALF_UP) of 1.50 is 2: " + scaled);
        Object plain = valueOf(call("Ljava/math/BigDecimal;->toPlainString()Ljava/lang/String;", dec));
        check(Json.write(plain).equals(Json.write(str("1.50"))), "BigDecimal.toPlainString");
        Map<String, Object> zero = obj("Ljava/math/BigDecimal;",
                step("Ljava/math/BigDecimal;-><init>(Ljava/lang/String;)V", str("0.00")));
        check(refused(call("Ljava/math/BigDecimal;->stripTrailingZeros()Ljava/math/BigDecimal;", zero), "zero"),
                "stripTrailingZeros of zero is refused");
        check(refused(call("Ljava/math/BigDecimal;->valueOf(D)Ljava/math/BigDecimal;", null, Wire.prim("D", 0.1)),
                "Double.toString"), "BigDecimal.valueOf(double) is refused");
    }

    private static void strictMath() {
        Object sin = valueOf(call("Ljava/lang/StrictMath;->sin(D)D", null, Wire.prim("D", 1.0)));
        check(Json.write(sin).equals(Json.write(Wire.prim("D", Double.longBitsToDouble(0x3FEAED548F090CEEL)))),
                "StrictMath.sin(1.0) is fdlibm's: " + sin);
        Object nan = valueOf(call("Ljava/lang/StrictMath;->log(D)D", null, Wire.prim("D", -1.0)));
        check(Json.write(nan).equals("{\"t\":\"double\",\"v\":\"9221120237041090560\"}"),
                "a NaN result is canonical: " + nan);
        String atan2 = "Ljava/lang/StrictMath;->atan2(DD)D";
        check(refused(call(21, atan2, null, Wire.prim("D", Double.NaN), Wire.prim("D", 1.0)), "API 23"),
                "atan2 of a NaN is refused when the range holds API 23");
        Object nan2 = valueOf(call(24, atan2, null, Wire.prim("D", Double.NaN), Wire.prim("D", 1.0)));
        check(Json.write(nan2).equals("{\"t\":\"double\",\"v\":\"9221120237041090560\"}"),
                "atan2 of a NaN folds from API 24: " + nan2);
        check(refused(call(13, "Ljava/lang/StrictMath;->sin(D)D", null, Wire.prim("D", 1.0)), "from API 14"),
                "StrictMath below API 14 is refused");
    }

    private static void regex(boolean full) throws Wire.Refusal {
        String split = "Ljava/lang/String;->split(Ljava/lang/String;)[Ljava/lang/String;";
        String matches = "Ljava/lang/String;->matches(Ljava/lang/String;)Z";
        Object parts = valueOf(call(split, str("a1b22c333"), str("[0-9]+")));
        check(Json.write(parts).equals("{\"t\":\"[Ljava/lang/String;\",\"v\":[{\"t\":\"string\",\"v\":\"a\"},"
                + "{\"t\":\"string\",\"v\":\"b\"},{\"t\":\"string\",\"v\":\"c\"}]}"), "split by a class: " + parts);
        String all = "Ljava/lang/String;->replaceAll(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;";
        Object swapped = valueOf(call(all, str("k=v; a=b"), str("([a-z])=([a-z])"), str("$2=$1\\$")));
        check(Json.write(swapped).equals(Json.write(str("v=k$; b=a$"))), "replaceAll with $n and an escape: " + swapped);
        Object m = valueOf(call(matches, str("abcabc"), str("(?:abc)+")));
        check(Json.write(m).equals(Json.write(Wire.prim("Z", true))), "matches with a group");
        Object colon = valueOf(call(split, str("a:b"), str("[\\:]")));
        check(Json.write(colon).contains("\"v\":\"b\""), "a quoted colon in a class: " + colon);
        for (String outside : new String[] {".", "\\d", "\\w", "\\s", "\\b", "\\p{L}", "[^a]", "[a[b]]",
                "[a&&b]", "(?i)a", "(?=a)", "a*+", "\\1", "[a-]", "[a b]", "[']", "a{1001}", "]", "{",
                // ICU reads `[:` as a POSIX class.
                "[:digit:]", "[a:]", "[:;:]",
                // Loops over an empty match: no reads in OpenJDK, no end in ICU.
                "(?:)*", "()*?", "(a?)*?", "(?:a?)*?b", "x(?:a?)*?y", "(?:a|)*", "(?:^)+",
                "(?:(?:(?:(?:){1000}){1000}){1000}){1000}b", "(?:(?:(?:^){1000}){1000}){1000}",
                // Two empty alternatives: paths that double without a read.
                "(?:|)b", "(?:a?|b?)c", "x|||y",
                // Lowest counts that multiply past any input.
                "(?:(?:a{1000}){1000})",
                "(".repeat(Regex.MAX_NESTING + 1) + "a" + ")".repeat(Regex.MAX_NESTING + 1)}) {
            check(refused(call(split, str("abc"), str(outside)), "subset"), "outside the subset: " + outside);
        }
        check(refused(call(matches, str(""), str("(?:(?:(?:(?:){1000}){1000}){1000}){1000}")), "subset"),
                "matches refuses a loop over an empty match");
        check(refused(call(split, str("abc"), str("x*")), "empty string"), "a split pattern matching empty is refused");
        check(refused(call(all, str("abc"), str("(a)|b"), str("$1")), "takes no part"),
                "a replacement naming a group that did not match is refused");
        check(refused(call(all, str("abc"), str("(a)"), str("$12")), "followed by a digit"), "$12 is refused");
        check(refused(call(all, str("abc"), str("(a)+"), str("$1")), "quantified"),
                "a replacement naming a quantified group is refused");
        check(refused(call(all, str("abc"), str("a"), str("$x")), "not `$d`"), "a bare $ is refused");
        check(refused(call(split, str("é"), str("a")), "printable ASCII"), "non-ASCII input is refused");
        check(refused(call(9, split, str("abc"), str("b")), "from API 14"), "regex below API 14 is refused");
        check(refused(call(matches, str("a"), str("a".repeat(Regex.MAX_NODES))), "nodes"),
                "a pattern of more than " + Regex.MAX_NODES + " nodes is refused");
        // The stack bounds, from the pattern's shape and the input's length alone.
        String nested = "(?:" + "(?:".repeat(Regex.MAX_NESTING - 1) + "a|b" + ")".repeat(Regex.MAX_NESTING - 1) + ")*";
        check(refused(call(matches, str("a".repeat(Regex.MAX_INPUT)), str(nested)), "OpenJDK's stack"),
                "deep nesting over the longest input is refused");
        String captures = "((((((((((b))))))))))*c";
        check(refused(call(matches, str("b".repeat(Regex.MAX_INPUT - 1) + "c"), str(captures)), "stack"),
                "nested captures over the longest input are refused");
        String kept = "(?:(?:|(b))(?:|(b))(?:|(b))d)+e";
        check(refused(call(matches, str("d".repeat(20000) + "e"), str(kept)), "ICU's backtrack stack"),
                "backtrack frames past ICU's stack are refused");
        // The deepest recursion the bounds accept runs on this thread's stack.
        Regex.Shape deepest = Regex.shape(nested);
        int n = (int) (Regex.MAX_FRAMES / deepest.nodes - 2);
        try {
            Map<String, Object> r = call(matches, str("a".repeat(n)), str(nested));
            check(Json.write(valueOf(r)).equals(Json.write(Wire.prim("Z", true))),
                    "the deepest pattern the bounds accept answers: " + r);
        } catch (StackOverflowError e) {
            check(false, "the deepest pattern the bounds accept overflowed the serve thread's stack");
        }
        // A catastrophic pattern runs out of reads instead of time.
        // (JDK 9 and later memoize simpler nests such as (a+)+b; this one still takes billions.)
        String as = "a".repeat(30);
        long start = System.nanoTime();
        check(refused(call(matches, str(as), str("((a+)+)+b")), "budget"),
                "a catastrophic pattern is refused at the read budget");
        check(System.nanoTime() - start < 60_000_000_000L, "the read budget bounds the time");
        if (full) {
            // The most work per read the node cap allows: dead ends after every read.
            String deadEnds = "(?:(?:(?:a(?:" + "^c|".repeat(300) + "))+)+)+b";
            start = System.nanoTime();
            check(refused(call(matches, str(as), str(deadEnds)), "budget"),
                    "a catastrophic pattern with dead ends is refused at the read budget");
            check(System.nanoTime() - start < 60_000_000_000L, "the node cap bounds the time per read");
        }
        check(Regex.shape("(a)((b)c)*").quantified.size() == 2, "quantified groups are known");
    }

    /** A check of the lists that refuses by throwing. */
    private interface ListCheck {
        void run() throws Wire.Refusal;
    }

    /** Null when {@code c} lets the answer fold, else the refusal's reason. */
    private static String listReason(ListCheck c) {
        try {
            c.run();
            return null;
        } catch (Wire.Refusal e) {
            return e.getMessage();
        }
    }

    /** The lists themselves, whatever JDK runs the helper. */
    private static void unicodeLists() {
        check(Unicode.UNASSIGNED_6_0.wellFormed() && Unicode.GC.wellFormed() && Unicode.UPPER.wellFormed()
                && Unicode.LOWER.wellFormed() && Unicode.TITLE.wellFormed() && Unicode.BIDI.wellFormed()
                && Unicode.DIGIT.wellFormed() && Unicode.ALPHA.wellFormed() && Unicode.SPECIAL_UPPER.wellFormed()
                && Unicode.SPECIAL_LOWER.wellFormed(), "the Unicode lists are sorted and disjoint");
        check(Unicode.UNASSIGNED_6_0.count() > 800_000 && !Unicode.UNASSIGNED_6_0.contains('A')
                && Unicode.UNASSIGNED_6_0.contains(0x20ba), "U+20BA (Unicode 6.2) is unassigned in 6.0");
        check(listReason(() -> Unicode.checkCodePoint("isLetter", 'A')) == null, "the lists let isLetter('A') fold");
        check(String.valueOf(listReason(() -> Unicode.checkCodePoint("isLetter", 0x10d0))).contains("changed"),
                "the lists refuse isLetter of U+10D0");
        check(String.valueOf(listReason(() -> Unicode.checkCodePoint("toLowerCase", 0x13a0))).contains("changed"),
                "the lists refuse toLowerCase of U+13A0");
        check(String.valueOf(listReason(() -> Unicode.checkCodePoint("isWhitespace", 0x200b))).contains("libcore"),
                "the lists refuse isWhitespace of U+200B");
        check(String.valueOf(listReason(() -> Unicode.checkCodePoint("getType", 0x20ba))).contains("unassigned"),
                "the lists refuse getType of U+20BA");
        check(listReason(() -> Unicode.checkCase("strasse \u00e9", "", true)) == null, "the lists let an ASCII and Latin-1 string fold");
        check(String.valueOf(listReason(() -> Unicode.checkCase("\u03a3", "", false))).contains("case mapping"),
                "the lists refuse a capital sigma in lowercase");
        check(String.valueOf(listReason(() -> Unicode.checkCase("x", "tr", true))).contains("tailors"),
                "the lists refuse a Turkish locale");
    }

    /** The table methods through calls, as a JDK the lists know ({@code known}) or another answers them. */
    private static void unicode(boolean known) {
        String on = known ? "" : " (an unknown JDK)";
        String c = "Ljava/lang/Character;->";
        // Per method: a stable code point folds, a changed one is refused.
        check(answersOn(known, call(c + "isLetter(I)Z", null, i('A')), Wire.prim("Z", true)), "isLetter('A')" + on);
        check(answersOn(known, call(c + "digit(II)I", null, i(0x0663), i(10)), i(3)), "digit(U+0663) is 3" + on);
        check(refusedOn(known, call(c + "isLetter(I)Z", null, i(0x10d0)), "changed"),
                "isLetter of Georgian U+10D0 (Lo to Ll in 11.0)" + on);
        check(refusedOn(known, call(c + "toUpperCase(I)I", null, i(0x10d0)), "changed"), "toUpperCase of U+10D0 (11.0)" + on);
        check(refusedOn(known, call(c + "toLowerCase(I)I", null, i(0x13a0)), "changed"),
                "toLowerCase of Cherokee U+13A0 (8.0)" + on);
        check(refusedOn(known, call(c + "isWhitespace(I)Z", null, i(0x180e)), "changed"), "isWhitespace of U+180E (6.3)" + on);
        check(refusedOn(known, call(c + "isWhitespace(C)Z", null, Wire.prim("C", (char) 0x200b)), "libcore"),
                "isWhitespace of U+200B (libcore's list at API 14 to 18)" + on);
        check(refusedOn(known, call(c + "isSpaceChar(I)Z", null, i(0x205f)), "libcore"), "isSpaceChar of U+205F" + on);
        check(refusedOn(known, call(c + "getType(I)I", null, i(0x20ba)), "unassigned"),
                "getType of U+20BA (unassigned in 6.0)" + on);
        check(refusedOn(known, call(c + "isAlphabetic(I)Z", null, i(0x0345)), "changed")
                || known && !Unicode.ALPHA.contains(0x0345), "isAlphabetic reads its list" + on);
        // The floor and the refused members answer alike on every JDK.
        check(refused(call(13, c + "isLetter(I)Z", null, i('A')), "P8"), "table methods below API 14 are refused" + on);
        check(refused(call(c + "isUpperCase(I)Z", null, i('A')), "Other_Uppercase"), "isUpperCase is refused" + on);
        check(refused(call(c + "getNumericValue(I)I", null, i('5')), "Unihan"), "getNumericValue is refused" + on);
        String upper = "Ljava/lang/String;->toUpperCase(Ljava/util/Locale;)Ljava/lang/String;";
        String lower = "Ljava/lang/String;->toLowerCase(Ljava/util/Locale;)Ljava/lang/String;";
        Map<String, Object> root = obj("Ljava/util/Locale;", Wire.step("Ljava/util/Locale;", "ROOT", "Ljava/util/Locale;", List.of()));
        Map<String, Object> tr = obj("Ljava/util/Locale;", step("Ljava/util/Locale;-><init>(Ljava/lang/String;)V", str("tr")));
        check(answersOn(known, call(upper, str("straße é"), root), str("STRASSE É")), "toUpperCase(ROOT) expands ß" + on);
        check(refusedOn(known, call(upper, str("title"), tr), "tailors"), "a Turkish locale is refused" + on);
        check(refusedOn(known, call(lower, str("ΟΣ"), root), "case mapping"), "a capital sigma is refused in lowercase" + on);
        check(refusedOn(known, call(lower, str("İ"), root), "case mapping"), "U+0130 is refused in lowercase" + on);
        check(refusedOn(known, call(upper, str("😀"), root), "surrogates"), "a surrogate pair is refused" + on);
        check(refusedOn(known, call(33, "Ljava/lang/String;->isBlank()Z", str("᠎")), "changed"),
                "isBlank reads isWhitespace's list" + on);
    }

    private static void caps(boolean full) {
        check(refused(call("Ljava/math/BigInteger;->shiftLeft(I)Ljava/math/BigInteger;", big(1), i(1 << 20)), "bit index"),
                "a size-driving argument past the cap is refused");
        if (!full) {
            return;
        }
        String big = "a".repeat(Exec.MAX_SIZE + 1);
        check(refused(call(33, "Ljava/lang/String;->isBlank()Z", str(big)), "2^" + Integer.numberOfTrailingZeros(Exec.MAX_SIZE)), "a string argument past MAX_SIZE is refused");
        byte[] block = new byte[Exec.MAX_SIZE + 16];
        Object r = call("Ljavax/crypto/Cipher;->doFinal([B)[B",
                cipher("AES/ECB/NoPadding", 2, aesKey(KEY), null), Wire.primArray("[B", block)).get("reason");
        check(String.valueOf(r).contains("2^" + Integer.numberOfTrailingZeros(Exec.MAX_SIZE)) || String.valueOf(r).contains("JSON values"), "an array argument past MAX_SIZE is refused: " + r);
        // A frame with more values than the reader builds is refused while it is read, with its id.
        StringBuilder frame = new StringBuilder("{\"id\":9,\"op\":\"call\",\"args\":[{\"t\":\"[B\",\"v\":[0");
        for (long k = 0; k < Json.MAX_VALUES; k++) {
            frame.append(",0");
        }
        frame.append("]}]}");
        Map<String, Object> wide = Server.handle(ascii(frame.toString()));
        check(Long.valueOf(9).equals(wide.get("id")) && refused(wide, "JSON values"),
                "a frame past the reader's values is refused with its id: " + wide.get("reason"));
    }

    private static Map<String, Object> sessionOpen(SessionStore store) {
        Map<String, Object> f = new LinkedHashMap<>();
        f.put("id", 11L);
        f.put("op", "session_open");
        Map<String, Object> api = new LinkedHashMap<>();
        api.put("min", 21L);
        api.put("max", 37L);
        f.put("api", api);
        return Server.handle(Json.write(f).getBytes(StandardCharsets.US_ASCII), store);
    }

    private static Map<String, Object> sessionCall(
            SessionStore store, long session, String member, Object receiver, Object... args) {
        int arrow = member.indexOf("->");
        int paren = member.indexOf('(');
        Map<String, Object> f = new LinkedHashMap<>();
        f.put("id", 12L);
        f.put("op", "session_call");
        f.put("session", session);
        f.putAll(member(member.substring(0, arrow), member.substring(arrow + 2, paren), member.substring(paren)));
        f.put("receiver", receiver);
        List<Object> a = new ArrayList<>();
        for (Object x : args) {
            a.add(x);
        }
        f.put("args", a);
        return Server.handle(Json.write(f).getBytes(StandardCharsets.US_ASCII), store);
    }

    /**
     * Consume {@code SessionStore.MAX_SESSION_BYTES - leave} bytes of a session's byte budget via
     * StringWriter pre-allocations (each charged twice its size), so the remaining budget is
     * {@code leave} bytes plus at most one. The budget-filling cap checks below are relative to
     * the cap and stay honest when it changes.
     */
    private static void fillBudget(SessionStore store, long session, long leave) {
        long target = SessionStore.MAX_SESSION_BYTES - leave;
        long used = 0;
        while (target - used >= 4_190_000L) {
            sessionCall(store, session, "Ljava/io/StringWriter;-><init>(I)V", null, i(2_095_000));
            used += 4_190_000L;
        }
        long rem = target - used;
        if (rem >= 2L) {
            sessionCall(store, session, "Ljava/io/StringWriter;-><init>(I)V", null, i((int) (rem / 2L)));
        }
    }

    private static Map<String, Object> sessionClose(SessionStore store, long session) {
        Map<String, Object> f = new LinkedHashMap<>();
        f.put("id", 13L);
        f.put("op", "session_close");
        f.put("session", session);
        return Server.handle(Json.write(f).getBytes(StandardCharsets.US_ASCII), store);
    }

    private static void sessions(boolean full) {
        // Session-only rows remain refused in Protocol v1 calls.
        check(refused(call("Ljava/io/ByteArrayOutputStream;-><init>()V", null), "Protocol v2"),
                "session-only member is refused in Protocol v1 call");

        SessionStore store = new SessionStore();
        try {
            Map<String, Object> opened = sessionOpen(store);
            check(opened.get("session") instanceof Long, "session_open allocates a session id: " + opened);
            long sid = (Long) opened.get("session");

            // Stateful GZIPOutputStream -> ByteArrayOutputStream -> GZIPInputStream round-trip.
            byte[] payload = "dexrs Protocol v2 stateful GZIP round-trip!".getBytes(StandardCharsets.UTF_8);
            Map<String, Object> payloadWire = Wire.primArray("[B", payload);

            Object baos = valueOf(sessionCall(store, sid, "Ljava/io/ByteArrayOutputStream;-><init>()V", null));
            check(baos instanceof Map && "handle".equals(((Map<?, ?>) baos).get("t")),
                    "session ByteArrayOutputStream returns a handle: " + baos);
            Object gzos = valueOf(sessionCall(store, sid,
                    "Ljava/util/zip/GZIPOutputStream;-><init>(Ljava/io/OutputStream;)V", null, baos));
            check(gzos instanceof Map && "handle".equals(((Map<?, ?>) gzos).get("t")),
                    "session GZIPOutputStream returns a handle: " + gzos);
            Map<String, Object> wrote = sessionCall(store, sid,
                    "Ljava/util/zip/GZIPOutputStream;->write([B)V", gzos, payloadWire);
            check("void".equals(wrote.get("reply")), "session GZIPOutputStream.write returns void: " + wrote);
            Map<String, Object> closedGzos = sessionCall(store, sid,
                    "Ljava/util/zip/GZIPOutputStream;->close()V", gzos);
            check("void".equals(closedGzos.get("reply")), "session GZIPOutputStream.close returns void");
            Object compressed = valueOf(sessionCall(store, sid,
                    "Ljava/io/ByteArrayOutputStream;->toByteArray()[B", baos));
            check(compressed instanceof Map && "[B".equals(((Map<?, ?>) compressed).get("t")),
                    "session ByteArrayOutputStream.toByteArray returns byte[]: " + compressed);

            Object bais = valueOf(sessionCall(store, sid,
                    "Ljava/io/ByteArrayInputStream;-><init>([B)V", null, compressed));
            Object gzis = valueOf(sessionCall(store, sid,
                    "Ljava/util/zip/GZIPInputStream;-><init>(Ljava/io/InputStream;)V", null, bais));
            Object roundTrip = valueOf(sessionCall(store, sid,
                    "Ljava/util/zip/GZIPInputStream;->readAllBytes()[B", gzis));
            check(Json.write(payloadWire).equals(Json.write(roundTrip)),
                    "session GZIP round-trip recovers exact bytes: " + roundTrip);

            // Stateful HashMap + interface call round-trip.
            Object map = valueOf(sessionCall(store, sid, "Ljava/util/HashMap;-><init>()V", null));
            sessionCall(store, sid,
                    "Ljava/util/Map;->put(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
                    map, str("k"), str("v"));
            Object got = valueOf(sessionCall(store, sid,
                    "Ljava/util/Map;->get(Ljava/lang/Object;)Ljava/lang/Object;", map, str("k")));
            check(Json.write(str("v")).equals(Json.write(got)), "session Map.get returns stored value: " + got);

            // Stateful SecretKeyFactory (PBKDF2) + SecretKey interface call.
            Object pbeSpec = valueOf(sessionCall(store, sid,
                    "Ljavax/crypto/spec/PBEKeySpec;-><init>([C[BII)V", null,
                    Wire.primArray("[C", "pass".toCharArray()),
                    Wire.primArray("[B", new byte[] {1, 2, 3, 4}), i(10), i(128)));
            Object skf = valueOf(sessionCall(store, sid,
                    "Ljavax/crypto/SecretKeyFactory;->getInstance(Ljava/lang/String;)Ljavax/crypto/SecretKeyFactory;",
                    null, str("PBKDF2WithHmacSHA256")));
            Object sk = valueOf(sessionCall(store, sid,
                    "Ljavax/crypto/SecretKeyFactory;->generateSecret(Ljava/security/spec/KeySpec;)Ljavax/crypto/SecretKey;",
                    skf, pbeSpec));
            check(sk instanceof Map && "Ljavax/crypto/SecretKey;".equals(((Map<?, ?>) sk).get("class")),
                    "session SecretKeyFactory returns SecretKey handle: " + sk);
            Object skBytes = valueOf(sessionCall(store, sid, "Ljavax/crypto/SecretKey;->getEncoded()[B", sk));
            check(skBytes instanceof Map && "[B".equals(((Map<?, ?>) skBytes).get("t")),
                    "session SecretKey.getEncoded returns byte[]: " + skBytes);

            // Exception propagation with message.
            Map<String, Object> threw = sessionCall(store, sid,
                    "Ljava/io/ByteArrayOutputStream;-><init>(I)V", null, i(-1));
            check("threw".equals(threw.get("reply"))
                    && "Ljava/lang/IllegalArgumentException;".equals(threw.get("class"))
                    && threw.get("message") instanceof String,
                    "session threw reply includes class and message: " + threw);

            // Resource caps: oversized buffer and excessive PBE iterations refused cleanly.
            check(refused(sessionCall(store, sid,
                    "Ljava/io/ByteArrayOutputStream;-><init>(I)V", null, i(32 << 20)), "cap"),
                    "session refuses oversized ByteArrayOutputStream");
            check(refused(sessionCall(store, sid,
                    "Ljavax/crypto/spec/PBEKeySpec;-><init>([C[BII)V", null,
                    Wire.primArray("[C", "x".toCharArray()),
                    Wire.primArray("[B", new byte[] {1}), i(SessionStore.MAX_PBE_ITERATIONS + 1), i(128)),
                    "iteration"), "session refuses excessive PBE iterations");

            // C1: ByteArrayOutputStream.writeTo self-write and byte-cap refusal.
            check(refused(sessionCall(store, sid,
                    "Ljava/io/ByteArrayOutputStream;->writeTo(Ljava/io/OutputStream;)V", baos, baos),
                    "itself"), "session refuses ByteArrayOutputStream.writeTo self-write");
            {
                long wtSid = (Long) sessionOpen(store).get("session");
                Object src = valueOf(sessionCall(store, wtSid, "Ljava/io/ByteArrayOutputStream;-><init>()V", null));
                Object dst = valueOf(sessionCall(store, wtSid, "Ljava/io/ByteArrayOutputStream;-><init>()V", null));
                byte[] block = new byte[1 << 14]; // 16 KiB
                sessionCall(store, wtSid, "Ljava/io/ByteArrayOutputStream;->write([B)V", src,
                        Wire.primArray("[B", block));
                // Consume all but ~8 KiB of the session byte budget (StringWriter pre-allocation);
                // the 16 KiB written above is part of the budget, so leave 16 KiB + 8 KiB.
                fillBudget(store, wtSid, (1L << 14) + (1L << 13));
                check(refused(sessionCall(store, wtSid,
                        "Ljava/io/ByteArrayOutputStream;->writeTo(Ljava/io/OutputStream;)V", src, dst),
                        "session byte cap"), "session refuses ByteArrayOutputStream.writeTo past byte cap");
                // StringWriter / BufferedReader / BufferedReader.mark pre-allocation refusal.
                check(refused(sessionCall(store, wtSid,
                        "Ljava/io/StringWriter;-><init>(I)V", null, i(1 << 16)), "cap"),
                        "session refuses StringWriter(n) exceeding remaining byte cap");
                Object sr = valueOf(sessionCall(store, wtSid,
                        "Ljava/io/StringReader;-><init>(Ljava/lang/String;)V", null, str("abc")));
                check(refused(sessionCall(store, wtSid,
                        "Ljava/io/BufferedReader;-><init>(Ljava/io/Reader;I)V", null, sr, i(1 << 16)), "cap"),
                        "session refuses BufferedReader(r, n) exceeding remaining byte cap");
                Object br = valueOf(sessionCall(store, wtSid,
                        "Ljava/io/BufferedReader;-><init>(Ljava/io/Reader;)V", null, sr));
                check(refused(sessionCall(store, wtSid,
                        "Ljava/io/BufferedReader;->mark(I)V", br, i(1 << 16)), "cap"),
                        "session refuses BufferedReader.mark(limit) exceeding remaining byte cap");
                sessionClose(store, wtSid);
            }

            // C2: ZipInputStream.closeEntry() / getNextEntry() zip-bomb refusal (bounded even in quick mode).
            try {
                ByteArrayOutputStream zipBytes = new ByteArrayOutputStream();
                try (java.util.zip.ZipOutputStream zos = new java.util.zip.ZipOutputStream(zipBytes)) {
                    zos.putNextEntry(new java.util.zip.ZipEntry("bomb.bin"));
                    byte[] zeros = new byte[8192];
                    for (int k = 0; k < 32; k++) { // 256 KiB uncompressed, ~300 bytes compressed
                        zos.write(zeros);
                    }
                    zos.closeEntry();
                }
                long zSid = (Long) sessionOpen(store).get("session");
                // Leave ~64 KiB of session byte budget.
                fillBudget(store, zSid, 1L << 16);
                Object zBais = valueOf(sessionCall(store, zSid,
                        "Ljava/io/ByteArrayInputStream;-><init>([B)V", null,
                        Wire.primArray("[B", zipBytes.toByteArray())));
                Object zis = valueOf(sessionCall(store, zSid,
                        "Ljava/util/zip/ZipInputStream;-><init>(Ljava/io/InputStream;)V", null, zBais));
                Object entry = valueOf(sessionCall(store, zSid,
                        "Ljava/util/zip/ZipInputStream;->getNextEntry()Ljava/util/zip/ZipEntry;", zis));
                check(entry instanceof Map && "handle".equals(((Map<?, ?>) entry).get("t")),
                        "ZipInputStream.getNextEntry opens entry: " + entry);
                check(refused(sessionCall(store, zSid,
                        "Ljava/util/zip/ZipInputStream;->closeEntry()V", zis), "session byte cap"),
                        "session refuses ZipInputStream.closeEntry zip-bomb drain past byte cap");
                // Repeated skip() after cap is exhausted must also refuse immediately.
                check(refused(sessionCall(store, zSid,
                        "Ljava/util/zip/ZipInputStream;->skip(J)J", zis, Wire.prim("J", 4096L)),
                        "session byte cap"), "session refuses ZipInputStream.skip after byte cap hit");
                sessionClose(store, zSid);
            } catch (IOException e) {
                check(false, "ZipInputStream closeEntry test setup failed: " + e);
            }

            // C3/M1: BitSet.valueOf huge array refusal, collection weight & Cipher.updateAAD charging.
            check(refused(sessionCall(store, sid,
                    "Ljava/util/BitSet;->valueOf([J)Ljava/util/BitSet;", null,
                    Wire.primArray("[J", new long[(SessionStore.MAX_BITSET_BITS / 64) + 1])),
                    "BitSet"), "session refuses BitSet.valueOf(long[]) past MAX_BITSET_BITS");
            {
                long cSid = (Long) sessionOpen(store).get("session");
                fillBudget(store, cSid, 1L << 14);
                Object list = valueOf(sessionCall(store, cSid, "Ljava/util/ArrayList;-><init>()V", null));
                check(refused(sessionCall(store, cSid,
                        "Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z", list,
                        Wire.primArray("[B", new byte[32768])), "session byte cap"),
                        "session charges byte weight on collection add");
                Object gcm = valueOf(sessionCall(store, cSid,
                        "Ljavax/crypto/Cipher;->getInstance(Ljava/lang/String;)Ljavax/crypto/Cipher;",
                        null, str("AES/GCM/NoPadding")));
                Object key = valueOf(sessionCall(store, cSid,
                        "Ljavax/crypto/spec/SecretKeySpec;-><init>([BLjava/lang/String;)V", null,
                        Wire.primArray("[B", new byte[16]), str("AES")));
                Object gcmSpec = valueOf(sessionCall(store, cSid,
                        "Ljavax/crypto/spec/GCMParameterSpec;-><init>(I[B)V", null,
                        i(128), Wire.primArray("[B", new byte[12])));
                sessionCall(store, cSid,
                        "Ljavax/crypto/Cipher;->init(ILjava/security/Key;Ljava/security/spec/AlgorithmParameterSpec;)V",
                        gcm, i(2), key, gcmSpec);
                check(refused(sessionCall(store, cSid,
                        "Ljavax/crypto/Cipher;->updateAAD([B)V", gcm,
                        Wire.primArray("[B", new byte[32768])), "session byte cap"),
                        "session charges Cipher.updateAAD before invoking");
                sessionClose(store, cSid);
            }

            // M2: TreeMap.put(null, ...) returns Threw without crashing, and cyclic list StackOverflowError is Refused.
            {
                Object tm = valueOf(sessionCall(store, sid, "Ljava/util/TreeMap;-><init>()V", null));
                Map<String, Object> tmThrew = sessionCall(store, sid,
                        "Ljava/util/TreeMap;->put(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
                        tm, Wire.nullOf("Ljava/lang/Object;"), str("v"));
                check("threw".equals(tmThrew.get("reply"))
                        && "Ljava/lang/NullPointerException;".equals(tmThrew.get("class")),
                        "TreeMap.put(null, v) returns Threw(NPE) without crashing: " + tmThrew);
                Object cyc = valueOf(sessionCall(store, sid, "Ljava/util/ArrayList;-><init>()V", null));
                sessionCall(store, sid, "Ljava/util/ArrayList;->add(Ljava/lang/Object;)Z", cyc, cyc);
                Object hs = valueOf(sessionCall(store, sid, "Ljava/util/HashSet;-><init>()V", null));
                Map<String, Object> soe = sessionCall(store, sid,
                        "Ljava/util/HashSet;->add(Ljava/lang/Object;)Z", hs, cyc);
                check(refused(soe, "stack overflow"),
                        "cyclic collection StackOverflowError returns refused cleanly: " + soe);
            }

            // M3: Handle cap checked before constructing native zlib objects.
            {
                long hSid = (Long) sessionOpen(store).get("session");
                for (int k = 0; k < SessionStore.MAX_HANDLES_PER_SESSION; k++) {
                    Object o = valueOf(sessionCall(store, hSid, "Ljava/util/ArrayList;-><init>()V", null));
                    if (!(o instanceof Map)) {
                        check(false, "failed to allocate handle " + k);
                        break;
                    }
                }
                check(refused(sessionCall(store, hSid, "Ljava/util/zip/Inflater;-><init>()V", null),
                        "handle cap"), "session refuses Inflater construction at handle cap");
                sessionClose(store, hSid);
            }

            if (full) {
                // Zip-bomb cap: a tiny GZIP payload that expands past MAX_SESSION_BYTES is refused without OOM.
                try {
                    int bombChunks = (int) (SessionStore.MAX_SESSION_BYTES / 65536) + 8;
                    ByteArrayOutputStream bombOut = new ByteArrayOutputStream();
                    try (java.util.zip.GZIPOutputStream gz = new java.util.zip.GZIPOutputStream(bombOut)) {
                        byte[] zeros = new byte[65536];
                        for (int k = 0; k < bombChunks; k++) { // just past MAX_SESSION_BYTES uncompressed
                            gz.write(zeros);
                        }
                    }
                    Map<String, Object> bombOpen = sessionOpen(store);
                    long bombSid = (Long) bombOpen.get("session");
                    Object bombIn = valueOf(sessionCall(store, bombSid,
                            "Ljava/io/ByteArrayInputStream;-><init>([B)V", null,
                            Wire.primArray("[B", bombOut.toByteArray())));
                    Object bombGz = valueOf(sessionCall(store, bombSid,
                            "Ljava/util/zip/GZIPInputStream;-><init>(Ljava/io/InputStream;)V", null, bombIn));
                    check(refused(sessionCall(store, bombSid,
                            "Ljava/util/zip/GZIPInputStream;->readAllBytes()[B", bombGz), "2^" + Integer.numberOfTrailingZeros(Exec.MAX_SIZE)),
                            "session refuses GZIP bomb readAllBytes past MAX_SIZE");
                    Object bombIn2 = valueOf(sessionCall(store, bombSid,
                            "Ljava/io/ByteArrayInputStream;-><init>([B)V", null,
                            Wire.primArray("[B", bombOut.toByteArray())));
                    Object bombGz2 = valueOf(sessionCall(store, bombSid,
                            "Ljava/util/zip/GZIPInputStream;-><init>(Ljava/io/InputStream;)V", null, bombIn2));
                    Object bombSink = valueOf(sessionCall(store, bombSid,
                            "Ljava/io/ByteArrayOutputStream;-><init>()V", null));
                    check(refused(sessionCall(store, bombSid,
                            "Ljava/util/zip/GZIPInputStream;->transferTo(Ljava/io/OutputStream;)J",
                            bombGz2, bombSink), "session byte cap"),
                            "session refuses GZIP bomb transferTo past MAX_SESSION_BYTES");
                    sessionClose(store, bombSid);

                    // Full ZipInputStream zip-bomb on closeEntry and getNextEntry.
                    ByteArrayOutputStream fullZip = new ByteArrayOutputStream();
                    try (java.util.zip.ZipOutputStream zos = new java.util.zip.ZipOutputStream(fullZip)) {
                        zos.putNextEntry(new java.util.zip.ZipEntry("bomb1.bin"));
                        byte[] zeros = new byte[65536];
                        for (int k = 0; k < bombChunks; k++) {
                            zos.write(zeros);
                        }
                        zos.closeEntry();
                        zos.putNextEntry(new java.util.zip.ZipEntry("second.bin"));
                        zos.write(new byte[] {1, 2, 3});
                        zos.closeEntry();
                    }
                    long zbSid = (Long) sessionOpen(store).get("session");
                    Object zbIn = valueOf(sessionCall(store, zbSid,
                            "Ljava/io/ByteArrayInputStream;-><init>([B)V", null,
                            Wire.primArray("[B", fullZip.toByteArray())));
                    Object zbZis = valueOf(sessionCall(store, zbSid,
                            "Ljava/util/zip/ZipInputStream;-><init>(Ljava/io/InputStream;)V", null, zbIn));
                    sessionCall(store, zbSid,
                            "Ljava/util/zip/ZipInputStream;->getNextEntry()Ljava/util/zip/ZipEntry;", zbZis);
                    check(refused(sessionCall(store, zbSid,
                            "Ljava/util/zip/ZipInputStream;->getNextEntry()Ljava/util/zip/ZipEntry;", zbZis),
                            "session byte cap"), "session refuses full ZipInputStream bomb on getNextEntry");
                    sessionClose(store, zbSid);
                    check(refused(sessionCall(store, sid,
                            "Ljava/util/BitSet;->valueOf([B)Ljava/util/BitSet;", null,
                            Wire.primArray("[B", new byte[(SessionStore.MAX_BITSET_BITS / 8) + 1])),
                            "BitSet"), "session refuses BitSet.valueOf(byte[]) past MAX_BITSET_BITS");
                } catch (IOException e) {
                    check(false, "zip bomb test setup failed: " + e);
                }
            }

            // Security boundary: forbidden classes are always refused.
            check(refused(sessionCall(store, sid, "Ljava/io/File;-><init>(Ljava/lang/String;)V", null, str("/etc/passwd")),
                    "whitelist"), "session refuses java.io.File");
            check(refused(sessionCall(store, sid, "Ljava/lang/Runtime;->getRuntime()Ljava/lang/Runtime;", null),
                    "whitelist"), "session refuses java.lang.Runtime");
            check(refused(sessionCall(store, sid, "Ljava/lang/ProcessBuilder;-><init>([Ljava/lang/String;)V", null,
                    Wire.kind("[Ljava/lang/String;", "v", List.of(str("id")))), "whitelist"),
                    "session refuses ProcessBuilder");
            check(refused(sessionCall(store, sid, "Ljava/net/URL;-><init>(Ljava/lang/String;)V", null, str("http://localhost")),
                    "whitelist"), "session refuses java.net.URL");

            // Inherited InputStream methods on DataInputStream & BufferedInputStream (superclass lookup).
            Object baisIn = valueOf(sessionCall(store, sid,
                    "Ljava/io/ByteArrayInputStream;-><init>([B)V", null, bytes("deadbeefcafebabe")));
            Object bisIn = valueOf(sessionCall(store, sid,
                    "Ljava/io/BufferedInputStream;-><init>(Ljava/io/InputStream;)V", null, baisIn));
            Object disIn = valueOf(sessionCall(store, sid,
                    "Ljava/io/DataInputStream;-><init>(Ljava/io/InputStream;)V", null, bisIn));
            Object first4 = valueOf(sessionCall(store, sid,
                    "Ljava/io/DataInputStream;->readNBytes(I)[B", disIn, i(4)));
            check(Json.write(first4).equals(Json.write(bytes("deadbeef"))),
                    "DataInputStream inherits InputStream.readNBytes(I)[B: " + first4);
            Object skipped = valueOf(sessionCall(store, sid,
                    "Ljava/io/DataInputStream;->skip(J)J", disIn, Wire.prim("J", 2L)));
            check(Json.write(skipped).equals(Json.write(Wire.prim("J", 2L))),
                    "DataInputStream inherits InputStream.skip(J)J: " + skipped);
            Object rest = valueOf(sessionCall(store, sid,
                    "Ljava/io/DataInputStream;->readAllBytes()[B", disIn));
            check(Json.write(rest).equals(Json.write(bytes("babe"))),
                    "DataInputStream inherits InputStream.readAllBytes()[B: " + rest);
            check(refused(sessionCall(store, sid,
                            "Ljava/security/SecureRandom;-><init>()V", null), "not deterministic"),
                    "REFUSED subclass constructors still refused after superclass lookup");

            // MAX_SESSIONS enforcement.
            List<Long> extra = new ArrayList<>();
            for (int k = 1; k < SessionStore.MAX_SESSIONS; k++) {
                Map<String, Object> o = sessionOpen(store);
                check(o.get("session") instanceof Long, "session_open up to MAX_SESSIONS succeeds");
                if (o.get("session") instanceof Long) {
                    extra.add((Long) o.get("session"));
                }
            }
            check(refused(sessionOpen(store), "too many open sessions"),
                    "session_open past MAX_SESSIONS is refused");
            for (long es : extra) {
                sessionClose(store, es);
            }

            // session_close cleans up handles and rejects subsequent calls on the closed session.
            Map<String, Object> closed = sessionClose(store, sid);
            check(Boolean.TRUE.equals(closed.get("closed")), "session_close returns closed=true: " + closed);
            check(refused(sessionCall(store, sid, "Ljava/io/ByteArrayOutputStream;->size()I", baos), "closed session"),
                    "session_call on closed session is refused");
        } finally {
            store.closeAll();
        }
    }
}
