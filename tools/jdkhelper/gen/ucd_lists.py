#!/usr/bin/env python3
"""Generates tools/jdkhelper/src/jdkhelper/UcdData.java: the Unicode stability lists of the JVM
helper (docs/DEOBF.md section 3.4).

For every property a whitelisted Character or String method reads, the list holds the code points
whose value changed between two consecutive versions of the Unicode Character Database from 6.0.0
to the newest one given, and every code point unassigned in 6.0.0. A code point outside the lists
has the same value in every version of that span, so the helper's JDK and every Android release
whose ICU implements a version in the span answer it alike.

Usage: ucd_lists.py <ucd-dir> <CaseMapper.java> <out.java>
  <ucd-dir>/<version>/{UnicodeData,SpecialCasing,PropList,DerivedCoreProperties}.txt for each
  version (6.0.0 ... ), from https://www.unicode.org/Public/<version>/ucd/
  <CaseMapper.java>: libcore's libart/src/main/java/java/lang/CaseMapper.java, whose uppercase
  expansion table ART uses for String.toUpperCase (unchanged from android-4.0.1_r1 to
  android-17.0.0_r1).

Standard library only; the output depends on the inputs alone.
"""

import os
import re
import sys

VERSIONS = ["6.0.0", "6.1.0", "6.2.0", "6.3.0", "7.0.0", "8.0.0", "9.0.0", "10.0.0", "11.0.0",
            "12.0.0", "12.1.0", "13.0.0", "14.0.0", "15.0.0", "15.1.0", "16.0.0", "17.0.0",
            "18.0.0"]
MAX_CP = 0x10FFFF


def unicode_data(path):
    """code point -> (gc, bidi, decimal digit value, upper, lower, title) of assigned ones."""
    out = {}
    first = None
    with open(path, encoding="utf-8") as f:
        for line in f:
            fields = line.rstrip("\n").split(";")
            if len(fields) < 15:
                continue
            cp = int(fields[0], 16)
            name = fields[1]
            upper = int(fields[12], 16) if fields[12] else cp
            lower = int(fields[13], 16) if fields[13] else cp
            title = int(fields[14], 16) if fields[14] else upper
            rec = (fields[2], fields[4], fields[6], upper, lower, title)
            if name.endswith(", First>"):
                first = (cp, rec)
                continue
            if name.endswith(", Last>"):
                lo, frec = first
                for c in range(lo, cp + 1):
                    out[c] = (frec[0], frec[1], frec[2], c, c, c)
                first = None
                continue
            out[cp] = rec
    return out


def prop_set(path, prop):
    out = set()
    with open(path, encoding="utf-8") as f:
        for line in f:
            line = line.split("#", 1)[0].strip()
            if not line:
                continue
            rng, name = [x.strip() for x in line.split(";")[:2]]
            if name != prop:
                continue
            if ".." in rng:
                lo, hi = [int(x, 16) for x in rng.split("..")]
            else:
                lo = hi = int(rng, 16)
            out.update(range(lo, hi + 1))
    return out


def special_casing(path):
    """code point -> (lower, upper) unconditional full mappings, each a tuple of code points."""
    out = {}
    with open(path, encoding="utf-8") as f:
        for line in f:
            line = line.split("#", 1)[0].strip()
            if not line:
                continue
            fields = [x.strip() for x in line.split(";")]
            if len(fields) > 4 and fields[4]:
                continue  # conditional (language or context)
            cp = int(fields[0], 16)
            lower = tuple(int(x, 16) for x in fields[1].split())
            upper = tuple(int(x, 16) for x in fields[3].split())
            out[cp] = (lower, upper)
    return out


def libcore_upper_table(path):
    """CaseMapper's uppercase expansions: char -> tuple of chars (a port of upperIndex)."""
    src = open(path, encoding="utf-8").read()

    def chars(name):
        m = re.search(name + r'\s*=\s*"(.*?)"\.toCharArray', src, re.S)
        return m.group(1).encode("latin-1", "backslashreplace").decode("unicode_escape")

    values = chars("upperValues")
    values2 = chars("upperValues2")

    def index(ch):
        if ch >= 0xdf:
            if ch <= 0x587:
                return {0xdf: 0, 0x149: 1, 0x1f0: 2, 0x390: 3, 0x3b0: 4, 0x587: 5}.get(ch, -1)
            if ch >= 0x1e96:
                if ch <= 0x1e9a:
                    return 6 + ch - 0x1e96
                if 0x1f50 <= ch <= 0x1ffc:
                    i = ord(values2[ch - 0x1f50])
                    return -1 if i == 0 else i
                if ch >= 0xfb00:
                    if ch <= 0xfb06:
                        return 90 + ch - 0xfb00
                    if 0xfb13 <= ch <= 0xfb17:
                        return 97 + ch - 0xfb13
        return -1

    out = {}
    for ch in range(0x10000):
        i = index(ch)
        if i >= 0:
            v = values[3 * i:3 * i + 3]
            out[ch] = tuple(ord(c) for c in v if c != "\0")
    return out


def ranges(cps):
    out = []
    for cp in sorted(cps):
        if out and out[-1][1] + 1 == cp:
            out[-1][1] = cp
        else:
            out.append([cp, cp])
    return out


def encode(cps):
    parts = []
    for lo, hi in ranges(cps):
        parts.append("%x" % lo if lo == hi else "%x-%x" % (lo, hi))
    return " ".join(parts)


def java_constant(name, text):
    # A string constant holds at most 65535 bytes of modified UTF-8; split long lists.
    chunks = []
    while text:
        cut = len(text) if len(text) <= 60000 else text.rindex(" ", 0, 60000)
        chunks.append(text[:cut].strip())
        text = text[cut:].strip()
    if not chunks:
        chunks = [""]
    body = ",\n            ".join('"%s"' % c for c in chunks)
    return "    static final String[] %s = {\n            %s};\n" % (name, body)


def main():
    ucd, casemapper, out = sys.argv[1:4]
    data, alpha, special = {}, {}, {}
    for v in VERSIONS:
        d = os.path.join(ucd, v)
        data[v] = unicode_data(os.path.join(d, "UnicodeData.txt"))
        alpha[v] = prop_set(os.path.join(d, "DerivedCoreProperties.txt"), "Alphabetic")
        special[v] = special_casing(os.path.join(d, "SpecialCasing.txt"))
    libcore = libcore_upper_table(casemapper)
    base = data[VERSIONS[0]]
    unassigned = {cp for cp in range(MAX_CP + 1) if cp not in base}

    def rec(v, cp):
        return data[v].get(cp, ("Cn", None, "", cp, cp, cp))

    changed = {k: set() for k in ("gc", "bidi", "digit", "upper", "lower", "title", "alpha",
                                  "special_upper", "special_lower")}
    for a, b in zip(VERSIONS, VERSIONS[1:]):
        for cp in base:
            ra, rb = rec(a, cp), rec(b, cp)
            if ra[0] != rb[0]:
                changed["gc"].add(cp)
            if ra[1] != rb[1]:
                changed["bidi"].add(cp)
            if (ra[0] == "Nd", ra[2]) != (rb[0] == "Nd", rb[2]):
                changed["digit"].add(cp)
            if ra[3] != rb[3]:
                changed["upper"].add(cp)
            if ra[4] != rb[4]:
                changed["lower"].add(cp)
            if ra[5] != rb[5]:
                changed["title"].add(cp)
            if (cp in alpha[a]) != (cp in alpha[b]):
                changed["alpha"].add(cp)
            sa, sb = special[a].get(cp), special[b].get(cp)
            if (sa and sa[1]) != (sb and sb[1]):
                changed["special_upper"].add(cp)
            if (sa and sa[0]) != (sb and sb[0]):
                changed["special_lower"].add(cp)
    # ART's String.toUpperCase expands the characters of CaseMapper's table and maps every
    # other one simply; OpenJDK expands what SpecialCasing lists. Refuse every character where
    # the two disagree in some version.
    for v in VERSIONS:
        for cp in set(libcore) | {c for c, m in special[v].items() if m[1] != (rec(v, c)[3],)}:
            java = special[v][cp][1] if cp in special[v] else (rec(v, cp)[3],)
            art = libcore.get(cp, (rec(v, cp)[3],))
            if java != art:
                changed["special_upper"].add(cp)
    # OpenJDK's toLowerCase applies SpecialCasing's unconditional lowercase expansions; ART's
    # does not (it punts U+0130 to ICU). Refuse them all.
    for v in VERSIONS:
        for cp, m in special[v].items():
            if m[0] != (rec(v, cp)[4],):
                changed["special_lower"].add(cp)

    names = [("UNASSIGNED_6_0", unassigned), ("GC", changed["gc"]), ("BIDI", changed["bidi"]),
             ("DIGIT", changed["digit"]), ("UPPER", changed["upper"]),
             ("LOWER", changed["lower"]), ("TITLE", changed["title"]),
             ("ALPHA", changed["alpha"]), ("SPECIAL_UPPER", changed["special_upper"]),
             ("SPECIAL_LOWER", changed["special_lower"])]
    with open(out, "w", encoding="ascii") as f:
        f.write("package jdkhelper;\n\n")
        f.write("/**\n")
        f.write(" * Generated by tools/jdkhelper/gen/ucd_lists.py; do not edit. The Unicode\n")
        f.write(" * stability lists of {@link Unicode}: code points (hexadecimal, ranges lo-hi)\n")
        f.write(" * unassigned in UCD 6.0.0, and for each property the code points whose value\n")
        f.write(" * changed between two consecutive versions of the Unicode Character Database\n")
        f.write(" * from " + VERSIONS[0] + " to " + VERSIONS[-1] + " (" + ", ".join(VERSIONS) + ").\n")
        f.write(" * SPECIAL_UPPER adds the characters where libcore's CaseMapper uppercase table\n")
        f.write(" * (unchanged from android-4.0.1_r1 to android-17.0.0_r1) and SpecialCasing.txt\n")
        f.write(" * disagree; SPECIAL_LOWER the unconditional SpecialCasing lowercase expansions.\n")
        f.write(" */\n")
        f.write("final class UcdData {\n")
        f.write("    private UcdData() {}\n\n")
        f.write('    /** The first and the last UCD version the lists span. */\n')
        f.write('    static final String FIRST = "%s";\n' % VERSIONS[0])
        f.write('    static final String LAST = "%s";\n\n' % VERSIONS[-1])
        for name, cps in names:
            f.write("    /** %d code points. */\n" % len(cps))
            f.write(java_constant(name, encode(cps)))
            f.write("\n")
        f.write("}\n")
    for name, cps in names:
        print("%-16s %7d code points, %5d ranges" % (name, len(cps), len(ranges(cps))))


if __name__ == "__main__":
    main()
