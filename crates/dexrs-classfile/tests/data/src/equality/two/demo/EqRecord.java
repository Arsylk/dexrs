package demo;

import java.util.List;

/** The record of equality/one with its component annotation in name order and an extra member. */
public record EqRecord<T>(List<T> v, @Visible(i = 3, s = "r") int w) {
    static final String PAD = "pad";

    static int pad() {
        return PAD.length();
    }
}
