// kmdump: the Kotlin metadata oracle of dex-rs. For every class of a DEX file,
// a DEX 041 container or a ZIP archive that carries a kotlin.Metadata
// annotation, it reads the annotation's elements with dexlib2, decodes them
// with kotlin-metadata-jvm and prints what the library decoded as one JSON
// object keyed by class descriptor. The format is specified in README.md; keep
// the two in step. dexrs-kotlin compares its own decoder with these files.
//
// Usage:
//
//     java -cp build:<jars> KmDump [-o file] [-q] path
//     java -cp build:<jars> KmDump --self-test

import com.android.tools.smali.dexlib2.AnnotationVisibility;
import com.android.tools.smali.dexlib2.dexbacked.DexBackedClassDef;
import com.android.tools.smali.dexlib2.dexbacked.DexBackedDexFile;
import com.android.tools.smali.dexlib2.iface.Annotation;
import com.android.tools.smali.dexlib2.iface.AnnotationElement;
import com.android.tools.smali.dexlib2.iface.value.ArrayEncodedValue;
import com.android.tools.smali.dexlib2.iface.value.EncodedValue;
import com.android.tools.smali.dexlib2.iface.value.IntEncodedValue;
import com.android.tools.smali.dexlib2.iface.value.StringEncodedValue;
import com.android.tools.smali.dexlib2.immutable.ImmutableAnnotation;
import com.android.tools.smali.dexlib2.immutable.ImmutableAnnotationElement;
import com.android.tools.smali.dexlib2.immutable.value.ImmutableArrayEncodedValue;
import com.android.tools.smali.dexlib2.immutable.value.ImmutableIntEncodedValue;
import com.android.tools.smali.dexlib2.immutable.value.ImmutableStringEncodedValue;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.AccessDeniedException;
import java.nio.file.FileSystemException;
import java.nio.file.Files;
import java.nio.file.NoSuchFileException;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Comparator;
import java.util.Enumeration;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Set;
import java.util.TreeMap;
import java.util.function.Function;
import java.util.zip.ZipEntry;
import java.util.zip.ZipException;
import java.util.zip.ZipFile;
import kotlin.Metadata;
import kotlin.metadata.Attributes;
import kotlin.metadata.ClassKind;
import kotlin.metadata.KmAnnotation;
import kotlin.metadata.KmAnnotationArgument;
import kotlin.metadata.KmClass;
import kotlin.metadata.KmClassifier;
import kotlin.metadata.KmConstructor;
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
import kotlin.metadata.KmVariance;
import kotlin.metadata.MemberKind;
import kotlin.metadata.Modality;
import kotlin.metadata.Visibility;
import kotlin.metadata.jvm.JvmAttributes;
import kotlin.metadata.jvm.JvmExtensionsKt;
import kotlin.metadata.jvm.JvmFieldSignature;
import kotlin.metadata.jvm.JvmMetadataUtil;
import kotlin.metadata.jvm.JvmMetadataVersion;
import kotlin.metadata.jvm.JvmMethodSignature;
import kotlin.metadata.jvm.KotlinClassMetadata;

/**
 * Prints the Kotlin metadata of the classes of a DEX file, DEX 041 container
 * or ZIP archive as kotlin-metadata-jvm decodes it, in the JSON format of
 * README.md.
 */
public final class KmDump {
    private KmDump() {}

    /** The descriptor of the annotation that carries Kotlin metadata. */
    static final String METADATA = "Lkotlin/Metadata;";

    /** The first bytes of every DEX file. */
    static final byte[] DEX_MAGIC = {'d', 'e', 'x', '\n'};

    /** The size of a header before version 041. */
    static final int HEADER_SIZE = 0x70;

    /** The size of a version 041 header, which holds container_size and header_offset. */
    static final int HEADER_SIZE_V041 = 0x78;

    /** The endian_tag of a little-endian file, the only one ART and dex-rs read. */
    static final long ENDIAN_CONSTANT = 0x12345678L;

    /** The versions dexrs_format::Version reads. */
    static final Set<String> VERSIONS = Set.of("035", "037", "038", "039", "040", "041");

    /** The default limits of dexrs-container (ZipLimits::DEFAULT) for the DEX entries of an archive. */
    static final long MAX_ENTRY_SIZE = 512L << 20;

    static final long MAX_RATIO = 100;
    static final long RATIO_FLOOR = 1L << 20;
    static final long MAX_TOTAL_SIZE = 4L << 30;

    /** The most types kmdump writes for one class, the bound of dexrs_kotlin::MAX_TYPES. */
    static final int MAX_TYPES = 1 << 18;

    /** The most characters the JSON of one class's entry may hold, written on its own. */
    static final long MAX_ENTRY_CHARS = 1L << 22;

    /** Exit status of a usage error. */
    static final int USAGE = 2;

    /** An input that cannot be read in full; the message names the part. */
    static final class InputException extends Exception {
        private static final long serialVersionUID = 1L;

        InputException(String message) {
            super(message);
        }

        InputException(String message, Throwable cause) {
            super(message, cause);
        }
    }

    /**
     * Runs the tool and exits with its status: 0 on success, 1 when the input
     * cannot be read or the output cannot be written, 2 for a usage error.
     */
    public static void main(String[] args) {
        System.exit(run(args));
    }

    static int usage(String problem) {
        if (problem != null) {
            System.err.println("kmdump: " + problem);
        }
        System.err.println("usage: KmDump [-o file] [-q] path");
        System.err.println("       KmDump --self-test");
        return USAGE;
    }

    static int run(String[] args) {
        if (args.length == 1 && args[0].equals("--self-test")) {
            return SelfTest.run();
        }
        String out = null;
        boolean quiet = false;
        int i = 0;
        for (; i < args.length; i++) {
            String a = args[i];
            if (a.equals("--")) {
                i++;
                break;
            } else if (a.equals("-q")) {
                quiet = true;
            } else if (a.equals("-o")) {
                if (i + 1 >= args.length) {
                    return usage("-o needs a file name");
                }
                out = args[++i];
            } else if (a.startsWith("-") && a.length() > 1) {
                return usage("unknown flag " + a);
            } else {
                break;
            }
        }
        if (args.length - i != 1) {
            return usage(null);
        }
        String path = args[i];
        long start = System.nanoTime();
        Dump dump;
        byte[] json;
        try {
            dump = Dump.of(Path.of(path));
            json = Json.write(dump.classes).getBytes(StandardCharsets.US_ASCII);
        } catch (InputException e) {
            System.err.println("kmdump: " + path + ": " + e.getMessage());
            return 1;
        } catch (IOException e) {
            System.err.println("kmdump: " + path + ": " + reason(e));
            return 1;
        } catch (OutOfMemoryError e) {
            // Outside a class's metadata: dexlib2 reading the input, or the
            // whole output not fitting the heap.
            System.err.println("kmdump: " + path + ": out of memory: " + e.getMessage());
            return 1;
        }
        if (!write(out, json)) {
            return 1;
        }
        if (!quiet) {
            System.err.printf(
                    "kmdump: %d dex files, %d classes, %d duplicate definitions skipped, %d with"
                            + " metadata (%d read leniently, %d undecodable) in %d ms%n",
                    dump.dexFiles, dump.scanned, dump.duplicates, dump.classes.size(),
                    dump.lenient, dump.failed, (System.nanoTime() - start) / 1_000_000);
        }
        return 0;
    }

    /**
     * Writes the JSON to the file out, or to standard output when out is null.
     * A file that cannot be written in full, its closing included, is removed
     * rather than left behind as if it were complete.
     */
    static boolean write(String out, byte[] json) {
        if (out == null) {
            System.out.write(json, 0, json.length);
            System.out.flush();
            if (System.out.checkError()) {
                System.err.println("kmdump: cannot write to standard output");
                return false;
            }
            return true;
        }
        Path p = Path.of(out);
        OutputStream file;
        try {
            file = Files.newOutputStream(p);
        } catch (IOException e) {
            // Nothing was opened, so nothing is removed: out may name a directory.
            System.err.println("kmdump: " + out + ": " + reason(e));
            return false;
        }
        try (file) {
            file.write(json);
        } catch (IOException e) {
            System.err.println("kmdump: " + out + ": " + reason(e));
            try {
                Files.deleteIfExists(p);
            } catch (IOException again) {
                System.err.println("kmdump: cannot remove " + out + ": " + reason(again));
            }
            return false;
        }
        return true;
    }

    /** Why an I/O operation failed, without the path, which the caller names. */
    static String reason(IOException e) {
        if (e instanceof NoSuchFileException) {
            return "no such file or directory";
        } else if (e instanceof AccessDeniedException) {
            return "permission denied";
        } else if (e instanceof FileSystemException f && f.getReason() != null) {
            return f.getReason();
        }
        return e.getMessage() == null ? e.getClass().getName() : e.getMessage();
    }

    // ---------------------------------------------------------------------
    // Input

    /** One logical DEX file of the input and the label it is reported under. */
    record Section(String label, DexBackedDexFile dex) {}

    /**
     * A logical DEX file opened over the whole buffer at its header offset, as
     * dexlib2's ZipDexContainer opens the files of a DEX 041 container: their
     * offsets are relative to the start of the container.
     */
    static final class SectionDexFile extends DexBackedDexFile {
        SectionDexFile(byte[] data, int headerOffset) {
            // No opcodes: dexlib2 picks those of the file's version.
            super(null, data, 0, true, headerOffset);
        }
    }

    /** Reads the logical DEX files of path in load order. */
    static List<Section> load(Path path) throws IOException, InputException {
        byte[] data = Files.readAllBytes(path);
        Path fileName = path.getFileName();
        String name = fileName == null ? path.toString() : fileName.toString();
        if (startsWith(data, 0, DEX_MAGIC)) {
            return sections(name, data);
        }
        ZipFile zip;
        try {
            zip = new ZipFile(path.toFile());
        } catch (ZipException e) {
            throw new InputException("neither a DEX file nor a ZIP archive: " + e.getMessage(), e);
        }
        try (zip) {
            List<String> names = new ArrayList<>();
            for (Enumeration<? extends ZipEntry> en = zip.entries(); en.hasMoreElements(); ) {
                names.add(en.nextElement().getName());
            }
            List<ZipEntry> entries = new ArrayList<>();
            for (String entry : dexEntries(names)) {
                ZipEntry e = zip.getEntry(entry);
                if (e == null) {
                    throw new InputException(entry + ": the entry cannot be found by its name");
                }
                entries.add(e);
            }
            checkLimits(entries);
            List<Section> out = new ArrayList<>();
            long total = 0;
            for (ZipEntry e : entries) {
                byte[] bytes = readEntry(zip, e);
                total += bytes.length;
                if (total > MAX_TOTAL_SIZE) {
                    throw new InputException(String.format(
                            "%s: the DEX entries hold more than %d bytes together", e.getName(), MAX_TOTAL_SIZE));
                }
                out.addAll(sections(e.getName(), bytes));
            }
            return out;
        }
    }

    /**
     * Applies dexrs-container's default ZipLimits to the chosen DEX entries,
     * from the sizes the central directory declares, before any of them is
     * read: an entry holds at most MAX_ENTRY_SIZE bytes; a deflated entry of
     * more than RATIO_FLOOR bytes inflates at most MAX_RATIO times; the
     * deflated entries together inflate to at most RATIO_FLOOR plus MAX_RATIO
     * times their compressed sizes; and all of them hold at most
     * MAX_TOTAL_SIZE bytes. ZipFile does not say where an entry's data lies,
     * so bytes that several entries share count once per entry here, where
     * dexrs-container counts them once. A size the archive does not declare
     * (-1) is held by readEntry instead.
     */
    static void checkLimits(List<ZipEntry> entries) throws InputException {
        long total = 0;
        long inflated = 0;
        long packed = 0;
        for (ZipEntry e : entries) {
            long size = e.getSize();
            long compressed = e.getCompressedSize();
            if (size > MAX_ENTRY_SIZE) {
                throw new InputException(String.format(
                        "%s: %d bytes, more than the %d an entry may hold", e.getName(), size, MAX_ENTRY_SIZE));
            }
            if (size < 0) {
                continue;
            }
            if (e.getMethod() == ZipEntry.DEFLATED && compressed >= 0) {
                if (size > RATIO_FLOOR && compressed <= Long.MAX_VALUE / MAX_RATIO && size > compressed * MAX_RATIO) {
                    throw new InputException(String.format(
                            "%s: %d compressed bytes inflate to %d, more than %d times as many",
                            e.getName(), compressed, size, MAX_RATIO));
                }
                inflated += size;
                packed = compressed > Long.MAX_VALUE - packed ? Long.MAX_VALUE : packed + compressed;
            }
            total += size;
            if (total > MAX_TOTAL_SIZE) {
                throw new InputException(String.format(
                        "%s: the DEX entries hold more than %d bytes together", e.getName(), MAX_TOTAL_SIZE));
            }
        }
        if (packed < MAX_TOTAL_SIZE / MAX_RATIO && inflated > RATIO_FLOOR + packed * MAX_RATIO) {
            throw new InputException(String.format(
                    "the deflated DEX entries inflate to %d bytes from %d compressed bytes, more than %d plus %d"
                            + " times as many",
                    inflated, packed, RATIO_FLOOR, MAX_RATIO));
        }
    }

    /**
     * Reads an entry that checkLimits accepted, at most one byte past its
     * declared size (MAX_ENTRY_SIZE when it declares none), so an entry whose
     * data holds more cannot make kmdump allocate more; such an entry, and one
     * whose data holds less than it declares, is an error.
     */
    static byte[] readEntry(ZipFile zip, ZipEntry e) throws InputException {
        long declared = e.getSize();
        int limit = (int) (declared >= 0 ? declared : MAX_ENTRY_SIZE);
        try (InputStream in = zip.getInputStream(e)) {
            byte[] bytes = in.readNBytes(limit);
            if (in.read() >= 0) {
                throw new InputException(String.format(
                        "%s: the data holds more than the %d bytes %s", e.getName(), limit,
                        declared >= 0 ? "the entry declares" : "an entry may hold"));
            }
            if (declared >= 0 && bytes.length != declared) {
                throw new InputException(String.format(
                        "%s: the data holds %d bytes, the entry declares %d", e.getName(), bytes.length, declared));
            }
            return bytes;
        } catch (IOException ex) {
            throw new InputException(e.getName() + ": " + ex.getMessage(), ex);
        }
    }

    /**
     * The position of a multidex entry name in load order: classes.dex is 1,
     * classesN.dex is N for N of 2 or more written without a leading zero that
     * fits in 32 bits, and any other name is no multidex entry (-1). This
     * mirrors classes_dex_number in dexrs-container and tools/refdump.
     */
    static long classesDexNumber(String name) {
        if (!name.startsWith("classes") || !name.endsWith(".dex")) {
            return -1;
        }
        String digits = name.substring("classes".length(), name.length() - ".dex".length());
        if (digits.isEmpty()) {
            return 1;
        }
        if (digits.charAt(0) == '0') {
            return -1;
        }
        long n = 0;
        for (int i = 0; i < digits.length(); i++) {
            char c = digits.charAt(i);
            if (c < '0' || c > '9') {
                return -1;
            }
            n = n * 10 + (c - '0');
            if (n > 0xFFFF_FFFFL) {
                return -1;
            }
        }
        return n >= 2 ? n : -1;
    }

    /**
     * Selects the DEX entries among an archive's entry names in load order, as
     * Artifact::dex_entries in dexrs-container and tools/refdump do: the
     * top-level multidex entries in numeric order, or, when there are none,
     * the multidex entries of subdirectories ordered by directory (byte by
     * byte, with its trailing slash) and then number. Two entries with one
     * name are an error.
     */
    static List<String> dexEntries(List<String> names) throws InputException {
        record Candidate(String dir, long number, String name) {}
        List<Candidate> top = new ArrayList<>();
        List<Candidate> nested = new ArrayList<>();
        for (String n : names) {
            if (n.endsWith("/")) {
                continue;
            }
            int slash = n.lastIndexOf('/');
            String dir = n.substring(0, slash + 1);
            long number = classesDexNumber(n.substring(slash + 1));
            if (number < 0) {
                continue;
            }
            (dir.isEmpty() ? top : nested).add(new Candidate(dir, number, n));
        }
        List<Candidate> chosen = top.isEmpty() ? nested : top;
        chosen.sort(Comparator.comparing(Candidate::dir, KmDump::compareUtf8)
                .thenComparingLong(Candidate::number));
        List<String> out = new ArrayList<>();
        for (int i = 0; i < chosen.size(); i++) {
            Candidate c = chosen.get(i);
            if (i > 0 && chosen.get(i - 1).dir().equals(c.dir())
                    && chosen.get(i - 1).number() == c.number()) {
                throw new InputException(c.name() + ": duplicate entry");
            }
            out.add(c.name());
        }
        return out;
    }

    /** Compares two strings by their UTF-8 bytes, as Go and Rust compare strings. */
    static int compareUtf8(String a, String b) {
        return Arrays.compareUnsigned(a.getBytes(StandardCharsets.UTF_8), b.getBytes(StandardCharsets.UTF_8));
    }

    /** Opens every logical DEX file of data, the bytes of a DEX file or a DEX 041 container named name. */
    static List<Section> sections(String name, byte[] data) throws InputException {
        int[] offsets = sectionOffsets(name, data);
        List<Section> out = new ArrayList<>();
        for (int i = 0; i < offsets.length; i++) {
            String label = offsets.length > 1 ? name + "#" + i : name;
            try {
                out.add(new Section(label, new SectionDexFile(data, offsets[i])));
            } catch (RuntimeException e) {
                throw new InputException(label + ": " + e.getMessage(), e);
            }
        }
        return out;
    }

    /** The header fields that the walk over the logical files needs. */
    record HeaderFields(boolean container, long fileSize, long containerSize) {}

    /**
     * Checks the header at off as dexrs_format::Header::parse does: the magic
     * with one of the versions 035 and 037 to 041; the whole header inside
     * data; header_size 0x70, or 0x78 for version 041; endian_tag 0x12345678;
     * a file_size from header_size up to the bytes from off to the end of
     * data; and for version 041 a header_offset equal to off and a
     * container_size within data that holds the logical file. A header of an
     * earlier version is accepted only at offset 0.
     */
    static HeaderFields header(String name, byte[] data, int off) throws InputException {
        String at = name + ": the header at offset " + off;
        if (off < 0 || data.length - off < 8) {
            throw new InputException(at + " is truncated");
        }
        if (!startsWith(data, off, DEX_MAGIC) || data[off + 7] != 0 || !isDigit(data[off + 4])
                || !isDigit(data[off + 5]) || !isDigit(data[off + 6])) {
            throw new InputException(at + " has no DEX magic");
        }
        String version = new String(data, off + 4, 3, StandardCharsets.US_ASCII);
        if (!VERSIONS.contains(version)) {
            throw new InputException(at + " has the unsupported DEX version " + version);
        }
        int size = version.equals("041") ? HEADER_SIZE_V041 : HEADER_SIZE;
        if (data.length - off < size) {
            throw new InputException(String.format("%s is truncated: %d bytes, version %s needs %d",
                    at, data.length - off, version, size));
        }
        long fileSize = u32(data, off + 0x20);
        long headerSize = u32(data, off + 0x24);
        long endian = u32(data, off + 0x28);
        if (headerSize != size) {
            throw new InputException(String.format("%s has header_size 0x%x, expected 0x%x", at, headerSize, size));
        }
        if (endian != ENDIAN_CONSTANT) {
            throw new InputException(String.format("%s has endian_tag 0x%08x", at, endian));
        }
        if (fileSize < headerSize || fileSize > data.length - off) {
            throw new InputException(String.format("%s has file_size %d, not sane for %d available bytes",
                    at, fileSize, data.length - off));
        }
        if (size == HEADER_SIZE) {
            if (off != 0) {
                throw new InputException(at + " is of version " + version + ", which can only start the file");
            }
            return new HeaderFields(false, fileSize, fileSize);
        }
        long containerSize = u32(data, off + 0x70);
        long headerOffset = u32(data, off + 0x74);
        if (headerOffset != off) {
            throw new InputException(String.format("%s names header_offset %d", at, headerOffset));
        }
        if (containerSize > data.length) {
            throw new InputException(String.format("%s names container_size %d, past the %d bytes of the file",
                    at, containerSize, data.length));
        }
        if (off + fileSize > containerSize) {
            throw new InputException(String.format("%s has file_size %d, past container_size %d",
                    at, fileSize, containerSize));
        }
        return new HeaderFields(true, fileSize, containerSize);
    }

    static boolean isDigit(byte b) {
        return b >= '0' && b <= '9';
    }

    /**
     * The header offsets of the logical files of a DEX file or DEX 041
     * container, walked as dexrs_format::container_sections walks them: a file
     * of an earlier version is one logical file at offset 0; in a container
     * the next header follows the end of the previous logical file until the
     * first header's container_size is reached, and every header must pass
     * the checks of header() and name the first header's container_size.
     */
    static int[] sectionOffsets(String name, byte[] data) throws InputException {
        HeaderFields first = header(name, data, 0);
        if (!first.container()) {
            return new int[] {0};
        }
        List<Integer> out = new ArrayList<>();
        // containerSize fits the int-sized array, and every file_size is at least a header.
        for (long at = 0; at < first.containerSize(); ) {
            HeaderFields h = at == 0 ? first : header(name, data, (int) at);
            if (h.containerSize() != first.containerSize()) {
                throw new InputException(String.format(
                        "%s: the header at offset %d names container_size %d, the first %d",
                        name, at, h.containerSize(), first.containerSize()));
            }
            out.add((int) at);
            at += h.fileSize();
        }
        return out.stream().mapToInt(Integer::intValue).toArray();
    }

    static boolean startsWith(byte[] data, int off, byte[] prefix) {
        if (off < 0 || data.length - off < prefix.length) {
            return false;
        }
        for (int i = 0; i < prefix.length; i++) {
            if (data[off + i] != prefix[i]) {
                return false;
            }
        }
        return true;
    }

    static long u32(byte[] data, int off) {
        return (data[off] & 0xFFL) | (data[off + 1] & 0xFFL) << 8 | (data[off + 2] & 0xFFL) << 16
                | (data[off + 3] & 0xFFL) << 24;
    }

    // ---------------------------------------------------------------------
    // The dump

    /** The reported classes by descriptor, and the counts of the summary. */
    static final class Dump {
        final TreeMap<String, Object> classes = new TreeMap<>();
        int dexFiles;
        int scanned;
        int duplicates;
        int lenient;
        int failed;

        /**
         * Reads every class definition of path in load order and decodes the
         * metadata of each one that carries a kotlin.Metadata annotation. A
         * descriptor defined twice counts for its first definition only, as
         * ART loads it.
         */
        static Dump of(Path path) throws IOException, InputException {
            Dump d = new Dump();
            Set<String> seen = new HashSet<>();
            for (Section s : load(path)) {
                d.dexFiles++;
                try {
                    for (DexBackedClassDef cd : s.dex().getClasses()) {
                        d.scanned++;
                        String desc = cd.getType();
                        if (!seen.add(desc)) {
                            d.duplicates++;
                            continue;
                        }
                        Annotation meta = metadataAnnotation(cd);
                        if (meta == null) {
                            continue;
                        }
                        Map<String, Object> e = entry(meta);
                        if (Boolean.TRUE.equals(e.get("lenient"))) {
                            d.lenient++;
                        }
                        if (e.containsKey("error")) {
                            d.failed++;
                        }
                        d.classes.put(desc, e);
                    }
                } catch (RuntimeException | StackOverflowError e) {
                    // dexlib2 reports a defective file with unchecked exceptions,
                    // and recurses over nested encoded values.
                    throw new InputException(s.label() + ": " + e, e);
                }
            }
            return d;
        }
    }

    /** The class annotation of type kotlin.Metadata, or null. */
    static Annotation metadataAnnotation(DexBackedClassDef cd) {
        for (Annotation a : cd.getAnnotations()) {
            if (METADATA.equals(a.getType())) {
                return a;
            }
        }
        return null;
    }

    /**
     * The elements of a kotlin.Metadata annotation as the DEX file stores
     * them, null where an element is absent, and the first element whose
     * value has another type than kotlin.Metadata gives it.
     */
    static final class Header {
        Integer k;
        int[] mv;
        String[] d1;
        String[] d2;
        String xs;
        String pn;
        Integer xi;
        String bad;

        static Header of(Annotation a) {
            Header h = new Header();
            for (AnnotationElement e : a.getElements()) {
                EncodedValue v = e.getValue();
                switch (e.getName()) {
                    case "k" -> h.k = h.check("k", asInt(v), "an int");
                    case "mv" -> h.mv = h.check("mv", asIntArray(v), "an int array");
                    case "d1" -> h.d1 = h.check("d1", asStringArray(v), "a string array");
                    case "d2" -> h.d2 = h.check("d2", asStringArray(v), "a string array");
                    case "xs" -> h.xs = h.check("xs", asString(v), "a string");
                    case "pn" -> h.pn = h.check("pn", asString(v), "a string");
                    case "xi" -> h.xi = h.check("xi", asInt(v), "an int");
                    default -> {
                        // Other elements, such as the old bv, are not read.
                    }
                }
            }
            return h;
        }

        <T> T check(String name, T value, String what) {
            if (value == null && bad == null) {
                bad = "element " + name + " is not " + what;
            }
            return value;
        }

        Map<String, Object> json() {
            Map<String, Object> m = new LinkedHashMap<>();
            m.put("k", k);
            m.put("mv", mv == null ? null : ints(mv));
            m.put("xi", xi);
            m.put("xs", xs);
            m.put("pn", pn);
            return m;
        }
    }

    static Integer asInt(EncodedValue v) {
        return v instanceof IntEncodedValue i ? i.getValue() : null;
    }

    static String asString(EncodedValue v) {
        return v instanceof StringEncodedValue s ? s.getValue() : null;
    }

    static int[] asIntArray(EncodedValue v) {
        if (!(v instanceof ArrayEncodedValue a)) {
            return null;
        }
        List<? extends EncodedValue> values = a.getValue();
        int[] out = new int[values.size()];
        for (int i = 0; i < out.length; i++) {
            Integer n = asInt(values.get(i));
            if (n == null) {
                return null;
            }
            out[i] = n;
        }
        return out;
    }

    static String[] asStringArray(EncodedValue v) {
        if (!(v instanceof ArrayEncodedValue a)) {
            return null;
        }
        List<? extends EncodedValue> values = a.getValue();
        String[] out = new String[values.size()];
        for (int i = 0; i < out.length; i++) {
            out[i] = asString(values.get(i));
            if (out[i] == null) {
                return null;
            }
        }
        return out;
    }

    /**
     * The entry of one class: its header, then what readStrict decodes from
     * it, or readLenient when readStrict throws, or the error when both throw.
     * kotlin-metadata-jvm decodes some flags only when they are asked for, so
     * writing the members can throw as well; the entry then holds the error
     * instead of the members. So does an entry past the limits MAX_TYPES and
     * MAX_ENTRY_CHARS. Only what isFatal names ends the run.
     */
    static Map<String, Object> entry(Annotation a) {
        return entry(a, MAX_TYPES, MAX_ENTRY_CHARS);
    }

    /** The entry of one class under the given limits; the self-test lowers them. */
    static Map<String, Object> entry(Annotation a, int maxTypes, long maxChars) {
        Header h = Header.of(a);
        Map<String, Object> e = new LinkedHashMap<>();
        e.put("header", h.json());
        if (h.bad != null) {
            return failed(e, false, h.bad);
        }
        Metadata md = JvmMetadataUtil.Metadata(h.k, h.mv, h.d1, h.d2, h.xs, h.pn, h.xi);
        KotlinClassMetadata km;
        boolean lenient = false;
        try {
            km = KotlinClassMetadata.readStrict(md);
        } catch (Throwable strict) {
            rethrowIfFatal(strict);
            lenient = true;
            try {
                km = KotlinClassMetadata.readLenient(md);
            } catch (Throwable ex) {
                rethrowIfFatal(ex);
                return failed(e, true, describe(ex));
            }
        }
        try {
            e.put("kind", kindName(km));
            e.put("metadataVersion", km.getVersion().toString());
            e.put("lenient", lenient);
            members(e, km, Scope.root(new Budget(maxTypes, maxChars)));
            if (Json.length(e, maxChars) > maxChars) {
                throw Budget.tooLong(maxChars);
            }
        } catch (Throwable ex) {
            rethrowIfFatal(ex);
            Map<String, Object> f = new LinkedHashMap<>();
            f.put("header", e.get("header"));
            return failed(f, lenient, describe(ex));
        }
        return e;
    }

    /**
     * Whether t, thrown while one class's metadata was decoded or written,
     * is the tool's fault rather than the class's: a linkage error, or a
     * virtual machine error other than a stack overflow or running out of
     * memory. kotlin-metadata-jvm follows type table ids by plain recursion,
     * so metadata whose types refer to themselves overflows the stack, and
     * it expands every reference to a type table entry into a new tree, so a
     * table whose entries refer to earlier ones twice grows exponentially and
     * can fill the heap before kmdump writes a type. Both are the class's
     * error; what the class allocated is released when the error unwinds.
     */
    static boolean isFatal(Throwable t) {
        return t instanceof LinkageError
                || (t instanceof VirtualMachineError
                        && !(t instanceof StackOverflowError)
                        && !(t instanceof OutOfMemoryError));
    }

    /** Throws t again when isFatal says it ends the run. */
    static void rethrowIfFatal(Throwable t) {
        if (isFatal(t)) {
            throw (Error) t;
        }
    }

    /**
     * Puts the members of km's kind into e, in the order of README.md, with
     * the types written in root, the scope that holds the class's budget.
     */
    static void members(Map<String, Object> e, KotlinClassMetadata km, Scope root) {
        if (km instanceof KotlinClassMetadata.Class c) {
            classMembers(e, c.getKmClass(), root);
        } else if (km instanceof KotlinClassMetadata.FileFacade f) {
            packageMembers(e, f.getKmPackage(), root);
        } else if (km instanceof KotlinClassMetadata.MultiFileClassPart p) {
            e.put("facadeClassName", p.getFacadeClassName());
            packageMembers(e, p.getKmPackage(), root);
        } else if (km instanceof KotlinClassMetadata.MultiFileClassFacade f) {
            e.put("partClassNames", strings(f.getPartClassNames()));
        } else if (km instanceof KotlinClassMetadata.SyntheticClass s) {
            e.put("isLambda", s.isLambda());
            KmLambda l = s.getKmLambda();
            e.put("function", l == null ? null : function(l.getFunction(), root));
        }
    }

    /**
     * A class whose entry would pass MAX_TYPES or MAX_ENTRY_CHARS. Its message
     * is the entry's error; it carries no stack trace, which nobody reads.
     */
    static final class LimitException extends RuntimeException {
        private static final long serialVersionUID = 1L;

        LimitException(String message) {
            super(message, null, false, false);
        }
    }

    /**
     * What the types written for one class have used of its limits: every
     * type kmdump writes, nested ones included, counts against maxTypes, and
     * the type strings count against maxChars. Each of them appears in the
     * entry's JSON between quotes, so type strings longer than maxChars
     * together mean an entry longer than maxChars, and kmdump stops writing
     * them before they grow further.
     */
    static final class Budget {
        final int maxTypes;
        final long maxChars;
        int types;
        long chars;

        Budget(int maxTypes, long maxChars) {
            this.maxTypes = maxTypes;
            this.maxChars = maxChars;
        }

        /** Counts one more type, while b holds the type string written so far. */
        void type(StringBuilder b) {
            if (++types > maxTypes) {
                throw new LimitException("kmdump: more than " + maxTypes + " types");
            }
            if (chars + b.length() > maxChars) {
                throw tooLong(maxChars);
            }
        }

        static LimitException tooLong(long maxChars) {
            return new LimitException("kmdump: the entry is longer than " + maxChars + " characters");
        }
    }

    static Map<String, Object> failed(Map<String, Object> e, boolean lenient, String error) {
        e.put("kind", null);
        e.put("metadataVersion", null);
        e.put("lenient", lenient);
        e.put("error", error);
        return e;
    }

    static String describe(Throwable t) {
        if (t instanceof LimitException) {
            return t.getMessage();
        }
        String m = t.getMessage();
        return m == null ? t.getClass().getName() : t.getClass().getName() + ": " + m;
    }

    static String kindName(KotlinClassMetadata km) {
        if (km instanceof KotlinClassMetadata.Class) {
            return "Class";
        } else if (km instanceof KotlinClassMetadata.FileFacade) {
            return "FileFacade";
        } else if (km instanceof KotlinClassMetadata.SyntheticClass) {
            return "SyntheticClass";
        } else if (km instanceof KotlinClassMetadata.MultiFileClassFacade) {
            return "MultiFileClassFacade";
        } else if (km instanceof KotlinClassMetadata.MultiFileClassPart) {
            return "MultiFileClassPart";
        }
        return "Unknown";
    }

    // ---------------------------------------------------------------------
    // Declarations

    /**
     * The type parameters a type can name: those of the declaration being
     * written, then those of the class whose metadata this is.
     */
    static final class Scope {
        /** A scope without type parameters or limits, for the self-test. */
        static final Scope EMPTY = new Scope(null, List.of(), null);

        final Scope outer;
        final Map<Integer, String> names = new HashMap<>();
        /** The class's budget, or null for no limits. */
        final Budget budget;

        Scope(Scope outer, List<KmTypeParameter> params, Budget budget) {
            this.outer = outer;
            this.budget = budget;
            for (KmTypeParameter p : params) {
                names.putIfAbsent(p.getId(), p.getName());
            }
        }

        /** The scope of one class's entry, without type parameters. */
        static Scope root(Budget budget) {
            return new Scope(null, List.of(), budget);
        }

        Scope with(List<KmTypeParameter> params) {
            return new Scope(this, params, budget);
        }

        String name(int id) {
            for (Scope s = this; s != null; s = s.outer) {
                String n = s.names.get(id);
                if (n != null) {
                    return n;
                }
            }
            return "T#" + id;
        }
    }

    static void classMembers(Map<String, Object> e, KmClass c, Scope root) {
        Scope cs = root.with(c.getTypeParameters());
        e.put("name", c.getName());
        e.put("flags", classFlags(c));
        e.put("typeParameters", list(c.getTypeParameters(), t -> typeParameter(t, cs)));
        e.put("supertypes", list(c.getSupertypes(), t -> type(t, cs)));
        e.put("constructors", list(c.getConstructors(), k -> constructor(k, cs)));
        e.put("functions", list(c.getFunctions(), f -> function(f, cs)));
        e.put("properties", list(c.getProperties(), p -> property(p, cs)));
        e.put("typeAliases", list(c.getTypeAliases(), t -> typeAlias(t, cs)));
        e.put("nestedClasses", strings(c.getNestedClasses()));
        e.put("companionObject", c.getCompanionObject());
        e.put("sealedSubclasses", strings(c.getSealedSubclasses()));
        e.put("enumEntries", list(c.getKmEnumEntries(), KmEnumEntry::getName));
        e.put("inlineClassUnderlyingPropertyName", c.getInlineClassUnderlyingPropertyName());
        KmType u = c.getInlineClassUnderlyingType();
        e.put("inlineClassUnderlyingType", u == null ? null : type(u, cs));
        e.put("moduleName", JvmExtensionsKt.getModuleName(c));
        e.put("anonymousObjectOriginName", JvmExtensionsKt.getAnonymousObjectOriginName(c));
        e.put("localDelegatedProperties", list(JvmExtensionsKt.getLocalDelegatedProperties(c), p -> property(p, cs)));
    }

    static void packageMembers(Map<String, Object> e, KmPackage p, Scope root) {
        Scope s = root;
        e.put("functions", list(p.getFunctions(), f -> function(f, s)));
        e.put("properties", list(p.getProperties(), x -> property(x, s)));
        e.put("typeAliases", list(p.getTypeAliases(), t -> typeAlias(t, s)));
        e.put("moduleName", JvmExtensionsKt.getModuleName(p));
        e.put("localDelegatedProperties", list(JvmExtensionsKt.getLocalDelegatedProperties(p), x -> property(x, s)));
    }

    static Map<String, Object> constructor(KmConstructor k, Scope s) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("flags", constructorFlags(k));
        m.put("valueParameters", list(k.getValueParameters(), p -> valueParameter(p, s)));
        m.put("signature", signature(JvmExtensionsKt.getSignature(k)));
        return m;
    }

    static Map<String, Object> function(KmFunction f, Scope outer) {
        Scope s = outer.with(f.getTypeParameters());
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("name", f.getName());
        m.put("flags", functionFlags(f));
        m.put("typeParameters", list(f.getTypeParameters(), t -> typeParameter(t, s)));
        m.put("receiverParameterType", typeOrNull(f.getReceiverParameterType(), s));
        m.put("valueParameters", list(f.getValueParameters(), p -> valueParameter(p, s)));
        m.put("returnType", type(f.getReturnType(), s));
        m.put("signature", signature(JvmExtensionsKt.getSignature(f)));
        m.put("lambdaClassOriginName", JvmExtensionsKt.getLambdaClassOriginName(f));
        return m;
    }

    static Map<String, Object> property(KmProperty p, Scope outer) {
        Scope s = outer.with(p.getTypeParameters());
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("name", p.getName());
        m.put("flags", propertyFlags(p));
        m.put("getterFlags", accessorFlags(p.getGetter()));
        KmPropertyAccessorAttributes setter = p.getSetter();
        m.put("setterFlags", setter == null ? null : accessorFlags(setter));
        m.put("typeParameters", list(p.getTypeParameters(), t -> typeParameter(t, s)));
        m.put("receiverParameterType", typeOrNull(p.getReceiverParameterType(), s));
        m.put("returnType", type(p.getReturnType(), s));
        KmValueParameter sp = p.getSetterParameter();
        m.put("setterParameter", sp == null ? null : valueParameter(sp, s));
        m.put("fieldSignature", signature(JvmExtensionsKt.getFieldSignature(p)));
        m.put("getterSignature", signature(JvmExtensionsKt.getGetterSignature(p)));
        m.put("setterSignature", signature(JvmExtensionsKt.getSetterSignature(p)));
        m.put("syntheticMethodForAnnotations", signature(JvmExtensionsKt.getSyntheticMethodForAnnotations(p)));
        m.put("syntheticMethodForDelegate", signature(JvmExtensionsKt.getSyntheticMethodForDelegate(p)));
        return m;
    }

    static Map<String, Object> valueParameter(KmValueParameter p, Scope s) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("name", p.getName());
        m.put("flags", valueParameterFlags(p));
        m.put("type", type(p.getType(), s));
        m.put("varargElementType", typeOrNull(p.getVarargElementType(), s));
        return m;
    }

    static Map<String, Object> typeParameter(KmTypeParameter t, Scope s) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("id", t.getId());
        m.put("name", t.getName());
        m.put("variance", t.getVariance().name());
        List<Object> flags = new ArrayList<>();
        flag(flags, "isReified", Attributes.isReified(t));
        m.put("flags", flags);
        m.put("upperBounds", list(t.getUpperBounds(), b -> type(b, s)));
        return m;
    }

    static Map<String, Object> typeAlias(KmTypeAlias a, Scope outer) {
        Scope s = outer.with(a.getTypeParameters());
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("name", a.getName());
        m.put("flags", typeAliasFlags(a));
        m.put("typeParameters", list(a.getTypeParameters(), t -> typeParameter(t, s)));
        m.put("underlyingType", type(a.getUnderlyingType(), s));
        m.put("expandedType", type(a.getExpandedType(), s));
        return m;
    }

    /** A JVM signature as JvmMethodSignature or JvmFieldSignature writes it, or null. */
    static String signature(Object jvmSignature) {
        return jvmSignature == null ? null : jvmSignature.toString();
    }

    static <T> List<Object> list(List<T> items, Function<T, Object> render) {
        List<Object> out = new ArrayList<>(items.size());
        for (T item : items) {
            out.add(render.apply(item));
        }
        return out;
    }

    static List<Object> strings(List<String> items) {
        return new ArrayList<>(items);
    }

    static List<Object> ints(int[] items) {
        List<Object> out = new ArrayList<>(items.length);
        for (int i : items) {
            out.add(i);
        }
        return out;
    }

    // ---------------------------------------------------------------------
    // Flags

    static void flag(List<Object> flags, String name, boolean set) {
        if (set) {
            flags.add(name);
        }
    }

    static List<Object> classFlags(KmClass c) {
        List<Object> f = new ArrayList<>();
        f.add(Attributes.getVisibility(c).name());
        f.add(Attributes.getModality(c).name());
        f.add(Attributes.getKind(c).name());
        flag(f, "isInner", Attributes.isInner(c));
        flag(f, "isData", Attributes.isData(c));
        flag(f, "isExternal", Attributes.isExternal(c));
        flag(f, "isExpect", Attributes.isExpect(c));
        flag(f, "isValue", Attributes.isValue(c));
        flag(f, "isFunInterface", Attributes.isFunInterface(c));
        flag(f, "hasEnumEntries", Attributes.getHasEnumEntries(c));
        flag(f, "hasAnnotations", JvmAttributes.getHasAnnotationsInBytecode(c));
        flag(f, "hasMethodBodiesInInterface", JvmAttributes.getHasMethodBodiesInInterface(c));
        flag(f, "isCompiledInCompatibilityMode", JvmAttributes.isCompiledInCompatibilityMode(c));
        return f;
    }

    static List<Object> constructorFlags(KmConstructor k) {
        List<Object> f = new ArrayList<>();
        f.add(Attributes.getVisibility(k).name());
        flag(f, "isSecondary", Attributes.isSecondary(k));
        flag(f, "hasNonStableParameterNames", Attributes.getHasNonStableParameterNames(k));
        flag(f, "hasAnnotations", JvmAttributes.getHasAnnotationsInBytecode(k));
        return f;
    }

    static List<Object> functionFlags(KmFunction fn) {
        List<Object> f = new ArrayList<>();
        f.add(Attributes.getVisibility(fn).name());
        f.add(Attributes.getModality(fn).name());
        f.add(Attributes.getKind(fn).name());
        flag(f, "isOperator", Attributes.isOperator(fn));
        flag(f, "isInfix", Attributes.isInfix(fn));
        flag(f, "isInline", Attributes.isInline(fn));
        flag(f, "isTailrec", Attributes.isTailrec(fn));
        flag(f, "isExternal", Attributes.isExternal(fn));
        flag(f, "isSuspend", Attributes.isSuspend(fn));
        flag(f, "isExpect", Attributes.isExpect(fn));
        flag(f, "hasNonStableParameterNames", Attributes.getHasNonStableParameterNames(fn));
        flag(f, "hasAnnotations", JvmAttributes.getHasAnnotationsInBytecode(fn));
        return f;
    }

    static List<Object> propertyFlags(KmProperty p) {
        List<Object> f = new ArrayList<>();
        f.add(Attributes.getVisibility(p).name());
        f.add(Attributes.getModality(p).name());
        f.add(Attributes.getKind(p).name());
        flag(f, "isVar", Attributes.isVar(p));
        flag(f, "isConst", Attributes.isConst(p));
        flag(f, "isLateinit", Attributes.isLateinit(p));
        flag(f, "hasConstant", Attributes.getHasConstant(p));
        flag(f, "isExternal", Attributes.isExternal(p));
        flag(f, "isDelegated", Attributes.isDelegated(p));
        flag(f, "isExpect", Attributes.isExpect(p));
        flag(f, "hasAnnotations", JvmAttributes.getHasAnnotationsInBytecode(p));
        flag(f, "isMovedFromInterfaceCompanion", JvmAttributes.isMovedFromInterfaceCompanion(p));
        return f;
    }

    static List<Object> accessorFlags(KmPropertyAccessorAttributes a) {
        List<Object> f = new ArrayList<>();
        f.add(Attributes.getVisibility(a).name());
        f.add(Attributes.getModality(a).name());
        flag(f, "isNotDefault", Attributes.isNotDefault(a));
        flag(f, "isExternal", Attributes.isExternal(a));
        flag(f, "isInline", Attributes.isInline(a));
        flag(f, "hasAnnotations", JvmAttributes.getHasAnnotationsInBytecode(a));
        return f;
    }

    static List<Object> valueParameterFlags(KmValueParameter p) {
        List<Object> f = new ArrayList<>();
        flag(f, "declaresDefaultValue", Attributes.getDeclaresDefaultValue(p));
        flag(f, "isCrossinline", Attributes.isCrossinline(p));
        flag(f, "isNoinline", Attributes.isNoinline(p));
        flag(f, "hasAnnotations", JvmAttributes.getHasAnnotationsInBytecode(p));
        return f;
    }

    // The HAS_ANNOTATIONS bit of a type alias, which README.md specifies, has
    // no getter but the deprecated one; its replacement looks at the
    // annotations instead of the flag.
    @SuppressWarnings("deprecation")
    static List<Object> typeAliasFlags(KmTypeAlias a) {
        List<Object> f = new ArrayList<>();
        f.add(Attributes.getVisibility(a).name());
        flag(f, "hasAnnotations", Attributes.getHasAnnotations(a));
        return f;
    }

    // ---------------------------------------------------------------------
    // Types

    static String typeOrNull(KmType t, Scope s) {
        return t == null ? null : type(t, s);
    }

    /** A type as the Kotlin type string of README.md. */
    static String type(KmType t, Scope s) {
        StringBuilder b = new StringBuilder();
        appendType(b, t, s);
        if (s.budget != null) {
            s.budget.chars += b.length();
        }
        return b.toString();
    }

    static void appendType(StringBuilder b, KmType t, Scope s) {
        if (s.budget != null) {
            s.budget.type(b);
        }
        for (KmAnnotation a : JvmExtensionsKt.getAnnotations(t)) {
            appendAnnotation(b, a);
            b.append(' ');
        }
        if (JvmExtensionsKt.isRaw(t)) {
            b.append("/* raw */ ");
        }
        if (Attributes.isSuspend(t)) {
            b.append("suspend ");
        }
        KmClassifier c = t.getClassifier();
        if (c instanceof KmClassifier.Class k) {
            KmType outer = t.getOuterType();
            if (outer == null) {
                b.append(k.getName());
            } else {
                appendType(b, outer, s);
                b.append('.').append(k.getName().substring(k.getName().lastIndexOf('.') + 1));
            }
        } else if (c instanceof KmClassifier.TypeAlias a) {
            b.append(a.getName()).append('^');
        } else if (c instanceof KmClassifier.TypeParameter p) {
            b.append(s.name(p.getId()));
        } else {
            throw new IllegalStateException("unknown classifier " + c);
        }
        List<KmTypeProjection> args = t.getArguments();
        if (!args.isEmpty()) {
            b.append('<');
            for (int i = 0; i < args.size(); i++) {
                if (i > 0) {
                    b.append(", ");
                }
                KmTypeProjection p = args.get(i);
                KmVariance v = p.getVariance();
                KmType pt = p.getType();
                if (v == null || pt == null) {
                    b.append('*');
                    continue;
                }
                if (v == KmVariance.IN) {
                    b.append("in ");
                } else if (v == KmVariance.OUT) {
                    b.append("out ");
                }
                appendType(b, pt, s);
            }
            b.append('>');
        }
        if (Attributes.isNullable(t)) {
            b.append('?');
        }
        if (Attributes.isDefinitelyNonNull(t)) {
            b.append(" & Any");
        }
        KmType abbreviated = t.getAbbreviatedType();
        if (abbreviated != null) {
            b.append(" /* = ");
            appendType(b, abbreviated, s);
            b.append(" */");
        }
        KmFlexibleTypeUpperBound upper = t.getFlexibleTypeUpperBound();
        if (upper != null) {
            b.append("..");
            appendType(b, upper.getType(), s);
        }
    }

    /**
     * Appends a type annotation as README.md step 1 writes it: what
     * KmAnnotation.toString() writes, but with the value of a string or char
     * argument quoted and escaped as Json.quote does, so that no argument
     * can pass for two.
     */
    static void appendAnnotation(StringBuilder b, KmAnnotation a) {
        b.append('@').append(a.getClassName()).append('(');
        boolean first = true;
        for (Map.Entry<String, KmAnnotationArgument> arg : a.getArguments().entrySet()) {
            if (!first) {
                b.append(", ");
            }
            first = false;
            b.append(arg.getKey()).append(" = ");
            appendArgument(b, arg.getValue());
        }
        b.append(')');
    }

    /**
     * Appends an annotation argument as KmAnnotationArgument.toString() writes
     * it, but for StringValue and CharValue, whose value is quoted and escaped
     * as Json.quote does.
     */
    static void appendArgument(StringBuilder b, KmAnnotationArgument v) {
        if (v instanceof KmAnnotationArgument.StringValue s) {
            b.append("StringValue(");
            Json.quote(b, s.getValue());
            b.append(')');
        } else if (v instanceof KmAnnotationArgument.CharValue c) {
            b.append("CharValue(");
            Json.quote(b, String.valueOf(c.getValue().charValue()));
            b.append(')');
        } else if (v instanceof KmAnnotationArgument.LiteralValue<?> l) {
            // Byte, Short, Int, Long, Float, Double and Boolean values, and the
            // unsigned ones, whose boxed value writes itself unsigned.
            b.append(v.getClass().getSimpleName()).append('(').append(l.getValue()).append(')');
        } else if (v instanceof KmAnnotationArgument.KClassValue k) {
            b.append("KClassValue(").append(k.getClassName()).append(')');
        } else if (v instanceof KmAnnotationArgument.ArrayKClassValue k) {
            b.append("ArrayKClassValue(");
            b.append("kotlin/Array<".repeat(Math.max(k.getArrayDimensionCount(), 0)));
            b.append(k.getClassName());
            b.append(">".repeat(Math.max(k.getArrayDimensionCount(), 0)));
            b.append(')');
        } else if (v instanceof KmAnnotationArgument.EnumValue en) {
            b.append("EnumValue(").append(en.getEnumClassName()).append('.').append(en.getEnumEntryName()).append(')');
        } else if (v instanceof KmAnnotationArgument.AnnotationValue a) {
            b.append("AnnotationValue(");
            appendAnnotation(b, a.getAnnotation());
            b.append(')');
        } else if (v instanceof KmAnnotationArgument.ArrayValue a) {
            b.append("ArrayValue([");
            List<KmAnnotationArgument> elements = a.getElements();
            for (int i = 0; i < elements.size(); i++) {
                if (i > 0) {
                    b.append(", ");
                }
                appendArgument(b, elements.get(i));
            }
            b.append("])");
        } else {
            throw new IllegalStateException("unknown annotation argument " + v.getClass().getName());
        }
    }

    // ---------------------------------------------------------------------
    // JSON

    /** The JSON writer of README.md: plain ASCII, two spaces per level. */
    static final class Json {
        private Json() {}

        /** The JSON text of a value with a final newline. */
        static String write(Object v) {
            StringBuilder b = new StringBuilder();
            value(b, v, "");
            return b.append('\n').toString();
        }

        static void value(StringBuilder b, Object v, String indent) {
            if (v == null) {
                b.append("null");
            } else if (v instanceof String s) {
                quote(b, s);
            } else if (v instanceof Integer || v instanceof Long || v instanceof Boolean) {
                b.append(v);
            } else if (v instanceof Map<?, ?> m) {
                object(b, m, indent);
            } else if (v instanceof List<?> l) {
                array(b, l, indent);
            } else {
                throw new IllegalArgumentException("not a JSON value: " + v.getClass().getName());
            }
        }

        static void object(StringBuilder b, Map<?, ?> m, String indent) {
            if (m.isEmpty()) {
                b.append("{}");
                return;
            }
            String inner = indent + "  ";
            b.append("{\n");
            boolean first = true;
            for (Map.Entry<?, ?> e : m.entrySet()) {
                if (!first) {
                    b.append(",\n");
                }
                first = false;
                b.append(inner);
                quote(b, String.valueOf(e.getKey()));
                b.append(": ");
                value(b, e.getValue(), inner);
            }
            b.append('\n').append(indent).append('}');
        }

        static void array(StringBuilder b, List<?> l, String indent) {
            if (l.isEmpty()) {
                b.append("[]");
                return;
            }
            boolean scalars = true;
            for (Object o : l) {
                scalars &= !(o instanceof Map<?, ?> || o instanceof List<?>);
            }
            if (scalars) {
                b.append('[');
                for (int i = 0; i < l.size(); i++) {
                    if (i > 0) {
                        b.append(", ");
                    }
                    value(b, l.get(i), indent);
                }
                b.append(']');
                return;
            }
            String inner = indent + "  ";
            b.append("[\n");
            for (int i = 0; i < l.size(); i++) {
                if (i > 0) {
                    b.append(",\n");
                }
                b.append(inner);
                value(b, l.get(i), inner);
            }
            b.append('\n').append(indent).append(']');
        }

        /**
         * Appends the JSON literal of a string: " and \ with a backslash, the
         * other UTF-16 units from 0x20 to 0x7e as they are, every other unit
         * as backslash u and four lower-case hex digits.
         */
        static void quote(StringBuilder b, String s) {
            b.append('"');
            for (int i = 0; i < s.length(); i++) {
                char c = s.charAt(i);
                if (c == '"' || c == '\\') {
                    b.append('\\').append(c);
                } else if (c >= 0x20 && c <= 0x7e) {
                    b.append(c);
                } else {
                    b.append("\\u");
                    for (int shift = 12; shift >= 0; shift -= 4) {
                        b.append(Character.forDigit((c >> shift) & 0xF, 16));
                    }
                }
            }
            b.append('"');
        }

        static String quote(String s) {
            StringBuilder b = new StringBuilder();
            quote(b, s);
            return b.toString();
        }

        /**
         * The length of the text that write(v) gives, without its final
         * newline, or a number above limit as soon as it passes limit. Nothing
         * is written, so measuring a value that would be too long to write
         * costs no memory.
         */
        static long length(Object v, long limit) {
            return new Measure(limit).value(v, 0);
        }

        /** The arithmetic of value(), object(), array() and quote(). */
        private static final class Measure {
            final long limit;
            long total;

            Measure(long limit) {
                this.limit = limit;
            }

            /** Adds n to the total and returns n, or stops once the total passes the limit. */
            long add(long n) {
                total += n;
                if (total > limit) {
                    throw new Stop();
                }
                return n;
            }

            long value(Object v, int indent) {
                try {
                    return measure(v, indent);
                } catch (Stop s) {
                    return limit + 1;
                }
            }

            long measure(Object v, int indent) {
                if (v == null) {
                    return add(4);
                } else if (v instanceof String s) {
                    return quoted(s);
                } else if (v instanceof Integer || v instanceof Long || v instanceof Boolean) {
                    return add(String.valueOf(v).length());
                } else if (v instanceof Map<?, ?> m) {
                    if (m.isEmpty()) {
                        return add(2);
                    }
                    // "{\n", members joined by ",\n", "\n" and the indent, "}".
                    long n = add(2 + 1 + indent + 1) + add(2L * (m.size() - 1));
                    for (Map.Entry<?, ?> e : m.entrySet()) {
                        n += add(indent + 2) + quoted(String.valueOf(e.getKey())) + add(2)
                                + measure(e.getValue(), indent + 2);
                    }
                    return n;
                } else if (v instanceof List<?> l) {
                    if (l.isEmpty()) {
                        return add(2);
                    }
                    boolean scalars = true;
                    for (Object o : l) {
                        scalars &= !(o instanceof Map<?, ?> || o instanceof List<?>);
                    }
                    long n;
                    if (scalars) {
                        // "[", items joined by ", ", "]".
                        n = add(2) + add(2L * (l.size() - 1));
                        for (Object o : l) {
                            n += measure(o, indent);
                        }
                    } else {
                        // "[\n", items joined by ",\n" with the inner indent, "\n" and the indent, "]".
                        n = add(2 + 1 + indent + 1) + add(2L * (l.size() - 1));
                        for (Object o : l) {
                            n += add(indent + 2) + measure(o, indent + 2);
                        }
                    }
                    return n;
                }
                throw new IllegalArgumentException("not a JSON value: " + v.getClass().getName());
            }

            long quoted(String s) {
                long n = 2;
                for (int i = 0; i < s.length(); i++) {
                    char c = s.charAt(i);
                    n += c == '"' || c == '\\' ? 2 : c >= 0x20 && c <= 0x7e ? 1 : 6;
                }
                return add(n);
            }
        }

        /** Ends a measure that passed its limit. */
        private static final class Stop extends RuntimeException {
            private static final long serialVersionUID = 1L;

            Stop() {
                super(null, null, false, false);
            }
        }
    }

    // ---------------------------------------------------------------------
    // Self-test

    /** The tool's own checks, run by --self-test. */
    static final class SelfTest {
        int checks;
        int failures;

        static int run() {
            SelfTest t = new SelfTest();
            t.escaping();
            t.layout();
            t.types();
            t.annotations();
            t.flags();
            t.archives();
            t.containers();
            t.limits();
            t.headers();
            t.hostile();
            t.budgets();
            t.measure();
            t.roundTrip();
            if (t.failures > 0) {
                System.err.printf("kmdump: self-test: %d of %d checks failed%n", t.failures, t.checks);
                return 1;
            }
            System.err.printf("kmdump: self-test: %d checks passed%n", t.checks);
            return 0;
        }

        void check(String what, Object got, Object want) {
            checks++;
            if (!Objects.equals(got, want)) {
                failures++;
                System.err.println("FAIL " + what + "\n  got:  " + got + "\n  want: " + want);
            }
        }

        void escaping() {
            check("plain ASCII", Json.quote("Hello, world ~!"), "\"Hello, world ~!\"");
            check("quote and backslash", Json.quote("a\"b\\c/d"), "\"a\\\"b\\\\c/d\"");
            check("control units", Json.quote("\u0000\t\n\u001f\u007f"), "\"\\u0000\\u0009\\u000a\\u001f\\u007f\"");
            check("non-ASCII units", Json.quote("\u00e9\u20ac\ud83d\ude00"), "\"\\u00e9\\u20ac\\ud83d\\ude00\"");
            check("lone surrogate", Json.quote("\udc00x"), "\"\\udc00x\"");
        }

        void layout() {
            Map<String, Object> inner = new LinkedHashMap<>();
            inner.put("x", null);
            inner.put("y", List.of());
            Map<String, Object> m = new LinkedHashMap<>();
            m.put("a", List.of(1, 2, 0));
            m.put("b", Map.of());
            m.put("c", List.of("PUBLIC", "FINAL"));
            m.put("d", List.of(inner));
            m.put("e", true);
            String want = String.join("\n",
                    "{",
                    "  \"a\": [1, 2, 0],",
                    "  \"b\": {},",
                    "  \"c\": [\"PUBLIC\", \"FINAL\"],",
                    "  \"d\": [",
                    "    {",
                    "      \"x\": null,",
                    "      \"y\": []",
                    "    }",
                    "  ],",
                    "  \"e\": true",
                    "}",
                    "");
            check("layout", Json.write(m), want);
            check("empty object", Json.write(new TreeMap<String, Object>()), "{}\n");
        }

        static KmType cls(String name, KmTypeProjection... args) {
            KmType t = new KmType();
            t.setClassifier(new KmClassifier.Class(name));
            t.getArguments().addAll(Arrays.asList(args));
            return t;
        }

        static KmType param(int id) {
            KmType t = new KmType();
            t.setClassifier(new KmClassifier.TypeParameter(id));
            return t;
        }

        static KmTypeProjection inv(KmType t) {
            return new KmTypeProjection(KmVariance.INVARIANT, t);
        }

        void types() {
            Scope cs = Scope.EMPTY.with(List.of(new KmTypeParameter("T", 0, KmVariance.INVARIANT)));
            Scope fs = cs.with(List.of(new KmTypeParameter("R", 1, KmVariance.OUT)));

            KmType map = cls("kotlin/collections/Map", inv(cls("kotlin/String")),
                    inv(cls("kotlin/collections/List", new KmTypeProjection(KmVariance.OUT, param(0)))));
            Attributes.setNullable(map, true);
            check("arguments and nullability", type(map, cs),
                    "kotlin/collections/Map<kotlin/String, kotlin/collections/List<out T>>?");

            check("star and in projections",
                    type(cls("kotlin/Pair", KmTypeProjection.STAR, new KmTypeProjection(KmVariance.IN, param(1))), fs),
                    "kotlin/Pair<*, in R>");
            check("unknown type parameter", type(param(7), fs), "T#7");

            KmType f0 = cls("kotlin/Function0", inv(cls("kotlin/Unit")));
            KmType alias = new KmType();
            alias.setClassifier(new KmClassifier.TypeAlias("fx/kotlin/special/Handler"));
            f0.setAbbreviatedType(alias);
            check("abbreviated type", type(f0, cs), "kotlin/Function0<kotlin/Unit> /* = fx/kotlin/special/Handler^ */");

            KmType innerType = cls("a/Outer.Inner", inv(cls("kotlin/String")));
            innerType.setOuterType(cls("a/Outer", inv(cls("kotlin/Int"))));
            check("outer type", type(innerType, cs), "a/Outer<kotlin/Int>.Inner<kotlin/String>");

            KmType fn = cls("kotlin/Function2", inv(cls("kotlin/Int")), inv(cls("kotlin/Int")), inv(cls("kotlin/Unit")));
            JvmExtensionsKt.getAnnotations(fn).add(new KmAnnotation("kotlin/ExtensionFunctionType", Map.of()));
            Attributes.setSuspend(fn, true);
            check("annotation and suspend", type(fn, cs),
                    "@kotlin/ExtensionFunctionType() suspend kotlin/Function2<kotlin/Int, kotlin/Int, kotlin/Unit>");

            KmType raw = cls("java/util/List");
            JvmExtensionsKt.setRaw(raw, true);
            KmType upper = cls("java/util/List");
            Attributes.setNullable(upper, true);
            raw.setFlexibleTypeUpperBound(new KmFlexibleTypeUpperBound(upper, "kotlin.jvm.PlatformType"));
            check("raw flexible type", type(raw, cs), "/* raw */ java/util/List..java/util/List?");

            KmType dnn = param(0);
            Attributes.setDefinitelyNonNull(dnn, true);
            check("definitely non-null", type(dnn, cs), "T & Any");
        }

        static String annotationText(KmAnnotation a) {
            StringBuilder b = new StringBuilder();
            appendAnnotation(b, a);
            return b.toString();
        }

        static String argumentText(KmAnnotationArgument v) {
            StringBuilder b = new StringBuilder();
            appendArgument(b, v);
            return b.toString();
        }

        /** An unsigned argument, whose constructor Java reaches only through the one Kotlin generates. */
        static KmAnnotationArgument unsigned(String kind, Class<?> type, Object value) {
            try {
                return (KmAnnotationArgument) Class.forName("kotlin.metadata.KmAnnotationArgument$" + kind)
                        .getConstructor(type, kotlin.jvm.internal.DefaultConstructorMarker.class)
                        .newInstance(value, null);
            } catch (ReflectiveOperationException e) {
                throw new IllegalStateException(e);
            }
        }

        void annotations() {
            KmType named = cls("kotlin/Int");
            JvmExtensionsKt.getAnnotations(named).add(new KmAnnotation("kotlin/ParameterName",
                    Map.of("name", new KmAnnotationArgument.StringValue("x"))));
            check("annotation arguments", type(named, Scope.EMPTY), "@kotlin/ParameterName(name = StringValue(\"x\")) kotlin/Int");

            // Two annotations that KmAnnotation.toString() writes alike.
            Map<String, KmAnnotationArgument> one = new LinkedHashMap<>();
            one.put("s", new KmAnnotationArgument.StringValue("a\"), q = StringValue(\"b"));
            Map<String, KmAnnotationArgument> two = new LinkedHashMap<>();
            two.put("s", new KmAnnotationArgument.StringValue("a"));
            two.put("q", new KmAnnotationArgument.StringValue("b"));
            check("one string argument with a quote", annotationText(new KmAnnotation("rv/ann/Two", one)),
                    "@rv/ann/Two(s = StringValue(\"a\\\"), q = StringValue(\\\"b\"))");
            check("two string arguments", annotationText(new KmAnnotation("rv/ann/Two", two)),
                    "@rv/ann/Two(s = StringValue(\"a\"), q = StringValue(\"b\"))");
            check("a string with a newline and a backslash",
                    argumentText(new KmAnnotationArgument.StringValue("l1\nl2\\")), "StringValue(\"l1\\u000al2\\\\\")");
            check("a char", argumentText(new KmAnnotationArgument.CharValue('x')), "CharValue(\"x\")");
            check("a quote char", argumentText(new KmAnnotationArgument.CharValue('"')), "CharValue(\"\\\"\")");
            check("a newline char", argumentText(new KmAnnotationArgument.CharValue('\n')), "CharValue(\"\\u000a\")");

            // Every other kind is written as KmAnnotationArgument.toString() writes it.
            KmAnnotation inner = new KmAnnotation("a/B", Map.of("v", new KmAnnotationArgument.IntValue(1)));
            List<KmAnnotationArgument> others = List.of(
                    new KmAnnotationArgument.ByteValue((byte) -3),
                    new KmAnnotationArgument.ShortValue((short) -7),
                    new KmAnnotationArgument.IntValue(42),
                    new KmAnnotationArgument.LongValue(-5L),
                    new KmAnnotationArgument.FloatValue(1.5e-5f),
                    new KmAnnotationArgument.FloatValue(Float.NaN),
                    new KmAnnotationArgument.DoubleValue(1e7),
                    new KmAnnotationArgument.DoubleValue(-0.0),
                    new KmAnnotationArgument.BooleanValue(true),
                    unsigned("UByteValue", byte.class, (byte) -1),
                    unsigned("UShortValue", short.class, (short) -1),
                    unsigned("UIntValue", int.class, -1),
                    unsigned("ULongValue", long.class, -1L),
                    new KmAnnotationArgument.KClassValue("kotlin/String"),
                    new KmAnnotationArgument.ArrayKClassValue("kotlin/String", 2),
                    new KmAnnotationArgument.EnumValue("a/E", "X"),
                    new KmAnnotationArgument.AnnotationValue(inner),
                    new KmAnnotationArgument.ArrayValue(List.of(new KmAnnotationArgument.IntValue(1),
                            new KmAnnotationArgument.ArrayValue(List.of()))));
            for (KmAnnotationArgument v : others) {
                check("as the library writes " + v, argumentText(v), v.toString());
            }
            check("an annotation as the library writes it", annotationText(inner), inner.toString());
            check("an annotation without arguments", annotationText(new KmAnnotation("kotlin/ExtensionFunctionType",
                    Map.of())), "@kotlin/ExtensionFunctionType()");
        }

        void flags() {
            KmClass c = new KmClass();
            Attributes.setVisibility(c, Visibility.PUBLIC);
            Attributes.setModality(c, Modality.FINAL);
            Attributes.setKind(c, ClassKind.CLASS);
            Attributes.setData(c, true);
            check("class flags", classFlags(c), List.of("PUBLIC", "FINAL", "CLASS", "isData"));
            Attributes.setKind(c, ClassKind.COMPANION_OBJECT);
            Attributes.setData(c, false);
            Attributes.setInner(c, true);
            Attributes.setValue(c, true);
            Attributes.setFunInterface(c, true);
            check("more class flags", classFlags(c),
                    List.of("PUBLIC", "FINAL", "COMPANION_OBJECT", "isInner", "isValue", "isFunInterface"));

            KmFunction f = new KmFunction("plus");
            Attributes.setVisibility(f, Visibility.INTERNAL);
            Attributes.setModality(f, Modality.OPEN);
            Attributes.setKind(f, MemberKind.DECLARATION);
            Attributes.setOperator(f, true);
            Attributes.setInfix(f, true);
            Attributes.setInline(f, true);
            Attributes.setSuspend(f, true);
            check("function flags", functionFlags(f),
                    List.of("INTERNAL", "OPEN", "DECLARATION", "isOperator", "isInfix", "isInline", "isSuspend"));

            KmProperty p = new KmProperty("x");
            Attributes.setVisibility(p, Visibility.PRIVATE);
            Attributes.setModality(p, Modality.FINAL);
            Attributes.setKind(p, MemberKind.DECLARATION);
            Attributes.setVar(p, true);
            Attributes.setLateinit(p, true);
            check("property flags", propertyFlags(p), List.of("PRIVATE", "FINAL", "DECLARATION", "isVar", "isLateinit"));
            Attributes.setVar(p, false);
            Attributes.setLateinit(p, false);
            Attributes.setConst(p, true);
            Attributes.setHasConstant(p, true);
            check("const property flags", propertyFlags(p),
                    List.of("PRIVATE", "FINAL", "DECLARATION", "isConst", "hasConstant"));

            KmValueParameter v = new KmValueParameter("block");
            Attributes.setDeclaresDefaultValue(v, true);
            Attributes.setCrossinline(v, true);
            check("value parameter flags", valueParameterFlags(v), List.of("declaresDefaultValue", "isCrossinline"));

            KmTypeParameter tp = new KmTypeParameter("T", 0, KmVariance.INVARIANT);
            Attributes.setReified(tp, true);
            check("type parameter", Json.write(typeParameter(tp, Scope.EMPTY)), String.join("\n",
                    "{",
                    "  \"id\": 0,",
                    "  \"name\": \"T\",",
                    "  \"variance\": \"INVARIANT\",",
                    "  \"flags\": [\"isReified\"],",
                    "  \"upperBounds\": []",
                    "}",
                    ""));
        }

        void archives() {
            selects(List.of("classes10.dex", "res/x.dex", "classes2.dex", "classes.dex", "classes1.dex",
                            "classes9.dex", "lib/classes.dex", "classes02.dex", "AndroidManifest.xml"),
                    List.of("classes.dex", "classes2.dex", "classes9.dex", "classes10.dex"));
            selects(List.of("classes3.dex"), List.of("classes3.dex"));
            selects(List.of("feature/dex/classes2.dex", "base/dex/classes2.dex", "base/dex/classes.dex",
                            "feature/dex/classes.dex", "a/classes.dex", "a-b/classes.dex", "dir/"),
                    List.of("a-b/classes.dex", "a/classes.dex", "base/dex/classes.dex", "base/dex/classes2.dex",
                            "feature/dex/classes.dex", "feature/dex/classes2.dex"));
            selects(List.of("classes1.dex", "x/classes1.dex", "classes.dex/"), List.of());
            check("classes4294967295.dex", classesDexNumber("classes4294967295.dex"), 4294967295L);
            check("classes4294967296.dex", classesDexNumber("classes4294967296.dex"), -1L);
            for (String bad : List.of("classes0.dex", "Classes2.dex", "classes-2.dex", "classes2a.dex", "classes.odex",
                    "xclasses.dex", "classes 2.dex", "classes2.dex.bak")) {
                check(bad, classesDexNumber(bad), -1L);
            }
            String error;
            try {
                dexEntries(List.of("classes2.dex", "classes.dex", "classes2.dex"));
                error = null;
            } catch (InputException e) {
                error = e.getMessage();
            }
            check("a repeated name", error, "classes2.dex: duplicate entry");
        }

        void selects(List<String> names, List<String> want) {
            List<String> got;
            try {
                got = dexEntries(names);
            } catch (InputException e) {
                got = List.of("error: " + e.getMessage());
            }
            check("entries of " + names, got, want);
        }

        /** A version 041 header at off in data with the given fields, zero elsewhere. */
        static void header041(byte[] data, int off, long fileSize, long containerSize, long headerOffset) {
            System.arraycopy("dex\n041\0".getBytes(StandardCharsets.US_ASCII), 0, data, off, 8);
            putU32(data, off + 0x20, fileSize);
            putU32(data, off + 0x24, HEADER_SIZE_V041);
            putU32(data, off + 0x28, ENDIAN_CONSTANT);
            putU32(data, off + 0x70, containerSize);
            putU32(data, off + 0x74, headerOffset);
        }

        /** A file of size bytes with a header of the given version at 0 and the given file_size. */
        static byte[] dex(String version, int size, long fileSize) {
            byte[] data = new byte[size];
            System.arraycopy(("dex\n" + version + "\0").getBytes(StandardCharsets.US_ASCII), 0, data, 0, 8);
            putU32(data, 0x20, fileSize);
            putU32(data, 0x24, HEADER_SIZE);
            putU32(data, 0x28, ENDIAN_CONSTANT);
            return data;
        }

        static void putU32(byte[] data, int off, long v) {
            for (int i = 0; i < 4; i++) {
                data[off + i] = (byte) (v >>> (8 * i));
            }
        }

        static byte[] patched(byte[] data, int off, long v) {
            byte[] out = data.clone();
            putU32(out, off, v);
            return out;
        }

        String offsets(byte[] data) {
            try {
                return Arrays.toString(sectionOffsets("x.dex", data));
            } catch (InputException e) {
                return "error: " + e.getMessage();
            }
        }

        /** The headers are checked as dexrs_format::Header::parse and container_sections check them. */
        void containers() {
            byte[] two = new byte[0x200];
            header041(two, 0, 0x100, 0x200, 0);
            header041(two, 0x100, 0x100, 0x200, 0x100);
            check("two logical files", offsets(two), "[0, 256]");

            byte[] one = new byte[0x80];
            header041(one, 0, 0x80, 0x80, 0);
            check("one logical file", offsets(one), "[0]");

            check("a version 035 file", offsets(dex("035", 0x70, 0x70)), "[0]");
            check("a version 040 file with trailing bytes", offsets(dex("040", 0x90, 0x70)), "[0]");
            check("version 036", offsets(dex("036", 0x70, 0x70)),
                    "error: x.dex: the header at offset 0 has the unsupported DEX version 036");
            check("version 042", offsets(dex("042", 0x78, 0x78)),
                    "error: x.dex: the header at offset 0 has the unsupported DEX version 042");
            check("version 03x", offsets(dex("03x", 0x70, 0x70)), "error: x.dex: the header at offset 0 has no DEX magic");
            check("a truncated header", offsets(Arrays.copyOf(dex("035", 0x70, 0x70), 0x6f)),
                    "error: x.dex: the header at offset 0 is truncated: 111 bytes, version 035 needs 112");
            check("the magic and zeros", offsets(patched(dex("035", 0x70, 0x70), 0x24, 0)),
                    "error: x.dex: the header at offset 0 has header_size 0x0, expected 0x70");
            check("header_size 0x80 before version 041", offsets(patched(dex("035", 0x80, 0x80), 0x24, 0x80)),
                    "error: x.dex: the header at offset 0 has header_size 0x80, expected 0x70");
            check("endian_tag 0", offsets(patched(dex("035", 0x70, 0x70), 0x28, 0)),
                    "error: x.dex: the header at offset 0 has endian_tag 0x00000000");
            check("a byte-swapped endian_tag", offsets(patched(dex("035", 0x70, 0x70), 0x28, 0x78563412L)),
                    "error: x.dex: the header at offset 0 has endian_tag 0x78563412");
            check("file_size 16", offsets(dex("035", 0x70, 16)),
                    "error: x.dex: the header at offset 0 has file_size 16, not sane for 112 available bytes");
            check("file_size past the end", offsets(dex("035", 0x70, 0x71)),
                    "error: x.dex: the header at offset 0 has file_size 113, not sane for 112 available bytes");

            check("first header_size 0x80", offsets(patched(two, 0x24, 0x80)),
                    "error: x.dex: the header at offset 0 has header_size 0x80, expected 0x78");
            check("second header_size 0x80", offsets(patched(two, 0x124, 0x80)),
                    "error: x.dex: the header at offset 256 has header_size 0x80, expected 0x78");
            check("second endian_tag 0", offsets(patched(two, 0x128, 0)),
                    "error: x.dex: the header at offset 256 has endian_tag 0x00000000");
            byte[] v040 = two.clone();
            System.arraycopy("040".getBytes(StandardCharsets.US_ASCII), 0, v040, 0x104, 3);
            check("a version 040 header inside a container", offsets(v040),
                    "error: x.dex: the header at offset 256 has header_size 0x78, expected 0x70");
            check("a wrong header_offset", offsets(patched(two, 0x174, 0x80)),
                    "error: x.dex: the header at offset 256 names header_offset 128");
            check("a container larger than the file", offsets(patched(two, 0x70, 0x300)),
                    "error: x.dex: the header at offset 0 names container_size 768, past the 512 bytes of the file");
            check("an empty logical file", offsets(patched(two, 0x120, 0)),
                    "error: x.dex: the header at offset 256 has file_size 0, not sane for 256 available bytes");
            check("a logical file past the next header", offsets(patched(two, 0x20, 0x180)),
                    "error: x.dex: the header at offset 384 has no DEX magic");
            check("a container_size of 0", offsets(patched(two, 0x70, 0)),
                    "error: x.dex: the header at offset 0 has file_size 256, past container_size 0");
            check("a container smaller than its first logical file", offsets(patched(two, 0x70, 0x80)),
                    "error: x.dex: the header at offset 0 has file_size 256, past container_size 128");
            byte[] longer = Arrays.copyOf(two, 0x210);
            check("a container with trailing bytes", offsets(longer), "[0, 256]");
            check("two container sizes", offsets(patched(longer, 0x170, 0x210)),
                    "error: x.dex: the header at offset 256 names container_size 528, the first 512");
        }

        /** The limits of dexrs-container's ZipLimits, checked on the declared sizes and on the data. */
        void limits() {
            check("an entry past the size limit", limitError(zipEntry("classes.dex", ZipEntry.STORED, MAX_ENTRY_SIZE + 1,
                    MAX_ENTRY_SIZE + 1)), "classes.dex: 536870913 bytes, more than the 536870912 an entry may hold");
            check("an entry that inflates more than 100 times", limitError(zipEntry("classes.dex", ZipEntry.DEFLATED,
                    2 << 20, 2000)), "classes.dex: 2000 compressed bytes inflate to 2097152, more than 100 times as many");
            check("an entry of 1 MiB is exempt from the ratio", limitError(zipEntry("classes.dex", ZipEntry.DEFLATED,
                    1 << 20, 10)), null);
            check("entries that inflate more than 100 times together", limitError(
                    zipEntry("classes.dex", ZipEntry.DEFLATED, 1 << 20, 1000),
                    zipEntry("classes2.dex", ZipEntry.DEFLATED, 1 << 20, 1000)),
                    "the deflated DEX entries inflate to 2097152 bytes from 2000 compressed bytes, more than"
                            + " 1048576 plus 100 times as many");
            ZipEntry[] nine = new ZipEntry[9];
            for (int i = 0; i < nine.length; i++) {
                nine[i] = zipEntry(i == 0 ? "classes.dex" : "classes" + (i + 1) + ".dex", ZipEntry.STORED,
                        MAX_ENTRY_SIZE, MAX_ENTRY_SIZE);
            }
            check("entries past the total limit", limitError(nine),
                    "classes9.dex: the DEX entries hold more than 4294967296 bytes together");
            check("a stored and a deflated entry", limitError(zipEntry("classes.dex", ZipEntry.STORED, 5000, 5000),
                    zipEntry("classes2.dex", ZipEntry.DEFLATED, 5000, 10)), null);
            String ratio = loadError(archive(new byte[2 << 20], -1));
            check("an archive whose entry inflates too much: " + ratio, ratio != null
                    && ratio.startsWith("classes.dex: ") && ratio.endsWith(" inflate to 2097152, more than 100 times as many"),
                    true);
            byte[] data = new byte[4096];
            data[0] = 1;
            check("an entry longer than it declares", loadError(archive(data, 100)),
                    "classes.dex: the data holds more than the 100 bytes the entry declares");
            check("an entry shorter than it declares", loadError(archive(data, 5000)),
                    "classes.dex: the data holds 4096 bytes, the entry declares 5000");
        }

        static ZipEntry zipEntry(String name, int method, long size, long compressed) {
            ZipEntry e = new ZipEntry(name);
            e.setMethod(method);
            e.setSize(size);
            e.setCompressedSize(compressed);
            return e;
        }

        static String limitError(ZipEntry... entries) {
            try {
                checkLimits(List.of(entries));
                return null;
            } catch (InputException e) {
                return e.getMessage();
            }
        }

        /**
         * An archive with one deflated classes.dex holding data, with the
         * uncompressed size in its central directory record set to declared
         * unless that is negative.
         */
        static byte[] archive(byte[] data, long declared) {
            java.io.ByteArrayOutputStream buf = new java.io.ByteArrayOutputStream();
            try (java.util.zip.ZipOutputStream zip = new java.util.zip.ZipOutputStream(buf)) {
                zip.putNextEntry(new ZipEntry("classes.dex"));
                zip.write(data);
                zip.closeEntry();
            } catch (IOException e) {
                throw new IllegalStateException(e);
            }
            byte[] out = buf.toByteArray();
            if (declared >= 0) {
                for (int i = out.length - 4; i >= 0; i--) {
                    if (out[i] == 'P' && out[i + 1] == 'K' && out[i + 2] == 1 && out[i + 3] == 2) {
                        putU32(out, i + 24, declared);
                        break;
                    }
                }
            }
            return out;
        }

        /** The message of the InputException that load gives for the archive bytes, or null. */
        static String loadError(byte[] apk) {
            Path dir = null;
            try {
                dir = Files.createTempDirectory("kmdump-self-test");
                Path p = dir.resolve("x.apk");
                Files.write(p, apk);
                load(p);
                return null;
            } catch (InputException e) {
                return e.getMessage();
            } catch (IOException e) {
                return "I/O error: " + e;
            } finally {
                if (dir != null) {
                    try {
                        Files.deleteIfExists(dir.resolve("x.apk"));
                        Files.deleteIfExists(dir);
                    } catch (IOException e) {
                        System.err.println("kmdump: self-test: cannot remove " + dir + ": " + reason(e));
                    }
                }
            }
        }

        static Annotation annotation(AnnotationElement... elements) {
            return new ImmutableAnnotation(AnnotationVisibility.RUNTIME, METADATA, Arrays.asList(elements));
        }

        static AnnotationElement element(String name, EncodedValue value) {
            return new ImmutableAnnotationElement(name, value);
        }

        static EncodedValue intArray(int... values) {
            List<EncodedValue> out = new ArrayList<>();
            for (int v : values) {
                out.add(new ImmutableIntEncodedValue(v));
            }
            return new ImmutableArrayEncodedValue(out);
        }

        static EncodedValue stringArray(String... values) {
            List<EncodedValue> out = new ArrayList<>();
            for (String v : values) {
                out.add(new ImmutableStringEncodedValue(v));
            }
            return new ImmutableArrayEncodedValue(out);
        }

        void headers() {
            Header h = Header.of(annotation(element("bv", intArray(1, 0, 3)), element("k", new ImmutableIntEncodedValue(3)),
                    element("mv", intArray(2, 4, 0)), element("xi", new ImmutableIntEncodedValue(48))));
            check("header", Json.write(h.json()), String.join("\n",
                    "{",
                    "  \"k\": 3,",
                    "  \"mv\": [2, 4, 0],",
                    "  \"xi\": 48,",
                    "  \"xs\": null,",
                    "  \"pn\": null",
                    "}",
                    ""));
            check("header problem", h.bad, null);
            Map<String, Object> e = entry(annotation(element("k", new ImmutableStringEncodedValue("1"))));
            check("a string as k", Json.write(e), String.join("\n",
                    "{",
                    "  \"header\": {",
                    "    \"k\": null,",
                    "    \"mv\": null,",
                    "    \"xi\": null,",
                    "    \"xs\": null,",
                    "    \"pn\": null",
                    "  },",
                    "  \"kind\": null,",
                    "  \"metadataVersion\": null,",
                    "  \"lenient\": false,",
                    "  \"error\": \"element k is not an int\"",
                    "}",
                    ""));
            Map<String, Object> garbage = entry(annotation(element("k", new ImmutableIntEncodedValue(1)),
                    element("mv", intArray(2, 4, 0)), element("d1", stringArray("not a protobuf message")),
                    element("d2", stringArray())));
            check("undecodable metadata is read leniently", garbage.get("lenient"), true);
            check("undecodable metadata has no kind", garbage.get("kind"), null);
            check("undecodable metadata names the error", garbage.containsKey("error"), true);
        }

        /** d1 in kotlin-metadata-jvm's UTF-8 mode: the marker unit 0, then one unit per byte. */
        static String utf8Mode(int... bytes) {
            StringBuilder b = new StringBuilder().append('\0');
            for (int x : bytes) {
                b.append((char) x);
            }
            return b.toString();
        }

        /** A kotlin.Metadata annotation of a class (k 1, mv 2.4.0) with one d1 and one d2 string. */
        static Annotation classMetadata(String d1, String d2) {
            return annotation(element("k", new ImmutableIntEncodedValue(1)), element("mv", intArray(2, 4, 0)),
                    element("d1", stringArray(d1)), element("d2", stringArray(d2)),
                    element("xi", new ImmutableIntEncodedValue(0)));
        }

        /** Checks that e is an error entry with this lenient value and an error starting with prefix. */
        void errorEntry(String what, Map<String, Object> e, boolean lenient, String prefix) {
            check(what + ": members", List.copyOf(e.keySet()),
                    List.of("header", "kind", "metadataVersion", "lenient", "error"));
            check(what + ": kind", e.get("kind"), null);
            check(what + ": metadataVersion", e.get("metadataVersion"), null);
            check(what + ": lenient", e.get("lenient"), lenient);
            Object error = e.get("error");
            check(what + ": error", error instanceof String s && s.startsWith(prefix) ? prefix : error, prefix);
        }

        /**
         * Metadata that kotlin-metadata-jvm reads but cannot write out, and
         * metadata that overflows the stack, are errors of their class and
         * leave the tool working.
         */
        void hostile() {
            // StringTableTypes{record=[{operation=DESC_TO_CLASS_ID}]}, then
            // Class{flags, fq_name=0}. Flags 14 is visibility 7, and 454
            // (0xc6 0x03) is class kind 7 with visibility PUBLIC: neither has
            // an enum constant, which the API looks up only when asked.
            errorEntry("visibility 7", entry(classMetadata(
                    utf8Mode(0x04, 0x0a, 0x02, 0x18, 0x02, 0x08, 0x0e, 0x18, 0x00), "LBad;")),
                    false, "java.lang.NullPointerException");
            errorEntry("class kind 7", entry(classMetadata(
                    utf8Mode(0x04, 0x0a, 0x02, 0x18, 0x02, 0x08, 0xc6, 0x03, 0x18, 0x00), "LBad;")),
                    false, "java.lang.NullPointerException");
            // Class{fq_name=0, supertype={class_name=0, outer_type_id=0},
            // type_table={type=[{class_name=0, outer_type_id=0}]}}: the outer
            // type of type 0 is type 0, which both reads follow until the
            // stack overflows.
            Map<String, Object> cycle = entry(classMetadata(utf8Mode(0x02, 0x0a, 0x00, 0x18, 0x00, 0x32, 0x04,
                    0x30, 0x00, 0x58, 0x00, 0xf2, 0x01, 0x06, 0x0a, 0x04, 0x30, 0x00, 0x58, 0x00), "a/A"));
            errorEntry("outer type cycle", cycle, true, "java.lang.StackOverflowError");
            check("outer type cycle: the error is the class name alone", cycle.get("error"),
                    "java.lang.StackOverflowError");
            Map<String, Object> good = entry(classMetadata(
                    utf8Mode(0x04, 0x0a, 0x02, 0x18, 0x02, 0x08, 0x06, 0x18, 0x00), "LGood;"));
            check("a class after a stack overflow decodes", List.of(String.valueOf(good.get("kind")),
                    String.valueOf(good.get("name")), String.valueOf(good.get("flags"))),
                    List.of("Class", "Good", "[PUBLIC, FINAL, CLASS]"));
            check("a stack overflow is the class's error", isFatal(new StackOverflowError()), false);
            check("a runtime exception is the class's error", isFatal(new IllegalStateException()), false);
            check("an assertion error is the class's error", isFatal(new AssertionError()), false);
            check("a linkage error ends the run", isFatal(new NoClassDefFoundError("x")), true);
            check("running out of memory is the class's error", isFatal(new OutOfMemoryError()), false);
            check("an internal error of the virtual machine ends the run", isFatal(new InternalError()), true);
        }

        static void varint(List<Integer> out, int v) {
            while (v >= 0x80) {
                out.add(v & 0x7f | 0x80);
                v >>>= 7;
            }
            out.add(v);
        }

        /**
         * d1 of a class a/A whose supertype is a/A<T, T> for type n of its
         * type table, where type 0 is a/A and type i is a/A<T, T> for type
         * i - 1: every entry names the one before it twice, so kotlin-metadata-jvm
         * expands the supertype into 2^(n+2) - 1 types. n is at most 127.
         */
        static String chain(int n) {
            List<Integer> table = new ArrayList<>(List.of(0x0a, 0x02, 0x30, 0x00)); // {class_name=0}
            for (int i = 1; i <= n; i++) {
                // {class_name=0, argument=[{type_id=i-1}, {type_id=i-1}]}
                table.addAll(List.of(0x0a, 0x0a, 0x30, 0x00, 0x12, 0x02, 0x18, i - 1, 0x12, 0x02, 0x18, i - 1));
            }
            // StringTableTypes{record=[{}]}, then Class{fq_name=0, supertype=..., type_table=...}.
            List<Integer> d1 = new ArrayList<>(List.of(0x02, 0x0a, 0x00, 0x18, 0x00,
                    0x32, 0x0a, 0x30, 0x00, 0x12, 0x02, 0x18, n, 0x12, 0x02, 0x18, n, 0xf2, 0x01));
            varint(d1, table.size());
            d1.addAll(table);
            return utf8Mode(d1.stream().mapToInt(Integer::intValue).toArray());
        }

        /** The type string of type i of chain's table. */
        static String chainType(int i) {
            if (i == 0) {
                return "a/A";
            }
            String inner = chainType(i - 1);
            return "a/A<" + inner + ", " + inner + ">";
        }

        /**
         * A class whose types would expand past MAX_TYPES, or whose entry would
         * be longer than MAX_ENTRY_CHARS, is an error of its own, at the
         * first type or character past the limit.
         */
        void budgets() {
            Annotation eight = classMetadata(chain(8), "a/A");
            Map<String, Object> e = entry(eight);
            check("a chain of 8: kind", e.get("kind"), "Class");
            check("a chain of 8: supertype", e.get("supertypes"), List.of(chainType(9)));
            int types = (1 << 10) - 1;
            check("a chain of 8 within its types", entry(eight, types, MAX_ENTRY_CHARS).get("supertypes"),
                    List.of(chainType(9)));
            Map<String, Object> many = entry(eight, types - 1, MAX_ENTRY_CHARS);
            errorEntry("one type too many", many, false, "kmdump: more than 1022 types");
            check("one type too many: the error is the limit alone", many.get("error"), "kmdump: more than 1022 types");
            long chars = Json.write(e).length() - 1;
            check("a chain of 8 within its characters", entry(eight, MAX_TYPES, chars).get("supertypes"),
                    List.of(chainType(9)));
            Map<String, Object> longer = entry(eight, MAX_TYPES, chars - 1);
            errorEntry("one character too many", longer, false, "kmdump: the entry is longer than " + (chars - 1));
            check("one character too many: the error is the limit alone", longer.get("error"),
                    "kmdump: the entry is longer than " + (chars - 1) + " characters");
            errorEntry("a type string past the limit", entry(eight, MAX_TYPES, 100), false,
                    "kmdump: the entry is longer than 100 characters");
            check("the limit on types", MAX_TYPES, 262144);
            check("the limit on characters", MAX_ENTRY_CHARS, 4194304L);
            // At the default limits: 2^18 - 1 types are written, 2^19 - 1 are not.
            Map<String, Object> sixteen = entry(classMetadata(chain(16), "a/A"));
            Object supertypes = sixteen.get("supertypes");
            check("a chain of 16 is written", supertypes instanceof List<?> l && l.size() == 1
                    && l.get(0) instanceof String t ? t.length() : supertypes, 10 * (1 << 17) - 7);
            errorEntry("a chain of 17", entry(classMetadata(chain(17), "a/A")), false,
                    "kmdump: more than 262144 types");
        }

        /** Json.length is the length of what Json.write writes, without the final newline. */
        void measure() {
            List<Object> values = new ArrayList<>();
            Map<String, Object> inner = new LinkedHashMap<>();
            inner.put("x", null);
            inner.put("y", List.of());
            inner.put("z", List.of(1, -20L, true, "\u00e9\"\\\u0001~"));
            Map<String, Object> m = new LinkedHashMap<>();
            m.put("a", List.of(inner, List.of(), Map.of()));
            m.put("b", List.of(List.of(1, 2), "s"));
            m.put("c\u2028", "");
            values.add(m);
            values.add(new TreeMap<String, Object>());
            values.add(List.of());
            values.add("plain");
            values.add(entry(classMetadata(chain(4), "a/A")));
            values.add(entry(annotation(element("k", new ImmutableStringEncodedValue("1")))));
            for (Object v : values) {
                long n = Json.write(v).length() - 1;
                check("measure of " + Json.write(v).lines().findFirst().orElse(""), Json.length(v, Long.MAX_VALUE), n);
                check("measure of a value one longer than the limit", Json.length(v, n - 1) > n - 1, true);
                check("measure of a value at the limit", Json.length(v, n), n);
            }
        }

        /** Writes a class with kotlin-metadata-jvm and reads it back through the annotation, as the dump does. */
        void roundTrip() {
            KmClass c = new KmClass();
            c.setName("fx/selftest/Box");
            Attributes.setVisibility(c, Visibility.PUBLIC);
            Attributes.setModality(c, Modality.FINAL);
            Attributes.setKind(c, ClassKind.CLASS);
            Attributes.setData(c, true);
            c.getTypeParameters().add(new KmTypeParameter("T", 0, KmVariance.OUT));
            c.getSupertypes().add(cls("kotlin/Any"));
            KmProperty p = new KmProperty("value");
            Attributes.setVisibility(p, Visibility.PUBLIC);
            Attributes.setModality(p, Modality.FINAL);
            Attributes.setKind(p, MemberKind.DECLARATION);
            Attributes.setVisibility(p.getGetter(), Visibility.PUBLIC);
            Attributes.setModality(p.getGetter(), Modality.FINAL);
            p.setReturnType(param(0));
            JvmExtensionsKt.setFieldSignature(p, new JvmFieldSignature("value", "Ljava/lang/Object;"));
            JvmExtensionsKt.setGetterSignature(p, new JvmMethodSignature("getValue", "()Ljava/lang/Object;"));
            c.getProperties().add(p);
            KmFunction f = new KmFunction("map");
            Attributes.setVisibility(f, Visibility.PUBLIC);
            Attributes.setModality(f, Modality.FINAL);
            Attributes.setKind(f, MemberKind.DECLARATION);
            Attributes.setSuspend(f, true);
            f.getTypeParameters().add(new KmTypeParameter("R", 1, KmVariance.INVARIANT));
            KmValueParameter block = new KmValueParameter("block");
            block.setType(cls("kotlin/Function1", inv(param(0)), inv(param(1))));
            f.getValueParameters().add(block);
            KmType ret = cls("fx/selftest/Box", inv(param(1)));
            Attributes.setNullable(ret, true);
            f.setReturnType(ret);
            JvmExtensionsKt.setSignature(f, new JvmMethodSignature("map",
                    "(Lkotlin/jvm/functions/Function1;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;"));
            c.getFunctions().add(f);
            Metadata md = new KotlinClassMetadata.Class(c, JvmMetadataVersion.LATEST_STABLE_SUPPORTED, 0).write();
            Map<String, Object> e = entry(annotation(element("k", new ImmutableIntEncodedValue(md.k())),
                    element("mv", intArray(md.mv())), element("d1", stringArray(md.d1())),
                    element("d2", stringArray(md.d2())), element("xs", new ImmutableStringEncodedValue(md.xs())),
                    element("pn", new ImmutableStringEncodedValue(md.pn())),
                    element("xi", new ImmutableIntEncodedValue(md.xi()))));
            check("round trip: kind", e.get("kind"), "Class");
            check("round trip: version", e.get("metadataVersion"), JvmMetadataVersion.LATEST_STABLE_SUPPORTED.toString());
            check("round trip: strict", e.get("lenient"), false);
            check("round trip: name", e.get("name"), "fx/selftest/Box");
            check("round trip: flags", e.get("flags"), List.of("PUBLIC", "FINAL", "CLASS", "isData"));
            check("round trip: supertypes", e.get("supertypes"), List.of("kotlin/Any"));
            check("round trip: function", Json.write(e.get("functions")), String.join("\n",
                    "[",
                    "  {",
                    "    \"name\": \"map\",",
                    "    \"flags\": [\"PUBLIC\", \"FINAL\", \"DECLARATION\", \"isSuspend\"],",
                    "    \"typeParameters\": [",
                    "      {",
                    "        \"id\": 1,",
                    "        \"name\": \"R\",",
                    "        \"variance\": \"INVARIANT\",",
                    "        \"flags\": [],",
                    "        \"upperBounds\": []",
                    "      }",
                    "    ],",
                    "    \"receiverParameterType\": null,",
                    "    \"valueParameters\": [",
                    "      {",
                    "        \"name\": \"block\",",
                    "        \"flags\": [],",
                    "        \"type\": \"kotlin/Function1<T, R>\",",
                    "        \"varargElementType\": null",
                    "      }",
                    "    ],",
                    "    \"returnType\": \"fx/selftest/Box<R>?\",",
                    "    \"signature\": \"map(Lkotlin/jvm/functions/Function1;Lkotlin/coroutines/Continuation;)Ljava/lang/Object;\",",
                    "    \"lambdaClassOriginName\": null",
                    "  }",
                    "]",
                    ""));
            Object props = e.get("properties");
            Map<?, ?> value = props instanceof List<?> l && !l.isEmpty() && l.get(0) instanceof Map<?, ?> m ? m : Map.of();
            check("round trip: property type", value.get("returnType"), "T");
            check("round trip: property flags", value.get("flags"), List.of("PUBLIC", "FINAL", "DECLARATION"));
            check("round trip: getter flags", value.get("getterFlags"), List.of("PUBLIC", "FINAL"));
            check("round trip: setter flags", value.get("setterFlags"), null);
            check("round trip: field", value.get("fieldSignature"), "value:Ljava/lang/Object;");
            check("round trip: getter", value.get("getterSignature"), "getValue()Ljava/lang/Object;");
        }
    }
}
