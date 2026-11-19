package cl;

/**
 * The char contexts of the char literals pass (docs/DECOMPILE.md section 8.1), each with a
 * positive and a negative case, and every escape class of a char literal. main prints what
 * every method computes, so that the decompiled and recompiled program can be compared with
 * this one. The source is ASCII: non-ASCII values are written as Unicode escapes.
 */
public class Chars {
    char ch;
    static char initial = 'S';
    static final char[] TABLE = {'x', 'y', '\n', '\u00e9'};
    char[] buf = new char[4];

    // (a) Comparisons with a char operand.
    static int compare(String s) {
        int n = 0;
        if (s.charAt(0) == 'B') {
            n |= 1;
        }
        if (s.charAt(1) != '\n') {
            n |= 2;
        }
        if (s.charAt(2) < 'a') {
            n |= 4;
        }
        if (s.charAt(2) >= 0x80) {
            n |= 8;
        }
        char c = s.charAt(3);
        if (c > 'z' || c <= ' ') {
            n |= 16;
        }
        return n;
    }

    // (a) Negative: arithmetic operands stay numeric.
    static int arithmetic(char c) {
        return (c + 1) * (c - 48);
    }

    // (a) Negative: an int operand keeps its int literal.
    static boolean intCompare(int i) {
        return i == 66 || i > 200;
    }

    // (a) Negative: a value that is no char stays an int.
    static boolean outOfRange(char c, int k) {
        return c != 70000 + k && c > -1 - k;
    }

    // (b) Bitwise operands beside a char.
    static int bits(char c) {
        return (c ^ 116) + (c & 0xFF) + (c | 32);
    }

    // (b), (d) The xor of a char array, the shape of string decryptors.
    static String xorAll(String s) {
        char[] arr = s.toCharArray();
        for (int i = 0; i < arr.length; i++) {
            arr[i] ^= 't';
        }
        return new String(arr);
    }

    // (b) Negative: int operands keep the hex form.
    static int intBits(int i) {
        return (i ^ 0x74) + (i & 0xFF00);
    }

    // (c) Case labels of a char switch.
    static int caseOf(char c) {
        switch (c) {
            case 'a':
                return 1;
            case '\n':
                return 2;
            case '\\':
                return 3;
            case '\'':
                return 4;
            case '\u0000':
                return 5;
            default:
                return 0;
        }
    }

    // (c) Negative: an int switch keeps int labels.
    static int caseOfInt(int i) {
        switch (i) {
            case 97:
                return 1;
            case 10:
                return 2;
            case 92:
                return 3;
            default:
                return 0;
        }
    }

    // (d) Assignments to char variables.
    String assign(int k) {
        char c = 'x';
        if (k > 0) {
            c = 'y';
        }
        this.ch = 'q';
        this.buf[0] = 'r';
        this.buf[1] = (char) k;
        this.buf[1] &= 0xFF;
        this.buf[2] = (char) (k + 7);
        this.buf[2] |= ' ';
        this.buf[3] = c;
        this.buf[3] ^= 1;
        return String.valueOf(this.buf) + this.ch + c;
    }

    // (d) Negative: arithmetic compound assignments stay numeric.
    static char plusAssign(char c) {
        c += 1;
        c -= 2;
        return c;
    }

    // (e) Returns, arguments and conditional arms.
    static char ret(int k) {
        if (k == 0) {
            return 'r';
        }
        return (char) k;
    }

    static String over(int i) {
        return "int" + i;
    }

    static String over(char c) {
        return "char" + c;
    }

    // (e) Negative: over(int) keeps its int literal; over(char) its char.
    static String overloads() {
        return over(67) + over('B');
    }

    static char cond(boolean z, char c) {
        return z ? 'a' : c;
    }

    // (e) Negative: a conditional of two ints has type int.
    static String condInt(boolean z) {
        return "" + (z ? 66 : 67);
    }

    // (e) A conditional in a string concatenation, whose char type prints a char.
    static String condConcat(boolean z, char c) {
        return "" + (z ? 'B' : c);
    }

    // The escape classes: printable, quote, backslash, 0x0A, 0x0D, 0x00, 0x7F, a non-ASCII
    // BMP char, a lone surrogate, the named escapes and a few non-printable ones.
    static int classify(char c) {
        if (c == 'A') {
            return 1;
        }
        if (c == '\'') {
            return 2;
        }
        if (c == '\\') {
            return 3;
        }
        if (c == '\n') {
            return 4;
        }
        if (c == '\r') {
            return 5;
        }
        if (c == '\u0000') {
            return 6;
        }
        if (c == '\u007f') {
            return 7;
        }
        if (c == '\u00e9') {
            return 8;
        }
        if (c == '\ud800') {
            return 9;
        }
        if (c == '"') {
            return 10;
        }
        if (c == '\t' || c == '\b' || c == '\f') {
            return 11;
        }
        if (c == '\u2028' || c == '\u0085' || c == '\uffff' || c == '\udfff') {
            return 12;
        }
        if (c == '\u0416' || c == '\uff21') {
            return 13;
        }
        return 0;
    }

    // The same values as case labels.
    static int classifySwitch(char c) {
        switch (c) {
            case 'A':
                return 1;
            case '\'':
                return 2;
            case '\\':
                return 3;
            case '\n':
                return 4;
            case '\r':
                return 5;
            case '\u0000':
                return 6;
            case '\u007f':
                return 7;
            case '\u00e9':
                return 8;
            case '\ud800':
                return 9;
            case '"':
                return 10;
            case '\t':
            case '\b':
            case '\f':
                return 11;
            case '\u2028':
            case '\u0085':
            case '\uffff':
            case '\udfff':
                return 12;
            default:
                return 0;
        }
    }

    public static void main(String[] args) {
        StringBuilder sb = new StringBuilder();
        sb.append(compare("B\nA\u00e9{")).append(' ').append(compare("Cxb ~")).append(' ');
        sb.append(arithmetic('a')).append(' ').append(intCompare(66)).append(intCompare(7));
        sb.append(' ').append(outOfRange('a', 0)).append(' ');
        sb.append(bits('a')).append(' ').append(bits('\u0416')).append(' ');
        sb.append(xorAll("secret")).append(' ').append(intBits(0x1234)).append(' ');
        sb.append(caseOf('a')).append(caseOf('\n')).append(caseOf('\\')).append(caseOf('\''));
        sb.append(caseOf('\u0000')).append(caseOf('z')).append(caseOfInt(97)).append(' ');
        sb.append(new Chars().assign(0x2041)).append(' ').append(new Chars().assign(-3));
        sb.append(' ').append((int) plusAssign('b')).append(' ');
        sb.append(ret(0)).append(ret(66)).append(' ').append(overloads()).append(' ');
        sb.append(cond(true, 'x')).append(cond(false, 'x')).append(' ');
        sb.append(condInt(true)).append(condInt(false)).append(' ');
        sb.append(condConcat(true, 'x')).append(condConcat(false, 'x')).append(' ');
        sb.append(initial).append(TABLE).append(' ');
        long sum = 0;
        long sumSwitch = 0;
        for (int c = 0; c <= 0xFFFF; c++) {
            int k = classify((char) c);
            int j = classifySwitch((char) c);
            sum += (long) k * (c + 1);
            sumSwitch += (long) j * (c + 1);
            if (k != 0) {
                sb.append(k).append('@').append(c).append(',');
            }
        }
        sb.append(' ').append(sum).append(' ').append(sumSwitch);
        System.out.println(sb);
    }
}
