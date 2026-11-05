// java-arrays Lfx/java/arrays/Arrays;->fillChars()[C
// tier 1 (expression); verify: ok
package fx.java.arrays;

public class Arrays {
    public static char[] fillChars() {
        char[] arr = new char[5];
        arr[0] = 'a';
        arr[1] = 'b';
        arr[2] = 'ሴ';
        arr[3] = '\uffff';
        arr[4] = '\u0000';
        return arr;
    }
}
