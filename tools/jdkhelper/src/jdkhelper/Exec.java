package jdkhelper;

import java.lang.reflect.Constructor;
import java.lang.reflect.Field;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Member;
import java.lang.reflect.Method;
import java.math.BigDecimal;
import java.math.BigInteger;
import java.security.GeneralSecurityException;
import java.security.MessageDigest;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;

import javax.crypto.Cipher;
import javax.crypto.Mac;
import javax.crypto.spec.GCMParameterSpec;
import javax.crypto.spec.IvParameterSpec;
import javax.crypto.spec.SecretKeySpec;

/**
 * Answers a call frame ({@code docs/DEOBF.md} §3.4): looks the member up in the
 * {@link Whitelist}, builds the receiver and the arguments from their values (an object from
 * its recipe, every step a whitelisted build step under the same guards), applies the family's
 * guards and size caps, calls the member, and writes the result as a value. A refusal and an
 * exception thrown by the member are replies; a {@link VirtualMachineError} is not (it ends
 * the process, an infrastructure failure for the client).
 *
 * <p><b>Caps</b> ({@code docs/DEOBF.md} §3.3): a string or array argument or result longer than
 * {@link #MAX_SIZE} elements is refused, and so is a size-driving argument beyond it. The
 * helper bounds its own work further: {@code BigInteger} operands and results of at most
 * {@link #MAX_BITS} bits (the estimated result of {@code pow} and {@code shiftLeft} checked
 * before the call), {@code modPow} over at most {@link #MAX_MOD_BITS} bits, {@code BigDecimal}
 * scales and scale changes of at most {@link #MAX_SCALE}, at most {@link #MAX_STEPS} recipe
 * steps per request, and the regex limits of {@link Regex}.
 */
final class Exec {
    private Exec() {}

    /** {@code MAX_SIZE_ARG} and {@code MAX_RESULT_LEN} of the plugin: 2^22. */
    static final int MAX_SIZE = 1 << 24;
    /** The largest {@code BigInteger} operand or result, in bits. */
    static final int MAX_BITS = 1 << 16;
    /** The largest modulus and exponent of {@code modPow}, in bits. */
    static final int MAX_MOD_BITS = 8192;
    /** The largest {@code BigDecimal} scale, and scale change, in decimal digits. */
    static final int MAX_SCALE = 20000;
    /** The most recipe steps one request may take. */
    static final int MAX_STEPS = 4096;
    /** The first API level whose StrictMath was compared with the helper's (P2). */
    static final int STRICT_FLOOR_API = 14;

    /** The API range of a call. */
    static final class Api {
        final int min;
        final int max;

        Api(int min, int max) {
            this.min = min;
            this.max = max;
        }
    }

    /** The member threw: the exception's class (a descriptor) and optional message. */
    static final class Threw extends Exception {
        private static final long serialVersionUID = 1L;
        final String cls;
        final String message;

        Threw(Throwable t) {
            super(null, null, false, false);
            this.cls = "L" + t.getClass().getName().replace('.', '/') + ";";
            this.message = t.getMessage();
        }
    }

    /** The result of a {@code void} member. */
    static final Object VOID = new Object();

    /** What one request has used so far. */
    static final class Budget {
        int steps;
    }

    // -----------------------------------------------------------------------------------
    // Replies

    static Map<String, Object> refused(String reason) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("reply", "refused");
        m.put("reason", reason);
        return m;
    }

    private static Map<String, Object> threw(String cls) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("reply", "threw");
        m.put("class", cls);
        return m;
    }

    private static Map<String, Object> value(Object v) {
        Map<String, Object> m = new LinkedHashMap<>();
        if (v == VOID) {
            m.put("reply", "void");
        } else {
            m.put("reply", "value");
            m.put("value", v);
        }
        return m;
    }

    /** Answers call frame {@code frame}: the members of the reply, without the id. */
    static Map<String, Object> call(Map<String, Object> frame) {
        try {
            Api api = api(frame.get("api"));
            String[] m = Wire.member(frame);
            if (!m[2].startsWith("(")) {
                throw new Wire.Refusal("malformed request: the member is not a method");
            }
            Whitelist.Row row = Whitelist.find(m[0], m[1], m[2], Whitelist.CALL);
            if (!frame.containsKey("receiver") || !frame.containsKey("args")) {
                throw new Wire.Refusal("malformed request: no receiver or args");
            }
            Object rj = frame.get("receiver");
            Wire.Val receiver = rj == null ? null : Wire.decode(rj, 0);
            List<Wire.Val> args = Wire.values(frame.get("args"), 0);
            Object result = invoke(row, receiver, args, api, new Budget());
            return value(encode(row, args, result));
        } catch (Wire.Refusal r) {
            return refused(r.getMessage());
        } catch (Threw t) {
            return threw(t.cls);
        }
    }

    static Api api(Object v) throws Wire.Refusal {
        if (!(v instanceof Map)) {
            throw new Wire.Refusal("malformed request: no API range");
        }
        Object min = ((Map<?, ?>) v).get("min");
        Object max = ((Map<?, ?>) v).get("max");
        if (!(min instanceof Long) || !(max instanceof Long) || (Long) min < 1 || (Long) max < (Long) min
                || (Long) max > 10000) {
            throw new Wire.Refusal("malformed request: a bad API range");
        }
        return new Api((int) (long) (Long) min, (int) (long) (Long) max);
    }

    // -----------------------------------------------------------------------------------
    // Values to Java objects

    /** Calls {@code row} with the given receiver and arguments, all still values. */
    private static Object invoke(Whitelist.Row row, Wire.Val receiver, List<Wire.Val> args, Api api, Budget b)
            throws Wire.Refusal, Threw {
        Object target = null;
        if (row.isConstructor() || row.isStatic()) {
            if (receiver != null) {
                throw new Wire.Refusal(row.key() + " takes no receiver");
            }
        } else {
            if (receiver == null || receiver.kind == Wire.Kind.NULL) {
                throw new Wire.Refusal(row.key() + " needs a receiver that is not null");
            }
            target = java(receiver, row.cls, api, b);
        }
        return apply(row, target, convert(row, args, api, b), api);
    }

    private static Object[] convert(Whitelist.Row row, List<Wire.Val> args, Api api, Budget b)
            throws Wire.Refusal, Threw {
        List<String> ps = Wire.params(row.desc);
        if (ps == null || ps.size() != args.size()) {
            throw new Wire.Refusal(row.key() + " takes " + (ps == null ? 0 : ps.size()) + " arguments");
        }
        Object[] out = new Object[ps.size()];
        for (int i = 0; i < out.length; i++) {
            out[i] = java(args.get(i), ps.get(i), api, b);
        }
        return out;
    }

    /** Value {@code v} as a Java object where type {@code p} is declared. */
    private static Object java(Wire.Val v, String p, Api api, Budget b) throws Wire.Refusal, Threw {
        if (v.size() > MAX_SIZE) {
            throw new Wire.Refusal("an argument longer than 2^" + Integer.numberOfTrailingZeros(MAX_SIZE) + " elements");
        }
        switch (v.kind) {
            case PRIM:
                if (!v.desc.equals(p)) {
                    throw new Wire.Refusal("a " + v.desc + " value where " + p + " is declared");
                }
                return v.v;
            case STRING:
                if (!p.equals("Ljava/lang/String;") && !p.equals("Ljava/lang/Object;")) {
                    throw new Wire.Refusal("a string where " + p + " is declared");
                }
                return v.v;
            case NULL:
                if (p.length() == 1) {
                    throw new Wire.Refusal("null where " + p + " is declared");
                }
                return null;
            case PRIM_ARRAY:
                if (!v.desc.equals(p)) {
                    throw new Wire.Refusal("a " + v.desc + " where " + p + " is declared");
                }
                return v.v;
            case OBJECT: {
                if (!p.startsWith("L")) {
                    throw new Wire.Refusal("an object where " + p + " is declared");
                }
                Object o = build((Wire.Recipe) v.v, api, b);
                if (!Whitelist.classOf(p).isInstance(o)) {
                    throw new Wire.Refusal("a " + v.desc + " where " + p + " is declared");
                }
                return o;
            }
            default:
                throw new Wire.Refusal("a " + v.kind.name().toLowerCase(Locale.ROOT).replace('_', ' ')
                        + " value cannot cross to the helper");
        }
    }

    /** The object recipe {@code r} builds, every step a whitelisted build step. */
    static Object build(Wire.Recipe r, Api api, Budget b) throws Wire.Refusal, Threw {
        if (r.steps.isEmpty()) {
            throw new Wire.Refusal("an object recipe without steps");
        }
        b.steps += r.steps.size();
        if (b.steps > MAX_STEPS) {
            throw new Wire.Refusal("more than " + MAX_STEPS + " recipe steps");
        }
        Wire.Step first = r.steps.get(0);
        Whitelist.Row row = Whitelist.find(first.cls, first.name, first.desc, Whitelist.BUILD);
        Object obj;
        if (row.isField()) {
            if (!first.args.isEmpty()) {
                throw new Wire.Refusal("a field read with arguments");
            }
            obj = apply(row, null, new Object[0], api);
        } else if (row.isConstructor() || row.isStatic()) {
            obj = apply(row, null, convert(row, first.args, api, b), api);
        } else {
            throw new Wire.Refusal("a recipe starts with a constructor, a static method or a static field");
        }
        if (obj == null || obj == VOID) {
            throw new Wire.Refusal("the first step of a recipe builds nothing");
        }
        for (Wire.Step s : r.steps.subList(1, r.steps.size())) {
            Whitelist.Row sr = Whitelist.find(s.cls, s.name, s.desc, Whitelist.BUILD);
            if (sr.isField() || sr.isConstructor() || sr.isStatic()) {
                throw new Wire.Refusal("a later recipe step is a call on the object");
            }
            if (!Whitelist.classOf(sr.cls).isInstance(obj)) {
                throw new Wire.Refusal("a recipe step of " + sr.cls + " on another object");
            }
            apply(sr, obj, convert(sr, s.args, api, b), api);
        }
        if (!Whitelist.classOf(r.type).isInstance(obj)) {
            throw new Wire.Refusal("the recipe does not build a " + r.type);
        }
        return obj;
    }

    // -----------------------------------------------------------------------------------
    // The families

    /** Applies {@code row} to {@code target} and {@code args} under its family's guards. */
    static Object apply(Whitelist.Row row, Object target, Object[] args, Api api)
            throws Wire.Refusal, Threw {
        switch (row.family) {
            case CIPHER:
                return cipher(row, (Cipher) target, args, api);
            case MAC:
                return mac(row, (Mac) target, args, api);
            case DIGEST:
                return digest(row, (MessageDigest) target, args, api);
            case KEYSPEC:
                keySpec(args);
                return reflect(row, target, args);
            case BIGINT:
                bigInteger(row, target, args);
                return checkBig(reflect(row, target, args));
            case BIGDEC:
                bigDecimal(row, (BigDecimal) target, args);
                return checkBig(reflect(row, target, args));
            case ROUNDING:
                return reflect(row, target, args);
            case STRICTMATH:
                if (api.min < STRICT_FLOOR_API) {
                    throw new Wire.Refusal("StrictMath is confirmed from API " + STRICT_FLOOR_API);
                }
                if (row.name.equals("atan2") && api.min <= 23 && api.max >= 23
                        && (Double.isNaN((Double) args[0]) || Double.isNaN((Double) args[1]))) {
                    throw new Wire.Refusal("libcore's Java StrictMath.atan2 of API 23 does not return NaN "
                            + "for a NaN argument");
                }
                return reflect(row, target, args);
            case LOCALE:
                for (Object a : args) {
                    if (!(a instanceof String) || !((String) a).matches("[A-Za-z]{0,8}")) {
                        throw new Wire.Refusal("a locale is built from ASCII letters only");
                    }
                }
                return reflect(row, target, args);
            case CHAR: {
                Unicode.checkRelease(api);
                int cp = args[0] instanceof Character ? (Character) args[0] : (Integer) args[0];
                Unicode.checkCodePoint(row.name, cp);
                return reflect(row, target, args);
            }
            case STRING_CASE: {
                Unicode.checkRelease(api);
                if (!(args[0] instanceof Locale)) {
                    throw new Wire.Refusal("a case conversion folds with a constant locale only");
                }
                Unicode.checkCase((String) target, ((Locale) args[0]).getLanguage(), row.name.equals("toUpperCase"));
                return checkSize(reflect(row, target, args));
            }
            case STRING_STRIP:
                Unicode.checkRelease(api);
                Unicode.checkWhitespace((String) target);
                return reflect(row, target, args);
            case REGEX:
                return regex(row, (String) target, args, api);
            default:
                throw new Wire.Refusal(row.key() + ": no handler");
        }
    }

    /** Calls a whitelisted member through reflection; never {@code setAccessible}. */
    static Object reflect(Whitelist.Row row, Object target, Object[] args) throws Wire.Refusal, Threw {
        Member m = row.member();
        Object r;
        try {
            if (m instanceof Constructor) {
                r = ((Constructor<?>) m).newInstance(args);
            } else if (m instanceof Method) {
                r = ((Method) m).invoke(target, args);
            } else {
                r = ((Field) m).get(null);
            }
        } catch (InvocationTargetException e) {
            Throwable c = e.getCause();
            if (c instanceof VirtualMachineError) {
                throw (VirtualMachineError) c;
            }
            throw new Threw(c);
        } catch (IllegalAccessException | IllegalArgumentException | InstantiationException e) {
            throw new Wire.Refusal(row.key() + " cannot be called: " + e);
        }
        return m instanceof Method && ((Method) m).getReturnType() == void.class ? VOID : r;
    }

    private static Object cipher(Whitelist.Row row, Cipher c, Object[] args, Api api) throws Wire.Refusal, Threw {
        switch (row.name) {
            case "getInstance": {
                if (args[0] == null) {
                    throw new Wire.Refusal("a null transformation");
                }
                Crypto.Transformation x = Crypto.cipher((String) args[0], api);
                try {
                    return Cipher.getInstance(x.sunName(), "SunJCE");
                } catch (GeneralSecurityException | RuntimeException e) {
                    throw new Threw(e);
                }
            }
            case "init": {
                int mode = (Integer) args[0];
                if (mode != Cipher.DECRYPT_MODE && mode != Cipher.UNWRAP_MODE) {
                    throw new Wire.Refusal("Cipher.init folds in DECRYPT_MODE and UNWRAP_MODE only (an "
                            + "encryption may draw a random IV)");
                }
                if (!(args[1] instanceof SecretKeySpec)) {
                    throw new Wire.Refusal("Cipher.init folds with a SecretKeySpec only");
                }
                Crypto.Transformation x = Crypto.of(c);
                Crypto.cipherKey(x, (SecretKeySpec) args[1]);
                Object spec = args.length > 2 ? args[2] : null;
                Crypto.cipherParams(x, spec);
                try {
                    if (spec == null) {
                        c.init(mode, (SecretKeySpec) args[1]);
                    } else {
                        c.init(mode, (SecretKeySpec) args[1], (java.security.spec.AlgorithmParameterSpec) spec);
                    }
                } catch (GeneralSecurityException | RuntimeException e) {
                    throw new Threw(e);
                }
                return VOID;
            }
            case "doFinal": {
                byte[] in = (byte[]) args[0];
                if (in == null) {
                    throw new Wire.Refusal("a null input");
                }
                try {
                    return checkSize(args.length == 1 ? c.doFinal(in) : c.doFinal(in, (Integer) args[1], (Integer) args[2]));
                } catch (GeneralSecurityException | RuntimeException e) {
                    throw new Threw(e);
                }
            }
            default:
                throw new Wire.Refusal(row.key() + ": no handler");
        }
    }

    private static Object mac(Whitelist.Row row, Mac mac, Object[] args, Api api) throws Wire.Refusal, Threw {
        try {
            switch (row.name + row.desc) {
                case "getInstance(Ljava/lang/String;)Ljavax/crypto/Mac;":
                    if (args[0] == null) {
                        throw new Wire.Refusal("a null algorithm");
                    }
                    Crypto.mac((String) args[0], api);
                    return Mac.getInstance((String) args[0], "SunJCE");
                case "init(Ljava/security/Key;)V":
                    if (!(args[0] instanceof SecretKeySpec)) {
                        throw new Wire.Refusal("Mac.init folds with a SecretKeySpec only");
                    }
                    mac.init((SecretKeySpec) args[0]);
                    return VOID;
                case "update([B)V":
                    mac.update(nonNull((byte[]) args[0]));
                    return VOID;
                case "update(B)V":
                    mac.update((Byte) args[0]);
                    return VOID;
                case "update([BII)V":
                    mac.update(nonNull((byte[]) args[0]), (Integer) args[1], (Integer) args[2]);
                    return VOID;
                case "reset()V":
                    mac.reset();
                    return VOID;
                case "doFinal()[B":
                    return mac.doFinal();
                case "doFinal([B)[B":
                    return mac.doFinal(nonNull((byte[]) args[0]));
                case "getMacLength()I":
                    return mac.getMacLength();
                default:
                    throw new Wire.Refusal(row.key() + ": no handler");
            }
        } catch (GeneralSecurityException | RuntimeException e) {
            throw new Threw(e);
        }
    }

    private static Object digest(Whitelist.Row row, MessageDigest md, Object[] args, Api api)
            throws Wire.Refusal, Threw {
        try {
            switch (row.name + row.desc) {
                case "getInstance(Ljava/lang/String;)Ljava/security/MessageDigest;":
                    if (args[0] == null) {
                        throw new Wire.Refusal("a null algorithm");
                    }
                    Crypto.digest((String) args[0], api);
                    return MessageDigest.getInstance((String) args[0], "SUN");
                case "update([B)V":
                    md.update(nonNull((byte[]) args[0]));
                    return VOID;
                case "update(B)V":
                    md.update((Byte) args[0]);
                    return VOID;
                case "update([BII)V":
                    md.update(nonNull((byte[]) args[0]), (Integer) args[1], (Integer) args[2]);
                    return VOID;
                case "reset()V":
                    md.reset();
                    return VOID;
                case "digest()[B":
                    return md.digest();
                case "digest([B)[B":
                    return md.digest(nonNull((byte[]) args[0]));
                case "getDigestLength()I":
                    return md.getDigestLength();
                case "isEqual([B[B)Z":
                    return MessageDigest.isEqual(nonNull((byte[]) args[0]), nonNull((byte[]) args[1]));
                default:
                    throw new Wire.Refusal(row.key() + ": no handler");
            }
        } catch (GeneralSecurityException | RuntimeException e) {
            throw new Threw(e);
        }
    }

    private static byte[] nonNull(byte[] a) throws Wire.Refusal {
        if (a == null) {
            throw new Wire.Refusal("a null array");
        }
        return a;
    }

    private static void keySpec(Object[] args) throws Wire.Refusal {
        for (Object a : args) {
            if (a instanceof byte[] && ((byte[]) a).length > 4096) {
                throw new Wire.Refusal("key material longer than 4096 bytes");
            }
            if (a instanceof String && !((String) a).matches("[A-Za-z0-9_/-]{1,64}")) {
                throw new Wire.Refusal("a key algorithm that is not a plain name");
            }
        }
    }

    private static void bigInteger(Whitelist.Row row, Object target, Object[] args) throws Wire.Refusal {
        checkOperands(target, args);
        switch (row.name + row.desc) {
            case "<init>([B)V":
            case "<init>(I[B)V":
                for (Object a : args) {
                    if (a instanceof byte[] && ((byte[]) a).length > MAX_BITS / 8) {
                        throw new Wire.Refusal("a magnitude longer than " + MAX_BITS + " bits");
                    }
                }
                return;
            case "<init>(Ljava/lang/String;)V":
                digits((String) args[0], 10);
                return;
            case "<init>(Ljava/lang/String;I)V": {
                int radix = (Integer) args[1];
                if (radix < Character.MIN_RADIX || radix > Character.MAX_RADIX) {
                    throw new Wire.Refusal("a radix outside 2 to 36");
                }
                digits((String) args[0], radix);
                return;
            }
            case "toString(I)Ljava/lang/String;": {
                int radix = (Integer) args[0];
                if (radix < Character.MIN_RADIX || radix > Character.MAX_RADIX) {
                    throw new Wire.Refusal("a radix outside 2 to 36");
                }
                return;
            }
            case "pow(I)Ljava/math/BigInteger;": {
                long bits = (long) ((BigInteger) target).abs().bitLength() * (Integer) args[0];
                if (((BigInteger) target).abs().compareTo(BigInteger.ONE) > 0 && bits > MAX_BITS) {
                    throw new Wire.Refusal("a power longer than " + MAX_BITS + " bits");
                }
                return;
            }
            case "shiftLeft(I)Ljava/math/BigInteger;":
            case "shiftRight(I)Ljava/math/BigInteger;":
            case "setBit(I)Ljava/math/BigInteger;":
            case "clearBit(I)Ljava/math/BigInteger;":
            case "flipBit(I)Ljava/math/BigInteger;":
                if (Math.abs((long) (Integer) args[0]) > MAX_BITS) {
                    throw new Wire.Refusal("a bit index beyond " + MAX_BITS);
                }
                return;
            case "modPow(Ljava/math/BigInteger;Ljava/math/BigInteger;)Ljava/math/BigInteger;":
                for (Object a : args) {
                    if (a instanceof BigInteger && ((BigInteger) a).bitLength() > MAX_MOD_BITS) {
                        throw new Wire.Refusal("modPow over more than " + MAX_MOD_BITS + " bits");
                    }
                }
                return;
            default:
                return;
        }
    }

    /** Refuses digits outside {@code -?[0-9a-z]+} of radix {@code radix}, or too many. */
    private static void digits(String s, int radix) throws Wire.Refusal {
        if (s == null) {
            throw new Wire.Refusal("a null number");
        }
        int i = s.startsWith("-") ? 1 : 0;
        if (s.length() == i || s.length() > 20000) {
            throw new Wire.Refusal("a number of no digits or too many");
        }
        for (; i < s.length(); i++) {
            char c = s.charAt(i);
            if (c > 0x7f || Character.digit(c, radix) < 0) {
                throw new Wire.Refusal("a number with other characters than ASCII digits of its radix");
            }
        }
    }

    private static void checkOperands(Object target, Object[] args) throws Wire.Refusal {
        List<Object> all = new ArrayList<>(java.util.Arrays.asList(args));
        all.add(target);
        for (Object o : all) {
            if (o instanceof BigInteger && ((BigInteger) o).bitLength() > MAX_BITS) {
                throw new Wire.Refusal("an operand longer than " + MAX_BITS + " bits");
            }
            if (o instanceof BigDecimal) {
                BigDecimal d = (BigDecimal) o;
                if (d.unscaledValue().bitLength() > MAX_BITS || Math.abs((long) d.scale()) > MAX_SCALE) {
                    throw new Wire.Refusal("an operand longer than " + MAX_BITS + " bits or of a scale beyond "
                            + MAX_SCALE);
                }
            }
        }
    }

    private static void bigDecimal(Whitelist.Row row, BigDecimal target, Object[] args) throws Wire.Refusal {
        checkOperands(target, args);
        switch (row.name + row.desc) {
            case "<init>(Ljava/lang/String;)V": {
                String s = (String) args[0];
                if (s == null || s.length() > 20000
                        || !s.matches("-?[0-9]+(\\.[0-9]+)?([eE]-?[0-9]{1,5})?")) {
                    throw new Wire.Refusal("a decimal outside -digits[.digits][E[-]digits]");
                }
                return;
            }
            case "<init>(Ljava/math/BigInteger;I)V":
            case "valueOf(JI)Ljava/math/BigDecimal;":
            case "setScale(ILjava/math/RoundingMode;)Ljava/math/BigDecimal;":
            case "setScale(I)Ljava/math/BigDecimal;":
            case "movePointLeft(I)Ljava/math/BigDecimal;":
            case "movePointRight(I)Ljava/math/BigDecimal;":
            case "scaleByPowerOfTen(I)Ljava/math/BigDecimal;": {
                int n = (Integer) args[args.length > 1 && args[1] instanceof Integer ? 1 : 0];
                if (Math.abs((long) n) > MAX_SCALE) {
                    throw new Wire.Refusal("a scale beyond " + MAX_SCALE);
                }
                return;
            }
            case "divide(Ljava/math/BigDecimal;ILjava/math/RoundingMode;)Ljava/math/BigDecimal;":
                if (Math.abs((long) (Integer) args[1]) > MAX_SCALE) {
                    throw new Wire.Refusal("a scale beyond " + MAX_SCALE);
                }
                return;
            case "pow(I)Ljava/math/BigDecimal;": {
                long n = (Integer) args[0];
                long bits = target.unscaledValue().abs().bitLength() * n;
                if (n > 0 && (bits > MAX_BITS || Math.abs(target.scale() * n) > MAX_SCALE)) {
                    throw new Wire.Refusal("a power beyond " + MAX_BITS + " bits or of a scale beyond " + MAX_SCALE);
                }
                return;
            }
            case "stripTrailingZeros()Ljava/math/BigDecimal;":
                if (target.signum() == 0) {
                    throw new Wire.Refusal("stripTrailingZeros of zero keeps its scale up to API 28, not from API 29");
                }
                return;
            default:
                return;
        }
    }

    private static Object checkBig(Object r) throws Wire.Refusal {
        if (r instanceof BigInteger && ((BigInteger) r).bitLength() > 2 * MAX_BITS
                || r instanceof BigDecimal && ((BigDecimal) r).unscaledValue().bitLength() > 2 * MAX_BITS) {
            throw new Wire.Refusal("a result longer than " + 2 * MAX_BITS + " bits");
        }
        if (r instanceof BigInteger[]) {
            for (BigInteger x : (BigInteger[]) r) {
                checkBig(x);
            }
        }
        return r;
    }

    private static Object checkSize(Object r) throws Wire.Refusal {
        if (r instanceof String && ((String) r).length() > MAX_SIZE
                || r instanceof byte[] && ((byte[]) r).length > MAX_SIZE) {
            throw new Wire.Refusal("a result longer than 2^" + Integer.numberOfTrailingZeros(MAX_SIZE) + " elements");
        }
        return r;
    }

    private static Object regex(Whitelist.Row row, String s, Object[] args, Api api) throws Wire.Refusal {
        for (Object a : args) {
            if (a == null) {
                throw new Wire.Refusal("a null pattern or replacement");
            }
        }
        switch (row.name + row.desc) {
            case "matches(Ljava/lang/String;)Z":
                return Regex.matches(s, (String) args[0], api);
            case "replaceAll(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;":
                return Regex.replace(s, (String) args[0], (String) args[1], true, api);
            case "replaceFirst(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;":
                return Regex.replace(s, (String) args[0], (String) args[1], false, api);
            case "split(Ljava/lang/String;)[Ljava/lang/String;":
                return Regex.split(s, (String) args[0], 0, api);
            case "split(Ljava/lang/String;I)[Ljava/lang/String;":
                return Regex.split(s, (String) args[0], (Integer) args[1], api);
            default:
                throw new Wire.Refusal(row.key() + ": no handler");
        }
    }

    // -----------------------------------------------------------------------------------
    // Results to values

    /** The value form of {@code result} of {@code row}, called with {@code args}. */
    private static Object encode(Whitelist.Row row, List<Wire.Val> args, Object result) throws Wire.Refusal {
        if (result == VOID) {
            return VOID;
        }
        String ret = row.isConstructor() ? row.cls : Wire.returns(row.desc);
        if (ret.equals("Ljavax/crypto/Cipher;") || ret.equals("Ljavax/crypto/Mac;")
                || ret.equals("Ljava/security/MessageDigest;")) {
            // A factory's result is described by the call that made it: its recipe.
            List<Object> steps = new ArrayList<>();
            steps.add(Wire.step(row.cls, row.name, row.desc, List.of(Wire.string((String) args.get(0).v))));
            return Wire.object(ret, steps);
        }
        return encodeValue(ret, result);
    }

    private static Object encodeValue(String desc, Object v) throws Wire.Refusal {
        if (v == null) {
            if (desc.length() == 1) {
                throw new Wire.Refusal("a null primitive");
            }
            return Wire.nullOf(desc);
        }
        if (desc.length() == 1) {
            return Wire.prim(desc, v);
        }
        if (desc.equals("Ljava/lang/String;")) {
            if (((String) v).length() > MAX_SIZE) {
                throw new Wire.Refusal("a result longer than 2^" + Integer.numberOfTrailingZeros(MAX_SIZE) + " elements");
            }
            return Wire.string((String) v);
        }
        if (desc.length() == 2 && desc.startsWith("[")) {
            if (java.lang.reflect.Array.getLength(v) > MAX_SIZE) {
                throw new Wire.Refusal("a result longer than 2^" + Integer.numberOfTrailingZeros(MAX_SIZE) + " elements");
            }
            return Wire.primArray(desc, v);
        }
        if (desc.startsWith("[")) {
            Object[] a = (Object[]) v;
            if (a.length > MAX_SIZE) {
                throw new Wire.Refusal("a result longer than 2^" + Integer.numberOfTrailingZeros(MAX_SIZE) + " elements");
            }
            List<Object> items = new ArrayList<>(a.length);
            for (Object e : a) {
                items.add(encodeValue(desc.substring(1), e));
            }
            return Wire.kind(desc, "v", items);
        }
        return object(v);
    }

    /** The canonical recipe of a value object the helper returns. */
    private static Object object(Object v) throws Wire.Refusal {
        List<Object> steps = new ArrayList<>();
        String type;
        if (v instanceof BigInteger) {
            type = "Ljava/math/BigInteger;";
            steps.add(Wire.step(type, "<init>", "([B)V",
                    List.of(Wire.primArray("[B", ((BigInteger) v).toByteArray()))));
        } else if (v instanceof BigDecimal) {
            type = "Ljava/math/BigDecimal;";
            BigDecimal d = (BigDecimal) v;
            steps.add(Wire.step(type, "<init>", "(Ljava/math/BigInteger;I)V",
                    List.of(object(d.unscaledValue()), Wire.prim("I", d.scale()))));
        } else if (v instanceof SecretKeySpec) {
            type = "Ljavax/crypto/spec/SecretKeySpec;";
            SecretKeySpec k = (SecretKeySpec) v;
            steps.add(Wire.step(type, "<init>", "([BLjava/lang/String;)V",
                    List.of(Wire.primArray("[B", k.getEncoded()), Wire.string(k.getAlgorithm()))));
        } else if (v instanceof GCMParameterSpec) {
            type = "Ljavax/crypto/spec/GCMParameterSpec;";
            GCMParameterSpec g = (GCMParameterSpec) v;
            steps.add(Wire.step(type, "<init>", "(I[B)V",
                    List.of(Wire.prim("I", g.getTLen()), Wire.primArray("[B", g.getIV()))));
        } else if (v instanceof IvParameterSpec) {
            type = "Ljavax/crypto/spec/IvParameterSpec;";
            steps.add(Wire.step(type, "<init>", "([B)V",
                    List.of(Wire.primArray("[B", ((IvParameterSpec) v).getIV()))));
        } else {
            throw new Wire.Refusal("a result of " + v.getClass().getName() + " is not a value");
        }
        return Wire.object(type, steps);
    }
}
