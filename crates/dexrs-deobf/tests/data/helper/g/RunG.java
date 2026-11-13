package g;

/**
 * The JVM side of tests/helper_fix.rs: prints `name=value` for the getClass() cases of G, as
 * the host JVM answers them. Never dexed.
 */
public class RunG {
    public static void main(String[] args) throws Exception {
        StringBuilder out = new StringBuilder();
        out.append("digestClass=").append(G.digestClass()).append('\n');
        out.append("digestIsItsClass=").append(G.digestIsItsClass()).append('\n');
        out.append("charsetClass=").append(G.charsetClass()).append('\n');
        out.append("byteBufferClass=").append(G.byteBufferClass()).append('\n');
        out.append("charBufferClass=").append(G.charBufferClass()).append('\n');
        out.append("stringClass=").append(G.stringClass("x")).append('\n');
        out.append("builderClass=").append(G.builderClass()).append('\n');
        out.append("boxClass=").append(G.boxClass(5)).append('\n');
        out.append("randomClass=").append(G.randomClass()).append('\n');
        out.append("localeClass=").append(G.localeClass()).append('\n');
        out.append("decoderClass=").append(G.decoderClass()).append('\n');
        out.append("arrayClass=").append(G.arrayClass()).append('\n');
        out.append("methodClass=").append(G.methodClass()).append('\n');
        out.append("b64Exception=").append(G.b64Exception("aGVsbG8=")).append('\n');
        out.append("sqrtException=").append(G.sqrtException(17)).append('\n');
        System.out.print(out);
    }
}
