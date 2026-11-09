"""Writes the smali source of tests/data/long_prologue.dex, one file per class, into the
directory its argument names: constructors whose prologue (the statements before super(..))
is thousands of statements long, for the constructor-prologue pass's linear-work test
(docs/DECOMPILE.md §8; the fix round 4 review measured the pass quadratic in the prologue's
length). With smali 3.0.10 (the jar of the jadx install), from this directory:

    python3 -I gen.py /tmp/long_prologue
    java -cp "/opt/github/jadx/jadx-cli/build/install/jadx/lib/*" \\
        com.android.tools.smali.smali.Main a --api 26 /tmp/long_prologue/*.smali \\
        -o ../long_prologue.dex

The .smali files are not kept (they are large); this script is their source.
"""

import os
import sys

N = 6000

KT = """.class public Lq/Kt;
.super Ljava/lang/Object;

.field public static final INSTANCE:Lq/Kt;

.method static constructor <clinit>()V
    .registers 1
    new-instance v0, Lq/Kt;
    invoke-direct {v0}, Lq/Kt;-><init>()V
    sput-object v0, Lq/Kt;->INSTANCE:Lq/Kt;
    return-void
.end method

.method private constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public static f(Lq/Kt;Lq/Kt;)V
    .registers 2
    return-void
.end method

.method public static mk(I)Ljava/lang/Object;
    .registers 2
    new-instance v0, Ljava/lang/Object;
    invoke-direct {v0}, Ljava/lang/Object;-><init>()V
    return-object v0
.end method
"""

BASE = """.class public Lq/Base;
.super Ljava/lang/Object;

.method public constructor <init>(Ljava/lang/Object;Ljava/lang/Object;)V
    .registers 3
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method
"""

REP = """    sget-object v0, Lq/Kt;->INSTANCE:Lq/Kt;
    invoke-static {v0, v0}, Lq/Kt;->f(Lq/Kt;Lq/Kt;)V
"""


def h():
    # The review's shape: n reads of a Kotlin object's INSTANCE, each passed twice, then
    # super(Kt.mk(i), Kt.mk(i)): one argument computed in a helper.
    out = [
        ".class public Lq/H;\n.super Lq/Base;\n\n",
        ".method public constructor <init>(I)V\n    .registers 5\n",
    ]
    out += [REP] * N
    out.append(
        """    invoke-static {p1}, Lq/Kt;->mk(I)Ljava/lang/Object;
    move-result-object v1
    invoke-static {p1}, Lq/Kt;->mk(I)Ljava/lang/Object;
    move-result-object v2
    invoke-direct {p0, v1, v2}, Lq/Base;-><init>(Ljava/lang/Object;Ljava/lang/Object;)V
    return-void
.end method
"""
    )
    return "".join(out)


def h2():
    # Two arguments computed in turn (Kotlin's $default constructors), each group reading
    # INSTANCE values shared by thousands of statements: split into groups.
    out = [
        ".class public Lq/H2;\n.super Lq/Base;\n\n",
        ".method public constructor <init>(I)V\n    .registers 5\n",
    ]
    out += [REP] * (N // 2)
    out.append(
        """    invoke-static {p1}, Lq/Kt;->mk(I)Ljava/lang/Object;
    move-result-object v1
"""
    )
    out += [REP] * (N // 2)
    # One more statement after the second value keeps it in a variable: both arguments
    # read what the statements write.
    out.append(
        """    invoke-static {p1}, Lq/Kt;->mk(I)Ljava/lang/Object;
    move-result-object v2
"""
        + REP
        + """    invoke-direct {p0, v1, v2}, Lq/Base;-><init>(Ljava/lang/Object;Ljava/lang/Object;)V
    return-void
.end method
"""
    )
    return "".join(out)


out = sys.argv[1]
os.makedirs(out, exist_ok=True)
for name, text in [("Kt", KT), ("Base", BASE), ("H", h()), ("H2", h2())]:
    with open(os.path.join(out, name + ".smali"), "w", encoding="utf-8") as f:
        f.write(text)
