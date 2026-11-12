package main

import (
	"archive/zip"
	"bufio"
	"bytes"
	"cmp"
	"compress/flate"
	"compress/gzip"
	"context"
	"encoding/binary"
	"errors"
	"fmt"
	"hash/crc32"
	"io"
	"os"
	"path/filepath"
	"reflect"
	"sort"
	"strconv"
	"strings"
	"testing"

	"github.com/arsylk/dexfile"
)

var (
	fixturesDir = filepath.Join("..", "..", "fixtures", "dex")
	refsDir     = filepath.Join("..", "..", "fixtures", "ref")
	tinyDex     = filepath.Join(fixturesDir, "external-tiny.dex")
)

// fixtures lists the DEX and APK files under fixtures/dex.
func fixtures(t *testing.T) []string {
	t.Helper()
	var out []string
	for _, pattern := range []string{"*.dex", "*.apk"} {
		m, err := filepath.Glob(filepath.Join(fixturesDir, pattern))
		if err != nil {
			t.Fatal(err)
		}
		out = append(out, m...)
	}
	sort.Strings(out)
	if len(out) < 70 {
		t.Fatalf("%d fixtures under %s, expected the whole corpus", len(out), fixturesDir)
	}
	return out
}

// stem is the fixture name of a fixture file: its base name without the
// extension.
func stem(path string) string {
	base := filepath.Base(path)
	return strings.TrimSuffix(base, filepath.Ext(base))
}

// readRef reads fixtures/ref/<name><suffix>, or inflates <name><suffix>.gz.
func readRef(t *testing.T, name, suffix string) []byte {
	t.Helper()
	p := filepath.Join(refsDir, name+suffix)
	if b, err := os.ReadFile(p); err == nil {
		return b
	}
	b, err := os.ReadFile(p + ".gz")
	if err != nil {
		t.Fatalf("no reference %s or %s.gz", p, p)
	}
	zr, err := gzip.NewReader(bytes.NewReader(b))
	if err != nil {
		t.Fatalf("%s.gz: %v", p, err)
	}
	out, err := io.ReadAll(zr)
	if err != nil {
		t.Fatalf("%s.gz: %v", p, err)
	}
	return out
}

// modelOf loads and counts one fixture.
func modelOf(t *testing.T, path string) ([]dexFile, *model) {
	t.Helper()
	files, err := load(path)
	if err != nil {
		t.Fatal(err)
	}
	m, err := build(context.Background(), files)
	if err != nil {
		t.Fatal(err)
	}
	return files, m
}

// listingOf is the listing of one fixture.
func listingOf(t *testing.T, m *model) []byte {
	t.Helper()
	var buf bytes.Buffer
	w := bufio.NewWriter(&buf)
	writeListing(w, m)
	if err := w.Flush(); err != nil {
		t.Fatal(err)
	}
	return buf.Bytes()
}

func TestEscapingIsTheOneOfRefdump(t *testing.T) {
	for in, want := range map[string]string{
		"Lfx/A;":         "Lfx/A;",
		"a b":            `a\x20b`,
		"a\\b":           `a\x5cb`,
		"\x7f\x00\x1f!~": `\x7f\x00\x1f!~`,
		"L\xc3\xa9t;":    `L\xc3\xa9t;`,
		"\xe2\x80\xaf":   `\xe2\x80\xaf`,
		"<init>(I)V":     "<init>(I)V",
		"a,b=c\"d'e":     "a,b=c\"d'e",
	} {
		if got := string(appendEscaped(nil, []byte(in))); got != want {
			t.Errorf("%q: %s, want %s", in, got, want)
		}
	}
}

func TestStringsAreExactJSONLiterals(t *testing.T) {
	for _, c := range []struct{ in, want string }{
		{"", `""`},
		{"Hello, world", `"Hello,\u0020world"`},
		{`say "hi" \ bye`, `"say\u0020\"hi\"\u0020\\\u0020bye"`},
		{"\t\n\r\x01\x1f\x7f~!", `"\u0009\u000a\u000d\u0001\u001f\u007f~!"`},
		{"\xc0\x80", `"\u0000"`},                       // MUTF-8 NUL
		{"\xc3\xa9t\xc3\xa9", `"\u00e9t\u00e9"`},       // two-byte sequences
		{"\xe2\x82\xac\xef\xbf\xbf", `"\u20ac\uffff"`}, // three-byte sequences
		{"\xed\xa0\xbd\xed\xb8\x80", `"\ud83d\ude00"`}, // a surrogate pair, as MUTF-8 stores it
		{"\xed\xa0\x80", `"\ud800"`},                   // a lone high surrogate
		{"\xed\xb0\x80\xed\xa0\xbd", `"\udc00\ud83d"`}, // a reversed pair
		{"\xc1\xbf", `"\u007f"`},                       // an overlong form, decoded by its bits
	} {
		got, err := appendQuoted(nil, []byte(c.in))
		if err != nil || string(got) != c.want {
			t.Errorf("% x: %s, %v; want %s", c.in, got, err, c.want)
		}
	}
	for _, in := range []string{"\x80", "a\xc3", "\xc3(", "\xe2\x82", "\xe2(\xac", "\xf0\x9f\x98\x80", "\xff"} {
		if got, err := appendQuoted(nil, []byte(in)); err == nil {
			t.Errorf("% x is not MUTF-8 but gives %s", in, got)
		}
	}
}

// closeFails is a file whose Close reports an error after the data is written,
// as a full disk, a quota or a network file system can.
type closeFails struct{ *os.File }

var errClose = errors.New("close failed")

func (f closeFails) Close() error {
	f.File.Close()
	return errClose
}

// replaceCreate makes run open its output with c for the rest of the test.
func replaceCreate(t *testing.T, c func(string) (io.WriteCloser, error)) {
	saved := create
	t.Cleanup(func() { create = saved })
	create = c
}

func TestListingIsWrittenToTheOutputFile(t *testing.T) {
	out := filepath.Join(t.TempDir(), "tiny.refmodel.txt")
	if err := run(out, true, tinyDex); err != nil {
		t.Fatal(err)
	}
	b, err := os.ReadFile(out)
	if err != nil {
		t.Fatal(err)
	}
	if !bytes.HasPrefix(b, []byte("class L")) || !bytes.Contains(b, []byte("\nxref ")) {
		t.Fatalf("listing starts with %q", b[:min(len(b), 40)])
	}
}

func TestCloseErrorIsTheResult(t *testing.T) {
	out := filepath.Join(t.TempDir(), "tiny.refmodel.txt")
	replaceCreate(t, func(name string) (io.WriteCloser, error) {
		f, err := os.Create(name)
		if err != nil {
			return nil, err
		}
		return closeFails{f}, nil
	})
	if err := run(out, true, tinyDex); !errors.Is(err, errClose) {
		t.Fatalf("run returned %v, want the error of Close", err)
	}
	if _, err := os.Stat(out); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("the incomplete listing was left behind: %v", err)
	}
}

// writeFails is a file whose writes fail, as they do on a full disk.
type writeFails struct{ *os.File }

var errWrite = errors.New("write failed")

func (writeFails) Write([]byte) (int, error) { return 0, errWrite }

func TestWriteErrorIsTheResult(t *testing.T) {
	out := filepath.Join(t.TempDir(), "tiny.refmodel.txt")
	replaceCreate(t, func(name string) (io.WriteCloser, error) {
		f, err := os.Create(name)
		if err != nil {
			return nil, err
		}
		return writeFails{f}, nil
	})
	if err := run(out, true, tinyDex); !errors.Is(err, errWrite) {
		t.Fatalf("run returned %v, want the error of Write", err)
	}
	if _, err := os.Stat(out); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("the incomplete listing was left behind: %v", err)
	}
}

func TestFailedInputWritesNoListing(t *testing.T) {
	dir := t.TempDir()
	out := filepath.Join(dir, "x.refmodel.txt")
	notDex := filepath.Join(dir, "x.dex")
	if err := os.WriteFile(notDex, []byte("dex\n035\x00 but nothing else"), 0o644); err != nil {
		t.Fatal(err)
	}
	for _, in := range []string{filepath.Join(dir, "missing.dex"), notDex, filepath.Join(refsDir, "java-arith.dexdump.txt")} {
		if err := run(out, true, in); err == nil {
			t.Errorf("run succeeded on %s", in)
		}
		if _, err := os.Stat(out); !errors.Is(err, os.ErrNotExist) {
			t.Errorf("%s: a listing was written: %v", in, err)
		}
	}
}

func TestClassesDexNumber(t *testing.T) {
	for name, want := range map[string]uint32{
		"classes.dex": 1, "classes2.dex": 2, "classes9.dex": 9, "classes10.dex": 10,
		"classes4294967295.dex": 4294967295,
	} {
		if n, ok := classesDexNumber(name); !ok || n != want {
			t.Errorf("%s: %d, %v; want %d", name, n, ok, want)
		}
	}
	for _, name := range []string{
		"classes1.dex", "classes0.dex", "classes02.dex", "classes4294967296.dex",
		"classes2.dex.bak", "Classes2.dex", "classes-2.dex", "classes2a.dex", "classes.odex",
		"xclasses.dex", "classes 2.dex",
	} {
		if n, ok := classesDexNumber(name); ok {
			t.Errorf("%s is entry %d, want no multidex entry", name, n)
		}
	}
}

// entryNames lists the DEX entries dexEntries selects from an archive holding
// the given names, or the error.
func entryNames(t *testing.T, names ...string) ([]string, error) {
	var buf bytes.Buffer
	zw := zip.NewWriter(&buf)
	for _, n := range names {
		if _, err := zw.Create(n); err != nil {
			t.Fatal(err)
		}
	}
	if err := zw.Close(); err != nil {
		t.Fatal(err)
	}
	zr, err := zip.NewReader(bytes.NewReader(buf.Bytes()), int64(buf.Len()))
	if err != nil {
		t.Fatal(err)
	}
	files, err := dexEntries(zr)
	out := make([]string, 0, len(files))
	for _, f := range files {
		out = append(out, f.Name)
	}
	return out, err
}

func TestDexEntriesFollowTheContainerRule(t *testing.T) {
	for _, c := range []struct{ in, want []string }{
		// The top level only, in numeric order, gaps and all.
		{[]string{"classes10.dex", "res/x.dex", "classes2.dex", "classes.dex", "classes1.dex",
			"classes9.dex", "lib/classes.dex", "classes02.dex", "AndroidManifest.xml"},
			[]string{"classes.dex", "classes2.dex", "classes9.dex", "classes10.dex"}},
		{[]string{"classes3.dex"}, []string{"classes3.dex"}},
		// Without one at the top level, subdirectories, by directory then number;
		// the directory compares with its trailing slash, so a-b/ sorts before a/.
		{[]string{"feature/dex/classes2.dex", "base/dex/classes2.dex", "base/dex/classes.dex",
			"feature/dex/classes.dex", "a/classes.dex", "a-b/classes.dex", "dir/"},
			[]string{"a-b/classes.dex", "a/classes.dex", "base/dex/classes.dex",
				"base/dex/classes2.dex", "feature/dex/classes.dex", "feature/dex/classes2.dex"}},
		{[]string{"classes1.dex", "x/classes1.dex", "classes.dex/"}, []string{}},
	} {
		got, err := entryNames(t, c.in...)
		if err != nil || !reflect.DeepEqual(got, c.want) {
			t.Errorf("%v: %v, %v; want %v", c.in, got, err, c.want)
		}
	}
	if _, err := entryNames(t, "classes2.dex", "classes.dex", "classes2.dex"); err == nil ||
		!strings.Contains(err.Error(), "duplicate") {
		t.Errorf("a repeated name gives %v, want a duplicate error", err)
	}
}

// isInsnLine reports whether a line of dexdump -d is an instruction line:
// "<file offset>: <code units> |<code unit offset>: <instruction>".
func isInsnLine(line []byte) bool {
	isHex := func(c byte) bool { return c >= '0' && c <= '9' || c >= 'a' && c <= 'f' }
	i := 0
	for i < len(line) && isHex(line[i]) {
		i++
	}
	if i < 6 || !bytes.HasPrefix(line[i:], []byte(": ")) {
		return false
	}
	bar := bytes.IndexByte(line, '|')
	if bar < 0 {
		return false
	}
	j := bar + 1
	for j < len(line) && isHex(line[j]) {
		j++
	}
	return j-bar-1 >= 4 && bytes.HasPrefix(line[j:], []byte(": "))
}

// dexdumpString turns the text that dexdump prints between the quotes of a
// string operand back into the string's MUTF-8 bytes. dexdump writes the
// bytes \, ", backspace, tab, newline, form feed and carriage return as \\, \",
// \b, \t, \n, \f and \r, the other bytes below 0x20 and 0x7f as a backslash and
// three octal digits, and every other byte as it is (the escapes that
// crates/dexrs-insn/tests/dexdump_diff.rs checks against dexdump 37.0.0).
func dexdumpString(s string) ([]byte, error) {
	var out []byte
	for i := 0; i < len(s); i++ {
		c := s[i]
		if c != '\\' {
			out = append(out, c)
			continue
		}
		if i+1 >= len(s) {
			return nil, fmt.Errorf("a backslash ends %q", s)
		}
		i++
		switch e := s[i]; e {
		case '\\', '"':
			out = append(out, e)
		case 'b':
			out = append(out, '\b')
		case 't':
			out = append(out, '\t')
		case 'n':
			out = append(out, '\n')
		case 'f':
			out = append(out, '\f')
		case 'r':
			out = append(out, '\r')
		default:
			n, err := strconv.ParseUint(s[i:min(i+3, len(s))], 8, 8)
			if err != nil || i+3 > len(s) {
				return nil, fmt.Errorf("unknown escape at %d of %q", i-1, s)
			}
			out = append(out, byte(n))
			i += 2
		}
	}
	return out, nil
}

// descriptorLen is the length of the type descriptor that starts s: array
// dimensions, then a primitive type letter or an L...; class descriptor. It
// is -1 when s does not start with one.
func descriptorLen(s string) int {
	i := 0
	for i < len(s) && s[i] == '[' {
		i++
	}
	switch {
	case i >= len(s):
		return -1
	case strings.IndexByte("ZBSCIJFDV", s[i]) >= 0:
		return i + 1
	case s[i] == 'L':
		if end := strings.IndexByte(s[i:], ';'); end > 0 {
			return i + end + 1
		}
	}
	return -1
}

// dexdumpKey turns the symbol that dexdump prints for a method, field or type
// operand into refmodel's key for it, independently of the code under test
// but for the byte escaping of appendEscaped, which TestEscapingIsTheOneOfRefdump
// pins: Lcls;.name:(params)ret becomes Lcls;->name(params)ret, Lcls;.name:type
// becomes Lcls;->name:type, and a type stays as it is. A member name cannot
// hold a colon, so the first colon after the class ends the name.
func dexdumpKey(k kind, sym string) (string, error) {
	if k == kindType {
		if descriptorLen(sym) != len(sym) {
			return "", fmt.Errorf("type %q is not one descriptor", sym)
		}
		return string(appendEscaped(nil, []byte(sym))), nil
	}
	n := descriptorLen(sym)
	if n < 0 || n >= len(sym) || sym[n] != '.' {
		return "", fmt.Errorf("member %q does not start with its class and a dot", sym)
	}
	name, rest, ok := strings.Cut(sym[n+1:], ":")
	if !ok {
		return "", fmt.Errorf("member %q has no colon after its name", sym)
	}
	key := sym[:n] + "->" + name
	if k == kindField {
		key += ":"
	}
	return string(appendEscaped(nil, []byte(key+rest))), nil
}

// dexdumpOperandKey is the key of the symbol in the operands ops of a dexdump
// instruction line whose comment, after the kind and "@", is rest.
func dexdumpOperandKey(k kind, ops, rest string) (string, error) {
	if k == kindString {
		// <register>, "<text>"
		q := strings.IndexByte(ops, '"')
		if q < 0 || len(ops) < q+2 || !strings.HasSuffix(ops, `"`) {
			return "", errors.New("no quoted string")
		}
		raw, err := dexdumpString(ops[q+1 : len(ops)-1])
		if err != nil {
			return "", err
		}
		key, err := appendQuoted(nil, raw)
		return string(key), err
	}
	// The symbol is the last operand, or the one before the prototype of
	// invoke-polymorphic, whose comment then names a proto@ as well. No
	// descriptor or member name holds ", ".
	if strings.Contains(rest, ", proto@") {
		ops = ops[:max(strings.LastIndex(ops, ", "), 0)]
	}
	i := strings.LastIndex(ops, ", ")
	if i < 0 {
		return "", errors.New("no operand after a register")
	}
	return dexdumpKey(k, ops[i+2:])
}

// dexdumpCounts adds to want, per kind and key, the instructions of one
// dexdump -d section (one "Opened" file) that name a method@, field@, type@
// or string@ index. The keys are built from the symbols dexdump prints, not
// by resolving the index, so a fault in the code that builds refmodel's keys
// shows up as a difference. String keys go through appendQuoted, which
// TestStringsAreExactJSONLiterals pins literal by literal.
func dexdumpCounts(t *testing.T, section []byte, want *[numKinds]map[string]int) {
	t.Helper()
	kinds := map[string]kind{"method": kindMethod, "field": kindField, "type": kindType, "string": kindString}
	for _, line := range bytes.Split(section, []byte("\n")) {
		if !isInsnLine(line) {
			continue
		}
		// The comment with the index is the last " // " of the line; a string
		// operand in front of it cannot hide it.
		i := bytes.LastIndex(line, []byte(" // "))
		if i < 0 {
			continue
		}
		comment := string(line[i+4:])
		name, rest, ok := strings.Cut(comment, "@")
		if !ok {
			continue
		}
		k, ok := kinds[name]
		if !ok {
			continue
		}
		// The operands: what follows "|<code unit offset>: <mnemonic> ".
		ops := string(line[bytes.IndexByte(line, '|')+1 : i])
		_, ops, _ = strings.Cut(ops, ": ")
		_, ops, _ = strings.Cut(ops, " ")
		key, err := dexdumpOperandKey(k, ops, rest)
		if err != nil {
			t.Fatalf("dexdump line %q: %v", line, err)
		}
		(*want)[k][key]++
	}
}

// dexdumpClassLines appends to lines the class line of every class of one
// dexdump section (one "Opened" file), in its order, built from the "Class
// descriptor", "Superclass" and "Interfaces" entries dexdump prints, with
// the bytes escaped as appendEscaped escapes them. dexdump prints no
// Superclass entry for a class without one.
func dexdumpClassLines(t *testing.T, section []byte, lines *[]string) {
	t.Helper()
	quoted := func(line, prefix string) string {
		v := strings.TrimPrefix(line, prefix)
		if len(v) < 2 || v[0] != '\'' || v[len(v)-1] != '\'' {
			t.Fatalf("dexdump line %q is not %s'...'", line, prefix)
		}
		return string(appendEscaped(nil, []byte(v[1:len(v)-1])))
	}
	var class, super string
	var ifaces []string
	open, inIfaces := false, false
	flush := func() {
		if !open {
			return
		}
		l := "class " + class + " super=" + cmp.Or(super, "-") + " ifaces="
		if len(ifaces) == 0 {
			l += "-"
		}
		*lines = append(*lines, l+strings.Join(ifaces, ","))
		class, super, ifaces, open = "", "", nil, false
	}
	for _, line := range strings.Split(string(section), "\n") {
		switch {
		case strings.HasPrefix(line, "  Class descriptor  : "):
			flush()
			class, open = quoted(line, "  Class descriptor  : "), true
		case strings.HasPrefix(line, "  Superclass        : "):
			super = quoted(line, "  Superclass        : ")
		case line == "  Interfaces        -":
			inIfaces = true
		case inIfaces && strings.HasPrefix(line, "    #"):
			_, v, ok := strings.Cut(line, " : ")
			if !ok {
				t.Fatalf("dexdump interface line %q", line)
			}
			ifaces = append(ifaces, quoted(v, ""))
		default:
			inIfaces = false
		}
	}
	flush()
}

// opened splits a dexdump listing into one part per "Opened" line, the
// logical files it describes.
func opened(dump []byte) [][]byte {
	var parts [][]byte
	for _, p := range bytes.Split(dump, []byte("\nOpened '"))[1:] {
		parts = append(parts, p)
	}
	return parts
}

// dexdumpSections returns, for the logical files refmodel read from a fixture,
// the parts of their dexdump references that describe them, in the same
// order: one "Opened" part per logical file of each DEX file or archive entry.
func dexdumpSections(t *testing.T, path string, files []dexFile) [][]byte {
	t.Helper()
	var out [][]byte
	archive := strings.HasSuffix(path, ".apk")
	for i := 0; i < len(files); {
		// The logical files of one entry, and its dexdump reference.
		j := i
		for j < len(files) && files[j].entry == files[i].entry {
			j++
		}
		name := stem(path)
		if archive {
			name += "." + strings.ReplaceAll(strings.TrimSuffix(files[i].entry, ".dex"), "/", ".")
		}
		parts := opened(readRef(t, name, ".dexdump.txt"))
		if len(parts) != j-i {
			t.Fatalf("%s: dexdump opened %d files, refmodel read %d", name, len(parts), j-i)
		}
		out = append(out, parts...)
		i = j
	}
	return out
}

// Every count must equal the number of instructions that dexdump, ART's own
// disassembler, prints with that symbol, on every fixture: a check of the
// counts by a decoder that is not the one the engine uses, and of the keys by
// the text dexdump prints for the symbols.
func TestCountsEqualTheReferencesDexdumpPrints(t *testing.T) {
	for _, path := range fixtures(t) {
		t.Run(filepath.Base(path), func(t *testing.T) {
			files, m := modelOf(t, path)
			var want [numKinds]map[string]int
			for k := range want {
				want[k] = map[string]int{}
			}
			for _, part := range dexdumpSections(t, path, files) {
				dexdumpCounts(t, part, &want)
			}
			total := 0
			for k := kind(0); k < numKinds; k++ {
				for key, n := range want[k] {
					if got := m.counts[k][key]; got != n {
						t.Errorf("%s %s: refmodel counts %d, dexdump prints %d", kindNames[k], key, got, n)
					}
					total += n
				}
				for key, n := range m.counts[k] {
					if _, ok := want[k][key]; !ok {
						t.Errorf("%s %s: refmodel counts %d, dexdump prints none", kindNames[k], key, n)
					}
				}
			}
			if total != m.stats.sites {
				t.Errorf("dexdump prints %d references, refmodel counts %d", total, m.stats.sites)
			}
		})
	}
}

// Every class line, descriptor, superclass and interfaces, must be the one
// built from what dexdump prints for that class, in the same order, on every
// fixture.
func TestClassLinesAreThoseDexdumpPrints(t *testing.T) {
	ifaces, supers := 0, map[string]bool{}
	for _, path := range fixtures(t) {
		files, m := modelOf(t, path)
		var want []string
		for _, part := range dexdumpSections(t, path, files) {
			dexdumpClassLines(t, part, &want)
		}
		if len(want) != len(m.classes) {
			t.Errorf("%s: %d class lines, dexdump prints %d classes", filepath.Base(path), len(m.classes), len(want))
			continue
		}
		for i, line := range m.classes {
			if line != want[i] {
				t.Errorf("%s: class line %d is\n  %s\nfrom dexdump\n  %s", filepath.Base(path), i, line, want[i])
			}
			f := strings.Fields(want[i])
			supers[f[2]] = true
			if strings.Contains(f[3], ",") {
				ifaces++
			}
		}
	}
	// The corpus must exercise the fields, or the comparison shows little.
	if len(supers) < 10 || ifaces == 0 {
		t.Errorf("%d distinct superclasses and %d classes with several interfaces in the fixtures", len(supers), ifaces)
	}
}

// The class lines must name the classes of the fixture's refdump listing, in
// its order: both tools read the same logical files in the same order and
// escape descriptors alike.
func TestClassesAreThoseOfTheRefdumpListing(t *testing.T) {
	for _, path := range fixtures(t) {
		_, m := modelOf(t, path)
		var want []string
		for _, line := range strings.Split(string(readRef(t, stem(path), ".refdump.txt")), "\n") {
			if f := strings.Fields(line); len(f) == 3 && f[0] == "class" {
				want = append(want, f[2])
			}
		}
		var got []string
		for _, line := range m.classes {
			got = append(got, strings.Fields(line)[1])
		}
		if !reflect.DeepEqual(got, want) {
			t.Errorf("%s: %d class lines, the refdump listing has %d, or they differ", filepath.Base(path), len(got), len(want))
		}
	}
}

// Every listing must follow README.md: ASCII lines of space-separated fields
// without a space inside one, the class lines first, then the xref lines with
// a nonzero count each, in strictly increasing byte order.
func TestListingsFollowTheFormat(t *testing.T) {
	for _, path := range fixtures(t) {
		_, m := modelOf(t, path)
		listing := listingOf(t, m)
		if len(listing) > 0 && listing[len(listing)-1] != '\n' {
			t.Fatalf("%s: the listing does not end in a newline", path)
		}
		lines := strings.Split(strings.TrimSuffix(string(listing), "\n"), "\n")
		inXrefs, prev := false, ""
		for _, line := range lines {
			for i := 0; i < len(line); i++ {
				if c := line[i]; c < ' ' || c > '~' {
					t.Fatalf("%s: byte 0x%02x in %q", path, c, line)
				}
			}
			f := strings.Split(line, " ")
			if len(f) != 4 {
				t.Fatalf("%s: %d fields in %q", path, len(f), line)
			}
			switch f[0] {
			case "class":
				if inXrefs || !strings.HasPrefix(f[2], "super=") || !strings.HasPrefix(f[3], "ifaces=") ||
					f[2] == "super=" || f[3] == "ifaces=" {
					t.Fatalf("%s: bad class line %q", path, line)
				}
			case "xref":
				inXrefs = true
				if n, err := strconv.Atoi(f[3]); err != nil || n <= 0 || strconv.Itoa(n) != f[3] {
					t.Fatalf("%s: bad count in %q", path, line)
				}
				if f[1] != "field" && f[1] != "method" && f[1] != "string" && f[1] != "type" {
					t.Fatalf("%s: bad kind in %q", path, line)
				}
				if line <= prev {
					t.Fatalf("%s: %q does not follow %q", path, line, prev)
				}
				prev = line
			default:
				t.Fatalf("%s: unknown line %q", path, line)
			}
		}
	}
}

// listingLines is the listing of a fixture as a set of lines.
func listingLines(t *testing.T, name string) map[string]bool {
	t.Helper()
	_, m := modelOf(t, filepath.Join(fixturesDir, name))
	set := map[string]bool{}
	for _, l := range strings.Split(string(listingOf(t, m)), "\n") {
		set[l] = true
	}
	return set
}

func TestEveryLogicalFileOfAContainerIsRead(t *testing.T) {
	files, m := modelOf(t, filepath.Join(fixturesDir, "external-container041.dex"))
	var labels []string
	for _, f := range files {
		labels = append(labels, f.label)
	}
	if want := []string{"external-container041.dex#0", "external-container041.dex#1"}; !reflect.DeepEqual(labels, want) {
		t.Fatalf("logical files %v, want %v", labels, want)
	}
	if len(m.classes) != 13+728 {
		t.Fatalf("%d class lines, want the 13 + 728 of the two logical files", len(m.classes))
	}
}

func TestNamesAndStringsSurviveIntact(t *testing.T) {
	v040 := listingLines(t, "smali-v040.dex")
	for _, line := range []string{
		`xref field Lfx/smali/v040/Names;->a\x20b:I 9`,
		`xref field Lfx/smali/v040/Names;->\x20:I 1`,
		`xref method Lfx/smali/v040/Names;->m\xe2\x80\x81n(I)I 1`,
	} {
		if !v040[line] {
			t.Errorf("smali-v040: no line %s", line)
		}
	}
	strs := listingLines(t, "smali-strings.dex")
	for _, line := range []string{
		`xref string "\ud800" 1`,
		`xref string "\udc00" 1`,
		`xref string "\ude00\ud83d" 1`,
		`xref string "a\u0000b" 1`,
		`xref string "\u0020" 1`,
	} {
		if !strs[line] {
			t.Errorf("smali-strings: no line %s", line)
		}
	}
}

// The model of an archive is the sum of its DEX files: a key two entries
// reference has the sum of their counts.
func TestCountsAddUpAcrossDexFiles(t *testing.T) {
	files, m := modelOf(t, filepath.Join(fixturesDir, "external-multidex.apk"))
	if len(files) != 2 {
		t.Fatalf("%d DEX files in external-multidex.apk, want 2", len(files))
	}
	var sum [numKinds]map[string]int
	for k := range sum {
		sum[k] = map[string]int{}
	}
	shared := 0
	for _, f := range files {
		one, err := build(context.Background(), []dexFile{f})
		if err != nil {
			t.Fatal(err)
		}
		for k := range one.counts {
			for key, n := range one.counts[k] {
				if sum[k][key] != 0 {
					shared++
				}
				sum[k][key] += n
			}
		}
	}
	if !reflect.DeepEqual(sum, m.counts) {
		t.Fatal("the counts of the archive are not the sums of its DEX files' counts")
	}
	if shared == 0 {
		t.Fatal("no key is referenced from both DEX files, so the test shows nothing")
	}
}

func Example_listing() {
	files, err := load(tinyDex)
	if err != nil {
		fmt.Println(err)
		return
	}
	m, err := build(context.Background(), files)
	if err != nil {
		fmt.Println(err)
		return
	}
	w := bufio.NewWriter(os.Stdout)
	writeListing(w, m)
	w.Flush()
	// Output:
	// class Lfixtures/tiny/Hello; super=Ljava/lang/Object; ifaces=-
	// xref field Ljava/lang/System;->out:Ljava/io/PrintStream; 1
	// xref method Ljava/io/PrintStream;->println(Ljava/lang/String;)V 1
	// xref method Ljava/lang/Object;-><init>()V 1
	// xref string "hello" 1
}

// patched is a copy of b with the little-endian u32 v written at off.
func patched(b []byte, off int, v uint32) []byte {
	out := bytes.Clone(b)
	binary.LittleEndian.PutUint32(out[off:], v)
	return out
}

// loadBytes runs load on data written to a file named name.
func loadBytes(t *testing.T, name string, data []byte) ([]dexFile, error) {
	t.Helper()
	p := filepath.Join(t.TempDir(), name)
	if err := os.WriteFile(p, data, 0o644); err != nil {
		t.Fatal(err)
	}
	return load(p)
}

// The headers are checked as dexrs_format::Header::parse and
// container_sections check them, so refmodel refuses the files that
// dexrs-container refuses and reads the ones it reads.
func TestHeadersAreCheckedAsDexrsFormatChecksThem(t *testing.T) {
	tiny, err := os.ReadFile(tinyDex)
	if err != nil {
		t.Fatal(err)
	}
	c041, err := os.ReadFile(filepath.Join(fixturesDir, "external-container041.dex"))
	if err != nil {
		t.Fatal(err)
	}
	second := int(binary.LittleEndian.Uint32(c041[0x20:])) // the second header follows the first file
	if second <= 0x78 || second >= len(c041) {
		t.Fatalf("external-container041.dex: first file_size %d", second)
	}
	version := func(b []byte, at int, v string) []byte {
		out := bytes.Clone(b)
		copy(out[at+4:], v)
		return out
	}
	zeros := append([]byte("dex\n035\x00"), make([]byte, 120)...)
	longer := append(bytes.Clone(c041), make([]byte, 16)...)
	for _, c := range []struct {
		what string
		data []byte
		want string // part of the error; empty when the file must load
	}{
		{"version 036", version(tiny, 0, "036"), "unsupported DEX version 036"},
		{"version 042", version(tiny, 0, "042"), "unsupported DEX version 042"},
		{"version 03x", version(tiny, 0, "03x"), "bad magic"},
		{"header_size 0x80", patched(tiny, 0x24, 0x80), "bad header_size 0x80, expected 0x70"},
		{"endian_tag 0", patched(tiny, 0x28, 0), "bad endian_tag 0x00000000"},
		{"byte-swapped endian_tag", patched(tiny, 0x28, 0x78563412), "bad endian_tag 0x78563412"},
		{"file_size 16", patched(tiny, 0x20, 16), "file_size 16 is not sane"},
		{"file_size past the end", patched(tiny, 0x20, uint32(len(tiny)+1)), "is not sane"},
		{"a truncated header", tiny[:0x60], "truncated header"},
		{"the magic and zeros", zeros, "bad header_size 0x0, expected 0x70"},
		{"trailing bytes", append(bytes.Clone(tiny), make([]byte, 100)...), ""},
		{"first header_size 0x80", patched(c041, 0x24, 0x80), "at 0x0: bad header_size 0x80, expected 0x78"},
		{"second header_size 0x80", patched(c041, second+0x24, 0x80), fmt.Sprintf("at 0x%x: bad header_size 0x80", second)},
		{"second header_offset", patched(c041, second+0x74, 0x1234), "claims header_offset 0x1234"},
		{"second header of version 040", version(c041, second, "040"), "bad header_size 0x78, expected 0x70"},
		{"second endian_tag", patched(c041, second+0x28, 0), "bad endian_tag"},
		{"container_size 0", patched(c041, 0x70, 0), "container_size 0 does not hold"},
		{"container_size below the first file", patched(c041, 0x70, uint32(second-1)), "does not hold"},
		{"container_size past the end", patched(c041, 0x70, uint32(len(c041)+1)), "does not hold"},
		{"two container sizes", patched(longer, second+0x70, uint32(len(longer))), "where the first header has"},
		{"container trailing bytes", longer, ""},
	} {
		files, err := loadBytes(t, "x.dex", c.data)
		switch {
		case c.want == "" && err != nil:
			t.Errorf("%s: %v", c.what, err)
		case c.want == "":
			if _, err := build(context.Background(), files); err != nil {
				t.Errorf("%s: %v", c.what, err)
			}
		case err == nil:
			t.Errorf("%s: read %d logical files, want an error with %q", c.what, len(files), c.want)
		case !errors.Is(err, errHeader) || !strings.Contains(err.Error(), c.want):
			t.Errorf("%s: %v, want an error with %q", c.what, err, c.want)
		}
	}
}

// rawEntry describes one entry of a hand-made archive.
type rawEntry struct {
	name   string
	data   []byte // the entry's data, deflated when deflate is set
	size   uint64 // the declared uncompressed size; len(data) when 0 and not deflated
	method uint16
}

// archiveOf writes an archive whose central directory declares what the
// entries say, whatever their data holds.
func archiveOf(t *testing.T, entries ...rawEntry) []byte {
	t.Helper()
	var buf bytes.Buffer
	zw := zip.NewWriter(&buf)
	for _, e := range entries {
		data := e.data
		size := e.size
		if e.method == zip.Deflate {
			var z bytes.Buffer
			fw, err := flate.NewWriter(&z, flate.BestCompression)
			if err != nil {
				t.Fatal(err)
			}
			fw.Write(e.data)
			fw.Close()
			data = z.Bytes()
			if size == 0 {
				size = uint64(len(e.data))
			}
		} else if size == 0 {
			size = uint64(len(data))
		}
		w, err := zw.CreateRaw(&zip.FileHeader{
			Name: e.name, Method: e.method, CRC32: crc32.ChecksumIEEE(e.data),
			CompressedSize64: uint64(len(data)), UncompressedSize64: size,
		})
		if err != nil {
			t.Fatal(err)
		}
		w.Write(data)
	}
	if err := zw.Close(); err != nil {
		t.Fatal(err)
	}
	return buf.Bytes()
}

// The DEX entries of an archive are held to dexrs-container's default
// ZipLimits before they are inflated, and to their declared sizes while they
// are.
func TestArchiveEntriesAreHeldToTheContainerLimits(t *testing.T) {
	tiny, err := os.ReadFile(tinyDex)
	if err != nil {
		t.Fatal(err)
	}
	padded := func(n int) []byte { return append(bytes.Clone(tiny), make([]byte, n-len(tiny))...) }
	// tiny followed by 1.5 MiB that deflate cannot shrink.
	noise := append(bytes.Clone(tiny), make([]byte, 3<<19)...)
	for i, x := len(tiny), uint32(1); i < len(noise); i++ {
		x ^= x << 13
		x ^= x >> 17
		x ^= x << 5
		noise[i] = byte(x)
	}
	var many []rawEntry
	for i := 1; i <= 9; i++ {
		name := "classes.dex"
		if i > 1 {
			name = fmt.Sprintf("classes%d.dex", i)
		}
		many = append(many, rawEntry{name: name, data: nil, size: maxEntrySize, method: zip.Store})
	}
	for _, c := range []struct {
		what    string
		entries []rawEntry
		want    string // part of the error; empty when the archive must load
	}{
		{"a stored and a deflated entry", []rawEntry{
			{name: "classes.dex", data: tiny, method: zip.Store},
			{name: "classes2.dex", data: padded(1 << 20), method: zip.Deflate}}, ""},
		{"an entry past the size limit", []rawEntry{
			{name: "classes.dex", data: tiny, size: maxEntrySize + 1, method: zip.Store}},
			"536870913 bytes, more than the 536870912 an entry may hold"},
		{"an entry that inflates more than 100 times", []rawEntry{
			{name: "classes.dex", data: padded(2 << 20), method: zip.Deflate}},
			"more than 100 times as many"},
		{"an incompressible deflated entry past the floor", []rawEntry{
			{name: "classes.dex", data: noise, method: zip.Deflate}}, ""},
		{"entries that inflate more than 100 times together", []rawEntry{
			{name: "classes.dex", data: padded(1 << 20), method: zip.Deflate},
			{name: "classes2.dex", data: padded(1 << 20), method: zip.Deflate},
			{name: "classes3.dex", data: padded(1 << 20), method: zip.Deflate}},
			"the deflated DEX entries inflate to 3145728 bytes"},
		{"entries past the total limit", many, "classes9.dex: the DEX entries hold more than 4294967296 bytes"},
		{"a deflated entry longer than it declares", []rawEntry{
			{name: "classes.dex", data: padded(4096), size: 2048, method: zip.Deflate}}, "classes.dex: zip:"},
		{"a stored entry shorter than it declares", []rawEntry{
			{name: "classes.dex", data: tiny, size: uint64(len(tiny)) + 1, method: zip.Store}}, "classes.dex: "},
		{"an entry that does not match its CRC-32", []rawEntry{
			{name: "classes.dex", data: tiny, method: zip.Store},
			{name: "classes2.dex", data: tiny[:len(tiny)-1], size: uint64(len(tiny)) - 1, method: zip.Store}},
			"classes2.dex: zip: checksum error"},
	} {
		apk := archiveOf(t, c.entries...)
		if c.what == "an entry that does not match its CRC-32" {
			// Make the stored CRC-32 that of the whole file, so the data differs.
			apk = bytes.ReplaceAll(apk, binary.LittleEndian.AppendUint32(nil, crc32.ChecksumIEEE(tiny[:len(tiny)-1])),
				binary.LittleEndian.AppendUint32(nil, crc32.ChecksumIEEE(tiny)))
		}
		files, err := loadBytes(t, "x.apk", apk)
		switch {
		case c.want == "" && err != nil:
			t.Errorf("%s: %v", c.what, err)
		case c.want == "" && len(files) != len(c.entries):
			t.Errorf("%s: %d logical files", c.what, len(files))
		case c.want != "" && (err == nil || !strings.Contains(err.Error(), c.want)):
			t.Errorf("%s: %v, want an error with %q", c.what, err, c.want)
		}
	}
	if n := distinctBytes([][2]uint64{{10, 20}, {0, 5}, {15, 30}, {30, 30}, {40, 41}}); n != 5+20+1 {
		t.Errorf("distinct bytes of the spans: %d, want 26", n)
	}
}

// replaceBudget makes indexOf use b for the rest of the test.
func replaceBudget(t *testing.T, b func(int) uint64) {
	saved := codeBudget
	t.Cleanup(func() { codeBudget = saved })
	codeBudget = b
}

// The methods of a logical file may list at most codeBudget code units, each
// listing of a shared code item counted, which dexdump confirms; past it
// refmodel refuses the file before the sweep.
func TestCodeBeyondTheBudgetIsRefused(t *testing.T) {
	if got := codeBudget(1000); got != 2000+1<<20 {
		t.Fatalf("codeBudget(1000) = %d", got)
	}
	// external-v041 lists 784 methods with code over 773 code items.
	path := filepath.Join(fixturesDir, "external-v041.dex")
	files, err := load(path)
	if err != nil {
		t.Fatal(err)
	}
	var units uint64
	for _, line := range strings.Split(string(readRef(t, "external-v041", ".dexdump.txt")), "\n") {
		if v, ok := strings.CutPrefix(line, "      insns size    : "); ok {
			n, err := strconv.ParseUint(strings.TrimSuffix(v, " 16-bit code units"), 10, 32)
			if err != nil {
				t.Fatalf("dexdump line %q", line)
			}
			units += n
		}
	}
	if units == 0 {
		t.Fatal("no insns size lines in the dexdump reference")
	}
	replaceBudget(t, func(size int) uint64 {
		if size != files[0].size {
			t.Errorf("budget asked for %d bytes, the file has %d", size, files[0].size)
		}
		return units
	})
	if _, err := build(context.Background(), files); err != nil {
		t.Fatalf("at the budget: %v", err)
	}
	replaceBudget(t, func(int) uint64 { return units - 1 })
	_, err = build(context.Background(), files)
	if want := fmt.Sprintf("the methods list %d code units, more than the %d", units, units-1); err == nil || !strings.Contains(err.Error(), want) {
		t.Fatalf("past the budget: %v, want an error with %q", err, want)
	}
}

// A class defined in two DEX files has a line for each definition, with that
// definition's own supertypes, in load order. So the first line of a
// descriptor is the definition that wins, which is the line README.md says
// the subclass and implementer sets are read from.
func TestEveryDefinitionHasItsOwnLineInLoadOrder(t *testing.T) {
	zr, err := zip.OpenReader(filepath.Join(fixturesDir, "external-multidex.apk"))
	if err != nil {
		t.Fatal(err)
	}
	defer zr.Close()
	dex := map[string][]byte{}
	for _, f := range zr.File {
		rc, err := f.Open()
		if err != nil {
			t.Fatal(err)
		}
		dex[f.Name], err = io.ReadAll(rc)
		rc.Close()
		if err != nil {
			t.Fatal(err)
		}
	}
	// Make the second definition of Dup extend Callee.
	second := dex["classes2.dex"]
	f, err := dexfile.Parse(second)
	if err != nil {
		t.Fatal(err)
	}
	typeIdx := func(desc string) uint32 {
		for i := range f.TypeIDs {
			if b, err := appendType(nil, f, uint32(i)); err == nil && string(b) == desc {
				return uint32(i)
			}
		}
		t.Fatalf("no type %s in classes2.dex", desc)
		return 0
	}
	dup, callee := typeIdx("Lfixtures/multidex/Dup;"), typeIdx("Lfixtures/multidex/Callee;")
	found := false
	for ci, cd := range f.ClassDefs {
		if cd.ClassIdx == dup {
			binary.LittleEndian.PutUint32(second[int(f.Header.ClassDefsOff)+32*ci+8:], callee)
			found = true
		}
	}
	if !found {
		t.Fatal("no class_def of Dup in classes2.dex")
	}
	apk := archiveOf(t, rawEntry{name: "classes.dex", data: dex["classes.dex"], method: zip.Store},
		rawEntry{name: "classes2.dex", data: second, method: zip.Store})
	files, err := loadBytes(t, "x.apk", apk)
	if err != nil {
		t.Fatal(err)
	}
	m, err := build(context.Background(), files)
	if err != nil {
		t.Fatal(err)
	}
	var lines []string
	for _, l := range m.classes {
		if strings.HasPrefix(l, "class Lfixtures/multidex/Dup; ") {
			lines = append(lines, l)
		}
	}
	want := []string{
		"class Lfixtures/multidex/Dup; super=Ljava/lang/Object; ifaces=-",
		"class Lfixtures/multidex/Dup; super=Lfixtures/multidex/Callee; ifaces=-",
	}
	if !reflect.DeepEqual(lines, want) {
		t.Fatalf("the lines of Dup are %q, want %q", lines, want)
	}
}
