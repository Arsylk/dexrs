// java-strings Lfx/java/strings/Strings;->builder(Ljava/lang/String;[C)Ljava/lang/String;
// tier 1 (expression); verify: ok
package fx.java.strings;

public class Strings {
    public static String builder(String a, char[] cs) {
        return new StringBuilder(16).append(a).append('x').append(1).append(2L).append(1.5f).append(2.5d).append(true).append(null).append(cs).append(cs, 0, 1).append(a, 0, 1).insert(0, "<").reverse().toString();
    }
}
