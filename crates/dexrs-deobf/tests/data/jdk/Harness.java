import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.io.PrintStream;
import java.nio.charset.StandardCharsets;

/**
 * The differential oracle of the deobfuscation stage's JDK emulation: one call per line,
 * `<class>|<name>|<descriptor>|<arg>|...` with the class and descriptor in JVM form, the
 * receiver first for an instance member; it prints `R|<value>`, `V` or `X|<exception>`.
 * Values: `I:n`, `J:n`, `Z:0|1`, `C:n`, `B:n`, `S:n`, `F:<bits>`, `D:<bits>`, `N`
 * (null), `T:<utf-16 units as hex, comma-separated>`, `[B:<hex>`, `[C:<units>`, `[I:<n,..>`.
 */
public final class Harness {
    public static void main(String[] argv) throws Exception {
        BufferedReader in = new BufferedReader(new InputStreamReader(System.in, StandardCharsets.UTF_8));
        PrintStream out = new PrintStream(System.out, false, "UTF-8");
        String line;
        while ((line = in.readLine()) != null) {
            out.println(run(line));
        }
        out.flush();
    }

    static String run(String line) {
        try {
            String[] p = line.split("\\|", -1);
            Class<?> c = Class.forName(p[0].substring(1, p[0].length() - 1).replace('/', '.'));
            String name = p[1];
            String desc = p[2];
            Class<?>[] params = params(desc);
            if (name.equals("<init>")) {
                java.lang.reflect.Constructor<?> k = c.getConstructor(params);
                Object[] args = new Object[params.length];
                for (int i = 0; i < params.length; i++) {
                    args[i] = decode(p[3 + i], params[i]);
                }
                try {
                    return "R|" + encode(k.newInstance(args), c);
                } catch (java.lang.reflect.InvocationTargetException e) {
                    return "X|" + e.getCause().getClass().getName();
                }
            }
            Method m = c.getMethod(name, params);
            boolean isStatic = Modifier.isStatic(m.getModifiers());
            int k = 3;
            Object recv = null;
            if (!isStatic) {
                recv = decode(p[k++], c);
            }
            Object[] args = new Object[params.length];
            for (int i = 0; i < params.length; i++) {
                args[i] = decode(p[k++], params[i]);
            }
            Object r;
            try {
                r = m.invoke(recv, args);
            } catch (java.lang.reflect.InvocationTargetException e) {
                return "X|" + e.getCause().getClass().getName();
            }
            if (m.getReturnType() == void.class) {
                return "V";
            }
            return "R|" + encode(r, m.getReturnType());
        } catch (Throwable t) {
            return "E|" + t;
        }
    }

    static Class<?>[] params(String desc) throws Exception {
        java.util.List<Class<?>> out = new java.util.ArrayList<>();
        int i = 1;
        while (desc.charAt(i) != ')') {
            int j = i;
            while (desc.charAt(j) == '[') j++;
            if (desc.charAt(j) == 'L') j = desc.indexOf(';', j);
            out.add(type(desc.substring(i, j + 1)));
            i = j + 1;
        }
        return out.toArray(new Class<?>[0]);
    }

    static Class<?> type(String d) throws Exception {
        switch (d) {
            case "I": return int.class;
            case "J": return long.class;
            case "Z": return boolean.class;
            case "C": return char.class;
            case "B": return byte.class;
            case "S": return short.class;
            case "F": return float.class;
            case "D": return double.class;
            default:
                if (d.startsWith("[")) return Class.forName(d.replace('/', '.'));
                return Class.forName(d.substring(1, d.length() - 1).replace('/', '.'));
        }
    }

    static Object decode(String v, Class<?> t) {
        if (v.equals("N")) return null;
        String tag = v.substring(0, v.indexOf(':'));
        String body = v.substring(v.indexOf(':') + 1);
        switch (tag) {
            case "I": return Integer.parseInt(body);
            case "J": return Long.parseLong(body);
            case "Z": return body.equals("1");
            case "C": return (char) Integer.parseInt(body);
            case "B": return (byte) Integer.parseInt(body);
            case "S": return (short) Integer.parseInt(body);
            case "F": return Float.intBitsToFloat(Integer.parseInt(body));
            case "D": return Double.longBitsToDouble(Long.parseLong(body));
            case "T": return new String(units(body));
            case "[C": return units(body);
            case "[B": {
                byte[] b = new byte[body.length() / 2];
                for (int i = 0; i < b.length; i++) b[i] = (byte) Integer.parseInt(body.substring(2 * i, 2 * i + 2), 16);
                return b;
            }
            case "[I": {
                if (body.isEmpty()) return new int[0];
                String[] s = body.split(",");
                int[] a = new int[s.length];
                for (int i = 0; i < a.length; i++) a[i] = Integer.parseInt(s[i]);
                return a;
            }
            default: throw new IllegalArgumentException(v);
        }
    }

    static char[] units(String body) {
        if (body.isEmpty()) return new char[0];
        String[] s = body.split(",");
        char[] c = new char[s.length];
        for (int i = 0; i < c.length; i++) c[i] = (char) Integer.parseInt(s[i], 16);
        return c;
    }

    static String encode(Object r, Class<?> t) {
        if (r == null) return "N";
        if (t == int.class) return "I:" + r;
        if (t == long.class) return "J:" + r;
        if (t == boolean.class) return "Z:" + (((Boolean) r) ? 1 : 0);
        if (t == char.class) return "C:" + (int) (Character) r;
        if (t == byte.class) return "B:" + r;
        if (t == short.class) return "S:" + r;
        // NaN bits are not observable to a fold (raw-bits reads are refused): compare every
        // NaN as the canonical one, as floatToIntBits and doubleToLongBits do.
        if (t == float.class) return "F:" + Float.floatToIntBits((Float) r);
        if (t == double.class) return "D:" + Double.doubleToLongBits((Double) r);
        if (r instanceof Integer) return "BOX:I:" + r;
        if (r instanceof Long) return "BOX:J:" + r;
        if (r instanceof String) return "T:" + hex(((String) r).toCharArray());
        if (r instanceof char[]) return "[C:" + hex((char[]) r);
        if (r instanceof byte[]) {
            StringBuilder sb = new StringBuilder("[B:");
            for (byte b : (byte[]) r) sb.append(String.format("%02x", b & 0xff));
            return sb.toString();
        }
        if (r instanceof String[]) {
            StringBuilder sb = new StringBuilder("[S:");
            for (String s : (String[]) r) sb.append(hex(s.toCharArray())).append(';');
            return sb.toString();
        }
        return "O:" + r.getClass().getName();
    }

    static String hex(char[] c) {
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < c.length; i++) {
            if (i > 0) sb.append(',');
            sb.append(Integer.toHexString(c[i]));
        }
        return sb.toString();
    }
}
