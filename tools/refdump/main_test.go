package main

import (
	"archive/zip"
	"bytes"
	"errors"
	"io"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"
)

// tinyDex is the smallest DEX fixture of the repository.
var tinyDex = filepath.Join("..", "..", "fixtures", "dex", "external-tiny.dex")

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
	out := filepath.Join(t.TempDir(), "tiny.refdump.txt")
	if err := run(out, true, []string{tinyDex}); err != nil {
		t.Fatal(err)
	}
	b, err := os.ReadFile(out)
	if err != nil {
		t.Fatal(err)
	}
	if !bytes.HasPrefix(b, []byte("dex external-tiny.dex\nclass 0 ")) {
		t.Fatalf("listing starts with %q", b[:min(len(b), 40)])
	}
}

func TestCloseErrorIsTheResult(t *testing.T) {
	out := filepath.Join(t.TempDir(), "tiny.refdump.txt")
	replaceCreate(t, func(name string) (io.WriteCloser, error) {
		f, err := os.Create(name)
		if err != nil {
			return nil, err
		}
		return closeFails{f}, nil
	})
	if err := run(out, true, []string{tinyDex}); !errors.Is(err, errClose) {
		t.Fatalf("run returned %v, want the error of Close", err)
	}
	if _, err := os.Stat(out); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("the incomplete listing was left behind: %v", err)
	}
}

func TestFailedInputRemovesTheListing(t *testing.T) {
	out := filepath.Join(t.TempDir(), "tiny.refdump.txt")
	missing := filepath.Join(t.TempDir(), "missing.dex")
	if err := run(out, true, []string{tinyDex, missing}); err == nil {
		t.Fatal("run succeeded on a missing input")
	}
	if _, err := os.Stat(out); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("the incomplete listing was left behind: %v", err)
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
