import com.android.tools.smali.util.NumberUtils;
import java.io.*;
import java.util.*;

public class NumberCheck {
    public static void main(String[] args) throws Exception {
        int randomCount = Integer.parseInt(args[1]);
        Random r = new Random(Long.parseLong(args[2]));
        LinkedHashSet<Integer> fs = new LinkedHashSet<>();
        LinkedHashSet<Long> ds = new LinkedHashSet<>();
        for (int i = -2000; i <= 2000; i++) {
            fs.add(i);
            ds.add((long) i);
            fs.add(Float.floatToRawIntBits(i / 8.0f));
            ds.add(Double.doubleToRawLongBits(i / 8.0));
            fs.add(Float.floatToRawIntBits(i * 0.1f));
            ds.add(Double.doubleToRawLongBits(i * 0.1));
        }
        for (int e = -45; e <= 39; e++) {
            fs.add(Float.floatToRawIntBits((float) Math.pow(10, e)));
            fs.add(Float.floatToRawIntBits((float) (5 * Math.pow(10, e))));
        }
        for (int e = -324; e <= 308; e++) {
            ds.add(Double.doubleToRawLongBits(Math.pow(10, e)));
            ds.add(Double.doubleToRawLongBits(5 * Math.pow(10, e)));
            ds.add(Double.doubleToRawLongBits(2 * Math.pow(10, e)));
        }
        int[] specialF = {0x7fc00000, 0x7f800000, 0xff800000, 0x7f7fffff, 1, 0x80000001, 0x00800000,
            0x40490fdb, 0x402df854, 0x48e63e84, 0x7fffffff, 0x80000000, 0x7f010001, 0x01020304};
        for (int b : specialF) fs.add(b);
        long[] specialD = {0x7ff8000000000000L, 0x7ff0000000000000L, 0xfff0000000000000L,
            0x7fefffffffffffffL, 1L, 0x8000000000000001L, 0x0010000000000000L, 0x400921fb54442d18L,
            0x4005bf0a8b145769L, Long.MAX_VALUE, Long.MIN_VALUE};
        for (long b : specialD) ds.add(b);
        // Floats and doubles with few mantissa bits: exact short decimals and ties.
        for (int m = 1; m < 4096; m += 7) {
            for (int e = -20; e <= 30; e += 3) {
                fs.add(Float.floatToRawIntBits((float) Math.scalb(m, e)));
                ds.add(Double.doubleToRawLongBits(Math.scalb((double) m, e)));
                ds.add(Double.doubleToRawLongBits(Math.scalb((double) m * 1048577L, e)));
            }
        }
        for (int i = 0; i < randomCount; i++) {
            fs.add(r.nextInt());
            ds.add(r.nextLong());
            fs.add(Float.floatToRawIntBits(r.nextFloat() * 1000));
            ds.add(Double.doubleToRawLongBits(r.nextDouble() * 1e6));
        }
        try (PrintWriter w = new PrintWriter(new BufferedWriter(new FileWriter(args[0])))) {
            for (int b : fs) {
                float f = Float.intBitsToFloat(b);
                w.println("F " + Integer.toHexString(b) + " " + Float.toString(f) + " " + NumberUtils.isLikelyFloat(b));
            }
            for (long b : ds) {
                double d = Double.longBitsToDouble(b);
                w.println("D " + Long.toHexString(b) + " " + Double.toString(d) + " " + NumberUtils.isLikelyDouble(b));
            }
        }
    }
}
