package com.example;

import java.lang.annotation.ElementType;
import java.lang.annotation.Retention;
import java.lang.annotation.RetentionPolicy;
import java.lang.annotation.Target;

public final class Kinds {
    @Retention(RetentionPolicy.RUNTIME)
    @Target({ElementType.TYPE, ElementType.METHOD})
    @interface Tag {
        String value() default "x";

        int[] nums() default {1, 2};

        Class<?> type() default Object.class;

        ElementType kind() default ElementType.FIELD;

        float weight() default 0.5f;
    }

    enum Color {
        RED("r"),
        GREEN("g") {
            String code() {
                return "G";
            }
        },
        AMBER("a"),
        BLUE("b");

        private final String c;

        private Color(String c) {
            this.c = c;
        }

        String code() {
            return this.c;
        }
    }

    record Point(int x, int y) implements Comparable<Point> {
        public int compareTo(Point o) {
            return Integer.compare(this.x, o.x);
        }
    }

    sealed interface Shape permits Circle, Rect {
    }

    static final class Circle implements Shape {
    }

    static non-sealed class Rect implements Shape {
    }

    @Tag(value = "m", nums = {3}, type = int[].class)
    static int use(Color c) {
        switch (c) {
            case RED:
                return 1;
            case GREEN:
                return 2;
            default:
                return 0;
        }
    }

    @Tag("only")
    static void single() {
    }
}
