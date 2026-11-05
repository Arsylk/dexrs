package com.example;

import java.util.ArrayList;

public class Scopes extends ArrayList<Scopes.Holder> implements Comparable<Scopes.Key> {
    static {
        Scopes.x++;
        Scopes.y += 2;
        z = 3;
    }

    static int x = 1;

    static int y;

    static final int z;

    String a;

    static class a {
        static int m() {
            return 1;
        }

        static int f;
    }

    int useA() {
        return ((a) null).m() + ((a) null).f;
    }

    static class Holder {
    }

    static class Key {
    }

    public int compareTo(Key k) {
        return 0;
    }

    static class G<T extends G.Inner> {
        static class Inner {
        }
    }

    static class Adapter extends ArrayList<Adapter.VH> {
        static class VH {
        }
    }

    static class X {
    }

    static Object shadow() {
        class X {
        }
        return new Scopes.X();
    }

    class In {
        String s() {
            return Scopes.super.toString();
        }
    }

    void yield(int v) {
    }

    static void yield(String s) {
    }

    void callYield() {
        this.yield(1);
        Scopes.yield("s");
    }

    static int twice() {
        {
            int v = 1;
        }
        int v2 = 2;
        {
            int v = 3;
            v2 += v;
        }
        return v2;
    }
}
