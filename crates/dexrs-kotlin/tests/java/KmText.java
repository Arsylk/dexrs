// Reference dumper for the dexrs-kotlin tests, built on kotlin-metadata-jvm.
//
// This is test support code, not an oracle of record (that is tools/kmdump). It prints what
// kotlin-metadata-jvm sees in every kotlin.Metadata annotation of a DEX file, in the line format
// that crates/dexrs-kotlin/tests/kmtext.rs prints from dex-rs, so the two can be compared line
// by line. It also prints vectors of the 7-bit mode of BitEncoding, which no fixture uses.
//
// Build and run (the jars are those of a jadx installation; any kotlin-metadata-jvm 2.x,
// kotlin-stdlib, smali-dexlib2 3.x and guava will do):
//
//   LIB=/opt/github/jadx/jadx-cli/build/install/jadx/lib
//   CP="$LIB/smali-dexlib2-3.0.10.jar:$LIB/guava-33.6.0-jre.jar:$LIB/kotlin-metadata-jvm-2.4.21.jar:$LIB/kotlin-stdlib-2.4.21.jar"
//   javac -cp "$CP" -d /tmp/kmtext KmText.java
//   java -cp "$CP:/tmp/kmtext" KmText dump fixtures/dex/kotlin-basics.dex > kotlin-basics.kmtext
//   java -Dkotlin.jvm.serialization.use8to7=true -cp "$CP:/tmp/kmtext" KmText vectors
//   java -cp "$CP:/tmp/kmtext" KmText probe tests/golden/probes.txt > tests/golden/probes.kmtext
//   java -cp "$CP:/tmp/kmtext" KmText utf8 <file of hex lines>
//
// probe reads crafted metadata, one "k|mv|d1 bytes in hex|d2 strings joined by ," per line
// (d1 is passed in BitEncoding's UTF-8 mode, so the protobuf reader sees exactly those bytes),
// and prints "probe <line>" and what readLenient decodes, or "error <exception>". utf8 prints
// the UTF-16 units of new String(bytes, UTF_8) for each line of hex.
//
// The dump of one class starts with "class <descriptor>", then the raw annotation values, the
// decoded d1 bytes in hex, and the tree, two spaces per level. Flags are printed as the raw
// integers kotlin-metadata-jvm stores. Strings are printed with escape() below.

import com.android.tools.smali.dexlib2.DexFileFactory;
import com.android.tools.smali.dexlib2.Opcodes;
import com.android.tools.smali.dexlib2.iface.Annotation;
import com.android.tools.smali.dexlib2.iface.AnnotationElement;
import com.android.tools.smali.dexlib2.iface.ClassDef;
import com.android.tools.smali.dexlib2.iface.DexFile;
import com.android.tools.smali.dexlib2.iface.value.ArrayEncodedValue;
import com.android.tools.smali.dexlib2.iface.value.EncodedValue;
import com.android.tools.smali.dexlib2.iface.value.IntEncodedValue;
import com.android.tools.smali.dexlib2.iface.value.StringEncodedValue;
import java.io.File;
import java.io.PrintStream;
import java.lang.reflect.Method;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import kotlin.metadata.KmAnnotation;
import kotlin.metadata.KmAnnotationArgument;
import kotlin.metadata.KmClass;
import kotlin.metadata.KmClassifier;
import kotlin.metadata.KmConstantValue;
import kotlin.metadata.KmConstructor;
import kotlin.metadata.KmContract;
import kotlin.metadata.KmEffect;
import kotlin.metadata.KmEffectExpression;
import kotlin.metadata.KmEnumEntry;
import kotlin.metadata.KmFlexibleTypeUpperBound;
import kotlin.metadata.KmFunction;
import kotlin.metadata.KmLambda;
import kotlin.metadata.KmPackage;
import kotlin.metadata.KmProperty;
import kotlin.metadata.KmPropertyAccessorAttributes;
import kotlin.metadata.KmType;
import kotlin.metadata.KmTypeAlias;
import kotlin.metadata.KmTypeParameter;
import kotlin.metadata.KmTypeProjection;
import kotlin.metadata.KmValueParameter;
import kotlin.metadata.KmVersionRequirement;
import kotlin.metadata.jvm.JvmAttributes;
import kotlin.metadata.jvm.JvmExtensionsKt;
import kotlin.metadata.jvm.JvmFieldSignature;
import kotlin.metadata.jvm.JvmMetadataUtil;
import kotlin.metadata.jvm.JvmMethodSignature;
import kotlin.metadata.jvm.KotlinClassMetadata;

public final class KmText {
    private static final PrintStream OUT =
            new PrintStream(new java.io.FileOutputStream(java.io.FileDescriptor.out), false, StandardCharsets.UTF_8);

    public static void main(String[] args) throws Exception {
        if (args.length >= 2 && args[0].equals("dump")) {
            for (int i = 1; i < args.length; i++) {
                dump(new File(args[i]));
            }
        } else if (args.length == 1 && args[0].equals("vectors")) {
            vectors();
        } else if (args.length == 2 && args[0].equals("probe")) {
            probe(args[1]);
        } else if (args.length == 2 && args[0].equals("utf8")) {
            utf8(args[1]);
        } else {
            System.err.println("usage: KmText dump <file.dex>... | KmText vectors | KmText probe <file> | KmText utf8 <file>");
            System.exit(2);
        }
        OUT.flush();
    }

    // ---- 7-bit BitEncoding vectors ----------------------------------------------------------

    private static void vectors() throws Exception {
        Class<?> be = Class.forName("kotlin.metadata.internal.metadata.jvm.deserialization.BitEncoding");
        Method encode = be.getMethod("encodeBytes", byte[].class);
        Method decode = be.getMethod("decodeBytes", String[].class);
        List<byte[]> inputs = new ArrayList<>();
        inputs.add(new byte[0]);
        for (int n = 1; n <= 9; n++) {
            byte[] b = new byte[n];
            for (int i = 0; i < n; i++) b[i] = (byte) (0x5A + 37 * i);
            inputs.add(b);
        }
        inputs.add(new byte[] {0, 0x7f, (byte) 0x80, (byte) 0xff, 1, 0x7e, (byte) 0xfe, 0x40});
        byte[] all = new byte[256];
        for (int i = 0; i < 256; i++) all[i] = (byte) i;
        inputs.add(all);
        for (byte[] input : inputs) {
            String[] strings = (String[]) encode.invoke(null, (Object) input);
            byte[] back = (byte[]) decode.invoke(null, (Object) strings);
            if (!java.util.Arrays.equals(back, input)) throw new AssertionError("round trip");
            OUT.print("vector " + hex(input));
            for (String s : strings) {
                OUT.print(" ");
                OUT.print(units(s));
            }
            OUT.println();
        }
        // A long input: the 7-bit encoder splits it into strings of at most 65535 MUTF-8 bytes.
        byte[] big = new byte[150_000];
        long x = 0x9E3779B97F4A7C15L;
        for (int i = 0; i < big.length; i++) {
            x ^= x << 13;
            x ^= x >>> 7;
            x ^= x << 17;
            big[i] = (byte) x;
        }
        String[] strings = (String[]) encode.invoke(null, (Object) big);
        byte[] back = (byte[]) decode.invoke(null, (Object) strings);
        if (!java.util.Arrays.equals(back, big)) throw new AssertionError("round trip");
        OUT.print("big " + big.length + " strings " + strings.length);
        for (String s : strings) OUT.print(" " + s.length());
        OUT.println();
        java.security.MessageDigest md = java.security.MessageDigest.getInstance("SHA-256");
        for (String s : strings) md.update(s.getBytes(StandardCharsets.UTF_16LE));
        OUT.println("big-sha256-utf16le " + hex(md.digest()));
    }

    // probe: lines "k|mv|d1hex|d2 strings separated by ','" (d2 may be empty); prints the dump.
    private static void probe(String file) throws Exception {
        for (String line : java.nio.file.Files.readAllLines(java.nio.file.Path.of(file))) {
            if (line.isBlank() || line.startsWith("#")) continue;
            String[] f = line.split("\\|", -1);
            int k = Integer.parseInt(f[0]);
            String[] mvs = f[1].split("\\.");
            int[] mv = new int[mvs.length];
            for (int i = 0; i < mv.length; i++) mv[i] = Integer.parseInt(mvs[i]);
            String hex = f[2];
            StringBuilder d1 = new StringBuilder("\u0000");
            for (int i = 0; i < hex.length(); i += 2) d1.append((char) Integer.parseInt(hex.substring(i, i + 2), 16));
            String[] d2 = f[3].isEmpty() ? new String[0] : f[3].split(",", -1);
            OUT.println("probe " + line);
            kotlin.Metadata m = JvmMetadataUtil.Metadata(k, mv, new String[] {d1.toString()}, d2, null, null, null);
            try {
                KotlinClassMetadata kcm = KotlinClassMetadata.readLenient(m);
                new KmText(1).metadata(kcm);
            } catch (Throwable e) {
                Throwable c = e;
                while (c.getCause() != null) c = c.getCause();
                OUT.println("  error " + c.getClass().getSimpleName());
            }
        }
    }

    // utf8: lines of hex; prints the UTF-16 units of new String(bytes, UTF_8).
    private static void utf8(String file) throws Exception {
        for (String hex : java.nio.file.Files.readAllLines(java.nio.file.Path.of(file))) {
            byte[] b = new byte[hex.length() / 2];
            for (int i = 0; i < b.length; i++) b[i] = (byte) Integer.parseInt(hex.substring(2 * i, 2 * i + 2), 16);
            OUT.println(hex + " " + units(new String(b, StandardCharsets.UTF_8)));
        }
    }

    private static String units(String s) {
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < s.length(); i++) {
            if (i > 0) sb.append(',');
            sb.append(Integer.toHexString(s.charAt(i)));
        }
        return "[" + sb + "]";
    }

    // ---- dump ---------------------------------------------------------------------------------

    private static void dump(File file) throws Exception {
        DexFile dex = DexFileFactory.loadDexFile(file, Opcodes.getDefault());
        for (ClassDef cd : dex.getClasses()) {
            Annotation meta = null;
            for (Annotation a : cd.getAnnotations()) {
                if (a.getType().equals("Lkotlin/Metadata;")) meta = a;
            }
            if (meta == null) continue;
            Integer k = null;
            int[] mv = null;
            String[] d1 = null;
            String[] d2 = null;
            String xs = null;
            String pn = null;
            Integer xi = null;
            for (AnnotationElement e : meta.getElements()) {
                EncodedValue v = e.getValue();
                switch (e.getName()) {
                    case "k" -> k = ((IntEncodedValue) v).getValue();
                    case "mv" -> mv = ints(v);
                    case "d1" -> d1 = strings(v);
                    case "d2" -> d2 = strings(v);
                    case "xs" -> xs = ((StringEncodedValue) v).getValue();
                    case "pn" -> pn = ((StringEncodedValue) v).getValue();
                    case "xi" -> xi = ((IntEncodedValue) v).getValue();
                    default -> { }
                }
            }
            OUT.println("class " + escape(cd.getType()));
            OUT.println("  k " + (k == null ? "-" : k) + " mv " + (mv == null ? "-" : join(mv)) + " xi "
                    + (xi == null ? "-" : xi) + " xs " + (xs == null ? "-" : escape(xs)) + " pn "
                    + (pn == null ? "-" : escape(pn)));
            int kind = k == null ? 1 : k;
            if (d1 != null && d1.length > 0 && kind != 4) {
                try {
                    Class<?> be = Class.forName("kotlin.metadata.internal.metadata.jvm.deserialization.BitEncoding");
                    byte[] bytes = (byte[]) be.getMethod("decodeBytes", String[].class).invoke(null, (Object) d1);
                    OUT.println("  d1 " + hex(bytes));
                } catch (java.lang.reflect.InvocationTargetException e) {
                    OUT.println("  d1 error");
                }
            }
            kotlin.Metadata m = JvmMetadataUtil.Metadata(k, mv, d1, d2, xs, pn, xi);
            KotlinClassMetadata kcm;
            try {
                kcm = KotlinClassMetadata.readStrict(m);
            } catch (Exception e) {
                OUT.println("  error strict");
                try {
                    kcm = KotlinClassMetadata.readLenient(m);
                    OUT.println("  lenient");
                } catch (Exception e2) {
                    OUT.println("  error lenient");
                    continue;
                }
            }
            new KmText(1).metadata(kcm);
        }
    }

    private static int[] ints(EncodedValue v) {
        List<? extends EncodedValue> list = ((ArrayEncodedValue) v).getValue();
        int[] out = new int[list.size()];
        for (int i = 0; i < out.length; i++) out[i] = ((IntEncodedValue) list.get(i)).getValue();
        return out;
    }

    private static String[] strings(EncodedValue v) {
        List<? extends EncodedValue> list = ((ArrayEncodedValue) v).getValue();
        String[] out = new String[list.size()];
        for (int i = 0; i < out.length; i++) out[i] = ((StringEncodedValue) list.get(i)).getValue();
        return out;
    }

    private static String join(int[] a) {
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < a.length; i++) {
            if (i > 0) sb.append('.');
            sb.append(a[i]);
        }
        return sb.toString();
    }

    private static String hex(byte[] b) {
        StringBuilder sb = new StringBuilder(b.length * 2);
        for (byte x : b) sb.append(String.format("%02x", x & 0xff));
        return sb.toString();
    }

    /** A quoted string with every UTF-16 unit outside printable ASCII as \\uXXXX. */
    static String escape(String s) {
        if (s == null) return "null";
        StringBuilder sb = new StringBuilder("\"");
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            if (c == '"' || c == '\\') {
                sb.append('\\').append(c);
            } else if (c >= 0x20 && c < 0x7f) {
                sb.append(c);
            } else {
                sb.append(String.format("\\u%04x", (int) c));
            }
        }
        return sb.append('"').toString();
    }

    private final int depth;

    private KmText(int depth) {
        this.depth = depth;
    }

    private KmText in() {
        return new KmText(depth + 1);
    }

    private void line(String s) {
        OUT.println("  ".repeat(depth) + s);
    }

    private void metadata(KotlinClassMetadata kcm) {
        line("version " + kcm.getVersion() + " flags " + kcm.getFlags());
        if (kcm instanceof KotlinClassMetadata.Class c) {
            line("Class");
            in().klass(c.getKmClass());
        } else if (kcm instanceof KotlinClassMetadata.FileFacade f) {
            line("FileFacade");
            in().pkg(f.getKmPackage());
        } else if (kcm instanceof KotlinClassMetadata.SyntheticClass s) {
            KmLambda l = s.getKmLambda();
            line(l == null ? "SyntheticClass" : "SyntheticClass lambda");
            if (l != null) in().function(l.getFunction());
        } else if (kcm instanceof KotlinClassMetadata.MultiFileClassFacade f) {
            line("MultiFileClassFacade");
            for (String p : f.getPartClassNames()) in().line("part " + escape(p));
        } else if (kcm instanceof KotlinClassMetadata.MultiFileClassPart p) {
            line("MultiFileClassPart facade " + escape(p.getFacadeClassName()));
            in().pkg(p.getKmPackage());
        } else {
            line("Unknown");
        }
    }

    private void klass(KmClass c) {
        line("name " + escape(c.getName()) + " flags " + c.getFlags$org_jetbrains_kotlin_kotlin_metadata());
        for (KmTypeParameter tp : c.getTypeParameters()) typeParameter(tp);
        for (KmType t : c.getSupertypes()) line("supertype " + type(t));
        for (KmConstructor k : c.getConstructors()) constructor(k);
        for (KmFunction f : c.getFunctions()) function(f);
        for (KmProperty p : c.getProperties()) property("property", p);
        for (KmTypeAlias a : c.getTypeAliases()) typeAlias(a);
        if (c.getCompanionObject() != null) line("companion " + escape(c.getCompanionObject()));
        for (String n : c.getNestedClasses()) line("nested " + escape(n));
        for (KmEnumEntry e : c.getKmEnumEntries()) {
            line("enumEntry " + escape(e.getName()));
            in().annotations("annotation", e.getAnnotations());
        }
        for (String n : c.getSealedSubclasses()) line("sealedSubclass " + escape(n));
        if (c.getInlineClassUnderlyingPropertyName() != null)
            line("inlineClassUnderlyingPropertyName " + escape(c.getInlineClassUnderlyingPropertyName()));
        if (c.getInlineClassUnderlyingType() != null)
            line("inlineClassUnderlyingType " + type(c.getInlineClassUnderlyingType()));
        @SuppressWarnings("deprecation")
        List<KmType> ctx = c.getContextReceiverTypes();
        for (KmType t : ctx) line("contextReceiverType " + type(t));
        versionRequirements(c.getVersionRequirements());
        pluginData(c.getCompilerPluginMetadata());
        annotations("annotation", c.getAnnotations());
        line("moduleName " + escape(JvmExtensionsKt.getModuleName(c)));
        if (JvmExtensionsKt.getAnonymousObjectOriginName(c) != null)
            line("anonymousObjectOriginName " + escape(JvmExtensionsKt.getAnonymousObjectOriginName(c)));
        for (KmProperty p : JvmExtensionsKt.getLocalDelegatedProperties(c)) property("localDelegatedProperty", p);
        line("jvmFlags " + ((JvmAttributes.getHasMethodBodiesInInterface(c) ? 1 : 0)
                | (JvmAttributes.isCompiledInCompatibilityMode(c) ? 2 : 0)));
    }

    private void pkg(KmPackage p) {
        for (KmFunction f : p.getFunctions()) function(f);
        for (KmProperty q : p.getProperties()) property("property", q);
        for (KmTypeAlias a : p.getTypeAliases()) typeAlias(a);
        line("moduleName " + escape(JvmExtensionsKt.getModuleName(p)));
        for (KmProperty q : JvmExtensionsKt.getLocalDelegatedProperties(p)) property("localDelegatedProperty", q);
    }

    private void constructor(KmConstructor k) {
        line("constructor flags " + k.getFlags$org_jetbrains_kotlin_kotlin_metadata() + " signature "
                + method(JvmExtensionsKt.getSignature(k)));
        KmText in = in();
        for (KmValueParameter p : k.getValueParameters()) in.valueParameter("valueParameter", p);
        in.versionRequirements(k.getVersionRequirements());
        in.pluginData(k.getCompilerPluginMetadata());
        in.annotations("annotation", k.getAnnotations());
    }

    @SuppressWarnings("deprecation")
    private void function(KmFunction f) {
        line("function " + escape(f.getName()) + " flags " + f.getFlags$org_jetbrains_kotlin_kotlin_metadata()
                + " signature " + method(JvmExtensionsKt.getSignature(f)));
        KmText in = in();
        for (KmTypeParameter tp : f.getTypeParameters()) in.typeParameter(tp);
        if (f.getReceiverParameterType() != null) in.line("receiver " + type(f.getReceiverParameterType()));
        for (KmValueParameter p : f.getContextParameters()) in.valueParameter("contextParameter", p);
        for (KmValueParameter p : f.getValueParameters()) in.valueParameter("valueParameter", p);
        in.line("returnType " + type(f.getReturnType()));
        KmContract contract = f.getContract();
        if (contract != null) {
            in.line("contract");
            for (KmEffect e : contract.getEffects()) in.in().effect(e);
        }
        if (JvmExtensionsKt.getLambdaClassOriginName(f) != null)
            in.line("lambdaClassOriginName " + escape(JvmExtensionsKt.getLambdaClassOriginName(f)));
        in.versionRequirements(f.getVersionRequirements());
        in.pluginData(f.getCompilerPluginMetadata());
        in.annotations("annotation", f.getAnnotations());
        in.annotations("extensionReceiverAnnotation", f.getExtensionReceiverParameterAnnotations());
    }

    private void property(String label, KmProperty p) {
        line(label + " " + escape(p.getName()) + " flags " + p.getFlags$org_jetbrains_kotlin_kotlin_metadata());
        KmText in = in();
        in.accessor("getter", p.getGetter());
        if (p.getSetter() != null) in.accessor("setter", p.getSetter());
        for (KmTypeParameter tp : p.getTypeParameters()) in.typeParameter(tp);
        if (p.getReceiverParameterType() != null) in.line("receiver " + type(p.getReceiverParameterType()));
        for (KmValueParameter q : p.getContextParameters()) in.valueParameter("contextParameter", q);
        if (p.getSetterParameter() != null) in.valueParameter("setterParameter", p.getSetterParameter());
        in.line("returnType " + type(p.getReturnType()));
        in.line("fieldSignature " + field(JvmExtensionsKt.getFieldSignature(p)));
        in.line("getterSignature " + method(JvmExtensionsKt.getGetterSignature(p)));
        in.line("setterSignature " + method(JvmExtensionsKt.getSetterSignature(p)));
        in.line("syntheticMethodForAnnotations " + method(JvmExtensionsKt.getSyntheticMethodForAnnotations(p)));
        in.line("syntheticMethodForDelegate " + method(JvmExtensionsKt.getSyntheticMethodForDelegate(p)));
        in.line("jvmFlags " + (JvmAttributes.isMovedFromInterfaceCompanion(p) ? 1 : 0));
        in.versionRequirements(p.getVersionRequirements());
        in.pluginData(p.getCompilerPluginMetadata());
        in.annotations("annotation", p.getAnnotations());
        in.annotations("backingFieldAnnotation", p.getBackingFieldAnnotations());
        in.annotations("delegateFieldAnnotation", p.getDelegateFieldAnnotations());
        in.annotations("extensionReceiverAnnotation", p.getExtensionReceiverParameterAnnotations());
    }

    private void accessor(String label, KmPropertyAccessorAttributes a) {
        line(label + " flags " + a.getFlags$org_jetbrains_kotlin_kotlin_metadata());
        in().annotations("annotation", a.getAnnotations());
    }

    private void typeAlias(KmTypeAlias a) {
        line("typeAlias " + escape(a.getName()) + " flags " + a.getFlags$org_jetbrains_kotlin_kotlin_metadata());
        KmText in = in();
        for (KmTypeParameter tp : a.getTypeParameters()) in.typeParameter(tp);
        in.line("underlyingType " + type(a.getUnderlyingType()));
        in.line("expandedType " + type(a.getExpandedType()));
        in.annotations("annotation", a.getAnnotations());
        in.versionRequirements(a.getVersionRequirements());
        in.pluginData(a.getCompilerPluginMetadata());
    }

    private void valueParameter(String label, KmValueParameter p) {
        line(label + " " + escape(p.getName()) + " flags " + p.getFlags$org_jetbrains_kotlin_kotlin_metadata()
                + " type " + type(p.getType()));
        KmText in = in();
        if (p.getVarargElementType() != null) in.line("varargElementType " + type(p.getVarargElementType()));
        if (p.getAnnotationParameterDefaultValue() != null)
            in.line("default " + argument(p.getAnnotationParameterDefaultValue()));
        in.annotations("annotation", p.getAnnotations());
    }

    private void typeParameter(KmTypeParameter tp) {
        line("typeParameter " + escape(tp.getName()) + " id " + tp.getId() + " flags "
                + tp.getFlags$org_jetbrains_kotlin_kotlin_metadata() + " variance " + tp.getVariance());
        KmText in = in();
        for (KmType t : tp.getUpperBounds()) in.line("upperBound " + type(t));
        in.annotations("annotation", JvmExtensionsKt.getAnnotations(tp));
    }

    private void versionRequirements(List<KmVersionRequirement> list) {
        for (KmVersionRequirement v : list) {
            line("versionRequirement " + v.getVersion() + " kind " + v.getKind() + " level " + v.getLevel()
                    + " errorCode " + (v.getErrorCode() == null ? "-" : v.getErrorCode()) + " message "
                    + (v.getMessage() == null ? "-" : escape(v.getMessage())));
        }
    }

    private void pluginData(Map<String, byte[]> map) {
        for (Map.Entry<String, byte[]> e : map.entrySet()) {
            line("compilerPluginData " + escape(e.getKey()) + " " + hex(e.getValue()));
        }
    }

    private void annotations(String label, List<KmAnnotation> list) {
        for (KmAnnotation a : list) line(label + " " + annotation(a));
    }

    private void effect(KmEffect e) {
        line("effect " + e.getType() + " kind " + (e.getInvocationKind() == null ? "-" : e.getInvocationKind()));
        KmText in = in();
        for (KmEffectExpression x : e.getConstructorArguments()) in.expression("argument", x);
        if (e.getConclusion() != null) in.expression("conclusion", e.getConclusion());
    }

    private void expression(String label, KmEffectExpression x) {
        KmConstantValue cv = x.getConstantValue();
        line(label + " flags " + x.getFlags$org_jetbrains_kotlin_kotlin_metadata() + " parameterIndex "
                + (x.getParameterIndex() == null ? "-" : x.getParameterIndex()) + " constant "
                + (cv == null ? "-" : String.valueOf(cv.getValue())) + " isInstanceType "
                + (x.isInstanceType() == null ? "-" : type(x.isInstanceType())));
        KmText in = in();
        for (KmEffectExpression y : x.getAndArguments()) in.expression("and", y);
        for (KmEffectExpression y : x.getOrArguments()) in.expression("or", y);
    }

    // ---- one-line forms -------------------------------------------------------------------------

    static String method(JvmMethodSignature s) {
        return s == null ? "-" : escape(s.getName()) + escape(s.getDescriptor());
    }

    static String field(JvmFieldSignature s) {
        return s == null ? "-" : escape(s.getName()) + ":" + escape(s.getDescriptor());
    }

    static String type(KmType t) {
        StringBuilder sb = new StringBuilder("(");
        sb.append(t.getFlags$org_jetbrains_kotlin_kotlin_metadata()).append(' ');
        KmClassifier c = t.getClassifier();
        if (c instanceof KmClassifier.Class k) {
            sb.append("class ").append(escape(k.getName()));
        } else if (c instanceof KmClassifier.TypeAlias a) {
            sb.append("alias ").append(escape(a.getName()));
        } else if (c instanceof KmClassifier.TypeParameter p) {
            sb.append("param ").append(p.getId());
        }
        if (!t.getArguments().isEmpty()) {
            sb.append(" <");
            boolean first = true;
            for (KmTypeProjection p : t.getArguments()) {
                if (!first) sb.append(", ");
                first = false;
                if (p.getVariance() == null) {
                    sb.append('*');
                } else {
                    sb.append(p.getVariance()).append(' ').append(type(p.getType()));
                }
            }
            sb.append('>');
        }
        if (t.getOuterType() != null) sb.append(" outer ").append(type(t.getOuterType()));
        if (t.getAbbreviatedType() != null) sb.append(" abbreviated ").append(type(t.getAbbreviatedType()));
        KmFlexibleTypeUpperBound u = t.getFlexibleTypeUpperBound();
        if (u != null) {
            sb.append(" upper ").append(type(u.getType())).append(' ')
                    .append(u.getTypeFlexibilityId() == null ? "-" : escape(u.getTypeFlexibilityId()));
        }
        if (JvmExtensionsKt.isRaw(t)) sb.append(" raw");
        for (KmAnnotation a : JvmExtensionsKt.getAnnotations(t)) sb.append(" @").append(annotation(a));
        return sb.append(')').toString();
    }

    static String annotation(KmAnnotation a) {
        StringBuilder sb = new StringBuilder(escape(a.getClassName())).append('(');
        boolean first = true;
        for (Map.Entry<String, KmAnnotationArgument> e : a.getArguments().entrySet()) {
            if (!first) sb.append(", ");
            first = false;
            sb.append(escape(e.getKey())).append('=').append(argument(e.getValue()));
        }
        return sb.append(')').toString();
    }

    static String argument(KmAnnotationArgument v) {
        if (v instanceof KmAnnotationArgument.FloatValue f) {
            return "Float(" + Integer.toHexString(Float.floatToRawIntBits(f.getValue())) + ")";
        }
        if (v instanceof KmAnnotationArgument.DoubleValue d) {
            return "Double(" + Long.toHexString(Double.doubleToRawLongBits(d.getValue())) + ")";
        }
        if (v instanceof KmAnnotationArgument.StringValue s) return "String(" + escape(s.getValue()) + ")";
        if (v instanceof KmAnnotationArgument.CharValue c) return "Char(" + Integer.toHexString(c.getValue()) + ")";
        if (v instanceof KmAnnotationArgument.LiteralValue<?> l) {
            String name = v.getClass().getSimpleName().replace("Value", "");
            return name + "(" + l.getValue() + ")";
        }
        if (v instanceof KmAnnotationArgument.KClassValue k) return "KClass(" + escape(k.getClassName()) + ")";
        if (v instanceof KmAnnotationArgument.ArrayKClassValue k)
            return "ArrayKClass(" + escape(k.getClassName()) + ", " + k.getArrayDimensionCount() + ")";
        if (v instanceof KmAnnotationArgument.EnumValue e)
            return "Enum(" + escape(e.getEnumClassName()) + ", " + escape(e.getEnumEntryName()) + ")";
        if (v instanceof KmAnnotationArgument.AnnotationValue a) return "Annotation(" + annotation(a.getAnnotation()) + ")";
        if (v instanceof KmAnnotationArgument.ArrayValue a) {
            StringBuilder sb = new StringBuilder("Array[");
            boolean first = true;
            for (KmAnnotationArgument x : a.getElements()) {
                if (!first) sb.append(", ");
                first = false;
                sb.append(argument(x));
            }
            return sb.append(']').toString();
        }
        return "?" + v;
    }
}
