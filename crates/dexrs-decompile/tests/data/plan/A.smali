# The sources of plan.dex, assembled with smali 3.0.10:
#   java -cp "<jadx>/lib/*" com.android.tools.smali.smali.Main a -o ../plan.dex *.smali
# Override groups (A.if, B.if, I.if and the link C makes between I.if and A.if; S.run()V,
# which U links to Runnable.run), duplicate parameter lists (F.get, S.run), a lambda method
# (F.lambda$x$0), and throws summaries with precise rethrow (T). Also: a regenerated bridge
# and its target renamed as one group (Bx, Bs); `throw null`, a phi of handler values and a
# static initialiser raising a checked exception (T, K); rule (2) for a synthetic class
# referenced from two units (Syn1) and from one (Syn2, through A); packages that become one
# printed package (a-b/X, a_b/X); a class named like a restricted identifier (record);
# fields named like root packages, renamed only where a qualified name of that root may
# print in their scope (Fq, Frs, Fr); enum constants R8 renamed, named after the names their
# <clinit> creates them with (En, read by EnUse); an enum constant body R8 moved out of its
# nested enum and stripped of its annotations (Ev1, of Eh$Ev; Ev2 as kotlinc writes an entry
# class, without ACC_ENUM), ACC_ENUM classes whose superclasses form a cycle (Cy1, Cy2),
# and member classes the plan's inner-class table makes inner or leaves out (Io$In,
# Io$Leak, whose outer field IoR reads).

.class public Lt/A;
.super Ljava/lang/Object;

.field public static one:Lt/Syn1;

.field public static two:Lt/Syn2;

.method public constructor <init>()V
    .registers 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    return-void
.end method

.method public if()V
    .registers 1
    return-void
.end method
