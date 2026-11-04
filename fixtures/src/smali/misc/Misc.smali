# Hand-written class metadata: annotations with every encoded value kind (including null,
# field, method, method handle and method type values), static field initial values of
# every kind, and member access flags that compilers emit only for synthetic code.
.class public final synthetic Lfx/smali/misc/Misc;
.super Ljava/lang/Object;
.source "Misc.smali"
.implements Lfx/smali/misc/Iface;

.annotation runtime Lfx/smali/misc/Every;
    z = true
    b = -0x1t
    s = 0x7fffs
    c = '中'
    i = -0x80000000
    l = 0x7fffffffffffffffL
    f = 1.5f
    d = -2.5
    str = "value \u0000 😀"
    type = [Lfx/smali/misc/Misc;
    typePrim = I
    typeVoid = V
    enumValue = .enum Lfx/smali/misc/Color;->GREEN:Lfx/smali/misc/Color;
    nothing = null
    field = Lfx/smali/misc/Misc;->sInt:I
    method = Lfx/smali/misc/Misc;->plain(I)I
    handle = invoke-static@Lfx/smali/misc/Misc;->plain(I)I
    handleField = static-get@Lfx/smali/misc/Misc;->sInt:I
    proto = (ILjava/lang/String;)V
    ints = { 0x1, 0x2, 0x3 }
    empty = {}
    nested = { { 0x1t }, { 0x2t, 0x3t } }
    strings = { "a", "", "\u0000" }
    types = { Ljava/lang/String;, [I, Lfx/smali/misc/Misc; }
    enums = { .enum Lfx/smali/misc/Color;->RED:Lfx/smali/misc/Color;, .enum Lfx/smali/misc/Color;->BLUE:Lfx/smali/misc/Color; }
    sub = .subannotation Lfx/smali/misc/Inner;
        name = "inner"
        ids = { 0x9 }
    .end subannotation
    subs = {
        .subannotation Lfx/smali/misc/Inner;
            name = "first"
        .end subannotation,
        .subannotation Lfx/smali/misc/Inner;
            ids = { -0x1, 0x7fffffff }
        .end subannotation
    }
.end annotation

.annotation build Lfx/smali/misc/BuildTime;
    value = 0x2a
.end annotation

.annotation system Ldalvik/annotation/MemberClasses;
    value = { Lfx/smali/misc/Inner; }
.end annotation

# static fields with an initial value of every kind the DEX verifier allows there (primitives,
# null, String and Class); enum, method handle and method type values appear in the annotation
.field public static final sBool:Z = true
.field public static final sByte:B = -0x80t
.field public static final sShort:S = 0x7fffs
.field public static final sChar:C = '￿'
.field public static final sInt:I = -0x80000000
.field public static final sLong:J = 0x7fffffffffffffffL
.field public static final sFloat:F = -1.5f
.field public static final sDouble:D = 2.5
.field public static final sString:Ljava/lang/String; = "init\u0000中"
.field public static final sNull:Ljava/lang/Object; = null
.field public static final sType:Ljava/lang/Class; = Lfx/smali/misc/Misc;
.field public static sZeroInt:I = 0x0
.field public static sZeroLong:J = 0x0L
.field public static sUninitialised:I
.field public static final sAfterGap:I = 0x7

# fields with every access flag combination a compiler emits
.field private volatile transient vt:I
.field protected final f:J
.field public static volatile sv:Ljava/lang/Object;
.field synthetic this$0:Ljava/lang/Object;

# an annotated field and an annotated method with annotated parameters
.field public annotated:I
    .annotation runtime Lfx/smali/misc/Inner;
        name = "field"
    .end annotation
.end field

.method public constructor <init>()V
    .registers 3
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    const-wide/16 v0, 0x0
    iput-wide v0, p0, Lfx/smali/misc/Misc;->f:J
    return-void
.end method

.method public static plain(I)I
    .registers 1
    return p0
.end method

.method public static varargs variadic([I)I
    .registers 2
    array-length v0, p0
    return v0
.end method

.method public synthetic bridge plainBridge(Ljava/lang/Object;)Ljava/lang/Object;
    .registers 2
    check-cast p1, Ljava/lang/Integer;
    return-object p1
.end method

.method public declared-synchronized locked()V
    .registers 1
    return-void
.end method

.method public static strictfp strict(D)D
    .registers 2
    return-wide p0
.end method

.method public static native nat()V
.end method

.method public final annotatedParams(ILjava/lang/String;)V
    .registers 3
    .param p1    # I
        .annotation runtime Lfx/smali/misc/Inner;
            name = "p1"
        .end annotation
    .end param
    .param p2    # Ljava/lang/String;
        .annotation build Lfx/smali/misc/BuildTime;
            value = 0x1
        .end annotation
    .end param
    .annotation runtime Lfx/smali/misc/Inner;
        name = "method"
        ids = { 0x1, 0x2 }
    .end annotation
    .annotation system Ldalvik/annotation/Throws;
        value = { Ljava/io/IOException;, Ljava/lang/InterruptedException; }
    .end annotation
    return-void
.end method

.method public call(I)I
    .registers 2
    return p1
.end method
