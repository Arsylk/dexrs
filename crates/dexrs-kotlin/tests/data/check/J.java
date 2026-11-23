package test;

import java.util.List;
import java.util.Map;
import java.util.concurrent.Callable;
import java.util.concurrent.ExecutorService;

public class J {
    public interface SamRun {
        void run();
    }

    public interface SamCall {
        Object call();
    }

    public static class OpenA {}

    public static class OpenB {}

    public static final class FinalA {}

    public static final class FinalB {}

    public static class Node {
        public Node next;
        public Node nextNode() { return next; }
    }

    // Java field shadowing synthetic property name `x` (verify-exact.md B1 #2)
    public int x = 1;
    public int getX() { return 42; }
    public void setX(int v) {}

    // Getters with no shadowing field (valid Java property syntax)
    public int getURL() { return 7; }
    public boolean isActive() { return true; }

    // Platform-typed Java fields and methods
    public String p;
    public static String str() { return "hi"; }
    public static Integer boxedInt() { return Integer.valueOf(1); }
    public static Double boxedDouble() { return Double.valueOf(1.0); }
    public static Throwable err() { return new RuntimeException(); }
    public static Object anyObj() { return "obj"; }

    // Overloads
    public static void h(int a) {}
    public static void h(Integer a) {}
    public static void g(long a) {}
    public static void g(Object a) {}
    public static void pick(String a) {}
    public static void pick(Integer a) {}
    public static void il(int a) {}
    public static void il(long a) {}
    public static void bi(byte a) {}
    public static void bi(int a) {}
    public static void privOverload(String s) {}
    private static void privOverload(Object o) {}
    public static void submit(SamRun r) {}
    public static Object submit(SamCall c) { return c.call(); }
    public static void submitRunOnly(SamRun r) {}
    public static void takeLong(long v) {}
    public static void takeString(String s) {}
    public static void takeInt(int v) {}
    public static void takeChar(char c) {}
    public static void takeByte(byte b) {}
    public static void takeShort(short s) {}
    public static void takeArr(String[] a) {}
    public static void takeOpenA(OpenA a) {}
    public static void takeOpenB(OpenB b) {}
    public static void takeCharSeq(CharSequence cs) {}
    public static void extTarget(String recv, int x) {}
    public static J getJ() { return new J(); }
    public static int compute() { return 7; }
    public int f = 0;
    public void instPick(String a) {}
    public void instPick(Integer a) {}

    // Overloaded constructors
    public J() {}
    public J(String s) {}
    public J(Integer i) {}

    // Reference all §5.6 JDK builtins so they are interned in j.dex
    public static Object useBuiltins(
            List<Object> list,
            String s,
            CharSequence cs,
            Map<Object, Object> map,
            Map.Entry<Object, Object> entry,
            Number num,
            Enum<?> en,
            Throwable t,
            Object o,
            ExecutorService ex) throws Exception {
        list.remove(0);
        list.remove((Object) Integer.valueOf(0));
        int a = s.length() + cs.length() + list.size() + map.size();
        char c = s.charAt(0);
        char c2 = cs.charAt(0);
        int iv = num.intValue();
        long lv = num.longValue();
        short sv = num.shortValue();
        byte bv = num.byteValue();
        float fv = num.floatValue();
        double dv = num.doubleValue();
        int ord = en.ordinal();
        String enName = en.name();
        String msg = t.getMessage();
        Throwable cause = t.getCause();
        Class<?> cls = o.getClass();
        Object k = entry.getKey();
        Object v = entry.getValue();
        map.keySet();
        map.values();
        map.entrySet();
        Integer bi = Integer.valueOf(1);
        int ui = bi.intValue();
        Long bl = Long.valueOf(1L);
        long ul = bl.longValue();
        Double bd = Double.valueOf(1.0);
        double ud = bd.doubleValue();
        Boolean bz = Boolean.valueOf(true);
        boolean uz = bz.booleanValue();
        Character bc = Character.valueOf('a');
        char uc = bc.charValue();
        Byte bb = Byte.valueOf((byte) 1);
        byte ub = bb.byteValue();
        return ex.submit((Callable<Object>) () ->
                Integer.valueOf(a + c + c2 + iv + (int) lv + sv + bv + (int) fv + (int) dv
                        + ord + ui + (int) ul + (int) ud + (uz ? 1 : 0) + uc + ub
                        + enName.length() + msg.length() + (cause != null ? 1 : 0)
                        + cls.hashCode() + k.hashCode() + v.hashCode()));
    }
}
