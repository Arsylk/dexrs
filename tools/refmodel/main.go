// Command refmodel prints the class definitions and the reference counts of
// an APK, a DEX file or a DEX 041 container: one line per class definition
// with its superclass and interfaces, then one line per method, field, string
// and type that instructions reference, with the number of instructions that
// reference it. The counts come from the per-DEX reverse-reference index of
// the dex-mcp engine (github.com/arsylk/dex-mcp/index).
//
// dexrs-model prints the same listing from its program model and compares
// the two (crates/dexrs-model/tests/refmodel_diff.rs). The format is
// specified in README.md; keep the two in step.
//
// Usage:
//
//	refmodel [-o file] [-q] path
//
// path is a DEX file, a DEX 041 container or a ZIP archive (APK, JAR) whose
// classes.dex, classes2.dex, ... are read in load order. A summary with
// counts and the elapsed time goes to standard error unless -q is given.
package main

import (
	"archive/zip"
	"bufio"
	"bytes"
	"context"
	"encoding/binary"
	"errors"
	"flag"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"sort"
	"strconv"
	"strings"
	"time"

	"github.com/arsylk/dex-mcp/index"
	"github.com/arsylk/dexfile"
)

func main() {
	out := flag.String("o", "", "write the listing to `file` instead of standard output")
	quiet := flag.Bool("q", false, "do not print the summary to standard error")
	flag.Usage = func() {
		fmt.Fprintf(flag.CommandLine.Output(), "usage: refmodel [-o file] [-q] path\n")
		flag.PrintDefaults()
	}
	flag.Parse()
	if flag.NArg() != 1 {
		flag.Usage()
		os.Exit(2)
	}
	if err := run(*out, *quiet, flag.Arg(0)); err != nil {
		fmt.Fprintf(os.Stderr, "refmodel: %v\n", err)
		os.Exit(1)
	}
}

// create opens the file named by -o; the tests replace it.
var create = func(name string) (io.WriteCloser, error) { return os.Create(name) }

// run writes the listing of path to out, or to standard output when out is
// empty. The whole input is read and counted before anything is written, so a
// defective input leaves no output file. A listing written to a file is
// complete only when every write and the final Close succeed, so the first of
// their errors is the result, and a file that is not complete is removed
// rather than left behind as if it were.
func run(out string, quiet bool, path string) (err error) {
	start := time.Now()
	files, err := load(path)
	if err != nil {
		return fmt.Errorf("%s: %w", path, err)
	}
	m, err := build(context.Background(), files)
	if err != nil {
		return fmt.Errorf("%s: %w", path, err)
	}
	dst := io.Writer(os.Stdout)
	if out != "" {
		f, cerr := create(out)
		if cerr != nil {
			return cerr
		}
		defer func() {
			if cerr := f.Close(); err == nil {
				err = cerr
			}
			if err != nil {
				os.Remove(out)
			}
		}()
		dst = f
	}
	w := bufio.NewWriterSize(dst, 1<<20)
	lines := writeListing(w, m)
	if err := w.Flush(); err != nil {
		return err
	}
	if !quiet {
		fmt.Fprintf(os.Stderr,
			"refmodel: %d dex files, %d classes, %d methods with code, %d referencing instructions, %d xref lines in %d ms\n",
			m.stats.dexFiles, len(m.classes), m.stats.methodsWithCode, m.stats.sites, lines,
			time.Since(start).Milliseconds())
	}
	return nil
}

// dexFile is one logical DEX file of the input: a DEX file, one logical file
// of a DEX 041 container, or either of them inside an archive.
type dexFile struct {
	entry   string // archive entry name, or the input's file name
	section int    // position within a DEX 041 container, 0 otherwise
	label   string // entry, with #section appended when the container holds several files
	size    int    // bytes of the buffer the file is read from: the DEX file, container or entry
	f       *dexfile.File
}

// load reads the logical DEX files of path in load order.
func load(path string) ([]dexFile, error) {
	data, err := os.ReadFile(path)
	if err != nil {
		return nil, err
	}
	if bytes.HasPrefix(data, []byte("dex\n")) {
		return sections(filepath.Base(path), data)
	}
	zr, err := zip.NewReader(bytes.NewReader(data), int64(len(data)))
	if err != nil {
		return nil, fmt.Errorf("neither a DEX file nor a ZIP archive: %w", err)
	}
	entries, err := dexEntries(zr)
	if err != nil {
		return nil, err
	}
	if err := checkLimits(entries); err != nil {
		return nil, err
	}
	var out []dexFile
	for _, e := range entries {
		b, err := readEntry(e)
		if err != nil {
			return nil, fmt.Errorf("%s: %w", e.Name, err)
		}
		files, err := sections(e.Name, b)
		if err != nil {
			return nil, err
		}
		out = append(out, files...)
	}
	return out, nil
}

// The default limits of dexrs-container (ZipLimits::DEFAULT), which refmodel
// applies to the DEX entries of an archive before it inflates any of them.
const (
	maxEntrySize uint64 = 512 << 20 // uncompressed bytes of one entry
	maxRatio     uint64 = 100       // uncompressed bytes per compressed byte of a deflated entry
	ratioFloor   uint64 = 1 << 20   // a deflated entry up to this size is exempt from the ratio
	maxTotalSize uint64 = 4 << 30   // uncompressed bytes of all the entries together
)

// checkLimits applies dexrs-container's default ZipLimits to the chosen DEX
// entries, from the sizes the central directory declares, before any of them
// is read: an entry holds at most maxEntrySize bytes; a deflated entry of
// more than ratioFloor bytes inflates at most maxRatio times; the deflated
// entries together inflate to at most ratioFloor plus maxRatio times their
// compressed bytes, bytes that several entries share counted once; and all
// of them hold at most maxTotalSize bytes. readEntry then holds each entry to
// its declared size.
func checkLimits(entries []*zip.File) error {
	var total, inflated uint64
	var spans [][2]uint64
	for _, e := range entries {
		size, packed := e.UncompressedSize64, e.CompressedSize64
		if size > maxEntrySize {
			return fmt.Errorf("%s: %d bytes, more than the %d an entry may hold", e.Name, size, maxEntrySize)
		}
		if e.Method == zip.Deflate {
			// size is at most maxEntrySize, so packed*maxRatio cannot overflow
			// while packed < size.
			if size > ratioFloor && packed < size && size > packed*maxRatio {
				return fmt.Errorf("%s: %d compressed bytes inflate to %d, more than %d times as many",
					e.Name, packed, size, maxRatio)
			}
			at, err := e.DataOffset()
			if err != nil {
				return fmt.Errorf("%s: %w", e.Name, err)
			}
			if at < 0 || uint64(at) > ^uint64(0)-packed {
				return fmt.Errorf("%s: the compressed data does not fit in the archive", e.Name)
			}
			spans = append(spans, [2]uint64{uint64(at), uint64(at) + packed})
			inflated += size
		}
		total += size
		if total > maxTotalSize {
			return fmt.Errorf("%s: the DEX entries hold more than %d bytes together", e.Name, maxTotalSize)
		}
	}
	// inflated is at most maxTotalSize here: once packed*maxRatio reaches it
	// the limit cannot be passed, and below that the product cannot overflow.
	packed := distinctBytes(spans)
	if packed < maxTotalSize/maxRatio && inflated > ratioFloor+packed*maxRatio {
		return fmt.Errorf("the deflated DEX entries inflate to %d bytes from %d distinct compressed bytes, more than %d plus %d times as many",
			inflated, packed, ratioFloor, maxRatio)
	}
	return nil
}

// distinctBytes is the number of bytes the spans [start, end) cover, each
// byte counted once however many spans hold it.
func distinctBytes(spans [][2]uint64) uint64 {
	sort.Slice(spans, func(i, j int) bool { return spans[i][0] < spans[j][0] })
	var n, reached uint64
	for _, s := range spans {
		start := max(s[0], reached)
		if s[1] > start {
			n += s[1] - start
			reached = s[1]
		}
	}
	return n
}

// readEntry inflates an entry that checkLimits accepted. It reads at most one
// byte past the declared size, so an entry whose data holds more cannot make
// it allocate more. archive/zip reports such an entry, one that holds less
// and a CRC-32 mismatch when the data ends.
func readEntry(e *zip.File) ([]byte, error) {
	rc, err := e.Open()
	if err != nil {
		return nil, err
	}
	defer rc.Close()
	b, err := io.ReadAll(io.LimitReader(rc, int64(e.UncompressedSize64)+1))
	if err != nil {
		return nil, err
	}
	if n := uint64(len(b)); n > e.UncompressedSize64 {
		return nil, fmt.Errorf("the data holds more than the %d bytes the entry declares", e.UncompressedSize64)
	} else if n < e.UncompressedSize64 {
		return nil, fmt.Errorf("the data holds %d bytes, the entry declares %d", n, e.UncompressedSize64)
	}
	return b, nil
}

// sections parses every logical DEX file of data, the bytes of a DEX file or
// a DEX 041 container named name, at the header offsets that
// containerSections finds. A container's files are parsed over the whole
// buffer, since their offsets are relative to its start.
func sections(name string, data []byte) ([]dexFile, error) {
	offs, err := containerSections(data)
	if err != nil {
		return nil, fmt.Errorf("%s: %w", name, err)
	}
	out := make([]dexFile, 0, len(offs))
	for i, off := range offs {
		label := name
		if len(offs) > 1 {
			label = name + "#" + strconv.Itoa(i)
		}
		f, err := dexfile.ParseAt(data, off)
		if err != nil {
			return nil, fmt.Errorf("%s: %w", label, err)
		}
		out = append(out, dexFile{entry: name, section: i, label: label, size: len(data), f: f})
	}
	return out, nil
}

// errHeader marks the errors of the header checks.
var errHeader = errors.New("bad header")

// header holds the fields of a header_item that the walk over the logical
// files needs.
type header struct {
	container     bool   // version 041, with container_size and header_offset
	fileSize      uint32 // the logical file's size
	containerSize uint32 // the container's size, file_size before version 041
}

// parseHeader checks the header_item at offset at of data as
// dexrs_format::Header::parse does: the magic with one of the versions 035
// and 037 to 041; the whole header inside data; header_size 0x70, or 0x78 for
// version 041; endian_tag 0x12345678; a file_size from header_size up to the
// bytes from at to the end of data; and for version 041 a header_offset equal
// to at and a container_size within data that holds the logical file. A
// header of an earlier version is accepted only at offset 0.
func parseHeader(data []byte, at uint64) (header, error) {
	fail := func(format string, args ...any) (header, error) {
		return header{}, fmt.Errorf("%w at 0x%x: %s", errHeader, at, fmt.Sprintf(format, args...))
	}
	if at > uint64(len(data)) || uint64(len(data))-at < 8 {
		return fail("truncated magic")
	}
	h := data[at:]
	digit := func(c byte) bool { return c >= '0' && c <= '9' }
	if !bytes.HasPrefix(h, []byte("dex\n")) || h[7] != 0 || !digit(h[4]) || !digit(h[5]) || !digit(h[6]) {
		return fail("bad magic %q", h[:8])
	}
	version := string(h[4:7])
	var size uint32
	switch version {
	case "035", "037", "038", "039", "040":
		size = 0x70
	case "041":
		size = 0x78
	default:
		return fail("unsupported DEX version %s", version)
	}
	if uint64(len(h)) < uint64(size) {
		return fail("truncated header: %d bytes, version %s needs 0x%x", len(h), version, size)
	}
	u32 := func(off int) uint32 { return binary.LittleEndian.Uint32(h[off:]) }
	fileSize, headerSize, endian := u32(0x20), u32(0x24), u32(0x28)
	if headerSize != size {
		return fail("bad header_size 0x%x, expected 0x%x", headerSize, size)
	}
	if endian != 0x12345678 {
		return fail("bad endian_tag 0x%08x", endian)
	}
	if fileSize < headerSize || uint64(fileSize) > uint64(len(h)) {
		return fail("file_size %d is not sane for %d available bytes", fileSize, len(h))
	}
	if size == 0x70 {
		if at != 0 {
			return fail("a version %s header can only start the file", version)
		}
		return header{fileSize: fileSize, containerSize: fileSize}, nil
	}
	containerSize, headerOffset := u32(0x70), u32(0x74)
	if uint64(headerOffset) != at {
		return fail("the header claims header_offset 0x%x", headerOffset)
	}
	if uint64(containerSize) > uint64(len(data)) || at+uint64(fileSize) > uint64(containerSize) {
		return fail("container_size %d does not hold the logical file in %d available bytes",
			containerSize, len(data))
	}
	return header{container: true, fileSize: fileSize, containerSize: containerSize}, nil
}

// containerSections returns the header offsets of the logical DEX files of
// data, walked as dexrs_format::container_sections walks them: a file of a
// version before 041 is one logical file at offset 0; in a version 041
// container the next header follows the end of the previous logical file
// until the first header's container_size is reached, and every header must
// pass parseHeader and name the same container_size.
func containerSections(data []byte) ([]uint32, error) {
	first, err := parseHeader(data, 0)
	if err != nil {
		return nil, err
	}
	if !first.container {
		return []uint32{0}, nil
	}
	var out []uint32
	for at := uint64(0); at < uint64(first.containerSize); {
		h := first
		if at != 0 {
			if h, err = parseHeader(data, at); err != nil {
				return nil, err
			}
		}
		if h.containerSize != first.containerSize {
			return nil, fmt.Errorf("%w at 0x%x: container_size %d, where the first header has %d",
				errHeader, at, h.containerSize, first.containerSize)
		}
		out = append(out, uint32(at))
		at += uint64(h.fileSize)
	}
	return out, nil
}

// classesDexNumber is the position of a multidex entry name in load order:
// classes.dex is 1, classesN.dex is N for N of 2 or more written without a
// leading zero. Any other name is not a multidex entry. This mirrors
// classes_dex_number in dexrs-container and tools/refdump.
func classesDexNumber(name string) (uint32, bool) {
	digits, ok := strings.CutPrefix(name, "classes")
	if !ok {
		return 0, false
	}
	digits, ok = strings.CutSuffix(digits, ".dex")
	if !ok {
		return 0, false
	}
	if digits == "" {
		return 1, true
	}
	if digits[0] == '0' {
		return 0, false
	}
	var n uint32
	for i := 0; i < len(digits); i++ {
		c := digits[i]
		if c < '0' || c > '9' {
			return 0, false
		}
		d := uint32(c - '0')
		if n > (^uint32(0)-d)/10 {
			return 0, false
		}
		n = n*10 + d
	}
	return n, n >= 2
}

// dexEntries selects the DEX entries of an archive in load order, as
// Artifact::dex_entries in dexrs-container and tools/refdump do: the
// top-level multidex entries in numeric order, or, when there are none, the
// multidex entries of subdirectories ordered by directory and then number.
func dexEntries(zr *zip.Reader) ([]*zip.File, error) {
	type candidate struct {
		dir    string
		number uint32
		file   *zip.File
	}
	var top, nested []candidate
	for _, f := range zr.File {
		if strings.HasSuffix(f.Name, "/") {
			continue
		}
		dir, base := "", f.Name
		if i := strings.LastIndexByte(f.Name, '/'); i >= 0 {
			dir, base = f.Name[:i+1], f.Name[i+1:]
		}
		n, ok := classesDexNumber(base)
		if !ok {
			continue
		}
		c := candidate{dir, n, f}
		if dir == "" {
			top = append(top, c)
		} else {
			nested = append(nested, c)
		}
	}
	chosen := top
	if len(chosen) == 0 {
		chosen = nested
	}
	sort.SliceStable(chosen, func(i, j int) bool {
		if chosen[i].dir != chosen[j].dir {
			return chosen[i].dir < chosen[j].dir
		}
		return chosen[i].number < chosen[j].number
	})
	out := make([]*zip.File, 0, len(chosen))
	for i, c := range chosen {
		if i > 0 && chosen[i-1].dir == c.dir && chosen[i-1].number == c.number {
			return nil, fmt.Errorf("%s: duplicate entry", c.file.Name)
		}
		out = append(out, c.file)
	}
	return out, nil
}

// kind is a kind of referenced symbol. The constants are in the order of the
// listing, which is the byte order of their names.
type kind int

const (
	kindField kind = iota
	kindMethod
	kindString
	kindType
	numKinds
)

// kindNames are the names the listing gives the kinds.
var kindNames = [numKinds]string{"field", "method", "string", "type"}

// refKinds are the index's reference kinds of the listing's kinds.
var refKinds = [numKinds]dexfile.RefKind{dexfile.RefField, dexfile.RefMethod, dexfile.RefString, dexfile.RefType}

// model is what the listing prints: the class lines in load order and the
// number of referencing instructions per kind and key.
type model struct {
	classes []string
	counts  [numKinds]map[string]int
	stats   struct {
		dexFiles, methodsWithCode, sites int
	}
}

// build indexes every logical file with the dex-mcp index and collects the
// class lines and the reference counts of all of them.
func build(ctx context.Context, files []dexFile) (*model, error) {
	m := &model{}
	for k := range m.counts {
		m.counts[k] = map[string]int{}
	}
	var line []byte
	for _, df := range files {
		ix, err := indexOf(ctx, df)
		if err != nil {
			return nil, err
		}
		f := df.f
		m.stats.dexFiles++
		for ci := range f.ClassDefs {
			if line, err = appendClassLine(line[:0], f, uint32(ci)); err != nil {
				return nil, fmt.Errorf("%s: class_def %d: %w", df.label, ci, err)
			}
			m.classes = append(m.classes, string(line))
		}
		for i := range ix.Methods {
			if ix.Methods[i].Enc.CodeOff != 0 {
				m.stats.methodsWithCode++
			}
		}
		keys := 0
		for k := kind(0); k < numKinds; k++ {
			for i, n := 0, tableLen(f, refKinds[k]); i < n; i++ {
				c := len(ix.Xrefs(refKinds[k], uint32(i)))
				if c == 0 {
					continue
				}
				keys++
				if line, err = appendKey(line[:0], f, k, uint32(i)); err != nil {
					return nil, fmt.Errorf("%s: %s %d: %w", df.label, kindNames[k], i, err)
				}
				m.counts[k][string(line)] += c
				m.stats.sites += c
			}
		}
		// The index keeps a site under whatever index the instruction names. A
		// site outside its table would be missing from the counts above, so
		// every key the index holds must be one of the table entries.
		for _, rk := range []dexfile.RefKind{dexfile.RefProto, dexfile.RefCallSite, dexfile.RefMethodHandle} {
			for i, n := 0, tableLen(f, rk); i < n; i++ {
				if len(ix.Xrefs(rk, uint32(i))) != 0 {
					keys++
				}
			}
		}
		if n := ix.XrefCount(); n != keys {
			return nil, fmt.Errorf("%s: %d referenced table entries, but the index holds %d: an instruction names an index outside its table", df.label, keys, n)
		}
	}
	return m, nil
}

// codeBudget is the most code units that the sweep of BuildXrefs may visit
// in a logical file read from a buffer of size bytes: twice size, plus
// 1,048,576. The index keeps one site per referencing instruction per method
// that lists the code, so a code item listed by many methods would cost
// memory for each listing; without shared code items a file holds at most
// half a code unit per byte. The tests replace it.
var codeBudget = func(size int) uint64 { return 2*uint64(size) + 1<<20 }

// indexOf builds the dex-mcp index of one logical file and its reverse
// references, and fails when a part of the file that the counts need cannot
// be read: a class_data_item, a code item or an instruction. It also fails,
// before the sweep, when the methods list more code than codeBudget allows.
func indexOf(ctx context.Context, df dexFile) (ix *index.Index, err error) {
	defer func() {
		// The index is not written for hostile input; a panic is an error.
		if r := recover(); r != nil {
			ix, err = nil, fmt.Errorf("%s: the dex-mcp index failed: %v", df.label, r)
		}
	}()
	f := df.f
	for ci := range f.ClassDefs {
		if err := f.ClassDataError(uint32(ci)); err != nil {
			return nil, fmt.Errorf("%s: class_def %d: %w", df.label, ci, err)
		}
	}
	ix = index.Build(f)
	// The units BuildXrefs will sweep: the code of every method with code,
	// once per listing. f.Code parses each code item once and BuildXrefs
	// reuses it; one that cannot be read is reported after the sweep.
	var units uint64
	for i := range ix.Methods {
		if off := ix.Methods[i].Enc.CodeOff; off != 0 {
			if code, err := f.Code(off); err == nil {
				units += uint64(code.InsnsSize)
			}
		}
	}
	if limit := codeBudget(df.size); units > limit {
		return nil, fmt.Errorf("%s: the methods list %d code units, more than the %d that refmodel sweeps in %d bytes",
			df.label, units, limit, df.size)
	}
	if err := ix.BuildXrefs(ctx); err != nil {
		return nil, fmt.Errorf("%s: %w", df.label, err)
	}
	if n := ix.XrefPartialMethods(); n > 0 {
		return nil, fmt.Errorf("%s: the code of %d methods cannot be read or decoded in full", df.label, n)
	}
	return ix, nil
}

// tableLen is the size of the table an index of kind rk refers to.
func tableLen(f *dexfile.File, rk dexfile.RefKind) int {
	switch rk {
	case dexfile.RefString:
		return f.StringCount()
	case dexfile.RefType:
		return len(f.TypeIDs)
	case dexfile.RefField:
		return len(f.FieldIDs)
	case dexfile.RefMethod:
		return len(f.MethodIDs)
	case dexfile.RefProto:
		return len(f.ProtoIDs)
	case dexfile.RefCallSite:
		return len(f.CallSiteIDs)
	case dexfile.RefMethodHandle:
		return len(f.MethodHandles)
	}
	return 0
}

// writeListing writes the class lines and then the xref lines, sorted by kind
// and key, and returns the number of xref lines. Write errors stay in w and
// are reported by its Flush.
func writeListing(w *bufio.Writer, m *model) int {
	for _, l := range m.classes {
		w.WriteString(l)
		w.WriteByte('\n')
	}
	lines := 0
	var line []byte
	for k := kind(0); k < numKinds; k++ {
		keys := make([]string, 0, len(m.counts[k]))
		for key := range m.counts[k] {
			keys = append(keys, key)
		}
		sort.Strings(keys)
		for _, key := range keys {
			line = append(line[:0], "xref "...)
			line = append(line, kindNames[k]...)
			line = append(line, ' ')
			line = append(line, key...)
			line = append(line, ' ')
			line = strconv.AppendInt(line, int64(m.counts[k][key]), 10)
			w.Write(append(line, '\n'))
			lines++
		}
	}
	return lines
}

// appendClassLine appends the class line of class_def ci, without the
// newline.
func appendClassLine(b []byte, f *dexfile.File, ci uint32) ([]byte, error) {
	cd := &f.ClassDefs[ci]
	b = append(b, "class "...)
	b, err := appendType(b, f, cd.ClassIdx)
	if err != nil {
		return nil, err
	}
	b = append(b, " super="...)
	if cd.SuperclassIdx == dexfile.NoIndex {
		b = append(b, '-')
	} else if b, err = appendType(b, f, cd.SuperclassIdx); err != nil {
		return nil, err
	}
	b = append(b, " ifaces="...)
	var types []uint16
	if cd.InterfacesOff != 0 {
		tl, err := f.TypeList(cd.InterfacesOff)
		if err != nil {
			return nil, fmt.Errorf("interfaces: %w", err)
		}
		types = tl.Types
	}
	if len(types) == 0 {
		return append(b, '-'), nil
	}
	for i, t := range types {
		if i > 0 {
			b = append(b, ',')
		}
		if b, err = appendType(b, f, uint32(t)); err != nil {
			return nil, err
		}
	}
	return b, nil
}

// appendKey appends the key of entry idx of the table of kind k.
func appendKey(b []byte, f *dexfile.File, k kind, idx uint32) ([]byte, error) {
	switch k {
	case kindMethod:
		return appendMethod(b, f, idx)
	case kindField:
		return appendField(b, f, idx)
	case kindType:
		return appendType(b, f, idx)
	case kindString:
		raw, err := rawString(f, idx)
		if err != nil {
			return nil, err
		}
		return appendQuoted(b, raw)
	}
	return nil, fmt.Errorf("unknown kind %d", k)
}

// rawString returns the MUTF-8 bytes of string idx as stored, without the
// ULEB128 length in front and the zero byte that ends them.
func rawString(f *dexfile.File, idx uint32) ([]byte, error) {
	r, ok := f.StringDataRange(idx)
	if !ok {
		return nil, fmt.Errorf("string index %d out of range", idx)
	}
	b, err := f.Bytes(r)
	if err != nil {
		return nil, err
	}
	// Skip the utf16_size ULEB128 (at most five bytes).
	n := 0
	for n < len(b) && n < 4 && b[n]&0x80 != 0 {
		n++
	}
	if n >= len(b) {
		return nil, fmt.Errorf("string %d: truncated string_data_item", idx)
	}
	b = b[n+1:]
	if i := bytes.IndexByte(b, 0); i >= 0 {
		b = b[:i]
	}
	return b, nil
}

// appendType appends the escaped descriptor of type idx.
func appendType(b []byte, f *dexfile.File, idx uint32) ([]byte, error) {
	if int(idx) >= len(f.TypeIDs) {
		return nil, fmt.Errorf("type index %d out of range", idx)
	}
	raw, err := rawString(f, f.TypeIDs[idx])
	if err != nil {
		return nil, err
	}
	return appendEscaped(b, raw), nil
}

// appendMethod appends the escaped descriptor Lcls;->name(params)ret of
// method idx.
func appendMethod(b []byte, f *dexfile.File, idx uint32) ([]byte, error) {
	if int(idx) >= len(f.MethodIDs) {
		return nil, fmt.Errorf("method index %d out of range", idx)
	}
	m := f.MethodIDs[idx]
	if int(m.ProtoIdx) >= len(f.ProtoIDs) {
		return nil, fmt.Errorf("method %d: proto index %d out of range", idx, m.ProtoIdx)
	}
	p := f.ProtoIDs[m.ProtoIdx]
	b, err := appendType(b, f, uint32(m.ClassIdx))
	if err != nil {
		return nil, err
	}
	name, err := rawString(f, m.NameIdx)
	if err != nil {
		return nil, err
	}
	b = appendEscaped(append(b, "->"...), name)
	b = append(b, '(')
	if p.ParametersOff != 0 {
		params, err := f.TypeList(p.ParametersOff)
		if err != nil {
			return nil, fmt.Errorf("method %d: parameters: %w", idx, err)
		}
		for _, t := range params.Types {
			if b, err = appendType(b, f, uint32(t)); err != nil {
				return nil, err
			}
		}
	}
	return appendType(append(b, ')'), f, p.ReturnTypeIdx)
}

// appendField appends the escaped descriptor Lcls;->name:type of field idx.
func appendField(b []byte, f *dexfile.File, idx uint32) ([]byte, error) {
	if int(idx) >= len(f.FieldIDs) {
		return nil, fmt.Errorf("field index %d out of range", idx)
	}
	fd := f.FieldIDs[idx]
	b, err := appendType(b, f, uint32(fd.ClassIdx))
	if err != nil {
		return nil, err
	}
	name, err := rawString(f, fd.NameIdx)
	if err != nil {
		return nil, err
	}
	b = append(appendEscaped(append(b, "->"...), name), ':')
	return appendType(b, f, uint32(fd.TypeIdx))
}

const hexDigits = "0123456789abcdef"

// appendEscaped appends raw with the printable ASCII bytes other than the
// backslash as they are and every other byte as \xNN, so that names and
// descriptors are single tokens of plain ASCII whatever their MUTF-8 content.
// It is the escaping of tools/refdump.
func appendEscaped(b, raw []byte) []byte {
	for _, c := range raw {
		if c > ' ' && c < 0x7f && c != '\\' {
			b = append(b, c)
		} else {
			b = append(b, '\\', 'x', hexDigits[c>>4], hexDigits[c&0xf])
		}
	}
	return b
}

// appendQuoted appends the JSON string literal of the UTF-16 code units that
// the MUTF-8 bytes raw encode: " and \ escaped with a backslash, the units
// from 0x21 to 0x7e as they are, and every other unit, the space included, as
// \uXXXX. A supplementary character is the two surrogates MUTF-8 stores and a
// lone surrogate stays as it is, so the literal is exact for every string a
// DEX file can hold. Bytes that are not MUTF-8 are an error.
func appendQuoted(b, raw []byte) ([]byte, error) {
	b = append(b, '"')
	for i := 0; i < len(raw); {
		c := raw[i]
		var u uint16
		switch {
		case c < 0x80:
			u = uint16(c)
			i++
		case c&0xe0 == 0xc0:
			if i+1 >= len(raw) || raw[i+1]&0xc0 != 0x80 {
				return nil, fmt.Errorf("not MUTF-8: byte 0x%02x at %d does not start a sequence of two bytes", c, i)
			}
			u = uint16(c&0x1f)<<6 | uint16(raw[i+1]&0x3f)
			i += 2
		case c&0xf0 == 0xe0:
			if i+2 >= len(raw) || raw[i+1]&0xc0 != 0x80 || raw[i+2]&0xc0 != 0x80 {
				return nil, fmt.Errorf("not MUTF-8: byte 0x%02x at %d does not start a sequence of three bytes", c, i)
			}
			u = uint16(c&0x0f)<<12 | uint16(raw[i+1]&0x3f)<<6 | uint16(raw[i+2]&0x3f)
			i += 3
		default:
			return nil, fmt.Errorf("not MUTF-8: byte 0x%02x at %d", c, i)
		}
		switch {
		case u == '"' || u == '\\':
			b = append(b, '\\', byte(u))
		case u > ' ' && u < 0x7f:
			b = append(b, byte(u))
		default:
			b = append(b, '\\', 'u', hexDigits[u>>12], hexDigits[u>>8&0xf], hexDigits[u>>4&0xf], hexDigits[u&0xf])
		}
	}
	return append(b, '"'), nil
}
