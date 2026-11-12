#!/usr/bin/env python3
"""Checks the API level of every row of the JVM helper's whitelist (Whitelist.java) against the
SDK's api-versions.xml: the level at which Android added the member, looked up on the row's class
and, for an inherited member, on its superclasses and interfaces.

Usage: check_since.py <Whitelist.java> <platforms/android-NN/data/api-versions.xml>
Exits 1 and lists the rows whose level differs or whose member the file does not know.
"""

import re
import sys
import xml.etree.ElementTree as ET


def main():
    table, versions = sys.argv[1:3]
    rows = re.findall(r'"([A-Z_]+) ([CB]+) (L[^ ]+;) (\S+) (\S+) (\d+)"', open(table).read())
    root = ET.parse(versions).getroot()
    classes = {c.get("name"): c for c in root.findall("class")}

    def lookup(cls, member, seen):
        c = classes.get(cls)
        if c is None or cls in seen:
            return None
        seen.add(cls)
        for m in list(c.findall("method")) + list(c.findall("field")):
            if m.get("name") == member:
                return int(m.get("since") or c.get("since"))
        for parent in list(c.findall("extends")) + list(c.findall("implements")):
            found = lookup(parent.get("name"), member, seen)
            if found is not None:
                return max(found, int(c.get("since")))
        return None

    bad = 0
    for family, use, cls, name, desc, since in rows:
        member = name if not desc.startswith("(") else name + desc
        got = lookup(cls[1:-1], member, set())
        if got != int(since):
            bad += 1
            print("%s->%s%s: the table says %s, api-versions.xml %s" % (cls, name, desc, since, got))
    print("%d rows, %d differ" % (len(rows), bad))
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
