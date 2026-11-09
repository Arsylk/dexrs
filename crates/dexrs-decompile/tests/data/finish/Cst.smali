# The sources of finish.dex, assembled with smali 3.0.10:
#   java -cp "<jadx>/lib/*" com.android.tools.smali.smali.Main a -o ../finish.dex *.smali
# (Ao, Ao$1, AoUse, Ap, Ap$1, Aq, Aq$1, AqUse: anonymous classes named outside their method
# or not. Dup, DupBase: a reason reported in two rounds. Rb, RbIt, RbGet, RbBoth, Rv: the
# erased forms R8 left of methods a generic supertype requires. Fo, Fo$In, FoNew: a stubbed
# constructor of a class the inner table holds and another unit creates. Ini, IniT: the
# class-initialisation helper dexrs$init. Zb, Zc, Zd, Ze, Zf: bridges to an inherited
# method. Rm: a narrowed method returning a type variable. Pb, Pb$1, Pb$1$1, PbUse, Pc, Pc$1,
# PcUse: anonymous classes named outside their methods, with and without captures.)
# Cst: a primitive static final that <clinit> assigns (a fallback <clinit> must leave it
# blank, not `= 0`, which javac would inline).
.class public Lt/Cst;
.super Ljava/lang/Object;

.field public static final X:I

.method static constructor <clinit>()V
    .registers 1
    invoke-static {}, Lt/Cst;->compute()I
    move-result v0
    sput v0, Lt/Cst;->X:I
    return-void
.end method

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public static compute()I
    .registers 1
    const/16 v0, 0x2a
    return v0
.end method
