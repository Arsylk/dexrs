.class public final Lr8/Thr;
.super Ljava/lang/Object;

# A utility class whose private constructor R8 proved is never called: its body is
# `throw null` with no constructor call (mobywatel com.google.android.gms.dynamite.l).

.method private constructor <init>()V
    .registers 1
    const/4 v0, 0x0
    throw v0
.end method

.method public static twice(I)I
    .registers 2
    mul-int/lit8 v0, p0, 0x2
    return v0
.end method
