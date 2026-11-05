package demo;

import java.io.IOException;

/**
 * The second build of the declarations of equality/one: the same members,
 * with the annotations and their elements in another order and with an
 * extra field and method first, so that every pool index and file position
 * differs.
 */
@Visible(i = 1, s = {"x", "y"})
@Deprecated
public class Eq {
    static final String PAD = "pad";

    public static final long F = 42L;

    @Visible(i = 2, cls = String.class)
    @Deprecated
    public int x;

    static int pad() {
        return PAD.length() + 7;
    }

    public <T extends Comparable<T>> T m(final T t, @Visible(i = 4, z = false) int n)
            throws IOException, InterruptedException {
        return t;
    }
}
