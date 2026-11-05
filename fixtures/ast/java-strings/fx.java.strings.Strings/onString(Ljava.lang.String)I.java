// java-strings Lfx/java/strings/Strings;->onString(Ljava/lang/String;)I
// tier 1 (expression); verify: ok
package fx.java.strings;

public class Strings {
    public static int onString(String s) {
        int i = 0;
        label0: {
            switch (s.hashCode()) {
                case 0:
                    if (!s.equals("")) {
                        break;
                    }
                    i = 0;
                    break label0;
                case 2112:
                    if (!s.equals("BB")) {
                        if (!s.equals("Aa")) {
                            break;
                        }
                        i = 1;
                        break label0;
                    }
                    i = 2;
                    break label0;
                case 93315:
                    if (!s.equals("a\u0000b")) {
                        break;
                    }
                    i = 5;
                    break label0;
                case 835047:
                    if (!s.equals("日本")) {
                        break;
                    }
                    i = 3;
                    break label0;
                case 1772899:
                    if (!s.equals("😀")) {
                        break;
                    }
                    i = 4;
                    break label0;
                default:
            }
            i = -1;
        }
        switch (i) {
            case 0:
                return 0;
            case 1:
                return 1;
            case 2:
                return 2;
            case 3:
                return 3;
            case 4:
                return 4;
            case 5:
                return 5;
            default:
                return -1;
        }
    }
}
