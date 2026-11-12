package fx.java.naming;

import java.io.ByteArrayOutputStream;
import java.io.FilterOutputStream;
import java.io.IOException;
import java.io.OutputStream;
import java.util.Iterator;

/**
 * Field proposals across a hierarchy under --rename-short with the smart-naming plugin
 * (docs/PLUGINS.md section 4.3). The short fields below are renamed, and the plugin proposes a
 * name from each one's type: every String field `str`. A proposal must not take the printed
 * name of a field of a related type (a supertype, a subtype, or another supertype of a
 * subtype): a static or interface field would then read another field, a simple name would
 * become ambiguous, and a protected framework field would no longer compile. The first
 * String field of a hierarchy prints as `str`, the others as `str` and their field number.
 * Each method returns what it read, so the execution oracle sees a wrong binding.
 */
public class Fields {
    /** Every read below, joined. */
    public static String all() throws IOException {
        return StaticSub.both()
                + "/" + OtherReader.read()
                + "/" + new ConstUser().both()
                + "/" + new Both().both()
                + "/" + Tee.run()
                + "/" + new ShortTypes().first();
    }
}

/** A static field read by its simple name in a subclass: str. */
class StaticBase {
    static String c = String.valueOf("S.c");
}

/** Its own static field: str and its number. */
class StaticSub extends StaticBase {
    static String d = String.valueOf("C.d");

    static String both() {
        return c + "|" + d;
    }
}

/** A static field read through the subclass's name from another class. */
class OtherReader {
    static String read() {
        return StaticSub.c + "|" + StaticSub.d;
    }
}

/** An interface field read by its simple name in an implementing class. */
interface Consts {
    String e = new String("I.e");
}

class ConstUser implements Consts {
    String f = "D.f";

    String both() {
        return e + "|" + f;
    }
}

/** Two supertypes of one class whose fields would make the simple name ambiguous in it. */
class Left {
    String g = "L.g";
}

interface Right {
    String h = new String("R.h");
}

class Both extends Left implements Right {
    String both() {
        return g + "|" + h;
    }
}

/** An OutputStream field, which proposes `out`, the protected field of FilterOutputStream. */
class Tee extends FilterOutputStream {
    OutputStream a;

    Tee(OutputStream out, OutputStream a) {
        super(out);
        this.a = a;
    }

    @Override
    public void write(int b) throws IOException {
        out.write(b);
        a.write(b + 1);
    }

    static String run() throws IOException {
        ByteArrayOutputStream x = new ByteArrayOutputStream();
        ByteArrayOutputStream y = new ByteArrayOutputStream();
        Tee t = new Tee(x, y);
        t.write('1');
        return x + "|" + y;
    }
}

/**
 * Types whose table names are short (`l`, `b`, `it`): the short-name rule would rename such a
 * name, so the proposal is ignored and the derived name (`f` and the field number) prints.
 */
class ShortTypes {
    Long g = 1L;
    Byte j = 2;
    Iterator<String> i;

    Long first() {
        return g;
    }

    Byte second() {
        return j;
    }

    boolean none() {
        return i == null;
    }
}
