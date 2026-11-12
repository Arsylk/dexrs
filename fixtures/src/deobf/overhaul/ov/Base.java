package ov;

/** Overridable method with a constant body: folding a call through a {@code Base}-typed receiver is unsound. */
public class Base {
	public int code() {
		return 7;
	}
}
