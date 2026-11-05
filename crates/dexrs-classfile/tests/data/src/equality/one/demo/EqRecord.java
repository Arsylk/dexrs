package demo;

import java.util.List;

/** A generic record whose component annotation lists its elements out of name order. */
public record EqRecord<T>(List<T> v, @Visible(s = "r", i = 3) int w) {
}
