package obf;

/**
 * A stateful accumulator: it carries the half-assembled byte between calls in mutable instance
 * fields rather than returning it, so its result is only observable through the object. Deliberately
 * neither final nor private, so interpreting {@code push} is sound only after devirtualizing against
 * the receiver's exact allocated class.
 */
class HexSink {

	final byte[] out;
	int op;
	private int half;
	private boolean have;

	HexSink(byte[] out) {
		this.out = out;
	}

	void push(int nibble) {
		if (!this.have) {
			this.half = nibble;
			this.have = true;
		} else {
			this.out[this.op] = (byte) ((this.half << 4) | nibble);
			this.op++;
			this.have = false;
		}
	}
}
