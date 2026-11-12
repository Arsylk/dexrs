#!/usr/bin/env bash
# The StrictMath check of the JVM helper's whitelist (docs/DEOBF.md section 3.6, P2): compiles
# Android's external/fdlibm the way Android builds it (C99, no fused multiply-add) and the Java
# translations of fdlibm in libcore's StrictMath at android-6.0.0_r1 (API 23), and compares both
# with the StrictMath of the java on PATH, bit for bit, on N inputs per method (random bit
# patterns, ranges and special values; atan2 of a NaN is counted apart, since API 23's port
# returns a number there, which the helper refuses).
#
#   gen/fdlibm_check.sh <external/fdlibm dir> <API 23 libcore StrictMath.java> [N] [work dir]
#
# The sources come from https://android.googlesource.com/platform/external/fdlibm/+/refs/tags/
# <tag>/ and platform/libcore/+/refs/tags/android-6.0.0_r1/luni/src/main/java/java/lang/
# StrictMath.java. Needs gcc, javac and java. Measured 2026-11-12: 3,000,000 inputs per method,
# no difference against OpenJDK 25.0.3 (JetBrains) and, with 1,000,000, OpenJDK 21.0.12.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
fdlibm=$1
strict=$2
n=${3:-1000000}
work=${4:-$(mktemp -d)}
mkdir -p "$work/a6" "$work/out"
cp "$here/fdlibm/harness.c" "$work/"
gcc -O2 -std=c99 -ffp-contract=off -fno-strict-aliasing -D_IEEE_LIBM -D__LITTLE_ENDIAN -w \
    -I"$fdlibm" -o "$work/harness" "$work/harness.c" "$fdlibm"/*.c -lm
python3 -I - "$strict" "$work/a6/StrictMath6.java" <<'PY'
import re, sys
s = open(sys.argv[1]).read()
s = s.replace('package java.lang;', 'package a6;')
s = re.sub(r'public final class StrictMath\b', 'public final class StrictMath6', s)
s = s.replace('private StrictMath()', 'private StrictMath6()')
natives = re.findall(r'public static native (\w+) (\w+)\(([^)]*)\);', s)
s = re.sub(r'(/\*\*(?:(?!\*/).)*\*/\s*)?public static native [^;]*;', '', s, flags=re.S)
for k, v in {'SIGN_MASK': '0x8000000000000000L', 'EXPONENT_BIAS': '1023', 'EXPONENT_BITS': '12',
             'MANTISSA_BITS': '52', 'NON_MANTISSA_BITS': '12', 'EXPONENT_MASK': '0x7ff0000000000000L',
             'MANTISSA_MASK': '0x000fffffffffffffL'}.items():
    s = s.replace('Double.' + k, v)
for k, v in {'SIGN_MASK': '0x80000000', 'EXPONENT_BIAS': '127', 'EXPONENT_BITS': '9',
             'MANTISSA_BITS': '23', 'NON_MANTISSA_BITS': '9', 'EXPONENT_MASK': '0x7f800000',
             'MANTISSA_MASK': '0x007fffff'}.items():
    s = s.replace('Float.' + k, v)
# The natives of API 23 are external/fdlibm, which the C harness covers; delegate them.
deleg = []
for ret, name, params in natives:
    args = ', '.join(p.split()[-1] for p in params.split(',') if p.strip())
    deleg.append('    public static %s %s(%s) { return java.lang.StrictMath.%s(%s); }' % (ret, name, params, name, args))
i = s.rindex('}')
open(sys.argv[2], 'w').write(s[:i] + '\n'.join(deleg) + '\n}\n')
PY
javac -nowarn -d "$work/out" "$work/a6/StrictMath6.java" "$here/fdlibm/Compare.java"
cd "$work" && java -cp out Compare "$n"
