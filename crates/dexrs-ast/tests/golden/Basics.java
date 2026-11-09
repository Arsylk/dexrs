package com.example;

import java.io.IOException;
import java.io.StringReader;

public class Basics {
    public static final int LIMIT = 10;

    static int total;

    private int count;

    static final String[] NAMES = {"a", "b"};

    static {
        total = 3;
        System.out.println(Basics.total);
    }

    public Basics() {
        this(1);
    }

    public Basics(int start) {
        this.count = start;
    }

    public static int precedence(int a, int b, long c, boolean p, boolean q) {
        int x = (a + b) * 2 - a % b;
        int y = a - (b - 1);
        int z = -(-a) + (a << (b + 1));
        boolean r = p && (q || p);
        boolean s = (p && q) || !p;
        int t = (a & 255) == 0 ? a >>> 1 : ~b;
        long u = c * (long) a;
        x += y;
        x++;
        --y;
        Object o = (Object) (-a);
        String str = "v" + (a + b) + a;
        return x + y + z + (r ? 1 : 0) - (a - -b) + (s ? 2 : -3) + t + (int) u + (o == null ? 0 : 1) + str.length();
    }

    public static void literals() {
        char v0 = 'a';
        char v1 = '\n';
        char v2 = '\'';
        char v3 = '\u0000';
        char v4 = '\ud800';
        char v5 = 'é';
        byte v6 = (byte) -5;
        byte v7 = Byte.MIN_VALUE;
        short v8 = Short.MAX_VALUE;
        short v9 = (short) 300;
        int v10 = Integer.MIN_VALUE;
        int v11 = -2147483647;
        long v12 = Long.MIN_VALUE;
        long v13 = -42L;
        float v14 = 1.5f;
        float v15 = Float.NaN;
        float v16 = -Float.MAX_VALUE;
        float v17 = 1e-40f;
        double v18 = -0.0d;
        double v19 = 1e300d;
        double v20 = Double.NEGATIVE_INFINITY;
        double v21 = Double.MIN_VALUE;
        double v22 = 0.1d;
        boolean v23 = false;
        String v24 = "tab\t\"quote\" \\ é 😀 \u202e \u0000";
        String v25 = "\ud83dA";
        String v26 = "\\u0041 is not an escape";
        String v27 = null;
    }

    public static int control(int n, String key, char ch) {
        int sum = 0;
        label0: for (int i = 0; i < n; i++) {
            for (int j = 0; j < i; j++) {
                if (j == 3) {
                    continue label0;
                }
                if (i * j > 50) {
                    break label0;
                }
                sum += j;
            }
        }
        int k = 0;
        for (; k < n; k++) {
            sum++;
        }
        sum += k;
        for (int i = 0; i < 2; i++) {
            sum -= i;
        }
        while (sum > 100) {
            sum /= 2;
        }
        do {
            sum--;
        } while (sum > 1000);
        int[] arr = new int[n];
        int[][] grid = new int[2][];
        int[] init = new int[]{1, 2, 3};
        for (int v : init) {
            sum += v;
        }
        arr[0] = arr.length;
        grid[0] = arr;
        switch (n) {
            case 1:
            case 2:
                sum++;
                break;
            case 3: {
                int local = n * 2;
                sum += local;
                break;
            }
            default:
                sum--;
        }
        switch (key) {
            case "a":
                return 1;
            case "b":
                sum = 2;
                break;
            default:
                break;
        }
        switch (ch) {
            case 'x':
                sum++;
                break;
        }
        while (true) {
            if (sum > 5) {
                break;
            }
            sum++;
        }
        synchronized (Basics.class) {
            sum++;
        }
        try {
            sum = Integer.parseInt(key);
        } catch (NumberFormatException | NullPointerException e) {
            sum = -1;
        } finally {
            sum++;
        }
        try (StringReader stringReader = new StringReader(key)) {
            sum += stringReader.read();
        } catch (IOException e) {
            throw new IllegalStateException(e);
        }
        return sum;
    }

    public int instance() {
        int count = this.count;
        total++;
        this.count = count + LIMIT;
        int total2 = instance();
        assert count >= 0 : "negative";
        return count;
    }

    static void unused(int[] a) {
        int unused = a.length;
        int unused2 = a.length;
    }

    void forever() {
        while (true) {
        }
    }

    /* dex-rs: reason: test */
    /* dex-rs: tier 2 (statement) */
    /* renamed from: bad-name */
    static int m12() {
        /* a comment with * / and \\u000a inside */
        return LIMIT;
    }
}
