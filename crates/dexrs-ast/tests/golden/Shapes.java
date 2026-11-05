package com.example;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.function.Function;
import java.util.function.IntFunction;
import java.util.function.Supplier;

public abstract class Shapes<T extends Comparable<T>> implements Comparable<Shapes<T>> {
    protected final List<T> items = new ArrayList<T>();

    public Shapes() {
    }

    public abstract double area();

    public int compareTo(Shapes<T> other) {
        return Double.compare(area(), other.area());
    }

    public static <E extends Number & Comparable<E>> E first(List<? extends E> list) {
        return list.get(0);
    }

    interface Named {
        String name();

        default String describe() {
            return "named " + name();
        }
    }

    static final class Square extends Shapes<Integer> implements Named {
        private final double side;

        Square(double side) {
            this.side = side;
        }

        public double area() {
            return this.side * this.side;
        }

        public String name() {
            return "square";
        }

        public String describe() {
            return Named.super.describe() + "!";
        }
    }

    class Inner {
        int size() {
            return Shapes.this.items.size();
        }
    }

    public Runnable task(final int n) {
        int base = n + 1;
        Runnable r = () -> System.out.println(base);
        Function<Integer, Integer> f = x -> {
            int y = x + base;
            return y;
        };
        Function<String, Integer> len = String::length;
        Supplier<List<String>> s = ArrayList::new;
        IntFunction<String[]> mk = String[]::new;
        Supplier<String> ts = this::toString;
        Runnable anon = new Runnable() {
            public void run() {
                System.out.println(n);
            }
        };
        class Local implements Runnable {
            public void run() {
                System.out.println(base);
            }
        }
        Map.Entry<String, Integer> e = Map.entry("a", Integer.valueOf(1));
        return new Local();
    }
}
