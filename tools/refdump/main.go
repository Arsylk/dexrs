// Command refdump prints every instruction of every method with code in an
// APK, a DEX file or a DEX 041 container, one instruction per line, in a
// canonical format that does not depend on any decoder's text output: the
// offset, the opcode, the width and the operands as plain integers.
//
// dex-rs prints the same format from its own decoder and diffs the two
// listings (crates/dexrs-insn/tests/refdump_diff.rs). The format is
// specified in README.md; keep the two in step.
//
// Usage:
//
//	refdump [-o file] [-q] path...
//
// Every path is a DEX file, a DEX 041 container or a ZIP archive (APK, JAR)
// whose classes.dex, classes2.dex, ... are dumped in load order. A summary
// with counts and the elapsed time goes to standard error unless -q is given.
package main

import (
	"archive/zip"
	"bufio"
	"bytes"
	"encoding/binary"
	"flag"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"sort"
	"strconv"
	"strings"
	"time"

	"github.com/arsylk/dexfile"
)

// stats counts what was dumped.
type stats struct {
	dexFiles, classes, methods, insns, payloads, errors int
}

func main() {
	out := flag.String("o", "", "write the listing to `file` instead of standard output")
	quiet := flag.Bool("q", false, "do not print the summary to standard error")
	flag.Usage = func() {
		fmt.Fprintf(flag.CommandLine.Output(), "usage: refdump [-o file] [-q] path...\n")
		flag.PrintDefaults()
	}
	flag.Parse()
	if flag.NArg() == 0 {
		flag.Usage()
		os.Exit(2)
	}
	if err := run(*out, *quiet, flag.Args()); err != nil {
		fmt.Fprintf(os.Stderr, "refdump: %v\n", err)
		os.Exit(1)
	}
}

// create opens the file named by -o; the tests replace it.
var create = func(name string) (io.WriteCloser, error) { return os.Create(name) }

// run writes the listing of paths to out, or to standard output when out is
// empty. A listing written to a file is complete only when every write and the
// final Close succeed, so the first of their errors is the result, and a file
// that is not complete is removed rather than left behind as if it were.
func run(out string, quiet bool, paths []string) (err error) {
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
	var st stats
	start := time.Now()
	for _, p := range paths {
		if err := dumpPath(w, p, &st); err != nil {
			w.Flush()
			return fmt.Errorf("%s: %w", p, err)
		}
	}
	if err := w.Flush(); err != nil {
		return err
	}
	if !quiet {
		fmt.Fprintf(os.Stderr,
			"refdump: %d dex files, %d classes, %d methods with code, %d instructions, %d payloads, %d errors in %d ms\n",
			st.dexFiles, st.classes, st.methods, st.insns, st.payloads, st.errors,
			time.Since(start).Milliseconds())
	}
	return nil
}

// dumpPath dumps one input file: a DEX file or container, or an archive.
func dumpPath(w *bufio.Writer, path string, st *stats) error {
	data, err := os.ReadFile(path)
	if err != nil {
		return err
	}
	if bytes.HasPrefix(data, []byte("dex\n")) {
		dumpDex(w, filepath.Base(path), data, st)
		return nil
	}
	zr, err := zip.NewReader(bytes.NewReader(data), int64(len(data)))
	if err != nil {
		return fmt.Errorf("neither a DEX file nor a ZIP archive: %w", err)
	}
	entries, err := dexEntries(zr)
	if err != nil {
		return err
	}
	for _, e := range entries {
		rc, err := e.Open()
		if err != nil {
			return fmt.Errorf("%s: %w", e.Name, err)
		}
		// Reading to the end makes archive/zip check the entry's CRC-32.
		b, err := io.ReadAll(rc)
		rc.Close()
		if err != nil {
			return fmt.Errorf("%s: %w", e.Name, err)
		}
		dumpDex(w, e.Name, b, st)
	}
	return nil
}

// classesDexNumber is the position of a multidex entry name in load order:
// classes.dex is 1, classesN.dex is N for N of 2 or more written without a
// leading zero. Any other name is not a multidex entry. This mirrors
// classes_dex_number in dexrs-container.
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
// Artifact::dex_entries in dexrs-container does: the top-level multidex
// entries in numeric order, or, when there are none, the multidex entries
// of subdirectories ordered by directory and then number.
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

// dumpDex dumps the logical DEX files of data, the bytes of a DEX file or a
// DEX 041 container named name.
func dumpDex(w *bufio.Writer, name string, data []byte, st *stats) {
	secs, err := dexfile.Sections(data)
	if err != nil {
		fmt.Fprintf(w, "dex %s error\n", escape([]byte(name)))
		st.errors++
		return
	}
	for i, off := range secs {
		label := name
		if len(secs) > 1 {
			label = name + "#" + strconv.Itoa(i)
		}
		st.dexFiles++
		f, err := dexfile.ParseAt(data, off)
		if err != nil {
			fmt.Fprintf(w, "dex %s error\n", escape([]byte(label)))
			st.errors++
			continue
		}
		fmt.Fprintf(w, "dex %s\n", escape([]byte(label)))
		dumpFile(w, f, st)
	}
}

// dumpFile dumps every class of one logical DEX file in class_defs order.
func dumpFile(w *bufio.Writer, f *dexfile.File, st *stats) {
	var line []byte
	for ci := range f.ClassDefs {
		st.classes++
		idx := uint32(ci)
		desc, ok := typeDesc(f, f.ClassDefs[ci].ClassIdx)
		line = append(line[:0], "class "...)
		line = strconv.AppendUint(line, uint64(idx), 10)
		line = append(line, ' ')
		if !ok {
			line = append(line, "error\n"...)
			w.Write(line)
			st.errors++
			continue
		}
		line = append(line, desc...)
		data := f.ClassData(idx)
		if data == nil && f.ClassDataError(idx) != nil {
			line = append(line, " error\n"...)
			w.Write(line)
			st.errors++
			continue
		}
		line = append(line, '\n')
		w.Write(line)
		if data == nil {
			continue
		}
		for _, list := range [][]dexfile.EncodedMethod{data.DirectMethods, data.VirtualMethods} {
			for i := range list {
				if list[i].CodeOff != 0 {
					dumpMethod(w, f, &list[i], st)
				}
			}
		}
	}
}

// dumpMethod prints the header line of one method with code and its
// instructions.
func dumpMethod(w *bufio.Writer, f *dexfile.File, m *dexfile.EncodedMethod, st *stats) {
	st.methods++
	line := append([]byte("method "), strconv.FormatUint(uint64(m.MethodIdx), 10)...)
	line = append(line, ' ')
	desc, ok := methodDesc(f, m.MethodIdx)
	if !ok {
		w.Write(append(line, "error\n"...))
		st.errors++
		return
	}
	line = append(line, desc...)
	ci, err := f.Code(m.CodeOff)
	if err != nil {
		w.Write(append(line, " error\n"...))
		st.errors++
		return
	}
	for _, v := range []uint32{m.CodeOff, uint32(ci.RegistersSize), uint32(ci.InsSize),
		uint32(ci.OutsSize), ci.InsnsSize, uint32(ci.TriesSize)} {
		line = append(line, ' ')
		line = strconv.AppendUint(line, uint64(v), 10)
	}
	w.Write(append(line, '\n'))

	insns := ci.Insns(f)
	n := uint32(len(insns) / 2)
	for off := uint32(0); off < n; {
		in, err := dexfile.DecodeInsn(insns, off)
		if err != nil {
			line = strconv.AppendUint(line[:0], uint64(off), 10)
			w.Write(append(line, " error\n"...))
			st.errors++
			return
		}
		if in.Payload != dexfile.PayloadNone {
			st.payloads++
		} else {
			st.insns++
		}
		line = appendInsn(line[:0], &in)
		w.Write(line)
		off += in.Units
	}
}

// appendInsn appends the line of one instruction or payload.
func appendInsn(b []byte, in *dexfile.Insn) []byte {
	b = strconv.AppendUint(b, uint64(in.Off), 10)
	b = append(b, ' ')
	if in.Payload != dexfile.PayloadNone {
		var ident uint16
		switch in.Payload {
		case dexfile.PayloadPacked:
			ident = dexfile.PayloadPackedSwitch
		case dexfile.PayloadSparse:
			ident = dexfile.PayloadSparseSwitch
		case dexfile.PayloadFill:
			ident = dexfile.PayloadFillArrayData
		}
		b = appendHex(b, uint64(ident), 4)
		b = appendUint(b, uint64(in.Units))
		switch in.Payload {
		case dexfile.PayloadPacked:
			b = appendUint(b, uint64(len(in.SwitchTargets)))
			b = appendInt(b, int64(in.PackedFirstKey))
			for _, t := range in.SwitchTargets {
				b = appendInt(b, int64(t))
			}
		case dexfile.PayloadSparse:
			b = appendUint(b, uint64(len(in.SwitchKeys)))
			for _, k := range in.SwitchKeys {
				b = appendInt(b, int64(k))
			}
			for _, t := range in.SwitchTargets {
				b = appendInt(b, int64(t))
			}
		case dexfile.PayloadFill:
			b = appendUint(b, uint64(in.FillWidth))
			b = appendUint(b, uint64(in.FillCount))
			b = appendElements(b, in.FillData, int(in.FillWidth))
		}
		return append(b, '\n')
	}
	b = appendHex(b, uint64(in.Op), 2)
	b = appendUint(b, uint64(in.Units))
	switch in.Fmt {
	case dexfile.Fmt10x, dexfile.FmtUnused:
	case dexfile.Fmt12x, dexfile.Fmt22x, dexfile.Fmt32x:
		b = appendUint(appendUint(b, uint64(in.A)), uint64(in.B))
	case dexfile.Fmt11n, dexfile.Fmt21s, dexfile.Fmt21h, dexfile.Fmt31i, dexfile.Fmt51l:
		b = appendInt(appendUint(b, uint64(in.A)), in.Lit)
	case dexfile.Fmt11x:
		b = appendUint(b, uint64(in.A))
	case dexfile.Fmt10t, dexfile.Fmt20t, dexfile.Fmt30t:
		b = appendInt(b, int64(in.Target))
	case dexfile.Fmt21t, dexfile.Fmt31t:
		b = appendInt(appendUint(b, uint64(in.A)), int64(in.Target))
	case dexfile.Fmt21c, dexfile.Fmt31c:
		b = appendUint(appendUint(b, uint64(in.A)), uint64(in.Idx))
	case dexfile.Fmt23x:
		b = appendUint(appendUint(appendUint(b, uint64(in.A)), uint64(in.B)), uint64(in.C))
	case dexfile.Fmt22b, dexfile.Fmt22s:
		b = appendInt(appendUint(appendUint(b, uint64(in.A)), uint64(in.B)), in.Lit)
	case dexfile.Fmt22t:
		b = appendInt(appendUint(appendUint(b, uint64(in.A)), uint64(in.B)), int64(in.Target))
	case dexfile.Fmt22c:
		b = appendUint(appendUint(appendUint(b, uint64(in.A)), uint64(in.B)), uint64(in.Idx))
	case dexfile.Fmt35c, dexfile.Fmt45cc:
		b = appendUint(b, uint64(len(in.Regs)))
		for _, r := range in.Regs {
			b = appendUint(b, uint64(r))
		}
		b = appendUint(b, uint64(in.Idx))
		if in.Fmt == dexfile.Fmt45cc {
			b = appendUint(b, uint64(in.Idx2))
		}
	case dexfile.Fmt3rc, dexfile.Fmt4rcc:
		b = appendUint(appendUint(b, uint64(in.A)), uint64(in.C))
		b = appendUint(b, uint64(in.Idx))
		if in.Fmt == dexfile.Fmt4rcc {
			b = appendUint(b, uint64(in.Idx2))
		}
	default:
		panic(fmt.Sprintf("refdump: format %v of opcode %#02x has no operand layout", in.Fmt, in.Op))
	}
	return append(b, '\n')
}

// appendElements appends the elements of a fill-array-data payload: each an
// unsigned little-endian integer of width bytes for the widths 1, 2, 4 and
// 8, and each byte on its own for any other width.
func appendElements(b, data []byte, width int) []byte {
	switch width {
	case 1:
		for _, v := range data {
			b = appendUint(b, uint64(v))
		}
	case 2:
		for i := 0; i+2 <= len(data); i += 2 {
			b = appendUint(b, uint64(binary.LittleEndian.Uint16(data[i:])))
		}
	case 4:
		for i := 0; i+4 <= len(data); i += 4 {
			b = appendUint(b, uint64(binary.LittleEndian.Uint32(data[i:])))
		}
	case 8:
		for i := 0; i+8 <= len(data); i += 8 {
			b = appendUint(b, binary.LittleEndian.Uint64(data[i:]))
		}
	default:
		for _, v := range data {
			b = appendUint(b, uint64(v))
		}
	}
	return b
}

func appendUint(b []byte, v uint64) []byte {
	return strconv.AppendUint(append(b, ' '), v, 10)
}

func appendInt(b []byte, v int64) []byte {
	return strconv.AppendInt(append(b, ' '), v, 10)
}

// appendHex appends v as exactly digits lower-case hex digits.
func appendHex(b []byte, v uint64, digits int) []byte {
	s := strconv.FormatUint(v, 16)
	for i := len(s); i < digits; i++ {
		b = append(b, '0')
	}
	return append(b, s...)
}

// rawString returns the MUTF-8 bytes of string idx as stored, without the
// ULEB128 length in front and the NUL terminator.
func rawString(f *dexfile.File, idx uint32) ([]byte, bool) {
	r, ok := f.StringDataRange(idx)
	if !ok {
		return nil, false
	}
	b, err := f.Bytes(r)
	if err != nil {
		return nil, false
	}
	// Skip the utf16_size ULEB128 (at most five bytes).
	n := 0
	for n < len(b) && n < 4 && b[n]&0x80 != 0 {
		n++
	}
	if n >= len(b) {
		return nil, false
	}
	b = b[n+1:]
	if i := bytes.IndexByte(b, 0); i >= 0 {
		b = b[:i]
	}
	return b, true
}

// typeDesc returns the escaped descriptor of type idx.
func typeDesc(f *dexfile.File, idx uint32) ([]byte, bool) {
	if int(idx) >= len(f.TypeIDs) {
		return nil, false
	}
	raw, ok := rawString(f, f.TypeIDs[idx])
	if !ok {
		return nil, false
	}
	return escape(raw), true
}

// methodDesc returns the escaped descriptor Lcls;->name(params)ret of
// method idx.
func methodDesc(f *dexfile.File, idx uint32) ([]byte, bool) {
	if int(idx) >= len(f.MethodIDs) {
		return nil, false
	}
	m := f.MethodIDs[idx]
	if int(m.ProtoIdx) >= len(f.ProtoIDs) {
		return nil, false
	}
	p := f.ProtoIDs[m.ProtoIdx]
	cls, ok := typeDesc(f, uint32(m.ClassIdx))
	if !ok {
		return nil, false
	}
	name, ok := rawString(f, m.NameIdx)
	if !ok {
		return nil, false
	}
	params, err := f.TypeList(p.ParametersOff)
	if err != nil {
		return nil, false
	}
	out := append(cls, "->"...)
	out = append(out, escape(name)...)
	out = append(out, '(')
	for _, t := range params.Types {
		d, ok := typeDesc(f, uint32(t))
		if !ok {
			return nil, false
		}
		out = append(out, d...)
	}
	out = append(out, ')')
	ret, ok := typeDesc(f, p.ReturnTypeIdx)
	if !ok {
		return nil, false
	}
	return append(out, ret...), true
}

// escape keeps the printable ASCII bytes other than the backslash and
// writes every other byte as \xNN, so that names and descriptors are single
// tokens of plain ASCII whatever their MUTF-8 content.
func escape(raw []byte) []byte {
	const hex = "0123456789abcdef"
	out := make([]byte, 0, len(raw))
	for _, c := range raw {
		if c > ' ' && c < 0x7f && c != '\\' {
			out = append(out, c)
		} else {
			out = append(out, '\\', 'x', hex[c>>4], hex[c&0xf])
		}
	}
	return out
}
