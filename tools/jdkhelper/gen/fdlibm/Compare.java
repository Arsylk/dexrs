import java.io.*;
import java.lang.reflect.Method;
import java.nio.*;
/** Compares Android's fdlibm (C harness) and Android 6.0's Java port with this JDK's StrictMath. */
public class Compare {
  static long seed = 0x9E3779B97F4A7C15L;
  static long next() { seed ^= seed << 13; seed ^= seed >>> 7; seed ^= seed << 17; return seed; }
  static double input(int kind) {
    long r = next();
    switch (kind) {
      case 0: return Double.longBitsToDouble(r);
      case 1: return (r >>> 11) * 0x1.0p-53 * 20 - 10;
      case 2: return (r >>> 11) * 0x1.0p-53 * 2 - 1;
      case 3: { double m = (r >>> 11) * 0x1.0p-53 * 1400 - 700; return StrictMath.exp(m) * ((r & 1) == 0 ? 1 : -1); }
      default: return (r >>> 11) * 0x1.0p-53 * 2000 - 1000;
    }
  }
  static boolean same(double a, double b) { return Double.isNaN(a) ? Double.isNaN(b) : Double.doubleToRawLongBits(a) == Double.doubleToRawLongBits(b); }
  public static void main(String[] a) throws Exception {
    String[] fns = {"sin","cos","tan","asin","acos","atan","exp","log","log10","cbrt","sinh","cosh","tanh","expm1","log1p","atan2","hypot","pow"};
    int n = Integer.parseInt(a[0]);
    long total = 0, badC = 0, bad6 = 0;
    for (String f : fns) {
      boolean two = f.equals("atan2") || f.equals("hypot") || f.equals("pow");
      double[] xs = new double[n], ys = new double[n];
      for (int i = 0; i < n; i++) { xs[i] = input(i % 5); ys[i] = input((i / 5) % 5); }
      double[] sp = {0.0, -0.0, 1.0, -1.0, 0.5, -0.5, 2.0, Double.NaN, Double.POSITIVE_INFINITY, Double.NEGATIVE_INFINITY, Double.MIN_VALUE, Double.MAX_VALUE, Math.PI, Math.E, 1e-300, 1e300, 710, -745, 0x1p-1022};
      for (int i = 0; i < sp.length * sp.length && i < n; i++) { xs[i] = sp[i % sp.length]; ys[i] = sp[i / sp.length]; }
      ByteBuffer buf = ByteBuffer.allocate(16 * n).order(ByteOrder.LITTLE_ENDIAN);
      for (int i = 0; i < n; i++) { buf.putLong(Double.doubleToRawLongBits(xs[i])); buf.putLong(Double.doubleToRawLongBits(ys[i])); }
      Process p = new ProcessBuilder("./harness", f).start();
      Thread w = new Thread(() -> { try (OutputStream o = p.getOutputStream()) { o.write(buf.array()); } catch (IOException e) { throw new UncheckedIOException(e); } });
      w.start();
      byte[] out = p.getInputStream().readAllBytes();
      w.join(); p.waitFor();
      ByteBuffer rb = ByteBuffer.wrap(out).order(ByteOrder.LITTLE_ENDIAN);
      Method jm = two ? StrictMath.class.getMethod(f, double.class, double.class) : StrictMath.class.getMethod(f, double.class);
      Method am = two ? a6.StrictMath6.class.getMethod(f, double.class, double.class) : a6.StrictMath6.class.getMethod(f, double.class);
      int fc = 0, f6 = 0;
      for (int i = 0; i < n; i++) {
        double want = two ? (double) jm.invoke(null, xs[i], ys[i]) : (double) jm.invoke(null, xs[i]);
        double c = rb.getDouble(8 * i);
        double j6 = two ? (double) am.invoke(null, xs[i], ys[i]) : (double) am.invoke(null, xs[i]);
        if (!same(want, c) && fc++ < 3) System.out.println("  C  " + f + "(" + xs[i] + ", " + ys[i] + ") = " + c + ", StrictMath " + want);
        if (!same(want, j6) && !(f.equals("atan2") && (Double.isNaN(xs[i]) || Double.isNaN(ys[i]))) && f6++ < 3) System.out.println("  A6 " + f + "(" + xs[i] + ", " + ys[i] + ") = " + j6 + ", StrictMath " + want);
      }
      System.out.println(f + ": " + n + " inputs, fdlibm C differs " + fc + ", 6.0 Java port differs " + f6);
      total += n; badC += fc; bad6 += f6;
    }
    System.out.println("total " + total + ": fdlibm C " + badC + ", 6.0 Java port " + bad6 + " differences, against StrictMath of " + System.getProperty("java.vendor") + " " + System.getProperty("java.version"));
  }
}
