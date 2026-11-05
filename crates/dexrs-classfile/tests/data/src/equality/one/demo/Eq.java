package demo;

import java.io.IOException;

/**
 * The first of two builds of the same declarations. equality/two declares
 * them again with the annotations and their elements in another order and
 * with an extra field and method first, so that every pool index and file
 * position differs while the declarations stay the same.
 */
@Deprecated
@Visible(s = {"x", "y"}, i = 1)
public class Eq {
    public static final long F = 42L;

    @Deprecated
    @Visible(cls = String.class, i = 2)
    public int x;

    public <T extends Comparable<T>> T m(final T t, @Visible(z = false, i = 4) int n)
            throws IOException, InterruptedException {
        return t;
    }
}
